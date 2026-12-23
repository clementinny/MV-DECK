//! SX1262 on the Waveshare Core1262-HF: listens for LoRa packets and
//! measures signal strength. Its TCXO is fed from DIO3 at 1.8 V.
#[cfg(feature = "transmit")]
use super::Permit;
use super::{Chip, Fault, Guard, Heard, Input, Lines, Output, Presence};
use mv_deck_protocol::radio::{Radio, DAMAGED, LORA, PACKET_DATA};
#[cfg(feature = "transmit")]
use mv_deck_protocol::transmit::SEND_MAX;

const R: Radio = Radio::Lora;
const SYNC: [u8; 2] = [0x07, 0x40];
/// Reset value of the sync word, which serves as the chip's identity.
const RESET_SYNC: [u8; 2] = [0x14, 0x24];
/// RxDone, HeaderErr and CrcErr.
const EVENTS: [u8; 2] = [0x00, 0x62];
/// Settling time of the TCXO, 5 ms in steps of 15.625 µs.
const TCXO_DELAY: u16 = 320;

#[derive(Default)]
pub struct Sx1262 {
    sync: [u8; 2],
}

impl Sx1262 {
    fn ask<L: Lines>(&self, g: &mut Guard<L>, buf: &mut [u8]) -> Result<(), Fault> {
        self.ready(g)?;
        g.transfer(R, buf)?;
        // BUSY rises within 600 ns of the end of a command.
        g.wait_us(1);
        Ok(())
    }

    #[cfg(feature = "transmit")]
    fn permitted<L: Lines>(
        &self,
        g: &mut Guard<L>,
        p: &Permit,
        buf: &mut [u8],
    ) -> Result<(), Fault> {
        self.ready(g)?;
        g.send(p, buf)?;
        g.wait_us(1);
        Ok(())
    }

    fn ready<L: Lines>(&self, g: &mut Guard<L>) -> Result<(), Fault> {
        // Longest wait: every calibration after the TCXO has settled.
        for _ in 0..400 {
            if !g.get(Input::LoraBusy) {
                return Ok(());
            }
            g.wait_us(50);
        }
        Err(Fault::Busy)
    }

    /// Modulation and frequency, for either direction. `longest` is the
    /// length of the packet when sending.
    fn prepare<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        khz: i32,
        preset: i32,
        longest: u8,
    ) -> Result<(), Fault> {
        let p = LORA[preset as usize];
        self.sync = p.sync.to_be_bytes();
        let bandwidth = if p.bandwidth_khz == 250 { 5 } else { 4 };
        // Symbols of 16.38 ms and longer.
        let slow = u8::from((1u32 << p.spreading) / u32::from(p.bandwidth_khz) >= 16);
        self.ask(g, &mut [0x80, 1])?;
        self.ask(g, &mut [0x8A, 1])?;
        // Image rejection for the 863 or the 902 MHz band.
        let (a, b) = if khz < 902_000 {
            (0xD7, 0xDB)
        } else {
            (0xE1, 0xE9)
        };
        self.ask(g, &mut [0x98, a, b])?;
        self.tune(g, khz)?;
        self.ask(g, &mut [0x8F, 0, 0])?;
        self.ask(g, &mut [0x8B, p.spreading, bandwidth, 1, slow])?;
        // Header, checksum, normal polarity.
        self.ask(g, &mut [0x8C, 0, 8, 0, longest, 1, 0])?;
        self.ask(g, &mut [0x0D, SYNC[0], SYNC[1], self.sync[0], self.sync[1]])
    }

    fn sync<L: Lines>(&self, g: &mut Guard<L>) -> Result<[u8; 2], Fault> {
        let mut b = [0x1D, SYNC[0], SYNC[1], 0, 0, 0];
        self.ask(g, &mut b)?;
        Ok([b[4], b[5]])
    }

    fn tune<L: Lines>(&self, g: &mut Guard<L>, khz: i32) -> Result<(), Fault> {
        // Steps of 32 MHz / 2^25.
        let f = ((khz as u64) << 25) / 32_000;
        let f = (f as u32).to_be_bytes();
        self.ask(g, &mut [0x86, f[0], f[1], f[2], f[3]])
    }

    /// Receive until told otherwise.
    fn receive<L: Lines>(&self, g: &mut Guard<L>) -> Result<(), Fault> {
        self.ask(g, &mut [0x82, 0xFF, 0xFF, 0xFF])
    }
}

impl Chip for Sx1262 {
    const RADIO: Radio = R;

    fn find<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Presence, Fault> {
        g.set(Output::LoraReceive, false);
        #[cfg(feature = "transmit")]
        g.set(Output::LoraTransmit, false);
        g.set(Output::LoraReset, false);
        g.wait_us(200);
        g.set(Output::LoraReset, true);
        g.wait_us(200);
        if self.sync(g)? != RESET_SYNC {
            return Ok(Presence::Absent);
        }
        let d = TCXO_DELAY.to_be_bytes();
        self.ask(g, &mut [0x97, 0x02, 0, d[0], d[1]])?;
        // The clock error left by the start without a TCXO.
        self.ask(g, &mut [0x07, 0, 0])?;
        self.ask(g, &mut [0x89, 0x7F])?;
        self.ask(g, &mut [0x80, 1])?;
        let mut e = [0x17, 0, 0, 0];
        self.ask(g, &mut e)?;
        Ok(if e[2] & 1 == 0 && e[3] == 0 {
            Presence::Ready
        } else {
            Presence::Faulty
        })
    }

