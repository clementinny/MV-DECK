//! How strongly, where and how often the deck transmits, and what is allowed
//! without a licence.
//!
//! The person chooses frequency and power. Outside the licence-free limits
//! the deck warns and sends only after a confirmation, see [`rule`]. Used by
//! the firmware, which holds to it, and by the simulator and the
//! application, so that they agree.
use crate::field::radio_rule as is;
use crate::radio::{Radio, LORA, NRF24_LENGTH};

// ┌──────────────────────────────────────────────────────────────────────┐
// │ TRANSMIT POWER after every start of the deck, 1 to 100, in per cent  │
// │ of the most the radio can do. The Radio application changes it until │
// │ the next start and warns above what is allowed without a licence.    │
// └──────────────────────────────────────────────────────────────────────┘
pub const TRANSMIT_POWER_PERCENT: u32 = 1;

const _: () = assert!(
    TRANSMIT_POWER_PERCENT >= 1 && TRANSMIT_POWER_PERCENT <= 100,
    "TRANSMIT_POWER_PERCENT is a percentage of the radio's strongest level: 1 to 100"
);

/// Gain of an amplifier on the nRF24L01+ module. The module is not
/// identified yet, so the kind with an amplifier is assumed; without one the
/// signal is this much weaker than stated.
const NRF24_AMPLIFIER_DB: i8 = 20;

/// Longest message to send. The nRF24L01+ takes 32 bytes.
pub const SEND_MAX: usize = 60;

/// Licence-free bands in kHz with their limit in µW, for Europe. All are
/// held to 1 % of the time, although some allow more.
const BANDS: [(Radio, i32, i32, u32); 5] = [
    (Radio::Lora, 868_000, 868_600, 25_000),
    // More is allowed here, up to 500 mW, but not checked at its source.
    (Radio::Lora, 869_400, 869_650, 25_000),
    (Radio::Cc1101, 433_050, 434_790, 10_000),
    (Radio::Cc1101, 868_000, 868_600, 25_000),
    // 10 mW with the antenna's gain; half of it is left for the antenna.
    (Radio::Nrf24, 2_400_000, 2_483_500, 5_000),
];

/// An output level: the chip's code and the nominal power at the antenna.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub code: u8,
    pub dbm: i8,
}

impl Level {
    /// The SX1262 needs its amplifier's strong setting for this level.
    pub fn strong(&self) -> bool {
        self.dbm > 14
    }
}

/// Half the width of the signal, kHz.
fn half_width(radio: Radio) -> i32 {
    match radio {
        Radio::Lora => 63,
        Radio::Cc1101 => 60,
        Radio::Nrf24 => 1_000,
    }
}

/// Emergency services, in kHz: the police, ambulance and fire networks, and
/// distress beacons. The deck never sends there, confirmed or not.
const NEVER: [(i32, i32); 2] = [(380_000, 400_000), (406_000, 406_100)];

/// The licence-free limit at this frequency in µW, or `None` outside the
/// licence-free bands. The whole signal has to lie inside the band.
pub fn limit_uw(radio: Radio, khz: i32) -> Option<u32> {
    let w = half_width(radio);
    BANDS
        .iter()
        .find(|(r, lo, hi, _)| *r == radio && khz - w >= *lo && khz + w <= *hi)
        .map(|b| b.3)
}

/// The modulations that may be sent. The LoRaWAN and Meshtastic settings are
/// for listening: other people's networks would receive the packets.
pub fn preset_sends(radio: Radio, preset: i32) -> bool {
    radio != Radio::Lora || (0..6).contains(&preset)
}

/// µW of whole dBm from −30 to 29.
pub(crate) fn microwatts(dbm: i8) -> u32 {
    const DECADE: [u32; 10] = [
        1_000, 1_259, 1_585, 1_995, 2_512, 3_162, 3_981, 5_012, 6_310, 7_943,
    ];
    let (tens, ones) = (dbm.div_euclid(10), dbm.rem_euclid(10));
    let v = DECADE[ones as usize];
    if tens >= 0 {
        v * 10u32.pow(tens as u32)
    } else {
        v / 10u32.pow(tens.unsigned_abs().into())
    }
}

