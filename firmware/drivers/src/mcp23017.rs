//! MCP23017 I/O expander used as slow control lines for the ESP32: 0x21 on
//! the deck side, 0x22 behind the multimeter's isolator (both proposed).
//!
//! Behind side 1 of an ISO1640 this part is out of specification at 3.3 V: it
//! needs a low level under 0.2 × VDD = 0.66 V and side 1 gives up to 0.71 V.
//! See `docs/architecture.md`, HW-13.
//!
//! What each contact drives is not decided (HW-13), so none is named here.
//! A contact becomes an output only after its level has been written, so it
//! never passes through the wrong state.
use core::cell::RefCell;
use embedded_hal::i2c::I2c;

const IODIRA: u8 = 0x00;
const GPIOA: u8 = 0x12;
const OLATA: u8 = 0x14;

pub struct Mcp23017 {
    pub address: u8,
    /// 1 is an input, the part's power-up state.
    direction: u16,
    level: u16,
}

impl Mcp23017 {
    pub fn new(address: u8) -> Self {
        Self {
            address,
            direction: 0xFFFF,
            level: 0,
        }
    }

    fn pair<B: I2c>(&self, bus: &mut B, reg: u8, v: u16) -> Result<(), B::Error> {
        let [a, b] = v.to_le_bytes();
        bus.write(self.address, &[reg, a, b])
    }

    /// Every contact an input with its latch low. Call at boot: the expander
    /// keeps its state when only the ESP32 restarts.
    pub fn release<B: I2c>(&mut self, bus: &mut B) -> Result<(), B::Error> {
        self.pair(bus, IODIRA, 0xFFFF)?;
        self.direction = 0xFFFF;
        self.pair(bus, OLATA, 0)?;
        self.level = 0;
        Ok(())
    }

    /// Drive contact `pin` (0 to 7 are GPA, 8 to 15 GPB).
    pub fn drive<B: I2c>(&mut self, bus: &mut B, pin: u8, high: bool) -> Result<(), B::Error> {
        let bit = 1u16 << (pin & 15);
        let level = if high {
            self.level | bit
        } else {
            self.level & !bit
        };
        self.pair(bus, OLATA, level)?;
        self.level = level;
        if self.direction & bit != 0 {
            self.pair(bus, IODIRA, self.direction & !bit)?;
            self.direction &= !bit;
        }
        Ok(())
    }

    /// The level on contact `pin`, such as a lock detect or latch output.
    pub fn read<B: I2c>(&self, bus: &mut B, pin: u8) -> Result<bool, B::Error> {
        let mut b = [0u8; 2];
        bus.write_read(self.address, &[GPIOA], &mut b)?;
        Ok(u16::from_le_bytes(b) >> (pin & 15) & 1 == 1)
    }
}

/// One expander contact as an output pin, for parts whose slow control lines
/// hang on the expander, like the ADF4351's latch and enable (HW-30).
pub struct ExpanderPin<'a, B> {
    pub bus: &'a RefCell<B>,
    pub expander: &'a RefCell<Mcp23017>,
    pub pin: u8,
}

impl<B: I2c> embedded_hal::digital::ErrorType for ExpanderPin<'_, B> {
    type Error = PinError<B::Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub struct PinError<E>(pub E);

impl<E: core::fmt::Debug> embedded_hal::digital::Error for PinError<E> {
    fn kind(&self) -> embedded_hal::digital::ErrorKind {
        embedded_hal::digital::ErrorKind::Other
    }
}

impl<B: I2c> embedded_hal::digital::OutputPin for ExpanderPin<'_, B> {
    fn set_low(&mut self) -> Result<(), Self::Error> {
        self.expander
            .borrow_mut()
            .drive(&mut *self.bus.borrow_mut(), self.pin, false)
            .map_err(PinError)
    }

    fn set_high(&mut self) -> Result<(), Self::Error> {
        self.expander
            .borrow_mut()
            .drive(&mut *self.bus.borrow_mut(), self.pin, true)
            .map_err(PinError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tca9548a::fake::Bus;
    use std::vec;

    #[test]
    fn level_is_written_before_the_contact_becomes_an_output() {
        let mut bus = Bus::default();
        let mut x = Mcp23017::new(0x21);
        x.release(&mut bus).unwrap();
        bus.writes.clear();
        x.drive(&mut bus, 9, true).unwrap();
        assert_eq!(
            bus.writes,
            vec![
                (0x21, vec![OLATA, 0x00, 0x02]),
                (0x21, vec![IODIRA, 0xFF, 0xFD])
            ]
        );
        bus.writes.clear();
        x.drive(&mut bus, 9, false).unwrap();
        assert_eq!(bus.writes, vec![(0x21, vec![OLATA, 0, 0])]);
        // A failed write leaves the remembered state as it was.
        bus.absent.push(0x21);
        assert!(x.drive(&mut bus, 0, true).is_err());
        assert_eq!((x.level, x.direction), (0, 0xFDFF));
    }

    #[test]
    fn contacts_read_back_and_serve_as_pins() {
        use embedded_hal::digital::OutputPin;
        let bus = RefCell::new(Bus::default());
        let x = RefCell::new(Mcp23017::new(0x21));
        let mut pin = ExpanderPin {
            bus: &bus,
            expander: &x,
            pin: 3,
        };
        pin.set_high().unwrap();
        pin.set_low().unwrap();
        assert_eq!(bus.borrow().writes.last(), Some(&(0x21, vec![OLATA, 0, 0])));
        bus.borrow_mut().reads.push_back(vec![0x00, 0x04]);
        assert_eq!(x.borrow().read(&mut *bus.borrow_mut(), 10), Ok(true));
    }
}
