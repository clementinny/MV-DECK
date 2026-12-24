//! Everything that arrives from outside, fed with damaged and random bytes:
//! radio packets, tags, serial lines, files and the controllers themselves.
//! Nothing here may panic, and nothing may grow without a limit. Debug
//! builds also stop at every arithmetic overflow.
use crate::hal::Devices;
use crate::link::Session;
use crate::protocol::{Deframer, Frame, Message};
use crate::sim::SimDevice;
use crate::*;

/// xorshift: the same bytes on every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.roll() % n.max(1) as u64) as usize
    }

    fn bytes(&mut self, most: usize) -> Vec<u8> {
        let n = self.below(most + 1);
        (0..n).map(|_| self.roll() as u8).collect()
    }

    /// Change, drop, double or cut a few bytes.
    fn damage(&mut self, good: &[u8]) -> Vec<u8> {
        let mut b = good.to_vec();
        for _ in 0..=self.below(4) {
            if b.is_empty() {
                break;
            }
            let k = self.below(b.len());
            match self.below(6) {
                0 => b[k] = self.roll() as u8,
                1 => b[k] ^= 1 << self.below(8),
                2 => {
                    b.remove(k);
                }
                3 => b.insert(k, [0, 0xFF, b'9', b'-', b',', b'\n'][self.below(6)]),
                4 => b.truncate(k),
                _ => {
                    let part = b[k..].to_vec();
                    b.extend(part);
                }
            }
        }
        b
    }
}

/// Real frames, their bodies damaged but the checksum right again: what a
/// controller with other firmware, or a bad one, could send.
#[test]
fn a_mad_controller_does_no_harm() {
    let mut dice = Dice(0x9E37_79B9_7F4A_7C15);
    let mut dev = SimDevice::new(5);
    let mut good = Vec::new();
    let mut ask = Devices::default();
    let (mut session, mut frames) = (Session::default(), Deframer::default());
    for k in 0..200u64 {
        let now = k * 50_000;
        let mut bytes = Vec::new();
        dev.advance(now, &mut bytes);
        frames.push(&bytes, |r| {
            if let Ok(f) = r {
                session.frame(f.clone(), now, |e| ask.ingest(&e, now));
                good.push(f);
            }
        });
        dev.receive(&ask.take_outbox());
    }
    assert!(good.len() > 100);
    let (mut session, mut frames) = (Session::default(), Deframer::default());
    let mut d = Devices::default();
    let mut understood = 0;
    for k in 0..60_000u64 {
        let now = k * 20_000;
        let mut f: Frame = good[dice.below(good.len())].clone();
        if dice.below(3) > 0 {
            f.message = wild(&mut dice, &f.message);
        }
        if dice.below(8) == 0 {
            f.seq = dice.roll() as u16;
            f.ticks = dice.roll() as u32;
        }
        let mut wire = f.encode();
        if dice.below(10) == 0 {
            wire = dice.damage(&wire);
        }
        frames.push(&wire, |r| match r {
            Ok(f) => {
                understood += 1;
                session.frame(f, now, |e| d.ingest(&e, now));
            }
            Err(e) => session.error(e),
        });
        d.tick(now);
        if k % 64 == 0 {
            let _ = (d.battery(), d.clock(now), d.armed(), session.state(now));
            for r in &d.radios {
                let _ = r.csv();
                assert!(r.packets.len() <= radio::PACKETS);
            }
        }
        // The simulated controller is as robust against its host.
        if k % 8 == 0 {
            dev.receive(&wire);
        }
        let _ = d.take_outbox();
    }
    assert!(understood > 40_000, "{understood}");
}

fn wild(dice: &mut Dice, m: &Message) -> Message {
    let extreme = [i32::MIN, i32::MAX, -1, 0, 1, dice.roll() as i32];
    let any = extreme[dice.below(extreme.len())];
    match m.clone() {
        Message::Sample {
            channel,
            unit,
            quality,
            calibration,
            ..
        } => Message::Sample {
            channel,
            unit,
            quality,
            calibration,
            value: any,
        },
        Message::State {
            subsystem,
            field,
            flags,
            ..
        } => Message::State {
            subsystem: if dice.below(4) == 0 {
                dice.roll() as u8
            } else {
                subsystem
            },
            field,
            flags,
            value: any,
        },
        Message::Packet { payload } => Message::Packet {
            payload: dice.damage(&payload),
        },
        m => m,
    }
}

