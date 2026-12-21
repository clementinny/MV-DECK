//! Wire format for the controller links, draft wire version 1.
//!
//! Every frame is `COBS(body) 0x00`. The body is
//! `version u8 · type u8 · seq u16 · ticks u32 · payload · crc u16`, all
//! little-endian. The CRC is CRC-16/CCITT-FALSE over everything before it.
//! See `docs/protocol.md` for semantics; this module is the reference codec.
use std::fmt;

/// Wire version carried in every frame. Incompatible changes increment it.
pub const VERSION: u8 = 1;
/// Largest decoded body, header and CRC included.
pub const MAX_BODY: usize = 128;
/// Header bytes before the payload.
pub const HEADER_LEN: usize = 8;
/// Largest payload.
pub const MAX_PAYLOAD: usize = MAX_BODY - HEADER_LEN - 2;
/// Largest encoded frame, delimiter excluded.
pub const MAX_ENCODED: usize = MAX_BODY + MAX_BODY.div_ceil(254);

/// CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF, no reflection, no xorout.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Consistent Overhead Byte Stuffing. Appends to `out`; adds no delimiter.
pub fn cobs_encode(data: &[u8], out: &mut Vec<u8>) {
    let mut code_at = out.len();
    out.push(0);
    let mut code = 1u8;
    for (i, &b) in data.iter().enumerate() {
        if b == 0 {
            out[code_at] = code;
            code_at = out.len();
            out.push(0);
            code = 1;
            continue;
        }
        out.push(b);
        code += 1;
        // A full block of 254 data bytes ends without an implied zero.
        if code == 0xFF && i + 1 < data.len() {
            out[code_at] = code;
            code_at = out.len();
            out.push(0);
            code = 1;
        }
    }
    out[code_at] = code;
}

/// Decode one COBS block (no delimiter) into `out`. Returns the length.
pub fn cobs_decode(data: &[u8], out: &mut [u8]) -> Result<usize, FrameError> {
    let mut i = 0;
    let mut n = 0;
    while i < data.len() {
        let code = data[i];
        if code == 0 {
            return Err(FrameError::Cobs);
        }
        let end = i + code as usize;
        if end > data.len() {
            return Err(FrameError::Cobs);
        }
        for &b in &data[i + 1..end] {
            if b == 0 {
                return Err(FrameError::Cobs);
            }
            *out.get_mut(n).ok_or(FrameError::TooLong)? = b;
            n += 1;
        }
        i = end;
        if code != 0xFF && i < data.len() {
            *out.get_mut(n).ok_or(FrameError::TooLong)? = 0;
            n += 1;
        }
    }
    Ok(n)
}

/// Which controller sent a HELLO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Panel,
    RadioSensor,
    Simulator,
    Other(u8),
}

impl Device {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Panel,
            2 => Self::RadioSensor,
            0x7F => Self::Simulator,
            x => Self::Other(x),
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Self::Panel => 1,
            Self::RadioSensor => 2,
            Self::Simulator => 0x7F,
            Self::Other(x) => x,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Panel => "Panel controller (RP2040)",
            Self::RadioSensor => "Radio and sensor controller (ESP32)",
            Self::Simulator => "Simulated controller",
            Self::Other(_) => "Unknown controller",
        }
    }
}

/// Physical unit of a SAMPLE value. Values are integers in micro-units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Microvolt,
    Microamp,
    Micrometre,
    MilliCelsius,
    Other(u8),
}

impl Unit {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Microvolt,
            2 => Self::Microamp,
            3 => Self::Micrometre,
            4 => Self::MilliCelsius,
            x => Self::Other(x),
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Self::Microvolt => 1,
            Self::Microamp => 2,
            Self::Micrometre => 3,
            Self::MilliCelsius => 4,
            Self::Other(x) => x,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Valid,
    OutOfRange,
    SensorError,
    NotReady,
    Other(u8),
}

