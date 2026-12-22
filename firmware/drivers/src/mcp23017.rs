//! MCP23017 I/O expander used as slow control lines for the ESP32: 0x21 on
//! the deck side, 0x22 behind the multimeter's isolator (both proposed).
//!
//! What each contact drives is not decided (HW-13), so none is named here.
//! A contact becomes an output only after its level has been written, so it
//! never passes through the wrong state.
use embedded_hal::i2c::I2c;

const IODIRA: u8 = 0x00;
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
}
