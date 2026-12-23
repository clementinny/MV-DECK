//! The three SPI radios: settings the controller offers, packets heard and
//! signal levels. What may be sent is in [`crate::transmit`].
use crate::{subsystem, MAX_PAYLOAD};

/// Which radio. The code is also its place in lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Radio {
    /// SX1262 on the Core1262-HF.
    Lora,
    Cc1101,
    Nrf24,
}

impl Radio {
    pub const ALL: [Self; 3] = [Self::Lora, Self::Cc1101, Self::Nrf24];

    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.get(usize::from(v)).copied()
    }

    pub fn subsystem(self) -> u8 {
        match self {
            Self::Lora => subsystem::LORA,
            Self::Cc1101 => subsystem::CC1101,
            Self::Nrf24 => subsystem::NRF24,
        }
    }

    pub fn from_subsystem(sub: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.subsystem() == sub)
    }

    /// Lowest and highest frequency and the step, in kHz.
    pub fn range(self) -> (i32, i32, i32) {
        match self {
            // The band the Core1262-HF is made for.
            Self::Lora => (850_000, 930_000, 25),
            // The chip's own limits; it has gaps, see `tunes`.
            Self::Cc1101 => (300_000, 928_000, 10),
            Self::Nrf24 => (2_400_000, 2_525_000, 1_000),
        }
    }

    /// Can this radio be set to `khz`?
    pub fn tunes(self, khz: i32) -> bool {
        let (lo, hi, step) = self.range();
        let gap = self == Self::Cc1101
            && !matches!(khz, 300_000..=348_000 | 387_000..=464_000 | 779_000..=928_000);
        (lo..=hi).contains(&khz) && (khz - lo) % step == 0 && !gap
    }

    /// Settings on offer, by code. Codes are never reused.
    pub fn presets(self) -> &'static [&'static str] {
        match self {
            Self::Lora => &LORA_NAMES,
            Self::Cc1101 => &["38.4 kBaud", "4.8 kBaud"],
            Self::Nrf24 => &["1 Mbit/s", "2 Mbit/s", "250 kbit/s"],
        }
    }

    /// First frequency, step and number of points of a scan around `khz`.
    pub fn scan(self, khz: i32) -> (i32, i32, usize) {
        match self {
            Self::Nrf24 => (2_400_000, 1_000, 126),
            // The licence-free bands around 315, 433 and 868 MHz.
            _ if khz < 348_100 => (314_000, 50, 41),
            _ if khz < 464_100 => (433_000, 50, 37),
            _ => (863_000, 100, 71),
        }
    }
}

/// Modulation of one LoRa preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lora {
    pub spreading: u8,
    pub bandwidth_khz: u16,
    /// Sync word as the SX1262 registers hold it.
    pub sync: u16,
}

const PRIVATE: u16 = 0x1424;
const LORAWAN: u16 = 0x3444;
/// 0x2B, used by Meshtastic.
const MESHTASTIC: u16 = 0x24B4;

const fn lora(spreading: u8, bandwidth_khz: u16, sync: u16) -> Lora {
    Lora {
        spreading,
        bandwidth_khz,
        sync,
    }
}

pub const LORA: [Lora; 13] = [
    lora(7, 125, PRIVATE),
    lora(8, 125, PRIVATE),
    lora(9, 125, PRIVATE),
    lora(10, 125, PRIVATE),
    lora(11, 125, PRIVATE),
    lora(12, 125, PRIVATE),
    lora(7, 125, LORAWAN),
    lora(8, 125, LORAWAN),
    lora(9, 125, LORAWAN),
    lora(10, 125, LORAWAN),
    lora(11, 125, LORAWAN),
    lora(12, 125, LORAWAN),
    lora(11, 250, MESHTASTIC),
];
const LORA_NAMES: [&str; 13] = [
    "SF7",
    "SF8",
    "SF9",
    "SF10",
    "SF11",
    "SF12",
    "LoRaWAN SF7",
    "LoRaWAN SF8",
    "LoRaWAN SF9",
    "LoRaWAN SF10",
    "LoRaWAN SF11",
    "LoRaWAN SF12",
    "Meshtastic LongFast",
];

/// Address the deck's nRF24L01+ listens on, first byte on the air first.
/// The user's own nodes have to send to it.
pub const NRF24_ADDRESS: [u8; 5] = *b"MVDZ1";
/// Every nRF24L01+ packet has this length.
pub const NRF24_LENGTH: u8 = 32;

/// The packet arrived damaged: its checksum was wrong.
pub const DAMAGED: u8 = 1 << 0;
/// The deck sent this packet itself.
pub const SENT: u8 = 1 << 1;
/// Signal strength or signal-to-noise ratio the radio does not measure.
pub const NO_RSSI: i16 = i16::MIN;
pub const NO_SNR: i8 = i8::MIN;
const PACKET_HEAD: usize = 10;
/// Longest part of a packet that fits one message.
pub const PACKET_DATA: usize = MAX_PAYLOAD - PACKET_HEAD;

/// A packet heard: `radio u8 · flags u8 · kHz u32 · RSSI i16 · SNR i8 ·
/// length u8 · data`, little-endian.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet<'a> {
    pub radio: Radio,
    pub flags: u8,
    pub khz: u32,
    /// Half dBm.
    pub rssi: i16,
    /// Quarter dB.
    pub snr: i8,
    /// Length on the air. Longer than `data` when the end was cut off.
    pub length: u8,
    pub data: &'a [u8],
}

