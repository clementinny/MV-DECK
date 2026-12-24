//! Bench monitor for a controller link. Reads raw bytes from a serial
//! device, a capture file or standard input, decodes wire-format frames
//! and prints one line per frame plus link counters.
//!
//! Configure a serial port first, for example:
//!   stty -F /dev/ttyS6 115200 raw -echo
//!   linkmon /dev/ttyS6
//!
//! `--frames` prints every decoded frame without the session rules, for
//! the requests a host sent (`tx-NNNN.bin` in a session folder), which
//! carry no HELLO.
#![forbid(unsafe_code)]
use mv_deck::can::frame_text;
use mv_deck::link::{Event, Session};
use mv_deck::protocol::can::Records;
use mv_deck::protocol::{infrared, nfc, radio, Deframer, Message, Unit};
use mv_deck::radio::mhz_text;
use std::fs::File;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::time::Instant;

/// One human-readable line for a decoded message.
fn describe(m: &Message) -> String {
    match m {
        Message::Hello {
            device,
            firmware,
            boot_id,
            tick_hz,
            capabilities,
            hw_rev,
        } => format!(
            "HELLO {} fw {}.{}.{} hw P{hw_rev:02} boot {boot_id:08x} {tick_hz} Hz caps {capabilities:#x}",
            device.name(),
            firmware[0],
            firmware[1],
            firmware[2]
        ),
        Message::Heartbeat { flags, dropped } => {
            let state = if flags & 1 != 0 { "DEGRADED" } else { "ok" };
            format!("HEARTBEAT {state} dropped {dropped}")
        }
        Message::Sample {
            channel,
            unit,
            quality,
            calibration,
            value,
        } => {
            let v = f64::from(*value) / 1e6;
            let shown = match unit {
                Unit::Microvolt => format!("{v:.4} V"),
                Unit::Microamp => format!("{v:.4} A"),
                Unit::Micrometre => format!("{:.1} mm", v * 1000.0),
                Unit::MilliCelsius => format!("{:.2} °C", f64::from(*value) / 1000.0),
                Unit::MilliPercentRh => format!("{:.1} %RH", f64::from(*value) / 1000.0),
                Unit::Milliohm | Unit::Picofarad | Unit::Microwatt => {
                    let (v, u) = mv_deck::meter::format(*unit, *value);
                    format!("{v} {u}")
                }
                Unit::Other(u) => format!("{value} (unit {u})"),
            };
            format!("SAMPLE ch{channel} {shown} {quality:?} {calibration:?}")
        }
        Message::Report {
            link,
            received,
            node_seq,
        } => {
            let seq = node_seq.map_or("?".to_owned(), |s| s.to_string());
            let outcome = if *received { "received" } else { "MISSED" };
            format!("REPORT link{link} {outcome} node seq {seq}")
        }
        Message::Request {
            correlation,
            command,
            ..
        } => format!("REQUEST #{correlation} command {command:#04x}"),
        Message::Ack { correlation, status } => format!("ACK #{correlation} status {status}"),
        Message::State {
            subsystem,
            field,
            flags,
            value,
        } => format!(
            "STATE subsystem {subsystem} field 0x{field:02x} = {value}{}",
            if flags & 1 != 0 { " (writable)" } else { "" }
        ),
        Message::Log { level, text } => format!("LOG {level} {text}"),
        Message::Can { records } => {
            let frames: Vec<String> = Records::new(records).map(|f| frame_text(&f)).collect();
            format!("CAN {}", frames.join(" "))
        }
        Message::Packet { payload } => match radio::Packet::parse(payload) {
            Some(p) => format!(
                "PACKET {} {} {} bytes {:02X?}",
                mv_deck::radio::name(p.radio),
                mhz_text(p.khz as i32),
                p.length,
                p.data
            ),
            None => "PACKET malformed".into(),
        },
        Message::Levels { payload } => match radio::Levels::parse(payload) {
            Some(l) => format!(
                "LEVELS {} from {}, {} points",
                mv_deck::radio::name(l.radio),
                mhz_text(l.first_khz as i32),
                l.values.len()
            ),
            None => "LEVELS malformed".into(),
        },
        Message::Tag { payload } => nfc::Tag::parse(payload).map_or_else(
            || "TAG malformed".into(),
            |t| {
                let uid = mv_deck::tags::hex(t.uid, ":");
                format!("TAG {} {uid} ATQA {:04X} SAK {:02X}", t.number, t.atqa, t.sak)
            },
        ),
        Message::TagMemory { payload } => nfc::Memory::parse(payload).map_or_else(
            || "TAG_MEMORY malformed".into(),
            |m| {
                let n = m.bytes.len();
                format!("TAG_MEMORY {}: {n} from {} of {}", m.number, m.first, m.total)
            },
        ),
        Message::Infrared { payload } => match infrared::Part::parse(payload) {
            Some(p) => format!(
                "INFRARED signal {} from {} of {}: {:?}",
                p.number,
                p.first,
                p.total,
                p.lengths().collect::<Vec<_>>()
            ),
            None => "INFRARED malformed".into(),
        },
        Message::Motion { motion: m } => format!(
            "MOTION {:?} mg {:.1?} °/s {:?} {:?}",
            m.acceleration,
            m.rotation
                .map(|v| f64::from(v) / f64::from(mv_deck::protocol::WireMotion::PER_DEGREE)),
            m.quality,
            m.calibration
        ),
        Message::Unknown { kind, payload } => {
            format!("UNKNOWN type {kind:#04x}, {} bytes", payload.len())
        }
    }
}

