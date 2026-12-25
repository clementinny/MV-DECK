//! The image sensors that are sold on an ESP32-S3-CAM board, and the register
//! values that each needs for a JPEG picture.
use crate::tables::*;
use embedded_hal::i2c::I2c;

/// Register and value. A register of [`WAIT`] is a pause in milliseconds.
pub type Writes = &'static [(u16, u16)];
pub const WAIT: u16 = 0xFFFF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sensor {
    Ov2640,
    Ov3660,
    Ov5640,
}

/// The three picture sizes that the camera offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// 640 × 480
    Small,
    /// 1024 × 768
    Middle,
    /// 1600 × 1200
    Large,
}

impl Size {
    pub const ALL: [Self; 3] = [Self::Small, Self::Middle, Self::Large];

    pub const fn pixels(self) -> (u16, u16) {
        match self {
            Self::Small => (640, 480),
            Self::Middle => (1024, 768),
            Self::Large => (1600, 1200),
        }
    }

    pub fn of(width: u16, height: u16) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.pixels() == (width, height))
    }

    /// The compression to begin with, as the tables set it. Lower is better.
    pub const fn quality(self) -> u8 {
        match self {
            Self::Small => 10,
            Self::Middle => 12,
            Self::Large => 14,
        }
    }
}

/// One thing to do on the sensor's bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// These bytes go out.
    Write {
        bytes: [u8; 3],
        length: usize,
    },
    WaitMs(u16),
}

impl Sensor {
    /// Asks the bus which sensor is there. The master clock has to run.
    pub fn find<B: I2c>(bus: &mut B) -> Option<Self> {
        // Stop between writing and reading: this bus is not quite I²C.
        let mut read = |address: u8, register: &[u8]| {
            let mut value = [0];
            bus.write(address, register).ok()?;
            bus.read(address, &mut value).ok()?;
            Some(value[0])
        };
        // The OV2640 has two banks of registers; its name is in bank 1. This
        // is one register and its value, and reads back as anything.
        let _ = read(Self::Ov2640.address(), &[0xFF, 0x01]);
        if read(Self::Ov2640.address(), &[0x0A]) == Some(0x26) {
            return Some(Self::Ov2640);
        }
        let high = read(Self::Ov3660.address(), &[0x30, 0x0A])?;
        let low = read(Self::Ov3660.address(), &[0x30, 0x0B])?;
        match (high, low) {
            (0x36, 0x60) => Some(Self::Ov3660),
            (0x56, 0x40) => Some(Self::Ov5640),
            _ => None,
        }
    }

    pub const fn address(self) -> u8 {
        match self {
            Self::Ov2640 => 0x30,
            Self::Ov3660 | Self::Ov5640 => 0x3C,
        }
    }

