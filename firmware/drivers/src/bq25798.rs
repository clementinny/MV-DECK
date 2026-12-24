//! BQ25798 battery charger on MVZ-PWR, 0x6B behind TCA9548A channel 1.
//!
//! Only read. The part charges with its power-on settings, and nothing here
//! may raise them before the cell is identified (docs/hardware/pwr.md). Any
//! write would also start its watchdog. So the temperature is known only as
//! the ranges that the part compares by itself, not in degrees.
//! Registers are from the data sheet, SLUSDV2C.
use embedded_hal::i2c::I2c;
use mv_deck_protocol::power::charger;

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
    /// Bits of [`charger`].
    pub notes: i32,
}

pub fn identify<B: I2c>(bus: &mut B) -> Result<bool, B::Error> {
    let mut b = [0u8];
    bus.write_read(ADDRESS, &[REG_PART], &mut b)?;
    Ok(b[0] & PART_MASK == PART)
}

/// (register from REG1B on, its bits, what they mean).
const NOTES: [(usize, u8, i32); 9] = [
    // IINDPM, VINDPM.
    (0, 0xC0, charger::AT_LIMIT),
    // TREG.
    (2, 1 << 2, charger::CHIP_HOT),
    // Fast, trickle and pre-charge timer.
    (3, 0x0E, charger::TIMEOUT),
    (4, 1 << 3, charger::COLD),
    (4, 1 << 2, charger::COOL),
    (4, 1 << 1, charger::WARM),
    (4, 1 << 0, charger::HOT),
    // Every over-voltage and over-current; bit 7 is only a regulation.
    (5, 0x7F, charger::FAULT),
    // VSYS short and over-voltage.
    (6, 0xC0, charger::FAULT),
];
const THERMAL_SHUTDOWN: u8 = 1 << 2;
const BATTERY_PRESENT: u8 = 1 << 0;
const VBUS_PRESENT: u8 = 1 << 0;

/// The five status and two fault registers. Reading them clears nothing.
pub fn status<B: I2c>(bus: &mut B) -> Result<Status, B::Error> {
    let mut b = [0u8; 7];
    bus.write_read(ADDRESS, &[REG_STATUS_0], &mut b)?;
    let external = b[0] & POWER_GOOD != 0;
    let mut notes = 0;
    for (reg, bits, note) in NOTES {
        if b[reg] & bits != 0 {
            notes |= note;
        }
    }
    for (is, note) in [
        (b[6] & THERMAL_SHUTDOWN != 0, charger::CHIP_HOT),
        (b[2] & BATTERY_PRESENT == 0, charger::NO_BATTERY),
        (b[0] & VBUS_PRESENT != 0 && !external, charger::BAD_SOURCE),
    ] {
        if is {
            notes |= note;
        }
    }
    Ok(Status {
        external,
        charge: b[1] >> 5,
        notes,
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
        let mut read = |b: [u8; 7]| {
            bus.reads.push_back(b.to_vec());
            status(&mut bus).unwrap()
        };
        let s = read([0x09, 0x6E, 0x01, 0, 0, 0, 0]);
        assert_eq!((s.external, s.charge, s.notes), (true, 3, 0));
        let s = read([0x01, 0x00, 0x01, 0, 0, 0, 0]);
        assert!(!s.external, "present but not good is not power");
        assert_eq!(s.notes, charger::BAD_SOURCE);
        // On battery there is nothing to say.
        assert_eq!(read([0, 0, 1, 0, 0, 0, 0]).notes, 0);
        for (b, note) in [
            ([0x89, 0, 1, 0, 0, 0, 0], charger::AT_LIMIT),
            ([0x49, 0, 1, 0, 0, 0, 0], charger::AT_LIMIT),
            ([0x09, 0, 0, 0, 0, 0, 0], charger::NO_BATTERY),
            ([0x09, 0, 5, 0, 0, 0, 0], charger::CHIP_HOT),
            ([0x09, 0, 1, 0, 0, 0, 4], charger::CHIP_HOT),
            ([0x09, 0, 1, 0x08, 0, 0, 0], charger::TIMEOUT),
            ([0x09, 0, 1, 0x02, 0, 0, 0], charger::TIMEOUT),
            // Bits 4 to 7 here are no faults.
            ([0x09, 0, 1, 0xF0, 0, 0, 0], 0),
            ([0x09, 0, 1, 0, 0x08, 0, 0], charger::COLD),
            ([0x09, 0, 1, 0, 0x04, 0, 0], charger::COOL),
            ([0x09, 0, 1, 0, 0x02, 0, 0], charger::WARM),
            ([0x09, 0, 1, 0, 0x01, 0, 0], charger::HOT),
            ([0x09, 0, 1, 0, 0x10, 0x80, 0], 0),
            ([0x09, 0, 1, 0, 0, 0x20, 0], charger::FAULT),
            ([0x09, 0, 1, 0, 0, 0, 0x80], charger::FAULT),
        ] {
            assert_eq!(read(b).notes, note, "{b:02X?}");
        }
    }
}
