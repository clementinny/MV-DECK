//! The independent cut-off of MVZ-PSU, reached through the expander at 0x21:
//! watchdog pulse, latch reset, and the latch's two status lines (HW-12).
//!
//! The hardware decides on its own. This code only proves that the firmware
//! is alive, asks for a reset, and reports. The latch starts tripped, and
//! both status lines read high, which means tripped, when the board is absent.
use crate::expander::Expander;
use core::cell::RefCell;
use embedded_hal::i2c::I2c;

/// Contacts of the MCP23017 at 0x21, as drawn in revision P04.
mod pin {
    pub const WATCHDOG: u8 = 0;
    pub const LATCH_RESET: u8 = 1;
    pub const LATCHED: u8 = 2;
    pub const CAUSE: u8 = 3;
    /// GPB4, LCD_EN: high gives the screen its 5 V. Pulled up on the board.
    pub const SCREEN: u8 = 12;
    /// GPB7, PWR_OFF: high clears the power latch of MVZ-PWR.
    pub const POWER_OFF: u8 = 15;
}

pub const CONTROL_LINES: u8 = 0x21;
/// The watchdog trips after 422 ms at the earliest.
pub const PULSE_US: u64 = 100_000;

pub struct Cutoff {
    lines: RefCell<Expander>,
}

impl Default for Cutoff {
    fn default() -> Self {
        Self {
            lines: RefCell::new(Expander::mcp23017(CONTROL_LINES)),
        }
    }
}

impl Cutoff {
    /// The expander itself, for the ADF4351 on its other contacts. One copy
    /// only: two would overwrite each other's outputs.
    pub fn lines(&self) -> &RefCell<Expander> {
        &self.lines
    }

    /// Every contact back to its resting level. Call first at boot: the
    /// expander keeps its outputs when only the program restarts.
    pub fn release<B: I2c>(&mut self, bus: &mut B) -> Result<(), B::Error> {
        self.lines.get_mut().release(bus)
    }

    /// One full pulse. Only its falling edge counts. Call it from the loop
    /// that supervises the converter, never from a timer.
    pub fn pulse<B: I2c>(&mut self, bus: &mut B) -> Result<(), B::Error> {
        self.strobe(bus, pin::WATCHDOG)
    }

    /// Ask the latch to release the output. It refuses while a cause remains.
    pub fn reset<B: I2c>(&mut self, bus: &mut B) -> Result<(), B::Error> {
        self.strobe(bus, pin::LATCH_RESET)
    }

    fn strobe<B: I2c>(&mut self, bus: &mut B, pin: u8) -> Result<(), B::Error> {
        let lines = self.lines.get_mut();
        lines.drive(bus, pin, true)?;
        lines.drive(bus, pin, false)
    }

    /// Ask MVZ-PWR to switch the whole deck off, or stop asking.
    pub fn power_off<B: I2c>(&mut self, bus: &mut B, off: bool) -> Result<(), B::Error> {
        self.lines.get_mut().drive(bus, pin::POWER_OFF, off)
    }

    /// Give the screen its power, or take it away.
    pub fn screen<B: I2c>(&mut self, bus: &mut B, on: bool) -> Result<(), B::Error> {
        self.lines.get_mut().drive(bus, pin::SCREEN, on)
    }

    /// (latched, cause still present).
    pub fn status<B: I2c>(&self, bus: &mut B) -> Result<(bool, bool), B::Error> {
        let lines = self.lines.borrow();
        Ok((lines.read(bus, pin::LATCHED)?, lines.read(bus, pin::CAUSE)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;

    #[test]
    fn pulse_falls_and_leaves_the_other_lines_alone() {
        let mut bus = Bus::default();
        let mut c = Cutoff::default();
        c.release(&mut bus).unwrap();
        assert_eq!(bus.writes[0], (0x21, vec![0x00, 0xFF, 0xFF]), "inputs");
        c.pulse(&mut bus).unwrap();
        c.reset(&mut bus).unwrap();
        bus.writes.clear();
        c.pulse(&mut bus).unwrap();
        assert_eq!(
            bus.writes,
            vec![(0x21, vec![0x14, 1, 0]), (0x21, vec![0x14, 0, 0])]
        );
        bus.writes.clear();
        c.reset(&mut bus).unwrap();
        assert_eq!(
            bus.writes,
            vec![(0x21, vec![0x14, 2, 0]), (0x21, vec![0x14, 0, 0])]
        );
    }

    #[test]
    fn the_screens_line_is_the_one_on_the_board() {
        let mut bus = Bus::default();
        let mut c = Cutoff::default();
        c.screen(&mut bus, false).unwrap();
        // Its level first, then GPB4 as an output.
        assert_eq!(
            bus.writes,
            vec![
                (0x21, vec![0x14, 0, 0]),
                (0x21, vec![0x00, 0xFF, 0b1110_1111])
            ]
        );
        bus.writes.clear();
        c.screen(&mut bus, true).unwrap();
        assert_eq!(bus.writes, vec![(0x21, vec![0x14, 0, 0b0001_0000])]);
    }

    #[test]
    fn status_lines_and_a_missing_expander() {
        let mut bus = Bus::default();
        let mut c = Cutoff::default();
        bus.reads.extend([vec![0x04, 0], vec![0x04, 0]]);
        assert_eq!(c.status(&mut bus), Ok((true, false)));
        bus.reads.extend([vec![0x08, 0], vec![0x08, 0]]);
        assert_eq!(c.status(&mut bus), Ok((false, true)));
        bus.absent.push(0x21);
        assert!(c.pulse(&mut bus).is_err() && c.status(&mut bus).is_err());
    }
}