/// The chip's levels, weakest first.
fn levels(radio: Radio, khz: i32) -> impl Iterator<Item = Level> {
    // CC1101 data sheet, table 39.
    const AT_315: [(u8, i8); 8] = [
        (0x12, -30),
        (0x0D, -20),
        (0x1C, -15),
        (0x34, -10),
        (0x51, 0),
        (0x85, 5),
        (0xCB, 7),
        (0xC2, 10),
    ];
    const AT_433: [(u8, i8); 8] = [
        (0x12, -30),
        (0x0E, -20),
        (0x1D, -15),
        (0x34, -10),
        (0x60, 0),
        (0x84, 5),
        (0xC8, 7),
        (0xC0, 10),
    ];
    const AT_868: [(u8, i8); 8] = [
        (0x03, -30),
        (0x0F, -20),
        (0x1E, -15),
        (0x27, -10),
        (0x50, 0),
        (0x81, 5),
        (0xCB, 7),
        (0xC2, 10),
    ];
    const AT_915: [(u8, i8); 8] = [
        (0x03, -30),
        (0x0E, -20),
        (0x1E, -15),
        (0x27, -10),
        (0x8E, 0),
        (0xCD, 5),
        (0xC7, 7),
        (0xC0, 10),
    ];
    (0..40).map_while(move |k: u8| {
        let (code, dbm) = match radio {
            // 1 dB a step. Up to 14 dBm its amplifier is set for 14 dBm at
            // code 22, above that for 22 dBm; see `Level::strong`.
            Radio::Lora if k < 40 => {
                let dbm = k as i8 - 17;
                (if dbm > 14 { dbm } else { dbm + 8 } as u8, dbm)
            }
            Radio::Lora => return None,
            Radio::Cc1101 => {
                let table = match khz {
                    ..370_000 => &AT_315,
                    370_000..600_000 => &AT_433,
                    600_000..890_000 => &AT_868,
                    _ => &AT_915,
                };
                *table.get(usize::from(k))?
            }
            Radio::Nrf24 if k < 4 => (k, NRF24_AMPLIFIER_DB - 18 + 6 * k as i8),
            Radio::Nrf24 => return None,
        };
        Some(Level { code, dbm })
    })
}

/// The strongest level within `percent` of the most this radio can do, or
/// the weakest it has.
pub fn level_at(radio: Radio, khz: i32, percent: i32) -> Level {
    let all = || levels(radio, khz);
    let first = all().next().expect("every radio has levels");
    let most = microwatts(all().last().unwrap_or(first).dbm);
    // Whole dBm are rounded: 5012 µW counts as 5 mW.
    let most = most * percent.clamp(1, 100) as u32 * 101 / 10_000;
    let within = |l: &Level| microwatts(l.dbm) <= most;
    all().take_while(within).last().unwrap_or(first)
}

/// How these settings stand to the licence-free limits, a code of
/// [`crate::field::radio_rule`].
pub fn rule(radio: Radio, khz: i32, preset: i32, percent: i32) -> i32 {
    let w = half_width(radio);
    let touches = |(lo, hi): &(i32, i32)| khz + w > *lo && khz - w < *hi;
    if !preset_sends(radio, preset) || NEVER.iter().any(touches) {
        return is::NEVER;
    }
    match limit_uw(radio, khz) {
        None => is::BAND,
        // Rounded as above.
        Some(l) if microwatts(level_at(radio, khz, percent).dbm) > l * 101 / 100 => is::POWER,
        Some(_) => is::PERMITTED,
    }
}

/// Nominal power in 0.01 dBm of a packet sent with these settings, or `None`
/// where the deck never sends.
pub fn power_cdbm(radio: Radio, khz: i32, preset: i32, percent: i32) -> Option<i32> {
    let sends = rule(radio, khz, preset, percent) != is::NEVER;
    sends.then(|| i32::from(level_at(radio, khz, percent).dbm) * 100)
}

