//! TCA9548A I²C multiplexer: exactly one channel is selected for one
//! transaction, then the bus is deselected again (control byte 0x00).
//!
//! The controller firmware is a single loop, so holding `&mut` to the bus
//! for the whole select, transfer and deselect is the mutex the hardware
//! notes ask for: no other transfer can run in between.
use embedded_hal::i2c::I2c;

/// Default address with A0..A2 low, reserved for the mux on the main bus.
pub const ADDRESS: u8 = 0x70;

pub struct Mux {
    pub address: u8,
}

impl Default for Mux {
    fn default() -> Self {
        Self { address: ADDRESS }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum MuxError<E> {
    /// The mux did not take the channel selection.
    Select(E),
    /// The device behind the channel failed.
    Device(E),
    /// Channel above 7.
    Channel,
}

impl Mux {
    /// Is the mux answering? Writes 0x00, which also deselects every channel.
    pub fn present<B: I2c>(&self, bus: &mut B) -> bool {
        bus.write(self.address, &[0]).is_ok()
    }

    /// Run `f` with only `channel` connected, and always deselect afterwards.
    pub fn with<B: I2c, T>(
        &self,
        bus: &mut B,
        channel: u8,
        f: impl FnOnce(&mut B) -> Result<T, B::Error>,
    ) -> Result<T, MuxError<B::Error>> {
        if channel > 7 {
            return Err(MuxError::Channel);
        }
        bus.write(self.address, &[1 << channel])
            .map_err(MuxError::Select)?;
        let r = f(bus).map_err(MuxError::Device);
        let _ = bus.write(self.address, &[0]);
        r
    }
}

#[cfg(test)]
pub(crate) mod fake {
    //! A recording I²C bus shared by the driver tests.
    use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation};
    use std::collections::VecDeque;
    use std::vec::Vec;

    #[derive(Default)]
    pub struct Bus {
        /// (address, bytes) for every write, in order.
        pub writes: Vec<(u8, Vec<u8>)>,
        /// Bytes answered to reads, in order.
        pub reads: VecDeque<Vec<u8>>,
        /// Addresses that do not acknowledge.
        pub absent: Vec<u8>,
    }

    impl ErrorType for Bus {
        type Error = ErrorKind;
    }

    impl I2c for Bus {
        fn transaction(&mut self, address: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            if self.absent.contains(&address) {
                return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
            }
            for op in ops {
                match op {
                    Operation::Write(b) => self.writes.push((address, b.to_vec())),
                    Operation::Read(buf) => {
                        let data = self.reads.pop_front().ok_or(ErrorKind::Other)?;
                        buf.copy_from_slice(&data[..buf.len()]);
                    }
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;

    #[test]
    fn one_channel_then_deselect_even_on_error() {
        let mut bus = fake::Bus::default();
        let mux = Mux::default();
        let r = mux.with(&mut bus, 1, |b| b.write(0x40, &[0x02]));
        assert_eq!(r, Ok(()));
        assert_eq!(
            bus.writes,
            vec![(0x70, vec![0x02]), (0x40, vec![0x02]), (0x70, vec![0x00])]
        );
        bus.writes.clear();
        bus.absent.push(0x40);
        assert!(matches!(
            mux.with(&mut bus, 0, |b| b.write(0x40, &[0xF5])),
            Err(MuxError::Device(_))
        ));
        assert_eq!(bus.writes, vec![(0x70, vec![0x01]), (0x70, vec![0x00])]);
        assert_eq!(mux.with(&mut bus, 8, |_| Ok(())), Err(MuxError::Channel));
    }
}
