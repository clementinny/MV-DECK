//! Host-side view of the controller wire format.
//!
//! The format itself lives in the `mv-deck-protocol` crate, the same code
//! the firmware links. This module adds owned message types and
//! `Vec`-based helpers that are convenient on Linux. See `docs/protocol.md`.
use mv_deck_protocol as wire;

pub use wire::{
    can, capability, channel, clock, command, crc16, field, haptic, infrared, level, lights, meter,
    module, nfc, onair, panel_usb, power, radio, state_flag, status, subsystem, tone, transmit,
    update, Calibration, Device, EncodeError, FrameError, Motion as WireMotion, Quality, Unit,
    HEADER_LEN, MAX_BODY, MAX_ENCODED, MAX_PAYLOAD, MAX_WIRE, VERSION,
};

/// COBS-encode `data` and append it to `out`, without a delimiter.
pub fn cobs_encode(data: &[u8], out: &mut Vec<u8>) {
    let mut buf = vec![0u8; data.len() + data.len() / 254 + 2];
    let n = wire::cobs_encode(data, &mut buf).expect("buffer sized for worst case");
    out.extend_from_slice(&buf[..n]);
}

pub use wire::cobs_decode;

/// An owned message, convertible to and from the wire crate's borrowed form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Hello {
        device: Device,
        hw_rev: u8,
        firmware: [u8; 3],
        boot_id: u32,
        tick_hz: u32,
        capabilities: u32,
    },
    Heartbeat {
        flags: u8,
        dropped: u32,
    },
    Sample {
        channel: u8,
        unit: Unit,
        quality: Quality,
        calibration: Calibration,
        value: i32,
    },
    Report {
        link: u8,
        received: bool,
        node_seq: Option<u16>,
    },
    Request {
        correlation: u16,
        command: u8,
        args: Vec<u8>,
    },
    Ack {
        correlation: u16,
        status: u8,
    },
    State {
        subsystem: u8,
        field: u8,
        flags: u8,
        value: i32,
    },
    Log {
        level: u8,
        text: String,
    },
    /// CAN frames as [`can::Records`].
    Can {
        records: Vec<u8>,
    },
    /// The payload of a [`radio::Packet`].
    Packet {
        payload: Vec<u8>,
    },
    /// The payload of [`radio::Levels`].
    Levels {
        payload: Vec<u8>,
    },
    Motion {
        motion: WireMotion,
    },
    /// The payload of an [`nfc::Tag`].
    Tag {
        payload: Vec<u8>,
    },
    /// The payload of an [`nfc::Memory`].
    TagMemory {
        payload: Vec<u8>,
    },
    /// The payload of an [`infrared::Part`].
    Infrared {
        payload: Vec<u8>,
    },
    Unknown {
        kind: u8,
        payload: Vec<u8>,
    },
}

impl Message {
    pub fn kind(&self) -> u8 {
        self.as_wire().kind()
    }