/// The licence-free limit in 0.01 dBm, for telling the person.
pub fn limit_cdbm(radio: Radio, khz: i32) -> Option<i32> {
    let limit = limit_uw(radio, khz)? * 101 / 100;
    let dbm = (-30..30).rev().find(|d| microwatts(*d) <= limit)?;
    Some(i32::from(dbm) * 100)
}

/// Bytes one packet may carry.
pub fn longest(radio: Radio) -> usize {
    match radio {
        Radio::Nrf24 => NRF24_LENGTH as usize,
        _ => SEND_MAX,
    }
}

/// Time on the air of a packet with `n` bytes, in µs.
pub fn airtime_us(radio: Radio, preset: i32, n: usize) -> u32 {
    let n = n as u32;
    let preset = usize::try_from(preset).unwrap_or(0);
    match radio {
        Radio::Lora => {
            let p = LORA[preset.min(LORA.len() - 1)];
            let (sf, khz) = (u32::from(p.spreading), u32::from(p.bandwidth_khz));
            let symbol = (1_000 << sf) / khz;
            let slow = u32::from(symbol >= 16_000);
            // SX1262 data sheet, 6.1.4: checksum, header, coding rate 4/5.
            let bits = (8 * n + 44).saturating_sub(4 * sf);
            let symbols = 8 + 5 * bits.div_ceil(4 * (sf - 2 * slow));
            // The preamble: 8 symbols and 4.25.
            symbol * (symbols + 12) + symbol / 4
        }
        Radio::Cc1101 => {
            let baud = if preset == 0 { 38_400 } else { 4_800 };
            // Preamble, sync word twice, length and checksum: 11 bytes.
            (n + 11) * 8_000_000 / baud
        }
        // Always 40 bytes with preamble, address and checksum.
        Radio::Nrf24 => [320, 160, 1_280][preset.min(2)],
    }
}

/// Counts time on the air: at most 1 % of any hour.
///
/// A tenth of the hour's 36 s is ready at once, and the rest comes back
/// steadily.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Air {
    left_us: u32,
    at_us: u64,
}

impl Air {
    pub const FULL_US: u32 = 3_600_000;

    pub const fn new(now_us: u64) -> Self {
        Self {
            left_us: Self::FULL_US,
            at_us: now_us,
        }
    }

    pub fn left_us(&self, now_us: u64) -> u32 {
        let back = now_us.saturating_sub(self.at_us) / 1_000 * 9;
        let full = u64::from(Self::FULL_US);
        (u64::from(self.left_us) + back).min(full) as u32
    }

