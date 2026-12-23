//! Sending one packet at a time, by hand.
//!
//! A radio sends only while it is armed. One radio is armed at a time, and
//! it is disarmed after a second without a host, after five minutes without
//! a packet, and at every start. Outside the licence-free limits it also
//! needs a confirmation, which any new setting withdraws.
use super::{Chip, Fault, Guard, Lines, Permit, Presence, Unit};
use mv_deck_protocol::field::{radio as f, radio_rule};
use mv_deck_protocol::radio::{Packet, NO_RSSI, NO_SNR, PACKET_DATA, SENT};
use mv_deck_protocol::transmit::{
    longest, power_cdbm, rule, Air, SEND_MAX, TRANSMIT_POWER_PERCENT,
};
use mv_deck_protocol::{status, Message};

const HOST_US: u64 = 1_000_000;
const IDLE_US: u64 = 300_000_000;
/// The remaining time on the air is reported this often while armed.
const REPORT_US: u64 = 1_000_000;
const _: () = assert!(SEND_MAX <= PACKET_DATA);

struct Sending {
    permit: Permit,
    data: [u8; SEND_MAX],
    length: usize,
    /// It cannot be finished before this.
    look_at: u64,
    give_up_at: u64,
}

pub struct Sender {
    armed: bool,
    /// Also outside the licence-free limits, with the settings of now.
    confirmed: bool,
    percent: i32,
    sent: u32,
    /// `None` until the clock is known.
    air: Option<Air>,
    used_at: u64,
    host_at: u64,
    report_at: u64,
    now: Option<Sending>,
}

impl Sender {
    pub fn new() -> Self {
        Self {
            armed: false,
            confirmed: false,
            percent: TRANSMIT_POWER_PERCENT as i32,
            sent: 0,
            air: None,
            used_at: 0,
            host_at: 0,
            report_at: 0,
            now: None,
        }
    }

    pub fn disarm(&mut self) {
        (self.armed, self.confirmed) = (false, false);
        self.now = None;
    }
}

impl<C: Chip> Unit<C> {
    fn power(&self) -> Option<i32> {
        power_cdbm(C::RADIO, self.khz, self.preset, self.sender.percent)
    }

    fn rule(&self) -> i32 {
        rule(C::RADIO, self.khz, self.preset, self.sender.percent)
    }

    pub(super) fn send_fields(&self, now: u64) -> [(u8, i32, bool); 6] {
        let s = &self.sender;
        let left = s.air.map_or(Air::FULL_US, |a| a.left_us(now));
        [
            (f::SENT, i32::try_from(s.sent).unwrap_or(i32::MAX), false),
            (f::AIR_LEFT, (left / 1_000) as i32, false),
            (f::POWER, self.power().unwrap_or(i32::MIN), false),
            (f::POWER_PERCENT, s.percent, true),
            (f::RULE, self.rule(), false),
            (f::ARMED, i32::from(s.armed) + i32::from(s.confirmed), true),
        ]
    }

