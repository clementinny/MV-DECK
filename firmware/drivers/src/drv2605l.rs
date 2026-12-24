//! Vibration motor on a DRV2605L, mux channel 5: a click under the finger,
//! and a warning.
//!
//! The motor is a "1020" coin with a turning weight (ERM), 3 V. It is driven
//! open loop with the effects in the chip's ROM, as its data sheet advises
//! for such motors. Every effect ends by itself, so nothing here can leave
//! the motor running. Between two effects the chip sleeps.
use embedded_hal::i2c::I2c;
use mv_deck_protocol::{haptic, status};

pub const ADDRESS: u8 = 0x5A;
pub const CHANNEL: u8 = 5;

mod reg {
    pub const STATUS: u8 = 0x00;
    pub const MODE: u8 = 0x01;
    pub const LIBRARY: u8 = 0x03;
    pub const SEQUENCE: u8 = 0x04;
    pub const GO: u8 = 0x0C;
    pub const FULL_SCALE: u8 = 0x17;
    pub const FEEDBACK: u8 = 0x1A;
    pub const CONTROL3: u8 = 0x1D;
}
/// Bits 7 to 5 of STATUS name the part: 7 is the DRV2605L.
const PART: u8 = 7;
const AWAKE: u8 = 0x00;
const ASLEEP: u8 = 0x40;
/// Effects for motors of 3 V that start in 40 to 60 ms. Libraries 3 to 5 are
/// for slower ones; which one feels best is a matter of trying (B39).
const LIBRARY: u8 = 2;
/// 3.0 V at full scale: 21.59 mV a step in open loop.
const FULL_SCALE: u8 = 139;
/// A turning weight, not a linear motor; the rest as after power-up.
const ERM: u8 = 0x36;
/// Open loop; the rest as after power-up.
const OPEN_LOOP: u8 = 0xA0;
/// In a sequence: a pause in steps of 10 ms.
const PAUSE: u8 = 0x80;
/// The longest effect is over by then.
const LASTS_US: u64 = 1_000_000;

/// Strong, medium and light versions of an effect in the ROM.
fn sequence(effect: u8, strength: u8) -> Option<[u8; 4]> {
    let weaker = haptic::STRONG.checked_sub(strength)?;
    if strength == 0 {
        return None;
    }
    match effect {
        // Sharp Click, 100, 60 and 30 %.
        haptic::CLICK => Some([4 + weaker, 0, 0, 0]),
        // Buzz at 100, 80 and 60 %, twice.
        haptic::WARNING => Some([47 + weaker, PAUSE | 12, 47 + weaker, 0]),
        _ => None,
    }
}

#[derive(Debug, Default)]
pub struct Haptics {
    pub present: bool,
    sleeps_at: Option<u64>,
}

impl Haptics {
    /// Look for the chip and set it up. `Ok(true)` when it is ready.
    pub fn find<B: I2c>(&mut self, bus: &mut B) -> Result<bool, B::Error> {
        let mut id = [0u8];
        bus.write_read(ADDRESS, &[reg::STATUS], &mut id)?;
        if id[0] >> 5 != PART {
            return Ok(false);
        }
        for (r, v) in [
            (reg::MODE, AWAKE),
            (reg::GO, 0),
            (reg::FEEDBACK, ERM),
            (reg::CONTROL3, OPEN_LOOP),
            (reg::FULL_SCALE, FULL_SCALE),
            (reg::LIBRARY, LIBRARY),
            (reg::MODE, ASLEEP),
        ] {
            bus.write(ADDRESS, &[r, v])?;
        }
        self.present = true;
        Ok(true)
    }

    /// Play one effect. A new one ends the one before.
    pub fn play<B: I2c>(&mut self, bus: &mut B, args: &[u8], now: u64) -> Result<u8, B::Error> {
        let &[effect, strength] = args else {
            return Ok(status::INVALID);
        };
        let Some([a, b, c, d]) = sequence(effect, strength) else {
            return Ok(status::INVALID);
        };
        for bytes in [
            &[reg::MODE, AWAKE][..],
            &[reg::GO, 0],
            &[reg::SEQUENCE, a, b, c, d],
            &[reg::GO, 1],
        ] {
            bus.write(ADDRESS, bytes)?;
        }
        self.sleeps_at = Some(now + LASTS_US);
        Ok(status::OK)
    }

