//! INA226 voltage and current monitor. One driver for every INA226 in the
//! deck; each has its own address and shunt (see `docs/addresses.csv`).
//!
//! It runs with the part's power-up configuration, continuous shunt and bus
//! conversion, and never writes to it. Values are uncalibrated: the shunt is
//! the module's marking, not a measured resistance.
use embedded_hal::i2c::I2c;

const REG_SHUNT: u8 = 0x01;
const REG_BUS: u8 = 0x02;
const REG_MANUFACTURER: u8 = 0xFE;
const REG_DIE: u8 = 0xFF;

/// The deck's own supply, R010, behind TCA9548A channel 1.
pub const DECK_ADDRESS: u8 = 0x40;
/// DC supply output, after the physical disconnect, on channel 1 beside the
/// deck's own (HW-11). To be confirmed on the assembled board.
pub const SUPPLY_OUTPUT_ADDRESS: u8 = 0x41;
/// Marking R010 on the module bought for the DC supply output.
pub const SUPPLY_OUTPUT_SHUNT_MILLIOHM: u32 = 10;

pub struct Ina226 {
    pub address: u8,
}

/// Bus and shunt voltage in µV.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub bus_uv: i32,
    pub shunt_uv: i32,
}

impl Reading {
    /// Current through a shunt of `milliohm`, in µA. `None` for 0 mΩ.
    pub fn current_ua(&self, milliohm: u32) -> Option<i32> {
        // µV / mΩ = mA.
        let ua = (i64::from(self.shunt_uv) * 1000).checked_div(i64::from(milliohm))?;
        i32::try_from(ua).ok()
    }
}

impl Ina226 {
    fn read_u16<B: I2c>(&self, bus: &mut B, reg: u8) -> Result<u16, B::Error> {
        let mut b = [0u8; 2];
        bus.write_read(self.address, &[reg], &mut b)?;
        Ok(u16::from_be_bytes(b))
    }

    /// Does the part at this address say it is an INA226? Checks the
    /// manufacturer ID 0x5449 ("TI") and the die ID 0x2260.
    pub fn identify<B: I2c>(&self, bus: &mut B) -> Result<bool, B::Error> {
        Ok(self.read_u16(bus, REG_MANUFACTURER)? == 0x5449
            && self.read_u16(bus, REG_DIE)? == 0x2260)
    }

    /// The bus register steps by 1.25 mV; the shunt register is signed and
    /// steps by 2.5 µV.
    pub fn read<B: I2c>(&self, bus: &mut B) -> Result<Reading, B::Error> {
        let bus_raw = self.read_u16(bus, REG_BUS)?;
        let shunt_raw = self.read_u16(bus, REG_SHUNT)? as i16;
        Ok(Reading {
            bus_uv: i32::from(bus_raw) * 1_250,
            shunt_uv: i32::from(shunt_raw) * 5 / 2,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;

    #[test]
    fn identity_and_scaling() {
        let ina = Ina226 {
            address: SUPPLY_OUTPUT_ADDRESS,
        };
        let mut bus = Bus::default();
        bus.reads.extend([vec![0x54, 0x49], vec![0x22, 0x60]]);
        assert_eq!(ina.identify(&mut bus), Ok(true));
        bus.reads.extend([vec![0x54, 0x49], vec![0x22, 0x70]]);
        assert_eq!(ina.identify(&mut bus), Ok(false));
        // 5 V is 4000 steps; 1 A through 10 mΩ is 10 mV, 4000 steps.
        bus.reads.extend([vec![0x0F, 0xA0], vec![0x0F, 0xA0]]);
        let r = ina.read(&mut bus).unwrap();
        assert_eq!((r.bus_uv, r.shunt_uv), (5_000_000, 10_000));
        assert_eq!(r.current_ua(SUPPLY_OUTPUT_SHUNT_MILLIOHM), Some(1_000_000));
        assert_eq!(r.current_ua(100), Some(100_000));
        assert_eq!(r.current_ua(0), None);
        // Reverse current is negative.
        bus.reads.extend([vec![0, 0], vec![0xFF, 0xFF]]);
        assert_eq!(ina.read(&mut bus).unwrap().shunt_uv, -2);
        assert!(bus.writes.iter().all(|w| w.0 == 0x41 && w.1.len() == 1));
    }
}
