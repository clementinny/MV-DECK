//! The running lights round the deck's edge: what each effect looks like.
//!
//! The panel's firmware draws these pictures on the strip and the desktop
//! application draws the same ones on the screen. Only whole numbers: the
//! RP2040 has nothing else.
use crate::field::lights as f;

/// WS2812B on a strip with 60 a metre: 15 along the top from the left, 9
/// down the right side, 15 back along the bottom and 9 up the left side,
/// seen from the front.
pub const COUNT: usize = 48;
pub const TOP: usize = 15;
pub const SIDE: usize = 9;

/// What the strip may take, mA. Its switch on the board opens at 500 mA.
pub const MOST_MA: u32 = 400;
/// One colour of one light at its brightest, mA, on the safe side. The
/// makers' sheets give 12 to 20.
const FULL_MA: u32 = 20;
/// The chip in each light takes about this much, mA, even when dark.
const REST_MA: u32 = 1;

/// The panel switches the lights off when the host is silent this long.
pub const SILENT_US: u64 = 3_000_000;
/// Between two pictures.
pub const FRAME_MS: u32 = 25;

/// Red, green, blue.
pub type Rgb = [u8; 3];
pub type Picture = [Rgb; COUNT];

pub mod effect {
    pub const OFF: i32 = 0;
    /// Every light stands still.
    pub const STEADY: i32 = 1;
    /// Four comets run round the deck.
    pub const RUN: i32 = 2;
    /// All of them grow and fade together.
    pub const BREATHE: i32 = 3;
    /// One light sweeps across the top and the bottom and back.
    pub const SCAN: i32 = 4;
    /// All on, all off: an alarm.
    pub const BLINK: i32 = 5;
    pub const LAST: i32 = BLINK;
}

pub mod colour {
    /// Cyan, blue, magenta and violet.
    pub const NEON: i32 = 0;
    pub const CYAN: i32 = 1;
    pub const MAGENTA: i32 = 2;
    pub const YELLOW: i32 = 3;
    pub const GREEN: i32 = 4;
    pub const RED: i32 = 5;
    pub const WHITE: i32 = 6;
    pub const LAST: i32 = WHITE;
}

/// Four colours, for four comets or for every fourth light.
pub const fn palette(c: i32) -> [Rgb; 4] {
    match c {
        colour::NEON => [[0, 230, 255], [30, 70, 255], [255, 0, 110], [140, 20, 255]],
        colour::CYAN => [[0, 230, 255]; 4],
        colour::MAGENTA => [[255, 0, 110]; 4],
        colour::YELLOW => [[255, 190, 0]; 4],
        colour::GREEN => [[0, 255, 50]; 4],
        colour::RED => [[255, 0, 0]; 4],
        _ => [[255, 200, 160]; 4],
    }
}

/// What the lights are asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wish {
    pub effect: i32,
    pub colour: i32,
    /// 1 to 100 %.
    pub brightness: i32,
    /// 1 to 10.
    pub speed: i32,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            effect: effect::OFF,
            colour: colour::NEON,
            brightness: 40,
            speed: 4,
        }
    }
}

/// May this field take this value?
pub fn valid(field: u8, value: i32) -> bool {
    match field {
        f::EFFECT => (0..=effect::LAST).contains(&value),
        f::COLOUR => (0..=colour::LAST).contains(&value),
        f::BRIGHTNESS => (1..=100).contains(&value),
        f::SPEED => (1..=10).contains(&value),
        _ => false,
    }
}

impl Wish {
    pub fn get(&self, field: u8) -> Option<i32> {
        Some(match field {
            f::EFFECT => self.effect,
            f::COLOUR => self.colour,
            f::BRIGHTNESS => self.brightness,
            f::SPEED => self.speed,
            _ => return None,
        })
    }

