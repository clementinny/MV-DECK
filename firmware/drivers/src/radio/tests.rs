//! The drivers against models of the three chips that know the registers and
//! modes used here, and that note any transmission.
use super::*;
use mv_deck_protocol::radio::{NRF24_ADDRESS, PACKET_DATA};
use std::vec;
use std::vec::Vec;

#[derive(Default)]
struct Bench {
    present: [bool; 3],
    /// What the data line reads while nothing answers.
    idle: u8,
    now: u64,
    /// Transactions, for looking at what was sent.
    sent: Vec<(Radio, Vec<u8>)>,
    // SX1262
    reset: bool,
    receive: bool,
    registers: [u8; 2],
    lora_mode: u8,
    clock: bool,
    clock_broken: bool,
    calibrated: bool,
    irq: u8,
    lora_packet: Vec<u8>,
    // CC1101
    cc: Vec<u8>,
    cc_mode: u8,
    fifo: Vec<u8>,
    overflow: bool,
    // nRF24L01+
    nrf: Vec<u8>,
    address: Vec<u8>,
    enabled: bool,
    payloads: Vec<[u8; 32]>,
    // Sending
    /// What went on the air: power code and bytes.
    aired: Vec<(Radio, u8, Vec<u8>)>,
    transmit: bool,
    /// The radio never says that it finished.
    stuck: bool,
    power: u8,
    strong: bool,
    loaded: Vec<u8>,
}

const RX: u8 = 5;

impl Bench {
    fn all() -> Self {
        Self {
            present: [true; 3],
            cc: vec![0; 0x40],
            nrf: vec![0; 0x20],
            ..Self::default()
        }
    }

    fn air(&mut self, radio: Radio) {
        self.aired.push((radio, self.power, self.loaded.clone()));
    }

    fn sx1262(&mut self, b: &mut [u8]) {
        let status = self.lora_mode << 4;
        match b[0] {
            0x80 => self.lora_mode = 2 + b[1],
            0x82 => self.lora_mode = RX,
            0x97 => {
                assert_eq!(b[1], 2, "1.8 V");
                self.clock = !self.clock_broken;
            }
            0x89 => self.calibrated = self.clock,
            0x17 => {
                let broken = u8::from(!self.calibrated) << 5;
                b[1..].copy_from_slice(&[status, 0, broken]);
            }
            0x0D if b[1] == 0x07 => self.registers.copy_from_slice(&b[3..5]),
            0x0D if b[2] == 0x89 => assert_eq!(b[3] & 4, 4),
            0x0D => assert_eq!(b[3], 0x1F),
            0x1D if b[1] == 0x07 => b[4..6].copy_from_slice(&self.registers),
            0x1D => b[4] = 1,
            0x95 => self.strong = b[1..] == [4, 7, 0, 1],
            0x8E => self.power = b[1] | u8::from(self.strong) << 7,
            0x0E => self.loaded = b[2..].to_vec(),
            0x83 => {
                assert!(self.transmit && !self.receive, "antenna switch");
                self.lora_mode = 6;
                self.air(Radio::Lora);
                self.irq = u8::from(!self.stuck);
            }
            0x12 => b[1..].copy_from_slice(&[status, 0, self.irq]),
            0x02 => self.irq &= !b[2],
            0x13 => b[1..].copy_from_slice(&[status, self.lora_packet.len() as u8, 0x20]),
            0x14 => b[1..].copy_from_slice(&[status, 183, -30i8 as u8, 190]),
            0x15 => b[1..].copy_from_slice(&[status, 210]),
            0x1E => {
                assert_eq!(b[1], 0x20, "from the start of this packet");
                let n = b.len() - 3;
                b[3..].copy_from_slice(&self.lora_packet[..n]);
            }
            0xC0 => b[1] = status,
            _ => {}
        }
    }

