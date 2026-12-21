//! TPS55289 buck-boost converter on the MVZ-PSU-A1 board, I²C 0x75 on the
//! main bus (before the TCA9548A), 50 mΩ current-sense resistor (HW-08).
//!
//! Register map as read from the TI data sheet; verify each register at
//! bring-up, before any load is connected:
//!
//! | Reg  | Name       | Use here |
//! | ---- | ---------- | -------- |
//! | 0x00 | REF LSB    | reference, 11 bits, 45 mV + code × 0.5645 mV |
//! | 0x01 | REF MSB    | bits 2..0 |
//! | 0x02 | IOUT_LIMIT | bit 7 enable, bits 6..0: V(ISP−ISN) limit = code × 0.5 mV |
//! | 0x04 | VOUT_FS    | bit 7 FB = 0 internal; bits 1..0 INTFB = 3, ratio 0.0564 |
//! | 0x06 | MODE       | bit 7 OE, bit 5 HICCUP, bit 4 DISCHG |
//! | 0x07 | STATUS     | bit 7 SCP, bit 6 OCP, bit 5 OVP |
//!
//! With the internal divider at 0.0564 the output is VREF / 0.0564: about
//! 0.80 V to 21 V in 10.01 mV steps. The board's design range is 1–12 V and
//! 1 A (not yet measured); [`crate::outputs`] keeps requests inside it.
use embedded_hal::i2c::I2c;

pub const ADDRESS: u8 = 0x75;
pub const SHUNT_MILLIOHM: u32 = 50;

pub const REF_LSB: u8 = 0x00;
pub const IOUT_LIMIT: u8 = 0x02;
pub const VOUT_FS: u8 = 0x04;
pub const MODE: u8 = 0x06;
pub const STATUS: u8 = 0x07;

pub const MODE_OE: u8 = 1 << 7;
const MODE_HICCUP: u8 = 1 << 5;
const MODE_DISCHG: u8 = 1 << 4;
const CURRENT_LIMIT_EN: u8 = 1 << 7;
/// Internal feedback, ratio 0.0564.
const VOUT_FS_INTERNAL_0564: u8 = 0x03;

/// REF code for an output voltage in µV, with the 0.0564 divider.
/// VOUT = VREF / 0.0564 and VREF = (90 000 + 1129 × code) / 2 µV, so
/// VOUT = (90 000 + 1129 × code) × 5000 / 564 µV.
pub fn ref_code(microvolts: u32) -> u16 {
    let scaled = u64::from(microvolts) * 564 / 5000;
    let code = (scaled.saturating_sub(90_000) + 564) / 1129;
    code.min(0x7FF) as u16
}

/// The output voltage a REF code gives, in µV.
pub fn code_voltage(code: u16) -> u32 {
    ((90_000 + 1129 * u64::from(code & 0x7FF)) * 5000 / 564) as u32
}

/// IOUT_LIMIT code (7 bits) for a current limit in µA: the limit is
/// code × 0.5 mV across the sense resistor.
pub fn limit_code(microamps: u32, shunt_milliohm: u32) -> u8 {
    // V = I × R; µA × mΩ = nV. 0.5 mV = 500 000 nV.
    let nv = u64::from(microamps) * u64::from(shunt_milliohm);
    ((nv + 250_000) / 500_000).min(0x7F) as u8
}

pub fn code_limit(code: u8, shunt_milliohm: u32) -> u32 {
    (u64::from(code & 0x7F) * 500_000 / u64::from(shunt_milliohm)) as u32
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub short_circuit: bool,
    /// The current limit is regulating (constant current).
    pub current_limit: bool,
    pub over_voltage: bool,
}

impl Status {
    pub fn from_byte(b: u8) -> Self {
        Self {
            short_circuit: b & 0x80 != 0,
            current_limit: b & 0x40 != 0,
            over_voltage: b & 0x20 != 0,
        }
    }
}

pub struct Tps55289 {
    pub address: u8,
    pub shunt_milliohm: u32,
}

impl Default for Tps55289 {
    fn default() -> Self {
        Self {
            address: ADDRESS,
            shunt_milliohm: SHUNT_MILLIOHM,
        }
    }
}

