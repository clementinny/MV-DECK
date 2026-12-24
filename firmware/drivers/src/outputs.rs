//! What the DC supply and the generator may do, independent of the
//! hardware, so the rules are tested on the host.
//!
//! DC supply rules (HW-08):
//! - off at boot and after every reset;
//! - the output can only be switched on in a build made with the output
//!   unlocked, and never while protection is latched;
//! - any valid frame from the host is a sign of life; while the output is
//!   on and none arrives for [`LINK_TIMEOUT_US`], the output goes off and
//!   `LINK_LOST` is latched, so a reconnect leaves it off until the person
//!   clears protection and switches it on again;
//! - the output's own meter is compared with the setting, and an output
//!   that stays too high is switched off and latched as over-voltage;
//! - the independent cut-off (HW-12) latches on its own; its state is only
//!   reported here, and clearing is refused while its cause persists;
//! - the output is refused unless its guard works: the output's meter, whose
//!   alert follows the setting, and the cut-off's control lines. Losing
//!   either while on switches off and latches `FAULT`;
//! - no more power than the battery can carry beside the rest of the deck:
//!   more is refused, and when the battery gives more than its limit twice
//!   in a row the output goes off and `INPUT_LOW` is latched, before the
//!   deck's main switch cuts everything;
//! - if switching off cannot be confirmed by reading the converter back,
//!   `FAULT` is latched and reported.
use mv_deck_protocol::field::{dc, generator as g, protection, waveform};
use mv_deck_protocol::{power, status};

/// The host sends a frame at least every 250 ms while a DC output is on.
pub const HOST_KEEPALIVE_US: u64 = 250_000;
pub const LINK_TIMEOUT_US: u64 = 1_000_000;

/// After switching on or changing the voltage, the output may take this long
/// to settle before it is compared with the setting.
pub const SETTLE_US: u64 = 2_000_000;

/// Highest output accepted for a setting: 5 % or 0.3 V above it, whichever is
/// more. A proposal, to be tightened once the converter has been measured.
pub fn voltage_ceiling_uv(set_uv: i32) -> i32 {
    set_uv + (set_uv / 20).max(300_000)
}

/// Limit for the output meter's alert, which trips the cut-off without the
/// ESP32: 10 % or 0.5 V above the setting. It lies above the firmware's own
/// ceiling, so that the firmware acts first.
pub fn alert_limit_uv(set_uv: i32) -> i32 {
    set_uv + (set_uv / 10).max(500_000)
}

/// Decides when the alert limit has to be written. A higher limit goes in
/// before the converter is raised. A lower one waits until the output had
/// time to fall, or the cut-off would trip on every step down.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlertLimit {
    written: Option<i32>,
}

impl AlertLimit {
    pub fn due(&self, supply: &DcSupply, now_us: u64) -> Option<i32> {
        let want = alert_limit_uv(supply.voltage_uv);
        match self.written {
            Some(w) if w == want => None,
            Some(w) if w > want && supply.output && now_us < supply.settled_at_us => None,
            _ => Some(want),
        }
    }

    pub fn written(&mut self, uv: i32) {
        self.written = Some(uv);
    }

    /// The meter was lost or refused the value: write again when it is back.
    pub fn unknown(&mut self) {
        self.written = None;
    }
}

/// Design targets of MVZ-PSU-A1, not yet measured (HW-08).
pub mod dc_limits {
    pub const VOLTAGE_MIN_UV: i32 = 1_000_000;
    pub const VOLTAGE_MAX_UV: i32 = 12_000_000;
    pub const VOLTAGE_STEP_UV: i32 = 10_000;
    pub const CURRENT_MIN_UA: i32 = 10_000;
    pub const CURRENT_MAX_UA: i32 = 1_000_000;
    pub const CURRENT_STEP_UA: i32 = 10_000;
}

/// AD9833 at the provisional 25 MHz clock (HW-07).
pub mod gen_limits {
    pub const FREQUENCY_MIN_CHZ: i32 = 0;
    /// MCLK / 2, the theoretical limit; the useful range at the BNC is lower.
    pub const FREQUENCY_MAX_CHZ: i32 = 1_250_000_000;
    pub const FREQUENCY_STEP_CHZ: i32 = 1;
    pub const PHASE_MAX_MDEG: i32 = 359_999;
    /// Nominal sine and triangle output of the bare chip, µVpp and µV.
    pub const AMPLITUDE_UVPP: i32 = 612_000;
    pub const OFFSET_UV: i32 = 344_000;
}

