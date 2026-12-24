//! Infrared remote controls: marks and spaces from the receiver's line, and
//! what the LED has to do to send them.
use mv_deck_protocol::infrared::{CARRIER, LONGEST, LONGEST_MARK};
use mv_deck_protocol::status;

/// Samples of the receiver's line in one second; one is 10 µs.
pub const SAMPLES: u32 = 100_000;
/// A space this long ends a signal: 35 ms.
const GAP: u32 = 3_500;
/// Fewer marks and spaces are a disturbance, or a repeat code that says
/// nothing by itself.
const LEAST: usize = 10;

/// Reads one sample each cycle. Eight words are 2.5 ms in hand.
pub fn sampler() -> pio::Program<32> {
    pio::pio_asm!(".wrap_target", "    in pins, 1", ".wrap").program
}

/// PIO cycles in one period of the carrier.
pub const CYCLES: u32 = 9;

/// Sends marks and spaces as numbers of carrier periods less one: the mark in
/// the lower half of a word, the space in the upper. The LED is on for a third
/// of each period. Without a word it waits, and the LED is off.
pub fn sender() -> pio::Program<32> {
    pio::pio_asm!(
        ".side_set 1",
        ".wrap_target",
        "    pull block         side 0",
        "    out x, 16          side 0",
        "    out y, 16          side 0",
        "mark:",
        "    nop                side 1 [2]",
        "    jmp x-- mark       side 0 [5]",
        "space:",
        "    nop                side 0 [2]",
        "    jmp y-- space      side 0 [5]",
        ".wrap",
    )
    .program
}

/// Collects one signal from the samples.
pub struct Capture {
    lengths: [u16; LONGEST],
    n: usize,
    /// The line is low while the receiver sees light.
    light: bool,
    run: u32,
    /// Longer than any signal: wait for the end of it.
    spoilt: bool,
}

impl Default for Capture {
    fn default() -> Self {
        Self::new()
    }
}

impl Capture {
    pub const fn new() -> Self {
        Self {
            lengths: [0; LONGEST],
            n: 0,
            light: false,
            run: 0,
            spoilt: false,
        }
    }

    /// Forget what was begun.
    pub fn restart(&mut self) {
        (self.n, self.run, self.spoilt) = (0, 0, false);
        self.light = false;
    }

    /// 32 samples, the oldest in the highest bit. Returns a signal when it
    /// has just ended.
    pub fn take(&mut self, word: u32) -> Option<&[u16]> {
        let mut ended = None;
        for k in (0..32).rev() {
            let light = word >> k & 1 == 0;
            if light != self.light {
                // Before the first mark there is nothing to note.
                if self.light || self.n > 0 {
                    match self.lengths.get_mut(self.n) {
                        Some(l) => {
                            *l = self.run.min(u16::MAX.into()) as u16;
                            self.n += 1;
                        }
                        None => self.spoilt = true,
                    }
                }
                (self.light, self.run) = (light, 0);
            }
            self.run = self.run.saturating_add(1);
            if !light && self.run == GAP && self.n > 0 {
                if self.n >= LEAST && !self.spoilt {
                    ended = Some(self.n);
                }
                (self.n, self.spoilt) = (0, false);
            }
        }
        ended.map(|n| &self.lengths[..n])
    }
}

/// A signal on its way from the computer to the LED.
pub struct Outgoing {
    lengths: [u16; LONGEST],
    have: usize,
    total: usize,
    carrier: u16,
    /// Complete, and not sent yet.
    ready: bool,
}

impl Default for Outgoing {
    fn default() -> Self {
        Self::new()
    }
}

impl Outgoing {
    pub const fn new() -> Self {
        Self {
            lengths: [0; LONGEST],
            have: 0,
            total: 0,
            carrier: 380,
            ready: false,
        }
    }

    pub fn ready(&self) -> bool {
        self.ready
    }