    /// False when the value is refused; then nothing changes.
    pub fn set(&mut self, field: u8, value: i32) -> bool {
        if !valid(field, value) {
            return false;
        }
        match field {
            f::EFFECT => self.effect = value,
            f::COLOUR => self.colour = value,
            f::BRIGHTNESS => self.brightness = value,
            _ => self.speed = value,
        }
        true
    }

    /// The picture at a time in ms, within [`MOST_MA`].
    pub fn picture(&self, ms: u32) -> Picture {
        let mut out = [[0; 3]; COUNT];
        if self.effect == effect::OFF {
            return out;
        }
        let colours = palette(self.colour);
        // One step is 1/256 of a light or of a breath; 25 to 250 a frame.
        let t = (u64::from(ms) * self.speed.clamp(1, 10) as u64) as u32;
        let ring = (COUNT * 256) as u32;
        for (k, light) in out.iter_mut().enumerate() {
            let at = k as u32 * 256;
            let (c, level) = match self.effect {
                effect::RUN => {
                    let part = ring / 4;
                    let behind = (t % ring + ring - at) % ring;
                    // Its head, then a tail as long as nine lights.
                    let far = behind % part;
                    let level = 255u32.saturating_sub(far * 255 / (9 * 256));
                    ((behind / part) as usize, level * level / 255)
                }
                effect::BREATHE => {
                    let up = triangle(t / 8, 256);
                    (k % 4, 6 + up * up * 249 / 65_536)
                }
                effect::SCAN => {
                    let across = triangle(t, (TOP * 256) as u32) as i32;
                    let d = (column(k) - across).unsigned_abs();
                    let level = 255u32.saturating_sub(d * 255 / (4 * 256));
                    (k % 4, level * level / 255)
                }
                // At most 2.5 flashes a second: faster ones can harm people.
                effect::BLINK if (t / 2_000).is_multiple_of(2) => (k % 4, 255),
                effect::BLINK => (k % 4, 0),
                _ => (k % 4, 255),
            };
            // The eye sees half the light as much more than half.
            let b = self.brightness.clamp(1, 100) as u32;
            for (o, v) in light.iter_mut().zip(colours[c % 4]) {
                *o = (u32::from(v) * level * b * b / (255 * 10_000)) as u8;
            }
        }
        limit(&mut out);
        out
    }
}

/// Up to `top` and back down.
const fn triangle(t: u32, top: u32) -> u32 {
    let t = t % (2 * top);
    if t < top {
        t
    } else {
        2 * top - 1 - t
    }
}

/// How far from the left edge a light stands, in 1/256 of a light.
fn column(k: usize) -> i32 {
    let k = k as i32;
    let (top, side) = (TOP as i32, SIDE as i32);
    256 * match k {
        _ if k < top => k,
        _ if k < top + side => top - 1,
        _ if k < 2 * top + side => 2 * top + side - 1 - k,
        _ => 0,
    }
}

/// About what this picture takes, mA.
pub fn milliamps(p: &Picture) -> u32 {
    let sum: u32 = p.iter().flatten().map(|v| u32::from(*v)).sum();
    (sum * FULL_MA).div_ceil(255) + COUNT as u32 * REST_MA
}

