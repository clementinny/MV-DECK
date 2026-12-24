//! The deck's power board, MVZ-PWR: switching off, and how much the battery
//! can carry. The figures are those of docs/hardware/power.md, provisional
//! until the packs have been tested.

/// Seconds that OFF_IN accepts.
pub const OFF_MIN_S: i32 = 3;
pub const OFF_MAX_S: i32 = 60;
/// A screen that was switched off comes on again when the host has been
/// silent for this long.
pub const SCREEN_SILENT_US: u64 = 3_000_000;

/// Charge states, CHG_STAT of the BQ25798.
pub mod charge {
    pub const NONE: i32 = 0;
    pub const TRICKLE: i32 = 1;
    pub const PRE: i32 = 2;
    pub const FAST: i32 = 3;
    pub const TAPER: i32 = 4;
    pub const TOP_OFF: i32 = 6;
    pub const DONE: i32 = 7;
}

/// What the charger says about itself, field CHARGER.
pub mod charger {
    /// The USB source gives all that it can or may.
    pub const AT_LIMIT: i32 = 1 << 0;
    /// Below about 0 °C, or no temperature sensor: charging waits.
    pub const COLD: i32 = 1 << 1;
    /// Cool: it charges with less current.
    pub const COOL: i32 = 1 << 2;
    /// Warm: it charges to a lower voltage.
    pub const WARM: i32 = 1 << 3;
    /// Above about 60 °C: charging waits.
    pub const HOT: i32 = 1 << 4;
    /// Charging took too long and was given up.
    pub const TIMEOUT: i32 = 1 << 5;
    /// The charger itself is hot and holds back.
    pub const CHIP_HOT: i32 = 1 << 6;
    pub const NO_BATTERY: i32 = 1 << 7;
    /// Over-voltage, over-current or a short circuit.
    pub const FAULT: i32 = 1 << 8;
    /// Something is plugged in, but not accepted as a source.
    pub const BAD_SOURCE: i32 = 1 << 9;
}

/// The main switch may begin to limit at this current, and the whole deck
/// goes dark with it. It belongs to R24 = 7.5 kOhm.
pub const LIMIT_UA: i32 = 2_230_000;
/// Reserved for the rest of the deck, µW: normal use.
pub const REST_UW: i64 = 10_200_000;
/// Of the power taken from the battery this part leaves the DC supply, %.
pub const EFFICIENCY: i64 = 88;
/// Most the DC supply gives, µW.
const MOST_UW: i64 = 12_000_000;

fn power_uw(uv: i32, ua: i32) -> i64 {
    i64::from(uv) * i64::from(ua) / 1_000_000
}

/// Power for the DC supply's output, mW, in whole 100 mW.
///
/// `battery` is the pack's voltage and the current out of it, and `output_uw`
/// what the supply gives already. A charger does not raise the limit, and
/// with one the deck's own use cannot be seen in the battery's current, so
/// normal use is assumed then.
pub fn for_output_mw(battery: (i32, i32), output_uw: i64) -> i32 {
    let (uv, ua) = battery;
    let taken = power_uw(uv, ua) - output_uw.max(0) * 100 / EFFICIENCY;
    let rest = taken.max(REST_UW);
    let left = (power_uw(uv, LIMIT_UA) - rest) * EFFICIENCY / 100;
    (left.clamp(0, MOST_UW) / 100_000 * 100) as i32
}

/// Could an output with these settings take more than `max_mw`?
pub fn too_much(voltage_uv: i32, current_ua: i32, max_mw: i32) -> bool {
    max_mw >= 0 && power_uw(voltage_uv, current_ua) > i64::from(max_mw) * 1_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_agrees_with_the_table_of_the_power_budget() {
        // docs/hardware/power.md: the DC supply beside normal use.
        for (mv, tenths) in [
            (8_400, 77),
            (7_800, 65),
            (7_400, 58),
            (7_000, 50),
            (6_600, 42),
        ] {
            let got = for_output_mw((mv * 1_000, 0), 0) / 100;
            assert!((tenths - got).abs() <= 3, "{mv} mV: {got} for {tenths}");
            assert!(got <= tenths, "never more than the table");
        }
    }

    #[test]
    fn more_use_by_the_deck_leaves_less_and_the_output_counts_once() {
        let v = 7_600_000;
        let calm = for_output_mw((v, 1_000_000), 0);
        assert_eq!(calm, for_output_mw((v, -900_000), 0), "charging");
        assert!(for_output_mw((v, 1_800_000), 0) < calm);
        assert_eq!(for_output_mw((v, 3_000_000), 0), 0);
        // 4.4 W at the output are 5 W from the battery.
        let on = for_output_mw((v, 1_342_105 + 657_895), 4_400_000);
        assert_eq!(on, calm);
        assert!(!too_much(5_000_000, 1_000_000, 5_000));
        assert!(too_much(5_000_000, 1_010_000, 5_000));
        assert!(!too_much(12_000_000, 1_000_000, -1), "not known");
    }
}
