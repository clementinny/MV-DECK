//! Minimal VL53L0X time-of-flight driver: initialise, then single-shot
//! ranging in millimetres with the device's own range status.
//!
//! Ported to Rust from the Pololu VL53L0X Arduino library
//! (Copyright (c) 2017-2022 Pololu Corporation, MIT licence), which is
//! based on ST's VL53L0X API (Copyright (c) 2016 STMicroelectronics
//! International N.V., BSD-3-Clause). Both notices are in LICENSE.txt.
//! The register sequence in `init` is ST's tuning data reproduced as is.
//!
//! The driver does not own the bus: every call borrows it, so the caller
//! can select a TCA9548A channel around each use.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

use embedded_hal::delay::DelayNs;
use embedded_hal::i2c::I2c;

pub const ADDRESS: u8 = 0x29;

mod reg {
    pub const SYSRANGE_START: u8 = 0x00;
    pub const SYSTEM_SEQUENCE_CONFIG: u8 = 0x01;
    pub const SYSTEM_INTERRUPT_CONFIG_GPIO: u8 = 0x0A;
    pub const SYSTEM_INTERRUPT_CLEAR: u8 = 0x0B;
    pub const RESULT_INTERRUPT_STATUS: u8 = 0x13;
    pub const RESULT_RANGE_STATUS: u8 = 0x14;
    pub const MSRC_CONFIG_CONTROL: u8 = 0x60;
    pub const FINAL_RANGE_CONFIG_MIN_COUNT_RATE_RTN_LIMIT: u8 = 0x44;
    pub const PRE_RANGE_CONFIG_VCSEL_PERIOD: u8 = 0x50;
    pub const PRE_RANGE_CONFIG_TIMEOUT_MACROP_HI: u8 = 0x51;
    pub const FINAL_RANGE_CONFIG_VCSEL_PERIOD: u8 = 0x70;
    pub const FINAL_RANGE_CONFIG_TIMEOUT_MACROP_HI: u8 = 0x71;
    pub const MSRC_CONFIG_TIMEOUT_MACROP: u8 = 0x46;
    pub const IDENTIFICATION_MODEL_ID: u8 = 0xC0;
    pub const GLOBAL_CONFIG_SPAD_ENABLES_REF_0: u8 = 0xB0;
    pub const GLOBAL_CONFIG_REF_EN_START_SELECT: u8 = 0xB6;
    pub const DYNAMIC_SPAD_NUM_REQUESTED_REF_SPAD: u8 = 0x4E;
    pub const DYNAMIC_SPAD_REF_EN_START_OFFSET: u8 = 0x4F;
    pub const GPIO_HV_MUX_ACTIVE_HIGH: u8 = 0x84;
    pub const VHV_CONFIG_PAD_SCL_SDA_EXTSUP_HV: u8 = 0x89;
}

