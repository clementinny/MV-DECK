//! nRF24L01+: packets of 32 bytes sent to the deck's own address, and which
//! channels are busy. It never acknowledges, because that is a transmission,
//! so the user's nodes have to send without waiting for one.
#[cfg(feature = "transmit")]
use super::Permit;
use super::{Chip, Fault, Guard, Heard, Lines, Output, Presence};
use mv_deck_protocol::radio::{Radio, NO_RSSI, NO_SNR, NRF24_ADDRESS, NRF24_LENGTH, PACKET_DATA};

const R: Radio = Radio::Nrf24;
const WRITE: u8 = 0x20;
const CONFIG: u8 = 0x00;
const CHANNEL: u8 = 0x05;
const FLUSH: u8 = 0xE2;
const BASE_KHZ: i32 = 2_400_000;

#[derive(Default)]
pub struct Nrf24 {
    channel: u8,
}

fn write<L: Lines>(g: &mut Guard<L>, register: u8, v: u8) -> Result<(), Fault> {
    g.transfer(R, &mut [WRITE | register, v])
}

fn read<L: Lines>(g: &mut Guard<L>, register: u8) -> Result<u8, Fault> {
    let mut b = [register, 0];
    g.transfer(R, &mut b)?;
    Ok(b[1])
}

fn channel(khz: i32) -> u8 {
    ((khz - BASE_KHZ) / 1_000) as u8
}

const RATES: [u8; 3] = [0x00, 0x08, 0x20];

/// The deck's address after a command. The last byte on the air is written
/// first.
fn address(command: u8) -> [u8; 6] {
    let mut a = [command; 6];
    for (to, from) in a[1..].iter_mut().zip(NRF24_ADDRESS.iter().rev()) {
        *to = *from;
    }
    a
}

impl Chip for Nrf24 {
    const RADIO: Radio = R;

    fn find<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Presence, Fault> {
        g.set(Output::Nrf24Enable, false);
        // It has no identity: two registers must keep what is written.
        write(g, CONFIG, 0x08)?;
        write(g, CHANNEL, 0x2A)?;
        let kept = read(g, CHANNEL)? == 0x2A && read(g, CONFIG)? == 0x08;
        Ok(if kept {
            Presence::Ready
        } else {
            Presence::Absent
        })
    }

    fn start<L: Lines>(&mut self, g: &mut Guard<L>, khz: i32, preset: i32) -> Result<(), Fault> {
        g.set(Output::Nrf24Enable, false);
        self.channel = channel(khz);
        for (register, v) in [
            // No acknowledgement, no repeats, one address of five bytes.
            (0x01, 0),
            (0x04, 0),
            (0x02, 1),
            (0x03, 3),
            (0x11, NRF24_LENGTH),
            (0x1C, 0),
            (0x1D, 0),
            (0x06, RATES[preset as usize]),
            (CHANNEL, self.channel),
            (0x07, 0x70),
            // Two checksum bytes, powered, receiver.
            (CONFIG, 0x0F),
        ] {
            write(g, register, v)?;
        }
        g.transfer(R, &mut address(WRITE | 0x0A))?;
        g.transfer(R, &mut [FLUSH])?;
        // The crystal needs up to 4.5 ms on some modules.
        g.wait_us(4_500);
        g.set(Output::Nrf24Enable, true);
        Ok(())
    }

    fn stop<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<(), Fault> {
        g.set(Output::Nrf24Enable, false);
        write(g, CONFIG, 0x08)
    }

    #[cfg(feature = "transmit")]
    fn send<L: Lines>(&mut self, g: &mut Guard<L>, p: &Permit, data: &[u8]) -> Result<(), Fault> {
        g.set(Output::Nrf24Enable, false);
        self.channel = channel(p.khz);
        // No acknowledgement, no repeats, addresses of five bytes.
        for (register, v) in [(0x01, 0), (0x04, 0), (0x03, 3), (0x1C, 0), (0x1D, 0)] {
            write(g, register, v)?;
        }
        write(g, CHANNEL, self.channel)?;
        write(g, 0x07, 0x70)?;
        let setup = RATES[p.preset as usize] | p.level.code << 1;
        g.send(p, &mut [WRITE | 0x06, setup])?;
        g.send(p, &mut address(WRITE | 0x10))?;
        g.transfer(R, &mut [0xE1])?;
        g.send(p, &mut [WRITE | CONFIG, 0x0E])?;
        let mut b = [0u8; NRF24_LENGTH as usize + 1];
        b[0] = 0xA0;
        b[1..=data.len()].copy_from_slice(data);
        g.send(p, &mut b)?;
        // As when listening starts.
        g.wait_us(4_500);
        // One pulse sends one packet.
        g.set(Output::Nrf24Enable, true);
        g.wait_us(15);
        g.set(Output::Nrf24Enable, false);
        Ok(())
    }

    #[cfg(feature = "transmit")]
    fn sent<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Option<bool>, Fault> {
        let done = read(g, 0x07)? & 0x20 != 0;
        if done {
            write(g, 0x07, 0x20)?;
            write(g, CONFIG, 0x08)?;
        }
        Ok(done.then_some(true))
    }

    fn take<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        data: &mut [u8; PACKET_DATA],
    ) -> Result<Option<Heard>, Fault> {
        // FIFO_STATUS: not empty. The transmit buffer always is, so a line
        // stuck low is not taken for a packet of zeros.
        if read(g, 0x17)? & 0x11 != 0x10 {
            return Ok(None);
        }
        const N: usize = NRF24_LENGTH as usize;
        let mut b = [0u8; N + 1];
        b[0] = 0x61;
        g.transfer(R, &mut b)?;
        write(g, 0x07, 0x40)?;
        data[..N].copy_from_slice(&b[1..]);
        Ok(Some(Heard {
            flags: 0,
            rssi: NO_RSSI,
            snr: NO_SNR,
            length: NRF24_LENGTH,
        }))
    }

    fn hop<L: Lines>(&mut self, g: &mut Guard<L>, khz: i32) -> Result<u32, Fault> {
        g.set(Output::Nrf24Enable, false);
        self.channel = channel(khz);
        write(g, CHANNEL, self.channel)?;
        g.transfer(R, &mut [FLUSH])?;
        g.set(Output::Nrf24Enable, true);
        // 130 µs to start and 40 µs for the gain control.
        Ok(200)
    }

    /// 1 when the signal is above −64 dBm, else 0.
    fn level<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Option<i8>, Fault> {
        Ok(Some((read(g, 0x09)? & 1) as i8))
    }

    fn healthy<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<bool, Fault> {
        Ok(read(g, CHANNEL)? == self.channel && read(g, CONFIG)? == 0x0F)
    }
}
