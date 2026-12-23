//! The FM transmitter, an Si4713 module: which frequencies and levels there
//! are, and how they stand to what is allowed.
//!
//! The deck cannot know what its antenna radiates, so it never says that a
//! level is allowed. It says how strong the signal can be at most, and
//! starts only after the person has confirmed that the transmitter is inside
//! a closed shielded box.
use crate::transmit::microwatts;

pub const MIN_KHZ: i32 = 76_000;
/// The whole signal stays below 108 MHz, where air navigation begins.
/// Nothing overrides this.
pub const MAX_KHZ: i32 = 107_900;
pub const STEP_KHZ: i32 = 50;
/// The broadcast band in Europe; the signal is 200 kHz wide.
pub const BAND_KHZ: (i32, i32) = (87_600, 107_900);
/// Most that is allowed there without a licence, radiated, in nW: Annex 13
/// of ERC/REC 70-03 and EN 301 357.
pub const LIMIT_NW: u32 = 50;

/// The strongest level the data sheet promises, and the weakest, in dBµV.
pub const STRONGEST: u8 = 115;
pub const WEAKEST: u8 = 88;

pub fn tunes(khz: i32) -> bool {
    (MIN_KHZ..=MAX_KHZ).contains(&khz) && khz % STEP_KHZ == 0
}

/// The level for this part of the greatest power. 1 % is the weakest level
/// there is.
pub fn level(percent: i32) -> u8 {
    // Per mille left after 0, 1, 2 … dB less.
    const LESS: [i32; 21] = [
        1000, 794, 631, 501, 398, 316, 251, 200, 158, 126, 100, 79, 63, 50, 40, 32, 25, 20, 16, 13,
        10,
    ];
    if percent <= 1 {
        return WEAKEST;
    }
    // Whole dB are rounded: 501 counts as a half.
    let most = percent.min(100) * 10 * 101 / 100;
    let k = LESS.iter().position(|v| *v <= most).unwrap_or(20);
    STRONGEST - k as u8
}

/// The power this level can give at most, into a perfect antenna of 50 Ω, in
/// µW. A piece of wire radiates far less.
pub fn at_most_uw(level: u8) -> u32 {
    // 0 dBm are 107 dBµV at 50 Ω.
    microwatts(level as i8 - 107)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_percentage_is_of_the_greatest_power() {
        assert_eq!(
            [100, 50, 25, 10, 2, 1].map(level),
            [115, 112, 109, 105, 98, 88]
        );
        assert!((1..100).all(|p| level(p) <= level(p + 1)));
        assert_eq!(level(0), WEAKEST);
        assert_eq!(level(900), STRONGEST);
        assert_eq!(at_most_uw(STRONGEST), 6_310);
        // Even the weakest can be above the limit, so none counts as allowed.
        assert!(at_most_uw(WEAKEST) * 1_000 > LIMIT_NW);
    }

    #[test]
    fn the_signal_never_reaches_air_navigation() {
        assert!(tunes(91_000) && tunes(76_000) && tunes(107_900));
        for khz in [75_950, 107_950, 108_000, 91_010, 0, i32::MAX] {
            assert!(!tunes(khz), "{khz}");
        }
    }
}