    fn cc1101(&mut self, b: &mut [u8]) {
        let (head, address) = (b[0], usize::from(b[0] & 0x3F));
        match head {
            0x30 => {
                self.cc = vec![0; 0x40];
                self.cc_mode = 0;
            }
            0x34 => self.cc_mode = RX,
            0x36 => self.cc_mode = 0,
            0x3A => {
                assert_ne!(self.cc_mode, RX, "flushing needs the idle state");
                self.fifo.clear();
                self.overflow = false;
            }
            0x3B => self.loaded.clear(),
            0x3E => self.power = b[1],
            0x7F => {
                assert_eq!(usize::from(b[1]), b.len() - 2);
                self.loaded = b[2..].to_vec();
            }
            0x35 => {
                self.cc_mode = if self.stuck { 19 } else { 1 };
                self.air(Radio::Cc1101);
            }
            0xF5 => b[1] = self.cc_mode,
            0xF0 => b[1] = 0,
            0xF1 => b[1] = 0x14,
            0xF4 => b[1] = 0xC4,
            0xFB => b[1] = self.fifo.len() as u8 | u8::from(self.overflow) << 7,
            0xBF => b[1] = self.fifo.remove(0),
            0xFF => {
                let n = b.len() - 1;
                b[1..].copy_from_slice(&self.fifo[..n]);
                self.fifo.drain(..n);
            }
            0x80..=0xAE => b[1] = self.cc[address],
            _ => self.cc[address] = b[1],
        }
    }

    fn nrf24(&mut self, b: &mut [u8]) {
        let register = usize::from(b[0] & 0x1F);
        match b[0] {
            0x17 => b[1] = 0x10 | u8::from(self.payloads.is_empty()),
            // Channels 20 to 22 are busy.
            0x09 => b[1] = u8::from(self.enabled && (20..=22).contains(&self.nrf[5])),
            0x00..=0x1F => b[1] = self.nrf[register],
            0x2A | 0x30 => self.address = b[1..].to_vec(),
            0x27 => self.nrf[7] &= !b[1],
            0xA0 => self.loaded = b[1..].to_vec(),
            0x20..=0x3F => self.nrf[register] = b[1],
            0x61 => b[1..].copy_from_slice(&self.payloads.remove(0)),
            _ => {}
        }
    }
}

impl Lines for Bench {
    fn transfer(&mut self, radio: Radio, b: &mut [u8]) -> bool {
        self.sent.push((radio, b.to_vec()));
        if !self.present[radio as usize] {
            b.fill(self.idle);
            return true;
        }
        match radio {
            Radio::Lora => self.sx1262(b),
            Radio::Cc1101 => self.cc1101(b),
            Radio::Nrf24 => self.nrf24(b),
        }
        true
    }

    fn set(&mut self, line: Output, high: bool) {
        match line {
            Output::LoraReset => {
                if high && !self.reset {
                    self.registers = [0x14, 0x24];
                    self.lora_mode = 2;
                    (self.clock, self.calibrated) = (false, false);
                }
                self.reset = high;
            }
            Output::LoraReceive => self.receive = high,
            Output::Nrf24Enable => {
                self.enabled = high;
                if high && self.nrf[0] & 3 == 2 {
                    self.power = self.nrf[6] >> 1 & 3;
                    self.air(Radio::Nrf24);
                    self.nrf[7] |= u8::from(!self.stuck) << 5;
                }
            }
            #[cfg(feature = "transmit")]
            Output::LoraTransmit => self.transmit = high,
        }
    }

    fn get(&mut self, line: Input) -> bool {
        match line {
            Input::LoraBusy => !self.present[0],
            Input::LoraEvent => self.irq != 0,
            Input::Cc1101Event => !self.fifo.is_empty(),
        }
    }

    fn wait_us(&mut self, us: u32) {
        self.now += u64::from(us);
    }
}

#[derive(Debug, PartialEq)]
enum Got {
    Packet(Radio, u8, i16, i8, u8, Vec<u8>),
    Levels(Radio, Measure, u32, u16, Vec<i8>),
}

/// Run for `us` with 100 µs between steps, as the main loop would.
fn run(r: &mut Radios<Bench>, us: u64) -> (Vec<Got>, Vec<Radio>) {
    let (mut got, mut changed) = (Vec::new(), Vec::new());
    let end = r.lines().now + us;
    while r.lines().now < end {
        r.lines().now += 100;
        let now = r.lines().now;
        let c = r.step(now, &mut |m| {
            got.push(match m {
                Message::Packet { packet: p } => {
                    Got::Packet(p.radio, p.flags, p.rssi, p.snr, p.length, p.data.to_vec())
                }
                Message::Levels { levels: l } => Got::Levels(
                    l.radio,
                    l.measure,
                    l.first_khz,
                    l.step_khz,
                    l.values.iter().map(|v| *v as i8).collect(),
                ),
                other => panic!("{other:?}"),
            });
        });
        changed.extend(c);
    }
    (got, changed)
}

