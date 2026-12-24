//! The panel's sound: a USB sound card with the MAX98357A amplifier as its
//! speaker and the INMP441 as its microphone, and the continuity tone.
//!
//! I²S from PIO0 for both: BCLK on GP8, WS on GP9, microphone data on GP10
//! and amplifier data on GP11 (P04, J143 and J144). The second core does
//! nothing else, so keys and serial ports cannot make the sound stutter. The
//! clocks run only while there is something to play or to record; without
//! them the amplifier switches itself off.
//!
//! Untested on hardware: bench checks B23 and B28.
use core::sync::atomic::{AtomicBool, Ordering};

use embassy_futures::join::join3;
use embassy_rp::multicore::{spawn_core1, Stack};
use embassy_rp::peripherals::{CORE1, PIN_10, PIN_11, PIN_8, PIN_9, PIO0, USB};
use embassy_rp::pio::{Config, Direction, Pio, ShiftConfig, ShiftDirection, StateMachine};
use embassy_rp::usb::Driver;
use embassy_rp::{gpio::Pull, Peri};
use embassy_time::{block_for, with_timeout, Duration, Instant, Timer};
use embassy_usb::driver::{Endpoint, EndpointIn, EndpointOut};
use fixed::{types::extra::U8, FixedU32};
use mv_deck_panel_logic::audio::{self, Duplex, Ring, DIVIDER};
use mv_deck_panel_logic::sound::Answer;
use mv_deck_panel_logic::usb_audio::{SoundCard, MICROPHONE_SAMPLES, SPEAKER_SAMPLES};

use crate::{Irqs, Shared};

/// Between the cores: samples, and who needs the clocks.
static TO_SPEAKER: Ring<1024> = Ring::new();
static FROM_MICROPHONE: Ring<512> = Ring::new();
static PLAYING: AtomicBool = AtomicBool::new(false);
static RECORDING: AtomicBool = AtomicBool::new(false);
static TONE: AtomicBool = AtomicBool::new(false);

/// A stream without a packet for this long has ended.
const STREAM_ENDS: Duration = Duration::from_millis(100);
/// Frames between two looks at the clock and at what is wanted: 1 ms.
const LOOK: u32 = audio::RATE / 1_000;

fn wanted() -> bool {
    [&PLAYING, &RECORDING, &TONE]
        .iter()
        .any(|w| w.load(Ordering::Relaxed))
}

fn divider(d: u16) -> FixedU32<U8> {
    FixedU32::from_bits(d.into())
}

/// Give the sound to the second core.
pub fn start(
    core: Peri<'static, CORE1>,
    pio: Peri<'static, PIO0>,
    bclk: Peri<'static, PIN_8>,
    ws: Peri<'static, PIN_9>,
    microphone: Peri<'static, PIN_10>,
    amplifier: Peri<'static, PIN_11>,
) {
    let Pio {
        mut common,
        mut sm0,
        ..
    } = Pio::new(pio, Irqs);
    let program = common.load_program(&audio::program());
    let bclk = common.make_pio_pin(bclk);
    let ws = common.make_pio_pin(ws);
    let mut microphone = common.make_pio_pin(microphone);
    // It lets go of the line in the right slot.
    microphone.set_pull(Pull::Down);
    let amplifier = common.make_pio_pin(amplifier);
    let mut config = Config::default();
    config.use_program(&program, &[&bclk, &ws]);
    config.set_out_pins(&[&amplifier]);
    config.set_in_pins(&[&microphone]);
    config.clock_divider = divider(DIVIDER);
    let shift = ShiftConfig {
        threshold: 32,
        direction: ShiftDirection::Left,
        auto_fill: true,
    };
    (config.shift_out, config.shift_in) = (shift, shift);
    sm0.set_pin_dirs(Direction::Out, &[&bclk, &ws, &amplifier]);
    sm0.set_pin_dirs(Direction::In, &[&microphone]);

    let Some(stack) = cortex_m::singleton!(: Stack<4096> = Stack::new()) else {
        return;
    };
    spawn_core1(core, stack, move || run(sm0, &config));
}

