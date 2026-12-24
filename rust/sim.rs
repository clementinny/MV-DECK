//! A deterministic simulated controller that speaks the real wire format.
//!
//! Every value it produces is synthetic and marked with
//! [`Calibration::Synthetic`]. It exists so the host software, the protocol
//! and the user interface can be exercised before hardware is available.
use crate::protocol::radio::{
    Levels, Measure, Packet, Radio, DAMAGED, NO_RSSI, NO_SNR, NRF24_LENGTH, SENT,
};
use crate::protocol::transmit::{
    airtime_us, longest, power_cdbm, rule, Air, TRANSMIT_POWER_PERCENT,
};
use crate::protocol::{
    can, capability, channel, clock, command, field, infrared, level, module, nfc, onair, power,
    state_flag, status, subsystem, Calibration, Deframer, Device, Frame, Message, Quality, Unit,
    WireMotion, MAX_PAYLOAD,
};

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

/// Status and environment period.
pub const STATE_PERIOD_US: u64 = 1_000_000;
/// Distance period.
pub const RANGE_PERIOD_US: u64 = 200_000;

/// Limits the simulated controller reports about itself. They follow the
/// design targets where there are any, and describe only the simulator.
pub mod sim_limits {
    pub const DC_VOLTAGE_MIN_UV: i32 = 0;
    /// Maxima and steps follow the MVZ-PSU-A1 design targets (HW-08), so the
    /// app behaves as it will with the board.
    pub const DC_VOLTAGE_MAX_UV: i32 = 12_000_000;
    pub const DC_VOLTAGE_STEP_UV: i32 = 10_000;
    pub const DC_CURRENT_MIN_UA: i32 = 0;
    pub const DC_CURRENT_MAX_UA: i32 = 1_000_000;
    pub const DC_CURRENT_STEP_UA: i32 = 10_000;
    /// Frequencies in centihertz.
    pub const GEN_FREQ_MIN: i32 = 100;
    pub const GEN_FREQ_MAX: i32 = 100_000_000;
    pub const GEN_FREQ_STEP: i32 = 10;
    /// Sine, triangle and square.
    pub const GEN_WAVEFORMS: i32 = 0b111;
    /// Nominal sine and triangle level, as the AD9833 module reports it.
    pub const GEN_AMPLITUDE_UVPP: i32 = 612_000;
    pub const GEN_OFFSET_UV: i32 = 344_000;
    /// RF generator range in kHz and nominal levels in 0.01 dBm, as the
    /// ADF4351 data sheet gives them. Not measured.
    pub const RF_MIN_KHZ: i32 = 35_000;
    pub const RF_MAX_KHZ: i32 = 4_400_000;
    pub const RF_STEP_KHZ: i32 = 1;
    pub const RF_LEVELS_CDBM: [i32; 4] = [-400, -100, 200, 500];
    /// Every multimeter function in the specification, and off.
    pub const METER_FUNCTIONS: i32 = 0b1_1111_1111;
}

/// What hangs on the simulated DC supply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Load {
    /// Switches between 10 Ω and 4 Ω every 8 s, so both constant-voltage and
    /// constant-current operation appear.
    #[default]
    Changing,
    /// 47 Ω.
    Resistor,
    /// A red one with 100 Ω in series.
    Led,
    /// A small filament lamp, whose resistance rises as it warms up.
    Lamp,
}

impl Load {
    /// Current at this voltage, A.
    fn amps(self, v: f64, t_us: u64) -> f64 {
        match self {
            Self::Changing if (t_us / 8_000_000).is_multiple_of(2) => v / 10.0,
            Self::Changing => v / 4.0,
            Self::Resistor => v / 47.0,
            Self::Led => 0.05 * ((v - 1.9) / 0.05).exp().ln_1p() / 100.0,
            Self::Lamp => 0.08 * v.max(0.0).powf(0.55),
        }
    }
}

/// The simulated DC supply: a regulator into a [`Load`].
#[derive(Clone, Copy, Debug, PartialEq)]
struct Psu {
    output: bool,
    v_set: i32,
    i_set: i32,
    protection: i32,
    mode: i32,
    v_out: f64,
    i_out: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Gen {
    output: bool,
    freq: i32,
    waveform: i32,
    phase: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rf {
    output: bool,
    khz: i32,
    level: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fm {
    on: bool,
    khz: i32,
    percent: i32,
    shielded: bool,
}

/// Transport faults applied to the next frames the device emits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    /// Flip one bit in each of the next N frames.
    pub corrupt: u32,
    /// Do not send the next N frames; their sequence numbers are used.
    pub drop: u32,
}

/// What the simulator says it can do.
pub const CAPABILITIES: u32 = capability::STATUS
    | capability::SAMPLES
    | capability::REPORTS
    | capability::DC_SUPPLY
    | capability::GENERATOR
    | capability::RF_GENERATOR
    | capability::MULTIMETER
    | capability::MODULES
    | capability::CAN
    | capability::POWER
    | capability::RADIO
    | capability::MOTION
    | capability::FM_TRANSMITTER
    | capability::CLOCK
    | capability::INFRARED
    | capability::NFC
    | capability::UPDATE
    | capability::HAPTIC
    | capability::LIGHTS;

/// Internal marker for a protection trip queued with the requests.
const TRIP: u8 = 0xFF;
/// Internal marker: report the power board again.
const POWER_CHANGED: u8 = 0xFE;
/// Module id of the distance sensor, the one that can be unplugged.
const UNPLUGGABLE: u8 = 16;
/// The simulated CAN bus: its bit rate code, and how often it is looked at.
pub const CAN_BUS_RATE: i32 = can::DEFAULT_RATE as i32;
const CAN_US: u64 = 20_000;
/// Made-up traffic: identifier, 29-bit, and period in steps of [`CAN_US`].
/// The identifiers and the data mean nothing.
const CAN_TRAFFIC: [(u32, bool, u64); 8] = [
    (0x0C1, false, 1),
    (0x120, false, 1),
    (0x1A4, false, 2),
    (0x2F0, false, 5),
    (0x3E8, false, 10),
    (0x5D2, false, 50),
    (0x18FE_F100, true, 5),
    (0x18FF_5027, true, 25),
];
/// The simulated radios are looked at this often.
const RADIO_US: u64 = 100_000;
/// Made-up nodes, one per radio: frequency in kHz, steps of [`RADIO_US`]
/// between packets, and signal strength in dBm. They use the first preset.
const NODES: [(i32, u64, i16); 3] = [(868_100, 25, -88), (433_920, 17, -71), (2_476_000, 10, -60)];
/// Between two module checks, as in the firmware.
const MODULE_US: u64 = 50_000;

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
    next_state_us: u64,
    next_range_us: u64,
    incoming: Deframer,
    requests: Vec<(u16, u8, Vec<u8>)>,
    psu: Psu,
    gen: Gen,
    rf: Rf,
    fm: Fm,
    /// Until then the cut-off's cause persists.
    unsafe_until_us: u64,
    unplugged: bool,
    /// Module being checked next, while a check runs.
    checking: Option<usize>,
    next_module_us: u64,
    seen: [i32; module::ALL.len()],
    /// Selected multimeter function.
    meter: i32,
    /// Device time of the last valid frame from the host.
    last_host_us: u64,
    can: Can,
    /// Never while the CAN listener is off.
    next_can_us: u64,
    radios: [RadioState; 3],
    next_radio_us: u64,
    /// The packet on the air, and when it ends.
    sending: Option<(Radio, u64, Vec<u8>)>,
    battery: Battery,
    /// Its voltage in µV; it moves towards where the state wants it.
    pub load: Load,
    pub walk: bool,
    battery_uv: i32,
    /// Battery readings in a row above its limit, with the output on.
    heavy: u8,
    next_battery_us: u64,
    next_motion_us: u64,
    /// The clock's time in µs since 1970 when the device started.
    clock_us: i64,
    next_clock_us: u64,
    listens: bool,
    /// When somebody presses a made-up remote control next.
    next_infrared_us: u64,
    pressed: u8,
    reads_tags: bool,
    /// When a made-up tag comes or goes next, how many came, and whether one
    /// lies there.
    next_tag_us: u64,
    tags: u8,
    tag_here: bool,
    /// The version of its program.
    firmware: [u8; 3],
    update: crate::simupdate::Taker,
    /// Lets the next new program crash at its start.
    pub next_program_fails: bool,
    restart: bool,
    /// What the motor would have done last, newest first: effect, strength.
    pub shaken: Vec<(u8, u8)>,
    lights: crate::protocol::lights::Wish,
    /// The deck's screen has power. Nothing real is switched.
    screen: bool,
}

const MOTION_US: u64 = 50_000;
const INFRARED_US: u64 = 3_000_000;
/// A made-up tag lies there as long as none does.
const TAG_US: u64 = 2_000_000;
/// The simulated deck rests for a while and is then tilted and turned.
const MOTION_REST_S: f64 = 8.0;
const MOTION_CYCLE_S: f64 = 24.0;

/// The simulated battery, one step further with every press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Battery {
    Normal,
    Empty,
    Charging,
    /// The charger is there, but the cells are too cold.
    Cold,
    /// Charged, and carried by the charger.
    Full,
}