fn field(r: &mut Radios<Bench>, radio: Radio, f: u8) -> i32 {
    let now = r.lines().now;
    r.fields(radio, now).iter().find(|x| x.0 == f).unwrap().1
}

fn packets(got: Vec<Got>) -> Vec<Got> {
    got.into_iter()
        .filter(|g| matches!(g, Got::Packet(..)))
        .collect()
}

#[test]
fn the_radios_are_found_and_stay_off() {
    let mut r = Radios::new(Bench::all());
    let (got, changed) = run(&mut r, 1_000_000);
    assert_eq!(got, []);
    assert_eq!(changed, Radio::ALL, "each reported once");
    for radio in Radio::ALL {
        assert_eq!(field(&mut r, radio, f::PRESENT), 2);
        assert_eq!(field(&mut r, radio, f::MODE), mode::OFF);
    }
    let b = r.lines();
    assert!(!b.receive && !b.enabled && !b.transmit);
    assert_eq!(b.aired, []);
    assert_ne!(b.lora_mode, RX);
    assert_eq!((b.cc_mode, b.nrf[0]), (0, 0x08));
}

#[test]
fn nothing_answers_and_nothing_can_be_started() {
    let mut r = Radios::new(Bench::default());
    let (got, changed) = run(&mut r, 100_000);
    assert_eq!((got.len(), changed.len()), (0, 0));
    for radio in Radio::ALL {
        assert_eq!(field(&mut r, radio, f::MODES), 1);
        assert_eq!(r.set(radio, f::MODE, mode::LISTEN, 0), status::BUSY);
        assert_eq!(field(&mut r, radio, f::MODE), mode::OFF);
    }
    // Plugged in later, they are found without a restart.
    let now = r.lines().now;
    *r.lines() = Bench {
        now,
        ..Bench::all()
    };
    assert_eq!(run(&mut r, 6_000_000).1.len(), 3);
}

#[test]
fn a_broken_lora_clock_is_told_apart_from_an_absent_radio() {
    let mut r = Radios::new(Bench {
        clock_broken: true,
        ..Bench::all()
    });
    run(&mut r, 100_000);
    assert_eq!(field(&mut r, Radio::Lora, f::PRESENT), 1);
    assert_eq!(field(&mut r, Radio::Lora, f::MODES), 1);
}

#[test]
fn lora_packets_arrive_whole_or_with_their_true_length() {
    let mut r = Radios::new(Bench::all());
    run(&mut r, 100_000);
    assert_eq!(r.set(Radio::Lora, f::PRESET, 11, 0), status::OK);
    let now = r.lines().now;
    r.lines().sent.clear();
    assert_eq!(r.set(Radio::Lora, f::MODE, mode::LISTEN, now), status::OK);
    let b = r.lines();
    assert!(b.receive);
    assert_eq!(b.registers, [0x34, 0x44], "LoRaWAN");
    let sent = |b: &Bench, op| b.sent.iter().find(|x| x.1[0] == op).unwrap().1.clone();
    // 868.1 MHz in steps of 32 MHz / 2^25, and SF12 with long symbols.
    assert_eq!(sent(b, 0x86), [0x86, 0x36, 0x41, 0x99, 0x99]);
    assert_eq!(sent(b, 0x8B), [0x8B, 12, 4, 1, 1]);
    for (n, irq, flags) in [(5usize, 0x02, 0), (255, 0x42, DAMAGED)] {
        let packet: Vec<u8> = (0..n).map(|k| k as u8).collect();
        r.lines().lora_packet = packet.clone();
        r.lines().irq = irq;
        let data = packet[..n.min(PACKET_DATA)].to_vec();
        assert_eq!(
            packets(run(&mut r, 2_000).0),
            [Got::Packet(Radio::Lora, flags, -183, -30, n as u8, data)]
        );
    }
    // A damaged header alone is no packet.
    r.lines().irq = 0x20;
    assert_eq!(packets(run(&mut r, 2_000).0), []);
    assert_eq!(r.lines().irq, 0);
    let level = Got::Levels(Radio::Lora, Measure::Dbm, 868_100, 0, vec![-105]);
    assert!(run(&mut r, 300_000).0.contains(&level));
}