    /// Use `us` of it. False, and nothing used, when there is not enough.
    pub fn spend(&mut self, us: u32, now_us: u64) -> bool {
        let left = self.left_us(now_us);
        let enough = left >= us;
        if enough {
            *self = Self {
                left_us: left - us,
                at_us: now_us,
            };
        }
        enough
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_percentage_is_of_the_strongest_level() {
        for (radio, khz) in [
            (Radio::Lora, 868_100),
            (Radio::Cc1101, 315_000),
            (Radio::Cc1101, 433_920),
            (Radio::Cc1101, 868_300),
            (Radio::Cc1101, 915_000),
            (Radio::Nrf24, 2_476_000),
        ] {
            let mut last = i8::MIN;
            for percent in 1..=100 {
                let l = level_at(radio, khz, percent);
                assert!(l.dbm >= last, "a larger number is never weaker");
                last = l.dbm;
            }
            assert_eq!(level_at(radio, khz, 101), level_at(radio, khz, 100));
        }
        let dbm = |r, khz, p| level_at(r, khz, p).dbm;
        let lora = [100, 50, 20, 10, 1].map(|p| dbm(Radio::Lora, 868_100, p));
        assert_eq!(lora, [22, 19, 15, 12, 2]);
        let level = |p| level_at(Radio::Lora, 868_100, p);
        assert_eq!((level(100).code, level(100).strong()), (22, true));
        assert_eq!((level(10).code, level(10).strong()), (20, false));
        let cc = [100, 50, 20, 5, 1].map(|p| dbm(Radio::Cc1101, 433_920, p));
        assert_eq!(cc, [10, 7, 0, -10, -10]);
        let nrf = [100, 25, 1].map(|p| dbm(Radio::Nrf24, 2_476_000, p));
        assert_eq!(nrf, [20, 14, 2]);
    }

    #[test]
    fn the_rule_tells_band_and_power_apart() {
        for (radio, khz, preset, percent, want) in [
            (Radio::Lora, 868_100, 0, 1, is::PERMITTED),
            (Radio::Lora, 868_100, 0, 15, is::PERMITTED),
            (Radio::Lora, 868_100, 0, 20, is::POWER),
            (Radio::Lora, 868_800, 0, 1, is::BAND),
            (Radio::Lora, 915_000, 0, 100, is::BAND),
            (Radio::Lora, 868_100, 6, 1, is::NEVER),
            (Radio::Cc1101, 433_920, 0, 100, is::PERMITTED),
            (Radio::Cc1101, 315_000, 0, 1, is::BAND),
            (Radio::Cc1101, 390_000, 0, 1, is::NEVER),
            (Radio::Cc1101, 400_050, 0, 1, is::NEVER),
            (Radio::Cc1101, 400_100, 0, 1, is::BAND),
            (Radio::Cc1101, 406_050, 0, 1, is::NEVER),
            (Radio::Nrf24, 2_476_000, 0, 1, is::PERMITTED),
            (Radio::Nrf24, 2_476_000, 0, 100, is::POWER),
            (Radio::Nrf24, 2_500_000, 0, 1, is::BAND),
        ] {
            let got = rule(radio, khz, preset, percent);
            assert_eq!(got, want, "{radio:?} {khz} {preset} {percent}");
            let power = power_cdbm(radio, khz, preset, percent);
            assert_eq!(power.is_none(), want == is::NEVER);
        }
        assert_eq!(limit_cdbm(Radio::Lora, 868_100), Some(1_400));
        assert_eq!(limit_cdbm(Radio::Cc1101, 433_920), Some(1_000));
        assert_eq!(limit_cdbm(Radio::Nrf24, 2_476_000), Some(700));
        assert_eq!(limit_cdbm(Radio::Lora, 915_000), None);
    }

    #[test]
    fn the_licence_free_bands() {
        for (radio, khz, ok) in [
            (Radio::Lora, 868_100, true),
            (Radio::Lora, 868_025, false),
            (Radio::Lora, 868_800, false),
            (Radio::Lora, 869_525, true),
            (Radio::Lora, 915_000, false),
            (Radio::Cc1101, 433_920, true),
            (Radio::Cc1101, 433_050, false),
            (Radio::Cc1101, 315_000, false),
            (Radio::Cc1101, 868_300, true),
            (Radio::Nrf24, 2_476_000, true),
            (Radio::Nrf24, 2_400_000, false),
            (Radio::Nrf24, 2_500_000, false),
        ] {
            assert_eq!(limit_uw(radio, khz).is_some(), ok, "{radio:?} {khz}");
        }
        assert!(preset_sends(Radio::Lora, 5) && !preset_sends(Radio::Lora, 6));
    }

    #[test]
    fn time_on_the_air() {
        // Worked by hand from the data sheet: SF7 and SF12, 125 kHz, 15 bytes.
        assert_eq!(airtime_us(Radio::Lora, 0, 15), 46_336);
        assert_eq!(airtime_us(Radio::Lora, 5, 15), 1_155_072);
        assert_eq!(airtime_us(Radio::Cc1101, 0, 13), 5_000);
        for (radio, preset) in [(Radio::Lora, 5), (Radio::Cc1101, 1), (Radio::Nrf24, 2)] {
            assert!(airtime_us(radio, preset, SEND_MAX) < Air::FULL_US);
        }
    }

    #[test]
    fn no_hour_has_more_than_one_percent() {
        let mut air = Air::new(0);
        let (mut now, mut used) = (0u64, 0u64);
        while now < 3_600_000_000 {
            if air.spend(46_336, now) {
                used += 46_336;
            }
            now += 50_000;
        }
        assert!((35_000_000..=36_000_000).contains(&used), "{used}");
    }
}
