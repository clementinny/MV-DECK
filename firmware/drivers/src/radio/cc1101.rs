//! CC1101 with a 26 MHz crystal, the usual value on modules: 2-GFSK packets
//! with a length byte and checksum, sync word 0xD391, no whitening. The
//! settings are those of TI's SmartRF Studio for 38.4 kBaud.
#[cfg(feature = "transmit")]
use super::Permit;
use super::{Chip, Fault, Guard, Heard, Input, Lines, Presence};
use mv_deck_protocol::radio::{Radio, DAMAGED, NO_SNR, PACKET_DATA};

const R: Radio = Radio::Cc1101;
const CRYSTAL_KHZ: u64 = 26_000;
/// Longest packet: with its length and two status bytes it fills the buffer.
const LONGEST: u8 = 61;
/// Typical offset between the RSSI register and dBm, in half dB.
const RSSI_OFFSET: i16 = 148;
/// The frequency drifts with temperature, so it is calibrated this often.
const CALIBRATE_CHECKS: u8 = 60;

const SRES: u8 = 0x30;
const SRX: u8 = 0x34;
const SIDLE: u8 = 0x36;
const SFRX: u8 = 0x3A;
const VERSION: u8 = 0xF1;
/// GDO0 high from the end of a packet until the buffer is empty.
const GDO0: (u8, u8) = (0x02, 0x01);

const SETTINGS: [(u8, u8); 28] = [
    GDO0,
    // The event waits for a whole packet: threshold 64 bytes.
    (0x03, 0x4F),
    (0x04, 0xD3),
    (0x05, 0x91),
    (0x06, LONGEST),
    (0x07, 0x04),
    (0x08, 0x05),
    (0x0B, 0x06),
    (0x0C, 0x00),
    (0x12, 0x13),
    (0x13, 0x22),
    (0x14, 0xF8),
    (0x15, 0x35),
    // Back to listening after a packet.
    (0x17, 0x0C),
    // Calibrate whenever listening starts.
    (0x18, 0x18),
    (0x19, 0x16),
    (0x1A, 0x6C),
    (0x1B, 0x43),
    (0x1C, 0x40),
    (0x1D, 0x91),
    (0x21, 0x56),
    (0x23, 0xE9),
    (0x24, 0x2A),
    (0x25, 0x00),
    (0x26, 0x1F),
    (0x2C, 0x81),
    (0x2D, 0x35),
    (0x2E, 0x09),
];

#[derive(Default)]
pub struct Cc1101 {
    version: u8,
    checks: u8,
}

fn strobe<L: Lines>(g: &mut Guard<L>, s: u8) -> Result<(), Fault> {
    g.transfer(R, &mut [s])
}

fn write<L: Lines>(g: &mut Guard<L>, address: u8, v: u8) -> Result<(), Fault> {
    g.transfer(R, &mut [address, v])
}

fn read<L: Lines>(g: &mut Guard<L>, head: u8) -> Result<u8, Fault> {
    let mut b = [head, 0];
    g.transfer(R, &mut b)?;
    Ok(b[1])
}

fn tune<L: Lines>(g: &mut Guard<L>, khz: i32) -> Result<(), Fault> {
    let w = ((khz as u64) << 16) / CRYSTAL_KHZ;
    write(g, 0x0D, (w >> 16) as u8)?;
    write(g, 0x0E, (w >> 8) as u8)?;
    write(g, 0x0F, w as u8)
}

/// Everything but the direction, in the idle state.
fn prepare<L: Lines>(g: &mut Guard<L>, khz: i32, preset: i32) -> Result<(), Fault> {
    strobe(g, SIDLE)?;
    for (address, v) in SETTINGS {
        write(g, address, v)?;
    }
    // Receiver bandwidth 102 kHz; 38.4 or 4.8 kBaud.
    write(g, 0x10, if preset == 0 { 0xCA } else { 0xC7 })?;
    write(g, 0x11, 0x83)?;
    tune(g, khz)
}

fn restart<L: Lines>(g: &mut Guard<L>) -> Result<(), Fault> {
    strobe(g, SIDLE)?;
    strobe(g, SFRX)?;
    strobe(g, SRX)
}