    /// Borrow as the wire crate's message.
    pub fn as_wire(&self) -> wire::Message<'_> {
        match self {
            Self::Hello {
                device,
                hw_rev,
                firmware,
                boot_id,
                tick_hz,
                capabilities,
            } => wire::Message::Hello {
                device: *device,
                hw_rev: *hw_rev,
                firmware: *firmware,
                boot_id: *boot_id,
                tick_hz: *tick_hz,
                capabilities: *capabilities,
            },
            Self::Heartbeat { flags, dropped } => wire::Message::Heartbeat {
                flags: *flags,
                dropped: *dropped,
            },
            Self::Sample {
                channel,
                unit,
                quality,
                calibration,
                value,
            } => wire::Message::Sample {
                channel: *channel,
                unit: *unit,
                quality: *quality,
                calibration: *calibration,
                value: *value,
            },
            Self::Report {
                link,
                received,
                node_seq,
            } => wire::Message::Report {
                link: *link,
                received: *received,
                node_seq: *node_seq,
            },
            Self::Request {
                correlation,
                command,
                args,
            } => wire::Message::Request {
                correlation: *correlation,
                command: *command,
                args,
            },
            Self::Ack {
                correlation,
                status,
            } => wire::Message::Ack {
                correlation: *correlation,
                status: *status,
            },
            Self::State {
                subsystem,
                field,
                flags,
                value,
            } => wire::Message::State {
                subsystem: *subsystem,
                field: *field,
                flags: *flags,
                value: *value,
            },
            Self::Log { level, text } => wire::Message::Log {
                level: *level,
                text: text.as_bytes(),
            },
            Self::Can { records } => wire::Message::Can { records },
            Self::Packet { payload } => radio::Packet::parse(payload).map_or(
                wire::Message::Unknown {
                    kind: 0x14,
                    payload,
                },
                |packet| wire::Message::Packet { packet },
            ),
            Self::Levels { payload } => radio::Levels::parse(payload).map_or(
                wire::Message::Unknown {
                    kind: 0x15,
                    payload,
                },
                |levels| wire::Message::Levels { levels },
            ),
            Self::Motion { motion } => wire::Message::Motion { motion: *motion },
            Self::Tag { payload } => nfc::Tag::parse(payload).map_or(
                wire::Message::Unknown {
                    kind: 0x18,
                    payload,
                },
                |tag| wire::Message::Tag { tag },
            ),
            Self::TagMemory { payload } => nfc::Memory::parse(payload).map_or(
                wire::Message::Unknown {
                    kind: 0x19,
                    payload,
                },
                |part| wire::Message::TagMemory { part },
            ),
            Self::Infrared { payload } => infrared::Part::parse(payload).map_or(
                wire::Message::Unknown {
                    kind: 0x17,
                    payload,
                },
                |part| wire::Message::Infrared { part },
            ),
            Self::Unknown { kind, payload } => wire::Message::Unknown {
                kind: *kind,
                payload,
            },
        }
    }
}

impl From<wire::Message<'_>> for Message {
    fn from(m: wire::Message<'_>) -> Self {
        match m {
            wire::Message::Hello {
                device,
                hw_rev,
                firmware,
                boot_id,
                tick_hz,
                capabilities,
            } => Self::Hello {
                device,
                hw_rev,
                firmware,
                boot_id,
                tick_hz,
                capabilities,
            },
            wire::Message::Heartbeat { flags, dropped } => Self::Heartbeat { flags, dropped },
            wire::Message::Sample {
                channel,
                unit,
                quality,
                calibration,
                value,
            } => Self::Sample {
                channel,
                unit,
                quality,
                calibration,
                value,
            },
            wire::Message::Report {
                link,
                received,
                node_seq,
            } => Self::Report {
                link,
                received,
                node_seq,
            },
            wire::Message::Request {
                correlation,
                command,
                args,
            } => Self::Request {
                correlation,
                command,
                args: args.to_vec(),
            },
            wire::Message::Ack {
                correlation,
                status,
            } => Self::Ack {
                correlation,
                status,
            },
            wire::Message::State {
                subsystem,
                field,
                flags,
                value,
            } => Self::State {
                subsystem,
                field,
                flags,
                value,
            },
            wire::Message::Log { level, text } => Self::Log {
                level,
                text: String::from_utf8_lossy(text).into_owned(),
            },
            wire::Message::Packet { packet } => Self::Packet {
                payload: packet.write(&mut [0; MAX_PAYLOAD]).to_vec(),
            },
            wire::Message::Levels { levels } => Self::Levels {
                payload: levels.write(&mut [0; MAX_PAYLOAD]).to_vec(),
            },
            wire::Message::Can { records } => Self::Can {
                records: records.to_vec(),
            },
            wire::Message::Motion { motion } => Self::Motion { motion },
            wire::Message::Tag { tag } => Self::Tag {
                payload: tag.write(&mut [0; MAX_PAYLOAD]).to_vec(),
            },
            wire::Message::TagMemory { part } => Self::TagMemory {
                payload: part.write(&mut [0; MAX_PAYLOAD]).to_vec(),
            },
            wire::Message::Infrared { part } => Self::Infrared {
                payload: part.write(&mut [0; MAX_PAYLOAD]).to_vec(),
            },
            wire::Message::Unknown { kind, payload } => Self::Unknown {
                kind,
                payload: payload.to_vec(),
            },
        }
    }
}