#[test]
fn random_bytes_on_every_serial_line_do_no_harm() {
    let mut dice = Dice(77);
    let lines: [&[u8]; 5] = [
        b"$GPRMC,123519,A,4807.038,N,01131.000,E,022.4,084.4,230394,003.1,W*6A\r\n",
        b"$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47\r\n",
        b"$GPGSV,3,1,11,03,03,111,00,04,15,270,00,06,01,010,00,13,06,292,00*74\r\n",
        b"\x01\x03\x00\x00\x00\x0A\xC5\xCD",
        b"\x020A00123456C2\x03",
    ];
    let mut sky = gnss::Sky::default();
    let mut fix = nmea::Fix::default();
    let mut reader = tags::Rdm::default();
    for format in [
        terminal::Format::Text,
        terminal::Format::Hex,
        terminal::Format::Nmea,
        terminal::Format::Modbus,
    ] {
        let mut t = terminal::Terminal::default();
        t.set_format(format);
        for k in 0..6_000u64 {
            let b = if dice.below(3) == 0 {
                dice.bytes(60)
            } else {
                let line = lines[dice.below(lines.len())];
                dice.damage(line)
            };
            t.push(k * 10_000, false, &b);
            t.tick(k * 10_000 + 5_000);
            reader.push(k * 10_000, &b);
            let _ = terminal::plausibility(&b);
            // Any Modbus body, with a checksum that fits.
            let mut body = dice.bytes(12);
            if body.len() > 1 {
                body[1] = [1, 3, 5, 6, 15, 16, 0x83][dice.below(7)];
            }
            t.push(k * 10_000 + 1, dice.below(2) == 0, &modbus::encode(&body));
            // With a checksum that fits, the fields themselves are wild.
            let body: Vec<u8> = b
                .iter()
                .copied()
                .filter(|c| (32..127).contains(c))
                .collect();
            let body = body.split(|c| *c == b'*').next().unwrap_or(&[]);
            let body = body.strip_prefix(b"$").unwrap_or(body);
            let sum = body.iter().fold(0, |a, c| a ^ c);
            let mut whole = b"$".to_vec();
            whole.extend(body);
            whole.extend(format!("*{sum:02X}").bytes());
            if let Ok(f) = nmea::sentence(&whole) {
                fix.update(&f);
                sky.update(&f, k);
                let _ = (fix.unix(), sky.satellites(k), sky.mode(k));
            }
        }
        let _ = t.csv();
    }
}

#[test]
fn hostile_tags_and_files_do_no_harm() {
    let mut dice = Dice(4_242);
    let tag: &[u8] =
        b"\x03\x1B\x91\x01\x0B\x55\x04example.org\x51\x01\x08\x54\x02enHello\xFE\x00\x00";
    let remote = "Filetype: IR signals file\nVersion: 1\n#\nname: Power\ntype: parsed\n\
        protocol: NEC\naddress: 04 00 00 00\ncommand: 08 00 00 00\n#\nname: Raw\ntype: raw\n\
        frequency: 38000\nduty_cycle: 0.330000\ndata: 9000 4500 560 560 560 1690\n";
    let texts: [&[u8]; 6] = [
        remote.as_bytes(),
        b" :02\\:00\\:00\\:00\\:00\\:01:Test home:2412 MHz:1:78:WPA1 WPA2:wlan0\n",
        b"time,item,kind,reference,raw,error,compared_with\n5,ohms-2,again,5000000,5050000,1.0,x\n",
        b"function,range,reference,raw,time\n1,0,5000000,5050000,99\n4,1,10000000,9950300,5\n",
        b"ms,mv,received\n0,3300,1\n10,3290,0\n4294967295,65535,1\n",
        b"MV-DECK 41",
    ];
    let program = update::practice([1, 2, 3], 600);
    for k in 0..40_000 {
        let m = if k % 4 == 0 {
            dice.bytes(80)
        } else {
            dice.damage(tag)
        };
        let _ = tags::contents(&m);
        for r in tags::records(&m).unwrap_or_default() {
            assert!(tags::line(&r).len() < 2_000);
        }
        let file = texts[dice.below(texts.len())];
        let bytes = dice.damage(file);
        let text = String::from_utf8_lossy(&bytes);
        if let Some((keys, _)) = infrared::parse(&text) {
            for key in &keys {
                let s = key.signal(k % 2 == 0);
                let _ = (s.code(), s.sendable());
                if s.sendable() {
                    let _ = s.requests();
                }
            }
            let _ = infrared::file(&keys);
        }
        for n in wifi::parse(&text).0 {
            let _ = (n.band(), n.safety());
        }
        let (book, _) = calbook::Book::parse(&text);
        for i in book.items() {
            let _ = (book.drift(i), book.latest(i));
        }
        let (cal, _) = meter_cal::MeterCal::parse(&text);
        let _ = cal.apply(1, 0, i32::MAX);
        let _ = linktest::numbered(&text);
        let file = dice.damage(&program);
        assert!(file == program || update::Image::read(file).is_err());
        let r = Reader::new(&bytes[..]);
        for x in r {
            if x.is_err() {
                break;
            }
        }
    }
}