impl Chip for Cc1101 {
    const RADIO: Radio = R;

    fn find<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Presence, Fault> {
        strobe(g, SRES)?;
        g.wait_us(1_000);
        let part = read(g, 0xF0)?;
        self.version = read(g, VERSION)?;
        // Genuine chips say 0x14 or 0x04; copies have other versions.
        Ok(if part == 0 && !matches!(self.version, 0 | 0xFF) {
            Presence::Ready
        } else {
            Presence::Absent
        })
    }

    fn start<L: Lines>(&mut self, g: &mut Guard<L>, khz: i32, preset: i32) -> Result<(), Fault> {
        prepare(g, khz, preset)?;
        self.checks = 0;
        restart(g)
    }

    fn stop<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<(), Fault> {
        strobe(g, SIDLE)
    }

    #[cfg(feature = "transmit")]
    fn send<L: Lines>(&mut self, g: &mut Guard<L>, p: &Permit, data: &[u8]) -> Result<(), Fault> {
        prepare(g, p.khz, p.preset)?;
        g.send(p, &mut [0x3B])?;
        g.send(p, &mut [0x3E, p.level.code])?;
        let mut b = [0u8; LONGEST as usize + 1];
        (b[0], b[1]) = (0x7F, data.len() as u8);
        b[2..data.len() + 2].copy_from_slice(data);
        g.send(p, &mut b[..data.len() + 2])?;
        // It goes to the idle state after the packet, see register 0x17.
        g.send(p, &mut [0x35])
    }

    #[cfg(feature = "transmit")]
    fn sent<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Option<bool>, Fault> {
        Ok(match read(g, 0xF5)? & 0x1F {
            1 => Some(true),
            // The buffer ran empty.
            0x16 => Some(false),
            _ => None,
        })
    }

    fn take<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        data: &mut [u8; PACKET_DATA],
    ) -> Result<Option<Heard>, Fault> {
        if !g.get(Input::Cc1101Event) {
            return Ok(None);
        }
        // The count may change while it is read, so read it until it stands.
        let mut n = read(g, 0xFB)?;
        for _ in 0..4 {
            let again = read(g, 0xFB)?;
            if again == n {
                break;
            }
            n = again;
        }
        if n == 0 {
            return Ok(None);
        }
        let length = if n & 0x80 == 0 { read(g, 0xBF)? } else { 0 };
        if length == 0 || length > LONGEST || n < length + 3 {
            // Overflow, or bytes that make no packet: start over.
            restart(g)?;
            return Ok(Some(Heard::LOST));
        }
        let end = usize::from(length) + 1;
        let mut b = [0u8; LONGEST as usize + 3];
        b[0] = 0xFF;
        g.transfer(R, &mut b[..end + 2])?;
        data[..end - 1].copy_from_slice(&b[1..end]);
        Ok(Some(Heard {
            flags: if b[end + 1] & 0x80 == 0 { DAMAGED } else { 0 },
            rssi: i16::from(b[end] as i8) - RSSI_OFFSET,
            snr: NO_SNR,
            length,
        }))
    }

    fn hop<L: Lines>(&mut self, g: &mut Guard<L>, khz: i32) -> Result<u32, Fault> {
        strobe(g, SIDLE)?;
        tune(g, khz)?;
        strobe(g, SFRX)?;
        strobe(g, SRX)?;
        // 0.8 ms of calibration, then the gain control settles.
        Ok(2_000)
    }

    fn level<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Option<i8>, Fault> {
        let half = i16::from(read(g, 0xF4)? as i8) - RSSI_OFFSET;
        Ok(Some((half / 2).clamp(-127, 0) as i8))
    }

    fn healthy<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<bool, Fault> {
        if read(g, VERSION)? != self.version || read(g, 0x80 | GDO0.0)? != GDO0.1 {
            return Ok(false);
        }
        self.checks += 1;
        if self.checks >= CALIBRATE_CHECKS && !g.get(Input::Cc1101Event) {
            self.checks = 0;
            restart(g)?;
        }
        Ok(true)
    }
}