impl Battery {
    /// Voltage it settles at, and current out of it.
    fn target(self) -> (i32, i32) {
        match self {
            Self::Normal => (7_620_000, 1_400_000),
            Self::Empty => (6_520_000, 1_650_000),
            Self::Charging => (7_900_000, -900_000),
            Self::Cold => (7_850_000, 0),
            Self::Full => (8_380_000, 0),
        }
    }
}
const BATTERY_US: u64 = 500_000;

/// One simulated radio's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RadioState {
    mode: i32,
    khz: i32,
    preset: i32,
    armed: bool,
    /// Also outside the licence-free limits.
    confirmed: bool,
    percent: i32,
    sent: i32,
    air: Air,
}

impl RadioState {
    fn power(&self, radio: Radio) -> Option<i32> {
        power_cdbm(radio, self.khz, self.preset, self.percent)
    }

    fn rule(&self, radio: Radio) -> i32 {
        rule(radio, self.khz, self.preset, self.percent)
    }
}

const fn radio_off(khz: i32) -> RadioState {
    RadioState {
        mode: field::radio_mode::OFF,
        khz,
        preset: 0,
        armed: false,
        confirmed: false,
        percent: TRANSMIT_POWER_PERCENT as i32,
        sent: 0,
        air: Air::new(0),
    }
}
const RADIOS_OFF: [RadioState; 3] = [
    radio_off(NODES[0].0),
    radio_off(NODES[1].0),
    radio_off(NODES[2].0),
];

/// The simulated CAN listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Can {
    listen: bool,
    rate: i32,
    errors: i32,
}

const CAN_OFF: Can = Can {
    listen: false,
    rate: can::DEFAULT_RATE as i32,
    errors: 0,
};

const PSU_OFF: Psu = Psu {
    output: false,
    v_set: 0,
    i_set: 100_000,
    protection: 0,
    mode: 0,
    v_out: 0.0,
    i_out: 0.0,
};
const GEN_OFF: Gen = Gen {
    output: false,
    freq: 100_000,
    waveform: field::waveform::SINE,
    phase: 0,
};

const FM_OFF: Fm = Fm {
    on: false,
    khz: 91_000,
    percent: 1,
    shielded: false,
};

const RF_OFF: Rf = Rf {
    output: false,
    khz: 433_920,
    level: 0,
};

/// While the DC or RF output is on, the controller switches it off when no
/// host frame has arrived for this long (protocol P-06).
pub const LINK_TIMEOUT_US: u64 = 1_000_000;

/// Upwards in the sensor's axes, and the angle turned to the right, in
/// radians, `t` seconds after the start.
fn pose(t: f64) -> ([f64; 3], f64) {
    let part = ((t % MOTION_CYCLE_S - MOTION_REST_S) / (MOTION_CYCLE_S - MOTION_REST_S)).max(0.0);
    let swell = (part * std::f64::consts::PI).sin().powi(2);
    let side = (0.6 + 22.0 * swell * (part * std::f64::consts::TAU).sin()).to_radians();
    let near = (0.3 + 9.0 * swell).to_radians();
    let up = [-side.tan(), near.tan(), 1.0];
    let turned = (40.0 * swell).to_radians();
    (crate::motion::unit(up).unwrap_or([0.0, 0.0, 1.0]), turned)
}