#[test]
fn cc1101_packets_are_split_and_an_overflow_is_counted() {
    let mut r = Radios::new(Bench::all());
    run(&mut r, 100_000);
    let now = r.lines().now;
    assert_eq!(r.set(Radio::Cc1101, f::MODE, mode::LISTEN, now), status::OK);
    let b = r.lines();
    // 433.92 MHz with a 26 MHz crystal.
    assert_eq!(b.cc[0x0D..0x10], [0x10, 0xB0, 0x71]);
    assert_eq!(b.cc[0x10..0x12], [0xCA, 0x83]);
    // Two packets in the buffer, the second one damaged.
    b.fifo = vec![2, 0xAA, 0xBB, 0xC4, 0x80, 1, 0xCC, 0x20, 0x00];
    assert_eq!(
        packets(run(&mut r, 2_000).0),
        [
            Got::Packet(Radio::Cc1101, 0, -208, NO_SNR, 2, vec![0xAA, 0xBB]),
            Got::Packet(Radio::Cc1101, DAMAGED, -116, NO_SNR, 1, vec![0xCC]),
        ]
    );
    r.lines().fifo = vec![9; 64];
    r.lines().overflow = true;
    let (got, changed) = run(&mut r, 2_000);
    assert_eq!((packets(got).len(), changed.len()), (0, 1));
    assert_eq!(field(&mut r, Radio::Cc1101, f::LOST), 1);
    assert_eq!(r.lines().cc_mode, RX, "listening again");
    // Calibrated once a minute without losing the setting.
    run(&mut r, 61_000_000);
    assert_eq!(field(&mut r, Radio::Cc1101, f::PRESENT), 2);
}

#[test]
fn nrf24_listens_on_the_decks_address_and_never_acknowledges() {
    let mut r = Radios::new(Bench::all());
    run(&mut r, 100_000);
    let now = r.lines().now;
    assert_eq!(r.set(Radio::Nrf24, f::PRESET, 2, now), status::OK);
    assert_eq!(r.set(Radio::Nrf24, f::MODE, mode::LISTEN, now), status::OK);
    let b = r.lines();
    let mut address = b.address.clone();
    address.reverse();
    assert_eq!(address, NRF24_ADDRESS);
    assert_eq!((b.nrf[1], b.nrf[5], b.nrf[6]), (0, 76, 0x20));
    assert_eq!((b.nrf[0], b.enabled), (0x0F, true));
    b.payloads = vec![[7; 32], [8; 32]];
    let got = run(&mut r, 2_000).0;
    assert_eq!(got.len(), 2, "no level while listening");
    assert_eq!(
        got[0],
        Got::Packet(Radio::Nrf24, 0, NO_RSSI, NO_SNR, 32, vec![7; 32])
    );
    assert_eq!(r.set(Radio::Nrf24, f::MODE, mode::OFF, now), status::OK);
    assert!(!r.lines().enabled);
}

#[test]
fn scans_cover_the_band() {
    let mut r = Radios::new(Bench::all());
    run(&mut r, 100_000);
    for radio in Radio::ALL {
        let now = r.lines().now;
        assert_eq!(r.set(radio, f::MODE, mode::SCAN, now), status::OK);
    }
    let got = run(&mut r, 3_000_000).0;
    let find = |radio, first| {
        got.iter()
            .find_map(|g| match g {
                Got::Levels(r, m, f, step, v) if *r == radio && *f == first => {
                    Some((*m, *step, v.clone()))
                }
                _ => None,
            })
            .unwrap()
    };
    let (m, step, v) = find(Radio::Lora, 863_000);
    assert_eq!((m, step, v), (Measure::Dbm, 100, vec![-105; 71]));
    let (m, step, v) = find(Radio::Cc1101, 433_000);
    assert_eq!((m, step, v), (Measure::Dbm, 50, vec![-104; 37]));
    let (m, step, v) = find(Radio::Nrf24, 2_400_000);
    assert_eq!((m, step, v.len()), (Measure::Busy, 1_000, 63));
    let busy: Vec<usize> = (0..63).filter(|k| v[*k] == 100).collect();
    assert_eq!(busy, [20, 21, 22]);
    assert_eq!(v.iter().map(|x| i32::from(*x)).sum::<i32>(), 300);
    assert_eq!(find(Radio::Nrf24, 2_463_000).2, [0; 63]);
}

