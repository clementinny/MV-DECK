//! MLX90614 infrared thermometer at 0x5A, behind TCA9548A channel 7, which
//! it shares with the VL53L0X.
//!
//! It is only read, never set: a wrong value in its memory would spoil the
//! maker's calibration for good. The host corrects for the surface. Registers
//! and scale are those of Adafruit's driver and of PyMLX90614. Nothing here
//! has run on the real part.
use embedded_hal::i2c::I2c;

pub const ADDRESS: u8 = 0x5A;
pub const CHANNEL: u8 = 7;

/// The chip's own temperature.
const OWN: u8 = 0x06;
/// What it sees, for the emissivity in its memory.
const SEEN: u8 = 0x07;
const EMISSIVITY: u8 = 0x24;
/// The emissivity the maker sets, 1.
const ONE: u16 = 0xFFFF;

/// What it can measure, m°C.
const RANGE_MC: core::ops::RangeInclusive<i32> = -70_000..=380_000;

/// CRC-8 of SMBus, polynomial x^8 + x^2 + x + 1, initial value 0.
fn check(data: &[u8]) -> u8 {
    data.iter().fold(0, |crc, b| {
        (0..8).fold(
            crc ^ b,
            |c, _| {
                if c & 0x80 != 0 {
                    c << 1 ^ 0x07
                } else {
                    c << 1
                }
            },
        )
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MlxError<E> {
    Bus(E),
    Checksum,
}

impl<E> From<E> for MlxError<E> {
    fn from(e: E) -> Self {
        Self::Bus(e)
    }
}

fn word<B: I2c>(bus: &mut B, register: u8) -> Result<u16, MlxError<B::Error>> {
    let mut b = [0u8; 3];
    bus.write_read(ADDRESS, &[register], &mut b)?;
    let [low, high, pec] = b;
    // The check covers the addresses as well.
    if check(&[ADDRESS << 1, register, ADDRESS << 1 | 1, low, high]) != pec {
        return Err(MlxError::Checksum);
    }
    Ok(u16::from_le_bytes([low, high]))
}

/// m°C of a temperature word, 0.02 K a step. `None` when the chip marks it
/// as wrong.
fn millicelsius(w: u16) -> Option<i32> {
    (w & 0x8000 == 0).then(|| i32::from(w) * 20 - 273_150)
}

/// Is it there, and does it hold the emissivity its maker sets?
pub fn find<B: I2c>(bus: &mut B) -> Result<bool, MlxError<B::Error>> {
    Ok(word(bus, EMISSIVITY)? == ONE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// What it sees, m°C, as if that were perfectly black.
    pub seen_mc: i32,
    pub own_mc: i32,
}

/// `Ok(None)` when the chip has no valid reading.
pub fn read<B: I2c>(bus: &mut B) -> Result<Option<Reading>, MlxError<B::Error>> {
    let own = millicelsius(word(bus, OWN)?);
    let seen = millicelsius(word(bus, SEEN)?);
    Ok(own.zip(seen).and_then(|(own_mc, seen_mc)| {
        RANGE_MC
            .contains(&seen_mc)
            .then_some(Reading { seen_mc, own_mc })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;
    use std::vec::Vec;

    fn answer(register: u8, w: u16) -> Vec<u8> {
        let [low, high] = w.to_le_bytes();
        vec![low, high, check(&[0xB4, register, 0xB5, low, high])]
    }

    #[test]
    fn the_check_is_that_of_the_data_sheet() {
        // Its example: register 07 holds 3AD2, with check 30.
        assert_eq!(answer(SEEN, 0x3AD2), [0xD2, 0x3A, 0x30]);
        assert_eq!(millicelsius(0x3AD2), Some(28_010));
    }

    #[test]
    fn readings_are_taken_only_when_they_are_valid() {
        let read_two = |own: u16, seen: u16| {
            let mut b = Bus {
                reads: [answer(OWN, own), answer(SEEN, seen)].into(),
                ..Bus::default()
            };
            (read(&mut b).unwrap(), b)
        };
        let (r, b) = read_two(14_908, 17_158);
        let want = Reading {
            seen_mc: 70_010,
            own_mc: 25_010,
        };
        assert_eq!(r, Some(want));
        // Two registers are named, and nothing is ever written to them.
        assert!(b.writes.iter().all(|w| w.1.len() == 1));
        assert_eq!(read_two(14_908, 17_158 | 0x8000).0, None);
        assert_eq!(read_two(14_908, 0x7FFF).0, None, "382 degrees");
        assert_eq!(read_two(14_908, 0).0, None);
    }

    #[test]
    fn a_damaged_answer_and_another_setting_are_noticed() {
        let mut bad = answer(OWN, 14_908);
        bad[0] ^= 1;
        let mut b = Bus {
            reads: [bad].into(),
            ..Bus::default()
        };
        assert_eq!(read(&mut b), Err(MlxError::Checksum));
        for (w, ok) in [(0xFFFF, true), (0xF332, false)] {
            let mut b = Bus {
                reads: [answer(EMISSIVITY, w)].into(),
                ..Bus::default()
            };
            assert_eq!(find(&mut b), Ok(ok));
        }
        let mut b = Bus {
            absent: vec![ADDRESS],
            ..Bus::default()
        };
        assert!(matches!(find(&mut b), Err(MlxError::Bus(_))));
    }
}
