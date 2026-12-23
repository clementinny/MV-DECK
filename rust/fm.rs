//! Broadcast FM: from the 8-bit IQ of an RTL-SDR to mono sound at 48 kHz,
//! with a figure for how clean the station is. Only receives.
//!
//! The receiver is tuned [`OFFSET_HZ`] above the station, so its own spike
//! in the middle of the span stays outside the station's channel.
use std::f32::consts::{PI, TAU};

/// Samples per second asked of the receiver: 25 times the sound's rate.
pub const RATE: u32 = 1_200_000;
pub const AUDIO_RATE: u32 = 48_000;
/// The receiver's centre lies this far above the station, a quarter of
/// [`RATE`], so moving the station to zero needs no multiplication.
pub const OFFSET_HZ: u32 = RATE / 4;
/// The European FM band and its raster, kHz.
pub const BAND_KHZ: (i32, i32) = (87_500, 108_000);
pub const STEP_KHZ: i32 = 100;

/// After the first filter: 240 kHz.
const MID_RATE: f32 = (RATE / 5) as f32;
/// Deviation of a fully modulated station.
const DEVIATION_HZ: f32 = 75_000.0;

/// Low-pass filter by the window method (Hamming), gain 1 at zero.
fn low_pass(taps: usize, cutoff: f32) -> Vec<f32> {
    let mid = (taps - 1) as f32 / 2.0;
    let mut h: Vec<f32> = (0..taps)
        .map(|i| {
            let x = i as f32 - mid;
            let sinc = if x == 0.0 {
                2.0 * cutoff
            } else {
                (TAU * cutoff * x).sin() / (PI * x)
            };
            sinc * (0.54 - 0.46 * (TAU * i as f32 / (taps - 1) as f32).cos())
        })
        .collect();
    let sum: f32 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= sum);
    h
}

fn dot(h: &[f32], x: &[f32]) -> f32 {
    // Eight sums side by side, which the compiler turns into vector code.
    let mut acc = [0.0f32; 8];
    let (ha, hr) = h.as_chunks::<8>();
    let (xa, xr) = x[..h.len()].as_chunks::<8>();
    for (a, b) in ha.iter().zip(xa) {
        for k in 0..8 {
            acc[k] += a[k] * b[k];
        }
    }
    let rest: f32 = hr.iter().zip(xr).map(|(a, b)| a * b).sum();
    acc.iter().sum::<f32>() + rest
}

/// A filter that keeps every `by`-th result and its history between blocks.
struct Decimator {
    h: Vec<f32>,
    x: Vec<f32>,
    by: usize,
}

impl Decimator {
    fn new(h: Vec<f32>, by: usize) -> Self {
        let x = vec![0.0; h.len() - 1];
        Self { h, x, by }
    }

    fn run(&mut self, out: &mut Vec<f32>) {
        let mut at = 0;
        while at + self.h.len() <= self.x.len() {
            out.push(dot(&self.h, &self.x[at..]));
            at += self.by;
        }
        self.x.drain(..at);
    }
}

/// How well a station comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reception {
    /// Only noise.
    None,
    Weak,
    Good,
}

/// What the last blocks looked like.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quality {
    /// Power in the channel, dB relative to the receiver's full scale.
    pub level_db: f32,
    /// Noise above everything a station sends, in kHz of deviation.
    pub noise_khz: f32,
    /// How far the station's centre is from the tuned frequency, kHz.
    pub offset_khz: f32,
}

impl Quality {
    /// The limits were set on calculated signals, not on a real receiver.
    pub fn reception(&self) -> Reception {
        if self.offset_khz.abs() > 40.0 || self.noise_khz > 14.0 {
            Reception::None
        } else if self.noise_khz > 4.0 {
            Reception::Weak
        } else {
            Reception::Good
        }
    }
}

/// The demodulator. Feed it IQ in blocks of any length.
pub struct FmReceiver {
    i: Decimator,
    q: Decimator,
    /// Position in the four-step rotation that moves the station to zero.
    turn: u8,
    last: (f32, f32),
    sound: Decimator,
    noise: Decimator,
    /// Fifty microseconds of de-emphasis, as European stations need.
    soft: f32,
    /// Slow average of the discriminator: the tuning error.
    mean: f32,
    sums: Sums,
    bufs: [Vec<f32>; 3],
}