/// An owned frame. `ticks` is the sender's monotonic clock at send time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub seq: u16,
    pub ticks: u32,
    pub message: Message,
}

impl Frame {
    pub fn as_wire(&self) -> wire::Frame<'_> {
        wire::Frame {
            seq: self.seq,
            ticks: self.ticks,
            message: self.message.as_wire(),
        }
    }

    /// Full wire bytes: COBS-encoded body followed by the 0x00 delimiter.
    /// Panics if the payload exceeds [`MAX_PAYLOAD`].
    pub fn encode(&self) -> Vec<u8> {
        let mut out = [0u8; MAX_WIRE];
        let n = self
            .as_wire()
            .encode(&mut out)
            .unwrap_or_else(|e| panic!("payload exceeds {MAX_PAYLOAD} bytes: {e:?}"));
        out[..n].to_vec()
    }

    /// Decode one body after COBS decoding.
    pub fn decode_body(body: &[u8]) -> Result<Self, FrameError> {
        wire::Frame::decode_body(body).map(Self::from)
    }
}

impl From<wire::Frame<'_>> for Frame {
    fn from(f: wire::Frame<'_>) -> Self {
        Self {
            seq: f.seq,
            ticks: f.ticks,
            message: f.message.into(),
        }
    }
}

/// Splits a byte stream into owned frames, using the wire crate's deframer.
#[derive(Default)]
pub struct Deframer(wire::Deframer);

impl Deframer {
    pub fn push(&mut self, bytes: &[u8], mut emit: impl FnMut(Result<Frame, FrameError>)) {
        self.0.push(bytes, |r| emit(r.map(Frame::from)));
    }

    /// Bytes held for an unfinished frame.
    pub fn pending(&self) -> usize {
        self.0.pending()
    }
}