impl<'a> Packet<'a> {
    pub fn parse(p: &'a [u8]) -> Option<Self> {
        let (h, data) = p.split_at_checked(PACKET_HEAD)?;
        let out = Self {
            radio: Radio::from_u8(h[0])?,
            flags: h[1],
            khz: u32::from_le_bytes([h[2], h[3], h[4], h[5]]),
            rssi: i16::from_le_bytes([h[6], h[7]]),
            snr: h[8] as i8,
            length: h[9],
            data,
        };
        // A whole packet, or as much of it as fits.
        (data.len() == usize::from(out.length).min(PACKET_DATA)).then_some(out)
    }

    /// Write the message into `out` and return the part used.
    pub fn write<'b>(&self, out: &'b mut [u8; MAX_PAYLOAD]) -> &'b [u8] {
        let n = self.data.len().min(PACKET_DATA);
        out[0] = self.radio as u8;
        out[1] = self.flags;
        out[2..6].copy_from_slice(&self.khz.to_le_bytes());
        out[6..8].copy_from_slice(&self.rssi.to_le_bytes());
        out[8] = self.snr as u8;
        out[9] = self.length;
        out[PACKET_HEAD..PACKET_HEAD + n].copy_from_slice(&self.data[..n]);
        &out[..PACKET_HEAD + n]
    }
}

/// What the values of a [`Levels`] message are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    /// Signal strength in dBm.
    Dbm,
    /// How often, in percent, the signal was above −64 dBm. The nRF24L01+
    /// can tell nothing more.
    Busy,
}

const LEVELS_HEAD: usize = 8;
/// Points that fit one message.
pub const LEVELS_MAX: usize = MAX_PAYLOAD - LEVELS_HEAD;

/// Signal levels: `radio u8 · measure u8 · first kHz u32 · step kHz u16 ·
/// values i8`. One value with step 0 is the level at the frequency in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Levels<'a> {
    pub radio: Radio,
    pub measure: Measure,
    pub first_khz: u32,
    pub step_khz: u16,
    /// Two's complement.
    pub values: &'a [u8],
}

impl<'a> Levels<'a> {
    pub fn parse(p: &'a [u8]) -> Option<Self> {
        let (h, values) = p.split_at_checked(LEVELS_HEAD)?;
        let measure = match h[1] {
            0 => Measure::Dbm,
            1 => Measure::Busy,
            _ => return None,
        };
        let fits = match measure {
            Measure::Dbm => true,
            Measure::Busy => values.iter().all(|v| *v <= 100),
        };
        (!values.is_empty() && fits).then_some(Self {
            radio: Radio::from_u8(h[0])?,
            measure,
            first_khz: u32::from_le_bytes([h[2], h[3], h[4], h[5]]),
            step_khz: u16::from_le_bytes([h[6], h[7]]),
            values,
        })
    }

    pub fn write<'b>(&self, out: &'b mut [u8; MAX_PAYLOAD]) -> &'b [u8] {
        let n = self.values.len().min(LEVELS_MAX);
        out[0] = self.radio as u8;
        out[1] = self.measure as u8;
        out[2..6].copy_from_slice(&self.first_khz.to_le_bytes());
        out[6..8].copy_from_slice(&self.step_khz.to_le_bytes());
        out[LEVELS_HEAD..LEVELS_HEAD + n].copy_from_slice(&self.values[..n]);
        &out[..LEVELS_HEAD + n]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packet_survives_and_a_cut_one_is_refused() {
        let data: std::vec::Vec<u8> = (0..=255).collect();
        for n in [0usize, 5, PACKET_DATA, 255] {
            let p = Packet {
                radio: Radio::Lora,
                flags: 0,
                khz: 868_100,
                rssi: -183,
                snr: -30,
                length: n as u8,
                data: &data[..n.min(PACKET_DATA)],
            };
            let mut buf = [0; MAX_PAYLOAD];
            let wire = p.write(&mut buf);
            assert_eq!(Packet::parse(wire), Some(p), "{n} bytes");
            assert_eq!(Packet::parse(&wire[..wire.len() - 1]), None);
        }
        assert_eq!(Packet::parse(&[3, 0, 0, 0, 0, 0, 0, 0, 0, 0]), None);
    }

    #[test]
    fn levels_survive_and_impossible_ones_are_refused() {
        let l = Levels {
            radio: Radio::Cc1101,
            measure: Measure::Dbm,
            first_khz: 863_000,
            step_khz: 100,
            values: &[0x9C; 71],
        };
        let mut buf = [0; MAX_PAYLOAD];
        let wire = l.write(&mut buf).to_vec();
        assert_eq!(Levels::parse(&wire), Some(l));
        assert_eq!(Levels::parse(&wire[..LEVELS_HEAD]), None, "no value");
        assert_eq!(Levels::parse(&[2, 1, 0, 0, 0, 0, 0, 0, 101]), None);
        assert_eq!(Levels::parse(&[2, 2, 0, 0, 0, 0, 0, 0, 1]), None);
    }

    #[test]
    fn every_scan_and_preset_is_within_what_the_radio_can_do() {
        for r in Radio::ALL {
            let (lo, hi, _) = r.range();
            for khz in [lo, hi, 433_920, 868_100] {
                if !r.tunes(khz) {
                    continue;
                }
                let (first, step, n) = r.scan(khz);
                assert!((0..n as i32).all(|k| r.tunes(first + k * step)), "{r:?}");
            }
            assert!((1..31).contains(&r.presets().len()));
            assert_eq!(Radio::from_subsystem(r.subsystem()), Some(r));
        }
        assert!(!Radio::Cc1101.tunes(400_005) && !Radio::Cc1101.tunes(500_000));
        assert!(!Radio::Lora.tunes(433_920));
        assert_eq!(LORA.len(), LORA_NAMES.len());
    }
}