impl Quality {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Valid,
            1 => Self::OutOfRange,
            2 => Self::SensorError,
            3 => Self::NotReady,
            x => Self::Other(x),
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Self::Valid => 0,
            Self::OutOfRange => 1,
            Self::SensorError => 2,
            Self::NotReady => 3,
            Self::Other(x) => x,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Calibration {
    Uncalibrated,
    Factory,
    User,
    Synthetic,
    Other(u8),
}

impl Calibration {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Uncalibrated,
            1 => Self::Factory,
            2 => Self::User,
            3 => Self::Synthetic,
            x => Self::Other(x),
        }
    }

    fn to_u8(self) -> u8 {
        match self {
            Self::Uncalibrated => 0,
            Self::Factory => 1,
            Self::User => 2,
            Self::Synthetic => 3,
            Self::Other(x) => x,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// First frame after boot and the answer to GET_HELLO.
    Hello {
        device: Device,
        hw_rev: u8,
        firmware: [u8; 3],
        boot_id: u32,
        tick_hz: u32,
        capabilities: u32,
    },
    /// Sent at least every 500 ms. `dropped` counts frames the device could
    /// not queue since boot.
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
    /// One expected report opportunity on a radio link.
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
    Log {
        level: u8,
        text: String,
    },
    /// A type this build does not know. Counted and ignored.
    Unknown {
        kind: u8,
        payload: Vec<u8>,
    },
}

impl Message {
    pub fn kind(&self) -> u8 {
        match self {
            Self::Hello { .. } => 0x01,
            Self::Heartbeat { .. } => 0x02,
            Self::Sample { .. } => 0x10,
            Self::Report { .. } => 0x11,
            Self::Request { .. } => 0x20,
            Self::Ack { .. } => 0x21,
            Self::Log { .. } => 0x30,
            Self::Unknown { kind, .. } => *kind,
        }
    }

    fn write_payload(&self, out: &mut Vec<u8>) {
        match self {
            Self::Hello {
                device,
                hw_rev,
                firmware,
                boot_id,
                tick_hz,
                capabilities,
            } => {
                out.extend([
                    device.to_u8(),
                    *hw_rev,
                    firmware[0],
                    firmware[1],
                    firmware[2],
                    0,
                ]);
                out.extend(boot_id.to_le_bytes());
                out.extend(tick_hz.to_le_bytes());
                out.extend(capabilities.to_le_bytes());
            }
            Self::Heartbeat { flags, dropped } => {
                out.push(*flags);
                out.extend(dropped.to_le_bytes());
            }
            Self::Sample {
                channel,
                unit,
                quality,
                calibration,
                value,
            } => {
                out.extend([*channel, unit.to_u8(), quality.to_u8(), calibration.to_u8()]);
                out.extend(value.to_le_bytes());
            }
            Self::Report {
                link,
                received,
                node_seq,
            } => {
                out.extend([*link, u8::from(*received)]);
                out.extend(node_seq.unwrap_or(0xFFFF).to_le_bytes());
            }
            Self::Request {
                correlation,
                command,
                args,
            } => {
                out.extend(correlation.to_le_bytes());
                out.push(*command);
                out.extend(args);
            }
            Self::Ack {
                correlation,
                status,
            } => {
                out.extend(correlation.to_le_bytes());
                out.push(*status);
            }
            Self::Log { level, text } => {
                out.push(*level);
                out.extend(text.as_bytes());
            }
            Self::Unknown { payload, .. } => out.extend(payload),
        }
    }

    fn parse(kind: u8, p: &[u8]) -> Result<Self, FrameError> {
        let u16_at = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]);
        let u32_at = |i: usize| u32::from_le_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]);
        let need = |n: usize| {
            if p.len() == n {
                Ok(())
            } else {
                Err(FrameError::Length { kind })
            }
        };
        Ok(match kind {
            0x01 => {
                need(18)?;
                Self::Hello {
                    device: Device::from_u8(p[0]),
                    hw_rev: p[1],
                    firmware: [p[2], p[3], p[4]],
                    boot_id: u32_at(6),
                    tick_hz: u32_at(10),
                    capabilities: u32_at(14),
                }
            }
            0x02 => {
                need(5)?;
                Self::Heartbeat {
                    flags: p[0],
                    dropped: u32_at(1),
                }
            }
            0x10 => {
                need(8)?;
                Self::Sample {
                    channel: p[0],
                    unit: Unit::from_u8(p[1]),
                    quality: Quality::from_u8(p[2]),
                    calibration: Calibration::from_u8(p[3]),
                    value: u32_at(4) as i32,
                }
            }
            0x11 => {
                need(4)?;
                let outcome = match p[1] {
                    0 => false,
                    1 => true,
                    _ => return Err(FrameError::Length { kind }),
                };
                let seq = u16_at(2);
                Self::Report {
                    link: p[0],
                    received: outcome,
                    node_seq: (seq != 0xFFFF).then_some(seq),
                }
            }
            0x20 => {
                if p.len() < 3 {
                    return Err(FrameError::Length { kind });
                }
                Self::Request {
                    correlation: u16_at(0),
                    command: p[2],
                    args: p[3..].to_vec(),
                }
            }
            0x21 => {
                need(3)?;
                Self::Ack {
                    correlation: u16_at(0),
                    status: p[2],
                }
            }
            0x30 => {
                if p.is_empty() {
                    return Err(FrameError::Length { kind });
                }
                Self::Log {
                    level: p[0],
                    text: String::from_utf8_lossy(&p[1..]).into_owned(),
                }
            }
            _ => Self::Unknown {
                kind,
                payload: p.to_vec(),
            },
        })
    }
}