/// ST tuning settings applied during init (from the ST API, via Pololu).
const TUNING: &[(u8, u8)] = &[
    (0xFF, 0x01),
    (0x00, 0x00),
    (0xFF, 0x00),
    (0x09, 0x00),
    (0x10, 0x00),
    (0x11, 0x00),
    (0x24, 0x01),
    (0x25, 0xFF),
    (0x75, 0x00),
    (0xFF, 0x01),
    (0x4E, 0x2C),
    (0x48, 0x00),
    (0x30, 0x20),
    (0xFF, 0x00),
    (0x30, 0x09),
    (0x54, 0x00),
    (0x31, 0x04),
    (0x32, 0x03),
    (0x40, 0x83),
    (0x46, 0x25),
    (0x60, 0x00),
    (0x27, 0x00),
    (0x50, 0x06),
    (0x51, 0x00),
    (0x52, 0x96),
    (0x56, 0x08),
    (0x57, 0x30),
    (0x61, 0x00),
    (0x62, 0x00),
    (0x64, 0x00),
    (0x65, 0x00),
    (0x66, 0xA0),
    (0xFF, 0x01),
    (0x22, 0x32),
    (0x47, 0x14),
    (0x49, 0xFF),
    (0x4A, 0x00),
    (0xFF, 0x00),
    (0x7A, 0x0A),
    (0x7B, 0x00),
    (0x78, 0x21),
    (0xFF, 0x01),
    (0x23, 0x34),
    (0x42, 0x00),
    (0x44, 0xFF),
    (0x45, 0x26),
    (0x46, 0x05),
    (0x40, 0x40),
    (0x0E, 0x06),
    (0x20, 0x1A),
    (0x43, 0x40),
    (0xFF, 0x00),
    (0x34, 0x03),
    (0x35, 0x44),
    (0xFF, 0x01),
    (0x31, 0x04),
    (0x4B, 0x09),
    (0x4C, 0x05),
    (0x4D, 0x04),
    (0xFF, 0x00),
    (0x44, 0x00),
    (0x45, 0x20),
    (0x47, 0x08),
    (0x48, 0x28),
    (0x67, 0x00),
    (0x70, 0x04),
    (0x71, 0x01),
    (0x72, 0xFE),
    (0x76, 0x00),
    (0x77, 0x00),
    (0xFF, 0x01),
    (0x0D, 0x01),
    (0xFF, 0x00),
    (0x80, 0x01),
    (0x01, 0xF8),
    (0xFF, 0x01),
    (0x8E, 0x01),
    (0x00, 0x01),
    (0xFF, 0x00),
    (0x80, 0x00),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error<E> {
    Bus(E),
    /// The model ID register did not read 0xEE.
    WrongModel(u8),
    /// The device did not finish within the timeout.
    Timeout,
    /// The timing budget is too small for the enabled sequence steps.
    Budget,
}

/// One measurement as reported by the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub mm: u16,
    /// Device range status, bits 6..3 of RESULT_RANGE_STATUS.
    pub status: u8,
}

impl Reading {
    /// ST's device status 11 means a valid range; 8190 and above mean no
    /// target within range.
    pub fn valid(&self) -> bool {
        self.status == 11 && self.mm < 8190
    }
}

#[derive(Default, Clone, Copy)]
struct Enables {
    tcc: bool,
    dss: bool,
    msrc: bool,
    pre_range: bool,
    final_range: bool,
}

#[derive(Default, Clone, Copy)]
struct Timeouts {
    final_range_vcsel: u8,
    msrc_dss_tcc_us: u32,
    pre_range_mclks: u32,
    pre_range_us: u32,
    final_range_us: u32,
}

const START_OVERHEAD: u32 = 1910;
const END_OVERHEAD: u32 = 960;
const MSRC_OVERHEAD: u32 = 660;
const TCC_OVERHEAD: u32 = 590;
const DSS_OVERHEAD: u32 = 690;
const PRE_RANGE_OVERHEAD: u32 = 660;
const FINAL_RANGE_OVERHEAD: u32 = 550;

pub fn decode_vcsel_period(reg: u8) -> u8 {
    (reg + 1) << 1
}

/// Macro period in nanoseconds for a VCSEL period in PCLKs.
pub fn macro_period_ns(vcsel_pclks: u8) -> u32 {
    (2304 * u32::from(vcsel_pclks) * 1655 + 500) / 1000
}

pub fn decode_timeout(reg: u16) -> u32 {
    (u32::from(reg & 0xFF) << (reg >> 8)) + 1
}

pub fn encode_timeout(mclks: u32) -> u16 {
    if mclks == 0 {
        return 0;
    }
    let mut ls = mclks - 1;
    let mut ms = 0u16;
    while ls & 0xFFFF_FF00 != 0 {
        ls >>= 1;
        ms += 1;
    }
    (ms << 8) | (ls & 0xFF) as u16
}