    /// What the computer calls the camera.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ov2640 => "MV-DECK Camera OV2640",
            Self::Ov3660 => "MV-DECK Camera OV3660",
            Self::Ov5640 => "MV-DECK Camera OV5640",
        }
    }

    /// From any state to pictures of this size.
    pub fn start(self, size: Size) -> impl Iterator<Item = Step> {
        let (start, sizes) = match self {
            Self::Ov2640 => (OV2640_START, [OV2640_VGA, OV2640_XGA, OV2640_UXGA]),
            Self::Ov3660 => (OV3660_START, [OV3660_VGA, OV3660_XGA, OV3660_UXGA]),
            Self::Ov5640 => (OV5640_START, [OV5640_VGA, OV5640_XGA, OV5640_UXGA]),
        };
        self.steps(start).chain(self.steps(sizes[size as usize]))
    }

    /// The sensor sleeps until the next [`Self::start`].
    pub fn sleep(self) -> impl Iterator<Item = Step> {
        self.steps(match self {
            // Bank 1, COM2: the output drive that START sets, and standby.
            Self::Ov2640 => &[(0xFF, 0x01), (0x09, 0x12)],
            Self::Ov3660 | Self::Ov5640 => &[(0x3008, 0x42)],
        })
    }

    pub fn compress(self, quality: u8) -> impl Iterator<Item = Step> {
        let q = u16::from(quality);
        let (bank, register) = match self {
            Self::Ov2640 => (Some((0xFF, 0x00)), 0x44),
            Self::Ov3660 | Self::Ov5640 => (None, 0x4407),
        };
        bank.into_iter()
            .chain([(register, q)])
            .map(move |w| self.step(w))
    }

    fn steps(self, writes: Writes) -> impl Iterator<Item = Step> {
        writes.iter().map(move |w| self.step(*w))
    }

    fn step(self, (register, value): (u16, u16)) -> Step {
        let [high, low] = register.to_be_bytes();
        let value8 = value as u8;
        match self {
            _ if register == WAIT => Step::WaitMs(value),
            Self::Ov2640 => Step::Write {
                bytes: [low, value8, 0],
                length: 2,
            },
            Self::Ov3660 | Self::Ov5640 => Step::Write {
                bytes: [high, low, value8],
                length: 3,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
    use std::collections::HashMap;

    /// A bus with at most one sensor, made of memory.
    struct Fake {
        address: u8,
        wide: bool,
        memory: HashMap<(u8, u16), u8>,
        bank: u8,
        pointer: u16,
    }

    impl ErrorType for Fake {
        type Error = ErrorKind;
    }

    impl I2c for Fake {
        fn transaction(&mut self, a: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            if a != self.address {
                return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
            }
            for op in ops {
                match op {
                    Operation::Read(b) => {
                        b[0] = *self.memory.get(&(self.bank, self.pointer)).unwrap_or(&0)
                    }
                    Operation::Write(b) => {
                        let (r, v) = if self.wide {
                            (u16::from_be_bytes([b[0], b[1]]), b.get(2))
                        } else {
                            (b[0].into(), b.get(1))
                        };
                        self.pointer = r;
                        match v {
                            Some(v) if !self.wide && r == 0xFF => self.bank = *v,
                            Some(v) => {
                                self.memory.insert((self.bank, r), *v);
                            }
                            None => {}
                        }
                    }
                }
            }
            Ok(())
        }
    }

    fn fake(sensor: Sensor) -> Fake {
        let memory = match sensor {
            Sensor::Ov2640 => vec![((1, 0x0A), 0x26)],
            Sensor::Ov3660 => vec![((0, 0x300A), 0x36), ((0, 0x300B), 0x60)],
            Sensor::Ov5640 => vec![((0, 0x300A), 0x56), ((0, 0x300B), 0x40)],
        };
        Fake {
            address: sensor.address(),
            wide: sensor != Sensor::Ov2640,
            memory: memory.into_iter().collect(),
            bank: 0,
            pointer: 0,
        }
    }

    fn play(bus: &mut Fake, sensor: Sensor, steps: impl Iterator<Item = Step>) -> u32 {
        steps
            .map(|s| match s {
                Step::WaitMs(ms) => u32::from(ms),
                Step::Write { bytes, length } => {
                    bus.write(sensor.address(), &bytes[..length]).unwrap();
                    0
                }
            })
            .sum()
    }

    const SENSORS: [Sensor; 3] = [Sensor::Ov2640, Sensor::Ov3660, Sensor::Ov5640];

    #[test]
    fn each_sensor_is_recognised_and_nothing_else_is() {
        for s in SENSORS {
            assert_eq!(Sensor::find(&mut fake(s)), Some(s));
            assert!(s.name().len() < 32, "Linux cuts the name at 31 letters");
        }
        for s in SENSORS {
            let mut other = fake(s);
            other.memory.clear();
            assert_eq!(Sensor::find(&mut other), None);
            other.address = 0x21;
            assert_eq!(Sensor::find(&mut other), None);
        }
    }

    #[test]
    fn the_sensor_ends_with_the_asked_size_and_compression() {
        for s in SENSORS {
            for size in Size::ALL {
                let mut bus = fake(s);
                let waited = play(&mut bus, s, s.start(size));
                assert!((20..1000).contains(&waited), "{s:?} waits {waited} ms");
                let (w, h) = size.pixels();
                let m = |bank, r| u16::from(bus.memory[&(bank, r)]);
                let (got, q) = if s == Sensor::Ov2640 {
                    // In fours: ZMOW, ZMOH and their upper bits in ZMHH.
                    let upper = m(0, 0x5C);
                    let w = m(0, 0x5A) | (upper & 3) << 8;
                    let h = m(0, 0x5B) | (upper & 4) << 6;
                    ((w * 4, h * 4), m(0, 0x44))
                } else {
                    let w = m(0, 0x3808) << 8 | m(0, 0x3809);
                    let h = m(0, 0x380A) << 8 | m(0, 0x380B);
                    assert_eq!(m(0, 0x3008), 0x02, "{s:?} is awake");
                    ((w, h), m(0, 0x4407))
                };
                assert_eq!(got, (w, h), "{s:?}");
                assert_eq!(q, u16::from(size.quality()), "{s:?}");
                assert_eq!(Size::of(w, h), Some(size));
            }
        }
        assert_eq!(Size::of(800, 600), None);
    }

    #[test]
    fn compression_and_sleep_reach_their_registers_from_any_bank() {
        for s in SENSORS {
            for bank in 0..2 {
                let mut bus = fake(s);
                play(&mut bus, s, s.start(Size::Large));
                if s == Sensor::Ov2640 {
                    bus.bank = bank;
                }
                play(&mut bus, s, s.compress(33));
                let q = if s == Sensor::Ov2640 { 0x44 } else { 0x4407 };
                assert_eq!(bus.memory[&(0, q)], 33);
                play(&mut bus, s, s.sleep());
                if s == Sensor::Ov2640 {
                    // Standby is bit 4; the drive strength stays.
                    assert_eq!(bus.memory[&(1, 0x09)], 0x12);
                    play(&mut bus, s, s.start(Size::Small));
                    assert_eq!(bus.memory[&(1, 0x09)], 0x02);
                } else {
                    assert_eq!(bus.memory[&(0, 0x3008)] & 0x40, 0x40);
                }
            }
        }
    }
}
