//! Everything the controller sends to a radio passes here, and only what
//! listening needs gets through. An unknown command is refused, so a mistake
//! elsewhere cannot start a transmitter.
//!
//! The Core1262-HF has a second barrier: its antenna switch. The line that
//! connects the transmitter is not in [`Output`], and the firmware holds it
//! low.
//!
//! With the `transmit` feature a packet can be sent with a [`Permit`], which
//! exists only for settings that are licence-free or that the person confirmed.
#[cfg(feature = "transmit")]
use mv_deck_protocol::field::radio_rule as rule;
use mv_deck_protocol::radio::Radio;
#[cfg(feature = "transmit")]
use mv_deck_protocol::transmit::{self, Level};

/// Lines the drivers may move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// NRST of the SX1262, active low.
    LoraReset,
    /// RXEN: the antenna goes to the SX1262's receiver.
    LoraReceive,
    /// CE of the nRF24L01+.
    Nrf24Enable,
    /// TXEN: the antenna goes to the SX1262's transmitter.
    #[cfg(feature = "transmit")]
    LoraTransmit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    LoraBusy,
    /// DIO1 of the SX1262: something to fetch.
    LoraEvent,
    /// GDO0 of the CC1101: a packet waits.
    Cc1101Event,
}

/// The wires, as the controller provides them.
pub trait Lines {
    /// One SPI transaction with this radio selected. The answer replaces
    /// `buf`. False when the transfer failed.
    fn transfer(&mut self, radio: Radio, buf: &mut [u8]) -> bool;
    fn set(&mut self, line: Output, high: bool);
    fn get(&mut self, line: Input) -> bool;
    fn wait_us(&mut self, us: u32);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Not a command that listening needs.
    Refused,
    Transfer,
    /// The radio stayed busy.
    Busy,
}

/// Leave to send one packet.
#[cfg(feature = "transmit")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permit {
    pub radio: Radio,
    pub khz: i32,
    pub preset: i32,
    pub level: Level,
    /// Time on the air, µs.
    pub airtime_us: u32,
}

#[cfg(feature = "transmit")]
impl Permit {
    /// `confirmed`: the person wants it outside the licence-free limits.
    pub fn new(
        radio: Radio,
        khz: i32,
        preset: i32,
        percent: i32,
        length: usize,
        confirmed: bool,
    ) -> Option<Self> {
        let fits = (1..=transmit::longest(radio)).contains(&length);
        let allowed = match transmit::rule(radio, khz, preset, percent) {
            rule::PERMITTED => true,
            rule::BAND | rule::POWER => confirmed,
            _ => false,
        };
        if !fits || !allowed {
            return None;
        }
        Some(Self {
            radio,
            khz,
            preset,
            level: transmit::level_at(radio, khz, percent),
            airtime_us: transmit::airtime_us(radio, preset, length),
        })
    }
}

pub struct Guard<L> {
    lines: L,
}

impl<L: Lines> Guard<L> {
    pub fn new(lines: L) -> Self {
        Self { lines }
    }

    pub fn transfer(&mut self, radio: Radio, buf: &mut [u8]) -> Result<(), Fault> {
        if !listens_only(radio, buf) {
            return Err(Fault::Refused);
        }
        self.pass(radio, buf)
    }

    /// A transaction that sending needs as well.
    #[cfg(feature = "transmit")]
    pub fn send(&mut self, p: &Permit, buf: &mut [u8]) -> Result<(), Fault> {
        // The nRF24L01+ has its power in a register that listening writes too.
        let power = p.radio == Radio::Nrf24 && buf.first() == Some(&0x26);
        if !sends(p, buf) && (power || !listens_only(p.radio, buf)) {
            return Err(Fault::Refused);
        }
        self.pass(p.radio, buf)
    }

    fn pass(&mut self, radio: Radio, buf: &mut [u8]) -> Result<(), Fault> {
        if self.lines.transfer(radio, buf) {
            Ok(())
        } else {
            Err(Fault::Transfer)
        }
    }

    pub fn set(&mut self, line: Output, high: bool) {
        self.lines.set(line, high);
    }

    pub fn get(&mut self, line: Input) -> bool {
        self.lines.get(line)
    }

    pub fn wait_us(&mut self, us: u32) {
        self.lines.wait_us(us);
    }

    /// The wires, for the other device on the same bus.
    pub fn lines(&mut self) -> &mut L {
        &mut self.lines
    }
}

