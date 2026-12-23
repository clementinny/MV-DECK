//! ADF4351 synthesiser, 35 to 4400 MHz, on the EVAL Board V1.5.
//!
//! Register layout as in the Analog Devices data sheet and in the Linux
//! driver `adf4350`; to be checked on the board. The rules for the output are
//! in [`crate::rf`].
//!
//! The output is a filtered sine only near the VCO's own range. Below
//! 2200 MHz it comes from a divider and carries strong harmonics.
use embedded_hal::digital::OutputPin;
use embedded_hal::spi::SpiBus;

/// Reference oscillator, as marked on the owner's board (HW-30).
pub const REFERENCE_KHZ: u32 = 25_000;
pub const MIN_KHZ: u32 = 35_000;
pub const MAX_KHZ: u32 = 4_400_000;
const VCO_MIN_KHZ: u32 = 2_200_000;
const MAX_MODULUS: u32 = 4095;

/// Nominal output levels in 0.01 dBm, by code. Not measured on this board.
pub const LEVELS_CDBM: [i32; 4] = [-400, -100, 200, 500];

/// Divider settings for one output frequency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuning {
    pub int: u16,
    pub frac: u16,
    pub modulus: u16,
    /// The output divider is `1 << divider`.
    pub divider: u8,
}

/// Best `n/d` for `num/den` with `d` up to `max`, by continued fractions.
fn approximate(num: u32, den: u32, max: u32) -> (u32, u32) {
    let (mut a, mut b) = (u64::from(num), u64::from(den));
    let (mut n0, mut d0, mut n1, mut d1) = (0u64, 1u64, 1u64, 0u64);
    let max = u64::from(max);
    while b != 0 {
        let q = a / b;
        let (n2, d2) = (q * n1 + n0, q * d1 + d0);
        if d2 > max {
            // The largest step that still fits, if it is an improvement.
            let k = (max - d0) / d1;
            let (ns, ds) = (k * n1 + n0, k * d1 + d0);
            let target = u64::from(num);
            let whole = u64::from(den);
            let error = |n: u64, d: u64| (n * whole).abs_diff(target * d) as u128;
            // Compare |n/d - num/den| as cross products.
            if error(ns, ds) * u128::from(d1) < error(n1, d1) * u128::from(ds) {
                return (ns as u32, ds as u32);
            }
            break;
        }
        (n0, d0, n1, d1) = (n1, d1, n2, d2);
        (a, b) = (b, a % b);
    }
    (n1 as u32, d1 as u32)
}

impl Tuning {
    /// `None` outside 35 to 4400 MHz.
    pub fn new(khz: u32, reference_khz: u32) -> Option<Self> {
        if !(MIN_KHZ..=MAX_KHZ).contains(&khz) || reference_khz == 0 {
            return None;
        }
        let mut divider = 0;
        while khz << divider < VCO_MIN_KHZ {
            divider += 1;
        }
        let vco = khz << divider;
        let (mut int, rest) = (vco / reference_khz, vco % reference_khz);
        let (mut frac, mut modulus) = approximate(rest, reference_khz, MAX_MODULUS);
        if frac == modulus {
            int += 1;
            frac = 0;
        }
        // The part needs a modulus of at least 2.
        if modulus < 2 {
            (frac, modulus) = (frac * 2, 2);
        }
        Some(Self {
            int: int as u16,
            frac: frac as u16,
            modulus: modulus as u16,
            divider,
        })
    }

    /// The frequency these settings give, in Hz.
    pub fn hz(&self, reference_khz: u32) -> u64 {
        let m = u64::from(self.modulus);
        let n = u64::from(self.int) * m + u64::from(self.frac);
        (n * u64::from(reference_khz) * 1000 / m) >> self.divider
    }
}

/// RF output enable in R4.
const RF_STAGE: u32 = 1 << 5;

/// The six registers, R5 first, in the order they are written.
pub fn registers(t: &Tuning, reference_khz: u32, level: u8, output: bool) -> [u32; 6] {
    // Band-select clock: at most 125 kHz.
    let band = reference_khz.div_ceil(125).clamp(1, 255);
    let r0 = u32::from(t.int) << 15 | u32::from(t.frac) << 3;
    // 8/9 prescaler, phase word 1.
    let r1 = 1 << 27 | 1 << 15 | u32::from(t.modulus) << 3 | 1;
    // Digital lock detect on MUXOUT, R counter 1, 2.5 mA charge pump,
    // positive polarity; powered down while the output is off.
    // Lock is judged the integer-N way when there is no fraction.
    let r2 = 0b110 << 26
        | 1 << 14
        | 7 << 9
        | u32::from(t.frac == 0) << 8
        | 1 << 6
        | u32::from(!output) << 5
        | 2;
    let r3 = 150 << 3 | 3;
    // Fundamental feedback; output muted until lock.
    let r4 = 1 << 23
        | u32::from(t.divider) << 20
        | band << 12
        | 1 << 10
        | u32::from(output) << 5
        | u32::from(level & 3) << 3
        | 4;
    let r5 = 1 << 22 | 3 << 19 | 5;
    [r5, r4, r3, r2, r1, r0]
}