fn in_range(v: i32, lo: i32, hi: i32, step: i32) -> bool {
    v >= lo && v <= hi && (v - lo) % step == 0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DcSupply {
    pub output: bool,
    pub voltage_uv: i32,
    pub current_ua: i32,
    pub protection: i32,
    /// From the converter's status: constant current while limiting.
    pub constant_current: bool,
    /// Set at build time; without it OUTPUT = 1 is refused as unsafe.
    pub unlocked: bool,
    /// The output meter's alert and the cut-off's control lines both work.
    guarded: bool,
    /// The independent cut-off still sees its cause.
    unsafe_now: bool,
    last_host_us: u64,
    settled_at_us: u64,
    /// Readings in a row above the ceiling.
    high: u8,
    /// Measured at the output, µW.
    output_uw: i64,
    /// What the battery can carry, mW, −1 not known.
    power_max_mw: i32,
    /// Battery readings in a row above its limit.
    heavy: u8,
}

impl DcSupply {
    pub fn new(unlocked: bool) -> Self {
        Self {
            output: false,
            voltage_uv: dc_limits::VOLTAGE_MIN_UV,
            current_ua: 100_000,
            protection: 0,
            constant_current: false,
            unlocked,
            guarded: false,
            unsafe_now: false,
            last_host_us: 0,
            settled_at_us: 0,
            high: 0,
            output_uw: 0,
            power_max_mw: -1,
            heavy: 0,
        }
    }

    /// More than the battery can carry with these settings?
    fn too_much(&self, voltage_uv: i32, current_ua: i32) -> bool {
        power::too_much(voltage_uv, current_ua, self.power_max_mw)
    }

    /// May this setting replace the present one while the output is on? One
    /// that takes less always may.
    fn carried(&self, voltage_uv: i32, current_ua: i32) -> bool {
        let product = |v: i32, a: i32| i64::from(v) * i64::from(a);
        !self.output
            || !self.too_much(voltage_uv, current_ua)
            || product(voltage_uv, current_ua) <= product(self.voltage_uv, self.current_ua)
    }

    /// What the output's meter shows, for working out the deck's own use.
    pub fn output_power(&mut self, uv: i32, ua: i32) {
        self.output_uw = i64::from(uv) * i64::from(ua) / 1_000_000;
    }

    /// The battery's voltage and the current out of it, or `None` without a
    /// power board, when nothing is known. True when the output just went off
    /// because the battery gave more than its limit.
    pub fn battery(&mut self, reading: Option<(i32, i32)>) -> bool {
        let Some((uv, ua)) = reading else {
            (self.power_max_mw, self.heavy) = (-1, 0);
            return false;
        };
        let output_uw = if self.output { self.output_uw } else { 0 };
        self.power_max_mw = power::for_output_mw((uv, ua), output_uw);
        if !self.output || ua <= power::LIMIT_UA {
            self.heavy = 0;
            return false;
        }
        self.heavy += 1;
        if self.heavy < 2 {
            return false;
        }
        self.heavy = 0;
        self.output = false;
        self.protection |= protection::INPUT_LOW;
        true
    }

    pub fn mode(&self) -> i32 {
        match (self.output, self.constant_current) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        }
    }

    /// A valid frame arrived from the host.
    pub fn host_seen(&mut self, now_us: u64) {
        self.last_host_us = now_us;
    }

    /// Apply a SET. Returns the ACK status; the caller programs the
    /// converter when it is OK.
    pub fn set(&mut self, field: u8, value: i32, now_us: u64) -> u8 {
        use dc_limits::*;
        match field {
            dc::OUTPUT => match value {
                0 => self.output = false,
                1 if !self.unlocked || !self.guarded || self.protection != 0 => {
                    return status::UNSAFE
                }
                1 if !self.output && self.too_much(self.voltage_uv, self.current_ua) => {
                    return status::UNSAFE
                }
                1 => {
                    self.output = true;
                    self.last_host_us = now_us;
                    self.settled_at_us = now_us + SETTLE_US;
                    self.high = 0;
                }
                _ => return status::INVALID,
            },
            dc::VOLTAGE_SET if in_range(value, VOLTAGE_MIN_UV, VOLTAGE_MAX_UV, VOLTAGE_STEP_UV) => {
                if !self.carried(value, self.current_ua) {
                    return status::UNSAFE;
                }
                self.voltage_uv = value;
                self.settled_at_us = now_us + SETTLE_US;
                self.high = 0;
            }
            dc::CURRENT_SET if in_range(value, CURRENT_MIN_UA, CURRENT_MAX_UA, CURRENT_STEP_UA) => {
                if !self.carried(self.voltage_uv, value) {
                    return status::UNSAFE;
                }
                self.current_ua = value;
            }
            dc::PROTECTION if value == 0 && self.unsafe_now => return status::UNSAFE,
            dc::PROTECTION if value == 0 => self.protection = 0,
            dc::VOLTAGE_SET | dc::CURRENT_SET | dc::PROTECTION => return status::INVALID,
            _ => return status::UNSUPPORTED,
        }
        status::OK
    }

    /// Call every loop. True when the link timeout just switched the output off.
    pub fn tick(&mut self, now_us: u64) -> bool {
        if self.output && now_us.saturating_sub(self.last_host_us) > LINK_TIMEOUT_US {
            self.output = false;
            self.protection |= protection::LINK_LOST;
            return true;
        }
        false
    }

    /// Fold the converter's status in. Short circuit and over-voltage latch
    /// and switch the output off.
    pub fn converter_status(&mut self, short_circuit: bool, over_voltage: bool, limiting: bool) {
        self.constant_current = self.output && limiting;
        if short_circuit {
            self.protection |= protection::FAULT;
        }
        if over_voltage {
            self.protection |= protection::OVER_VOLTAGE;
        }
        if short_circuit || over_voltage {
            self.output = false;
        }
    }

    /// Compare the measured output with the setting. Two readings in a row
    /// above the ceiling switch the output off; true when that just happened.
    pub fn measured(&mut self, output_uv: i32, now_us: u64) -> bool {
        if !self.output || now_us < self.settled_at_us {
            return false;
        }
        if output_uv <= voltage_ceiling_uv(self.voltage_uv) {
            self.high = 0;
            return false;
        }
        self.high += 1;
        if self.high < 2 {
            return false;
        }
        self.high = 0;
        self.output = false;
        self.protection |= protection::OVER_VOLTAGE;
        true
    }

    /// Say whether the guard works. True when losing it just switched the
    /// output off.
    pub fn guard(&mut self, works: bool) -> bool {
        self.guarded = works;
        if works || !self.output {
            return false;
        }
        self.output = false;
        self.protection |= protection::FAULT;
        true
    }

    /// Report the independent cut-off: `latched` when it has disconnected the
    /// output, `cause` while the reason is still there.
    pub fn cutoff_status(&mut self, latched: bool, cause: bool) {
        self.unsafe_now = cause;
        if latched {
            self.protection |= protection::SAFETY_CUTOFF;
            self.output = false;
        }
    }

    /// Switching off was not confirmed by reading the converter back.
    pub fn off_unconfirmed(&mut self) {
        self.output = false;
        self.protection |= protection::FAULT;
    }

    /// Every field as (field, value, writable), for STATE.
    pub fn fields(&self) -> [(u8, i32, bool); 12] {
        use dc_limits::*;
        [
            (dc::OUTPUT, i32::from(self.output), true),
            (dc::VOLTAGE_SET, self.voltage_uv, true),
            (dc::CURRENT_SET, self.current_ua, true),
            (dc::MODE, self.mode(), false),
            (dc::PROTECTION, self.protection, true),
            (dc::VOLTAGE_MIN, VOLTAGE_MIN_UV, false),
            (dc::VOLTAGE_MAX, VOLTAGE_MAX_UV, false),
            (dc::VOLTAGE_STEP, VOLTAGE_STEP_UV, false),
            (dc::CURRENT_MIN, CURRENT_MIN_UA, false),
            (dc::CURRENT_MAX, CURRENT_MAX_UA, false),
            (dc::CURRENT_STEP, CURRENT_STEP_UA, false),
            (dc::POWER_MAX, self.power_max_mw, false),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generator {
    pub output: bool,
    pub frequency_chz: i32,
    pub waveform: i32,
    pub phase_mdeg: i32,
}

impl Default for Generator {
    fn default() -> Self {
        Self {
            output: false,
            frequency_chz: 100_000,
            waveform: waveform::SINE,
            phase_mdeg: 0,
        }
    }
}

impl Generator {
    pub fn set(&mut self, field: u8, value: i32) -> u8 {
        use gen_limits::*;
        match field {
            g::OUTPUT if (0..=1).contains(&value) => self.output = value == 1,
            g::FREQUENCY
                if in_range(
                    value,
                    FREQUENCY_MIN_CHZ,
                    FREQUENCY_MAX_CHZ,
                    FREQUENCY_STEP_CHZ,
                ) =>
            {
                self.frequency_chz = value;
            }
            g::WAVEFORM if (0..=2).contains(&value) => self.waveform = value,
            g::PHASE if (0..=PHASE_MAX_MDEG).contains(&value) => self.phase_mdeg = value,
            g::OUTPUT | g::FREQUENCY | g::WAVEFORM | g::PHASE => return status::INVALID,
            _ => return status::UNSUPPORTED,
        }
        status::OK
    }

    /// Nominal amplitude, or -1 where it is not characterised (square).
    pub fn amplitude_uvpp(&self) -> i32 {
        if self.waveform == waveform::SQUARE {
            -1
        } else {
            gen_limits::AMPLITUDE_UVPP
        }
    }

    pub fn offset_uv(&self) -> i32 {
        if self.waveform == waveform::SQUARE {
            -1
        } else {
            gen_limits::OFFSET_UV
        }
    }

    pub fn fields(&self) -> [(u8, i32, bool); 10] {
        use gen_limits::*;
        [
            (g::OUTPUT, i32::from(self.output), true),
            (g::FREQUENCY, self.frequency_chz, true),
            (g::WAVEFORM, self.waveform, true),
            (g::PHASE, self.phase_mdeg, true),
            (g::AMPLITUDE, self.amplitude_uvpp(), false),
            (g::OFFSET, self.offset_uv(), false),
            (g::FREQUENCY_MIN, FREQUENCY_MIN_CHZ, false),
            (g::FREQUENCY_MAX, FREQUENCY_MAX_CHZ, false),
            (g::FREQUENCY_STEP, FREQUENCY_STEP_CHZ, false),
            (g::WAVEFORMS, 0b111, false),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unlocked() -> DcSupply {
        let mut s = DcSupply::new(true);
        s.guard(true);
        s
    }

    #[test]
    fn the_battery_limits_the_output() {
        let mut s = DcSupply::new(true);
        s.guard(true);
        assert_eq!(s.fields()[11], (dc::POWER_MAX, -1, false));
        // Without a power board nothing is known, and nothing is refused.
        s.set(dc::VOLTAGE_SET, 12_000_000, 0);
        s.set(dc::CURRENT_SET, 1_000_000, 0);
        assert_eq!(s.set(dc::OUTPUT, 1, 0), status::OK);
        s.set(dc::OUTPUT, 0, 0);
        // At 7.4 V about 5.6 W fit beside normal use.
        assert!(!s.battery(Some((7_400_000, 1_300_000))));
        let max = s.fields()[11].1;
        assert!((5_000..6_000).contains(&max), "{max}");
        assert_eq!(s.set(dc::OUTPUT, 1, 0), status::UNSAFE);
        assert!(!s.output);
        s.set(dc::VOLTAGE_SET, 5_000_000, 0);
        assert_eq!(s.set(dc::OUTPUT, 1, 0), status::OK);
        // Neither setting can go beyond it now, but both can go down.
        assert_eq!(s.set(dc::VOLTAGE_SET, 9_000_000, 0), status::UNSAFE);
        assert_eq!(s.voltage_uv, 5_000_000);
        assert_eq!(s.set(dc::CURRENT_SET, 900_000, 0), status::OK);
        assert_eq!(s.set(dc::VOLTAGE_SET, 5_500_000, 0), status::OK);
        // The deck itself needs more: less is still accepted.
        s.output_power(5_500_000, 900_000);
        assert!(!s.battery(Some((7_000_000, 2_200_000))));
        assert_eq!(s.set(dc::CURRENT_SET, 890_000, 0), status::OK);
        // One heavy reading is a peak, two are too much.
        assert!(!s.battery(Some((6_900_000, 2_400_000))));
        assert!(!s.battery(Some((7_000_000, 2_100_000))));
        assert!(!s.battery(Some((6_900_000, 2_400_000))));
        assert!(s.battery(Some((6_900_000, 2_400_000))));
        assert!(!s.output);
        assert_eq!(s.protection, protection::INPUT_LOW);
        assert_eq!(s.set(dc::OUTPUT, 1, 0), status::UNSAFE);
        // With the output off a heavy load is not the supply's doing.
        s.set(dc::PROTECTION, 0, 0);
        for _ in 0..5 {
            assert!(!s.battery(Some((6_900_000, 2_600_000))));
        }
        assert_eq!(s.protection, 0);
    }

    #[test]
    fn output_needs_a_working_guard() {
        let mut s = DcSupply::new(true);
        assert_eq!(s.set(dc::OUTPUT, 1, 0), status::UNSAFE);
        assert!(!s.guard(true), "nothing to switch off");
        assert_eq!(s.set(dc::OUTPUT, 1, 0), status::OK);
        assert!(!s.guard(true));
        assert!(s.guard(false));
        assert!(!s.output);
        assert_eq!(s.protection, protection::FAULT);
        assert!(!s.guard(false), "reported once");
        // The guard alone does not unlock anything.
        let mut s = DcSupply::new(false);
        s.guard(true);
        assert_eq!(s.set(dc::OUTPUT, 1, 0), status::UNSAFE);
    }

    #[test]
    fn alert_limit_rises_first_and_falls_last() {
        let mut s = unlocked();
        let mut a = AlertLimit::default();
        assert_eq!(a.due(&s, 0), Some(1_500_000));
        a.written(1_500_000);
        assert_eq!(a.due(&s, 0), None);
        s.set(dc::OUTPUT, 1, 0);
        s.set(dc::VOLTAGE_SET, 12_000_000, 0);
        assert_eq!(a.due(&s, 0), Some(13_200_000), "at once when higher");
        a.written(13_200_000);
        s.set(dc::VOLTAGE_SET, 5_000_000, 10);
        assert_eq!(a.due(&s, 10), None, "the output is still falling");
        assert_eq!(a.due(&s, 10 + SETTLE_US), Some(5_500_000));
        s.set(dc::OUTPUT, 0, 20);
        assert_eq!(a.due(&s, 20), Some(5_500_000), "off: no need to wait");
        a.written(5_500_000);
        a.unknown();
        assert_eq!(a.due(&s, 20), Some(5_500_000));
        for v in [1_000_000, 3_300_000, 12_000_000] {
            assert!(alert_limit_uv(v) > voltage_ceiling_uv(v));
        }
    }

    #[test]
    fn locked_build_refuses_the_output() {
        let mut s = DcSupply::new(false);
        assert!(!s.output, "off at boot");
        assert_eq!(s.set(dc::OUTPUT, 1, 0), status::UNSAFE);
        assert_eq!(s.set(dc::VOLTAGE_SET, 5_000_000, 0), status::OK);
        assert_eq!(s.set(dc::VOLTAGE_SET, 5_005_000, 0), status::INVALID);
        assert_eq!(s.set(dc::VOLTAGE_SET, 12_010_000, 0), status::INVALID);
        assert_eq!(s.set(dc::CURRENT_SET, 1_000_000, 0), status::OK);
        assert_eq!(s.set(dc::MODE, 1, 0), status::UNSUPPORTED);
    }

    #[test]
    fn link_loss_switches_off_and_latches() {
        let mut s = unlocked();
        assert_eq!(s.set(dc::OUTPUT, 1, 10_000_000), status::OK);
        for t in (10_250_000..=11_000_000).step_by(250_000) {
            s.host_seen(t);
            assert!(!s.tick(t + 1));
        }
        assert!(s.output);
        assert!(!s.tick(12_000_000), "exactly the timeout is still alive");
        assert!(s.tick(12_000_001));
        assert!(!s.output);
        assert_eq!(s.protection, protection::LINK_LOST);
        // Reconnecting does not switch it back on; clearing then asking does.
        s.host_seen(13_000_000);
        assert_eq!(s.set(dc::OUTPUT, 1, 13_000_000), status::UNSAFE);
        assert_eq!(s.set(dc::PROTECTION, 0, 13_000_000), status::OK);
        assert_eq!(s.set(dc::OUTPUT, 1, 13_000_000), status::OK);
        assert!(!s.tick(13_900_000));
    }

    #[test]
    fn converter_faults_latch() {
        let mut s = unlocked();
        s.set(dc::OUTPUT, 1, 0);
        s.converter_status(false, false, true);
        assert_eq!(s.mode(), 2);
        s.converter_status(true, false, false);
        assert!(!s.output);
        assert_eq!(s.protection, protection::FAULT);
        let mut s = unlocked();
        s.off_unconfirmed();
        assert_eq!(s.protection, protection::FAULT);
        assert_eq!(s.fields()[0], (dc::OUTPUT, 0, true));
    }

    #[test]
    fn cutoff_latches_and_clears_only_when_safe() {
        let mut s = unlocked();
        assert_eq!(s.set(dc::OUTPUT, 1, 0), status::OK);
        s.cutoff_status(true, true);
        assert!(!s.output);
        assert_eq!(s.set(dc::PROTECTION, 0, 1), status::UNSAFE);
        assert_eq!(s.set(dc::OUTPUT, 1, 1), status::UNSAFE);
        s.cutoff_status(true, false);
        assert_eq!(s.set(dc::PROTECTION, 0, 2), status::OK);
        s.cutoff_status(false, false);
        assert_eq!(s.protection, 0);
        assert!(!s.output, "stays off until asked");
        // A latch the reset did not release comes straight back.
        s.cutoff_status(true, false);
        assert_eq!(s.protection, protection::SAFETY_CUTOFF);
    }

    #[test]
    fn output_above_its_setting_switches_off() {
        let mut s = unlocked();
        s.set(dc::VOLTAGE_SET, 3_300_000, 0);
        s.set(dc::OUTPUT, 1, 0);
        assert!(!s.measured(12_000_000, SETTLE_US - 1), "still settling");
        assert!(!s.measured(3_600_000, SETTLE_US), "at the ceiling");
        assert!(
            !s.measured(3_600_001, SETTLE_US),
            "one reading is not enough"
        );
        assert!(!s.measured(3_300_000, SETTLE_US));
        assert!(!s.measured(4_000_000, SETTLE_US));
        assert!(s.measured(4_000_000, SETTLE_US));
        assert!(!s.output);
        assert_eq!(s.protection, protection::OVER_VOLTAGE);
        assert!(!s.measured(4_000_000, SETTLE_US), "off is not judged");
        assert_eq!(voltage_ceiling_uv(12_000_000), 12_600_000);
        // A lower setting gives the output time to fall.
        s.set(dc::PROTECTION, 0, 0);
        s.set(dc::VOLTAGE_SET, 12_000_000, 0);
        s.set(dc::OUTPUT, 1, 0);
        s.set(dc::VOLTAGE_SET, 5_000_000, SETTLE_US);
        assert!(!s.measured(9_000_000, SETTLE_US + 1));
        assert!(!s.measured(9_000_000, SETTLE_US + 2));
        assert!(s.output);
    }

    #[test]
    fn generator_fields_and_nominal_levels() {
        let mut gen = Generator::default();
        assert_eq!(gen.set(g::FREQUENCY, 1_250_000_000), status::OK);
        assert_eq!(gen.set(g::FREQUENCY, 1_250_000_001), status::INVALID);
        assert_eq!(gen.set(g::PHASE, 360_000), status::INVALID);
        assert_eq!(gen.set(g::PHASE, 90_000), status::OK);
        assert_eq!(gen.amplitude_uvpp(), 612_000);
        assert_eq!(gen.set(g::WAVEFORM, waveform::SQUARE), status::OK);
        assert_eq!(gen.amplitude_uvpp(), -1);
        assert_eq!(gen.set(g::AMPLITUDE, 1), status::UNSUPPORTED);
        assert!(gen
            .fields()
            .iter()
            .all(|f| f.2 == matches!(f.0, g::OUTPUT | g::FREQUENCY | g::WAVEFORM | g::PHASE)));
    }
}