    /// Time to call [`Self::sleep`].
    pub fn tired(&self, now: u64) -> bool {
        self.sleeps_at.is_some_and(|t| now >= t)
    }

    pub fn sleep<B: I2c>(&mut self, bus: &mut B) -> Result<(), B::Error> {
        self.sleeps_at = None;
        bus.write(ADDRESS, &[reg::MODE, ASLEEP])
    }

    /// It stopped answering.
    pub fn lost(&mut self) {
        *self = Self::default();
    }

    pub fn field(&self) -> (u8, i32, bool) {
        (
            mv_deck_protocol::field::haptic::PRESENT,
            self.present.into(),
            false,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;
    use std::vec::Vec;

    fn found() -> (Bus, Haptics) {
        let (mut bus, mut h) = (Bus::default(), Haptics::default());
        bus.reads.push_back(vec![0xE0]);
        assert_eq!(h.find(&mut bus), Ok(true));
        (bus, h)
    }

    #[test]
    fn it_is_set_up_for_a_turning_weight_and_sleeps() {
        let (bus, h) = found();
        assert!(h.present && !h.tired(u64::MAX));
        let w: Vec<_> = bus.writes.iter().map(|w| w.1.clone()).collect();
        assert_eq!(w[0], [0x00], "asks for its name");
        assert_eq!(w[1], [0x01, 0x00], "awake first, as the data sheet asks");
        assert!(w.contains(&vec![0x17, 139]));
        assert_eq!(w.last().unwrap(), &[0x01, 0x40]);
        // Bit 7 of FEEDBACK would drive it as a linear motor.
        let feedback = w.iter().find(|w| w[0] == 0x1A).unwrap()[1];
        assert_eq!(feedback & 0x80, 0);
        assert_eq!(w.iter().find(|w| w[0] == 0x1D).unwrap()[1] & 0x20, 0x20);
    }

    #[test]
    fn another_chip_at_this_address_is_left_alone() {
        let (mut bus, mut h) = (Bus::default(), Haptics::default());
        bus.reads.push_back(vec![0x5B]);
        assert_eq!(h.find(&mut bus), Ok(false));
        assert!(!h.present);
        assert_eq!(bus.writes.len(), 1, "only its name was asked");
        bus.absent.push(ADDRESS);
        assert!(h.find(&mut bus).is_err());
    }

    #[test]
    fn effects_end_by_themselves_and_the_chip_sleeps_again() {
        let (mut bus, mut h) = found();
        bus.writes.clear();
        let r = h.play(&mut bus, &[haptic::CLICK, haptic::STRONG], 5);
        assert_eq!(r, Ok(status::OK));
        assert_eq!(
            bus.writes.iter().map(|w| &w.1[..]).collect::<Vec<_>>(),
            [
                &[0x01, 0x00][..],
                &[0x0C, 0],
                &[0x04, 4, 0, 0, 0],
                &[0x0C, 1]
            ]
        );
        assert!(!h.tired(5 + LASTS_US - 1) && h.tired(5 + LASTS_US));
        bus.writes.clear();
        h.sleep(&mut bus).unwrap();
        assert_eq!(bus.writes, [(ADDRESS, vec![0x01, 0x40])]);
        assert!(!h.tired(u64::MAX));
    }

    #[test]
    fn only_known_effects_and_strengths_are_played() {
        assert_eq!(sequence(haptic::CLICK, 1), Some([6, 0, 0, 0]));
        assert_eq!(sequence(haptic::WARNING, 2), Some([48, 0x8C, 48, 0]));
        let (mut bus, mut h) = found();
        bus.writes.clear();
        for bad in [
            &[1u8, 0][..],
            &[1, 4],
            &[0, 2],
            &[3, 2],
            &[1],
            &[1, 2, 3],
            &[],
        ] {
            assert_eq!(h.play(&mut bus, bad, 0), Ok(status::INVALID), "{bad:?}");
        }
        assert!(bus.writes.is_empty());
        // Number 118 is the one effect without an end.
        for e in 0..=255 {
            for s in 0..=255 {
                let q = sequence(e, s).unwrap_or_default();
                assert!(q.iter().all(|n| *n != 118 && (*n < 119 || n & PAUSE != 0)));
            }
        }
    }
}
