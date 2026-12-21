//! AD9833 waveform generator on SPI (SCLK GPIO18, SDATA GPIO23, FSYNC
//! GPIO5). 16-bit words, MSB first, data taken on the falling clock edge
//! (SPI mode 2), FSYNC low for each word.
//!
//! Only frequency, phase and waveform are programmable. The output stage of
//! the module has fixed amplitude and offset (HW-07); they are reported as
//! nominal values, never set.
use embedded_hal::digital::OutputPin;
use embedded_hal::spi::SpiBus;

/// Master clock of the module, provisional until the oscillator on the
/// delivered board is read (HW-07). Kept as a parameter of [`Ad9833::new`].
pub const MCLK_HZ: u32 = 25_000_000;

const B28: u16 = 1 << 13;
const RESET: u16 = 1 << 8;
const SLEEP1: u16 = 1 << 7;
const SLEEP12: u16 = 1 << 6;
const OPBITEN: u16 = 1 << 5;
const DIV2: u16 = 1 << 3;
const MODE: u16 = 1 << 1;
const FREQ0: u16 = 0x4000;
const PHASE0: u16 = 0xC000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waveform {
    Sine,
    Triangle,
    /// MSB of the DAC data at the comparator-free output: a logic-level
    /// square wave whose amplitude is not the sine's.
    Square,
}

impl Waveform {
    pub fn from_code(c: i32) -> Option<Self> {
        match c {
            mv_deck_protocol::field::waveform::SINE => Some(Self::Sine),
            mv_deck_protocol::field::waveform::TRIANGLE => Some(Self::Triangle),
            mv_deck_protocol::field::waveform::SQUARE => Some(Self::Square),
            _ => None,
        }
    }

    fn bits(self) -> u16 {
        match self {
            Self::Sine => 0,
            Self::Triangle => MODE,
            Self::Square => OPBITEN | DIV2,
        }
    }
}

/// 28-bit frequency word for a frequency in centihertz, rounded.
pub fn frequency_word(centihertz: u32, mclk_hz: u32) -> u32 {
    let w = ((u64::from(centihertz) << 28) + u64::from(mclk_hz) * 50) / (u64::from(mclk_hz) * 100);
    w.min((1 << 28) - 1) as u32
}

/// The frequency a word really produces, in centihertz.
pub fn word_frequency(word: u32, mclk_hz: u32) -> u32 {
    ((u64::from(word) * u64::from(mclk_hz) * 100 + (1 << 27)) >> 28) as u32
}

/// 12-bit phase word for a phase in millidegrees, rounded and wrapped.
pub fn phase_word(millidegrees: u32) -> u16 {
    (((u64::from(millidegrees % 360_000) * 4096 + 180_000) / 360_000) % 4096) as u16
}

pub fn word_phase(word: u16) -> u32 {
    ((u64::from(word & 0x0FFF) * 360_000 + 2048) / 4096) as u32
}

pub struct Ad9833<S, P> {
    spi: S,
    fsync: P,
    pub mclk_hz: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Ad9833Error<S, P> {
    Spi(S),
    Pin(P),
}

impl<S: SpiBus, P: OutputPin> Ad9833<S, P> {
    pub fn new(spi: S, fsync: P, mclk_hz: u32) -> Self {
        Self {
            spi,
            fsync,
            mclk_hz,
        }
    }

    fn word(&mut self, w: u16) -> Result<(), Ad9833Error<S::Error, P::Error>> {
        self.fsync.set_low().map_err(Ad9833Error::Pin)?;
        let r = self
            .spi
            .write(&w.to_be_bytes())
            .and_then(|()| self.spi.flush());
        self.fsync.set_high().map_err(Ad9833Error::Pin)?;
        r.map_err(Ad9833Error::Spi)
    }

