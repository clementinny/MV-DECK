//! The continuity tone, computed the same way by the panel's firmware and
//! by the application, without floating point and without a table.

/// Pitch of the tone.
pub const HZ: u32 = 2_000;
/// The tone fades in and out over 1/200 s, so it neither clicks nor drags.
const FADE: u32 = 200;

/// A tone that is switched on and off sample by sample.
pub struct Tone {
    phase: u32,
    step: u32,
    /// Position in the fade: 0 is silent, `full` is the whole tone.
    fade: i32,
    full: i32,
    peak: i32,
}

impl Tone {
    /// `rate` samples a second, `peak` the largest sample.
    pub const fn new(rate: u32, peak: i16) -> Self {
        Self {
            phase: 0,
            step: (((HZ as u64) << 32) / rate as u64) as u32,
            fade: 0,
            full: (rate / FADE) as i32,
            peak: peak as i32,
        }
    }

    /// The fade out has finished: samples are 0 until it is switched on.
    pub const fn silent(&self) -> bool {
        self.fade == 0
    }

    pub fn next(&mut self, on: bool) -> i16 {
        self.fade = (self.fade + if on { 1 } else { -1 }).clamp(0, self.full);
        if self.fade == 0 {
            // Every tone starts at the zero crossing.
            self.phase = 0;
            return 0;
        }
        self.phase = self.phase.wrapping_add(self.step);
        let loud = self.peak * self.fade / self.full;
        ((sine(self.phase) * loud) >> 15) as i16
    }
}

/// Sine of a whole turn in 2^32 steps, ±32767, within 0.2 % of full scale:
/// a parabola, then the same parabola of it mixed in.
fn sine(phase: u32) -> i32 {
    let x = phase as i32 >> 16;
    let y = (x * (32_768 - x.abs())) >> 13;
    let y = y.clamp(-32_767, 32_767);
    let bent = (y * y.abs()) >> 15;
    y + (((bent - y) * 7_373) >> 15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sine_is_a_sine() {
        for k in 0..4_096u32 {
            let want = (f64::from(k) / 4_096.0 * std::f64::consts::TAU).sin() * 32_767.0;
            let got = f64::from(sine(k << 20));
            assert!((got - want).abs() < 66.0, "{k}: {got} {want}");
        }
    }

    #[test]
    fn the_tone_has_its_pitch_and_loudness_and_does_not_click() {
        for (rate, peak) in [(16_000, 3_276i16), (48_000, 10_922)] {
            let mut t = Tone::new(rate, peak);
            assert!((0..500).all(|_| t.next(false) == 0) && t.silent());
            let on: Vec<i32> = (0..rate).map(|_| i32::from(t.next(true))).collect();
            let rising = on.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() as i32;
            assert!((rising - HZ as i32).abs() <= 2, "{rising} Hz at {rate}");
            let top = on.iter().map(|v| v.abs()).max().unwrap();
            assert!(top <= i32::from(peak) && top > i32::from(peak) * 98 / 100);
            // The first half millisecond stays below a tenth.
            let start = &on[..rate as usize / 2_000];
            assert!(start.iter().all(|v| v.abs() <= i32::from(peak) / 10));
            // Off again: silent for good within the fade, without a jump.
            let off: Vec<i32> = (0..rate / FADE).map(|_| i32::from(t.next(false))).collect();
            let tail = &off[off.len() - rate as usize / 2_000..];
            assert!(tail.iter().all(|v| v.abs() <= i32::from(peak) / 10));
            assert!(t.silent() && t.next(false) == 0);
        }
    }
}
