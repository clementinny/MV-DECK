//! 16-bit I/O expanders used as slow control lines for the ESP32: MCP23017 at
//! 0x21 on the deck side, and one at 0x22 behind the multimeter's isolator.
//!
//! Behind side 1 of an ISO1640 the MCP23017 is out of specification at 3.3 V:
//! it needs a low level under 0.2 × VDD = 0.66 V and side 1 gives up to
//! 0.71 V. The TCA9535 accepts 0.3 × VCC = 0.99 V, so it is the one to fit
//! there. Both work here; see `docs/architecture.md`, HW-13.
//!
//! What each contact drives is not decided (HW-13), so none is named here.
//! A contact becomes an output only after its level has been written, so it
//! never passes through the wrong state.
use core::cell::RefCell;
use embedded_hal::i2c::I2c;

/// First register of each pair. In both parts 1 is an input and the two
/// ports follow each other.
#[derive(Clone, Copy)]
struct Map {
    direction: u8,
    input: u8,
    output: u8,
}

const MCP23017: Map = Map {
    direction: 0x00,
    input: 0x12,
    output: 0x14,
};
const TCA9535: Map = Map {
    direction: 0x06,
    input: 0x00,
    output: 0x02,
};

pub struct Expander {
    pub address: u8,
    map: Map,
    /// 1 is an input, the part's power-up state.
    direction: u16,
    level: u16,
}

impl Expander {
    pub fn mcp23017(address: u8) -> Self {
        Self::new(address, MCP23017)
    }

    pub fn tca9535(address: u8) -> Self {
        Self::new(address, TCA9535)
    }

    fn new(address: u8, map: Map) -> Self {
        Self {
            address,
            map,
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
        self.pair(bus, self.map.direction, 0xFFFF)?;
        self.direction = 0xFFFF;
        self.pair(bus, self.map.output, 0)?;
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
        self.pair(bus, self.map.output, level)?;
        self.level = level;
        if self.direction & bit != 0 {
            self.pair(bus, self.map.direction, self.direction & !bit)?;
            self.direction &= !bit;
        }
        Ok(())
    }

    /// Set every contact in `mask` at once, so a group such as an address
    /// never passes through a wrong value.
    pub fn drive_group<B: I2c>(
        &mut self,
        bus: &mut B,
        mask: u16,
        levels: u16,
    ) -> Result<(), B::Error> {
        let level = self.level & !mask | levels & mask;
        self.pair(bus, self.map.output, level)?;
        self.level = level;
        if self.direction & mask != 0 {
            self.pair(bus, self.map.direction, self.direction & !mask)?;
            self.direction &= !mask;
        }
        Ok(())
    }

    /// The level on contact `pin`, such as a lock detect or latch output.
    pub fn read<B: I2c>(&self, bus: &mut B, pin: u8) -> Result<bool, B::Error> {
        Ok(self.levels(bus)? >> (pin & 15) & 1 == 1)
    }

    /// The levels on all contacts at one moment, bit 0 is GPA0.
    pub fn levels<B: I2c>(&self, bus: &mut B) -> Result<u16, B::Error> {
        let mut b = [0u8; 2];
        bus.write_read(self.address, &[self.map.input], &mut b)?;
        Ok(u16::from_le_bytes(b))
    }
}

/// One expander contact as an output pin, for parts whose slow control lines
/// hang on the expander, like the ADF4351's latch and enable (HW-30).
pub struct ExpanderPin<'a, B> {
    pub bus: &'a RefCell<B>,
    pub expander: &'a RefCell<Expander>,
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
        let mut x = Expander::mcp23017(0x21);
        x.release(&mut bus).unwrap();
        bus.writes.clear();
        x.drive(&mut bus, 9, true).unwrap();
        assert_eq!(
            bus.writes,
            vec![
                (0x21, vec![MCP23017.output, 0x00, 0x02]),
                (0x21, vec![MCP23017.direction, 0xFF, 0xFD])
            ]
        );
        bus.writes.clear();
        x.drive(&mut bus, 9, false).unwrap();
        assert_eq!(bus.writes, vec![(0x21, vec![MCP23017.output, 0, 0])]);
        // A failed write leaves the remembered state as it was.
        bus.absent.push(0x21);
        assert!(x.drive(&mut bus, 0, true).is_err());
        assert_eq!((x.level, x.direction), (0, 0xFDFF));
    }

    #[test]
    fn contacts_read_back_and_serve_as_pins() {
        use embedded_hal::digital::OutputPin;
        let bus = RefCell::new(Bus::default());
        let x = RefCell::new(Expander::mcp23017(0x21));
        let mut pin = ExpanderPin {
            bus: &bus,
            expander: &x,
            pin: 3,
        };
        pin.set_high().unwrap();
        pin.set_low().unwrap();
        assert_eq!(
            bus.borrow().writes.last(),
            Some(&(0x21, vec![MCP23017.output, 0, 0]))
        );
        bus.borrow_mut().reads.push_back(vec![0x00, 0x04]);
        assert_eq!(x.borrow().read(&mut *bus.borrow_mut(), 10), Ok(true));
    }

    #[test]
    fn tca9535_uses_its_own_registers() {
        let mut bus = Bus::default();
        let mut x = Expander::tca9535(0x22);
        x.drive(&mut bus, 0, true).unwrap();
        assert_eq!(
            bus.writes,
            vec![(0x22, vec![0x02, 1, 0]), (0x22, vec![0x06, 0xFE, 0xFF])]
        );
        bus.reads.push_back(vec![0x80, 0x00]);
        assert_eq!(x.read(&mut bus, 7), Ok(true));
        assert_eq!(bus.writes.last(), Some(&(0x22, vec![0x00])));
    }
}