#[derive(Default)]
struct Sums {
    n: u32,
    power: f64,
    freq: f64,
    noise: f64,
    noise_n: u32,
}

impl Default for FmReceiver {
    fn default() -> Self {
        // Passes ±95 kHz; what would fold back is 50 dB down.
        let channel = low_pass(81, 120_000.0 / RATE as f32);
        // Stops the 19 kHz pilot tone.
        let sound = low_pass(201, 16_800.0 / MID_RATE);
        // 80 to 110 kHz: above the last subcarrier of a station.
        let noise: Vec<f32> = low_pass(63, 110_000.0 / MID_RATE)
            .iter()
            .zip(low_pass(63, 80_000.0 / MID_RATE))
            .map(|(a, b)| a - b)
            .collect();
        Self {
            i: Decimator::new(channel.clone(), 5),
            q: Decimator::new(channel, 5),
            turn: 0,
            last: (0.0, 0.0),
            sound: Decimator::new(sound, 5),
            noise: Decimator::new(noise, 4),
            soft: 0.0,
            mean: 0.0,
            sums: Sums::default(),
            bufs: Default::default(),
        }
    }
}

impl FmReceiver {
    /// Turn interleaved unsigned IQ into sound, appended to `audio`; 1.0 is
    /// a fully modulated station.
    pub fn feed(&mut self, iq: &[u8], audio: &mut Vec<f32>) {
        for p in iq.as_chunks::<2>().0 {
            let (a, b) = (
                (f32::from(p[0]) - 127.5) / 127.5,
                (f32::from(p[1]) - 127.5) / 127.5,
            );
            // The station lies a quarter of the rate below the centre.
            let (re, im) = match self.turn {
                0 => (a, b),
                1 => (-b, a),
                2 => (-a, -b),
                _ => (b, -a),
            };
            self.turn = (self.turn + 1) & 3;
            self.i.x.push(re);
            self.q.x.push(im);
        }
        let [is, qs, out] = &mut self.bufs;
        for b in [&mut *is, &mut *qs, &mut *out] {
            b.clear();
        }
        self.i.run(is);
        self.q.run(qs);
        for (&re, &im) in is.iter().zip(qs.iter()) {
            let (lr, li) = self.last;
            self.last = (re, im);
            let hz = (im * lr - re * li).atan2(re * lr + im * li) * MID_RATE / TAU;
            self.sums.n += 1;
            self.sums.power += f64::from(re * re + im * im);
            self.sums.freq += f64::from(hz);
            self.sound.x.push(hz / DEVIATION_HZ);
            self.noise.x.push(hz);
        }
        self.noise.run(out);
        self.sums.noise_n += out.len() as u32;
        self.sums.noise += out.iter().map(|v| f64::from(v * v)).sum::<f64>();
        out.clear();
        self.sound.run(out);
        const SOFTEN: f32 = 1.0 / (1.0 + 50e-6 * AUDIO_RATE as f32);
        const SLOW: f32 = 1.0 / (0.02 * AUDIO_RATE as f32);
        for v in out.iter() {
            self.mean += (v - self.mean) * SLOW;
            self.soft += (v - self.mean - self.soft) * SOFTEN;
            audio.push(self.soft);
        }
    }

    /// The figures since the last call, once at least 20 ms were heard.
    pub fn quality(&mut self) -> Option<Quality> {
        if self.sums.n < MID_RATE as u32 / 50 {
            return None;
        }
        let s = std::mem::take(&mut self.sums);
        let n = f64::from(s.n);
        Some(Quality {
            level_db: (10.0 * (s.power / n).max(1e-10).log10()) as f32,
            noise_khz: ((s.noise / f64::from(s.noise_n.max(1))).sqrt() / 1e3) as f32,
            offset_khz: (s.freq / n / 1e3) as f32,
        })
    }

    /// Forget what was heard at the old frequency.
    pub fn restart(&mut self) {
        *self = Self::default();
    }
}