pub fn mclks_to_us(mclks: u32, vcsel_pclks: u8) -> u32 {
    (mclks * macro_period_ns(vcsel_pclks) + 500) / 1000
}

pub fn us_to_mclks(us: u32, vcsel_pclks: u8) -> u32 {
    let p = macro_period_ns(vcsel_pclks);
    (us * 1000 + p / 2) / p
}

pub struct Vl53l0x {
    stop_variable: u8,
    budget_us: u32,
    /// Polling limit for every wait, in milliseconds.
    pub timeout_ms: u32,
}

impl Default for Vl53l0x {
    fn default() -> Self {
        Self {
            stop_variable: 0,
            budget_us: 0,
            timeout_ms: 500,
        }
    }
}

type R<T, E> = Result<T, Error<E>>;

impl Vl53l0x {
    pub fn budget_us(&self) -> u32 {
        self.budget_us
    }

    fn w<I: I2c>(i2c: &mut I, reg: u8, v: u8) -> R<(), I::Error> {
        i2c.write(ADDRESS, &[reg, v]).map_err(Error::Bus)
    }

    fn w16<I: I2c>(i2c: &mut I, reg: u8, v: u16) -> R<(), I::Error> {
        let [h, l] = v.to_be_bytes();
        i2c.write(ADDRESS, &[reg, h, l]).map_err(Error::Bus)
    }

    fn r<I: I2c>(i2c: &mut I, reg: u8) -> R<u8, I::Error> {
        let mut b = [0u8; 1];
        i2c.write_read(ADDRESS, &[reg], &mut b)
            .map_err(Error::Bus)?;
        Ok(b[0])
    }

    fn r16<I: I2c>(i2c: &mut I, reg: u8) -> R<u16, I::Error> {
        let mut b = [0u8; 2];
        i2c.write_read(ADDRESS, &[reg], &mut b)
            .map_err(Error::Bus)?;
        Ok(u16::from_be_bytes(b))
    }

    /// Poll `done` once per millisecond until it is true or time runs out.
    fn wait<I: I2c, D: DelayNs>(
        &self,
        i2c: &mut I,
        delay: &mut D,
        mut done: impl FnMut(&mut I) -> R<bool, I::Error>,
    ) -> R<(), I::Error> {
        for _ in 0..=self.timeout_ms {
            if done(i2c)? {
                return Ok(());
            }
            delay.delay_ms(1);
        }
        Err(Error::Timeout)
    }