/// Lowercase hex with spaces, for logs and golden vectors.
pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        s.split_whitespace()
            .map(|h| u8::from_str_radix(h, 16).unwrap())
            .collect()
    }

    fn decode_all(bytes: &[u8]) -> Vec<Result<Frame, FrameError>> {
        let mut d = Deframer::default();
        let mut out = Vec::new();
        d.push(bytes, |r| out.push(r));
        out
    }

    /// Golden vectors shared with firmware. Changing one is a wire change.
    pub(crate) fn golden() -> Vec<(&'static str, Frame, &'static str)> {
        vec![
            (
                "HELLO from simulator",
                Frame {
                    seq: 0,
                    ticks: 0,
                    message: Message::Hello {
                        device: Device::Simulator,
                        hw_rev: 3,
                        firmware: [0, 1, 0],
                        boot_id: 0x1234_5678,
                        tick_hz: 1_000_000,
                        capabilities: 0x0000_0003,
                    },
                },
                "03 01 01 01 01 01 01 01 03 7f 03 02 01 01 08 78 56 34 12 40 42 0f 02 03 01 01 03 77 44 00",
            ),
            (
                "SAMPLE 3.300 V on channel 0",
                Frame {
                    seq: 1,
                    ticks: 100_000,
                    message: Message::Sample {
                        channel: 0,
                        unit: Unit::Microvolt,
                        quality: Quality::Valid,
                        calibration: Calibration::Synthetic,
                        value: 3_300_000,
                    },
                },
                "04 01 10 01 04 a0 86 01 01 02 01 05 03 a0 5a 32 03 e2 62 00",
            ),
            (
                "REPORT missed, node sequence unknown",
                Frame {
                    seq: 2,
                    ticks: 1_400_000,
                    message: Message::Report {
                        link: 0,
                        received: false,
                        node_seq: None,
                    },
                },
                "04 01 11 02 04 c0 5c 15 01 01 05 ff ff 55 23 00",
            ),
            (
                "STATE DC supply voltage setpoint 5 V, writable",
                Frame {
                    seq: 3,
                    ticks: 1_500_000,
                    message: Message::State {
                        subsystem: subsystem::DC_SUPPLY,
                        field: field::dc::VOLTAGE_SET,
                        flags: state_flag::WRITABLE,
                        value: 5_000_000,
                    },
                },
                "04 01 12 03 04 60 e3 16 04 01 02 01 04 40 4b 4c 03 19 ae 00",
            ),
            (
                "CAN frame 0x123 and a remote request for 0x18DA10F1",
                Frame {
                    seq: 4,
                    ticks: 1_600_000,
                    message: Message::Can {
                        records: vec![0x23, 1, 0, 0, 2, 0xAB, 0, 0xF1, 0x10, 0xDA, 0xD8, 8],
                    },
                },
                "04 01 13 04 01 03 6a 18 03 23 01 01 03 02 ab 08 f1 10 da d8 08 6f 02 00",
            ),
        ]
    }

    #[test]
    fn host_vectors_match_the_wire_crate() {
        let ours: Vec<String> = golden().into_iter().map(|g| g.2.to_owned()).collect();
        let theirs: Vec<String> = mv_deck_protocol::golden::ALL
            .iter()
            .map(|(f, bytes)| {
                assert_eq!(Frame::from(*f).encode(), *bytes);
                hex(bytes)
            })
            .collect();
        assert_eq!(ours, theirs);
    }

    #[test]
    fn crc_check_value() {
        assert_eq!(crc16(b"123456789"), 0x29B1);
    }

    #[test]
    fn cobs_round_trips_edge_cases() {
        let cases: Vec<Vec<u8>> = vec![
            vec![],
            vec![0],
            vec![0, 0],
            vec![1, 0, 2],
            (1..=254).collect(),
            (0..=255).collect(),
            vec![0xAB; 600],
        ];
        for c in cases {
            let mut enc = Vec::new();
            cobs_encode(&c, &mut enc);
            assert!(!enc.contains(&0), "{c:?}");
            let mut out = vec![0; 1024];
            let n = cobs_decode(&enc, &mut out).unwrap();
            assert_eq!(&out[..n], &c[..]);
        }
        // Published reference vectors.
        for (raw, cobs) in [
            (&[][..], &[0x01][..]),
            (&[0x00][..], &[0x01, 0x01][..]),
            (&[0x00, 0x00][..], &[0x01, 0x01, 0x01][..]),
            (
                &[0x11, 0x22, 0x00, 0x33][..],
                &[0x03, 0x11, 0x22, 0x02, 0x33][..],
            ),
            (
                &[0x11, 0x22, 0x33, 0x44][..],
                &[0x05, 0x11, 0x22, 0x33, 0x44][..],
            ),
            (
                &[0x11, 0x00, 0x00, 0x00][..],
                &[0x02, 0x11, 0x01, 0x01, 0x01][..],
            ),
        ] {
            let mut enc = Vec::new();
            cobs_encode(raw, &mut enc);
            assert_eq!(enc, cobs, "{raw:?}");
        }
        let block: Vec<u8> = (1..=254).collect();
        let mut enc = Vec::new();
        cobs_encode(&block, &mut enc);
        assert_eq!((enc[0], enc.len()), (0xFF, 255));
    }

    #[test]
    fn golden_vectors_encode_and_decode() {
        for (name, frame, wire) in golden() {
            let bytes = frame.encode();
            assert_eq!(hex(&bytes), wire, "{name}");
            let got = decode_all(&unhex(wire));
            assert_eq!(got, vec![Ok(frame)], "{name}");
        }
    }

    #[test]
    fn every_message_round_trips() {
        let messages = [
            Message::Heartbeat {
                flags: 1,
                dropped: 7,
            },
            Message::Report {
                link: 2,
                received: true,
                node_seq: Some(0),
            },
            Message::Request {
                correlation: 9,
                command: 1,
                args: vec![0, 1, 2],
            },
            Message::Ack {
                correlation: 9,
                status: 0,
            },
            Message::Log {
                level: 2,
                text: "brownout".into(),
            },
            Message::Unknown {
                kind: 0x55,
                payload: vec![0, 0, 0],
            },
            Message::Sample {
                channel: 1,
                unit: Unit::Microamp,
                quality: Quality::NotReady,
                calibration: Calibration::Uncalibrated,
                value: -42,
            },
        ];
        for m in messages {
            let f = Frame {
                seq: 0xFFFF,
                ticks: u32::MAX,
                message: m,
            };
            assert_eq!(decode_all(&f.encode()), vec![Ok(f.clone())]);
        }
    }

    #[test]
    fn handles_partial_reads_and_concatenation() {
        let mut stream = Vec::new();
        let frames: Vec<Frame> = golden().into_iter().map(|g| g.1).collect();
        for f in &frames {
            stream.extend(f.encode());
        }
        // One byte at a time.
        let mut d = Deframer::default();
        let mut got = Vec::new();
        for b in &stream {
            d.push(std::slice::from_ref(b), |r| got.push(r.unwrap()));
        }
        assert_eq!(got, frames);
        // All at once, with idle delimiters between frames.
        let mut padded = vec![0, 0];
        for f in &frames {
            padded.extend(f.encode());
            padded.push(0);
        }
        let got: Vec<_> = decode_all(&padded)
            .into_iter()
            .map(Result::unwrap)
            .collect();
        assert_eq!(got, frames);
    }

    #[test]
    fn corruption_is_detected_and_stream_recovers() {
        let frames: Vec<Frame> = golden().into_iter().map(|g| g.1).collect();
        let mut stream = frames[0].encode();
        let start = stream.len();
        stream.extend(frames[1].encode());
        stream[start + 6] ^= 0x10; // flip a payload bit in frame 2
        stream.extend(frames[2].encode());
        let got = decode_all(&stream);
        assert_eq!(got.len(), 3);
        assert_eq!(got[0], Ok(frames[0].clone()));
        assert!(matches!(
            got[1],
            Err(FrameError::Crc) | Err(FrameError::Cobs)
        ));
        assert_eq!(got[2], Ok(frames[2].clone()));
    }

    #[test]
    fn oversized_and_garbage_input_is_bounded() {
        let mut stream = vec![0x55; 5000];
        stream.push(0);
        stream.extend(golden()[1].1.encode());
        let got = decode_all(&stream);
        assert_eq!(got[0], Err(FrameError::TooLong));
        assert_eq!(got[1], Ok(golden()[1].1.clone()));
        assert!(std::mem::size_of::<Deframer>() <= MAX_ENCODED + 32);
    }

    #[test]
    fn rejects_short_wrong_version_and_bad_length() {
        let enc = |body: &[u8]| {
            let mut b = body.to_vec();
            b.extend(crc16(body).to_le_bytes());
            let mut out = Vec::new();
            cobs_encode(&b, &mut out);
            out.push(0);
            out
        };
        assert_eq!(decode_all(&enc(&[1, 2, 3])), vec![Err(FrameError::Short)]);
        assert_eq!(
            decode_all(&enc(&[2, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])),
            vec![Err(FrameError::Version(2))]
        );
        assert_eq!(
            decode_all(&enc(&[1, 0x10, 0, 0, 0, 0, 0, 0, 1, 2])),
            vec![Err(FrameError::Length { kind: 0x10 })]
        );
        assert_eq!(
            decode_all(&enc(&[1, 0x11, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0])),
            vec![Err(FrameError::Length { kind: 0x11 })]
        );
        // A bare 0x00 code byte inside a block is malformed COBS.
        assert_eq!(decode_all(&[3, 1, 0]), vec![Err(FrameError::Cobs)]);
    }

    #[test]
    fn largest_payload_fits() {
        let f = Frame {
            seq: 0,
            ticks: 0,
            message: Message::Log {
                level: 0,
                text: "x".repeat(MAX_PAYLOAD - 1),
            },
        };
        let bytes = f.encode();
        assert!(bytes.len() <= MAX_ENCODED + 1);
        assert_eq!(decode_all(&bytes), vec![Ok(f)]);
    }
}