    /// Program everything. Off holds the phase accumulator in reset and
    /// powers the DAC down, so the pin sits at its idle level.
    pub fn apply(
        &mut self,
        output: bool,
        centihertz: u32,
        waveform: Waveform,
        millidegrees: u32,
    ) -> Result<(), Ad9833Error<S::Error, P::Error>> {
        let f = frequency_word(centihertz, self.mclk_hz);
        self.word(B28 | RESET)?;
        self.word(FREQ0 | (f & 0x3FFF) as u16)?;
        self.word(FREQ0 | (f >> 14) as u16)?;
        self.word(PHASE0 | phase_word(millidegrees))?;
        let control = if output {
            B28 | waveform.bits()
        } else {
            B28 | RESET | SLEEP1 | SLEEP12
        };
        self.word(control)
    }

    pub fn release(self) -> (S, P) {
        (self.spi, self.fsync)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::convert::Infallible;
    use std::vec::Vec;

    #[derive(Default)]
    struct Wire {
        words: Vec<u16>,
        pending: Vec<u8>,
        selected: bool,
    }
    struct Spi<'a>(&'a core::cell::RefCell<Wire>);
    struct Pin<'a>(&'a core::cell::RefCell<Wire>);

    impl embedded_hal::spi::ErrorType for Spi<'_> {
        type Error = Infallible;
    }
    impl SpiBus for Spi<'_> {
        fn read(&mut self, _: &mut [u8]) -> Result<(), Infallible> {
            Ok(())
        }
        fn write(&mut self, b: &[u8]) -> Result<(), Infallible> {
            let mut w = self.0.borrow_mut();
            assert!(w.selected, "data clocked with FSYNC high");
            w.pending.extend_from_slice(b);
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
    impl embedded_hal::digital::ErrorType for Pin<'_> {
        type Error = Infallible;
    }
    impl OutputPin for Pin<'_> {
        fn set_low(&mut self) -> Result<(), Infallible> {
            self.0.borrow_mut().selected = true;
            Ok(())
        }
        fn set_high(&mut self) -> Result<(), Infallible> {
            let mut w = self.0.borrow_mut();
            w.selected = false;
            let p = core::mem::take(&mut w.pending);
            assert_eq!(p.len(), 2, "one 16-bit word per FSYNC frame");
            w.words.push(u16::from_be_bytes([p[0], p[1]]));
            Ok(())
        }
    }

    #[test]
    fn frequency_words_follow_the_data_sheet() {
        // Data sheet example: 400 Hz at 25 MHz is 0x10C7 (4295).
        assert_eq!(frequency_word(40_000, 25_000_000), 4295);
        // Resolution 25 MHz / 2^28 = 0.0931 Hz.
        assert_eq!(frequency_word(9, 25_000_000), 1);
        assert_eq!(word_frequency(1, 25_000_000), 9);
        assert_eq!(frequency_word(1_250_000_000, 25_000_000), 1 << 27);
        assert_eq!(frequency_word(u32::MAX, 25_000_000), (1 << 28) - 1);
        let f = frequency_word(100_000, 25_000_000);
        assert!(word_frequency(f, 25_000_000).abs_diff(100_000) <= 5);
    }

    #[test]
    fn phase_words_wrap() {
        assert_eq!(phase_word(0), 0);
        assert_eq!(phase_word(90_000), 1024);
        assert_eq!(phase_word(360_000), 0);
        assert_eq!(phase_word(359_990), 0);
        assert_eq!(word_phase(1024), 90_000);
    }

    #[test]
    fn programming_sequence_and_off_state() {
        let w = core::cell::RefCell::new(Wire::default());
        let mut g = Ad9833::new(Spi(&w), Pin(&w), MCLK_HZ);
        g.apply(true, 40_000, Waveform::Triangle, 90_000).unwrap();
        assert_eq!(
            w.borrow().words,
            [0x2100, 0x4000 | 4295, 0x4000, 0xC000 | 1024, 0x2002]
        );
        w.borrow_mut().words.clear();
        g.apply(false, 40_000, Waveform::Square, 0).unwrap();
        assert_eq!(*w.borrow().words.last().unwrap(), 0x21C0);
        w.borrow_mut().words.clear();
        g.apply(true, 40_000, Waveform::Square, 0).unwrap();
        assert_eq!(*w.borrow().words.last().unwrap(), 0x2028);
        assert_eq!(Waveform::from_code(1), Some(Waveform::Triangle));
        assert_eq!(Waveform::from_code(3), None);
    }
}