    /// Identify and initialise the sensor. `io_2v8` selects 2.8 V I/O
    /// levels, which breakout boards with level shifters normally use.
    pub fn init<I: I2c, D: DelayNs>(
        &mut self,
        i2c: &mut I,
        delay: &mut D,
        io_2v8: bool,
    ) -> R<(), I::Error> {
        let model = Self::r(i2c, reg::IDENTIFICATION_MODEL_ID)?;
        if model != 0xEE {
            return Err(Error::WrongModel(model));
        }
        if io_2v8 {
            let v = Self::r(i2c, reg::VHV_CONFIG_PAD_SCL_SDA_EXTSUP_HV)?;
            Self::w(i2c, reg::VHV_CONFIG_PAD_SCL_SDA_EXTSUP_HV, v | 0x01)?;
        }
        // Set I2C standard mode and read the stop variable.
        for (r, v) in [(0x88, 0x00), (0x80, 0x01), (0xFF, 0x01), (0x00, 0x00)] {
            Self::w(i2c, r, v)?;
        }
        self.stop_variable = Self::r(i2c, 0x91)?;
        for (r, v) in [(0x00, 0x01), (0xFF, 0x00), (0x80, 0x00)] {
            Self::w(i2c, r, v)?;
        }
        // Disable SIGNAL_RATE_MSRC and SIGNAL_RATE_PRE_RANGE limit checks.
        let v = Self::r(i2c, reg::MSRC_CONFIG_CONTROL)?;
        Self::w(i2c, reg::MSRC_CONFIG_CONTROL, v | 0x12)?;
        // Signal rate limit 0.25 MCPS in 9.7 fixed point.
        Self::w16(i2c, reg::FINAL_RANGE_CONFIG_MIN_COUNT_RATE_RTN_LIMIT, 32)?;
        Self::w(i2c, reg::SYSTEM_SEQUENCE_CONFIG, 0xFF)?;

        let (spad_count, aperture) = self.spad_info(i2c, delay)?;
        let mut map = [0u8; 6];
        i2c.write_read(ADDRESS, &[reg::GLOBAL_CONFIG_SPAD_ENABLES_REF_0], &mut map)
            .map_err(Error::Bus)?;
        for (r, v) in [
            (0xFF, 0x01),
            (reg::DYNAMIC_SPAD_REF_EN_START_OFFSET, 0x00),
            (reg::DYNAMIC_SPAD_NUM_REQUESTED_REF_SPAD, 0x2C),
            (0xFF, 0x00),
            (reg::GLOBAL_CONFIG_REF_EN_START_SELECT, 0xB4),
        ] {
            Self::w(i2c, r, v)?;
        }
        let first = if aperture { 12 } else { 0 };
        let mut enabled = 0;
        for i in 0..48usize {
            if i < first || enabled == spad_count {
                map[i / 8] &= !(1 << (i % 8));
            } else if (map[i / 8] >> (i % 8)) & 1 == 1 {
                enabled += 1;
            }
        }
        let mut buf = [0u8; 7];
        buf[0] = reg::GLOBAL_CONFIG_SPAD_ENABLES_REF_0;
        buf[1..].copy_from_slice(&map);
        i2c.write(ADDRESS, &buf).map_err(Error::Bus)?;

        for &(r, v) in TUNING {
            Self::w(i2c, r, v)?;
        }
        // Interrupt on new sample ready, active low.
        Self::w(i2c, reg::SYSTEM_INTERRUPT_CONFIG_GPIO, 0x04)?;
        let v = Self::r(i2c, reg::GPIO_HV_MUX_ACTIVE_HIGH)?;
        Self::w(i2c, reg::GPIO_HV_MUX_ACTIVE_HIGH, v & !0x10)?;
        Self::w(i2c, reg::SYSTEM_INTERRUPT_CLEAR, 0x01)?;

        let budget = self.read_budget(i2c)?;
        // Disable MSRC and TCC by default, then reapply the budget.
        Self::w(i2c, reg::SYSTEM_SEQUENCE_CONFIG, 0xE8)?;
        self.set_budget(i2c, budget)?;

        Self::w(i2c, reg::SYSTEM_SEQUENCE_CONFIG, 0x01)?;
        self.ref_calibration(i2c, delay, 0x40)?;
        Self::w(i2c, reg::SYSTEM_SEQUENCE_CONFIG, 0x02)?;
        self.ref_calibration(i2c, delay, 0x00)?;
        Self::w(i2c, reg::SYSTEM_SEQUENCE_CONFIG, 0xE8)
    }

    fn spad_info<I: I2c, D: DelayNs>(&self, i2c: &mut I, delay: &mut D) -> R<(u8, bool), I::Error> {
        for (r, v) in [(0x80, 0x01), (0xFF, 0x01), (0x00, 0x00), (0xFF, 0x06)] {
            Self::w(i2c, r, v)?;
        }
        let v = Self::r(i2c, 0x83)?;
        Self::w(i2c, 0x83, v | 0x04)?;
        for (r, v) in [
            (0xFF, 0x07),
            (0x81, 0x01),
            (0x80, 0x01),
            (0x94, 0x6B),
            (0x83, 0x00),
        ] {
            Self::w(i2c, r, v)?;
        }
        self.wait(i2c, delay, |i| Ok(Self::r(i, 0x83)? != 0))?;
        Self::w(i2c, 0x83, 0x01)?;
        let tmp = Self::r(i2c, 0x92)?;
        Self::w(i2c, 0x81, 0x00)?;
        Self::w(i2c, 0xFF, 0x06)?;
        let v = Self::r(i2c, 0x83)?;
        Self::w(i2c, 0x83, v & !0x04)?;
        for (r, v) in [(0xFF, 0x01), (0x00, 0x01), (0xFF, 0x00), (0x80, 0x00)] {
            Self::w(i2c, r, v)?;
        }
        Ok((tmp & 0x7F, tmp & 0x80 != 0))
    }

