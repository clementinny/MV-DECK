//! ADS1115 16-bit converter, one conversion at a time. The multimeter's own ADS1115 is at 0x49, behind its isolator; the
//! one on channel 4 stays at 0x48.
//!
//! This gives the voltage at the converter's pin. What that means at the
//! probes is worked out in [`crate::dmm`].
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
    pub const ALL: [Self; 5] = [
        Self::Mv256,
        Self::Mv512,
        Self::Mv1024,
        Self::Mv2048,
        Self::Mv4096,
    ];

    /// The smallest range that holds `uv` with a tenth to spare.
    pub fn holding(uv: i32) -> Self {
        let need = i64::from(uv).abs() * 11 / 10_000;
        Self::ALL
            .into_iter()
            .find(|r| r.full_scale_mv() > need)
            .unwrap_or(Self::Mv4096)
    }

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

/// What the converter measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// Input 0 to 3 against ground.
    Single(u8),
    /// Input 0 minus input 3.
    Difference03,
}

impl Input {
    fn bits(self) -> u16 {
        match self {
            Self::Single(n) => 4 + u16::from(n & 3),
            Self::Difference03 => 1,
        }
    }
}

/// The longest a conversion at 860 a second takes: its clock may be 10 %
/// slow, and waking up takes 25 µs.
pub const CONVERSION_860_US: u64 = 1_320;

pub struct Ads1115 {
    pub address: u8,
}

impl Ads1115 {
    /// Start one conversion.
    pub fn start<B: I2c>(
        &self,
        bus: &mut B,
        input: Input,
        range: Range,
        rate: Rate,
    ) -> Result<(), B::Error> {
        let rate = match rate {
            Rate::Sps128 => 4,
            Rate::Sps860 => 7,
        };
        let c = START
            | input.bits() << 12
            | range.bits() << 9
            | SINGLE_SHOT
            | rate << 5
            | COMPARATOR_OFF;
        let [h, l] = c.to_be_bytes();
        bus.write(self.address, &[REG_CONFIG, h, l])
    }

    /// Is a converter there? It has no identity to compare.
    pub fn answers<B: I2c>(&self, bus: &mut B) -> bool {
        bus.write_read(self.address, &[REG_CONFIG], &mut [0u8; 2])
            .is_ok()
    }

    /// The latest finished conversion in µV, and whether it reached the end of
    /// the range.
    pub fn latest<B: I2c>(&self, bus: &mut B, range: Range) -> Result<(i32, bool), B::Error> {
        let mut b = [0u8; 2];
        bus.write_read(self.address, &[REG_CONVERSION], &mut b)?;
        let raw = i16::from_be_bytes(b);
        let uv = i64::from(raw) * range.full_scale_mv() * 1000 / 32_768;
        Ok((uv as i32, raw == i16::MAX || raw == i16::MIN))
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
        self.latest(bus, range).map(Some)
    }
}

/// Mean, and RMS without the mean, over a window. For alternating voltage that
/// is 200 ms: ten periods at 50 Hz and twelve at 60 Hz. The converter's own
/// rate may be 10 % off and the main loop starts it at uneven times, so every
/// sample counts for the time around it.
#[derive(Clone, Debug)]
pub struct Rms {
    window_us: u64,
    start_us: Option<u64>,
    /// Time and value of the sample before.
    last: (u64, i32),
    n: u64,
    /// µs, µV · µs and µV² · µs, the last two doubled.
    time: i64,
    sum: i64,
    squares: i128,
    clipped: bool,
}

pub const RMS_WINDOW_US: u64 = 200_000;
/// Fewer samples in a window than one in this time is no measurement.
const RMS_SLOWEST_US: u64 = 3_000;

