//! MPU-6050 and MPU-6500 motion sensors at 0x68, behind TCA9548A channel 3
//! because the DS3231 clock also answers at 0x68.
//!
//! Which of the two is on the module is not known yet, so both are
//! supported. The MPU-9250 and MPU-9255 have the MPU-6500's registers for
//! everything used here; their compass is left alone.
//!
//! Ranges are ±4 g and ±500 °/s with a 10 Hz filter, for reading the tilt
//! 20 times a second. Short knocks do not pass that filter.
use embedded_hal::i2c::I2c;
use mv_deck_protocol::{Calibration, Motion, Quality};

pub const ADDRESS: u8 = 0x68;
/// The mux channel of the module.
pub const CHANNEL: u8 = 3;
pub const WHO_AM_I: u8 = 0x75;
/// The gyroscope needs up to 80 ms after waking, and the filter settles.
const SETTLE_US: u64 = 200_000;

const SMPLRT_DIV: u8 = 0x19;
const CONFIG: u8 = 0x1A;
const GYRO_CONFIG: u8 = 0x1B;
const ACCEL_CONFIG: u8 = 0x1C;
/// MPU-6500 family only.
const ACCEL_CONFIG_2: u8 = 0x1D;
const ACCEL_XOUT_H: u8 = 0x3B;
const PWR_MGMT_1: u8 = 0x6B;

/// The parts this driver can read, by their WHO_AM_I value.
pub fn supported(identity: u8) -> bool {
    matches!(identity, 0x68 | 0x70 | 0x71 | 0x73)
}

/// Beyond this the converter is at its end.
const FULL: u16 = 32_760;

/// ±4 g: 8192 counts per g, to mg.
fn mg(raw: i16) -> i16 {
    (i32::from(raw) * 1000 / 8192) as i16
}

/// ±500 °/s: 65.5 counts per °/s, to 1/50 °/s.
fn fiftieths(raw: i16) -> i16 {
    (i32::from(raw) * 2 * Motion::PER_DEGREE / 131) as i16
}

#[derive(Default)]
pub struct Mpu {
    /// When the values settle, once the part is set up.
    ready_us: Option<u64>,
}

impl Mpu {
    pub fn present(&self) -> bool {
        self.ready_us.is_some()
    }

    /// Identify the part and set it up. Returns its identity; one that is
    /// not supported is left untouched.
    pub fn find<B: I2c>(&mut self, bus: &mut B, now_us: u64) -> Result<u8, B::Error> {
        self.ready_us = None;
        let mut id = [0u8];
        bus.write_read(ADDRESS, &[WHO_AM_I], &mut id)?;
        if !supported(id[0]) {
            return Ok(id[0]);
        }
        // Awake first, on the gyroscope's clock: asleep, the MPU-6050 may
        // not keep what is written to the other registers.
        bus.write(ADDRESS, &[PWR_MGMT_1, 0x01])?;
        for w in [
            [SMPLRT_DIV, 9], // 1 kHz / 10
            [CONFIG, 5],     // 10 Hz
            [GYRO_CONFIG, 0x08],
            [ACCEL_CONFIG, 0x08],
        ] {
            bus.write(ADDRESS, &w)?;
        }
        if id[0] != 0x68 {
            bus.write(ADDRESS, &[ACCEL_CONFIG_2, 5])?;
        }
        self.ready_us = Some(now_us + SETTLE_US);
        Ok(id[0])
    }