    fn start<L: Lines>(&mut self, g: &mut Guard<L>, khz: i32, preset: i32) -> Result<(), Fault> {
        // Packets of up to 255 bytes.
        self.prepare(g, khz, preset, 0xFF)?;
        let [hi, lo] = EVENTS;
        self.ask(g, &mut [0x08, hi, lo, hi, lo, 0, 0, 0, 0])?;
        self.ask(g, &mut [0x02, 0xFF, 0xFF])?;
        g.set(Output::LoraReceive, true);
        self.receive(g)
    }

    fn stop<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<(), Fault> {
        g.set(Output::LoraReceive, false);
        #[cfg(feature = "transmit")]
        g.set(Output::LoraTransmit, false);
        self.ask(g, &mut [0x80, 0])
    }

    #[cfg(feature = "transmit")]
    fn send<L: Lines>(&mut self, g: &mut Guard<L>, p: &Permit, data: &[u8]) -> Result<(), Fault> {
        g.set(Output::LoraReceive, false);
        self.prepare(g, p.khz, p.preset, data.len() as u8)?;
        let (duty, size) = if p.level.strong() { (4, 7) } else { (2, 2) };
        self.permitted(g, p, &mut [0x95, duty, size, 0, 1])?;
        // Chapter 15.2: keep full power into an antenna that does not match.
        let mut m = [0x1D, 0x08, 0xD8, 0, 0];
        self.ask(g, &mut m)?;
        self.permitted(g, p, &mut [0x0D, 0x08, 0xD8, m[4] | 0x1E])?;
        // Rising within 200 µs.
        self.permitted(g, p, &mut [0x8E, p.level.code, 4])?;
        // Bit 2 of TxModulation is set for every bandwidth but 500 kHz.
        let mut m = [0x1D, 0x08, 0x89, 0, 0];
        self.ask(g, &mut m)?;
        self.permitted(g, p, &mut [0x0D, 0x08, 0x89, m[4] | 0x04])?;
        let mut b = [0u8; SEND_MAX + 2];
        b[0] = 0x0E;
        b[2..data.len() + 2].copy_from_slice(data);
        self.permitted(g, p, &mut b[..data.len() + 2])?;
        // TxDone and the time limit.
        self.ask(g, &mut [0x08, 0x02, 0x01, 0x02, 0x01, 0, 0, 0, 0])?;
        self.ask(g, &mut [0x02, 0xFF, 0xFF])?;
        g.set(Output::LoraTransmit, true);
        // The chip itself stops after this, in steps of 15.625 µs.
        let limit = (p.airtime_us / 4 * 5 + 10_000) / 1_000 * 64;
        let t = limit.to_be_bytes();
        self.permitted(g, p, &mut [0x83, t[1], t[2], t[3]])
    }

    #[cfg(feature = "transmit")]
    fn sent<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Option<bool>, Fault> {
        if !g.get(Input::LoraEvent) {
            return Ok(None);
        }
        let mut e = [0x12, 0, 0, 0];
        self.ask(g, &mut e)?;
        self.ask(g, &mut [0x02, e[2], e[3]])?;
        g.set(Output::LoraTransmit, false);
        Ok(Some(e[3] & 0x01 != 0))
    }

    fn take<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        data: &mut [u8; PACKET_DATA],
    ) -> Result<Option<Heard>, Fault> {
        if !g.get(Input::LoraEvent) {
            return Ok(None);
        }
        let mut e = [0x12, 0, 0, 0];
        self.ask(g, &mut e)?;
        self.ask(g, &mut [0x02, e[2], e[3]])?;
        if e[3] & 0x02 == 0 {
            // Only a damaged header: there is no packet.
            return Ok(None);
        }
        let mut place = [0x13, 0, 0, 0];
        self.ask(g, &mut place)?;
        let mut level = [0x14, 0, 0, 0, 0];
        self.ask(g, &mut level)?;
        let n = usize::from(place[2]).min(PACKET_DATA);
        let mut b = [0u8; PACKET_DATA + 3];
        (b[0], b[1]) = (0x1E, place[3]);
        self.ask(g, &mut b[..n + 3])?;
        data[..n].copy_from_slice(&b[3..n + 3]);
        Ok(Some(Heard {
            flags: if e[3] & 0x40 != 0 { DAMAGED } else { 0 },
            rssi: -i16::from(level[2]),
            snr: level[3] as i8,
            length: place[2],
        }))
    }

    fn hop<L: Lines>(&mut self, g: &mut Guard<L>, khz: i32) -> Result<u32, Fault> {
        self.ask(g, &mut [0x80, 1])?;
        self.tune(g, khz)?;
        self.receive(g)?;
        Ok(1_500)
    }

    fn level<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Option<i8>, Fault> {
        let mut b = [0x15, 0, 0];
        self.ask(g, &mut b)?;
        Ok(Some(-((b[2] / 2) as i8)))
    }

    fn healthy<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<bool, Fault> {
        let mut s = [0xC0, 0];
        self.ask(g, &mut s)?;
        // Still a receiver, and still set as it was.
        Ok(s[1] >> 4 & 7 == 5 && self.sync(g)? == self.sync)
    }
}
