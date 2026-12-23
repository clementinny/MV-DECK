//! The CAN listener on IO39. The controller runs in listen-only mode and
//! its output is connected to no pin, so it cannot disturb a bus; the
//! transceiver's Rs pull-up keeps its transmitter off as well.
//!
//! The driver's interrupt collects up to 32 frames while the main loop is
//! busy. What does not fit is counted as lost, never hidden.
use core::future::Future;
use core::pin::pin;
use core::task::{Context, Poll, Waker};
use esp_hal::gpio::{interconnect::PeripheralInput, NoPin};
use esp_hal::twai::{BaudRate, EspTwaiFrame, Id, TimingConfig, Twai, TwaiConfiguration, TwaiMode};
use esp_hal::Async;
use mv_deck_drivers::can::{timing, Listener};
use mv_deck_protocol::can::{Batch, CanFrame};

/// Longest time a frame waits for others to share its message.
const HOLD_US: u64 = 10_000;

enum Port {
    Off(TwaiConfiguration<'static, Async>),
    On(Twai<'static, Async>),
}

pub struct CanBus {
    /// `None` only while it changes between the two.
    port: Option<Port>,
    pub settings: Listener,
    batch: Batch,
    /// When the first frame of the batch was taken.
    since: u64,
}

fn convert(f: &EspTwaiFrame) -> Option<CanFrame> {
    let (id, extended) = match f.identifier() {
        Id::Standard(id) => (u32::from(id.as_raw()), false),
        Id::Extended(id) => (id.as_raw(), true),
    };
    if f.is_remote_request() {
        CanFrame::remote(id, extended, f.data_length_code().min(8) as u8)
    } else {
        CanFrame::new(id, extended, f.data())
    }
}

/// The next frame the interrupt has collected.
fn take(bus: &mut Twai<'static, Async>) -> Option<EspTwaiFrame> {
    let mut cx = Context::from_waker(Waker::noop());
    // An overrun arrives as an error between frames; the driver counts it.
    for _ in 0..4 {
        match pin!(bus.receive_async()).poll(&mut cx) {
            Poll::Ready(Ok(f)) => return Some(f),
            Poll::Ready(Err(_)) => {}
            Poll::Pending => return None,
        }
    }
    None
}

impl CanBus {
    pub fn new(
        can: esp_hal::peripherals::TWAI0<'static>,
        rx: impl PeripheralInput<'static>,
    ) -> Self {
        let config = TwaiConfiguration::new(can, rx, NoPin, BaudRate::B500K, TwaiMode::ListenOnly);
        Self {
            port: Some(Port::Off(config.into_async())),
            settings: Listener::default(),
            batch: Batch::default(),
            since: 0,
        }
    }

    /// Start, stop or retune as the settings say.
    pub fn apply(&mut self) {
        let mut config = match self.port.take() {
            Some(Port::Off(c)) => c,
            Some(Port::On(t)) => t.stop(),
            None => return,
        };
        self.batch = Batch::default();
        self.port = Some(match timing(self.settings.rate) {
            Some(t) if self.settings.listen => {
                config.set_baud_rate(BaudRate::Custom(TimingConfig {
                    baud_rate_prescaler: t.prescaler,
                    sync_jump_width: t.jump,
                    tseg_1: t.before,
                    tseg_2: t.after,
                    triple_sample: false,
                }));
                let mut bus = config.start();
                // Frames left from the previous bit rate.
                for _ in 0..32 {
                    if take(&mut bus).is_none() {
                        break;
                    }
                }
                Port::On(bus)
            }
            _ => Port::Off(config),
        });
    }

    /// Collect waiting frames. Returns a batch that is due.
    pub fn poll(&mut self, now: u64) -> Option<Batch> {
        let Some(Port::On(bus)) = &mut self.port else {
            return None;
        };
        while !self.batch.full() {
            let Some(f) = take(bus) else { break };
            if self.batch.is_empty() {
                self.since = now;
            }
            if let Some(f) = convert(&f) {
                self.batch.push(&f);
            }
        }
        let due = self.batch.full() || now.saturating_sub(self.since) >= HOLD_US;
        (due && !self.batch.is_empty()).then(|| core::mem::take(&mut self.batch))
    }

    /// Read the counters. True when they changed.
    pub fn count(&mut self) -> bool {
        let Some(Port::On(bus)) = &self.port else {
            return false;
        };
        let c = bus.error_counts();
        let lost = c.overrun.saturating_add(c.queue_full);
        let errors = [c.bit, c.form, c.stuff, c.acknowledge, c.other]
            .into_iter()
            .fold(0u32, u32::saturating_add);
        self.settings.count(lost, errors)
    }
}