/// Is this transaction one that only listening needs?
pub fn listens_only(radio: Radio, buf: &[u8]) -> bool {
    let Some((&head, rest)) = buf.split_first() else {
        return false;
    };
    match radio {
        Radio::Lora => sx1262(head, rest),
        Radio::Cc1101 => cc1101(head, rest),
        Radio::Nrf24 => nrf24(head, rest),
    }
}

/// What sending one packet needs beyond listening.
#[cfg(feature = "transmit")]
fn sends(p: &Permit, buf: &[u8]) -> bool {
    let Some((&head, args)) = buf.split_first() else {
        return false;
    };
    let code = p.level.code;
    match p.radio {
        Radio::Lora => match head {
            // SetTx, always with a time limit.
            0x83 => args.len() == 3 && args != [0; 3] && args != [0xFF; 3],
            // The amplifier for this level, and the permitted power.
            0x95 if p.level.strong() => args == [4, 7, 0, 1],
            0x95 => args == [2, 2, 0, 1],
            0x8E => args == [code, 4],
            0x0E => args.len() > 1 && args[0] == 0,
            // TxModulation and TxClampConfig, chapters 15.1 and 15.2.
            0x0D => args.len() == 3 && matches!(args[..2], [0x08, 0x89 | 0xD8]),
            _ => false,
        },
        Radio::Cc1101 => match head {
            // STX and SFTX.
            0x35 | 0x3B => args.is_empty(),
            0x3E => args == [code],
            0x7F => args.first().map(|n| usize::from(*n) + 1) == Some(args.len()),
            _ => false,
        },
        Radio::Nrf24 => match head {
            // CONFIG as a transmitter, its address, and a payload.
            0x20 => args == [0x0E],
            0x26 => args.len() == 1 && args[0] & 0x97 == code << 1,
            0x30 => args.len() == 5,
            0xA0 => args.len() == 32,
            _ => false,
        },
    }
}

/// Opcodes of the SX1261/2 data sheet, chapter 11. Not among them: SetTx
/// 0x83, continuous wave 0xD1, infinite preamble 0xD2, SetCad 0xC5, whose
/// exit may transmit, the amplifier settings and WriteBuffer.
fn sx1262(op: u8, args: &[u8]) -> bool {
    match op {
        0x02 | 0x07 | 0x08 | 0x80 | 0x82 | 0x86 | 0x89 | 0x8A | 0x8B | 0x8C | 0x8F | 0x97
        | 0x98 => true,
        0x12 | 0x13 | 0x14 | 0x15 | 0x17 | 0x1D | 0x1E | 0xC0 => true,
        // WriteRegister: the LoRa sync word only.
        0x0D => args.len() == 4 && args[..2] == [0x07, 0x40],
        _ => false,
    }
}

fn cc1101(head: u8, args: &[u8]) -> bool {
    let (read, burst, address) = (head & 0x80 != 0, head & 0x40 != 0, head & 0x3F);
    match address {
        // Strobes, which ignore the read bit. SRES, SCAL, SRX, SIDLE, SFRX
        // and SNOP; not SFSTXON 0x31, STX 0x35 or wake-on-radio. Another
        // command could follow in the same transaction, so nothing may.
        0x30..=0x3D if !burst => {
            args.is_empty() && matches!(address, 0x30 | 0x33 | 0x34 | 0x36 | 0x3A | 0x3D)
        }
        _ if read => burst || args.len() == 1,
        // Settings one at a time. What follows a packet must not be a
        // transmission, and no pin may start one.
        0x00..=0x2E if !burst && args.len() == 1 => match address {
            0x17 => matches!(args[0] >> 2 & 3, 0 | 3),
            0x18 => args[0] & 0x02 == 0,
            _ => true,
        },
        // The transmit buffer, the power table and burst writes.
        _ => false,
    }
}