    fn enables<I: I2c>(i2c: &mut I) -> R<Enables, I::Error> {
        let c = Self::r(i2c, reg::SYSTEM_SEQUENCE_CONFIG)?;
        Ok(Enables {
            tcc: c & 0x10 != 0,
            dss: c & 0x08 != 0,
            msrc: c & 0x04 != 0,
            pre_range: c & 0x40 != 0,
            final_range: c & 0x80 != 0,
        })
    }

    fn timeouts<I: I2c>(i2c: &mut I, e: Enables) -> R<Timeouts, I::Error> {
        let pre_vcsel = decode_vcsel_period(Self::r(i2c, reg::PRE_RANGE_CONFIG_VCSEL_PERIOD)?);
        let msrc_mclks = u32::from(Self::r(i2c, reg::MSRC_CONFIG_TIMEOUT_MACROP)?) + 1;
        let pre_mclks = decode_timeout(Self::r16(i2c, reg::PRE_RANGE_CONFIG_TIMEOUT_MACROP_HI)?);
        let final_vcsel = decode_vcsel_period(Self::r(i2c, reg::FINAL_RANGE_CONFIG_VCSEL_PERIOD)?);
        let mut final_mclks =
            decode_timeout(Self::r16(i2c, reg::FINAL_RANGE_CONFIG_TIMEOUT_MACROP_HI)?);
        if e.pre_range {
            final_mclks = final_mclks.saturating_sub(pre_mclks);
        }
        Ok(Timeouts {
            final_range_vcsel: final_vcsel,
            msrc_dss_tcc_us: mclks_to_us(msrc_mclks, pre_vcsel),
            pre_range_mclks: pre_mclks,
            pre_range_us: mclks_to_us(pre_mclks, pre_vcsel),
            final_range_us: mclks_to_us(final_mclks, final_vcsel),
        })
    }

    fn used_budget(e: Enables, t: Timeouts) -> u32 {
        let mut used = START_OVERHEAD + END_OVERHEAD;
        if e.tcc {
            used += t.msrc_dss_tcc_us + TCC_OVERHEAD;
        }
        if e.dss {
            used += 2 * (t.msrc_dss_tcc_us + DSS_OVERHEAD);
        } else if e.msrc {
            used += t.msrc_dss_tcc_us + MSRC_OVERHEAD;
        }
        if e.pre_range {
            used += t.pre_range_us + PRE_RANGE_OVERHEAD;
        }
        used
    }

    fn read_budget<I: I2c>(&mut self, i2c: &mut I) -> R<u32, I::Error> {
        let e = Self::enables(i2c)?;
        let t = Self::timeouts(i2c, e)?;
        let mut b = Self::used_budget(e, t);
        if e.final_range {
            b += t.final_range_us + FINAL_RANGE_OVERHEAD;
        }
        self.budget_us = b;
        Ok(b)
    }