#[derive(Debug, PartialEq, Eq)]
pub enum Adf4351Error<S, P> {
    Spi(S),
    Pin(P),
    /// Outside 35 to 4400 MHz.
    Frequency,
}

/// `latch` is LE and `enable` is CE; both hang on the expander at 0x21
/// (HW-30). CE has a pull-down on the board, so without firmware the part is
/// off. Other devices share the SPI bus: nothing else may use it between a
/// word and its latch edge, which the borrowed bus guarantees.
pub struct Adf4351<S, L, E> {
    spi: S,
    latch: L,
    enable: E,
    pub reference_khz: u32,
}

impl<S: SpiBus, L: OutputPin, E: OutputPin<Error = L::Error>> Adf4351<S, L, E> {
    pub fn new(spi: S, latch: L, enable: E, reference_khz: u32) -> Self {
        Self {
            spi,
            latch,
            enable,
            reference_khz,
        }
    }

    fn word(&mut self, w: u32) -> Result<(), Adf4351Error<S::Error, L::Error>> {
        self.latch.set_low().map_err(Adf4351Error::Pin)?;
        self.spi
            .write(&w.to_be_bytes())
            .and_then(|()| self.spi.flush())
            .map_err(Adf4351Error::Spi)?;
        // The rising edge loads the register.
        self.latch.set_high().map_err(Adf4351Error::Pin)?;
        self.latch.set_low().map_err(Adf4351Error::Pin)
    }