/// Make the whole picture darker until it stays within [`MOST_MA`].
fn limit(p: &mut Picture) {
    let rest = COUNT as u32 * REST_MA;
    let takes = milliamps(p) - rest;
    let may = MOST_MA - rest;
    if takes > may {
        for v in p.iter_mut().flatten() {
            *v = (u32::from(*v) * may / takes) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(effect: i32) -> Wish {
        Wish {
            effect,
            brightness: 100,
            ..Wish::default()
        }
    }

    #[test]
    fn no_picture_takes_more_than_the_switch_gives() {
        assert_eq!(milliamps(&[[255; 3]; COUNT]), 48 * 61);
        let mut most = 0;
        for effect in 0..=effect::LAST {
            for colour in 0..=colour::LAST {
                for speed in [1, 10] {
                    for ms in (0..20_000).step_by(35).chain([u32::MAX - 5, u32::MAX]) {
                        let w = Wish {
                            effect,
                            colour,
                            speed,
                            brightness: 100,
                        };
                        most = most.max(milliamps(&w.picture(ms)));
                    }
                }
            }
        }
        assert!((MOST_MA - 20..=MOST_MA).contains(&most), "{most}");
        // At the brightness it starts with, much less.
        let first = Wish {
            effect: effect::RUN,
            ..Wish::default()
        };
        assert!(milliamps(&first.picture(777)) < 160);
    }

    #[test]
    fn comets_run_round_and_meet_their_own_tail() {
        let w = wish(effect::RUN);
        let sum = |p: &Picture, k: usize| p[k].iter().map(|v| u32::from(*v)).sum::<u32>();
        // One light a step of 256; speed 4 makes that 64 ms.
        let brightest = |ms| {
            let p = w.picture(ms);
            (0..12).max_by_key(|k| sum(&p, *k)).unwrap()
        };
        assert_eq!((brightest(0), brightest(64), brightest(320)), (0, 1, 5));
        // A whole round looks the same again.
        assert_eq!(w.picture(0), w.picture(48 * 64));
        // Four heads at once, and dark places between them.
        let p = w.picture(0);
        assert!([0, 12, 24, 36].iter().all(|k| sum(&p, *k) > 100));
        assert_eq!(p.iter().filter(|c| **c == [0; 3]).count() % 4, 0);
        assert_eq!(p[1], [0; 3], "nothing ahead of the head");
    }

    #[test]
    fn the_sweep_moves_top_and_bottom_together() {
        let w = Wish {
            colour: colour::RED,
            ..wish(effect::SCAN)
        };
        let p = w.picture(64 * 3);
        assert!(p[3][0] > p[4][0] && p[3][0] > p[2][0]);
        // The light below the fourth one, on the way back.
        assert_eq!(p[3], p[2 * TOP + SIDE - 1 - 3]);
        assert_eq!(p[TOP + 2], [0; 3], "the right side waits");
    }

    #[test]
    fn off_is_dark_and_wrong_values_change_nothing() {
        assert_eq!(wish(effect::OFF).picture(123), [[0; 3]; COUNT]);
        let mut w = Wish::default();
        for (field, bad) in [
            (f::EFFECT, 6),
            (f::EFFECT, -1),
            (f::COLOUR, 7),
            (f::BRIGHTNESS, 0),
            (f::BRIGHTNESS, 101),
            (f::SPEED, 0),
            (f::SPEED, 11),
            (0x10, 1),
        ] {
            assert!(!w.set(field, bad), "{field} {bad}");
        }
        assert_eq!(w, Wish::default());
        for field in [f::EFFECT, f::COLOUR, f::BRIGHTNESS, f::SPEED] {
            assert!(w.set(field, 2));
            assert_eq!(w.get(field), Some(2));
        }
        assert_eq!(w.get(0x20), None);
    }

    #[test]
    fn nothing_flashes_faster_than_people_can_bear() {
        let w = Wish {
            speed: 10,
            ..wish(effect::BLINK)
        };
        let on = |ms| w.picture(ms)[0] != [0; 3];
        let flashes = (1..10_000).filter(|ms| on(*ms) && !on(ms - 1)).count();
        assert!((20..=25).contains(&flashes), "{flashes} in 10 s");
    }

    #[test]
    fn breath_and_blink_change_all_lights_at_once() {
        for e in [effect::BREATHE, effect::BLINK] {
            let w = Wish {
                colour: colour::CYAN,
                ..wish(e)
            };
            let mut levels = std::collections::BTreeSet::new();
            for ms in (0..4_000).step_by(20) {
                let p = w.picture(ms);
                assert!(p.iter().all(|c| *c == p[0]));
                levels.insert(p[0][2]);
            }
            assert_eq!(levels.len() == 2, e == effect::BLINK, "{levels:?}");
        }
    }
}
