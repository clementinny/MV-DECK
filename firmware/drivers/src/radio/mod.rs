//! The three SPI radios: packets at one frequency, or signal levels over a
//! band. Every command goes through [`guard`]. Only the `transmit` feature
//! adds sending.
//!
//! One step does one small thing, so the main loop is never held up. Only
//! starting a radio blocks, for up to 20 ms.
mod cc1101;
mod guard;
mod nrf24;
mod sx1262;

#[cfg(feature = "transmit")]
mod send;

#[cfg(feature = "transmit")]
pub use guard::Permit;
pub use guard::{Fault, Guard, Input, Lines, Output};
use mv_deck_protocol::field::{radio as f, radio_mode as mode};
use mv_deck_protocol::radio::{
    Levels, Measure, Packet, Radio, DAMAGED, LEVELS_MAX, NO_RSSI, NO_SNR, PACKET_DATA,
};
use mv_deck_protocol::{status, Message};

/// A radio is looked for this often while it is absent.
const FIND_US: u64 = 5_000_000;
const CHECK_US: u64 = 1_000_000;
/// The level at the listening frequency is sent this often.
const LEVEL_US: u64 = 200_000;
/// Passes over the band that make one busy percentage.
const PASSES: u8 = 20;
/// Most points of any scan.
const POINTS: usize = 126;
/// Points per message: a scan of the nRF24L01+ takes two.
const PART: usize = 63;
const _: () = assert!(PART * 2 == POINTS && 71 <= LEVELS_MAX);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presence {
    Absent,
    /// It answers, but its own checks fail.
    Faulty,
    Ready,
}

/// What the radio says about a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Heard {
    flags: u8,
    rssi: i16,
    snr: i8,
    /// 0 with [`Heard::LOST`].
    length: u8,
}

impl Heard {
    /// Something arrived that could not be read.
    const LOST: Self = Self {
        flags: DAMAGED,
        rssi: NO_RSSI,
        snr: NO_SNR,
        length: 0,
    };
}

trait Chip {
    const RADIO: Radio;
    fn find<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Presence, Fault>;
    /// Set everything and listen.
    fn start<L: Lines>(&mut self, g: &mut Guard<L>, khz: i32, preset: i32) -> Result<(), Fault>;
    fn stop<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<(), Fault>;
    /// A packet, if one waits.
    fn take<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        data: &mut [u8; PACKET_DATA],
    ) -> Result<Option<Heard>, Fault>;
    /// Listen at another frequency. Returns the time until the level is
    /// valid, µs.
    fn hop<L: Lines>(&mut self, g: &mut Guard<L>, khz: i32) -> Result<u32, Fault>;
    fn level<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Option<i8>, Fault>;
    /// Does it still answer, with its settings intact?
    fn healthy<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<bool, Fault>;
    /// Set everything and start sending.
    #[cfg(feature = "transmit")]
    fn send<L: Lines>(&mut self, g: &mut Guard<L>, p: &Permit, data: &[u8]) -> Result<(), Fault>;
    /// Has the packet left? `Some(false)` when it failed.
    #[cfg(feature = "transmit")]
    fn sent<L: Lines>(&mut self, g: &mut Guard<L>) -> Result<Option<bool>, Fault>;
}

/// Fields each radio reports.
pub const FIELDS: usize = if cfg!(feature = "transmit") { 16 } else { 10 };

struct Scan {
    values: [u8; POINTS],
    at: usize,
    pass: u8,
}

/// One radio with its settings.
struct Unit<C> {
    chip: C,
    presence: Presence,
    mode: i32,
    khz: i32,
    preset: i32,
    lost: u32,
    find_at: u64,
    check_at: u64,
    level_at: u64,
    scan: Scan,
    #[cfg(feature = "transmit")]
    sender: send::Sender,
}

impl<C: Chip> Unit<C> {
    fn new(chip: C, khz: i32) -> Self {
        Self {
            chip,
            presence: Presence::Absent,
            mode: mode::OFF,
            khz,
            preset: 0,
            lost: 0,
            find_at: 0,
            check_at: 0,
            level_at: 0,
            scan: Scan {
                values: [0; POINTS],
                at: 0,
                pass: 0,
            },
            #[cfg(feature = "transmit")]
            sender: send::Sender::new(),
        }
    }