    /// Handle a SET that concerns sending. `None` leaves it to the rest.
    pub(super) fn set_sending<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        field: u8,
        v: i32,
        now: u64,
    ) -> Option<u8> {
        match (field, v) {
            (f::ARMED, 0) => {
                self.disarm(g, now);
                Some(status::OK)
            }
            (f::ARMED, 1) if self.presence != Presence::Ready => Some(status::BUSY),
            (f::ARMED, 1 | 2) if self.rule() == radio_rule::NEVER => Some(status::INVALID),
            (f::ARMED, 1) => {
                let s = &mut self.sender;
                (s.armed, s.confirmed) = (true, false);
                (s.used_at, s.host_at) = (now, now);
                s.report_at = now + REPORT_US;
                Some(status::OK)
            }
            (f::ARMED, 2) if !self.sender.armed => Some(status::UNSAFE),
            (f::ARMED, 2) => {
                self.sender.confirmed = true;
                Some(status::OK)
            }
            (f::ARMED, _) => Some(status::INVALID),
            // Nothing is changed under a packet that is on the air.
            _ if self.sender.now.is_some() => Some(status::BUSY),
            (f::POWER_PERCENT, 1..=100) => {
                self.sender.confirmed = false;
                self.sender.percent = v;
                Some(status::OK)
            }
            (f::POWER_PERCENT, _) => Some(status::INVALID),
            (f::FREQUENCY | f::PRESET, _) => {
                self.sender.confirmed = false;
                None
            }
            _ => None,
        }
    }

    pub(super) fn disarm<L: Lines>(&mut self, g: &mut Guard<L>, now: u64) {
        let busy = self.sender.now.is_some();
        self.sender.disarm();
        if busy {
            self.resume(g, now);
        }
    }

    /// Stop sending and do again what the mode says.
    fn resume<L: Lines>(&mut self, g: &mut Guard<L>, now: u64) {
        let stopped = self.chip.stop(g);
        if stopped.and_then(|()| self.apply(g, now)).is_err() {
            self.gone(g);
        }
    }

    pub(super) fn send_packet<L: Lines>(&mut self, g: &mut Guard<L>, data: &[u8], now: u64) -> u8 {
        let s = &mut self.sender;
        if !s.armed {
            return status::UNSAFE;
        }
        if s.now.is_some() {
            return status::BUSY;
        }
        if data.is_empty() || data.len() > longest(C::RADIO) {
            return status::INVALID;
        }
        let (percent, sure) = (s.percent, s.confirmed);
        let n = data.len();
        let Some(p) = Permit::new(C::RADIO, self.khz, self.preset, percent, n, sure) else {
            return match self.rule() {
                radio_rule::NEVER => status::INVALID,
                _ => status::UNSAFE,
            };
        };
        let s = &mut self.sender;
        let air = s.air.get_or_insert_with(|| Air::new(now));
        if !air.spend(p.airtime_us, now) {
            return status::BUSY;
        }
        s.used_at = now;
        let mut copy = [0; SEND_MAX];
        copy[..data.len()].copy_from_slice(data);
        if self.chip.send(g, &p, data).is_err() {
            self.gone(g);
            return status::BUSY;
        }
        let us = u64::from(p.airtime_us);
        self.sender.now = Some(Sending {
            permit: p,
            data: copy,
            length: data.len(),
            look_at: now + us,
            // Starting blocks for a few milliseconds.
            give_up_at: now + us / 2 * 3 + 50_000,
        });
        status::OK
    }

    /// `Some` while sending has the radio, or when the host should be told.
    pub(super) fn step_sending<L: Lines>(
        &mut self,
        g: &mut Guard<L>,
        now: u64,
        tell: &mut dyn FnMut(Message<'_>),
    ) -> Option<bool> {
        let s = &mut self.sender;
        if !s.armed {
            return None;
        }
        if now.saturating_sub(s.host_at) > HOST_US || now.saturating_sub(s.used_at) > IDLE_US {
            self.disarm(g, now);
            return Some(true);
        }
        let Some(out) = &s.now else {
            let due = now >= s.report_at;
            if due {
                s.report_at = now + REPORT_US;
            }
            return due.then_some(true);
        };
        if now < out.look_at {
            return Some(false);
        }
        let done: Result<Option<bool>, Fault> = self.chip.sent(g);
        if done == Ok(None) && now < out.give_up_at {
            return Some(false);
        }
        if done == Ok(Some(true)) {
            s.sent += 1;
            tell(Message::Packet {
                packet: Packet {
                    radio: C::RADIO,
                    flags: SENT,
                    khz: out.permit.khz as u32,
                    rssi: NO_RSSI,
                    snr: NO_SNR,
                    length: out.length as u8,
                    data: &out.data[..out.length],
                },
            });
            s.now = None;
            self.resume(g, now);
        } else {
            // It did not say that it finished, so it is not trusted further.
            self.disarm(g, now);
        }
        Some(true)
    }
}

impl<L: Lines> super::Radios<L> {
    /// A frame arrived from the host.
    pub fn host_seen(&mut self, now: u64) {
        self.lora.sender.host_at = now;
        self.cc1101.sender.host_at = now;
        self.nrf24.sender.host_at = now;
    }

    /// Send one packet. Returns the ACK status.
    pub fn send(&mut self, radio: mv_deck_protocol::radio::Radio, data: &[u8], now: u64) -> u8 {
        use mv_deck_protocol::radio::Radio;
        let g = &mut self.guard;
        match radio {
            Radio::Lora => self.lora.send_packet(g, data, now),
            Radio::Cc1101 => self.cc1101.send_packet(g, data, now),
            Radio::Nrf24 => self.nrf24.send_packet(g, data, now),
        }
    }
}