/// What the motion sensor would send at this moment, with noise and a small
/// zero error of its gyroscope.
fn motion_at(us: u64) -> WireMotion {
    const STEP: f64 = 0.01;
    let t = us as f64 / 1e6;
    let ((up, turned), (next, turned_next)) = (pose(t), pose(t + STEP));
    let change = [0, 1, 2].map(|k| (next[k] - up[k]) / STEP);
    let lean = crate::motion::cross(change, up);
    let turn = (turned_next - turned) / STEP;
    // Not the simulator's own noise source, so that the other values stay as
    // they were before there was a motion sensor.
    let mut seed = us | 1;
    let mut noise = |most: f64| {
        seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(11);
        ((seed >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 2.0 * most
    };
    let zero = [0.8, -0.5, 0.3];
    WireMotion {
        quality: Quality::Valid,
        calibration: Calibration::Synthetic,
        acceleration: up.map(|v| (v * 1e3 + noise(4.0)).round() as i16),
        rotation: [0, 1, 2].map(|k| {
            let w = (lean[k] - turn * up[k]).to_degrees() + zero[k] + noise(0.1);
            (w * f64::from(WireMotion::PER_DEGREE)).round() as i16
        }),
    }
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
            next_state_us: STATE_PERIOD_US,
            next_range_us: RANGE_PERIOD_US,
            incoming: Deframer::default(),
            requests: Vec::new(),
            psu: PSU_OFF,
            gen: GEN_OFF,
            rf: RF_OFF,
            fm: FM_OFF,
            unsafe_until_us: 0,
            unplugged: false,
            checking: Some(0),
            next_module_us: MODULE_US,
            seen: [0; module::ALL.len()],
            meter: field::meter_function::OFF,
            last_host_us: 0,
            can: CAN_OFF,
            next_can_us: u64::MAX,
            radios: RADIOS_OFF,
            next_radio_us: RADIO_US,
            sending: None,
            battery: Battery::Normal,
            load: Load::default(),
            walk: false,
            battery_uv: Battery::Normal.target().0,
            heavy: 0,
            next_battery_us: BATTERY_US,
            next_motion_us: MOTION_US,
            clock_us: (clock::EPOCH + i64::from(clock::PLAUSIBLE)) * 1_000_000,
            next_clock_us: 1_000_000,
            listens: false,
            next_infrared_us: u64::MAX,
            pressed: 0,
            reads_tags: false,
            next_tag_us: u64::MAX,
            tags: 0,
            tag_here: false,
            firmware: [0, 1, 0],
            update: Default::default(),
            next_program_fails: false,
            restart: false,
            shaken: Vec::new(),
            lights: Default::default(),
            screen: true,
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
        // The clock has its own battery and goes on.
        let time = self.clock_us + self.now_us as i64;
        self.now_us = 0;
        self.set_clock(time);
        self.next_sample_us = SAMPLE_PERIOD_US;
        self.next_heartbeat_us = HEARTBEAT_PERIOD_US;
        self.next_hello_us = 0;
        self.next_state_us = STATE_PERIOD_US;
        self.next_range_us = RANGE_PERIOD_US;
        self.checking = Some(0);
        self.next_module_us = MODULE_US;
        self.next_battery_us = BATTERY_US;
        self.next_motion_us = MOTION_US;
        self.seen = [0; module::ALL.len()];
        self.requests.clear();
        self.psu = PSU_OFF;
        self.gen = GEN_OFF;
        self.rf = RF_OFF;
        self.meter = field::meter_function::OFF;
        self.can = CAN_OFF;
        self.next_can_us = u64::MAX;
        self.radios = RADIOS_OFF;
        self.next_radio_us = RADIO_US;
        self.sending = None;
        self.restart = false;
        self.screen = true;
        let fails = std::mem::take(&mut self.next_program_fails);
        self.firmware = self.update.started(self.firmware, fails);
    }

    /// The controller wants to restart by itself. Whoever keeps its time
    /// then calls [`Self::reboot`] and counts from zero.
    pub fn take_restart(&mut self) -> bool {
        std::mem::take(&mut self.restart)
    }

    /// No output is on and no radio is armed.
    fn quiet(&self) -> bool {
        let armed = |r: &Radio| {
            let f = self.fields_of(r.subsystem());
            f.iter().any(|x| x.0 == field::radio::ARMED && x.1 > 0)
        };
        !(self.psu.output || self.gen.output || self.rf.output || self.fm.on)
            && !Radio::ALL.iter().any(armed)
    }

    /// Bytes from the host. REQUEST frames are answered on the next
    /// [`advance`](Self::advance); everything else is ignored.
    pub fn receive(&mut self, bytes: &[u8]) {
        let requests = &mut self.requests;
        let mut seen = false;
        self.incoming.push(bytes, |r| {
            if let Ok(f) = r {
                seen = true;
                if let Message::Request {
                    correlation,
                    command,
                    args,
                } = f.message
                {
                    requests.push((correlation, command, args));
                }
            }
        });
        if seen {
            self.last_host_us = self.now_us;
        }
    }

    /// Latch an over-current trip and switch the simulated output off.
    pub fn trip_protection(&mut self) {
        self.psu.protection |= field::protection::OVER_CURRENT;
        self.psu.output = false;
        self.requests.push((u16::MAX, TRIP, Vec::new()));
    }

    /// The independent cut-off disconnects the output. Its cause lasts 3 s,
    /// and until then the latch cannot be cleared.
    pub fn trip_cutoff(&mut self) {
        self.psu.protection |= field::protection::SAFETY_CUTOFF;
        self.psu.output = false;
        self.unsafe_until_us = self.now_us + 3_000_000;
        self.requests.push((u16::MAX, TRIP, Vec::new()));
    }

    /// Unplug the distance sensor, or plug it back in. The next check of the
    /// modules notices.
    pub fn toggle_module(&mut self) {
        self.unplugged = !self.unplugged;
    }

    pub fn next_battery(&mut self) {
        self.battery = match self.battery {
            Battery::Normal => Battery::Empty,
            Battery::Empty => Battery::Charging,
            Battery::Charging => Battery::Cold,
            Battery::Cold => Battery::Full,
            Battery::Full => Battery::Normal,
        };
        self.requests.push((u16::MAX, POWER_CHANGED, Vec::new()));
    }

    /// What a check of module `k` finds: the parts drawn in revision P03
    /// answer, the ones decided for later are not fitted.
    fn check_module(&self, k: usize) -> i32 {
        use module::status::*;
        let m = &module::ALL[k];
        let identity = match m.id {
            7 => Some(0x06),
            8 => Some(0x2260),
            11 => Some(0x70),
            14 => Some(0xE0),
            UNPLUGGABLE => Some(0xEE),
            _ => None,
        };
        if !m.drawn || (m.id == UNPLUGGABLE && self.unplugged) {
            return module::pack(MISSING, None);
        }
        let identified = identity.is_some() && m.id != 7;
        module::pack(if identified { FOUND } else { ANSWERS }, identity)
    }

    /// The simulated battery's current: the deck, and the supply's output.
    fn battery_ua(&self) -> i32 {
        let (_, deck) = self.battery.target();
        let taken = self.output_uw() * 100 / power::EFFICIENCY;
        deck + (taken * 1_000_000 / i64::from(self.battery_uv.max(1))) as i32
    }

    fn too_much(&self, uv: i32, ua: i32) -> bool {
        power::too_much(uv, ua, self.power_max_mw())
    }

    /// What the DC supply gives, µW.
    fn output_uw(&self) -> i64 {
        (self.psu.v_out * self.psu.i_out / 1e6) as i64
    }

    fn power_max_mw(&self) -> i32 {
        let battery = (self.battery_uv, self.battery_ua());
        power::for_output_mw(battery, self.output_uw())
    }

    fn dc_fields(&self) -> [(u8, i32, bool); 12] {
        use field::dc;
        use sim_limits::*;
        let p = &self.psu;
        [
            (dc::OUTPUT, i32::from(p.output), true),
            (dc::VOLTAGE_SET, p.v_set, true),
            (dc::CURRENT_SET, p.i_set, true),
            (dc::MODE, p.mode, false),
            (dc::PROTECTION, p.protection, true),
            (dc::VOLTAGE_MIN, DC_VOLTAGE_MIN_UV, false),
            (dc::VOLTAGE_MAX, DC_VOLTAGE_MAX_UV, false),
            (dc::VOLTAGE_STEP, DC_VOLTAGE_STEP_UV, false),
            (dc::CURRENT_MIN, DC_CURRENT_MIN_UA, false),
            (dc::CURRENT_MAX, DC_CURRENT_MAX_UA, false),
            (dc::CURRENT_STEP, DC_CURRENT_STEP_UA, false),
            (dc::POWER_MAX, self.power_max_mw(), false),
        ]
    }

    fn gen_fields(&self) -> [(u8, i32, bool); 10] {
        use field::generator as g;
        use sim_limits::*;
        let square = self.gen.waveform == field::waveform::SQUARE;
        [
            (g::OUTPUT, i32::from(self.gen.output), true),
            (g::FREQUENCY, self.gen.freq, true),
            (g::WAVEFORM, self.gen.waveform, true),
            (g::PHASE, self.gen.phase, true),
            (
                g::AMPLITUDE,
                if square { -1 } else { GEN_AMPLITUDE_UVPP },
                false,
            ),
            (g::OFFSET, if square { -1 } else { GEN_OFFSET_UV }, false),
            (g::FREQUENCY_MIN, GEN_FREQ_MIN, false),
            (g::FREQUENCY_MAX, GEN_FREQ_MAX, false),
            (g::FREQUENCY_STEP, GEN_FREQ_STEP, false),
            (g::WAVEFORMS, GEN_WAVEFORMS, false),
        ]
    }

    fn rf_fields(&self) -> Vec<(u8, i32, bool)> {
        use field::rf;
        use sim_limits::*;
        let mut v = vec![
            (rf::OUTPUT, i32::from(self.rf.output), true),
            (rf::FREQUENCY, self.rf.khz, true),
            (rf::LEVEL, self.rf.level, true),
            (rf::LOCKED, i32::from(self.rf.output), false),
            (rf::FREQUENCY_MIN, RF_MIN_KHZ, false),
            (rf::FREQUENCY_MAX, RF_MAX_KHZ, false),
            (rf::FREQUENCY_STEP, RF_STEP_KHZ, false),
            (rf::LEVELS, (1 << RF_LEVELS_CDBM.len()) - 1, false),
        ];
        for (k, p) in RF_LEVELS_CDBM.iter().enumerate() {
            v.push((rf::LEVEL_POWER + k as u8, *p, false));
        }
        v
    }

    /// Every field of a subsystem; empty when there is no such subsystem.
    fn fields_of(&self, sub: u8) -> Vec<(u8, i32, bool)> {
        use field::meter;
        match sub {
            subsystem::DC_SUPPLY => self.dc_fields().to_vec(),
            subsystem::GENERATOR => self.gen_fields().to_vec(),
            subsystem::RF_GENERATOR => self.rf_fields(),
            subsystem::UPDATE => self.update.fields(),
            subsystem::HAPTIC => vec![(field::haptic::PRESENT, 1, false)],
            subsystem::LIGHTS => {
                use field::lights as f;
                [f::EFFECT, f::COLOUR, f::BRIGHTNESS, f::SPEED]
                    .map(|x| (x, self.lights.get(x).unwrap_or(0), true))
                    .into()
            }
            subsystem::NFC => vec![
                (field::nfc::PRESENT, 1, false),
                (field::nfc::READ, self.reads_tags.into(), true),
                (
                    field::nfc::TAG,
                    if self.tag_here { self.tags.into() } else { 0 },
                    false,
                ),
            ],
            subsystem::INFRARED => vec![
                (field::infrared::LISTEN, self.listens.into(), true),
                (field::infrared::SENDING, 0, false),
            ],
            subsystem::CLOCK => {
                use field::clock as c;
                let s = (self.clock_us + self.now_us as i64).div_euclid(1_000_000) - clock::EPOCH;
                vec![
                    (c::STATUS, field::clock_status::RUNS, false),
                    (c::TIME, i32::try_from(s).unwrap_or(0), true),
                    (c::TEMPERATURE, 25_250, false),
                ]
            }
            subsystem::FM_TRANSMITTER => {
                use field::fm as f;
                let s = self.fm;
                // Made-up music at its input.
                let beat = (self.now_us / 250_000 % 4) as i32;
                vec![
                    (f::PRESENT, 1, false),
                    (f::FREQUENCY, s.khz, true),
                    (f::PERCENT, s.percent, true),
                    (f::LEVEL, onair::level(s.percent).into(), false),
                    (f::SHIELDED, s.shielded.into(), true),
                    (f::ON, s.on.into(), true),
                    (f::AUDIO, if s.on { -14 + beat * 2 } else { -128 }, false),
                    (f::TOO_LOUD, 0, false),
                    (f::FREQUENCY_MIN, onair::MIN_KHZ, false),
                    (f::FREQUENCY_MAX, onair::MAX_KHZ, false),
                    (f::FREQUENCY_STEP, onair::STEP_KHZ, false),
                ]
            }
            subsystem::MULTIMETER => {
                let (lo, hi) = crate::protocol::meter::design_range(self.meter).unwrap_or((0, 0));
                // The range first: a new function never shows an old range.
                vec![
                    (meter::RANGE_MIN, lo, false),
                    (meter::RANGE_MAX, hi, false),
                    (
                        meter::OPEN_READS,
                        if self.meter == field::meter_function::DC_VOLTAGE {
                            crate::protocol::meter::OPEN_VOLTAGE_UV
                        } else {
                            0
                        },
                        false,
                    ),
                    (meter::STATUS, field::meter_status::READY, false),
                    (meter::RANGE, 0, false),
                    (meter::FUNCTION, self.meter, true),
                    (meter::FUNCTIONS, sim_limits::METER_FUNCTIONS, false),
                ]
            }
            subsystem::CAN => {
                use field::can as c;
                vec![
                    (c::LISTEN, i32::from(self.can.listen), true),
                    (c::BIT_RATE, self.can.rate, true),
                    (c::LOST, 0, false),
                    (c::ERRORS, self.can.errors, false),
                    (c::BIT_RATES, (1 << can::BIT_RATES.len()) - 1, false),
                ]
            }
            subsystem::POWER => {
                use field::power as p;
                use power::{charge, charger};
                let (external, state, notes) = match self.battery {
                    Battery::Normal | Battery::Empty => (0, charge::NONE, 0),
                    Battery::Charging => (1, charge::FAST, charger::AT_LIMIT),
                    Battery::Cold => (1, charge::NONE, charger::COLD),
                    Battery::Full => (1, charge::DONE, 0),
                };
                vec![
                    (p::EXTERNAL, external, false),
                    (p::CHARGE, state, false),
                    (p::CHARGER, notes, false),
                    // There is nothing here that could be switched off.
                    (p::OFF_IN, 0, false),
                    (p::SCREEN, self.screen.into(), true),
                    (p::BOARD, 1, false),
                ]
            }
            subsystem::LORA | subsystem::CC1101 | subsystem::NRF24 => {
                use field::radio as f;
                let radio = Radio::from_subsystem(sub).expect("one of the three");
                let (lo, hi, step) = radio.range();
                let s = self.radios[radio as usize];
                vec![
                    (f::FREQUENCY_MIN, lo, false),
                    (f::FREQUENCY_MAX, hi, false),
                    (f::FREQUENCY_STEP, step, false),
                    (f::PRESETS, (1 << radio.presets().len()) - 1, false),
                    (f::MODES, 0b111, false),
                    (f::FREQUENCY, s.khz, true),
                    (f::PRESET, s.preset, true),
                    (f::LOST, 0, false),
                    (f::PRESENT, 2, false),
                    (f::MODE, s.mode, true),
                    (f::SENT, s.sent, false),
                    (
                        f::AIR_LEFT,
                        (s.air.left_us(self.now_us) / 1_000) as i32,
                        false,
                    ),
                    (f::POWER, s.power(radio).unwrap_or(i32::MIN), false),
                    (f::POWER_PERCENT, s.percent, true),
                    (f::RULE, s.rule(radio), false),
                    (f::ARMED, i32::from(s.armed) + i32::from(s.confirmed), true),
                ]
            }
            subsystem::MODULES => module::ALL
                .iter()
                .zip(self.seen)
                .map(|(m, v)| (m.id, v, false))
                .chain([(module::CHECK, i32::from(self.checking.is_some()), true)])
                .collect(),
            _ => Vec::new(),
        }
    }

    /// A made-up reading for the selected function: value and quality.
    fn meter_reading(&mut self, t_us: u64) -> Option<(Unit, i32, Quality)> {
        use field::meter_function as mf;
        let unit = crate::meter::unit(self.meter)?;
        let t = t_us as f64 / 1e6;
        let slow = (t / 9.0).sin();
        // Probes touch and part every 3 s in a continuity test.
        let open = self.meter == mf::CONTINUITY && (t_us / 3_000_000) % 2 == 1;
        if open {
            return Some((unit, i32::MAX, Quality::OutOfRange));
        }
        let (value, noise) = match self.meter {
            mf::DC_VOLTAGE => (5_020_000.0 + 15_000.0 * slow, 900),
            mf::AC_VOLTAGE => (5_200_000.0 + 30_000.0 * slow, 6_000),
            mf::DC_CURRENT => (182_000.0 + 6_000.0 * slow, 250),
            mf::RESISTANCE => (4_702_000.0, 1_500),
            mf::CONTINUITY => (320.0, 40),
            mf::DIODE => (587_000.0 - 1_500.0 * slow, 400),
            mf::CAPACITANCE => (468_000.0, 700),
            _ => (913_000.0 + 30_000.0 * slow, 2_000),
        };
        Some((
            unit,
            value as i32 + self.noise(noise) as i32,
            Quality::Valid,
        ))
    }

    fn state(&mut self, sub: u8, f: u8, out: &mut Vec<u8>) {
        let all = self.fields_of(sub);
        if let Some(&(field, value, w)) = all.iter().find(|x| x.0 == f) {
            self.frame(
                Message::State {
                    subsystem: sub,
                    field,
                    flags: if w { state_flag::WRITABLE } else { 0 },
                    value,
                },
                out,
            );
        }
    }

    /// Apply a SET. Returns the ACK status.
    /// Somebody lays a made-up tag on the reader, or takes it away.
    fn lay_tag(&mut self, out: &mut Vec<u8>) {
        self.tag_here = !self.tag_here;
        if self.tag_here {
            self.tags = self.tags.checked_add(1).unwrap_or(1);
            let number = self.tags;
            // Numbers that no maker gives out.
            let (sak, uid): (u8, &[u8]) = match number % 3 {
                1 => (0x00, &[0x04, 0, 0, 0, 0, 0, 0x01]),
                2 => (0x08, &[0xF0, 0, 0, 0x02]),
                _ => (0x20, &[0x08, 0, 0, 0x03]),
            };
            let tag = nfc::Tag {
                number,
                atqa: if sak == 0 { 0x0044 } else { 0x0004 },
                sak,
                uid,
            };
            let payload = tag.write(&mut [0; 16]).to_vec();
            self.frame(Message::Tag { payload }, out);
            if sak == 0 {
                let mut memory = vec![
                    4, 0, 0, 0x8C, 0, 0, 0, 1, 1, 0x48, 0, 0, 0xE1, 0x10, 0x12, 0,
                ];
                memory.extend(
                    b"\x03\x2A\x91\x01\x0CU\x04example.org\x51\x01\x16T\x02enMade-up tag, box 12",
                );
                let part = nfc::Memory::cut(number, &memory, 0);
                let payload = part.write(&mut [0; 118]).to_vec();
                self.frame(Message::TagMemory { payload }, out);
            }
        }
        self.state(subsystem::NFC, field::nfc::TAG, out);
    }

    /// Somebody presses the next key of a made-up remote control.
    fn press(&mut self, out: &mut Vec<u8>) {
        use crate::infrared::{Code, Kind};
        let key = u32::from(self.pressed % 10);
        self.pressed = self.pressed.wrapping_add(1);
        let Some(code) = Code::new(Kind::Nec, 0x04, 0x10 + key) else {
            return;
        };
        let lengths = code.signal(false).lengths;
        let steps: Vec<u16> = lengths.iter().map(|v| (v / 10) as u16).collect();
        let mut first = 0;
        while first < steps.len() {
            let mut b = [0; 118];
            let payload = infrared::Part::cut(self.pressed, &steps, first, &mut b).to_vec();
            self.frame(Message::Infrared { payload }, out);
            first += infrared::HEARD_PART;
        }
    }

    /// Give the clock its time in µs since 1970 at the start of the device.
    pub fn set_clock(&mut self, unix_us: i64) {
        self.clock_us = unix_us;
        let part = (unix_us + self.now_us as i64).rem_euclid(1_000_000);
        self.next_clock_us = self.now_us + 1_000_000 - part as u64;
    }

    fn apply_set(&mut self, args: &[u8]) -> u8 {
        use field::{dc, generator as g, meter, rf};
        use sim_limits::*;
        let [sub, f, a, b, c, d] = args else {
            return status::INVALID;
        };
        let v = i32::from_le_bytes([*a, *b, *c, *d]);
        let in_range =
            |v: i32, lo: i32, hi: i32, step: i32| v >= lo && v <= hi && (v - lo) % step == 0;
        match (*sub, *f) {
            (subsystem::DC_SUPPLY, dc::OUTPUT) => match v {
                0 => self.psu.output = false,
                1 if self.psu.protection != 0 => return status::UNSAFE,
                1 if !self.psu.output && self.too_much(self.psu.v_set, self.psu.i_set) => {
                    return status::UNSAFE
                }
                1 => self.psu.output = true,
                _ => return status::INVALID,
            },
            (subsystem::DC_SUPPLY, dc::VOLTAGE_SET) => {
                if !in_range(v, DC_VOLTAGE_MIN_UV, DC_VOLTAGE_MAX_UV, DC_VOLTAGE_STEP_UV) {
                    return status::INVALID;
                }
                if self.psu.output && v > self.psu.v_set && self.too_much(v, self.psu.i_set) {
                    return status::UNSAFE;
                }
                self.psu.v_set = v;
            }
            (subsystem::DC_SUPPLY, dc::CURRENT_SET) => {
                if !in_range(v, DC_CURRENT_MIN_UA, DC_CURRENT_MAX_UA, DC_CURRENT_STEP_UA) {
                    return status::INVALID;
                }
                if self.psu.output && v > self.psu.i_set && self.too_much(self.psu.v_set, v) {
                    return status::UNSAFE;
                }
                self.psu.i_set = v;
            }
            (subsystem::DC_SUPPLY, dc::PROTECTION) => {
                if v != 0 {
                    return status::INVALID;
                }
                if self.now_us < self.unsafe_until_us {
                    return status::UNSAFE;
                }
                self.psu.protection = 0;
            }
            (subsystem::GENERATOR, g::OUTPUT) => match v {
                0 | 1 => self.gen.output = v == 1,
                _ => return status::INVALID,
            },
            (subsystem::GENERATOR, g::FREQUENCY) => {
                if !in_range(v, GEN_FREQ_MIN, GEN_FREQ_MAX, GEN_FREQ_STEP) {
                    return status::INVALID;
                }
                self.gen.freq = v;
            }
            (subsystem::GENERATOR, g::PHASE) => {
                if !(0..360_000).contains(&v) {
                    return status::INVALID;
                }
                self.gen.phase = v;
            }
            (subsystem::GENERATOR, g::WAVEFORM) => {
                if !(0..3).contains(&v) || GEN_WAVEFORMS & (1 << v) == 0 {
                    return status::INVALID;
                }
                self.gen.waveform = v;
            }
            (subsystem::POWER, field::power::SCREEN) => match v {
                0 | 1 => self.screen = v == 1,
                _ => return status::INVALID,
            },
            (subsystem::NFC, field::nfc::READ) => match v {
                0 | 1 => {
                    self.reads_tags = v == 1;
                    self.tag_here = false;
                    self.next_tag_us = match v {
                        1 => self.now_us + TAG_US / 2,
                        _ => u64::MAX,
                    };
                }
                _ => return status::INVALID,
            },
            (subsystem::LIGHTS, x) if self.lights.get(x).is_some() => {
                if !self.lights.set(x, v) {
                    return status::INVALID;
                }
            }
            (subsystem::INFRARED, field::infrared::LISTEN) => match v {
                0 | 1 => {
                    self.listens = v == 1;
                    self.next_infrared_us = match v {
                        1 => self.now_us + INFRARED_US,
                        _ => u64::MAX,
                    };
                }
                _ => return status::INVALID,
            },
            (subsystem::CLOCK, field::clock::TIME) => {
                if v < 0 {
                    return status::INVALID;
                }
                let unix_us = (clock::EPOCH + i64::from(v)) * 1_000_000;
                self.set_clock(unix_us - self.now_us as i64);
            }
            (subsystem::FM_TRANSMITTER, field::fm::ON) => match v {
                0 => (self.fm.on, self.fm.shielded) = (false, false),
                1 if !self.fm.shielded => return status::UNSAFE,
                1 => self.fm.on = true,
                _ => return status::INVALID,
            },
            (subsystem::FM_TRANSMITTER, field::fm::SHIELDED) => match v {
                0 => (self.fm.on, self.fm.shielded) = (false, false),
                1 => self.fm.shielded = true,
                _ => return status::INVALID,
            },
            (subsystem::FM_TRANSMITTER, field::fm::FREQUENCY) if onair::tunes(v) => {
                self.fm.khz = v;
            }
            (subsystem::FM_TRANSMITTER, field::fm::PERCENT) if (1..=100).contains(&v) => {
                self.fm.percent = v;
            }
            (subsystem::FM_TRANSMITTER, field::fm::FREQUENCY | field::fm::PERCENT) => {
                return status::INVALID;
            }
            (subsystem::RF_GENERATOR, rf::OUTPUT) => match v {
                0 | 1 => self.rf.output = v == 1,
                _ => return status::INVALID,
            },
            (subsystem::RF_GENERATOR, rf::FREQUENCY) => {
                if !in_range(v, RF_MIN_KHZ, RF_MAX_KHZ, RF_STEP_KHZ) {
                    return status::INVALID;
                }
                self.rf.khz = v;
            }
            (subsystem::RF_GENERATOR, rf::LEVEL) => {
                if !(0..RF_LEVELS_CDBM.len() as i32).contains(&v) {
                    return status::INVALID;
                }
                self.rf.level = v;
            }
            (subsystem::MULTIMETER, meter::FUNCTION) => {
                if !(0..31).contains(&v) || METER_FUNCTIONS & (1 << v) == 0 {
                    return status::INVALID;
                }
                self.meter = v;
            }
            (subsystem::MODULES, module::CHECK) => {
                if v != 1 {
                    return status::INVALID;
                }
                self.checking = Some(0);
                self.next_module_us = self.now_us + MODULE_US;
            }
            (sub, f) if Radio::from_subsystem(sub).is_some() => {
                use field::radio as r;
                let radio = Radio::from_subsystem(sub).expect("checked");
                let on_air = self.sending.as_ref().is_some_and(|x| x.0 == radio);
                let s = &mut self.radios[radio as usize];
                match f {
                    r::ARMED if v == 0 => {
                        (s.armed, s.confirmed) = (false, false);
                        if on_air {
                            self.sending = None;
                        }
                    }
                    r::ARMED if v == 1 && s.power(radio).is_some() => {
                        for other in &mut self.radios {
                            (other.armed, other.confirmed) = (false, false);
                        }
                        self.radios[radio as usize].armed = true;
                        self.sending = None;
                    }
                    r::ARMED if v == 2 && s.power(radio).is_some() => {
                        if !s.armed {
                            return status::UNSAFE;
                        }
                        s.confirmed = true;
                    }
                    _ if on_air => return status::BUSY,
                    r::POWER_PERCENT if (1..=100).contains(&v) => s.percent = v,
                    r::ARMED | r::POWER_PERCENT => return status::INVALID,
                    r::MODE if (0..=2).contains(&v) => s.mode = v,
                    r::FREQUENCY if radio.tunes(v) => s.khz = v,
                    r::PRESET if (0..radio.presets().len() as i32).contains(&v) => s.preset = v,
                    r::MODE | r::FREQUENCY | r::PRESET => return status::INVALID,
                    _ => return status::UNSUPPORTED,
                }
                if matches!(f, r::POWER_PERCENT | r::FREQUENCY | r::PRESET) {
                    self.radios[radio as usize].confirmed = false;
                }
            }
            (subsystem::CAN, field::can::LISTEN) => {
                if !(0..=1).contains(&v) {
                    return status::INVALID;
                }
                self.can.listen = v == 1;
                self.can.errors = 0;
                self.next_can_us = if v == 1 { self.next_can() } else { u64::MAX };
            }
            (subsystem::CAN, field::can::BIT_RATE) => {
                if !(0..can::BIT_RATES.len() as i32).contains(&v) {
                    return status::INVALID;
                }
                self.can.rate = v;
                self.can.errors = 0;
            }
            _ => return status::UNSUPPORTED,
        }
        status::OK
    }

    /// Start sending a packet. Returns the ACK status.
    fn transmit(&mut self, args: &[u8]) -> u8 {
        let Some((sub, data)) = args.split_first() else {
            return status::INVALID;
        };
        let Some(radio) = Radio::from_subsystem(*sub) else {
            return status::INVALID;
        };
        let now = self.now_us;
        let s = &mut self.radios[radio as usize];
        if !s.armed {
            return status::UNSAFE;
        }
        if self.sending.is_some() {
            return status::BUSY;
        }
        if data.is_empty() || data.len() > longest(radio) || s.power(radio).is_none() {
            return status::INVALID;
        }
        if s.rule(radio) != field::radio_rule::PERMITTED && !s.confirmed {
            return status::UNSAFE;
        }
        let us = airtime_us(radio, s.preset, data.len());
        if !s.air.spend(us, now) {
            return status::BUSY;
        }
        self.sending = Some((radio, now + u64::from(us), data.to_vec()));
        status::OK
    }

    /// Finish a packet, and switch the transmitter off without a host.
    fn step_sending(&mut self, t_us: u64, out: &mut Vec<u8>) {
        let Some(radio) = Radio::ALL
            .into_iter()
            .find(|r| self.radios[*r as usize].armed)
        else {
            return;
        };
        if t_us.saturating_sub(self.last_host_us) > LINK_TIMEOUT_US {
            let s = &mut self.radios[radio as usize];
            (s.armed, s.confirmed) = (false, false);
            self.sending = None;
            self.state(radio.subsystem(), field::radio::ARMED, out);
            return;
        }
        if let Some((_, _, data)) = self.sending.take_if(|x| t_us >= x.1) {
            let s = &mut self.radios[radio as usize];
            s.sent += 1;
            let p = Packet {
                radio,
                flags: SENT,
                khz: s.khz as u32,
                rssi: NO_RSSI,
                snr: NO_SNR,
                length: data.len() as u8,
                data: &data,
            };
            let payload = p.write(&mut [0; MAX_PAYLOAD]).to_vec();
            self.frame(Message::Packet { payload }, out);
            self.state(radio.subsystem(), field::radio::SENT, out);
        }
        if (t_us / RADIO_US).is_multiple_of(10) {
            self.state(radio.subsystem(), field::radio::AIR_LEFT, out);
        }
    }

    /// One look at every radio that is on: made-up packets and levels.
    fn step_radios(&mut self, t_us: u64, out: &mut Vec<u8>) {
        use field::radio_mode as mode;
        self.step_sending(t_us, out);
        let step = t_us / RADIO_US;
        for radio in Radio::ALL {
            let s = self.radios[radio as usize];
            let (node, every, dbm) = NODES[radio as usize];
            let (phase, n) = (step % every, step / every);
            if self.sending.as_ref().is_some_and(|x| x.0 == radio) {
                // One antenna: it hears nothing while it sends.
                continue;
            }
            let nrf = radio == Radio::Nrf24;
            let mut buf = [0; MAX_PAYLOAD];
            if s.mode == mode::LISTEN {
                if phase == 0 && s.khz == node && s.preset == 0 {
                    let text = format!("node {} t={}.{} C", radio as u8 + 1, 21 + n % 3, n % 10);
                    let mut data = text.into_bytes();
                    if nrf {
                        data.resize(usize::from(NRF24_LENGTH), 0);
                    }
                    let mut p = Packet {
                        radio,
                        // One in nine arrives damaged where that can be told.
                        flags: if n % 9 == 8 && !nrf { DAMAGED } else { 0 },
                        khz: s.khz as u32,
                        rssi: if nrf {
                            NO_RSSI
                        } else {
                            2 * dbm + self.noise(5) as i16
                        },
                        snr: if radio == Radio::Lora {
                            26 + self.noise(6) as i8
                        } else {
                            NO_SNR
                        },
                        length: data.len() as u8,
                        data: &[],
                    };
                    p.data = &data;
                    let payload = p.write(&mut buf).to_vec();
                    self.frame(Message::Packet { payload }, out);
                }
                if self.walk && step % 5 == 3 && s.khz == node && s.preset == 0 {
                    // Away and back in 40 packets; far away some are lost.
                    let n = step / 5;
                    let far = 20 - (n % 40).abs_diff(20);
                    let lost = n % 13 == 5 || (far > 15 && n.is_multiple_of(2));
                    let mut data = format!("walk {n}").into_bytes();
                    if nrf {
                        data.resize(usize::from(NRF24_LENGTH), 0);
                    }
                    let rssi = 2 * dbm - 3 * far as i16 + self.noise(4) as i16;
                    let p = Packet {
                        radio,
                        flags: 0,
                        khz: s.khz as u32,
                        rssi: if nrf { NO_RSSI } else { rssi },
                        snr: if radio == Radio::Lora {
                            26 - 2 * far as i8
                        } else {
                            NO_SNR
                        },
                        length: data.len() as u8,
                        data: &data,
                    };
                    if !lost {
                        let payload = p.write(&mut buf).to_vec();
                        self.frame(Message::Packet { payload }, out);
                    }
                }
                if step.is_multiple_of(2) && !nrf {
                    let on = phase < 2 && s.khz == node;
                    let v = if on { i64::from(dbm) } else { -112 } + self.noise(2);
                    let l = Levels {
                        radio,
                        measure: Measure::Dbm,
                        first_khz: s.khz as u32,
                        step_khz: 0,
                        values: &[v as i8 as u8],
                    };
                    let payload = l.write(&mut buf).to_vec();
                    self.frame(Message::Levels { payload }, out);
                }
            }
            if s.mode == mode::SCAN && step.is_multiple_of(3) {
                let (first, width, n) = radio.scan(s.khz);
                let mut values = Vec::with_capacity(n);
                for k in 0..n as i32 {
                    let far = (first + k * width - node).abs() / width;
                    let v = if nrf {
                        // A made-up Wi-Fi network, and the node.
                        let wifi = i64::from((k - 12).abs() <= 10) * 34;
                        let node = i64::from(far == 0) * 60;
                        (wifi + node + self.noise(6)).max(0)
                    } else {
                        let node = i64::from(dbm) - 12 * i64::from(far);
                        node.max(-112) + self.noise(2)
                    };
                    values.push(v as i8 as u8);
                }
                let part = if nrf { n / 2 } else { n };
                for (k, values) in values.chunks(part).enumerate() {
                    let l = Levels {
                        radio,
                        measure: if nrf { Measure::Busy } else { Measure::Dbm },
                        first_khz: (first + (k * part) as i32 * width) as u32,
                        step_khz: width as u16,
                        values,
                    };
                    let payload = l.write(&mut buf).to_vec();
                    self.frame(Message::Levels { payload }, out);
                }
            }
        }
    }

    /// The next moment the simulated bus is looked at.
    fn next_can(&self) -> u64 {
        (self.now_us / CAN_US + 1) * CAN_US
    }

    /// Frames of one [`CAN_US`] step. At a wrong bit rate there are only
    /// errors, as on a real bus.
    fn step_can(&mut self, t_us: u64, out: &mut Vec<u8>) {
        let step = t_us / CAN_US;
        if self.can.rate != CAN_BUS_RATE {
            self.can.errors += 2;
            return;
        }
        let mut b = can::Batch::default();
        for (k, (id, extended, every)) in CAN_TRAFFIC.into_iter().enumerate() {
            if step % every != k as u64 % every {
                continue;
            }
            let n = step / every;
            let wave = 2048.0 + 1800.0 * (t_us as f64 / 3e6 + k as f64).sin();
            let w = (wave as u16).to_be_bytes();
            let data = [w[0], w[1], 0x40 + k as u8, 0, 0x10, n as u8 & 0x0F, 0, 0xFF];
            let f = can::CanFrame::new(id, extended, &data[..8 - k % 4]);
            b.push(&f.expect("the made-up frames are valid"));
        }
        if !b.is_empty() {
            let records = b.records().to_vec();
            self.frame(Message::Can { records }, out);
        }
    }

    fn answer_requests(&mut self, out: &mut Vec<u8>) {
        for (correlation, cmd, args) in std::mem::take(&mut self.requests) {
            let st = match cmd {
                TRIP => {
                    self.frame(
                        Message::Log {
                            level: level::WARNING,
                            text: if self.psu.protection & field::protection::SAFETY_CUTOFF != 0 {
                                "Simulated safety cut-off: output disconnected".into()
                            } else {
                                "Simulated over-current trip: output off".into()
                            },
                        },
                        out,
                    );
                    self.state(subsystem::DC_SUPPLY, field::dc::PROTECTION, out);
                    self.state(subsystem::DC_SUPPLY, field::dc::OUTPUT, out);
                    continue;
                }
                POWER_CHANGED => {
                    for (f, ..) in self.fields_of(subsystem::POWER) {
                        self.state(subsystem::POWER, f, out);
                    }
                    continue;
                }
                command::PING => status::OK,
                command::GET_HELLO => {
                    self.hello(out);
                    status::OK
                }
                command::TRANSMIT => {
                    let st = self.transmit(&args);
                    if let Some(&sub) = args.first() {
                        self.state(sub, field::radio::AIR_LEFT, out);
                    }
                    st
                }
                command::SEND_INFRARED if args.len() >= 8 => status::OK,
                command::VIBRATE => match args[..] {
                    [e @ 1..=2, s @ 1..=3] => {
                        self.shaken.truncate(99);
                        self.shaken.insert(0, (e, s));
                        status::OK
                    }
                    _ => status::INVALID,
                },
                command::UPDATE_BEGIN => {
                    let quiet = self.quiet();
                    let st = self.update.begin(&args, quiet, self.now_us);
                    self.state(subsystem::UPDATE, field::update::STATUS, out);
                    st
                }
                command::UPDATE_DATA => self.update.data(&args, self.now_us),
                command::UPDATE_END => {
                    let st = self.update.end(self.now_us);
                    self.state(subsystem::UPDATE, field::update::STATUS, out);
                    st
                }
                command::UPDATE_CONFIRM => {
                    let st = self.update.confirm();
                    self.state(subsystem::UPDATE, field::update::STATUS, out);
                    st
                }
                command::GET_STATE => match args.first() {
                    Some(&sub) if !self.fields_of(sub).is_empty() => {
                        let fields: Vec<u8> = self.fields_of(sub).iter().map(|x| x.0).collect();
                        for f in fields {
                            self.state(sub, f, out);
                        }
                        status::OK
                    }
                    Some(_) => status::UNSUPPORTED,
                    None => status::INVALID,
                },
                command::SET => {
                    let st = self.apply_set(&args);
                    if st == status::OK {
                        // Confirm the new value at once.
                        if args[0] == subsystem::MULTIMETER {
                            self.state(args[0], field::meter::RANGE_MIN, out);
                            self.state(args[0], field::meter::RANGE_MAX, out);
                            self.state(args[0], field::meter::OPEN_READS, out);
                        }
                        self.state(args[0], args[1], out);
                        if args[0] == subsystem::DC_SUPPLY {
                            self.state(subsystem::DC_SUPPLY, field::dc::OUTPUT, out);
                        }
                        if Radio::from_subsystem(args[0]).is_some() {
                            use field::radio as f;
                            for r in Radio::ALL {
                                self.state(r.subsystem(), f::ARMED, out);
                            }
                            for x in [f::POWER, f::RULE, f::AIR_LEFT] {
                                self.state(args[0], x, out);
                            }
                        }
                        if args[0] == subsystem::CAN {
                            self.state(subsystem::CAN, field::can::ERRORS, out);
                        }
                        if args[0] == subsystem::FM_TRANSMITTER {
                            use field::fm as f;
                            for x in [f::LEVEL, f::SHIELDED, f::ON] {
                                self.state(args[0], x, out);
                            }
                        }
                        if args[0] == subsystem::RF_GENERATOR {
                            self.state(subsystem::RF_GENERATOR, field::rf::LOCKED, out);
                        }
                    }
                    st
                }
                _ => status::UNSUPPORTED,
            };
            self.frame(
                Message::Ack {
                    correlation,
                    status: st,
                },
                out,
            );
        }
    }

    fn hello(&mut self, out: &mut Vec<u8>) {
        let boot_id = self.boot_id;
        self.frame(
            Message::Hello {
                device: Device::Simulator,
                hw_rev: 3,
                firmware: self.firmware,
                boot_id,
                tick_hz: 1_000_000,
                capabilities: CAPABILITIES,
            },
            out,
        );
    }

    /// One regulator step of 100 ms.
    fn step_psu(&mut self, t_us: u64) {
        let load = self.load;
        let p = &mut self.psu;
        if p.output && p.protection == 0 {
            let v_target = f64::from(p.v_set);
            let i_limit = f64::from(p.i_set);
            let takes = |uv: f64| load.amps(uv / 1e6, t_us) * 1e6;
            let (v, mode) = if takes(v_target) > i_limit {
                // The voltage at which the load takes just the limit.
                let (mut low, mut high) = (0.0, v_target);
                for _ in 0..40 {
                    let mid = (low + high) / 2.0;
                    if takes(mid) > i_limit {
                        high = mid;
                    } else {
                        low = mid;
                    }
                }
                (low, 2)
            } else {
                (v_target, 1)
            };
            // Slew at most 2 V per step.
            p.v_out += (v - p.v_out).clamp(-2e6, 2e6);
            p.mode = mode;
        } else {
            p.v_out *= 0.3;
            p.mode = 0;
        }
        p.i_out = load.amps(p.v_out / 1e6, t_us) * 1e6;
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
        if self.next_hello_us > 0 {
            self.answer_requests(out);
        }
        if !self.screen && until_us.saturating_sub(self.last_host_us) > power::SCREEN_SILENT_US {
            self.screen = true;
            self.state(subsystem::POWER, field::power::SCREEN, out);
        }
        if self.update.step(until_us) {
            self.state(subsystem::UPDATE, field::update::STATUS, out);
            self.restart |= self.update.next.is_some();
        }
        loop {
            let next = self
                .next_sample_us
                .min(self.next_heartbeat_us)
                .min(self.next_hello_us)
                .min(self.next_state_us)
                .min(self.next_range_us)
                .min(self.next_module_us)
                .min(self.next_can_us)
                .min(self.next_radio_us)
                .min(self.next_battery_us)
                .min(self.next_motion_us)
                .min(self.next_clock_us)
                .min(self.next_infrared_us)
                .min(self.next_tag_us);
            if next > until_us {
                self.now_us = until_us;
                return;
            }
            self.now_us = next;
            if next == self.next_hello_us {
                self.next_hello_us += HELLO_PERIOD_US;
                self.hello(out);
            }
            if self.psu.output && next.saturating_sub(self.last_host_us) > LINK_TIMEOUT_US {
                self.psu.output = false;
                self.psu.protection |= field::protection::LINK_LOST;
                self.frame(
                    Message::Log {
                        level: level::WARNING,
                        text: "DC output off: no host frame for 1 s".into(),
                    },
                    out,
                );
                self.state(subsystem::DC_SUPPLY, field::dc::PROTECTION, out);
                self.state(subsystem::DC_SUPPLY, field::dc::OUTPUT, out);
            }
            if self.rf.output && next.saturating_sub(self.last_host_us) > LINK_TIMEOUT_US {
                self.rf.output = false;
                self.frame(
                    Message::Log {
                        level: level::WARNING,
                        text: "RF output off: no host frame for 1 s".into(),
                    },
                    out,
                );
                self.state(subsystem::RF_GENERATOR, field::rf::OUTPUT, out);
            }
            if self.fm.on && next.saturating_sub(self.last_host_us) > LINK_TIMEOUT_US {
                self.fm = Fm {
                    on: false,
                    shielded: false,
                    ..self.fm
                };
                self.frame(
                    Message::Log {
                        level: level::WARNING,
                        text: "FM transmitter off: no host frame for 1 s".into(),
                    },
                    out,
                );
                self.state(subsystem::FM_TRANSMITTER, field::fm::ON, out);
            }
            if next == self.next_state_us {
                self.next_state_us += STATE_PERIOD_US;
                use field::{dc, generator as g};
                for f in [dc::OUTPUT, dc::MODE, dc::PROTECTION] {
                    self.state(subsystem::DC_SUPPLY, f, out);
                }
                self.state(subsystem::GENERATOR, g::OUTPUT, out);
                self.state(subsystem::RF_GENERATOR, field::rf::OUTPUT, out);
                self.state(subsystem::RF_GENERATOR, field::rf::LOCKED, out);
                self.state(subsystem::FM_TRANSMITTER, field::fm::ON, out);
                if self.fm.on {
                    self.state(subsystem::FM_TRANSMITTER, field::fm::AUDIO, out);
                }
                if self.can.listen {
                    self.state(subsystem::CAN, field::can::ERRORS, out);
                }
                for (f, ..) in self.fields_of(subsystem::MULTIMETER) {
                    self.state(subsystem::MULTIMETER, f, out);
                }
                let t = next as f64 / 1e6;
                let temp = 23_500.0 + 1_500.0 * (t / 120.0).sin() + self.noise(30) as f64;
                let rh = 41_000.0 + 3_000.0 * (t / 300.0).sin() + self.noise(200) as f64;
                for (ch, unit, v) in [
                    (channel::TEMPERATURE, Unit::MilliCelsius, temp),
                    (channel::HUMIDITY, Unit::MilliPercentRh, rh),
                ] {
                    self.frame(
                        Message::Sample {
                            channel: ch,
                            unit,
                            quality: Quality::Valid,
                            calibration: Calibration::Synthetic,
                            value: v as i32,
                        },
                        out,
                    );
                }
            }
            if next == self.next_tag_us {
                self.next_tag_us += TAG_US;
                self.lay_tag(out);
            }
            if next == self.next_infrared_us {
                self.next_infrared_us += INFRARED_US;
                self.press(out);
            }
            if next == self.next_clock_us {
                self.next_clock_us += 1_000_000;
                self.state(subsystem::CLOCK, field::clock::TIME, out);
            }
            if next == self.next_motion_us {
                self.next_motion_us += MOTION_US;
                self.frame(
                    Message::Motion {
                        motion: motion_at(next),
                    },
                    out,
                );
            }
            if next == self.next_battery_us {
                self.next_battery_us += BATTERY_US;
                let max = self.power_max_mw();
                let (uv, _) = self.battery.target();
                self.battery_uv += (uv - self.battery_uv).clamp(-100_000, 100_000);
                let ua = self.battery_ua();
                if self.power_max_mw() != max {
                    self.state(subsystem::DC_SUPPLY, field::dc::POWER_MAX, out);
                }
                self.heavy = if self.psu.output && ua > power::LIMIT_UA {
                    self.heavy + 1
                } else {
                    0
                };
                if self.heavy == 2 {
                    self.psu.output = false;
                    self.psu.protection |= field::protection::INPUT_LOW;
                    let text = "DC output off: more than the battery can carry".into();
                    let level = level::ERROR;
                    self.frame(Message::Log { level, text }, out);
                    self.state(subsystem::DC_SUPPLY, field::dc::PROTECTION, out);
                    self.state(subsystem::DC_SUPPLY, field::dc::OUTPUT, out);
                }
                for (ch, unit, value) in [
                    (channel::BATTERY_VOLTAGE, Unit::Microvolt, self.battery_uv),
                    (channel::BATTERY_CURRENT, Unit::Microamp, ua),
                ] {
                    self.frame(
                        Message::Sample {
                            channel: ch,
                            unit,
                            quality: Quality::Valid,
                            calibration: Calibration::Synthetic,
                            value,
                        },
                        out,
                    );
                }
            }
            if next == self.next_can_us {
                self.next_can_us += CAN_US;
                self.step_can(next, out);
            }
            if next == self.next_radio_us {
                self.next_radio_us += RADIO_US;
                self.step_radios(next, out);
            }
            if next == self.next_module_us {
                self.next_module_us = u64::MAX;
                if let Some(k) = self.checking {
                    self.seen[k] = self.check_module(k);
                    self.state(subsystem::MODULES, module::ALL[k].id, out);
                    self.checking = (k + 1 < module::ALL.len()).then_some(k + 1);
                    match self.checking {
                        Some(_) => self.next_module_us = next + MODULE_US,
                        None => self.state(subsystem::MODULES, module::CHECK, out),
                    }
                }
            }
            if next == self.next_range_us {
                self.next_range_us += RANGE_PERIOD_US;
                let t = next as f64 / 1e6;
                let mm = 450.0 + 250.0 * (t / 6.0).sin() + self.noise(2) as f64;
                // It passes a made-up warm part again and again.
                let warm = (t / 4.0).sin().max(0.0).powi(4);
                let own = 24_000 + self.noise(20) as i32;
                let seen = 24_000 + (38_000.0 * warm) as i32 + self.noise(60) as i32;
                for (ch, value) in [(channel::SURFACE_SENSOR, own), (channel::SURFACE, seen)] {
                    self.frame(
                        Message::Sample {
                            channel: ch,
                            unit: Unit::MilliCelsius,
                            quality: Quality::Valid,
                            calibration: Calibration::Synthetic,
                            value,
                        },
                        out,
                    );
                }
                self.frame(
                    Message::Sample {
                        channel: channel::DISTANCE,
                        unit: Unit::Micrometre,
                        quality: Quality::Valid,
                        calibration: Calibration::Synthetic,
                        value: (mm * 1000.0) as i32,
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
                let mode = self.psu.mode;
                self.step_psu(next);
                // STATE goes out when a value changes, as the protocol says.
                if self.psu.mode != mode {
                    self.state(subsystem::DC_SUPPLY, field::dc::MODE, out);
                }
                let (v, i) = (self.psu.v_out, self.psu.i_out);
                let (vn, inn) = (self.noise(800) as f64, self.noise(300) as f64);
                let on = v > 20_000.0;
                for (ch, unit, value) in [
                    (
                        channel::DC_VOLTAGE,
                        Unit::Microvolt,
                        if on { v + vn } else { v },
                    ),
                    (
                        channel::DC_CURRENT,
                        Unit::Microamp,
                        if on { i + inn } else { i },
                    ),
                ] {
                    self.frame(
                        Message::Sample {
                            channel: ch,
                            unit,
                            quality: Quality::Valid,
                            calibration: Calibration::Synthetic,
                            value: value.max(0.0) as i32,
                        },
                        out,
                    );
                }
                if let Some((unit, value, quality)) = self.meter_reading(next) {
                    self.frame(
                        Message::Sample {
                            channel: channel::METER,
                            unit,
                            quality,
                            calibration: Calibration::Synthetic,
                            value,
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

    #[test]
    fn the_simulated_deck_moves_as_its_sensor_says() {
        let mut m = crate::motion::Motion::default();
        let mut worst = 0f64;
        let mut turned = 0f64;
        for k in 1..=960u64 {
            let t = k * MOTION_US;
            m.ingest(t, t, motion_at(t));
            let (up, right) = pose(t as f64 / 1e6);
            let s = crate::motion::cross(m.up(t).unwrap(), up);
            worst = worst.max(crate::motion::dot(s, s).sqrt().asin().to_degrees());
            if let Some(d) = m.turned() {
                turned = turned.max((d - right.to_degrees()).abs());
            }
        }
        assert!(worst < 1.0, "{worst}");
        assert!(turned < 2.0, "{turned}");
    }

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