    /// All six axes. After an error, and when the part has lost its
    /// settings, [`find`](Self::find) has to run again.
    pub fn read<B: I2c>(&mut self, bus: &mut B, now_us: u64) -> Motion {
        let none = |quality| Motion {
            quality,
            calibration: Calibration::Uncalibrated,
            acceleration: [0; 3],
            rotation: [0; 3],
        };
        let Some(ready) = self.ready_us else {
            return none(Quality::SensorError);
        };
        let mut b = [0u8; 14];
        let ok = bus.write_read(ADDRESS, &[ACCEL_XOUT_H], &mut b).is_ok();
        // After a dip of its supply the part sleeps and every register reads
        // zero. A working one always feels the earth or its own noise.
        if !ok || b.iter().all(|v| *v == 0) {
            self.ready_us = None;
            return none(Quality::SensorError);
        }
        if now_us < ready {
            return none(Quality::NotReady);
        }
        let axes = |at: usize| [0, 2, 4].map(|k| i16::from_be_bytes([b[at + k], b[at + k + 1]]));
        let (a, g) = (axes(0), axes(8));
        let over = a.iter().chain(&g).any(|v| v.unsigned_abs() >= FULL);
        Motion {
            quality: if over {
                Quality::OutOfRange
            } else {
                Quality::Valid
            },
            acceleration: a.map(mg),
            rotation: g.map(fiftieths),
            ..none(Quality::Valid)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;

    fn block(a: [i16; 3], g: [i16; 3]) -> std::vec::Vec<u8> {
        let t = [0x1234i16];
        a.iter()
            .chain(&t)
            .chain(&g)
            .flat_map(|v| v.to_be_bytes())
            .collect()
    }

    #[test]
    fn both_parts_are_set_up_and_read() {
        for id in [0x68, 0x70] {
            let mut bus = Bus::default();
            bus.reads.push_back(vec![id]);
            let mut m = Mpu::default();
            assert_eq!(m.find(&mut bus, 1_000), Ok(id));
            assert!(m.present());
            assert_eq!(bus.writes[0].1, [WHO_AM_I]);
            assert_eq!(bus.writes[1].1, [PWR_MGMT_1, 0x01], "awake first");
            // The MPU-6050 has no second accelerometer register.
            let second = bus.writes.iter().any(|w| w.1[0] == ACCEL_CONFIG_2);
            assert_eq!(second, id == 0x70);

            let level = block([0, -4096, 8192], [131, -6550, 0]);
            bus.reads.extend([level.clone(), level]);
            assert_eq!(m.read(&mut bus, 2_000).quality, Quality::NotReady);
            let r = m.read(&mut bus, 1_000 + SETTLE_US);
            assert_eq!(r.quality, Quality::Valid);
            assert_eq!(r.acceleration, [0, -500, 1000]);
            assert_eq!(r.rotation, [100, -5000, 0], "2 and -100 degrees a second");
        }
    }

    #[test]
    fn full_scale_never_wraps_and_is_marked() {
        assert_eq!((mg(i16::MIN), mg(i16::MAX)), (-4000, 3999));
        assert_eq!(fiftieths(i16::MIN), -25_013);
        let mut bus = Bus::default();
        bus.reads
            .extend([vec![0x70], block([i16::MAX, 0, 8192], [0; 3])]);
        let mut m = Mpu::default();
        m.find(&mut bus, 0).unwrap();
        assert_eq!(m.read(&mut bus, SETTLE_US).quality, Quality::OutOfRange);
    }

    #[test]
    fn a_lost_or_foreign_part_gives_no_reading() {
        let mut bus = Bus::default();
        bus.reads.push_back(vec![0x47]);
        let mut m = Mpu::default();
        assert_eq!(m.find(&mut bus, 0), Ok(0x47));
        assert!(!m.present());
        assert_eq!(bus.writes.len(), 1, "a foreign part is only asked its name");
        assert_eq!(m.read(&mut bus, 0).quality, Quality::SensorError);

        // It restarted and sleeps.
        bus.reads.extend([vec![0x68], vec![0; 14]]);
        m.find(&mut bus, 0).unwrap();
        assert_eq!(m.read(&mut bus, SETTLE_US).quality, Quality::SensorError);
        assert!(!m.present());

        bus.absent.push(ADDRESS);
        assert!(m.find(&mut bus, 0).is_err() && !m.present());
    }
}