/// The second core, for ever.
fn run(mut sm: StateMachine<'static, PIO0, 0>, config: &Config<'static, PIO0>) -> ! {
    let mut sound = Duplex::default();
    loop {
        while !wanted() {
            block_for(Duration::from_millis(1));
        }
        // From the program's beginning, with two silent frames in hand.
        sm.set_config(config);
        sm.clear_fifos();
        sm.restart();
        sm.clkdiv_restart();
        for _ in 0..4 {
            sm.tx().push(0);
        }
        sound.start();
        sm.set_enable(true);
        let mut n = 0;
        loop {
            let left = pull(&mut sm);
            let _right = pull(&mut sm);
            let tone = TONE.load(Ordering::Relaxed);
            let slot = sound.frame(left, tone, &TO_SPEAKER, &FROM_MICROPHONE);
            // Two words have just left the queue, so there is room for two.
            sm.tx().push(slot);
            sm.tx().push(slot);
            n += 1;
            if n == LOOK {
                n = 0;
                let d = if PLAYING.load(Ordering::Relaxed) {
                    audio::divider(TO_SPEAKER.len())
                } else {
                    DIVIDER
                };
                sm.set_clock_divider(divider(d));
                if !wanted() && sound.silent() {
                    break;
                }
            }
        }
        sm.set_enable(false);
    }
}

fn pull(sm: &mut StateMachine<'static, PIO0, 0>) -> u32 {
    loop {
        if let Some(v) = sm.rx().try_pull() {
            return v;
        }
    }
}

/// The rules' answer for now. Reports a tone that stopped by itself.
fn on(s: &Shared) -> bool {
    let mut speaker = s.speaker.get();
    if speaker.tick(Instant::now().as_micros()) {
        s.speaker.set(speaker);
        let mut answers = s.answers.get();
        answers.push(Answer::tone(false));
        s.answers.set(answers);
    }
    speaker.on()
}

/// The first core's part: packets of the computer, and the tone's rules.
pub async fn serve<'d>(card: SoundCard<'d, Driver<'d, USB>>, s: &Shared) {
    let SoundCard {
        mut speaker,
        mut microphone,
    } = card;
    let tone = async {
        loop {
            TONE.store(on(s), Ordering::Relaxed);
            Timer::after_millis(2).await;
        }
    };
    let play = async {
        let mut packet = [0u8; 2 * SPEAKER_SAMPLES];
        loop {
            speaker.wait_enabled().await;
            match with_timeout(STREAM_ENDS, speaker.read(&mut packet)).await {
                Ok(Ok(n)) => {
                    PLAYING.store(true, Ordering::Relaxed);
                    for b in packet[..n].as_chunks::<2>().0 {
                        TO_SPEAKER.push(i16::from_le_bytes(*b));
                    }
                }
                _ => PLAYING.store(false, Ordering::Relaxed),
            }
        }
    };
    let record = async {
        let mut packet = [0u8; 2 * MICROPHONE_SAMPLES];
        loop {
            microphone.wait_enabled().await;
            // Nothing old, and a little in hand.
            while FROM_MICROPHONE.pop().is_some() {}
            RECORDING.store(true, Ordering::Relaxed);
            Timer::after_millis(3).await;
            loop {
                let mut n = 0;
                for b in packet.as_chunks_mut::<2>().0 {
                    let Some(v) = FROM_MICROPHONE.pop() else {
                        break;
                    };
                    *b = v.to_le_bytes();
                    n += 2;
                }
                // Waits until the computer has taken the packet before.
                let sent = with_timeout(STREAM_ENDS, microphone.write(&packet[..n])).await;
                if !matches!(sent, Ok(Ok(()))) {
                    break;
                }
            }
            RECORDING.store(false, Ordering::Relaxed);
        }
    };
    join3(tone, play, record).await;
}