impl Tps55289 {
    fn write<B: I2c>(&self, bus: &mut B, reg: u8, v: u8) -> Result<(), B::Error> {
        bus.write(self.address, &[reg, v])
    }

    pub fn read<B: I2c>(&self, bus: &mut B, reg: u8) -> Result<u8, B::Error> {
        let mut b = [0u8];
        bus.write_read(self.address, &[reg], &mut b)?;
        Ok(b[0])
    }

    /// Output off first, then the fixed configuration. Call at boot.
    pub fn init<B: I2c>(&self, bus: &mut B) -> Result<(), B::Error> {
        self.write(bus, MODE, MODE_HICCUP | MODE_DISCHG)?;
        self.write(bus, VOUT_FS, VOUT_FS_INTERNAL_0564)
    }

    /// Program voltage and current limit, then the output enable. When
    /// switching off, OE goes first so no new setpoint is ever live.
    pub fn apply<B: I2c>(
        &self,
        bus: &mut B,
        output: bool,
        microvolts: u32,
        microamps: u32,
    ) -> Result<(), B::Error> {
        let mode = MODE_HICCUP | MODE_DISCHG | if output { MODE_OE } else { 0 };
        if !output {
            self.write(bus, MODE, mode)?;
        }
        let code = ref_code(microvolts);
        bus.write(self.address, &[REF_LSB, code as u8, (code >> 8) as u8])?;
        self.write(
            bus,
            IOUT_LIMIT,
            CURRENT_LIMIT_EN | limit_code(microamps, self.shunt_milliohm),
        )?;
        if output {
            self.write(bus, MODE, mode)?;
        }
        Ok(())
    }

    /// Read MODE back: `Some(true)` only if OE is confirmed set.
    pub fn output_enabled<B: I2c>(&self, bus: &mut B) -> Option<bool> {
        self.read(bus, MODE).ok().map(|m| m & MODE_OE != 0)
    }

    pub fn status<B: I2c>(&self, bus: &mut B) -> Result<Status, B::Error> {
        self.read(bus, STATUS).map(Status::from_byte)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;

    #[test]
    fn voltage_codes() {
        // 45 mV / 0.0564 is the lowest output, about 0.80 V.
        assert_eq!(code_voltage(0), 797_872);
        // 1.2 V reference is the highest, about 21.3 V.
        assert_eq!(code_voltage(0x7FF), 21_286_019);
        for uv in [1_000_000u32, 5_000_000, 12_000_000] {
            let got = code_voltage(ref_code(uv));
            assert!(got.abs_diff(uv) <= 5_100, "{uv} → {got}");
        }
        assert_eq!(ref_code(0), 0);
        assert_eq!(ref_code(u32::MAX), 0x7FF);
    }

    #[test]
    fn current_limit_codes_at_50_milliohm() {
        // 1 A × 50 mΩ = 50 mV = code 100; 10 mA per code.
        assert_eq!(limit_code(1_000_000, 50), 100);
        assert_eq!(limit_code(10_000, 50), 1);
        assert_eq!(code_limit(100, 50), 1_000_000);
        assert_eq!(limit_code(5_000_000, 50), 0x7F);
    }

    #[test]
    fn off_writes_oe_first_and_on_writes_it_last() {
        let mut bus = Bus::default();
        let d = Tps55289::default();
        d.apply(&mut bus, false, 5_000_000, 500_000).unwrap();
        assert_eq!(bus.writes[0], (0x75, vec![MODE, 0x30]));
        bus.writes.clear();
        d.apply(&mut bus, true, 5_000_000, 500_000).unwrap();
        let code = ref_code(5_000_000);
        assert_eq!(
            bus.writes,
            vec![
                (0x75, vec![REF_LSB, code as u8, (code >> 8) as u8]),
                (0x75, vec![IOUT_LIMIT, 0x80 | 50]),
                (0x75, vec![MODE, 0xB0]),
            ]
        );
        bus.reads.push_back(vec![0xB0]);
        assert_eq!(d.output_enabled(&mut bus), Some(true));
        bus.absent.push(0x75);
        assert_eq!(d.output_enabled(&mut bus), None);
    }

    #[test]
    fn status_bits() {
        let s = Status::from_byte(0xC1);
        assert!(s.short_circuit && s.current_limit && !s.over_voltage);
    }
}