    /// One part: whole length, place, carrier, lengths. Parts come in order;
    /// the first begins a new signal. Returns the ACK status.
    pub fn part(&mut self, args: &[u8]) -> u8 {
        if self.ready {
            return status::BUSY;
        }
        let Some((head, lengths)) = args.split_at_checked(6) else {
            return status::INVALID;
        };
        let word = |k: usize| u16::from_le_bytes([head[k], head[k + 1]]);
        let (total, first, carrier) = (usize::from(word(0)), usize::from(word(2)), word(4));
        if first == 0 {
            (self.have, self.total, self.carrier) = (0, total, carrier);
        }
        let (pairs, odd) = lengths.as_chunks::<2>();
        let fits = (1..=LONGEST).contains(&total)
            && (first, total, carrier) == (self.have, self.total, self.carrier)
            && first + pairs.len() <= total
            && CARRIER.contains(&carrier)
            && !pairs.is_empty()
            && odd.is_empty();
        if !fits {
            self.total = 0;
            return status::INVALID;
        }
        for b in pairs {
            let v = u16::from_le_bytes(*b);
            // Marks have even places.
            if v == 0 || self.have.is_multiple_of(2) && v > LONGEST_MARK {
                self.total = 0;
                return status::INVALID;
            }
            self.lengths[self.have] = v;
            self.have += 1;
        }
        self.ready = self.have == total;
        status::OK
    }

    /// Carrier in Hz.
    pub fn carrier(&self) -> u32 {
        u32::from(self.carrier) * 100
    }

