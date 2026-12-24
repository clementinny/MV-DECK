//! Sound of the panel: the signals for the MAX98357A amplifier and the
//! INMP441 microphone, which share their clocks, and what happens to every
//! sample. The firmware runs this on its second core.
use core::sync::atomic::{AtomicU16, AtomicU32, Ordering};
use mv_deck_protocol::tone::Tone;

pub const RATE: u32 = 48_000;
/// Loudest sample that leaves for the amplifier, a tenth of full scale: about
/// 1 % of its power, some 30 mW. The speaker in hand has no rating on it, so
/// this stays until it is known.
pub const PEAK: i32 = i16::MAX as i32 / 10;
/// The microphone's 24 bits become 16 with this much gain, 24 dB. Speech at
/// half a metre gives it about a thousandth of its range.
const MIC_GAIN: i32 = 16;
/// Samples until the microphone has settled after its clock starts, 0.1 s.
const MIC_SETTLES: u32 = RATE / 10;

/// PIO cycles in one bit, and bits in one frame of two slots.
const CYCLES: u32 = 4;
const BITS: u32 = 64;
/// The RP2040's clock as the firmware leaves it.
const SYSTEM_HZ: u64 = 125_000_000;
/// The clock through this divider, in 1/256, gives [`RATE`].
pub const DIVIDER: u16 = (SYSTEM_HZ * 256 / (RATE * CYCLES * BITS) as u64) as u16;

/// I²S in both directions: data out and in one bit each, clocks as side-set
/// (bit clock, then word select). Data changes while the bit clock is low
/// and is read as it rises; the word select changes one bit ahead of a word.
pub fn program() -> pio::Program<32> {
    pio::pio_asm!(
        ".side_set 2",
        "    set x, 30        side 0b10",
        ".wrap_target",
        "left:",
        "    out pins, 1      side 0b00 [1]",
        "    in pins, 1       side 0b01",
        "    jmp x-- left     side 0b01",
        "    out pins, 1      side 0b10 [1]",
        "    in pins, 1       side 0b11",
        "    set x, 30        side 0b11",
        "right:",
        "    out pins, 1      side 0b10 [1]",
        "    in pins, 1       side 0b11",
        "    jmp x-- right    side 0b11",
        "    out pins, 1      side 0b00 [1]",
        "    in pins, 1       side 0b01",
        "    set x, 30        side 0b01",
        ".wrap",
    )
    .program
}

/// Samples on their way from one core to the other. One side only pushes,
/// the other only pops.
pub struct Ring<const N: usize> {
    samples: [AtomicU16; N],
    /// Counted without end; the place is the remainder by `N`.
    head: AtomicU32,
    tail: AtomicU32,
}

impl<const N: usize> Default for Ring<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Ring<N> {
    pub const fn new() -> Self {
        assert!(N.is_power_of_two());
        Self {
            samples: [const { AtomicU16::new(0) }; N],
            head: AtomicU32::new(0),
            tail: AtomicU32::new(0),
        }
    }