    #[cfg_attr(not(feature = "transmit"), allow(unused_variables))]
    fn fields(&self, now: u64) -> [(u8, i32, bool); FIELDS] {
        let (lo, hi, step) = C::RADIO.range();
        let ready = self.presence == Presence::Ready;
        let mut all = [(0, 0, false); FIELDS];
        all[..10].copy_from_slice(&[
            (f::FREQUENCY_MIN, lo, false),
            (f::FREQUENCY_MAX, hi, false),
            (f::FREQUENCY_STEP, step, false),
            (f::PRESETS, (1 << C::RADIO.presets().len()) - 1, false),
            (f::MODES, if ready { 0b111 } else { 0b001 }, false),
            (f::FREQUENCY, self.khz, true),
            (f::PRESET, self.preset, true),
            (f::LOST, i32::try_from(self.lost).unwrap_or(i32::MAX), false),
            (f::PRESENT, self.presence as i32, false),
            (f::MODE, self.mode, true),
        ]);
        #[cfg(feature = "transmit")]
        all[10..].copy_from_slice(&self.send_fields(now));
        all
    }

    fn set<L: Lines>(&mut self, g: &mut Guard<L>, field: u8, v: i32, now: u64) -> u8 {
        #[cfg(feature = "transmit")]
        if let Some(st) = self.set_sending(g, field, v, now) {
            return st;
        }
        match field {
            f::MODE if (mode::OFF..=mode::SCAN).contains(&v) => {
                if v != mode::OFF && self.presence != Presence::Ready {
                    return status::BUSY;
                }
                self.mode = v;
            }
            f::FREQUENCY if C::RADIO.tunes(v) => self.khz = v,
            f::PRESET if (0..C::RADIO.presets().len() as i32).contains(&v) => self.preset = v,
            f::MODE | f::FREQUENCY | f::PRESET => return status::INVALID,
            _ => return status::UNSUPPORTED,
        }
        self.lost = 0;
        match self.apply(g, now) {
            Ok(()) => status::OK,
            Err(_) => {
                self.gone(g);
                status::BUSY
            }
        }
    }

    fn apply<L: Lines>(&mut self, g: &mut Guard<L>, now: u64) -> Result<(), Fault> {
        if self.presence != Presence::Ready {
            return Ok(());
        }
        if self.mode == mode::OFF {
            return self.chip.stop(g);
        }
        self.check_at = now + CHECK_US;
        self.level_at = now + LEVEL_US;
        self.chip.start(g, self.khz, self.preset)?;
        if self.mode == mode::SCAN {
            self.scan = Scan {
                values: [0; POINTS],
                at: 0,
                pass: 0,
            };
            self.point(g, now)?;
        }
        Ok(())
    }

    fn gone<L: Lines>(&mut self, g: &mut Guard<L>) {
        self.presence = Presence::Absent;
        self.mode = mode::OFF;
        // Lines that would let it send, even if it no longer answers.
        #[cfg(feature = "transmit")]
        {
            self.sender.disarm();
            match C::RADIO {
                Radio::Lora => g.set(Output::LoraTransmit, false),
                Radio::Nrf24 => g.set(Output::Nrf24Enable, false),
                Radio::Cc1101 => {}
            }
        }
        let _ = g;
    }

    /// Move to the scan's current point.
    fn point<L: Lines>(&mut self, g: &mut Guard<L>, now: u64) -> Result<(), Fault> {
        let (first, step, _) = C::RADIO.scan(self.khz);
        let wait = self.chip.hop(g, first + self.scan.at as i32 * step)?;
        self.level_at = now + u64::from(wait);
        Ok(())
    }

    /// Do what is due. True when the host should get every field again.
    fn step<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        now: u64,
        send: &mut dyn FnMut(Message<'_>),
    ) -> bool {
        if self.presence != Presence::Ready {
            if now < self.find_at {
                return false;
            }
            self.find_at = now + FIND_US;
            let before = self.presence;
            self.presence = self.chip.find(g).unwrap_or(Presence::Absent);
            if self.presence == Presence::Ready && self.chip.stop(g).is_err() {
                self.presence = Presence::Absent;
            }
            return self.presence != before;
        }
        #[cfg(feature = "transmit")]
        if let Some(changed) = self.step_sending(g, now, send) {
            return changed;
        }
        let lost = self.lost;
        let working = match self.mode {
            mode::LISTEN => self.listen(g, now, send),
            mode::SCAN => self.sweep(g, now, send),
            _ => return false,
        };
        if working != Ok(true) {
            self.gone(g);
            self.find_at = now;
            return true;
        }
        self.lost != lost
    }

    fn healthy<L: Lines>(&mut self, g: &mut Guard<L>, now: u64) -> Result<bool, Fault> {
        if now < self.check_at {
            return Ok(true);
        }
        self.check_at = now + CHECK_US;
        self.chip.healthy(g)
    }