    /// Words for the [`sender`]. Rounding does not add up: every edge lies
    /// within half a period of its place.
    pub fn words(&self) -> impl Iterator<Item = u32> + '_ {
        let hz = u64::from(self.carrier());
        // Periods from the beginning to a time in 10 µs.
        let periods = move |t: u64| ((t * hz + 50_000) / 100_000) as u32;
        let (mut t, mut sent) = (0u64, 0u32);
        self.lengths[..self.have].chunks(2).map(move |p| {
            let mut next = |v: Option<&u16>| {
                t += u64::from(v.copied().unwrap_or(1));
                // The least the program can do is one period.
                let n = periods(t).saturating_sub(sent).clamp(1, 1 << 16);
                sent += n;
                n - 1
            };
            let mark = next(p.first());
            mark | next(p.get(1)) << 16
        })
    }

    /// Time the whole signal takes, µs.
    pub fn duration_us(&self) -> u64 {
        let sum = |l: &[u16]| l.iter().map(|v| u64::from(*v)).sum::<u64>();
        sum(&self.lengths[..self.have]) * 10
    }

    /// It has been sent.
    pub fn sent(&mut self) {
        (self.ready, self.have, self.total) = (false, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The receiver's line for a signal in steps of 10 µs, as words.
    fn line(signal: &[u16], after: usize) -> Vec<u32> {
        let mut s = vec![true; 37];
        for (k, v) in signal.iter().enumerate() {
            s.extend(vec![k % 2 == 1; usize::from(*v)]);
        }
        s.extend(vec![true; after]);
        s.resize(s.len().next_multiple_of(32), true);
        s.chunks(32)
            .map(|c| c.iter().fold(0, |w, b| w << 1 | u32::from(*b)))
            .collect()
    }

    fn heard(c: &mut Capture, words: &[u32]) -> Vec<Vec<u16>> {
        let mut out = Vec::new();
        for w in words {
            out.extend(c.take(*w).map(<[u16]>::to_vec));
        }
        out
    }

    fn some(n: u16) -> Vec<u16> {
        (0..n).map(|k| 56 + k % 3 * 50).collect()
    }

    #[test]
    fn signals_are_measured_and_separated() {
        let mut c = Capture::new();
        let (a, b) = (some(67), some(11));
        let mut words = line(&a, 4_000);
        // Shorter gaps belong to the signal.
        let mut joined = b.clone();
        joined.push(3_400);
        joined.extend(&b);
        words.extend(line(&joined, 4_000));
        assert_eq!(heard(&mut c, &words), [a, joined]);
    }

    #[test]
    fn disturbances_repeats_and_endless_light_are_not_signals() {
        let mut c = Capture::new();
        let mut words = line(&[900, 225, 56], 5_000);
        words.extend(line(&[2; 9], 5_000));
        words.extend(line(&[u16::MAX], 5_000));
        words.extend(line(&vec![5; LONGEST + 1], 5_000));
        assert_eq!(heard(&mut c, &words), Vec::<Vec<u16>>::new());
        // And the next real one is heard.
        assert_eq!(heard(&mut c, &line(&some(35), 4_000)), [some(35)]);
        let most = vec![5; LONGEST - 1];
        assert_eq!(heard(&mut c, &line(&most, 4_000)), [most]);
    }

    fn parts(signal: &[u16], carrier: u16) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for (k, c) in signal.chunks(54).enumerate() {
            let head = [signal.len() as u16, k as u16 * 54, carrier];
            out.push(head.iter().chain(c).flat_map(|v| v.to_le_bytes()).collect());
        }
        out
    }

    /// Runs the sender's program and returns when the LED is lit, in cycles.
    fn run(words: &[u32]) -> Vec<bool> {
        let p = sender();
        let (mut pc, mut x, mut y, mut osr) = (0u8, 0u32, 0u32, 0u32);
        let (mut words, mut trace) = (words.iter(), Vec::new());
        loop {
            let op = p.code[usize::from(pc)];
            let mut next = if pc == p.wrap.source {
                p.wrap.target
            } else {
                pc + 1
            };
            match (op >> 13, op >> 5 & 7) {
                (4, _) => match words.next() {
                    Some(w) => osr = *w,
                    None => return trace,
                },
                (3, 1) => (x, osr) = (osr & 0xFFFF, osr >> 16),
                (3, 2) => (y, osr) = (osr & 0xFFFF, osr >> 16),
                (0, to @ (2 | 4)) => {
                    let r = if to == 2 { &mut x } else { &mut y };
                    if *r != 0 {
                        next = (op & 31) as u8;
                    }
                    *r = r.wrapping_sub(1);
                }
                // NOP is MOV Y, Y.
                (5, 2) => {}
                _ => panic!("{op:04x}"),
            }
            let lit = op >> 12 & 1 == 1;
            trace.extend(vec![lit; usize::from(op >> 8 & 15) + 1]);
            pc = next;
        }
    }

    #[test]
    fn the_led_sends_what_the_receiver_would_hear() {
        for carrier in [360, 380, 400] {
            let signal = [900u16, 450, 56, 169, 56, 56, 57, 56, 56, 2_000, 60];
            let mut o = Outgoing::new();
            for p in parts(&signal, carrier) {
                assert_eq!(o.part(&p), status::OK);
            }
            assert!(o.ready());
            assert_eq!(o.duration_us(), 39_160);
            let words: Vec<u32> = o.words().collect();
            let lit = run(&words);
            // A receiver sees light while pulses follow each other.
            let period = 1e5 / (f64::from(carrier) * 100.0);
            let mut edges = Vec::new();
            let (mut last, mut on) = (None::<usize>, false);
            for (k, l) in lit.iter().enumerate() {
                let near = last.is_some_and(|t| k - t < 2 * CYCLES as usize);
                if *l {
                    if !on {
                        edges.push(k);
                    }
                    (last, on) = (Some(k), true);
                } else if on && !near {
                    edges.push(last.unwrap() + 7);
                    on = false;
                }
            }
            let at = |k: usize| k as f64 / f64::from(CYCLES) * period;
            let mut want = 0.0;
            for (k, v) in signal.iter().enumerate().take(edges.len() - 1) {
                want += f64::from(*v);
                let got = at(edges[k + 1] - edges[0]);
                // Three cycles are lost with every word.
                let slack = 0.7 * period + at(3 * (k + 1));
                assert!((got - want).abs() < slack, "{carrier} {k}: {got} {want}");
            }
            // A third of the time while a mark lasts, and dark at the end.
            let mark = &lit[3..3 + CYCLES as usize * 100];
            assert_eq!(mark.iter().filter(|l| **l).count(), 300);
            assert!(!lit.last().unwrap());
            o.sent();
            assert!(!o.ready());
        }
    }

    #[test]
    fn long_signals_come_in_parts_and_wrong_ones_are_refused() {
        let signal = some(LONGEST as u16 - 1);
        let mut o = Outgoing::new();
        let p = parts(&signal, 380);
        assert_eq!(p.len(), 12);
        for (k, part) in p.iter().enumerate() {
            assert!(!o.ready());
            assert_eq!(o.part(part), status::OK, "{k}");
        }
        assert_eq!(o.part(&p[0]), status::BUSY);
        o.sent();
        // A part is missing: nothing is ever sent.
        assert_eq!(o.part(&p[0]), status::OK);
        assert_eq!(o.part(&p[2]), status::INVALID);
        assert_eq!(o.part(&p[1]), status::INVALID);
        assert!(!o.ready());
        for (signal, carrier) in [
            (vec![56, 0, 56], 380),
            (vec![LONGEST_MARK + 1, 56], 380),
            (vec![56, 56], 100),
            (vec![], 380),
        ] {
            let head = [signal.len() as u16, 0, carrier];
            let args: Vec<u8> = head
                .iter()
                .chain(&signal)
                .flat_map(|v| v.to_le_bytes())
                .collect();
            assert_eq!(o.part(&args), status::INVALID, "{signal:?}");
            assert!(!o.ready());
        }
        // A long space is no harm to the LED.
        assert_eq!(o.part(&parts(&[56, 9_000, 56], 380)[0]), status::OK);
    }
}
