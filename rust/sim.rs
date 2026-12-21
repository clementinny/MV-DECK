//! A deterministic simulated controller that speaks the real wire format.
//!
//! Every value it produces is synthetic and marked with
//! [`Calibration::Synthetic`]. It exists so the host software, the protocol
//! and the user interface can be exercised before hardware is available.
use crate::protocol::{Calibration, Device, Frame, Message, Quality, Unit};

pub const SAMPLE_PERIOD_US: u64 = 100_000;
pub const HEARTBEAT_PERIOD_US: u64 = 500_000;
pub const HELLO_PERIOD_US: u64 = 5_000_000;
/// A brownout episode starts every this many microseconds.
pub const EPISODE_PERIOD_US: u64 = 12_000_000;
/// Supply channel and current channel numbers.
pub const CH_SUPPLY: u8 = 0;
pub const CH_CURRENT: u8 = 1;
/// Reports are missed while the supply is below this, in mV.
pub const BROWNOUT_MV: i64 = 2_950;

/// Transport faults applied to the next frames the device emits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    /// Flip one bit in each of the next N frames.
    pub corrupt: u32,
    /// Do not send the next N frames; their sequence numbers are used.
    pub drop: u32,
}

pub struct SimDevice {
    boot_id: u32,
    seq: u16,
    /// Device time since boot.
    now_us: u64,
    next_sample_us: u64,
    next_heartbeat_us: u64,
    next_hello_us: u64,
    rng: u64,
    pub faults: Faults,
    /// Frames emitted, including dropped ones.
    pub emitted: u64,
}

impl SimDevice {
    pub fn new(seed: u64) -> Self {
        let mut d = Self {
            boot_id: 0,
            seq: 0,
            now_us: 0,
            next_sample_us: SAMPLE_PERIOD_US,
            next_heartbeat_us: HEARTBEAT_PERIOD_US,
            next_hello_us: 0,
            rng: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            faults: Faults::default(),
            emitted: 0,
        };
        d.boot_id = d.random() as u32;
        d
    }

    fn random(&mut self) -> u64 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform noise in −amp..=amp.
    fn noise(&mut self, amp: i64) -> i64 {
        (self.random() % (2 * amp as u64 + 1)) as i64 - amp
    }

    pub fn boot_id(&self) -> u32 {
        self.boot_id
    }

    pub fn now_us(&self) -> u64 {
        self.now_us
    }

    /// Restart: new boot id, clock and sequence from zero, HELLO first.
    pub fn reboot(&mut self) {
        self.boot_id = self.random() as u32;
        self.seq = 0;
        self.now_us = 0;
        self.next_sample_us = SAMPLE_PERIOD_US;
        self.next_heartbeat_us = HEARTBEAT_PERIOD_US;
        self.next_hello_us = 0;
    }

    /// Noise-free supply (mV) and load current (mA) at device time `t_us`.
    pub fn model(t_us: u64) -> (i64, i64) {
        let phase = t_us % EPISODE_PERIOD_US;
        let start = EPISODE_PERIOD_US / 2;
        let mut ma = 180;
        let mut mv = 3_300;
        if (start..start + 300_000).contains(&phase) {
            ma = 450; // a load burst draws current first
        }
        // The supply sags after the burst begins: a 500 ms triangle.
        let sag_start = start + 100_000;
        if (sag_start..sag_start + 500_000).contains(&phase) {
            let x = (phase - sag_start) as i64;
            let depth = 480 - (x - 250_000).abs() * 480 / 250_000;
            mv -= depth;
        }
        mv -= (ma - 180) * 400 / 1000; // 0.4 Ω source resistance
        (mv, ma)
    }

    fn frame(&mut self, message: Message, out: &mut Vec<u8>) {
        let f = Frame {
            seq: self.seq,
            ticks: self.now_us as u32,
            message,
        };
        self.seq = self.seq.wrapping_add(1);
        self.emitted += 1;
        if self.faults.drop > 0 {
            self.faults.drop -= 1;
            return;
        }
        let mut bytes = f.encode();
        if self.faults.corrupt > 0 && bytes.len() > 3 {
            self.faults.corrupt -= 1;
            let i = 1 + (self.random() as usize) % (bytes.len() - 2);
            // Flip a bit but keep the byte non-zero so framing survives.
            let flipped = bytes[i] ^ 0x04;
            bytes[i] = if flipped == 0 {
                bytes[i] ^ 0x08
            } else {
                flipped
            };
        }
        out.extend(bytes);
    }