/// A decoded frame. `ticks` is the sender's monotonic clock at send time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub seq: u16,
    pub ticks: u32,
    pub message: Message,
}

impl Frame {
    /// Full wire bytes: COBS-encoded body followed by the 0x00 delimiter.
    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(MAX_BODY);
        body.push(VERSION);
        body.push(self.message.kind());
        body.extend(self.seq.to_le_bytes());
        body.extend(self.ticks.to_le_bytes());
        self.message.write_payload(&mut body);
        assert!(
            body.len() + 2 <= MAX_BODY,
            "payload exceeds {MAX_PAYLOAD} bytes"
        );
        let crc = crc16(&body);
        body.extend(crc.to_le_bytes());
        let mut out = Vec::with_capacity(MAX_ENCODED + 1);
        cobs_encode(&body, &mut out);
        out.push(0);
        out
    }

    /// Decode one body after COBS decoding.
    pub fn decode_body(body: &[u8]) -> Result<Self, FrameError> {
        if body.len() < HEADER_LEN + 2 {
            return Err(FrameError::Short);
        }
        let (data, crc) = body.split_at(body.len() - 2);
        if crc16(data) != u16::from_le_bytes([crc[0], crc[1]]) {
            return Err(FrameError::Crc);
        }
        if data[0] != VERSION {
            return Err(FrameError::Version(data[0]));
        }
        Ok(Self {
            seq: u16::from_le_bytes([data[2], data[3]]),
            ticks: u32::from_le_bytes([data[4], data[5], data[6], data[7]]),
            message: Message::parse(data[1], &data[HEADER_LEN..])?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Malformed COBS block.
    Cobs,
    /// More than [`MAX_ENCODED`] bytes before a delimiter.
    TooLong,
    /// Fewer bytes than a header and CRC.
    Short,
    Crc,
    /// A wire version this build does not speak.
    Version(u8),
    /// Payload length or field value invalid for a known type.
    Length {
        kind: u8,
    },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cobs => write!(f, "malformed COBS"),
            Self::TooLong => write!(f, "frame longer than {MAX_ENCODED} bytes"),
            Self::Short => write!(f, "frame shorter than header and CRC"),
            Self::Crc => write!(f, "CRC mismatch"),
            Self::Version(v) => write!(f, "unsupported wire version {v}"),
            Self::Length { kind } => write!(f, "invalid payload for type 0x{kind:02x}"),
        }
    }
}

/// Splits a byte stream into frames. Memory is fixed: one encoded frame.
/// After an error it resynchronises at the next 0x00.
pub struct Deframer {
    buf: [u8; MAX_ENCODED],
    len: usize,
    overflow: bool,
}

impl Default for Deframer {
    fn default() -> Self {
        Self {
            buf: [0; MAX_ENCODED],
            len: 0,
            overflow: false,
        }
    }
}

impl Deframer {
    /// Feed bytes in any chunking; `emit` receives each frame or error.
    pub fn push(&mut self, bytes: &[u8], mut emit: impl FnMut(Result<Frame, FrameError>)) {
        for &b in bytes {
            if b != 0 {
                if self.len == MAX_ENCODED {
                    self.overflow = true;
                } else {
                    self.buf[self.len] = b;
                    self.len += 1;
                }
                continue;
            }
            let (len, overflow) = (self.len, self.overflow);
            self.len = 0;
            self.overflow = false;
            if overflow {
                emit(Err(FrameError::TooLong));
            } else if len > 0 {
                let mut body = [0u8; MAX_BODY];
                emit(
                    cobs_decode(&self.buf[..len], &mut body)
                        .and_then(|n| Frame::decode_body(&body[..n])),
                );
            }
            // Empty frames (repeated delimiters) are idle fill and ignored.
        }
    }

    /// Bytes held for an unfinished frame.
    pub fn pending(&self) -> usize {
        self.len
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
        ]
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