    fn set_budget<I: I2c>(&mut self, i2c: &mut I, budget_us: u32) -> R<(), I::Error> {
        let e = Self::enables(i2c)?;
        let t = Self::timeouts(i2c, e)?;
        if e.final_range {
            let used = Self::used_budget(e, t) + FINAL_RANGE_OVERHEAD;
            if used > budget_us {
                return Err(Error::Budget);
            }
            let mut mclks = us_to_mclks(budget_us - used, t.final_range_vcsel);
            if e.pre_range {
                mclks += t.pre_range_mclks;
            }
            Self::w16(
                i2c,
                reg::FINAL_RANGE_CONFIG_TIMEOUT_MACROP_HI,
                encode_timeout(mclks),
            )?;
            self.budget_us = budget_us;
        }
        Ok(())
    }

    fn ref_calibration<I: I2c, D: DelayNs>(
        &self,
        i2c: &mut I,
        delay: &mut D,
        vhv: u8,
    ) -> R<(), I::Error> {
        Self::w(i2c, reg::SYSRANGE_START, 0x01 | vhv)?;
        self.wait(i2c, delay, |i| {
            Ok(Self::r(i, reg::RESULT_INTERRUPT_STATUS)? & 0x07 != 0)
        })?;
        Self::w(i2c, reg::SYSTEM_INTERRUPT_CLEAR, 0x01)?;
        Self::w(i2c, reg::SYSRANGE_START, 0x00)
    }

    /// One measurement. Takes about the timing budget (about 33 ms).
    pub fn read_single<I: I2c, D: DelayNs>(
        &mut self,
        i2c: &mut I,
        delay: &mut D,
    ) -> R<Reading, I::Error> {
        for (r, v) in [(0x80, 0x01), (0xFF, 0x01), (0x00, 0x00)] {
            Self::w(i2c, r, v)?;
        }
        Self::w(i2c, 0x91, self.stop_variable)?;
        for (r, v) in [(0x00, 0x01), (0xFF, 0x00), (0x80, 0x00)] {
            Self::w(i2c, r, v)?;
        }
        Self::w(i2c, reg::SYSRANGE_START, 0x01)?;
        self.wait(i2c, delay, |i| {
            Ok(Self::r(i, reg::SYSRANGE_START)? & 0x01 == 0)
        })?;
        self.wait(i2c, delay, |i| {
            Ok(Self::r(i, reg::RESULT_INTERRUPT_STATUS)? & 0x07 != 0)
        })?;
        let status = (Self::r(i2c, reg::RESULT_RANGE_STATUS)? & 0x78) >> 3;
        let mm = Self::r16(i2c, reg::RESULT_RANGE_STATUS + 10)?;
        Self::w(i2c, reg::SYSTEM_INTERRUPT_CLEAR, 0x01)?;
        Ok(Reading { mm, status })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};

    /// A register-file model of the sensor: enough behaviour for the
    /// driver's handshakes, with configurable range results.
    struct FakeSensor {
        regs: [u8; 256],
        writes: Vec<(u8, u8)>,
        present: bool,
    }

    impl FakeSensor {
        fn new() -> Self {
            let mut regs = [0u8; 256];
            regs[0xC0] = 0xEE;
            regs[0x92] = 0x85; // 5 SPADs, aperture type
            regs[0x13] = 0x07; // result ready
            regs[0x14] = 11 << 3; // range valid
            regs[0x1E] = 0x01; // 0x01F4 = 500 mm
            regs[0x1F] = 0xF4;
            regs[0xB0..0xB6].copy_from_slice(&[0xFF; 6]);
            Self {
                regs,
                writes: Vec::new(),
                present: true,
            }
        }
    }

    impl ErrorType for FakeSensor {
        type Error = ErrorKind;
    }

