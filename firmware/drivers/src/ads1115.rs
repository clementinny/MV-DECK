//! ADS1115 16-bit converter: one conversion at a time from one input to
//! ground. The multimeter's own ADS1115 is proposed at 0x49, behind its
//! isolator; the one on channel 4 stays at 0x48.
//!
//! This gives the voltage at the converter's pin. What that means at the
//! probes depends on the front end, which is not drawn yet (HW-14).
use embedded_hal::i2c::I2c;

pub const MULTIMETER_ADDRESS: u8 = 0x49;

const REG_CONVERSION: u8 = 0;
const REG_CONFIG: u8 = 1;
const START: u16 = 1 << 15;
const SINGLE_SHOT: u16 = 1 << 8;
const COMPARATOR_OFF: u16 = 0b11;

/// Full scale of the input amplifier. It never allows a pin above the
/// converter's own supply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    Mv4096,
    Mv2048,
    Mv1024,
    Mv512,
    Mv256,
}

impl Range {
    fn bits(self) -> u16 {
        match self {
            Self::Mv4096 => 1,
            Self::Mv2048 => 2,
            Self::Mv1024 => 3,
            Self::Mv512 => 4,
            Self::Mv256 => 5,
        }
    }

    fn full_scale_mv(self) -> i64 {
        match self {
            Self::Mv4096 => 4096,
            Self::Mv2048 => 2048,
            Self::Mv1024 => 1024,
            Self::Mv512 => 512,
            Self::Mv256 => 256,
        }
    }
}

/// Samples per second: 128, the default, or 860, the fastest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rate {
    Sps128,
    Sps860,
}

pub struct Ads1115 {
    pub address: u8,
}

impl Ads1115 {
    /// Start one conversion of input 0 to 3 against ground.
    pub fn start<B: I2c>(
        &self,
        bus: &mut B,
        input: u8,
        range: Range,
        rate: Rate,
    ) -> Result<(), B::Error> {
        let rate = match rate {
            Rate::Sps128 => 4,
            Rate::Sps860 => 7,
        };
        let c = START
            | (4 + u16::from(input & 3)) << 12
            | range.bits() << 9
            | SINGLE_SHOT
            | rate << 5
            | COMPARATOR_OFF;
        let [h, l] = c.to_be_bytes();
        bus.write(self.address, &[REG_CONFIG, h, l])
    }

    /// The result in µV, or `None` while the conversion runs. The second
    /// value is true when the input reached the end of the range.
    pub fn result<B: I2c>(
        &self,
        bus: &mut B,
        range: Range,
    ) -> Result<Option<(i32, bool)>, B::Error> {
        let mut b = [0u8; 2];
        bus.write_read(self.address, &[REG_CONFIG], &mut b)?;
        if u16::from_be_bytes(b) & START == 0 {
            return Ok(None);
        }
        bus.write_read(self.address, &[REG_CONVERSION], &mut b)?;
        let raw = i16::from_be_bytes(b);
        let uv = i64::from(raw) * range.full_scale_mv() * 1000 / 32_768;
        Ok(Some((uv as i32, raw == i16::MAX || raw == i16::MIN)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;

    #[test]
    fn single_shot_configuration_and_scaling() {
        let a = Ads1115 {
            address: MULTIMETER_ADDRESS,
        };
        let mut bus = Bus::default();
        a.start(&mut bus, 0, Range::Mv2048, Rate::Sps128).unwrap();
        // Start, AIN0 to ground, ±2.048 V, single shot, 128 a second.
        assert_eq!(bus.writes[0], (0x49, vec![1, 0xC5, 0x83]));
        a.start(&mut bus, 3, Range::Mv256, Rate::Sps860).unwrap();
        assert_eq!(bus.writes[1], (0x49, vec![1, 0xFB, 0xE3]));
        bus.reads.push_back(vec![0x45, 0x83]);
        assert_eq!(a.result(&mut bus, Range::Mv2048), Ok(None), "still busy");
        bus.reads.extend([vec![0xC5, 0x83], vec![0x40, 0x00]]);
        assert_eq!(
            a.result(&mut bus, Range::Mv2048),
            Ok(Some((1_024_000, false)))
        );
        bus.reads.extend([vec![0xC5, 0x83], vec![0x7F, 0xFF]]);
        assert!(a.result(&mut bus, Range::Mv4096).unwrap().unwrap().1);
    }
}
