//! How the simulated controller takes a new program: like the ESP32's
//! firmware, but into memory, and with an invented result.
use crate::protocol::field::update as f;
use crate::protocol::status;
use crate::protocol::update::{crc32, sensor_program, state, version, IDLE_US, TRIAL_US};

const SPACE: i32 = 0x1F_0000;

#[derive(Clone, Debug, Default)]
pub struct Taker {
    status: i32,
    place: i32,
    length: usize,
    crc: u32,
    data: Vec<u8>,
    /// When the present step ends by itself.
    until_us: u64,
    /// The version that runs next.
    pub next: Option<[u8; 3]>,
    /// The version to go back to while the present one is on trial.
    pub previous: Option<[u8; 3]>,
}

impl Taker {
    pub fn fields(&self) -> Vec<(u8, i32, bool)> {
        vec![
            (f::STATUS, self.status, false),
            (f::RECEIVED, self.data.len() as i32, false),
            (f::PLACE, self.place, false),
            (f::SPACE, SPACE, false),
        ]
    }

    pub fn begin(&mut self, args: &[u8], quiet: bool, now: u64) -> u8 {
        let Some((length, crc)) = args.split_first_chunk::<4>() else {
            return status::INVALID;
        };
        let Ok(crc) = <[u8; 4]>::try_from(crc) else {
            return status::INVALID;
        };
        let length = u32::from_le_bytes(*length);
        match self.status {
            state::TRIAL | state::RESTARTING => return status::BUSY,
            _ if length == 0 => self.status = state::IDLE,
            _ if length > SPACE as u32 => return status::INVALID,
            _ if !quiet => return status::UNSAFE,
            _ => {
                self.status = state::RECEIVING;
                self.length = length as usize;
                self.crc = u32::from_le_bytes(crc);
                self.until_us = now + IDLE_US;
            }
        }
        self.data.clear();
        status::OK
    }

    pub fn data(&mut self, args: &[u8], now: u64) -> u8 {
        let Some((at, part)) = args.split_first_chunk::<4>() else {
            return status::INVALID;
        };
        let at = u32::from_le_bytes(*at) as usize;
        let end = at.saturating_add(part.len());
        if self.status != state::RECEIVING || end > self.length || at > self.data.len() {
            return status::INVALID;
        }
        self.until_us = now + IDLE_US;
        if end > self.data.len() {
            self.data.truncate(at);
            self.data.extend(part);
        }
        status::OK
    }

    pub fn end(&mut self, now: u64) -> u8 {
        if self.status == state::CHECKING {
            return status::OK;
        }
        if self.status != state::RECEIVING || self.data.len() != self.length {
            return status::INVALID;
        }
        self.status = state::CHECKING;
        self.until_us = now + 300_000;
        status::OK
    }

    pub fn confirm(&mut self) -> u8 {
        if self.status == state::TRIAL {
            self.status = state::IDLE;
            self.previous = None;
        }
        status::OK
    }

    /// True when something changed. A version in `next` asks for a restart.
    pub fn step(&mut self, now: u64) -> bool {
        if self.status == state::IDLE || now < self.until_us {
            return false;
        }
        match self.status {
            state::CHECKING => {
                let named = self.data.first_chunk().is_some_and(sensor_program);
                if named && crc32(0, &self.data) == self.crc {
                    let text = String::from_utf8_lossy(&self.data[48..80]).into_owned();
                    self.next = Some(version(&text));
                    self.status = state::RESTARTING;
                    self.until_us = u64::MAX;
                } else {
                    self.status = state::IDLE;
                }
            }
            state::TRIAL => self.next = self.previous,
            _ => self.status = state::IDLE,
        }
        self.data.clear();
        true
    }

    /// The controller starts again. `fails` lets the new program crash.
    /// Returns the version that runs now.
    pub fn started(&mut self, running: [u8; 3], fails: bool) -> [u8; 3] {
        let next = self.next.take();
        let was = self.status;
        self.status = state::IDLE;
        self.data.clear();
        match (was, next, self.previous.take()) {
            (state::RESTARTING, Some(_), _) if fails => running,
            (state::RESTARTING, Some(new), _) => {
                self.status = state::TRIAL;
                self.until_us = TRIAL_US;
                self.previous = Some(running);
                self.place = 1 - self.place;
                new
            }
            // Restarted before it was confirmed.
            (state::TRIAL, _, Some(old)) => {
                self.place = 1 - self.place;
                old
            }
            _ => running,
        }
    }
}