    pub fn len(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        head.wrapping_sub(self.tail.load(Ordering::Acquire)) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// False, and the sample is lost, when it is full.
    pub fn push(&self, v: i16) -> bool {
        if self.len() >= N {
            return false;
        }
        let head = self.head.load(Ordering::Relaxed);
        self.samples[head as usize % N].store(v as u16, Ordering::Relaxed);
        self.head.store(head.wrapping_add(1), Ordering::Release);
        true
    }

    pub fn pop(&self) -> Option<i16> {
        if self.is_empty() {
            return None;
        }
        let tail = self.tail.load(Ordering::Relaxed);
        let v = self.samples[tail as usize % N].load(Ordering::Relaxed);
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        Some(v as i16)
    }
}

/// Samples kept in hand for the speaker, 5 ms.
pub const IN_HAND: usize = 240;

/// The computer sends samples at the pace of its own clock. The divider
/// follows it: more samples in hand than wanted, and the clock runs faster.
/// One step is 0.04 %, far less than an ear notices.
pub fn divider(in_hand: usize) -> u16 {
    let steps = (in_hand as i32 - IN_HAND as i32) / 24;
    (i32::from(DIVIDER) - steps.clamp(-4, 4)) as u16
}

/// What leaves for the speaker: the computer's sound and the tone.
struct Voice {
    tone: Tone,
    /// Enough samples are in hand to play without a gap.
    playing: bool,
    last: i32,
}

/// What comes from the microphone.
#[derive(Default)]
struct Ear {
    heard: u32,
    /// The microphone's own offset, in 1/1024.
    offset: i64,
}

impl Ear {
    /// The upper 24 bits of a slot, as one sample.
    fn hear(&mut self, slot: u32) -> i16 {
        let v = i64::from(slot as i32 >> 8);
        if self.heard < MIC_SETTLES {
            self.heard += 1;
            // Take the offset over quickly while nothing is passed on.
            self.offset += ((v << 10) - self.offset) >> 7;
            return 0;
        }
        self.offset += ((v << 10) - self.offset) >> 10;
        let v = (v - (self.offset >> 10)) * i64::from(MIC_GAIN);
        (v >> 8).clamp(i16::MIN.into(), i16::MAX.into()) as i16
    }
}

/// Both directions, frame by frame.
pub struct Duplex {
    voice: Voice,
    ear: Ear,
}

impl Default for Duplex {
    fn default() -> Self {
        Self {
            voice: Voice {
                tone: Tone::new(RATE, PEAK as i16),
                playing: false,
                last: 0,
            },
            ear: Ear::default(),
        }
    }
}

impl Duplex {
    /// The clocks have started again.
    pub fn start(&mut self) {
        self.ear = Ear::default();
    }

    /// Nothing more is to be heard.
    pub fn silent(&self) -> bool {
        self.voice.tone.silent() && !self.voice.playing && self.voice.last == 0
    }