/// Made-up stations of the simulator: kHz, strength, and a tune as steps of
/// a quarter second in semitones from A4, `REST` for silence.
pub const SIM_STATIONS: [(i32, f32, &[i8]); 4] = [
    // Beethoven's Ode to Joy.
    (
        91_200,
        0.30,
        &[
            7, REST, 7, REST, 8, 8, 10, 10, 10, REST, 8, 8, 7, 7, 5, 5, 3, REST, 3, REST, 5, 5, 7,
            7, 7, 7, 7, 5, 5, 5, 5, REST,
        ],
    ),
    // A plain tone, for checking the pitch.
    (95_600, 0.12, &[0]),
    (
        98_500,
        0.45,
        &[-9, -5, -2, 3, -2, -5, -12, -8, -5, 0, -5, -8],
    ),
    (104_300, 0.05, &[3, 3, REST, 10, 10, REST, 7, 7, REST, REST]),
];
const REST: i8 = i8::MIN;

/// IQ as a receiver would deliver it with the [`SIM_STATIONS`] on the air.
pub struct SimBand {
    pub center_hz: u32,
    t: u64,
    phases: [(f32, f32); SIM_STATIONS.len()],
    rng: u32,
    /// Noise added to each sample, of full scale.
    noise: f32,
}

impl SimBand {
    pub fn new(center_hz: u32) -> Self {
        Self {
            center_hz,
            t: 0,
            phases: [(0.0, 0.0); SIM_STATIONS.len()],
            rng: 0x2545_F491,
            noise: 0.03,
        }
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    pub fn fill(&mut self, iq: &mut [u8]) {
        let rate = RATE as f32;
        let step = self.t / u64::from(RATE / 4);
        // Which stations lie inside the span, and the note each one plays.
        let mut on = Vec::new();
        for (k, (khz, amp, tune)) in SIM_STATIONS.iter().enumerate() {
            let away = *khz as f32 * 1e3 - self.center_hz as f32;
            if away.abs() < rate / 2.0 - 100e3 {
                let note = tune[(step % tune.len() as u64) as usize];
                let hz = match note {
                    // Silence is the carrier alone. A tone held where it was
                    // would look like a station off its frequency.
                    REST => {
                        self.phases[k].1 = 0.0;
                        0.0
                    }
                    n => 440.0 * (f32::from(n) / 12.0).exp2(),
                };
                on.push((k, *amp, away, hz));
            }
        }
        for p in iq.as_chunks_mut::<2>().0 {
            let (mut re, mut im) = (self.random() * self.noise, self.random() * self.noise);
            for &(k, amp, away, hz) in &on {
                let (carrier, tone) = &mut self.phases[k];
                *tone = (*tone + hz / rate).fract();
                let sound = (TAU * *tone).sin() * 0.6;
                *carrier = (*carrier + (away + sound * DEVIATION_HZ) / rate).fract();
                let (s, c) = (TAU * *carrier).sin_cos();
                re += amp * c;
                im += amp * s;
            }
            p[0] = (127.5 + 127.5 * re).round().clamp(0.0, 255.0) as u8;
            p[1] = (127.5 + 127.5 * im).round().clamp(0.0, 255.0) as u8;
        }
        self.t += iq.len() as u64 / 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_station_is_recognised_in_every_note_and_rest() {
        let (mut iq, mut audio) = (vec![0u8; 24_000], Vec::new());
        for (khz, _, tune) in SIM_STATIONS {
            let mut band = SimBand::new(khz as u32 * 1_000 + OFFSET_HZ);
            for step in 0..tune.len() as u64 {
                // From the last moment of one note into the next.
                band.t = (step + 1) * u64::from(RATE / 4) - 12_000;
                let mut rx = FmReceiver::default();
                for block in 0..7 {
                    band.fill(&mut iq);
                    audio.clear();
                    rx.feed(&iq, &mut audio);
                    if block == 2 {
                        rx.quality();
                    }
                }
                let q = rx.quality().unwrap();
                assert!(q.reception() > Reception::None, "{khz} {step}: {q:?}");
                assert!(q.offset_khz.abs() < 10.0, "{khz} {step}: {q:?}");
            }
        }
    }

    /// A quarter of a second of the simulated band around `khz`.
    fn hear(khz: i32, noise: f32) -> (Vec<f32>, Quality) {
        let mut band = SimBand::new(khz as u32 * 1_000 + OFFSET_HZ);
        band.noise = noise;
        let mut rx = FmReceiver::default();
        let (mut iq, mut audio) = (vec![0u8; 24_000], Vec::new());
        for k in 0..25 {
            band.fill(&mut iq);
            rx.feed(&iq, &mut audio);
            if k == 4 {
                rx.quality();
                audio.clear();
            }
        }
        (audio, rx.quality().unwrap())
    }

    /// Strength of `hz` in the sound: the amplitude of a sine.
    fn tone(audio: &[f32], hz: f32) -> f32 {
        let (mut c, mut s) = (0.0, 0.0);
        for (i, v) in audio.iter().enumerate() {
            let ph = TAU * hz * i as f32 / AUDIO_RATE as f32;
            c += v * ph.cos();
            s += v * ph.sin();
        }
        2.0 * (c * c + s * s).sqrt() / audio.len() as f32
    }

    #[test]
    fn a_station_becomes_its_tone_at_the_right_pitch_and_strength() {
        let (audio, q) = hear(95_600, 0.03);
        assert_eq!(audio.len(), 9_600, "48 000 samples a second");
        let a = tone(&audio, 440.0);
        assert!((a - 0.6).abs() < 0.03, "{a}");
        let rest: f32 = audio.iter().map(|v| v * v).sum::<f32>() / audio.len() as f32;
        let rest = (rest - a * a / 2.0).max(0.0).sqrt();
        assert!(rest < 0.02, "what is not the tone: {rest}");
        assert_eq!(q.reception(), Reception::Good, "{q:?}");
        assert!(q.offset_khz.abs() < 2.0, "{q:?}");
    }

    #[test]
    fn noise_and_neighbouring_channels_are_not_taken_for_a_station() {
        for khz in [
            88_000, 100_000, 95_400, 95_500, 95_700, 95_800, 98_400, 98_600,
        ] {
            let (_, q) = hear(khz, 0.03);
            assert_eq!(q.reception(), Reception::None, "{khz}: {q:?}");
        }
        for (khz, _, _) in SIM_STATIONS {
            let (_, q) = hear(khz, 0.03);
            assert!(q.reception() > Reception::None, "{khz}: {q:?}");
        }
    }

    #[test]
    fn a_station_fades_from_good_through_weak_to_none() {
        let seen: Vec<_> = [0.02, 0.05, 0.1, 0.2, 0.4, 0.8, 1.0]
            .iter()
            .map(|n| hear(95_600, *n).1.reception())
            .collect();
        assert!(seen.is_sorted_by(|a, b| a >= b), "{seen:?}");
        assert_eq!(seen[0], Reception::Good);
        assert!(seen.contains(&Reception::Weak), "{seen:?}");
        assert_eq!(seen[6], Reception::None);
    }

    #[test]
    fn a_fully_modulated_stereo_station_still_counts_as_good() {
        // Pilot, stereo and data subcarriers at their usual strengths.
        let mut rx = FmReceiver::default();
        let (mut ph, mut iq) = (0.0f32, Vec::new());
        for n in 0..240_000u32 {
            let t = n as f32 / RATE as f32;
            let w = |f: f32| (TAU * (f * t).fract()).sin();
            let m = 0.45 * w(1_000.0)
                + 0.09 * w(19_000.0)
                + 0.45 * w(5_000.0) * w(38_000.0)
                + 0.04 * w(57_000.0);
            ph = (ph + (m * DEVIATION_HZ - OFFSET_HZ as f32) / RATE as f32).fract();
            let (s, c) = (TAU * ph).sin_cos();
            iq.push((127.5 + 50.0 * c) as u8);
            iq.push((127.5 + 50.0 * s) as u8);
        }
        let mut audio = Vec::new();
        rx.feed(&iq, &mut audio);
        let q = rx.quality().unwrap();
        assert_eq!(q.reception(), Reception::Good, "{q:?}");
        let audio = &audio[1_920..];
        assert!(tone(audio, 1_000.0) > 0.4);
        assert!(tone(audio, 19_000.0) < 0.002, "the pilot is not heard");
    }

    #[test]
    fn block_borders_leave_no_trace() {
        let mut band = SimBand::new(95_600_000 + OFFSET_HZ);
        let mut iq = vec![0u8; 60_000];
        band.fill(&mut iq);
        let (mut whole, mut parts) = (Vec::new(), Vec::new());
        FmReceiver::default().feed(&iq, &mut whole);
        let mut rx = FmReceiver::default();
        for c in iq.chunks(1_234) {
            rx.feed(c, &mut parts);
        }
        assert_eq!(whole, parts);
    }
}
