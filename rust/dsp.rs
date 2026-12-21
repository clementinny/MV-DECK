//! Spectrum estimation from 8-bit IQ samples, as an RTL-SDR delivers them.
//! Pure Rust, no allocation per FFT beyond the estimator's own buffers.

/// In-place iterative radix-2 FFT. `re.len()` must be a power of two and
/// equal to `im.len()`.
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    assert!(
        n.is_power_of_two() && im.len() == n,
        "FFT size must be a power of two"
    );
    // Bit-reversal permutation.
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        let (wr, wi) = (ang.cos() as f32, ang.sin() as f32);
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// Averaged, Hann-windowed power spectrum of interleaved unsigned 8-bit IQ
/// samples, in dB relative to full scale, lowest frequency first.
pub struct Estimator {
    n: usize,
    window: Vec<f32>,
    /// Normalisation so a full-scale complex tone reads 0 dBFS.
    norm: f32,
    re: Vec<f32>,
    im: Vec<f32>,
    acc: Vec<f32>,
}

impl Estimator {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 16);
        let window: Vec<f32> = (0..n)
            .map(|i| {
                let x = std::f32::consts::TAU * i as f32 / n as f32;
                0.5 - 0.5 * x.cos()
            })
            .collect();
        let sum: f32 = window.iter().sum();
        Self {
            n,
            norm: sum * sum,
            window,
            re: vec![0.0; n],
            im: vec![0.0; n],
            acc: vec![0.0; n],
        }
    }

    pub fn bins(&self) -> usize {
        self.n
    }

    /// Spectrum of `iq`, averaging every whole block of `n` samples. Returns
    /// `None` with fewer than `n` samples.
    pub fn spectrum(&mut self, iq: &[u8]) -> Option<Vec<f32>> {
        let blocks = iq.len() / 2 / self.n;
        if blocks == 0 {
            return None;
        }
        self.acc.iter_mut().for_each(|a| *a = 0.0);
        for b in 0..blocks {
            let block = &iq[b * 2 * self.n..(b + 1) * 2 * self.n];
            for (k, pair) in block.as_chunks::<2>().0.iter().enumerate() {
                let w = self.window[k];
                self.re[k] = (f32::from(pair[0]) - 127.5) / 127.5 * w;
                self.im[k] = (f32::from(pair[1]) - 127.5) / 127.5 * w;
            }
            fft(&mut self.re, &mut self.im);
            for k in 0..self.n {
                self.acc[k] += self.re[k] * self.re[k] + self.im[k] * self.im[k];
            }
        }
        // Shift so the lowest frequency comes first, centre in the middle.
        let half = self.n / 2;
        let scale = 1.0 / (blocks as f32 * self.norm);
        Some(
            (0..self.n)
                .map(|i| {
                    let p = self.acc[(i + half) % self.n] * scale;
                    10.0 * p.max(1e-14).log10()
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A complex tone at `bin` cycles per block, `amp` of full scale, as
    /// 8-bit IQ.
    fn tone(n: usize, blocks: usize, bin: f32, amp: f32) -> Vec<u8> {
        (0..n * blocks)
            .flat_map(|t| {
                let ph = std::f32::consts::TAU * bin * t as f32 / n as f32;
                [
                    (127.5 + 127.0 * amp * ph.cos()).round() as u8,
                    (127.5 + 127.0 * amp * ph.sin()).round() as u8,
                ]
            })
            .collect()
    }

    #[test]
    fn fft_of_an_impulse_is_flat_and_of_a_tone_is_one_bin() {
        let mut re = vec![0.0; 8];
        let mut im = vec![0.0; 8];
        re[0] = 1.0;
        fft(&mut re, &mut im);
        assert!(re.iter().all(|v| (v - 1.0).abs() < 1e-6));
        let n = 64;
        let mut re: Vec<f32> = (0..n)
            .map(|t| (std::f32::consts::TAU * 5.0 * t as f32 / n as f32).cos())
            .collect();
        let mut im: Vec<f32> = (0..n)
            .map(|t| (std::f32::consts::TAU * 5.0 * t as f32 / n as f32).sin())
            .collect();
        fft(&mut re, &mut im);
        let mag: Vec<f32> = re
            .iter()
            .zip(&im)
            .map(|(a, b)| (a * a + b * b).sqrt())
            .collect();
        let peak = mag.iter().copied().fold(0.0, f32::max);
        assert!((peak - n as f32).abs() < 1e-3);
        assert_eq!(mag.iter().position(|m| *m == peak), Some(5));
    }

    #[test]
    fn a_tone_lands_in_its_bin_near_full_scale() {
        let mut e = Estimator::new(256);
        // +32 bins above centre, at 90 % of full scale.
        let s = e.spectrum(&tone(256, 8, 32.0, 0.9)).unwrap();
        let (i, peak) =
            s.iter().enumerate().fold(
                (0, f32::MIN),
                |m, (i, v)| if *v > m.1 { (i, *v) } else { m },
            );
        assert_eq!(i, 128 + 32);
        assert!((peak - 20.0 * 0.9f32.log10()).abs() < 0.5, "{peak}");
        // Far from the tone, quantisation noise only.
        assert!(s[40] < peak - 40.0, "{}", s[40]);
        // A negative frequency lands below centre.
        let s = e.spectrum(&tone(256, 4, -20.0, 0.5)).unwrap();
        let i = s
            .iter()
            .enumerate()
            .fold(
                (0, f32::MIN),
                |m, (i, v)| if *v > m.1 { (i, *v) } else { m },
            )
            .0;
        assert_eq!(i, 128 - 20);
    }

    #[test]
    fn too_little_data_gives_nothing() {
        let mut e = Estimator::new(64);
        assert!(e.spectrum(&[127; 100]).is_none());
        assert_eq!(e.bins(), 64);
        let quiet = e.spectrum(&[128; 128]).unwrap();
        assert!(quiet.iter().all(|v| v.is_finite()));
    }
}