    /// One frame: what the microphone sent in the left slot, and whether the
    /// tone sounds. Returns the slot for the amplifier.
    pub fn frame<const S: usize, const M: usize>(
        &mut self,
        slot: u32,
        tone: bool,
        speaker: &Ring<S>,
        microphone: &Ring<M>,
    ) -> u32 {
        // Full while no program records: the sample is dropped.
        microphone.push(self.ear.hear(slot));
        let v = &mut self.voice;
        v.playing |= speaker.len() >= IN_HAND;
        let sample = if v.playing { speaker.pop() } else { None };
        // In 1/256 of a step of 16 bits.
        v.last = match sample {
            Some(s) => i32::from(s) * PEAK / (i32::from(i16::MAX) / 256),
            None => {
                v.playing = false;
                // To rest without a click.
                v.last - v.last / 64 - v.last.signum()
            }
        };
        let tone = i32::from(v.tone.next(tone)) * 256;
        let sum = (v.last + tone).clamp(-PEAK * 256, PEAK * 256);
        (sum << 8) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The four instructions the program uses, cycle by cycle. Returns bit
    /// clock, word select and data out for every cycle, and the words read.
    fn emulate(out: &[u32], mic: impl Fn(usize) -> bool) -> (Vec<[bool; 3]>, Vec<u32>) {
        let p = program();
        let (mut pc, mut x) = (p.origin.unwrap_or(0), 0u32);
        let (mut osr, mut left, mut words) = (0u32, 0, out.iter());
        let (mut isr, mut read, mut got) = (0u32, 0, Vec::new());
        let (mut data, mut trace) = (false, Vec::new());
        let mut bits = 0;
        loop {
            let op = p.code[usize::from(pc)];
            let side = op >> 11 & 3;
            let delay = op >> 8 & 7;
            let mut next = if pc == p.wrap.source {
                p.wrap.target
            } else {
                pc + 1
            };
            match op >> 13 {
                // JMP X--
                0 => {
                    assert_eq!(op >> 5 & 7, 2);
                    if x != 0 {
                        next = (op & 31) as u8;
                    }
                    x = x.wrapping_sub(1);
                }
                // IN PINS, 1
                2 => {
                    assert_eq!(op & 0xFF, 1);
                    isr = isr << 1 | u32::from(mic(bits));
                    bits += 1;
                    read += 1;
                    if read == 32 {
                        got.push(isr);
                        read = 0;
                    }
                }
                // OUT PINS, 1
                3 => {
                    assert_eq!(op & 0xFF, 1);
                    if left == 0 {
                        let Some(w) = words.next() else {
                            return (trace, got);
                        };
                        (osr, left) = (*w, 32);
                    }
                    data = osr >> 31 == 1;
                    osr <<= 1;
                    left -= 1;
                }
                // SET X
                7 => {
                    assert_eq!(op >> 5 & 7, 1);
                    x = u32::from(op & 31);
                }
                _ => panic!("{op:04x}"),
            }
            for _ in 0..=delay {
                trace.push([side & 1 == 1, side >> 1 == 1, data]);
            }
            pc = next;
        }
    }

    #[test]
    fn the_wires_carry_i2s() {
        let sent = [0x8000_0001, 0x1234_5678, 0xDEAD_BE00, 0x7FFF_FF00, 1, 2];
        // The microphone answers with a word of its own in the left slots.
        let word = 0xABCD_EF00u32;
        let mic = |bit: usize| bit % 64 < 32 && word >> (31 - bit % 32) & 1 == 1;
        let (trace, got) = emulate(&sent, mic);
        assert_eq!(got, [word, 0, word, 0, word, 0]);
        // What a receiver sees at every rising edge of the bit clock. A word
        // begins one bit after the word select has changed.
        let mut seen: Vec<(bool, u32)> = Vec::new();
        let (mut ws_before, mut word, mut n) = (true, 0u32, 0);
        let mut edges = Vec::new();
        for k in 1..trace.len() {
            let ([was, ..], [clock, ws, data]) = (trace[k - 1], trace[k]);
            if was || !clock {
                continue;
            }
            edges.push(k);
            word = word << 1 | u32::from(data);
            n += 1;
            if ws != ws_before {
                // This was the last bit of a word, of the side before.
                if n == 32 {
                    seen.push((ws_before, word));
                }
                (ws_before, word, n) = (ws, 0, 0);
            }
        }
        // The first word starts together with the word select and is lost.
        let want: Vec<_> = sent[1..]
            .iter()
            .enumerate()
            .map(|(k, w)| (k % 2 == 0, *w))
            .collect();
        assert_eq!(seen, want);
        // An even clock, without a longer step anywhere.
        assert!(edges.windows(2).all(|w| w[1] - w[0] == CYCLES as usize));
        for k in 1..trace.len() {
            // Data and word select change only as the bit clock falls.
            let (a, b) = (trace[k - 1], trace[k]);
            assert!(!(a[0] && b[0]) || (a[1], a[2]) == (b[1], b[2]));
            assert!(a[0] || !b[0] || (a[1], a[2]) == (b[1], b[2]));
        }
    }

    #[test]
    fn the_divider_gives_the_rate() {
        let rate = |d: u16| SYSTEM_HZ as f64 * 256.0 / f64::from(d) / f64::from(CYCLES * BITS);
        assert!((rate(DIVIDER) / f64::from(RATE) - 1.0).abs() < 2e-4);
        assert!(rate(divider(IN_HAND + 100)) > rate(DIVIDER));
        assert!(rate(divider(0)) < rate(DIVIDER));
    }

    /// Computers whose clocks are as wrong as USB allows, for two minutes.
    #[test]
    fn the_speaker_never_runs_dry_or_over() {
        for ppm in [-500.0, -100.0, 0.0, 100.0, 500.0f64] {
            let (ring, mic) = (Ring::<1024>::new(), Ring::<8>::new());
            let mut d = Duplex::default();
            let (mut due, mut played) = (0.0, false);
            let (mut least, mut most) = (usize::MAX, 0);
            for ms in 0..120_000 {
                for _ in 0..48 {
                    assert!(ring.push(1_000), "{ppm}: full after {ms} ms");
                }
                // Our time in one of the computer's milliseconds.
                let rate = 125e6 * 256.0 / f64::from(divider(ring.len())) / 256.0;
                due += rate / 1_000.0 / (1.0 + ppm / 1e6);
                while due >= 1.0 {
                    d.frame(0, false, &ring, &mic);
                    due -= 1.0;
                    assert!(!played || d.voice.playing, "{ppm}: dry after {ms} ms");
                    played |= d.voice.playing;
                }
                if ms > 5_000 {
                    least = least.min(ring.len());
                    most = most.max(ring.len());
                }
            }
            assert!(least > 60 && most < 500, "{ppm}: {least} to {most}");
        }
    }

    #[test]
    fn nothing_is_louder_than_allowed_and_nothing_clicks() {
        let (ring, mic) = (Ring::<1024>::new(), Ring::<8>::new());
        let mut d = Duplex::default();
        let sample = |w: u32| w as i32 >> 16;
        for k in 0..600 {
            ring.push(if k < 300 { i16::MAX } else { i16::MIN });
        }
        let out: Vec<i32> = (0..600)
            .map(|_| sample(d.frame(0, true, &ring, &mic)))
            .collect();
        assert!(out.iter().all(|v| v.abs() <= PEAK + 1));
        // The song ends at full level: back to rest, and then really silent.
        let end: Vec<i32> = (0..2_000)
            .map(|_| sample(d.frame(0, false, &ring, &mic)))
            .collect();
        let steps = end.windows(2).map(|w| (w[1] - w[0]).abs());
        // The tone alone moves by a quarter from one sample to the next.
        assert!(steps.max().unwrap() < PEAK * 3 / 10);
        assert_eq!(end.last(), Some(&0));
        assert!(d.silent());
        // Quiet music keeps its finer steps in the lower bits of the slot.
        for _ in 0..300 {
            ring.push(3);
        }
        assert_ne!(d.frame(0, false, &ring, &mic), 0);
    }

    #[test]
    fn the_microphone_loses_its_offset_and_never_wraps() {
        let (spk, mic) = (Ring::<8>::new(), Ring::<65536>::new());
        let mut d = Duplex::default();
        let mut hear = |v: i32| {
            d.frame((v << 8) as u32, false, &spk, &mic);
            mic.pop().unwrap()
        };
        let offset = 30_000;
        for _ in 0..MIC_SETTLES {
            assert_eq!(hear(offset), 0);
        }
        let quiet = (0..1_000).map(|_| hear(offset).abs()).max().unwrap();
        assert!(quiet < 40, "{quiet}");
        // A tone of 1/1000 of the range comes out 24 dB louder.
        let tone = |k: i32| (f64::from(k) * 0.13).sin();
        let top = (0..4_800)
            .map(|k| hear(offset + (tone(k) * 8_388.0) as i32))
            .max()
            .unwrap();
        assert!((480..=580).contains(&top), "{top}");
        assert_eq!(hear(8_388_607), i16::MAX);
        assert_eq!(hear(-8_388_608), i16::MIN);
    }

    #[test]
    fn samples_cross_between_two_cores_in_order() {
        static RING: Ring<256> = Ring::new();
        let writer = std::thread::spawn(|| {
            for k in 0..200_000u32 {
                while !RING.push(k as i16) {
                    std::hint::spin_loop();
                }
            }
        });
        for k in 0..200_000u32 {
            let v = loop {
                if let Some(v) = RING.pop() {
                    break v;
                }
                std::hint::spin_loop();
            };
            assert_eq!(v, k as i16);
        }
        writer.join().unwrap();
        assert!(RING.is_empty());
        for _ in 0..256 {
            assert!(RING.push(1));
        }
        assert!(!RING.push(2), "full");
    }
}