    fn listen<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        now: u64,
        send: &mut dyn FnMut(Message<'_>),
    ) -> Result<bool, Fault> {
        let mut data = [0u8; PACKET_DATA];
        match self.chip.take(g, &mut data)? {
            None => {}
            Some(Heard::LOST) => self.lost += 1,
            Some(h) => send(Message::Packet {
                packet: Packet {
                    radio: C::RADIO,
                    flags: h.flags,
                    khz: self.khz as u32,
                    rssi: h.rssi,
                    snr: h.snr,
                    length: h.length,
                    data: &data[..usize::from(h.length).min(PACKET_DATA)],
                },
            }),
        }
        // The nRF24L01+ holds its level until the next packet: no use here.
        if C::RADIO != Radio::Nrf24 && now >= self.level_at {
            self.level_at = now + LEVEL_US;
            if let Some(v) = self.chip.level(g)? {
                send(Message::Levels {
                    levels: Levels {
                        radio: C::RADIO,
                        measure: Measure::Dbm,
                        first_khz: self.khz as u32,
                        step_khz: 0,
                        values: &[v as u8],
                    },
                });
            }
        }
        self.healthy(g, now)
    }

    fn sweep<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        now: u64,
        send: &mut dyn FnMut(Message<'_>),
    ) -> Result<bool, Fault> {
        if now < self.level_at {
            return Ok(true);
        }
        let (first, step, n) = C::RADIO.scan(self.khz);
        let level = self.chip.level(g)?.unwrap_or(0) as u8;
        let s = &mut self.scan;
        let busy = C::RADIO == Radio::Nrf24;
        s.values[s.at] = if busy { s.values[s.at] + level } else { level };
        s.at += 1;
        if s.at == n {
            s.at = 0;
            s.pass += 1;
            if !busy || s.pass == PASSES {
                s.pass = 0;
                if busy {
                    s.values.iter_mut().for_each(|v| *v *= 100 / PASSES);
                }
                let size = if busy { PART } else { n };
                for (k, values) in s.values[..n].chunks(size).enumerate() {
                    send(Message::Levels {
                        levels: Levels {
                            radio: C::RADIO,
                            measure: if busy { Measure::Busy } else { Measure::Dbm },
                            first_khz: (first + (k * size) as i32 * step) as u32,
                            step_khz: step as u16,
                            values,
                        },
                    });
                }
                s.values = [0; POINTS];
            }
        }
        self.point(g, now)?;
        self.healthy(g, now)
    }
}

/// All three behind one guard.
pub struct Radios<L> {
    guard: Guard<L>,
    lora: Unit<sx1262::Sx1262>,
    cc1101: Unit<cc1101::Cc1101>,
    nrf24: Unit<nrf24::Nrf24>,
    /// Whose turn it is.
    turn: usize,
}

/// Call `$e` with `$u` bound to the unit of `$radio`.
macro_rules! with {
    ($self:ident, $radio:expr, |$u:ident| $e:expr) => {
        match $radio {
            Radio::Lora => {
                let $u = &mut $self.lora;
                $e
            }
            Radio::Cc1101 => {
                let $u = &mut $self.cc1101;
                $e
            }
            Radio::Nrf24 => {
                let $u = &mut $self.nrf24;
                $e
            }
        }
    };
}

impl<L: Lines> Radios<L> {
    pub fn new(lines: L) -> Self {
        Self {
            guard: Guard::new(lines),
            lora: Unit::new(Default::default(), 868_100),
            cc1101: Unit::new(Default::default(), 433_920),
            nrf24: Unit::new(Default::default(), 2_476_000),
            turn: 0,
        }
    }

    /// The wires, for the other device on the same bus.
    pub fn lines(&mut self) -> &mut L {
        self.guard.lines()
    }

    pub fn fields(&mut self, radio: Radio, now: u64) -> [(u8, i32, bool); FIELDS] {
        with!(self, radio, |u| u.fields(now))
    }

    pub fn set(&mut self, radio: Radio, field: u8, value: i32, now: u64) -> u8 {
        #[cfg(feature = "transmit")]
        if (field, value) == (f::ARMED, 1) {
            for other in Radio::ALL.into_iter().filter(|r| *r != radio) {
                with!(self, other, |u| u.disarm(&mut self.guard, now));
            }
        }
        with!(self, radio, |u| u.set(&mut self.guard, field, value, now))
    }

    /// Serve one radio. Returns the one whose fields changed.
    pub fn step(&mut self, now: u64, send: &mut dyn FnMut(Message<'_>)) -> Option<Radio> {
        let radio = Radio::ALL[self.turn];
        self.turn = (self.turn + 1) % Radio::ALL.len();
        with!(self, radio, |u| u.step(&mut self.guard, now, send)).then_some(radio)
    }
}

#[cfg(test)]
mod tests;