#[test]
fn an_unplugged_radio_is_reported_and_comes_back_off() {
    let mut r = Radios::new(Bench::all());
    run(&mut r, 100_000);
    for (radio, idle) in Radio::ALL.into_iter().flat_map(|r| [(r, 0xFF), (r, 0)]) {
        let now = r.lines().now;
        assert_eq!(r.set(radio, f::MODE, mode::LISTEN, now), status::OK);
        r.lines().present[radio as usize] = false;
        r.lines().idle = idle;
        r.lines().fifo.clear();
        let got = packets(run(&mut r, 1_500_000).0);
        assert_eq!(field(&mut r, radio, f::PRESENT), 0, "{radio:?}");
        assert_eq!(field(&mut r, radio, f::MODE), mode::OFF);
        assert_eq!(got, [], "{radio:?} made up a packet");
        r.lines().present[radio as usize] = true;
        run(&mut r, 6_000_000);
        assert_eq!(field(&mut r, radio, f::PRESENT), 2, "{radio:?}");
        assert_eq!(field(&mut r, radio, f::MODE), mode::OFF);
    }
}

#[test]
fn settings_that_do_not_exist_are_refused() {
    let mut r = Radios::new(Bench::all());
    run(&mut r, 100_000);
    for (radio, f, v, want) in [
        (Radio::Lora, f::FREQUENCY, 433_920, status::INVALID),
        (Radio::Cc1101, f::FREQUENCY, 500_000, status::INVALID),
        (Radio::Cc1101, f::PRESET, 2, status::INVALID),
        (Radio::Nrf24, f::MODE, 3, status::INVALID),
        (Radio::Nrf24, f::LOST, 0, status::UNSUPPORTED),
        (Radio::Cc1101, f::FREQUENCY, 868_300, status::OK),
    ] {
        assert_eq!(r.set(radio, f, v, 0), want, "{radio:?} {f} {v}");
    }
}

#[cfg(feature = "transmit")]
mod sending {
    use super::*;
    use mv_deck_protocol::field::radio_rule as rule;
    use mv_deck_protocol::radio::SENT;

    /// Run with a host that is heard all the time.
    fn attended(r: &mut Radios<Bench>, us: u64) -> Vec<Got> {
        let mut got = Vec::new();
        for _ in 0..us / 100_000 {
            let now = r.lines().now;
            r.host_seen(now);
            got.extend(run(r, 100_000).0);
        }
        got
    }

    fn ready() -> Radios<Bench> {
        let mut r = Radios::new(Bench::all());
        run(&mut r, 100_000);
        r
    }

    fn set(r: &mut Radios<Bench>, radio: Radio, f: u8, v: i32) -> u8 {
        let now = r.lines().now;
        r.set(radio, f, v, now)
    }

    fn send(r: &mut Radios<Bench>, radio: Radio, data: &[u8]) -> u8 {
        let now = r.lines().now;
        r.send(radio, data, now)
    }