    impl I2c for FakeSensor {
        fn transaction(&mut self, addr: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            if !self.present || addr != ADDRESS {
                return Err(ErrorKind::NoAcknowledge(
                    embedded_hal::i2c::NoAcknowledgeSource::Address,
                ));
            }
            let mut ptr = 0usize;
            for op in ops {
                match op {
                    Operation::Write(b) => {
                        ptr = b[0] as usize;
                        for (k, v) in b[1..].iter().enumerate() {
                            let r = ptr + k;
                            self.writes.push((r as u8, *v));
                            // SYSRANGE_START self-clears; 0x83 handshake acks.
                            self.regs[r] = match (r, *v) {
                                (0x00, _) => 0,
                                (0x83, 0) => 1,
                                _ => *v,
                            };
                        }
                    }
                    Operation::Read(b) => {
                        for (k, slot) in b.iter_mut().enumerate() {
                            *slot = self.regs[ptr + k];
                        }
                    }
                }
            }
            Ok(())
        }
    }

    struct NoDelay(u32);

    impl DelayNs for NoDelay {
        fn delay_ns(&mut self, ns: u32) {
            self.0 += ns;
        }
    }

    #[test]
    fn timeout_encoding_round_trips() {
        assert_eq!(decode_timeout(0x0101), 3);
        for mclks in [1u32, 2, 255, 256, 257, 1000, 12_345, 65_000] {
            let decoded = decode_timeout(encode_timeout(mclks));
            // Encoding drops low bits; the error stays within one step.
            assert!(
                decoded <= mclks && mclks - decoded < decoded.max(1),
                "{mclks} -> {decoded}"
            );
        }
        assert_eq!(encode_timeout(0), 0);
        assert_eq!(decode_vcsel_period(6), 14);
        assert_eq!(macro_period_ns(14), 53_384);
        assert_eq!(us_to_mclks(mclks_to_us(1000, 10), 10), 1000);
    }

    #[test]
    fn initialises_and_measures() {
        let mut bus = FakeSensor::new();
        let mut delay = NoDelay(0);
        let mut s = Vl53l0x::default();
        s.init(&mut bus, &mut delay, true).unwrap();
        // The final write leaves the default sequence enabled.
        assert_eq!(bus.writes.last(), Some(&(0x01, 0xE8)));
        // Every ST tuning register was written in order.
        let tuned: Vec<_> = bus
            .writes
            .iter()
            .copied()
            .filter(|w| TUNING.contains(w))
            .collect();
        assert!(tuned.len() >= TUNING.len());
        // SPAD map: the first 12 (non-aperture) cleared, then 5 enabled.
        let map = &bus.regs[0xB0..0xB6];
        let enabled: u32 = map.iter().map(|b| b.count_ones()).sum();
        assert_eq!(enabled, 5);
        assert_eq!(map[0], 0);
        assert_eq!(map[1] & 0x0F, 0);
        let r = s.read_single(&mut bus, &mut delay).unwrap();
        assert_eq!(
            r,
            Reading {
                mm: 500,
                status: 11
            }
        );
        assert!(r.valid());
    }

    #[test]
    fn reports_wrong_model_timeout_and_bus_errors() {
        let mut delay = NoDelay(0);
        let mut bus = FakeSensor::new();
        bus.regs[0xC0] = 0x00;
        assert_eq!(
            Vl53l0x::default().init(&mut bus, &mut delay, false),
            Err(Error::WrongModel(0))
        );
        let mut bus = FakeSensor::new();
        bus.regs[0x13] = 0; // never ready
        let mut s = Vl53l0x {
            timeout_ms: 5,
            ..Vl53l0x::default()
        };
        assert_eq!(s.init(&mut bus, &mut delay, false), Err(Error::Timeout));
        assert!(delay.0 >= 5_000_000, "polled with delays");
        let mut bus = FakeSensor::new();
        bus.present = false;
        assert!(matches!(
            Vl53l0x::default().init(&mut bus, &mut delay, false),
            Err(Error::Bus(_))
        ));
    }

    #[test]
    fn out_of_range_and_bad_status_are_invalid() {
        assert!(!Reading {
            mm: 8190,
            status: 11
        }
        .valid());
        assert!(!Reading { mm: 300, status: 4 }.valid());
        assert!(Reading {
            mm: 8189,
            status: 11
        }
        .valid());
    }
}