fn nrf24(head: u8, args: &[u8]) -> bool {
    match head {
        // Read a register or a payload, empty the buffers, no operation.
        0x00..=0x1F | 0x61 | 0xE1 | 0xE2 | 0xFF => true,
        0x20..=0x3F => {
            let one = |ok: fn(u8) -> bool| args.len() == 1 && ok(args[0]);
            match head & 0x1F {
                // CONFIG: powered down, or a receiver.
                0x00 => one(|v| v & 0x02 == 0 || v & 0x01 == 1),
                // Acknowledging a packet would be a transmission.
                0x01 | 0x04 | 0x1C | 0x1D => one(|v| v == 0),
                // RF_SETUP: no continuous carrier, no forced lock.
                0x06 => one(|v| v & 0x90 == 0),
                0x02 | 0x03 | 0x05 | 0x07 | 0x0A | 0x11 => true,
                _ => false,
            }
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_that_can_transmit_gets_through() {
        let refused: [(Radio, &[u8]); 26] = [
            (Radio::Lora, &[]),
            (Radio::Lora, &[0x83, 0, 0, 0]),
            (Radio::Lora, &[0xD1]),
            (Radio::Lora, &[0xD2]),
            (Radio::Lora, &[0xC5]),
            (Radio::Lora, &[0x88, 0, 0, 0, 0x10, 0, 0, 0]),
            (Radio::Lora, &[0x95, 4, 7, 0, 1]),
            (Radio::Lora, &[0x8E, 22, 4]),
            (Radio::Lora, &[0x0E, 0, 1]),
            (Radio::Lora, &[0x9D, 1]),
            (Radio::Lora, &[0x0D, 0x08, 0xE7, 0x38, 0]),
            (Radio::Cc1101, &[0x35]),
            (Radio::Cc1101, &[0xB5]),
            (Radio::Cc1101, &[0x31]),
            (Radio::Cc1101, &[0x38]),
            (Radio::Cc1101, &[0x36, 0x35]),
            (Radio::Cc1101, &[0x02, 0x01, 0x35]),
            (Radio::Cc1101, &[0x80, 0, 0x35]),
            (Radio::Cc1101, &[0x17, 0x08]),
            (Radio::Cc1101, &[0x57, 0x08]),
            (Radio::Cc1101, &[0x18, 0x1A]),
            (Radio::Cc1101, &[0x7F, 1, 2]),
            (Radio::Nrf24, &[0x20, 0x0E]),
            (Radio::Nrf24, &[0x21, 0x01]),
            (Radio::Nrf24, &[0x26, 0x90]),
            (Radio::Nrf24, &[0xA8, 1]),
        ];
        for (radio, bytes) in refused {
            assert!(!listens_only(radio, bytes), "{radio:?} {bytes:02X?}");
        }
        for op in [0xA0, 0xB0, 0xE3, 0x50, 0x30] {
            assert!(!listens_only(Radio::Nrf24, &[op, 0]), "{op:02X}");
        }
    }

    #[cfg(feature = "transmit")]
    #[test]
    fn a_permit_covers_its_own_power_and_nothing_endless() {
        assert_eq!(Permit::new(Radio::Lora, 868_800, 0, 1, 5, false), None);
        assert!(Permit::new(Radio::Lora, 868_800, 0, 1, 5, true).is_some());
        let police = Permit::new(Radio::Cc1101, 390_000, 0, 1, 5, true);
        assert_eq!(police, None, "not even confirmed");
        assert_eq!(Permit::new(Radio::Lora, 868_100, 6, 1, 5, true), None);
        assert_eq!(Permit::new(Radio::Nrf24, 2_476_000, 0, 1, 33, true), None);
        let p = |r, khz| Permit::new(r, khz, 0, 1, 5, false).unwrap();
        let lora = p(Radio::Lora, 868_100);
        assert_eq!(lora.level.dbm, 2);
        assert!(sends(&lora, &[0x8E, 10, 4]) && !sends(&lora, &[0x8E, 22, 4]));
        for bad in [
            &[0x83, 0, 0, 0][..],
            &[0x83, 0xFF, 0xFF, 0xFF],
            &[0x95, 4, 7, 0, 1],
            &[0xD1],
            &[0xD2],
            &[0xC5],
        ] {
            assert!(!sends(&lora, bad) && !listens_only(Radio::Lora, bad));
        }
        let cc = p(Radio::Cc1101, 433_920);
        assert!(sends(&cc, &[0x3E, 0x34]) && !sends(&cc, &[0x3E, 0xC0]));
        assert!(!sends(&cc, &[0x31]) && !sends(&cc, &[0x35, 0]));
        let nrf = p(Radio::Nrf24, 2_476_000);
        assert!(sends(&nrf, &[0x26, 0x20]) && !sends(&nrf, &[0x26, 0x26]));
        assert!(!sends(&nrf, &[0x26, 0x90]) && !sends(&nrf, &[0x3D, 1]));
    }
}
