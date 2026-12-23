//! The continuity tone on the MAX98357A amplifier: I²S from PIO0, BCLK on
//! GP8, WS on GP9 and data on GP11 (P04, J144). The clocks run only while
//! the tone sounds; without them the amplifier switches itself off.
//!
//! Untested on hardware: bench check B23.
use embassy_futures::join::join;
use embassy_rp::peripherals::{DMA_CH0, PIN_11, PIN_8, PIN_9, PIO0};
use embassy_rp::pio::Pio;
use embassy_rp::pio_programs::i2s::{PioI2sOut, PioI2sOutProgram};
use embassy_rp::Peri;
use embassy_time::{Instant, Timer};
use mv_deck_panel_logic::sound::Answer;
use mv_deck_protocol::tone::Tone;

use crate::{Irqs, Shared};

const RATE: u32 = 16_000;
/// A tenth of full scale, about 1 % of the amplifier's power: some 30 mW.
/// The speaker in hand has no rating on it, so this stays until it is known.
const PEAK: i16 = i16::MAX / 10;
/// 8 ms; the tone answers within two of them.
const FRAMES: usize = 128;

type Output = PioI2sOut<'static, PIO0, 0>;

pub fn output(
    pio: Peri<'static, PIO0>,
    dma: Peri<'static, DMA_CH0>,
    data: Peri<'static, PIN_11>,
    bclk: Peri<'static, PIN_8>,
    ws: Peri<'static, PIN_9>,
) -> Output {
    let Pio {
        mut common, sm0, ..
    } = Pio::new(pio, Irqs);
    let program = PioI2sOutProgram::new(&mut common);
    PioI2sOut::new(
        &mut common,
        sm0,
        dma,
        Irqs,
        data,
        bclk,
        ws,
        RATE,
        16,
        &program,
    )
}

/// The rules' answer for now. Reports a tone that stopped by itself.
fn on(s: &Shared) -> bool {
    let mut speaker = s.speaker.get();
    if speaker.tick(Instant::now().as_micros()) {
        s.speaker.set(speaker);
        let mut answers = s.answers.get();
        answers.push(Answer::Tone(0));
        s.answers.set(answers);
    }
    speaker.on()
}

pub async fn run(mut out: Output, s: &Shared) {
    let mut tone = Tone::new(RATE, PEAK);
    let mut fill = |block: &mut [u32; FRAMES], on: bool| {
        for frame in block.iter_mut() {
            // The same sample left and right.
            let v = u32::from(tone.next(on) as u16);
            *frame = v << 16 | v;
        }
        tone.silent()
    };
    let (mut now, mut next) = ([0; FRAMES], [0; FRAMES]);
    loop {
        while !on(s) {
            Timer::after_millis(5).await;
        }
        fill(&mut now, true);
        out.start();
        let mut last = false;
        while !last {
            // Once the fade out has ended, one silent block follows it.
            last = !on(s) && now.iter().all(|v| *v == 0);
            let playing = out.write(&now);
            let filling = async { fill(&mut next, on(s)) };
            join(playing, filling).await;
            core::mem::swap(&mut now, &mut next);
        }
        out.stop();
    }
}