    /// Run the device until `until_us` of device time, appending wire bytes.
    pub fn advance(&mut self, until_us: u64, out: &mut Vec<u8>) {
        loop {
            let next = self
                .next_sample_us
                .min(self.next_heartbeat_us)
                .min(self.next_hello_us);
            if next > until_us {
                self.now_us = until_us;
                return;
            }
            self.now_us = next;
            if next == self.next_hello_us {
                self.next_hello_us += HELLO_PERIOD_US;
                let boot_id = self.boot_id;
                self.frame(
                    Message::Hello {
                        device: Device::Simulator,
                        hw_rev: 3,
                        firmware: [0, 1, 0],
                        boot_id,
                        tick_hz: 1_000_000,
                        capabilities: 0b11,
                    },
                    out,
                );
            }
            if next == self.next_sample_us {
                self.next_sample_us += SAMPLE_PERIOD_US;
                let (mv, ma) = Self::model(next);
                let mv = mv + self.noise(8);
                let ma = ma + self.noise(3);
                for (channel, unit, value) in [
                    (CH_SUPPLY, Unit::Microvolt, mv * 1000),
                    (CH_CURRENT, Unit::Microamp, ma * 1000),
                ] {
                    self.frame(
                        Message::Sample {
                            channel,
                            unit,
                            quality: Quality::Valid,
                            calibration: Calibration::Synthetic,
                            value: value as i32,
                        },
                        out,
                    );
                }
                let node_seq = (next / SAMPLE_PERIOD_US) as u16;
                self.frame(
                    Message::Report {
                        link: 0,
                        received: mv >= BROWNOUT_MV,
                        node_seq: Some(node_seq),
                    },
                    out,
                );
            }
            if next == self.next_heartbeat_us {
                self.next_heartbeat_us += HEARTBEAT_PERIOD_US;
                self.frame(
                    Message::Heartbeat {
                        flags: 0,
                        dropped: 0,
                    },
                    out,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::{Event, Session};
    use crate::protocol::Deframer;

    fn drive(
        dev: &mut SimDevice,
        until: u64,
        s: &mut Session,
        d: &mut Deframer,
        ev: &mut Vec<Event>,
    ) {
        let mut bytes = Vec::new();
        dev.advance(until, &mut bytes);
        // Odd chunking, as a serial port would deliver.
        for chunk in bytes.chunks(7) {
            d.push(chunk, |r| match r {
                Ok(f) => s.frame(f, until, |e| ev.push(e)),
                Err(e) => s.error(e),
            });
        }
    }

    #[test]
    fn model_shows_burst_then_dip_then_recovery() {
        let start = EPISODE_PERIOD_US / 2;
        assert_eq!(SimDevice::model(0), (3_300, 180));
        let (mv, ma) = SimDevice::model(start);
        assert_eq!(ma, 450);
        assert!(mv < 3_300);
        let (low, _) = SimDevice::model(start + 350_000);
        assert!(low < BROWNOUT_MV, "{low}");
        assert_eq!(SimDevice::model(start + 700_000), (3_300, 180));
    }

    #[test]
    fn clean_stream_has_no_errors_and_misses_follow_the_dip() {
        let mut dev = SimDevice::new(7);
        let (mut s, mut d, mut ev) = (Session::default(), Deframer::default(), Vec::new());
        drive(&mut dev, 13_000_000, &mut s, &mut d, &mut ev);
        assert_eq!(
            s.stats.crc_errors + s.stats.framing_errors + s.stats.lost_frames,
            0
        );
        assert_eq!(s.stats.frames, dev.emitted);
        let misses: Vec<u64> = ev
            .iter()
            .filter_map(|e| match e {
                Event::Data(t) => match t.message {
                    Message::Report {
                        received: false, ..
                    } => Some(t.device_us),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert!(!misses.is_empty());
        let first = misses[0];
        assert!((6_100_000..6_600_000).contains(&first), "{first}");
    }

    #[test]
    fn faults_show_up_in_the_right_counters() {
        let mut dev = SimDevice::new(1);
        let (mut s, mut d, mut ev) = (Session::default(), Deframer::default(), Vec::new());
        drive(&mut dev, 1_000_000, &mut s, &mut d, &mut ev);
        dev.faults = Faults {
            corrupt: 3,
            drop: 0,
        };
        drive(&mut dev, 2_000_000, &mut s, &mut d, &mut ev);
        assert_eq!(s.stats.crc_errors + s.stats.framing_errors, 3);
        // Corrupted frames are gone, so the next good frame shows a gap.
        assert_eq!(s.stats.lost_frames, 3);
        dev.faults = Faults {
            corrupt: 0,
            drop: 5,
        };
        drive(&mut dev, 3_000_000, &mut s, &mut d, &mut ev);
        assert_eq!(s.stats.lost_frames, 8);
        assert_eq!(s.stats.frames + 8, dev.emitted);
    }

    #[test]
    fn every_corrupted_frame_is_rejected() {
        for seed in 0..200 {
            let mut dev = SimDevice::new(seed);
            let (mut s, mut d, mut ev) = (Session::default(), Deframer::default(), Vec::new());
            drive(&mut dev, 300_000, &mut s, &mut d, &mut ev);
            dev.faults.corrupt = 5;
            drive(&mut dev, 900_000, &mut s, &mut d, &mut ev);
            assert_eq!(
                s.stats.crc_errors + s.stats.framing_errors,
                5,
                "seed {seed}"
            );
        }
    }

    #[test]
    fn reboot_opens_a_new_epoch() {
        let mut dev = SimDevice::new(3);
        let (mut s, mut d, mut ev) = (Session::default(), Deframer::default(), Vec::new());
        drive(&mut dev, 1_000_000, &mut s, &mut d, &mut ev);
        let first = dev.boot_id();
        dev.reboot();
        assert_ne!(dev.boot_id(), first);
        drive(&mut dev, 500_000, &mut s, &mut d, &mut ev);
        assert_eq!(s.stats.epochs, 2);
        assert_eq!(s.epoch().unwrap().boot_id, dev.boot_id());
        assert_eq!(s.stats.out_of_order, 0);
    }

    #[test]
    fn deterministic_for_a_seed() {
        let run = |seed| {
            let mut dev = SimDevice::new(seed);
            let mut b = Vec::new();
            dev.advance(2_000_000, &mut b);
            b
        };
        assert_eq!(run(42), run(42));
        assert_ne!(run(42), run(43));
    }
}