impl Default for Rms {
    fn default() -> Self {
        Self::over(RMS_WINDOW_US)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RmsReading {
    pub rms_uv: u32,
    pub mean_uv: i32,
    /// A sample reached the end of the converter's range.
    pub clipped: bool,
}

impl Rms {
    pub fn over(window_us: u64) -> Self {
        Self {
            window_us,
            start_us: None,
            last: (0, 0),
            n: 0,
            time: 0,
            sum: 0,
            squares: 0,
            clipped: false,
        }
    }

    /// Take a sample in µV whose conversion started at `t_us`. Gives a result when the window is
    /// full; `None` inside it means too few samples arrived.
    pub fn push(&mut self, t_us: u64, uv: i32, clipped: bool) -> Option<Option<RmsReading>> {
        let start = *self.start_us.get_or_insert(t_us);
        let end = start + self.window_us;
        let mut done = None;
        if self.n > 0 {
            let w = t_us.min(end).saturating_sub(self.last.0) as i64;
            let (a, b) = (i64::from(self.last.1), i64::from(uv));
            self.time += w;
            self.sum += (a + b) * w;
            self.squares += i128::from(a * a + b * b) * i128::from(w);
        }
        self.clipped |= clipped;
        if t_us >= end {
            done = Some((self.n >= self.window_us / RMS_SLOWEST_US).then(|| {
                let mean = self.sum / (2 * self.time);
                let square = self.squares / i128::from(2 * self.time);
                let variance = square - i128::from(mean).pow(2);
                RmsReading {
                    rms_uv: variance.max(0).isqrt() as u32,
                    mean_uv: mean as i32,
                    clipped: self.clipped,
                }
            }));
            *self = Self {
                start_us: Some(t_us),
                clipped,
                ..Self::over(self.window_us)
            };
        }
        self.n += 1;
        self.last = (t_us, uv);
        done
    }
}

/// Undo what the converter's averaging takes from a sine: it integrates for a
/// whole sample, 1/860 s, so the reading is sin(x)/x of the true value with
/// x = π f / 860. That is 0.55 % at 50 Hz and 0.80 % at 60 Hz. The converter's
/// own clock may be 10 % off, which leaves up to about 0.2 %.
pub fn undo_averaging(rms_uv: u32, hz: u32) -> u32 {
    // sin(x)/x is 1 - x²/6 here, to better than 0.01 %. π²/6 = 1.644 934.
    let loss_ppm = 1_644_934 * u64::from(hz * hz) / (860 * 860);
    (u64::from(rms_uv) * 1_000_000 / (1_000_000 - loss_ppm.min(500_000))) as u32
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
        a.start(&mut bus, Input::Single(0), Range::Mv2048, Rate::Sps128)
            .unwrap();
        // Start, AIN0 to ground, ±2.048 V, single shot, 128 a second.
        assert_eq!(bus.writes[0], (0x49, vec![1, 0xC5, 0x83]));
        a.start(&mut bus, Input::Single(3), Range::Mv256, Rate::Sps860)
            .unwrap();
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

    /// A biased sine sampled at `sps` from `t0`.
    fn rms(hz: f64, sps: f64, amplitude: f64, phase: f64) -> Option<RmsReading> {
        let mut r = Rms::default();
        (0..400).find_map(|k| {
            let t = f64::from(k) / sps;
            let v = 1_650_000.0 + amplitude * (core::f64::consts::TAU * hz * t + phase).sin();
            r.push((t * 1e6) as u64, v as i32, false)
        })?
    }

    #[test]
    fn averaging_is_undone_at_mains_frequencies() {
        for hz in [50u32, 60] {
            let x = core::f64::consts::PI * f64::from(hz) / 860.0;
            let read = 6_000_000.0 * x.sin() / x;
            let e = f64::from(undo_averaging(read as u32, hz)) / 6_000_000.0 - 1.0;
            assert!(e.abs() < 1e-4, "{hz} Hz: {e}");
        }
        assert_eq!(undo_averaging(0, 50), 0);
    }

    #[test]
    fn rms_ignores_the_bias_and_the_converter_s_own_rate() {
        let expected = 1_000_000.0 / core::f64::consts::SQRT_2;
        for hz in [50.0, 60.0] {
            for sps in [774.0, 860.0, 946.0] {
                for phase in [0.0, 0.7, 1.6, 2.9] {
                    let r = rms(hz, sps, 1_000_000.0, phase).unwrap();
                    let e = f64::from(r.rms_uv) / expected - 1.0;
                    assert!(e.abs() < 0.01, "{hz} Hz at {sps}: {e}");
                    assert!((r.mean_uv - 1_650_000).abs() < 15_000, "{r:?}");
                }
            }
        }
        assert_eq!(rms(50.0, 128.0, 1_000_000.0, 0.0), None, "too few samples");
    }
}