    #[test]
    fn each_radio_sends_once_at_the_chosen_power_and_listens_again() {
        let mut r = ready();
        for (radio, one, most) in [
            // Bit 7 marks the amplifier's strong setting.
            (Radio::Lora, 10, 22 | 0x80),
            (Radio::Cc1101, 0x34, 0xC0),
            (Radio::Nrf24, 0, 3),
        ] {
            assert_eq!(set(&mut r, radio, f::MODE, mode::LISTEN), status::OK);
            assert_eq!(send(&mut r, radio, b"hi"), status::UNSAFE, "not armed");
            assert_eq!(set(&mut r, radio, f::ARMED, 1), status::OK);
            for (percent, code) in [(1, one), (100, most)] {
                assert_eq!(set(&mut r, radio, f::POWER_PERCENT, percent), status::OK);
                r.lines().aired.clear();
                if field(&mut r, radio, f::RULE) != rule::PERMITTED {
                    assert_eq!(send(&mut r, radio, b"hi"), status::UNSAFE);
                    assert_eq!(set(&mut r, radio, f::ARMED, 2), status::OK);
                }
                assert_eq!(send(&mut r, radio, b"hi"), status::OK);
                assert_eq!(send(&mut r, radio, b"hi"), status::BUSY);
                assert_eq!(set(&mut r, radio, f::FREQUENCY, 0), status::BUSY);
                let sent: Vec<Got> = packets(attended(&mut r, 300_000));
                assert!(
                    matches!(&sent[..], [Got::Packet(_, SENT, _, _, 2, d)] if d == b"hi"),
                    "{sent:?}"
                );
                let b = r.lines();
                assert_eq!(b.aired.len(), 1);
                let (who, power, data) = &b.aired[0];
                assert_eq!((*who, *power, &data[..2]), (radio, code, &b"hi"[..]));
                assert!(!b.transmit);
            }
            assert_eq!(field(&mut r, radio, f::SENT), 2);
            assert_eq!(field(&mut r, radio, f::MODE), mode::LISTEN);
        }
        let b = r.lines();
        assert!(b.receive && b.enabled);
        assert_eq!((b.lora_mode, b.cc_mode, b.nrf[0]), (RX, RX, 0x0F));
        let mut address = b.address.clone();
        address.reverse();
        assert_eq!(address, NRF24_ADDRESS);
    }

    #[test]
    fn one_radio_is_armed_and_not_without_a_host() {
        let mut r = ready();
        assert_eq!(field(&mut r, Radio::Lora, f::ARMED), 0, "at the start");
        assert_eq!(field(&mut r, Radio::Lora, f::POWER_PERCENT), 1);
        assert_eq!(field(&mut r, Radio::Lora, f::POWER), 200);
        assert_eq!(set(&mut r, Radio::Lora, f::ARMED, 1), status::OK);
        assert_eq!(set(&mut r, Radio::Cc1101, f::ARMED, 1), status::OK);
        assert_eq!(field(&mut r, Radio::Lora, f::ARMED), 0);
        attended(&mut r, 5_000_000);
        assert_eq!(field(&mut r, Radio::Cc1101, f::ARMED), 1);
        run(&mut r, 1_200_000);
        assert_eq!(field(&mut r, Radio::Cc1101, f::ARMED), 0, "no host");
        // SF12: the host goes away while the packet is on the air.
        assert_eq!(set(&mut r, Radio::Lora, f::PRESET, 5), status::OK);
        assert_eq!(set(&mut r, Radio::Lora, f::ARMED, 1), status::OK);
        assert_eq!(send(&mut r, Radio::Lora, &[7; 60]), status::OK);
        assert!(r.lines().transmit);
        run(&mut r, 1_200_000);
        assert!(!r.lines().transmit);
        assert_eq!(r.lines().lora_mode, 2);
        assert_eq!(field(&mut r, Radio::Lora, f::SENT), 0);
        // Forgotten for five minutes.
        assert_eq!(set(&mut r, Radio::Lora, f::ARMED, 1), status::OK);
        attended(&mut r, 301_000_000);
        assert_eq!(field(&mut r, Radio::Lora, f::ARMED), 0);
    }

    #[test]
    fn outside_the_limits_every_new_setting_has_to_be_confirmed() {
        let mut r = ready();
        for (radio, fld, v, why) in [
            (Radio::Lora, f::FREQUENCY, 915_000, rule::BAND),
            (Radio::Lora, f::POWER_PERCENT, 100, rule::POWER),
            (Radio::Cc1101, f::FREQUENCY, 315_000, rule::BAND),
            (Radio::Nrf24, f::FREQUENCY, 2_500_000, rule::BAND),
        ] {
            let before = field(&mut r, radio, fld);
            assert_eq!(set(&mut r, radio, f::ARMED, 2), status::UNSAFE, "first 1");
            assert_eq!(set(&mut r, radio, f::ARMED, 1), status::OK);
            assert_eq!(set(&mut r, radio, fld, v), status::OK);
            assert_eq!(field(&mut r, radio, f::RULE), why);
            assert_eq!(send(&mut r, radio, b"x"), status::UNSAFE);
            assert_eq!(set(&mut r, radio, f::ARMED, 2), status::OK);
            assert_eq!(send(&mut r, radio, b"x"), status::OK);
            attended(&mut r, 300_000);
            assert_eq!(field(&mut r, radio, f::ARMED), 2, "for the next packet");
            // The same value again also counts as a change.
            assert_eq!(set(&mut r, radio, fld, v), status::OK);
            assert_eq!(field(&mut r, radio, f::ARMED), 1);
            assert_eq!(set(&mut r, radio, fld, before), status::OK);
            assert_eq!(set(&mut r, radio, f::ARMED, 0), status::OK);
        }
        assert_eq!(r.lines().aired.len(), 4);
    }

