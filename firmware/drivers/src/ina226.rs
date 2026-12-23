//! INA226 voltage and current monitor. One driver for every INA226 in the
//! deck; each has its own address and shunt (see `docs/addresses.csv`).
//!
//! It runs with the part's power-up configuration, continuous shunt and bus
//! conversion. The registers written are the alert's on the DC supply's
//! output meter, and the averaging of the multimeter's. Values are uncalibrated: the shunt is the module's
//! marking, not a measured resistance.
use embedded_hal::i2c::I2c;

const REG_CONFIG: u8 = 0x00;
const REG_SHUNT: u8 = 0x01;
const REG_BUS: u8 = 0x02;
const REG_MASK: u8 = 0x06;
const REG_LIMIT: u8 = 0x07;
const REG_MANUFACTURER: u8 = 0xFE;
const REG_DIE: u8 = 0xFF;

/// Mask register: alert while the bus voltage is above the limit, active low
/// and not latched. On MVZ-PSU the pin trips the cut-off latch by itself.
const BUS_OVER_LIMIT: u16 = 1 << 13;
const BUS_STEP_UV: i32 = 1_250;

/// The deck's own supply, R010, behind TCA9548A channel 1.
pub const DECK_ADDRESS: u8 = 0x40;
/// The shunt of that meter: U32 is marked R010 and U3 on MVZ-PWR is 10 mΩ.
pub const DECK_SHUNT_MILLIOHM: u32 = 10;
/// DC supply output, after the physical disconnect, on channel 1 beside the
/// deck's own (HW-11). To be confirmed on the assembled board.
pub const SUPPLY_OUTPUT_ADDRESS: u8 = 0x41;
/// Marking R010 on the module bought for the DC supply output.
pub const SUPPLY_OUTPUT_SHUNT_MILLIOHM: u32 = 10;

pub struct Ina226 {
    pub address: u8,
}

/// The multimeter's, on the isolated side, with its shunt of 100 mΩ.
pub const MULTIMETER_ADDRESS: u8 = 0x44;
pub const MULTIMETER_SHUNT_MILLIOHM: u32 = 100;
/// Continuous shunt conversions of 1.1 ms, 128 averaged: a result every
/// 141 ms, about seven periods at 50 Hz.
const SHUNT_AVERAGED: u16 = 0x4925;
pub const AVERAGED_US: u64 = 155_000;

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

    /// Pull the alert pin low while the bus voltage is above `uv`. True when
    /// both registers read back as written; the alert function is compared
    /// without the status bits below it.
    pub fn alert_above<B: I2c>(&self, bus: &mut B, uv: i32) -> Result<bool, B::Error> {
        let limit = (uv / BUS_STEP_UV).clamp(0, 0x7FFF) as u16;
        for (reg, v) in [(REG_LIMIT, limit), (REG_MASK, BUS_OVER_LIMIT)] {
            let [a, b] = v.to_be_bytes();
            bus.write(self.address, &[reg, a, b])?;
        }
        Ok(self.read_u16(bus, REG_LIMIT)? == limit
            && self.read_u16(bus, REG_MASK)? & 0xFC00 == BUS_OVER_LIMIT)
    }

    /// Measure only the shunt from now on, averaged over [`AVERAGED_US`].
    pub fn average_shunt<B: I2c>(&self, bus: &mut B) -> Result<(), B::Error> {
        let [h, l] = SHUNT_AVERAGED.to_be_bytes();
        bus.write(self.address, &[REG_CONFIG, h, l])
    }

    pub fn shunt_uv<B: I2c>(&self, bus: &mut B) -> Result<i32, B::Error> {
        let raw = self.read_u16(bus, REG_SHUNT)? as i16;
        Ok(i32::from(raw) * 5 / 2)
    }

    /// The bus register steps by 1.25 mV; the shunt register is signed and
    /// steps by 2.5 µV.
    pub fn read<B: I2c>(&self, bus: &mut B) -> Result<Reading, B::Error> {
        let bus_raw = self.read_u16(bus, REG_BUS)?;
        Ok(Reading {
            bus_uv: i32::from(bus_raw) * BUS_STEP_UV,
            shunt_uv: self.shunt_uv(bus)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;

    #[test]
    fn alert_limit_is_written_and_read_back() {
        let ina = Ina226 {
            address: SUPPLY_OUTPUT_ADDRESS,
        };
        let mut bus = Bus::default();
        // 5.5 V is 4400 steps, 0x1130. The flag for a present alert is set.
        bus.reads.extend([vec![0x11, 0x30], vec![0x20, 0x10]]);
        assert_eq!(ina.alert_above(&mut bus, 5_500_000), Ok(true));
        assert_eq!(
            bus.writes[..2],
            [
                (0x41, vec![0x07, 0x11, 0x30]),
                (0x41, vec![0x06, 0x20, 0x00])
            ]
        );
        bus.reads.extend([vec![0x7F, 0xFF], vec![0x20, 0x00]]);
        assert_eq!(ina.alert_above(&mut bus, 5_500_000), Ok(false));
        bus.absent.push(0x41);
        assert!(ina.alert_above(&mut bus, 5_500_000).is_err());
    }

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
