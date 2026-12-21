//! Session state for one controller link: epochs, sequence gaps, clock
//! alignment and link health. Pure logic; the caller supplies host time.
use crate::protocol::{Device, Frame, FrameError, Message};

/// No frame for this long means the link is stale.
pub const STALE_AFTER_US: u64 = 1_500_000;

/// Counters shown to the user. They only increase within a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkStats {
    pub frames: u64,
    /// Frames rejected by CRC.
    pub crc_errors: u64,
    /// Malformed COBS, oversize, short, bad length or version.
    pub framing_errors: u64,
    /// Frames missing according to the sender's sequence numbers.
    pub lost_frames: u64,
    /// Duplicate or out-of-order frames, discarded.
    pub out_of_order: u64,
    /// Frames the device reports it could not queue.
    pub device_dropped: u32,
    /// Data frames received before any HELLO, discarded.
    pub unsynced: u64,
    /// Epochs started (each HELLO with a new boot id, or a clock reset).
    pub epochs: u64,
    pub unknown_types: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Epoch {
    pub device: Device,
    pub boot_id: u32,
    pub tick_hz: u32,
    pub firmware: [u8; 3],
    pub hw_rev: u8,
    /// HELLO capability bits.
    pub capabilities: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// Nothing received since the session started.
    Waiting,
    Live,
    /// Frames stopped arriving.
    Stale,
}

/// A data item with its times. `device_us` is the sender's clock extended
/// past wraps; `aligned_us` is that instant on the host clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Timed {
    pub device_us: u64,
    pub host_rx_us: u64,
    pub aligned_us: u64,
    pub message: Message,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A new epoch: the device booted or its clock reset.
    Epoch(Epoch),
    Data(Timed),
    /// The clock went backwards without a HELLO. Data is held until one.
    ClockReset,
}

struct Active {
    epoch: Epoch,
    last_seq: u16,
    last_ticks: u32,
    wraps: u64,
    /// min(host_rx − device) seen in this epoch, the least-delayed frame.
    offset_us: Option<i128>,
    /// Largest delay above the offset seen in this epoch.
    spread_us: u64,
}

#[derive(Default)]
pub struct Session {
    active: Option<Active>,
    pub stats: LinkStats,
    last_rx_us: Option<u64>,
}

impl Session {
    pub fn error(&mut self, e: FrameError) {
        match e {
            FrameError::Crc => self.stats.crc_errors += 1,
            _ => self.stats.framing_errors += 1,
        }
    }

    pub fn epoch(&self) -> Option<&Epoch> {
        self.active.as_ref().map(|a| &a.epoch)
    }

    /// Upper bound on alignment error from transport delay variation, in µs.
    pub fn alignment_spread_us(&self) -> Option<u64> {
        self.active
            .as_ref()
            .and_then(|a| a.offset_us.map(|_| a.spread_us))
    }

    pub fn state(&self, now_us: u64) -> LinkState {
        match self.last_rx_us {
            None => LinkState::Waiting,
            Some(t) if now_us.saturating_sub(t) > STALE_AFTER_US => LinkState::Stale,
            Some(_) => LinkState::Live,
        }
    }

    pub fn last_rx_us(&self) -> Option<u64> {
        self.last_rx_us
    }

    /// Process one decoded frame received at host monotonic time `host_us`.
    pub fn frame(&mut self, f: Frame, host_us: u64, mut emit: impl FnMut(Event)) {
        self.stats.frames += 1;
        self.last_rx_us = Some(host_us);
        if let Message::Hello {
            device,
            hw_rev,
            firmware,
            boot_id,
            tick_hz,
            capabilities,
        } = f.message
        {
            let same = self
                .active
                .as_ref()
                .is_some_and(|a| a.epoch.boot_id == boot_id && a.epoch.device == device);
            if !same && tick_hz > 0 {
                let epoch = Epoch {
                    device,
                    boot_id,
                    tick_hz,
                    firmware,
                    hw_rev,
                    capabilities,
                };
                self.active = Some(Active {
                    epoch,
                    last_seq: f.seq,
                    last_ticks: f.ticks,
                    wraps: 0,
                    offset_us: None,
                    spread_us: 0,
                });
                self.stats.epochs += 1;
                emit(Event::Epoch(epoch));
                self.align(f.ticks, host_us);
                return;
            }
        }
        let Some(a) = self.active.as_mut() else {
            self.stats.unsynced += 1;
            return;
        };
        // Sequence: forward gaps are losses; anything else is stale.
        let delta = f.seq.wrapping_sub(a.last_seq);
        if delta == 0 || delta >= 0x8000 {
            if !matches!(f.message, Message::Hello { .. }) {
                self.stats.out_of_order += 1;
                return;
            }
        } else {
            self.stats.lost_frames += u64::from(delta - 1);
        }
        a.last_seq = f.seq;
        // Clock: a wrap only from the top quarter to the bottom quarter.
        if f.ticks < a.last_ticks {
            if a.last_ticks >= 0xC000_0000 && f.ticks < 0x4000_0000 {
                a.wraps += 1;
            } else {
                self.active = None;
                emit(Event::ClockReset);
                return;
            }
        }
        a.last_ticks = f.ticks;
        if let Message::Heartbeat { dropped, .. } = f.message {
            self.stats.device_dropped = dropped;
        }
        if let Message::Unknown { .. } = f.message {
            self.stats.unknown_types += 1;
        }
        let device_us = self.align(f.ticks, host_us);
        let a = self.active.as_ref().expect("active epoch");
        let aligned = (i128::from(device_us) + a.offset_us.unwrap_or(0)).max(0) as u64;
        emit(Event::Data(Timed {
            device_us,
            host_rx_us: host_us,
            aligned_us: aligned,
            message: f.message,
        }));
    }