    #[test]
    fn some_settings_are_never_sent() {
        let mut r = ready();
        for (radio, fld, v) in [
            (Radio::Lora, f::PRESET, 7),
            (Radio::Cc1101, f::FREQUENCY, 390_000),
            (Radio::Cc1101, f::FREQUENCY, 406_050),
        ] {
            let before = field(&mut r, radio, fld);
            assert_eq!(set(&mut r, radio, f::ARMED, 1), status::OK);
            assert_eq!(set(&mut r, radio, fld, v), status::OK);
            assert_eq!(field(&mut r, radio, f::RULE), rule::NEVER);
            assert_eq!(field(&mut r, radio, f::POWER), i32::MIN);
            assert_eq!(set(&mut r, radio, f::ARMED, 2), status::INVALID);
            assert_eq!(send(&mut r, radio, b"x"), status::INVALID);
            assert_eq!(set(&mut r, radio, f::ARMED, 0), status::OK);
            assert_eq!(set(&mut r, radio, f::ARMED, 1), status::INVALID);
            assert_eq!(set(&mut r, radio, fld, before), status::OK);
        }
        assert_eq!(set(&mut r, Radio::Nrf24, f::ARMED, 1), status::OK);
        for data in [&[][..], &[0; 33]] {
            assert_eq!(send(&mut r, Radio::Nrf24, data), status::INVALID);
        }
        for v in [0, 101, -1] {
            let st = set(&mut r, Radio::Lora, f::POWER_PERCENT, v);
            assert_eq!(st, status::INVALID);
        }
        assert_eq!(r.lines().aired, []);
    }

    #[test]
    fn the_time_on_the_air_runs_out() {
        let mut r = ready();
        assert_eq!(set(&mut r, Radio::Lora, f::PRESET, 5), status::OK);
        assert_eq!(set(&mut r, Radio::Lora, f::ARMED, 1), status::OK);
        let mut sent = 0;
        while send(&mut r, Radio::Lora, b"MV-DECK 1") == status::OK {
            attended(&mut r, 1_300_000);
            sent += 1;
        }
        assert_eq!(sent, 3, "of 0.99 s each");
        assert_eq!(r.lines().aired.len(), 3);
        assert!(field(&mut r, Radio::Lora, f::AIR_LEFT) < 991);
        assert_eq!(field(&mut r, Radio::Lora, f::ARMED), 1);
        attended(&mut r, 130_000_000);
        assert_eq!(send(&mut r, Radio::Lora, b"MV-DECK 1"), status::OK);
    }

    #[test]
    fn a_radio_that_never_finishes_is_stopped() {
        for radio in Radio::ALL {
            let mut r = ready();
            r.lines().stuck = true;
            assert_eq!(set(&mut r, radio, f::ARMED, 1), status::OK);
            assert_eq!(send(&mut r, radio, b"hi"), status::OK);
            let got = packets(attended(&mut r, 400_000));
            assert_eq!(got, [], "{radio:?} claimed a packet");
            assert_eq!(field(&mut r, radio, f::ARMED), 0);
            assert_eq!(field(&mut r, radio, f::SENT), 0);
            let b = r.lines();
            assert!(!b.transmit && !b.enabled);
            assert_ne!(b.cc_mode, 19);
            assert_ne!(b.lora_mode, 6);
        }
    }

    #[test]
    fn an_unplugged_radio_does_not_stay_armed() {
        let mut r = ready();
        assert_eq!(set(&mut r, Radio::Lora, f::ARMED, 1), status::OK);
        r.lines().present[0] = false;
        assert_eq!(send(&mut r, Radio::Lora, b"hi"), status::BUSY);
        assert_eq!(field(&mut r, Radio::Lora, f::ARMED), 0);
        assert!(!r.lines().transmit);
    }
}
