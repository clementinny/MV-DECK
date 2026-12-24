//! Infrared: the HX1838 receiver on GP7 (J145) and the TSAL6200 LED on GP29
//! (J146), each on a state machine of PIO1.
//!
//! The state machine makes the carrier and counts its periods, so a busy
//! processor cannot leave the LED on. Untested on hardware: bench check B29.
use core::cell::{Cell, RefCell};

use embassy_rp::gpio::Pull;
use embassy_rp::peripherals::{PIN_29, PIN_7, PIO1};
use embassy_rp::pio::{
    Common, Config, Direction, FifoJoin, ShiftConfig, ShiftDirection, StateMachine,
};
use embassy_rp::Peri;
use embassy_time::{Duration, Instant, Timer};
use fixed::traits::ToFixed;
use mv_deck_panel_logic::infrared::{sampler, sender, Capture, Outgoing, CYCLES, SAMPLES};
use mv_deck_panel_logic::sound::{Answer, Answers};
use mv_deck_protocol::infrared::{Part, LONGEST};
use mv_deck_protocol::{command, field::infrared as f, status, subsystem};

type Sm<const N: usize> = StateMachine<'static, PIO1, N>;

/// A signal that was heard, on its way to the computer.
struct Heard {
    lengths: [u16; LONGEST],
    n: usize,
    sent: usize,
    number: u8,
}

pub struct Shared {
    listen: Cell<bool>,
    sending: Cell<bool>,
    heard: RefCell<Heard>,
    outgoing: RefCell<Outgoing>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            listen: Cell::new(false),
            sending: Cell::new(false),
            heard: RefCell::new(Heard {
                lengths: [0; LONGEST],
                n: 0,
                sent: 0,
                number: 0,
            }),
            outgoing: RefCell::new(Outgoing::new()),
        }
    }
}

impl Shared {
    fn state(&self, field: u8) -> Answer {
        let (value, writable) = match field {
            f::LISTEN => (self.listen.get(), true),
            _ => (self.sending.get(), false),
        };
        Answer::State(subsystem::INFRARED, field, value.into(), writable)
    }

    /// Answer SET or GET_STATE.
    pub fn request(&self, cmd: u8, args: &[u8], answers: &mut Answers) -> u8 {
        match (cmd, args) {
            (command::GET_STATE, [_]) => {
                answers.push(self.state(f::LISTEN));
                answers.push(self.state(f::SENDING));
                status::OK
            }
            (command::SET, &[_, f::LISTEN, a, b, c, d]) => match i32::from_le_bytes([a, b, c, d]) {
                v @ (0 | 1) => {
                    self.listen.set(v == 1);
                    answers.push(self.state(f::LISTEN));
                    status::OK
                }
                _ => status::INVALID,
            },
            (command::SET, &[_, _, _, _, _, _]) => status::UNSUPPORTED,
            _ => status::INVALID,
        }
    }

    /// One part of a signal to send. Returns the ACK status.
    pub fn part(&self, args: &[u8]) -> u8 {
        self.outgoing.borrow_mut().part(args)
    }

    /// The next part of what was heard, if there is any.
    pub fn next_part<'b>(&self, out: &'b mut [u8; 118]) -> Option<Part<'b>> {
        let h = &mut *self.heard.borrow_mut();
        if h.sent >= h.n {
            return None;
        }
        let part = Part::parse(Part::cut(h.number, &h.lengths[..h.n], h.sent, out))?;
        h.sent += part.lengths().count();
        Some(part)
    }
}

pub struct Receiver {
    sm: Sm<2>,
}

impl Receiver {
    pub fn new(
        common: &mut Common<'static, PIO1>,
        mut sm: Sm<2>,
        pin: Peri<'static, PIN_7>,
    ) -> Self {
        let mut pin = common.make_pio_pin(pin);
        // Without a receiver the line rests, as in the dark.
        pin.set_pull(Pull::Up);
        let program = common.load_program(&sampler());
        let mut config = Config::default();
        config.use_program(&program, &[]);
        config.set_in_pins(&[&pin]);
        config.clock_divider = (embassy_rp::clocks::clk_sys_freq() / SAMPLES).to_fixed();
        config.shift_in = ShiftConfig {
            threshold: 32,
            direction: ShiftDirection::Left,
            auto_fill: true,
        };
        config.fifo_join = FifoJoin::RxOnly;
        sm.set_config(&config);
        sm.set_pin_dirs(Direction::In, &[&pin]);
        Self { sm }
    }

    pub async fn run(mut self, s: &crate::Shared) {
        let s = &s.infrared;
        let mut capture = Capture::new();
        loop {
            while !s.listen.get() {
                Timer::after_millis(20).await;
            }
            capture.restart();
            self.sm.clear_fifos();
            self.sm.set_enable(true);
            while s.listen.get() {
                let word = self.sm.rx().wait_pull().await;
                let Some(signal) = capture.take(word) else {
                    continue;
                };
                let h = &mut *s.heard.borrow_mut();
                // One that is still on its way is not mixed with another.
                if h.sent >= h.n {
                    h.lengths[..signal.len()].copy_from_slice(signal);
                    (h.n, h.sent) = (signal.len(), 0);
                    h.number = h.number.wrapping_add(1);
                }
            }
            self.sm.set_enable(false);
        }
    }
}

pub struct Led {
    sm: Sm<3>,
}

impl Led {
    pub fn new(
        common: &mut Common<'static, PIO1>,
        mut sm: Sm<3>,
        pin: Peri<'static, PIN_29>,
    ) -> Self {
        let pin = common.make_pio_pin(pin);
        let program = common.load_program(&sender());
        let mut config = Config::default();
        config.use_program(&program, &[&pin]);
        config.shift_out = ShiftConfig {
            threshold: 32,
            direction: ShiftDirection::Right,
            auto_fill: false,
        };
        config.fifo_join = FifoJoin::TxOnly;
        sm.set_config(&config);
        sm.set_pins(embassy_rp::gpio::Level::Low, &[&pin]);
        sm.set_pin_dirs(Direction::Out, &[&pin]);
        // It waits for its first word with the LED off.
        sm.set_enable(true);
        Self { sm }
    }

    pub async fn run(mut self, shared: &crate::Shared) {
        let s = &shared.infrared;
        let report = |on: bool| {
            s.sending.set(on);
            let mut answers = shared.answers.get();
            answers.push(s.state(f::SENDING));
            shared.answers.set(answers);
        };
        let mut words = [0u32; LONGEST.div_ceil(2)];
        loop {
            while !s.outgoing.borrow().ready() {
                Timer::after_millis(5).await;
            }
            report(true);
            // Copied, so that another request can be answered meanwhile.
            let (n, hz, us) = {
                let o = s.outgoing.borrow();
                let mut n = 0;
                for (place, word) in words.iter_mut().zip(o.words()) {
                    *place = word;
                    n += 1;
                }
                (n, o.carrier() * CYCLES, o.duration_us())
            };
            let divider = embassy_rp::clocks::clk_sys_freq() * 16 / hz * 16;
            self.sm
                .set_clock_divider(fixed::FixedU32::from_bits(divider));
            let ends = Instant::now() + Duration::from_micros(us);
            for word in &words[..n] {
                self.sm.tx().wait_push(*word).await;
            }
            Timer::at(ends + Duration::from_millis(5)).await;
            s.outgoing.borrow_mut().sent();
            report(false);
        }
    }
}