    /// Program everything. With `output` false the enable line goes low first,
    /// so the output stops even if the registers cannot be written.
    ///
    /// With `output` true the part is enabled and tuned with its RF stage
    /// off, and only then is the stage switched on. This also holds when it
    /// was already running, so a new frequency never passes through a mix of
    /// old and new registers. R0 comes last again after R4, as in Linux.
    pub fn apply(
        &mut self,
        output: bool,
        khz: u32,
        level: u8,
    ) -> Result<Tuning, Adf4351Error<S::Error, L::Error>> {
        if !output {
            self.enable.set_low().map_err(Adf4351Error::Pin)?;
        }
        let t = Tuning::new(khz, self.reference_khz).ok_or(Adf4351Error::Frequency)?;
        let r = registers(&t, self.reference_khz, level, output);
        if output {
            let silent = r[1] & !RF_STAGE;
            // Before the enable line: it may keep registers from before.
            self.word(silent)?;
            self.enable.set_high().map_err(Adf4351Error::Pin)?;
            for w in [r[0], silent, r[2], r[3], r[4], r[5], r[1], r[5]] {
                self.word(w)?;
            }
        } else {
            for w in r {
                self.word(w)?;
            }
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;
    use core::convert::Infallible;
    use std::vec::Vec;

    #[test]
    fn every_kilohertz_is_reached_closely() {
        for khz in (MIN_KHZ..=MAX_KHZ).step_by(7_919).chain([
            35_000, 433_920, 868_300, 1_000_000, 2_199_999, 2_200_000, 2_224_999, 4_400_000,
        ]) {
            let t = Tuning::new(khz, REFERENCE_KHZ).unwrap();
            assert!(
                t.frac < t.modulus && (2..=4095).contains(&t.modulus),
                "{t:?}"
            );
            // The 8/9 prescaler needs an integer part of at least 75.
            assert!((75..=176).contains(&t.int), "{khz}: {t:?}");
            let hz = t.hz(REFERENCE_KHZ);
            assert!(
                hz.abs_diff(u64::from(khz) * 1000) <= 3_100,
                "{khz} kHz gave {hz} Hz"
            );
        }
        assert_eq!(Tuning::new(34_999, REFERENCE_KHZ), None);
        assert_eq!(Tuning::new(4_400_001, REFERENCE_KHZ), None);
    }

    #[test]
    fn exact_ratios_stay_exact() {
        let t = Tuning::new(1_000_000, REFERENCE_KHZ).unwrap();
        assert_eq!((t.int, t.frac, t.divider), (160, 0, 2));
        assert_eq!(t.hz(REFERENCE_KHZ), 1_000_000_000);
        // 433.92 MHz × 8 = 3471.36 MHz = 138 + 534/625 references.
        let t = Tuning::new(433_920, REFERENCE_KHZ).unwrap();
        assert_eq!((t.int, t.frac, t.modulus, t.divider), (138, 534, 625, 3));
    }

    #[test]
    fn off_powers_down_and_every_register_has_its_address() {
        let t = Tuning::new(868_300, REFERENCE_KHZ).unwrap();
        for output in [false, true] {
            let r = registers(&t, REFERENCE_KHZ, 3, output);
            for (w, address) in r.iter().zip([5, 4, 3, 2, 1, 0]) {
                assert_eq!(w & 7, address);
            }
            assert_eq!(r[1] >> 5 & 1, u32::from(output), "RF output enable");
            assert_eq!(r[3] >> 5 & 1, u32::from(!output), "power down");
            assert_eq!(r[1] >> 12 & 0xFF, 200, "125 kHz band select");
            assert_eq!(r[1] >> 3 & 3, 3, "level code");
        }
    }

    #[derive(Default)]
    struct Wire {
        shift: Vec<u8>,
        latched: Vec<u32>,
        /// Enable changes, with the registers latched before each.
        enabled: Vec<(bool, usize)>,
    }
    struct Spi<'a>(&'a RefCell<Wire>);
    struct Latch<'a>(&'a RefCell<Wire>);
    impl embedded_hal::spi::ErrorType for Spi<'_> {
        type Error = Infallible;
    }
    impl SpiBus for Spi<'_> {
        fn read(&mut self, _: &mut [u8]) -> Result<(), Infallible> {
            Ok(())
        }
        fn write(&mut self, b: &[u8]) -> Result<(), Infallible> {
            self.0.borrow_mut().shift.extend_from_slice(b);
            Ok(())
        }
        fn transfer(&mut self, _: &mut [u8], b: &[u8]) -> Result<(), Infallible> {
            self.write(b)
        }
        fn transfer_in_place(&mut self, _: &mut [u8]) -> Result<(), Infallible> {
            Ok(())
        }
        fn flush(&mut self) -> Result<(), Infallible> {
            Ok(())
        }
    }
    impl embedded_hal::digital::ErrorType for Latch<'_> {
        type Error = Infallible;
    }
    impl OutputPin for Latch<'_> {
        fn set_low(&mut self) -> Result<(), Infallible> {
            Ok(())
        }
        fn set_high(&mut self) -> Result<(), Infallible> {
            let mut w = self.0.borrow_mut();
            // Other traffic on a shared bus may precede; only the last 32
            // bits before the edge count.
            let n = w.shift.len();
            let b: [u8; 4] = w.shift[n - 4..].try_into().unwrap();
            w.latched.push(u32::from_be_bytes(b));
            Ok(())
        }
    }

    struct Enable<'a>(&'a RefCell<Wire>);
    impl embedded_hal::digital::ErrorType for Enable<'_> {
        type Error = Infallible;
    }
    impl OutputPin for Enable<'_> {
        fn set_low(&mut self) -> Result<(), Infallible> {
            let n = self.0.borrow().latched.len();
            self.0.borrow_mut().enabled.push((false, n));
            Ok(())
        }
        fn set_high(&mut self) -> Result<(), Infallible> {
            let n = self.0.borrow().latched.len();
            self.0.borrow_mut().enabled.push((true, n));
            Ok(())
        }
    }

    #[test]
    fn six_registers_are_latched_highest_first() {
        let w = RefCell::new(Wire::default());
        let mut g = Adf4351::new(Spi(&w), Latch(&w), Enable(&w), REFERENCE_KHZ);
        g.apply(false, 100_000, 0).unwrap();
        let order: Vec<u32> = w.borrow().latched.iter().map(|r| r & 7).collect();
        assert_eq!(order, [5, 4, 3, 2, 1, 0]);
        assert_eq!(g.apply(true, 10, 0), Err(Adf4351Error::Frequency));
        assert_eq!(w.borrow().latched.len(), 6, "nothing sent when refused");
        g.apply(true, 100_000, 0).unwrap();
        let w = w.borrow();
        // Off acts before any register. On comes after R4 with its RF stage
        // off, and the stage follows only when all six are in.
        assert_eq!(w.enabled, [(false, 0), (true, 7)]);
        let on = &w.latched[6..];
        let order: Vec<u32> = on.iter().map(|r| r & 7).collect();
        assert_eq!(order, [4, 5, 4, 3, 2, 1, 0, 4, 0]);
        let stage: Vec<bool> = on
            .iter()
            .filter(|r| *r & 7 == 4)
            .map(|r| r & RF_STAGE != 0)
            .collect();
        assert_eq!(stage, [false, false, true]);
        // 100 MHz is a whole number of references, so integer-N lock detect.
        assert_eq!(on[4] >> 8 & 1, 1);
    }
}