    /// Extend ticks to µs and update the offset estimate. Returns device µs.
    fn align(&mut self, ticks: u32, host_us: u64) -> u64 {
        let a = self.active.as_mut().expect("active epoch");
        let total = (a.wraps << 32) | u64::from(ticks);
        let device_us = (u128::from(total) * 1_000_000 / u128::from(a.epoch.tick_hz)) as u64;
        let sample = i128::from(host_us) - i128::from(device_us);
        let old = a.offset_us.unwrap_or(sample);
        let offset = old.min(sample);
        // Earlier frames now sit further above the lower envelope.
        a.spread_us = (a.spread_us + (old - offset) as u64).max((sample - offset) as u64);
        a.offset_us = Some(offset);
        device_us
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Calibration, Quality, Unit};

    fn hello(seq: u16, ticks: u32, boot_id: u32) -> Frame {
        Frame {
            seq,
            ticks,
            message: Message::Hello {
                device: Device::Simulator,
                hw_rev: 3,
                firmware: [0, 1, 0],
                boot_id,
                tick_hz: 1_000_000,
                capabilities: 0,
            },
        }
    }

    fn sample(seq: u16, ticks: u32) -> Frame {
        Frame {
            seq,
            ticks,
            message: Message::Sample {
                channel: 0,
                unit: Unit::Microvolt,
                quality: Quality::Valid,
                calibration: Calibration::Synthetic,
                value: 3_300_000,
            },
        }
    }

    fn run(s: &mut Session, f: Frame, host: u64) -> Vec<Event> {
        let mut v = Vec::new();
        s.frame(f, host, |e| v.push(e));
        v
    }

    #[test]
    fn data_before_hello_is_discarded() {
        let mut s = Session::default();
        assert!(run(&mut s, sample(5, 10), 100).is_empty());
        assert_eq!(s.stats.unsynced, 1);
        assert_eq!(s.state(100), LinkState::Live);
    }

    #[test]
    fn counts_sequence_gaps_and_wraps() {
        let mut s = Session::default();
        run(&mut s, hello(0xFFFD, 0, 1), 1_000);
        run(&mut s, sample(0xFFFE, 100), 1_100);
        run(&mut s, sample(2, 300), 1_300); // 0xFFFF, 0, 1 lost
        assert_eq!(s.stats.lost_frames, 3);
        assert!(
            run(&mut s, sample(2, 300), 1_300).is_empty(),
            "duplicate dropped"
        );
        assert!(
            run(&mut s, sample(1, 200), 1_300).is_empty(),
            "old frame dropped"
        );
        assert_eq!(s.stats.out_of_order, 2);
    }

    #[test]
    fn aligns_device_time_to_least_delayed_frame() {
        let mut s = Session::default();
        run(&mut s, hello(0, 0, 1), 10_000 + 400); // 400 µs transport delay
        let ev = run(&mut s, sample(1, 100_000), 110_000 + 150); // 150 µs delay
        let Event::Data(t) = &ev[0] else { panic!() };
        assert_eq!(t.device_us, 100_000);
        assert_eq!(t.host_rx_us, 110_150);
        // Offset settles on the smaller delay: 10 000 + 150.
        assert_eq!(t.aligned_us, 110_150);
        assert_eq!(s.alignment_spread_us(), Some(250));
    }

    #[test]
    fn tick_wrap_extends_time() {
        let mut s = Session::default();
        run(&mut s, hello(0, 0xFFFF_FF00, 1), 0);
        let ev = run(&mut s, sample(1, 0x100), 1);
        let Event::Data(t) = &ev[0] else { panic!() };
        assert_eq!(t.device_us, (1u64 << 32) + 0x100);
    }

    #[test]
    fn reboot_starts_new_epoch_and_clock_reset_without_hello_holds_data() {
        let mut s = Session::default();
        run(&mut s, hello(0, 0, 1), 0);
        run(&mut s, sample(1, 5_000_000), 5_000_000);
        // Clock jumps back without a HELLO: not a wrap.
        assert_eq!(
            run(&mut s, sample(2, 1_000), 5_100_000),
            vec![Event::ClockReset]
        );
        assert!(s.epoch().is_none());
        assert!(run(&mut s, sample(3, 2_000), 5_200_000).is_empty());
        assert_eq!(s.stats.unsynced, 1);
        // The device's HELLO after reboot opens a new epoch.
        let ev = run(&mut s, hello(0, 0, 2), 5_300_000);
        assert!(matches!(ev[0], Event::Epoch(Epoch { boot_id: 2, .. })));
        assert_eq!(s.stats.epochs, 2);
        // A repeated HELLO from the same boot does not.
        run(&mut s, hello(1, 10, 2), 5_300_010);
        assert_eq!(s.stats.epochs, 2);
    }

    #[test]
    fn stale_after_silence_and_counts_errors() {
        let mut s = Session::default();
        assert_eq!(s.state(0), LinkState::Waiting);
        run(&mut s, hello(0, 0, 1), 1_000);
        assert_eq!(s.state(1_000 + STALE_AFTER_US), LinkState::Live);
        assert_eq!(s.state(1_001 + STALE_AFTER_US), LinkState::Stale);
        s.error(FrameError::Crc);
        s.error(FrameError::Cobs);
        assert_eq!((s.stats.crc_errors, s.stats.framing_errors), (1, 1));
    }
}