const USAGE: &str = "usage: linkmon [--frames] <device|file|->";

fn run() -> Result<(), String> {
    let mut args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let frames_only = args.first().is_some_and(|a| a == "--frames");
    if frames_only {
        args.remove(0);
    }
    if args.len() != 1 {
        return Err(USAGE.into());
    }
    let path = args.remove(0);
    let mut input: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(&path).map_err(|e| format!("open {}: {e}", path.to_string_lossy()))?)
    };
    let start = Instant::now();
    let (mut deframer, mut session) = (Deframer::default(), Session::default());
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut buf = [0u8; 4096];
    loop {
        let n = match input.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("read: {e}")),
        };
        let host_us = start.elapsed().as_micros() as u64;
        let mut lines = Vec::new();
        deframer.push(&buf[..n], |r| match r {
            Ok(f) if frames_only => {
                lines.push(format!(
                    "ticks {:>10}  seq {:>5}  {}",
                    f.ticks,
                    f.seq,
                    describe(&f.message)
                ));
                session.stats.frames += 1;
            }
            Ok(f) => {
                let seq = f.seq;
                session.frame(f, host_us, |e| match e {
                    Event::Data(t) => lines.push(format!(
                        "{:>10.3} s  seq {seq:>5}  {}",
                        t.device_us as f64 / 1e6,
                        describe(&t.message)
                    )),
                    Event::Epoch(ep) => lines.push(format!(
                        "--- new epoch: {} boot {:08x}",
                        ep.device.name(),
                        ep.boot_id
                    )),
                    Event::ClockReset => lines.push("--- clock reset without HELLO".into()),
                });
            }
            Err(e) => {
                lines.push(format!("!!! {e}"));
                session.error(e);
            }
        });
        for l in lines {
            writeln!(out, "{l}").map_err(|e| e.to_string())?;
        }
        out.flush().map_err(|e| e.to_string())?;
    }
    let s = session.stats;
    writeln!(
        out,
        "frames {} · lost {} · CRC errors {} · framing errors {} · out of order {} · unsynced {} · epochs {}",
        s.frames, s.lost_frames, s.crc_errors, s.framing_errors, s.out_of_order, s.unsynced, s.epochs
    )
    .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    if let Err(e) = run() {
        eprintln!("linkmon: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use mv_deck::protocol::{Calibration, Device, Quality};

    #[test]
    fn describes_messages_for_the_bench() {
        let s = describe(&Message::Sample {
            channel: 0,
            unit: Unit::Microvolt,
            quality: Quality::Valid,
            calibration: Calibration::Uncalibrated,
            value: 3_301_250,
        });
        assert_eq!(s, "SAMPLE ch0 3.3013 V Valid Uncalibrated");
        let h = describe(&Message::Hello {
            device: Device::RadioSensor,
            hw_rev: 3,
            firmware: [0, 1, 0],
            boot_id: 0xDEAD_BEEF,
            tick_hz: 1_000_000,
            capabilities: 6,
        });
        assert!(
            h.contains("ESP32") && h.contains("deadbeef") && h.contains("P03"),
            "{h}"
        );
        assert_eq!(
            describe(&Message::Heartbeat {
                flags: 1,
                dropped: 2
            }),
            "HEARTBEAT DEGRADED dropped 2"
        );
        assert_eq!(
            describe(&Message::Log {
                level: 2,
                text: "MCP23017 not responding".into()
            }),
            "LOG 2 MCP23017 not responding"
        );
    }
}
