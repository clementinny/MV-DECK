//! BQ25798 battery charger on MVZ-PWR, 0x6B behind TCA9548A channel 1.
//!
//! Only read. The part charges with its power-on settings, and nothing here
//! may raise them before the cell is identified (docs/hardware/pwr.md).
//! Registers are from the data sheet, SLUSDV2C.
use embedded_hal::i2c::I2c;

pub const ADDRESS: u8 = 0x6B;
const REG_STATUS_0: u8 = 0x1B;
const REG_PART: u8 = 0x48;
/// Bits 5 to 3 of the part register name the part.
pub const PART_MASK: u8 = 0x38;
pub const PART: u8 = 0x18;
const POWER_GOOD: u8 = 1 << 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// A charger that passed the part's checks is connected.
    pub external: bool,
    /// CHG_STAT: 0 not charging, 1 trickle, 2 pre-charge, 3 fast, 4 taper,
    /// 6 top-off, 7 done.
    pub charge: u8,
}

pub fn identify<B: I2c>(bus: &mut B) -> Result<bool, B::Error> {
    let mut b = [0u8];
    bus.write_read(ADDRESS, &[REG_PART], &mut b)?;
    Ok(b[0] & PART_MASK == PART)
}

/// Status registers 0 and 1. Reading them clears nothing.
pub fn status<B: I2c>(bus: &mut B) -> Result<Status, B::Error> {
    let mut b = [0u8; 2];
    bus.write_read(ADDRESS, &[REG_STATUS_0], &mut b)?;
    Ok(Status {
        external: b[0] & POWER_GOOD != 0,
        charge: b[1] >> 5,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;

    #[test]
    fn part_and_status() {
        let mut bus = Bus::default();
        bus.reads.extend([vec![0x19], vec![0x11]]);
        assert_eq!(identify(&mut bus), Ok(true));
        assert_eq!(identify(&mut bus), Ok(false));
        bus.reads.extend([vec![0x09, 0x6E], vec![0x01, 0x00]]);
        let s = status(&mut bus).unwrap();
        assert_eq!((s.external, s.charge), (true, 3));
        let s = status(&mut bus).unwrap();
        assert!(!s.external, "present but not good is not power");
    }
}
