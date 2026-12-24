//! Hardware abstraction layer.
//!
//! Three layers, the same for simulated and real hardware:
//!
//! 1. A [`Transport`] moves bytes to and from one controller. The simulated
//!    controller ([`SimTransport`]) and a serial port (in the desktop crate)
//!    implement the same trait, so the same worker loop drives both.
//! 2. The bytes go through the protocol deframer and the link
//!    [`Session`](crate::link::Session), which produce [`Event`]s.
//! 3. [`Devices`] turns events into what applications use: the controller's
//!    identity, every STATE field it reports, sensor series, log lines, and
//!    requests with their outcome. Applications never see raw frames.
//!
//! Nothing here assumes what a controller can do. A control exists only
//! for a STATE field the controller marks writable, and a value is accepted
//! only inside limits the controller reports. Where a controller reports
//! nothing, the host offers nothing.
//!
//! Radio spectrum data does not come through a controller: an RTL-SDR plugs
//! into the NanoPi. [`SpectrumSource`] is its interface; only the synthetic
//! source [`SyntheticSpectrum`] exists so far.
use crate::link::Event;
use crate::protocol::radio::{Levels, Packet, Radio};
use crate::protocol::{
    can, capability, channel, command, field, module, state_flag, status, subsystem, Calibration,
    Frame, Message, Quality, Unit,
};
use crate::sim::{Faults, SimDevice};
use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::time::{Duration, Instant};

/// Where data comes from. Every value shown to a person carries this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Simulated,
    Hardware,
    /// A session log played back. Read-only.
    Recorded,
}

impl Origin {
    /// As written in files.
    pub fn word(self) -> &'static str {
        match self {
            Self::Simulated => "simulated",
            Self::Hardware => "hardware",
            Self::Recorded => "recorded",
        }
    }
}

/// Fault injection, accepted only by simulated transports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimControl {
    /// Go on from a normal battery to an empty one, to a charger, and back.
    Battery,
    Reboot,
    Faults(Faults),
    /// Plug (true) or unplug (false) the simulated cable.
    Cable(bool),
    /// Trip the simulated DC supply's over-current protection.
    TripProtection,
    /// Trip the simulated independent cut-off.
    TripCutoff,
    /// Unplug the simulated distance sensor, or plug it back in.
    ToggleModule,
    /// What hangs on the simulated DC supply.
    Load(crate::sim::Load),
    /// A made-up node that sends numbered packets while it is carried away
    /// and back.
    Walk(bool),
}

/// A byte link to one controller.
pub trait Transport: Send {
    fn origin(&self) -> Origin;
    /// Bytes that have arrived. Waits at most a few tens of milliseconds;
    /// `Ok(0)` means nothing arrived. Transports that reconnect by
    /// themselves report `Ok(0)` while disconnected.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;
    /// Send bytes to the controller.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Fault injection. Real transports refuse it.
    fn simulate(&mut self, _c: SimControl) -> bool {
        false
    }
}

/// The simulated controller as a transport, running in real time.
pub struct SimTransport {
    dev: SimDevice,
    boot: Instant,
    offset_us: u64,
    cable: bool,
    out: Vec<u8>,
    tick: Duration,
}

impl SimTransport {
    pub fn new(seed: u64) -> Self {
        let mut dev = SimDevice::new(seed);
        // A clock that is a little wrong, so that there is something to set.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        dev.set_clock(now.map_or(0, |d| d.as_micros() as i64) + 7_000_000);
        Self {
            dev,
            boot: Instant::now(),
            offset_us: 0,
            cable: true,
            out: Vec::new(),
            tick: Duration::from_millis(20),
        }
    }
}

impl Transport for SimTransport {
    fn origin(&self) -> Origin {
        Origin::Simulated
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.out.is_empty() {
            std::thread::sleep(self.tick);
            let now = self.boot.elapsed().as_micros() as u64 - self.offset_us;
            let mut bytes = Vec::new();
            self.dev.advance(now, &mut bytes);
            if self.dev.take_restart() {
                self.simulate(SimControl::Reboot);
            }
            // An unplugged cable loses whatever the device sends.
            if self.cable {
                self.out = bytes;
            }
        }
        let n = buf.len().min(self.out.len());
        buf[..n].copy_from_slice(&self.out[..n]);
        self.out.drain(..n);
        Ok(n)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        if !self.cable {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "simulated cable unplugged",
            ));
        }
        self.dev.receive(bytes);
        Ok(())
    }

    fn simulate(&mut self, c: SimControl) -> bool {
        match c {
            SimControl::Reboot => {
                self.dev.reboot();
                self.offset_us = self.boot.elapsed().as_micros() as u64;
            }
            SimControl::Faults(f) => {
                self.dev.faults.corrupt += f.corrupt;
                self.dev.faults.drop += f.drop;
            }
            SimControl::Cable(on) => self.cable = on,
            SimControl::TripProtection => self.dev.trip_protection(),
            SimControl::TripCutoff => self.dev.trip_cutoff(),
            SimControl::ToggleModule => self.dev.toggle_module(),
            SimControl::Battery => self.dev.next_battery(),
            SimControl::Load(l) => self.dev.load = l,
            SimControl::Walk(on) => self.dev.walk = on,
        }
        true
    }
}

/// A recorded session folder played back with its original timing, so
/// every application sees it exactly as it arrived. It cannot be written
/// to: a recording takes no commands.
pub struct RecordingTransport {
    chunks: std::vec::IntoIter<(u64, Vec<u8>)>,
    next: Option<(u64, Vec<u8>)>,
    first_us: u64,
    start: Instant,
    /// Playback speed; 1.0 is real time.
    pub speed: f64,
    tick: Duration,
}

impl RecordingTransport {
    /// Open a session folder written by [`crate::rawlog::RawLog`]. Only the
    /// received bytes are played; what the host sent is not.
    pub fn open(dir: &std::path::Path) -> io::Result<Self> {
        let chunks = crate::rawlog::read_session(dir)?;
        if chunks.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} holds no received data", dir.display()),
            ));
        }
        let first_us = chunks[0].0;
        let mut chunks = chunks.into_iter();
        let next = chunks.next();
        Ok(Self {
            chunks,
            next,
            first_us,
            start: Instant::now(),
            speed: 1.0,
            tick: Duration::from_millis(20),
        })
    }

    /// True once every chunk has been delivered.
    pub fn finished(&self) -> bool {
        self.next.is_none()
    }
}

impl Transport for RecordingTransport {
    fn origin(&self) -> Origin {
        Origin::Recorded
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let elapsed = (self.start.elapsed().as_micros() as f64 * self.speed) as u64;
        let Some((t, bytes)) = self.next.as_mut() else {
            std::thread::sleep(self.tick);
            return Ok(0);
        };
        if t.saturating_sub(self.first_us) > elapsed {
            std::thread::sleep(self.tick);
            return Ok(0);
        }
        let n = buf.len().min(bytes.len());
        buf[..n].copy_from_slice(&bytes[..n]);
        bytes.drain(..n);
        if bytes.is_empty() {
            self.next = self.chunks.next();
        }
        Ok(n)
    }

    fn write(&mut self, _bytes: &[u8]) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "a recorded session takes no commands",
        ))
    }
}

/// A request without an answer after this long has timed out.
pub const REQUEST_TIMEOUT_US: u64 = 1_000_000;
/// While a DC output is reported on, the host sends a frame at least this
/// often; the controller switches the output off after 1 s without one
/// (protocol P-06).
pub const KEEPALIVE_US: u64 = 250_000;
/// Points kept per sensor series.
pub const SENSOR_HISTORY: usize = 600;
/// Log lines kept.
pub const LOG_LINES: usize = 50;
/// Request outcomes kept.
pub const RESULTS: usize = 20;

/// One STATE field as last reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub value: i32,
    pub writable: bool,
    /// Host time of the report, µs.
    pub at_us: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorPoint {
    pub t_us: u64,
    pub value: i32,
    pub valid: bool,
}

/// Everything received on one SAMPLE channel and unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Sensor {
    pub channel: u8,
    pub unit: Unit,
    pub quality: Quality,
    pub calibration: Calibration,
    pub points: VecDeque<SensorPoint>,
}

impl Sensor {
    pub fn last(&self) -> Option<&SensorPoint> {
        self.points.back()
    }

    pub fn last_valid(&self) -> Option<&SensorPoint> {
        self.points.iter().rev().find(|p| p.valid)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    /// The controller answered with this non-OK status.
    Refused(u8),
    /// No answer within [`REQUEST_TIMEOUT_US`].
    Timeout,
}

impl Outcome {
    pub fn describe(self) -> String {
        match self {
            Self::Ok => "accepted".into(),
            Self::Refused(s) => format!("refused: {}", status_name(s)),
            Self::Timeout => "no answer".into(),
        }
    }
}

pub fn status_name(s: u8) -> &'static str {
    match s {
        status::OK => "ok",
        status::UNSUPPORTED => "not supported",
        status::INVALID => "invalid value",
        status::BUSY => "busy",
        status::UNSAFE => "unsafe now",
        _ => "unknown status",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub correlation: u16,
    pub what: String,
    /// The (subsystem, field) a SET targets.
    pub target: Option<(u8, u8)>,
    pub sent_us: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestResult {
    pub correlation: u16,
    pub what: String,
    pub target: Option<(u8, u8)>,
    pub outcome: Outcome,
    pub at_us: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RequestStats {
    pub sent: u64,
    pub accepted: u64,
    pub refused: u64,
    pub timeouts: u64,
    /// ACKs that matched no pending request.
    pub unmatched: u64,
    /// Keepalive PINGs sent while a DC output was on, and their ACKs.
    pub keepalives: u64,
    pub keepalive_acks: u64,
}

/// Why the host refused to send a SET.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetError {
    /// The controller does not report this field.
    Unknown,
    /// The controller reports the field as read-only.
    ReadOnly,
    /// The controller did not report the limits needed to check the value.
    NoLimits,
    /// Outside the reported limits, or not a multiple of the step.
    OutOfRange {
        min: i32,
        max: i32,
    },
    NotAligned {
        step: i32,
    },
    /// The value is not one the controller lists, such as a waveform.
    NotOffered,
    /// A recorded session takes no commands.
    Recording,
    /// The radio is not switched to transmitting.
    NotArmed,
    /// Outside the licence-free limits, and the person has not confirmed it.
    NotConfirmed,
    /// The frequency or modulation may not be sent.
    NotAllowed,
    /// An empty packet, or one that is too long.
    Length,
    /// Too little is left of the permitted time on the air.
    Airtime,
    /// The battery cannot carry this output beside the rest of the deck.
    TooMuchPower,
}

impl std::fmt::Display for SetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown => write!(f, "the controller does not report this setting"),
            Self::ReadOnly => write!(f, "the controller reports this setting as read-only"),
            Self::NoLimits => write!(f, "the controller has not reported its limits"),
            Self::OutOfRange { min, max } => write!(f, "outside the reported range {min} to {max}"),
            Self::NotAligned { step } => write!(f, "not a multiple of the reported step {step}"),
            Self::NotOffered => write!(f, "not offered by the controller"),
            Self::Recording => write!(f, "a recorded session takes no commands"),
            Self::NotArmed => write!(f, "the transmitter is off"),
            Self::NotConfirmed => write!(f, "it needs your confirmation"),
            Self::NotAllowed => write!(f, "the deck never sends with this frequency or setting"),
            Self::Length => write!(f, "the message is empty or too long"),
            Self::Airtime => write!(f, "the permitted time on the air is used up, wait a little"),
            Self::TooMuchPower => write!(f, "more power than the battery can carry now"),
        }
    }
}

/// Fields that need a reported range before a SET, and where the range is.
fn range_fields(sub: u8, f: u8) -> Option<(u8, u8, Option<u8>)> {
    use field::{dc, fm, generator as g, radio, rf};
    match (sub, f) {
        (_, radio::FREQUENCY) if Radio::from_subsystem(sub).is_some() => Some((
            radio::FREQUENCY_MIN,
            radio::FREQUENCY_MAX,
            Some(radio::FREQUENCY_STEP),
        )),
        (subsystem::DC_SUPPLY, dc::VOLTAGE_SET) => {
            Some((dc::VOLTAGE_MIN, dc::VOLTAGE_MAX, Some(dc::VOLTAGE_STEP)))
        }
        (subsystem::DC_SUPPLY, dc::CURRENT_SET) => {
            Some((dc::CURRENT_MIN, dc::CURRENT_MAX, Some(dc::CURRENT_STEP)))
        }
        (subsystem::GENERATOR, g::FREQUENCY) => {
            Some((g::FREQUENCY_MIN, g::FREQUENCY_MAX, Some(g::FREQUENCY_STEP)))
        }
        (subsystem::POWER, field::power::OFF_IN) => {
            Some((field::power::OFF_MIN, field::power::OFF_MAX, None))
        }
        (subsystem::RF_GENERATOR, rf::FREQUENCY) => Some((
            rf::FREQUENCY_MIN,
            rf::FREQUENCY_MAX,
            Some(rf::FREQUENCY_STEP),
        )),
        (subsystem::FM_TRANSMITTER, fm::FREQUENCY) => Some((
            fm::FREQUENCY_MIN,
            fm::FREQUENCY_MAX,
            Some(fm::FREQUENCY_STEP),
        )),
        _ => None,
    }
}

/// Fields that take one of a set of codes, and the field that lists the
/// codes on offer as a bit set.
fn choice_field(sub: u8, f: u8) -> Option<u8> {
    use field::{can, generator as g, meter, radio, rf};
    match (sub, f) {
        (_, radio::MODE) if Radio::from_subsystem(sub).is_some() => Some(radio::MODES),
        (_, radio::PRESET) if Radio::from_subsystem(sub).is_some() => Some(radio::PRESETS),
        (subsystem::CAN, can::BIT_RATE) => Some(can::BIT_RATES),
        (subsystem::GENERATOR, g::WAVEFORM) => Some(g::WAVEFORMS),
        (subsystem::RF_GENERATOR, rf::LEVEL) => Some(rf::LEVELS),
        (subsystem::MULTIMETER, meter::FUNCTION) => Some(meter::FUNCTIONS),
        _ => None,
    }
}

/// Is this an on/off switch?
fn is_switch(sub: u8, f: u8) -> bool {
    matches!(
        (sub, f),
        (subsystem::DC_SUPPLY, field::dc::OUTPUT)
            | (subsystem::GENERATOR, field::generator::OUTPUT)
            | (subsystem::RF_GENERATOR, field::rf::OUTPUT)
            | (subsystem::CAN, field::can::LISTEN)
            | (subsystem::SOUND, field::sound::TONE)
            | (subsystem::INFRARED, field::infrared::LISTEN)
            | (subsystem::NFC, field::nfc::READ)
            | (
                subsystem::FM_TRANSMITTER,
                field::fm::ON | field::fm::SHIELDED
            )
    ) || f == field::radio::ARMED && Radio::from_subsystem(sub).is_some()
}

/// Unanswered requests up to which the host asks for more state by itself.
const READS_AT_ONCE: usize = 4;

/// Notes kept.
pub const NOTES: usize = 1_000;

/// Something that happened at the controller, kept for the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub t_us: u64,
    pub what: Noted,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Noted {
    /// The controller started; `again` when it had already run in this
    /// session.
    Boot {
        again: bool,
    },
    /// Its clock went backwards without a start being reported.
    ClockReset,
    /// A setting or status took another value.
    Changed {
        sub: u8,
        field: u8,
        value: i32,
    },
    Log {
        level: u8,
        text: String,
    },
}

/// Is a change of this field worth a note? Counters and limits are not.
fn noted(sub: u8, f: u8) -> bool {
    use field::{can, dc, fm, generator as g, meter, power, radio, rf};
    match sub {
        subsystem::FM_TRANSMITTER => matches!(f, fm::ON | fm::FREQUENCY | fm::PRESENT),
        subsystem::CLOCK => f == field::clock::STATUS,
        subsystem::DC_SUPPLY => {
            matches!(
                f,
                dc::OUTPUT | dc::VOLTAGE_SET | dc::CURRENT_SET | dc::MODE | dc::PROTECTION
            )
        }
        subsystem::GENERATOR => matches!(f, g::OUTPUT | g::FREQUENCY | g::WAVEFORM),
        subsystem::RF_GENERATOR => matches!(f, rf::OUTPUT | rf::FREQUENCY | rf::LOCKED),
        subsystem::MULTIMETER => f == meter::FUNCTION,
        subsystem::MODULES => f != module::CHECK,
        subsystem::CAN => matches!(f, can::LISTEN | can::BIT_RATE),
        subsystem::POWER => matches!(
            f,
            power::BOARD | power::EXTERNAL | power::OFF_IN | power::SCREEN
        ),
        _ if Radio::from_subsystem(sub).is_some() => {
            matches!(
                f,
                radio::MODE | radio::FREQUENCY | radio::PRESENT | radio::ARMED
            )
        }
        _ => false,
    }
}

/// Fields worth a note even in the first report after a start, unless 0.
fn noted_at_once(sub: u8, f: u8) -> bool {
    (sub, f) == (subsystem::DC_SUPPLY, field::dc::PROTECTION)
        || is_switch(sub, f) && sub != subsystem::CAN
}

/// What a click's request is called.
const VIBRATION: &str = "vibration";

/// What the host knows about the connected controller.
#[derive(Clone, Debug, Default)]
pub struct Devices {
    pub epoch: Option<crate::link::Epoch>,
    pub heartbeat_flags: u8,
    /// STATE fields by subsystem, then field.
    pub state: BTreeMap<u8, BTreeMap<u8, Field>>,
    /// SAMPLE series by (channel, unit code).
    pub sensors: BTreeMap<(u8, u8), Sensor>,
    /// CAN frames heard.
    pub can: crate::can::Table,
    /// What each radio heard, in the order of [`Radio::ALL`].
    pub radios: [crate::radio::Log; 3],
    /// NFC tags read.
    pub nfc: crate::tags::Nfc,
    /// Infrared signals heard.
    pub infrared: crate::infrared::Ear,
    /// The motion sensor.
    pub motion: crate::motion::Motion,
    /// Correction for the multimeter's readings that arrive uncalibrated.
    pub meter_cal: std::sync::Arc<crate::meter_cal::MeterCal>,
    /// Those readings as received, for taking new calibration points.
    pub meter_raw: VecDeque<crate::meter_cal::Raw>,
    pub logs: VecDeque<(u64, u8, String)>,
    /// Starts, changes and log lines, oldest first.
    pub notes: VecDeque<Note>,
    pub pending: Vec<Pending>,
    pub results: VecDeque<RequestResult>,
    pub requests: RequestStats,
    /// Subsystems to ask for after a boot, see [`Self::read_next`].
    to_read: VecDeque<u8>,
    /// Set for a recorded session: nothing is requested, automatically or
    /// by the person.
    pub passive: bool,
    next_correlation: u16,
    host_seq: u16,
    /// Encoded frames waiting for the transport.
    outbox: Vec<u8>,
    last_keepalive_us: Option<u64>,
    /// Correlations of keepalive PINGs still unanswered.
    keepalive_open: VecDeque<u16>,
}

impl Devices {
    pub fn capabilities(&self) -> u32 {
        self.epoch.map_or(0, |e| e.capabilities)
    }

    pub fn has(&self, cap: u32) -> bool {
        self.capabilities() & cap != 0
    }

    /// Modules of the current drawings that a check did not find as expected,
    /// with their status. Parts decided for a later revision do not count.
    pub fn module_faults(&self) -> impl Iterator<Item = (&'static module::Module, u8)> + '_ {
        module::ALL.iter().filter(|m| m.drawn).filter_map(|m| {
            let (st, _) = module::unpack(self.value(subsystem::MODULES, m.id)?);
            use module::status::*;
            matches!(st, MISSING | OTHER | BUS_ERROR).then_some((m, st))
        })
    }

    pub fn field(&self, sub: u8, f: u8) -> Option<Field> {
        self.state.get(&sub)?.get(&f).copied()
    }

    pub fn value(&self, sub: u8, f: u8) -> Option<i32> {
        self.field(sub, f).map(|x| x.value)
    }

    pub fn sensor(&self, channel: u8, unit: Unit) -> Option<&Sensor> {
        self.sensors.get(&(channel, unit.to_u8()))
    }

    /// The pending SET for a field, if any.
    pub fn pending_for(&self, sub: u8, f: u8) -> Option<&Pending> {
        self.pending.iter().find(|p| p.target == Some((sub, f)))
    }

    /// The latest outcome for a field, if any.
    pub fn result_for(&self, sub: u8, f: u8) -> Option<&RequestResult> {
        self.results
            .iter()
            .rev()
            .find(|r| r.target == Some((sub, f)))
    }

    /// Everything asked for after a boot has been answered, and nothing else is
    /// pending.
    pub fn settled(&self) -> bool {
        self.epoch.is_some() && self.to_read.is_empty() && self.pending.is_empty()
    }

    /// Somebody waits for an answer. Nobody does after a click.
    pub fn awaited(&self) -> bool {
        self.pending.iter().any(|p| p.what != VIBRATION)
    }

    /// Take the bytes the transport should send.
    pub fn take_outbox(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.outbox)
    }

    fn note(&mut self, t_us: u64, what: Noted) {
        if self.notes.len() == NOTES {
            self.notes.pop_front();
        }
        self.notes.push_back(Note { t_us, what });
    }

    /// Process one link event at host time `now_us`.
    pub fn ingest(&mut self, e: &Event, now_us: u64) {
        match e {
            Event::Epoch(ep) => {
                // A new boot: everything the old one reported is void.
                let again = self.epoch.is_some();
                self.note(now_us, Noted::Boot { again });
                self.epoch = Some(*ep);
                self.state.clear();
                self.motion = Default::default();
                self.heartbeat_flags = 0;
                if self.passive {
                    return;
                }
                self.to_read.clear();
                for (cap, sub) in [
                    (capability::DC_SUPPLY, subsystem::DC_SUPPLY),
                    (capability::GENERATOR, subsystem::GENERATOR),
                    (capability::RF_GENERATOR, subsystem::RF_GENERATOR),
                    (capability::MULTIMETER, subsystem::MULTIMETER),
                    (capability::MODULES, subsystem::MODULES),
                    (capability::CAN, subsystem::CAN),
                    (capability::POWER, subsystem::POWER),
                    (capability::RADIO, subsystem::LORA),
                    (capability::RADIO, subsystem::CC1101),
                    (capability::RADIO, subsystem::NRF24),
                    (capability::SOUND, subsystem::SOUND),
                    (capability::FM_TRANSMITTER, subsystem::FM_TRANSMITTER),
                    (capability::CLOCK, subsystem::CLOCK),
                    (capability::INFRARED, subsystem::INFRARED),
                    (capability::NFC, subsystem::NFC),
                    (capability::UPDATE, subsystem::UPDATE),
                    (capability::HAPTIC, subsystem::HAPTIC),
                    (capability::LIGHTS, subsystem::LIGHTS),
                ] {
                    if ep.capabilities & cap != 0 {
                        self.to_read.push_back(sub);
                    }
                }
                self.read_next(now_us);
            }
            Event::ClockReset => self.note(now_us, Noted::ClockReset),
            Event::Data(t) => match &t.message {
                Message::Heartbeat { flags, .. } => self.heartbeat_flags = *flags,
                Message::State {
                    subsystem,
                    field,
                    flags,
                    value,
                } => {
                    let before = self.value(*subsystem, *field);
                    if noted(*subsystem, *field)
                        && match before {
                            Some(v) => v != *value,
                            None => *value != 0 && noted_at_once(*subsystem, *field),
                        }
                    {
                        self.note(
                            t.aligned_us,
                            Noted::Changed {
                                sub: *subsystem,
                                field: *field,
                                value: *value,
                            },
                        );
                    }
                    self.state.entry(*subsystem).or_default().insert(
                        *field,
                        Field {
                            value: *value,
                            writable: flags & state_flag::WRITABLE != 0,
                            at_us: now_us,
                        },
                    );
                }
                Message::Sample {
                    channel,
                    unit,
                    quality,
                    calibration,
                    value,
                } => {
                    let (value, calibration) =
                        self.corrected(t.aligned_us, *channel, *quality, *calibration, *value);
                    let s = self
                        .sensors
                        .entry((*channel, unit.to_u8()))
                        .or_insert_with(|| Sensor {
                            channel: *channel,
                            unit: *unit,
                            quality: *quality,
                            calibration,
                            points: VecDeque::with_capacity(SENSOR_HISTORY),
                        });
                    s.quality = *quality;
                    s.calibration = calibration;
                    if s.points.len() == SENSOR_HISTORY {
                        s.points.pop_front();
                    }
                    s.points.push_back(SensorPoint {
                        t_us: t.aligned_us,
                        value,
                        valid: *quality == Quality::Valid,
                    });
                }
                Message::Can { records } => {
                    for f in can::Records::new(records) {
                        self.can.push(t.aligned_us, f);
                    }
                }
                Message::Packet { payload } => {
                    if let Some(p) = Packet::parse(payload) {
                        let preset = self.value(p.radio.subsystem(), field::radio::PRESET);
                        self.radios[p.radio as usize].packet(t.aligned_us, &p, preset);
                    }
                }
                Message::Levels { payload } => {
                    if let Some(l) = Levels::parse(payload) {
                        self.radios[l.radio as usize].levels(t.aligned_us, &l);
                    }
                }
                Message::Tag { payload } => {
                    if let Some(tag) = crate::protocol::nfc::Tag::parse(payload) {
                        self.nfc.tag(t.aligned_us, &tag);
                    }
                }
                Message::TagMemory { payload } => {
                    if let Some(m) = crate::protocol::nfc::Memory::parse(payload) {
                        self.nfc.memory(&m);
                    }
                }
                Message::Infrared { payload } => {
                    if let Some(p) = crate::protocol::infrared::Part::parse(payload) {
                        self.infrared.take(t.aligned_us, &p);
                    }
                }
                Message::Motion { motion } => self.motion.ingest(t.aligned_us, now_us, *motion),
                Message::Log { level, text } => {
                    if self.logs.len() == LOG_LINES {
                        self.logs.pop_front();
                    }
                    self.logs.push_back((now_us, *level, text.clone()));
                    self.note(
                        t.aligned_us,
                        Noted::Log {
                            level: *level,
                            text: text.clone(),
                        },
                    );
                }
                Message::Ack {
                    correlation,
                    status: st,
                } => {
                    if let Some(k) = self.keepalive_open.iter().position(|c| c == correlation) {
                        self.keepalive_open.remove(k);
                        self.requests.keepalive_acks += 1;
                        return;
                    }
                    let Some(i) = self
                        .pending
                        .iter()
                        .position(|p| p.correlation == *correlation)
                    else {
                        self.requests.unmatched += 1;
                        return;
                    };
                    let p = self.pending.remove(i);
                    let outcome = if *st == status::OK {
                        self.requests.accepted += 1;
                        Outcome::Ok
                    } else {
                        self.requests.refused += 1;
                        Outcome::Refused(*st)
                    };
                    self.finish(p, outcome, now_us);
                    self.read_next(now_us);
                }
                _ => {}
            },
        }
    }

    /// Ask for the next subsystems. A few at a time: the controller answers
    /// each with many frames, and all the requests at once would overflow
    /// its receive buffer meanwhile.
    fn read_next(&mut self, now_us: u64) {
        while self.pending.len() < READS_AT_ONCE {
            let Some(sub) = self.to_read.pop_front() else {
                return;
            };
            self.request(now_us, command::GET_STATE, &[sub], None, "read state");
        }
    }

    /// The multimeter's readings with the person's calibration. Applied here,
    /// in the order of arrival, because the range may change with the next
    /// frame. Readings that carry another state are left as they are, so
    /// simulated ones are never corrected.
    fn corrected(
        &mut self,
        t_us: u64,
        channel: u8,
        quality: Quality,
        calibration: Calibration,
        value: i32,
    ) -> (i32, Calibration) {
        use field::meter as m;
        if channel != crate::protocol::channel::METER || calibration != Calibration::Uncalibrated {
            return (value, calibration);
        }
        let sub = subsystem::MULTIMETER;
        let function = self.value(sub, m::FUNCTION).unwrap_or(0);
        let range = self.value(sub, m::RANGE).unwrap_or(0).clamp(0, 255) as u8;
        if self.meter_raw.len() == crate::meter_cal::HISTORY {
            self.meter_raw.pop_front();
        }
        self.meter_raw.push_back(crate::meter_cal::Raw {
            t_us,
            function,
            range,
            value,
            quality,
        });
        if quality != Quality::Valid {
            return (value, calibration);
        }
        match self.meter_cal.apply(function, range, value) {
            (v, true) => (v, Calibration::User),
            (v, false) => (v, calibration),
        }
    }

    /// The battery as last measured; `None` without the power board.
    pub fn battery(&self) -> Option<crate::battery::Reading> {
        use field::power as p;
        if self.value(subsystem::POWER, p::BOARD) != Some(1) {
            return None;
        }
        let v = self.sensor(channel::BATTERY_VOLTAGE, Unit::Microvolt)?;
        let v = v.last().filter(|p| p.valid)?;
        let i = self
            .sensor(channel::BATTERY_CURRENT, Unit::Microamp)
            .and_then(Sensor::last)
            .filter(|p| p.valid);
        Some(crate::battery::Reading {
            at_us: v.t_us,
            uv: v.value,
            ua: i.map(|p| p.value),
            external: match self.value(subsystem::POWER, p::EXTERNAL) {
                Some(0) => Some(false),
                Some(1) => Some(true),
                _ => None,
            },
        })
    }

    /// The deck's clock: its state, and its time in ms since 1970. The time
    /// is `None` when the clock has not spoken for 3 s.
    pub fn clock(&self, now_us: u64) -> Option<(i32, Option<i64>)> {
        use field::clock as c;
        let state = self.value(subsystem::CLOCK, c::STATUS)?;
        let time = self.field(subsystem::CLOCK, c::TIME).and_then(|t| {
            let since = now_us.saturating_sub(t.at_us);
            let ms = (crate::protocol::clock::EPOCH + i64::from(t.value)) * 1_000;
            (since < 3_000_000).then_some(ms + (since / 1_000) as i64)
        });
        Some((state, time))
    }

    /// The radio that may send now, if any.
    pub fn armed(&self) -> Option<Radio> {
        let on = |r: &Radio| self.value(r.subsystem(), field::radio::ARMED) >= Some(1);
        Radio::ALL.into_iter().find(on)
    }

    /// True while this host has to keep something going: an output, a
    /// transmitter, the running lights, or the dark of a screen that is
    /// switched off.
    pub fn keeps_alive(&self) -> bool {
        let dark = self.value(subsystem::POWER, field::power::SCREEN) == Some(0);
        let lights = self.value(subsystem::LIGHTS, field::lights::EFFECT);
        self.something_on() || !self.passive && (dark || lights.unwrap_or(0) != 0)
    }

    /// True while a DC or RF output, a transmitter, the NFC reader or the
    /// panel's tone is on.
    pub fn something_on(&self) -> bool {
        !self.passive
            && (self.value(subsystem::DC_SUPPLY, field::dc::OUTPUT) == Some(1)
                || self.value(subsystem::RF_GENERATOR, field::rf::OUTPUT) == Some(1)
                || self.value(subsystem::SOUND, field::sound::TONE) == Some(1)
                || self.value(subsystem::FM_TRANSMITTER, field::fm::ON) == Some(1)
                || self.value(subsystem::NFC, field::nfc::READ) == Some(1)
                || self.armed().is_some())
    }

    /// Expire requests that got no answer, and keep an output or transmitter
    /// alive with a PING every [`KEEPALIVE_US`].
    pub fn tick(&mut self, now_us: u64) {
        if self.keeps_alive() {
            let due = self
                .last_keepalive_us
                .is_none_or(|t| now_us.saturating_sub(t) >= KEEPALIVE_US);
            if due {
                self.keepalive(now_us);
            }
        } else {
            self.last_keepalive_us = None;
        }
        let (late, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|p| now_us.saturating_sub(p.sent_us) > REQUEST_TIMEOUT_US);
        self.pending = keep;
        for p in late {
            self.requests.timeouts += 1;
            self.finish(p, Outcome::Timeout, now_us);
        }
        self.read_next(now_us);
    }

    fn finish(&mut self, p: Pending, outcome: Outcome, now_us: u64) {
        if self.results.len() == RESULTS {
            self.results.pop_front();
        }
        self.results.push_back(RequestResult {
            correlation: p.correlation,
            what: p.what,
            target: p.target,
            outcome,
            at_us: now_us,
        });
    }

    fn keepalive(&mut self, now_us: u64) {
        let correlation = self.next_correlation;
        self.next_correlation = self.next_correlation.wrapping_add(1);
        let f = Frame {
            seq: self.host_seq,
            ticks: now_us as u32,
            message: Message::Request {
                correlation,
                command: command::PING,
                args: Vec::new(),
            },
        };
        self.host_seq = self.host_seq.wrapping_add(1);
        self.outbox.extend(f.encode());
        self.last_keepalive_us = Some(now_us);
        self.requests.keepalives += 1;
        if self.keepalive_open.len() == 8 {
            self.keepalive_open.pop_front();
        }
        self.keepalive_open.push_back(correlation);
    }

    /// Queue a REQUEST frame. Returns its correlation number.
    pub fn request(
        &mut self,
        now_us: u64,
        command: u8,
        args: &[u8],
        target: Option<(u8, u8)>,
        what: &str,
    ) -> u16 {
        let correlation = self.next_correlation;
        self.next_correlation = self.next_correlation.wrapping_add(1);
        let f = Frame {
            seq: self.host_seq,
            ticks: now_us as u32,
            message: Message::Request {
                correlation,
                command,
                args: args.to_vec(),
            },
        };
        self.host_seq = self.host_seq.wrapping_add(1);
        self.outbox.extend(f.encode());
        self.requests.sent += 1;
        self.pending.push(Pending {
            correlation,
            what: what.to_owned(),
            target,
            sent_us: now_us,
        });
        correlation
    }

    /// Shake the deck once. False when nothing here can, or the last one has
    /// not been answered yet: a click that comes late is worse than none.
    pub fn vibrate(&mut self, now_us: u64, effect: u8, strength: u8) -> bool {
        let there = self.value(subsystem::HAPTIC, field::haptic::PRESENT) == Some(1);
        if self.passive || !there || self.pending.iter().any(|p| p.what == VIBRATION) {
            return false;
        }
        self.request(
            now_us,
            command::VIBRATE,
            &[effect, strength],
            None,
            VIBRATION,
        );
        true
    }

    /// Check a SET against what the controller reported, without sending.
    pub fn check_set(&self, sub: u8, f: u8, value: i32) -> Result<(), SetError> {
        if self.passive {
            return Err(SetError::Recording);
        }
        let fld = self.field(sub, f).ok_or(SetError::Unknown)?;
        if !fld.writable {
            return Err(SetError::ReadOnly);
        }
        if let Some((lo, hi, step)) = range_fields(sub, f) {
            let (Some(min), Some(max)) = (self.value(sub, lo), self.value(sub, hi)) else {
                return Err(SetError::NoLimits);
            };
            if value < min || value > max {
                return Err(SetError::OutOfRange { min, max });
            }
            if let Some(step) = step.and_then(|s| self.value(sub, s)).filter(|s| *s > 0) {
                if (i64::from(value) - i64::from(min)) % i64::from(step) != 0 {
                    return Err(SetError::NotAligned { step });
                }
            }
        }
        if let Some(offered) = choice_field(sub, f) {
            let offered = self.value(sub, offered).ok_or(SetError::NoLimits)?;
            if !(0..31).contains(&value) || offered & (1 << value) == 0 {
                return Err(SetError::NotOffered);
            }
        }
        let percent = f == field::radio::POWER_PERCENT && Radio::from_subsystem(sub).is_some()
            || (sub, f) == (subsystem::FM_TRANSMITTER, field::fm::PERCENT);
        if sub == subsystem::LIGHTS && !crate::protocol::lights::valid(f, value) {
            return Err(SetError::NotOffered);
        }
        if percent && !(1..=100).contains(&value) {
            return Err(SetError::OutOfRange { min: 1, max: 100 });
        }
        if sub == subsystem::DC_SUPPLY && self.too_much_power(f, value) {
            return Err(SetError::TooMuchPower);
        }
        // A transmitter also has 2: outside the licence-free limits.
        let most = 1 + i32::from(f == field::radio::ARMED && Radio::from_subsystem(sub).is_some());
        if is_switch(sub, f) && !(0..=most).contains(&value) {
            return Err(SetError::NotOffered);
        }
        Ok(())
    }

    /// Would this setting let the DC supply take more than the battery can
    /// carry? A lower one never does.
    fn too_much_power(&self, f: u8, value: i32) -> bool {
        use field::dc;
        let get = |x| self.value(subsystem::DC_SUPPLY, x);
        let on = get(dc::OUTPUT) == Some(1);
        let (Some(max), Some(v), Some(i)) = (
            get(dc::POWER_MAX),
            get(dc::VOLTAGE_SET),
            get(dc::CURRENT_SET),
        ) else {
            return false;
        };
        let (new_v, new_i) = match f {
            dc::OUTPUT if value == 1 && !on => (v, i),
            dc::VOLTAGE_SET if on && value > v => (value, i),
            dc::CURRENT_SET if on && value > i => (v, value),
            _ => return false,
        };
        crate::protocol::power::too_much(new_v, new_i, max)
    }

    /// Could this packet be sent now?
    pub fn check_send(&self, radio: Radio, data: &[u8]) -> Result<(), SetError> {
        use crate::protocol::transmit::{airtime_us, longest};
        use field::radio as f;
        let get = |x| self.value(radio.subsystem(), x);
        if self.passive {
            return Err(SetError::Recording);
        }
        let armed = get(f::ARMED).ok_or(SetError::Unknown)?;
        if data.is_empty() || data.len() > longest(radio) {
            return Err(SetError::Length);
        }
        if get(f::POWER).is_none_or(|v| v == i32::MIN) {
            return Err(SetError::NotAllowed);
        }
        if armed == 0 {
            return Err(SetError::NotArmed);
        }
        if armed != 2 && get(f::RULE) != Some(field::radio_rule::PERMITTED) {
            return Err(SetError::NotConfirmed);
        }
        let us = airtime_us(radio, get(f::PRESET).unwrap_or(0), data.len());
        if i64::from(get(f::AIR_LEFT).unwrap_or(0)) * 1_000 < i64::from(us) {
            return Err(SetError::Airtime);
        }
        Ok(())
    }

    /// Check and queue one packet for a radio that is armed.
    pub fn send_packet(&mut self, now_us: u64, radio: Radio, data: &[u8]) -> Result<u16, SetError> {
        self.check_send(radio, data)?;
        let mut args = vec![radio.subsystem()];
        args.extend(data);
        Ok(self.request(now_us, command::TRANSMIT, &args, None, "send packet"))
    }

    /// Queue an infrared signal for the LED.
    pub fn send_infrared(
        &mut self,
        now_us: u64,
        s: &crate::infrared::Signal,
    ) -> Result<(), SetError> {
        if self.passive {
            return Err(SetError::Recording);
        }
        if self
            .field(subsystem::INFRARED, field::infrared::SENDING)
            .is_none()
        {
            return Err(SetError::Unknown);
        }
        if !s.sendable() {
            return Err(SetError::Length);
        }
        let target = Some((subsystem::INFRARED, field::infrared::SENDING));
        for args in s.requests() {
            self.request(now_us, command::SEND_INFRARED, &args, target, "infrared");
        }
        Ok(())
    }

    /// Check and queue a SET. Returns the correlation number.
    pub fn set(
        &mut self,
        now_us: u64,
        sub: u8,
        f: u8,
        value: i32,
        what: &str,
    ) -> Result<u16, SetError> {
        self.check_set(sub, f, value)?;
        let mut args = vec![sub, f];
        args.extend(value.to_le_bytes());
        Ok(self.request(now_us, command::SET, &args, Some((sub, f)), what))
    }
}

/// One spectrum sweep: power per bin across `span_hz` around `center_hz`.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    pub center_hz: u64,
    pub span_hz: u32,
    /// dB relative to full scale, low frequency first.
    pub db: Vec<f32>,
}

impl Sweep {
    pub fn bin_hz(&self, i: usize) -> f64 {
        let n = self.db.len().max(1) as f64;
        self.center_hz as f64 - f64::from(self.span_hz) / 2.0
            + (i as f64 + 0.5) * f64::from(self.span_hz) / n
    }
}

/// A source of spectrum sweeps.
pub trait SpectrumSource: Send {
    fn origin(&self) -> Origin;
    fn describe(&self) -> String;
    /// Retune. Returns an error the user can read when the frequency is not
    /// available.
    fn tune(&mut self, center_hz: u64) -> Result<(), String>;
    fn center_hz(&self) -> u64;
    /// The newest sweep, `dt_us` after the previous call. A receiver that
    /// has nothing new yet returns `None`.
    fn sweep(&mut self, dt_us: u64) -> Option<Sweep>;
    /// Fix the receiver's gain so levels can be compared between tunings, or
    /// return it to automatic. Refused by sources that have no gain.
    fn fix_gain(&mut self, _fixed: bool) -> Result<(), String> {
        Err("this source has no gain to fix".into())
    }
    /// A problem the source ran into since it started, if any.
    fn error(&self) -> Option<String> {
        None
    }
}

/// Synthetic spectrum: a noise floor and a few made-up signals. Exists so
/// the spectrum view can be built and tested before an RTL-SDR backend.
/// It shows no real radio activity.
pub struct SyntheticSpectrum {
    center_hz: u64,
    span_hz: u32,
    bins: usize,
    t_us: u64,
    rng: u64,
}

/// Tunings the synthetic source offers, in Hz.
pub const SYNTHETIC_PRESETS: [u64; 3] = [433_920_000, 868_300_000, 915_000_000];

impl SyntheticSpectrum {
    pub fn new(seed: u64) -> Self {
        Self {
            center_hz: SYNTHETIC_PRESETS[0],
            span_hz: 2_048_000,
            bins: 512,
            t_us: 0,
            rng: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
        }
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn add_power(db: &mut [f32], bin: f32, width: f32, peak_db: f32) {
    let lo = (bin - 4.0 * width).floor().max(0.0) as usize;
    let hi = ((bin + 4.0 * width).ceil() as usize).min(db.len());
    for (i, v) in db.iter_mut().enumerate().take(hi).skip(lo) {
        let x = (i as f32 - bin) / width;
        let p = peak_db - 6.0 * x * x;
        // Sum in linear power.
        let lin = 10f32.powf(*v / 10.0) + 10f32.powf(p / 10.0);
        *v = 10.0 * lin.log10();
    }
}

impl SpectrumSource for SyntheticSpectrum {
    fn origin(&self) -> Origin {
        Origin::Simulated
    }

    fn describe(&self) -> String {
        "Synthetic spectrum (no receiver)".into()
    }

    fn tune(&mut self, center_hz: u64) -> Result<(), String> {
        if SYNTHETIC_PRESETS.contains(&center_hz) {
            self.center_hz = center_hz;
            Ok(())
        } else {
            Err(format!(
                "the synthetic source offers only {} MHz",
                SYNTHETIC_PRESETS
                    .iter()
                    .map(|f| format!("{:.2}", *f as f64 / 1e6))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
    }

    fn center_hz(&self) -> u64 {
        self.center_hz
    }

    fn sweep(&mut self, dt_us: u64) -> Option<Sweep> {
        self.t_us += dt_us;
        let n = self.bins;
        let hz_per_bin = self.span_hz as f32 / n as f32;
        let to_bin = |offset_hz: f32| n as f32 / 2.0 + offset_hz / hz_per_bin;
        let mut db: Vec<f32> = (0..n)
            .map(|i| {
                // Noise floor with a gentle roll-off at the band edges.
                let edge = ((i as f32 / n as f32) - 0.5).abs() * 2.0;
                -96.0 - 6.0 * edge.powi(6) + 4.0 * self.random()
            })
            .collect();
        let t = self.t_us as f32 / 1e6;
        // A steady carrier.
        add_power(&mut db, to_bin(-420_000.0), 1.2, -48.0);
        // Two-tone FSK bursts, 40 % of the time.
        if (t * 1.7).fract() < 0.4 {
            let tone = if (t * 40.0).fract() < 0.5 {
                -25_000.0
            } else {
                25_000.0
            };
            add_power(&mut db, to_bin(260_000.0 + tone), 1.5, -62.0);
        }
        // A chirp sweeping 125 kHz for 0.4 s every 2.5 s.
        let phase = t % 2.5;
        if phase < 0.4 {
            let f = -180_000.0 - 62_500.0 + 125_000.0 * (phase / 0.4);
            add_power(&mut db, to_bin(f), 6.0, -70.0);
        }
        Some(Sweep {
            center_hz: self.center_hz,
            span_hz: self.span_hz,
            db,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::Session;
    use crate::protocol::Deframer;

    /// Drive a simulated controller through the same path the desktop
    /// app uses: transport bytes, deframer, session, devices.
    struct Rig {
        dev: SimDevice,
        deframer: Deframer,
        session: Session,
        devices: Devices,
        now: u64,
    }

    impl Rig {
        fn new() -> Self {
            Self {
                dev: SimDevice::new(3),
                deframer: Deframer::default(),
                session: Session::default(),
                devices: Devices::default(),
                now: 0,
            }
        }

        /// Advance both clocks and deliver everything both ways.
        fn run(&mut self, us: u64) {
            let end = self.now + us;
            while self.now < end {
                self.now += 20_000;
                let out = self.devices.take_outbox();
                if !out.is_empty() {
                    self.dev.receive(&out);
                }
                let mut bytes = Vec::new();
                self.dev.advance(self.now, &mut bytes);
                let (s, d, now) = (&mut self.session, &mut self.devices, self.now);
                self.deframer.push(&bytes, |r| match r {
                    Ok(f) => s.frame(f, now, |e| d.ingest(&e, now)),
                    Err(e) => s.error(e),
                });
                self.devices.tick(self.now);
            }
        }
    }

    #[test]
    fn can_is_silent_until_asked_and_its_bit_rate_can_be_found() {
        use crate::can::{Search, Step};
        use crate::protocol::field::can as c;
        let mut r = Rig::new();
        r.run(1_000_000);
        let sub = subsystem::CAN;
        assert_eq!(r.devices.value(sub, c::LISTEN), Some(0));
        assert_eq!(r.devices.can.total, 0, "nothing is heard while off");
        assert_eq!(
            r.devices.check_set(sub, c::LISTEN, 2),
            Err(SetError::NotOffered)
        );
        assert_eq!(
            r.devices.check_set(sub, c::BIT_RATE, 9),
            Err(SetError::NotOffered)
        );
        assert_eq!(
            r.devices.check_set(sub, c::LOST, 0),
            Err(SetError::ReadOnly)
        );
        // At a wrong rate there are errors and no frames.
        for (f, v) in [(c::BIT_RATE, 4), (c::LISTEN, 1)] {
            r.devices.set(r.now, sub, f, v, "can").unwrap();
        }
        r.run(2_000_000);
        assert_eq!(r.devices.can.total, 0);
        assert!(r.devices.value(sub, c::ERRORS).unwrap() > 0);
        let mut s = Search::new(r.devices.value(sub, c::BIT_RATES).unwrap());
        let found = loop {
            let at = r
                .devices
                .field(sub, c::BIT_RATE)
                .map(|f| (f.value, f.at_us));
            match s.step(r.now, at, r.devices.can.total) {
                Step::Set(v) => {
                    r.devices.set(r.now, sub, c::BIT_RATE, v, "rate").unwrap();
                }
                Step::Wait => {}
                end => break end,
            }
            r.run(20_000);
        };
        assert_eq!(found, Step::Found(6));
        r.run(3_000_000);
        let t = &r.devices.can;
        assert_eq!(t.rows().len(), 8);
        let first = t.rows().next().unwrap();
        assert_eq!(first.last.id, 0x0C1);
        assert_eq!(first.interval_us, Some(20_000));
        assert_eq!(r.session.stats.crc_errors, 0);
        // A new boot stops listening; what was heard stays.
        let heard = t.total;
        r.dev.reboot();
        r.now = 0;
        r.run(1_000_000);
        assert_eq!(r.devices.value(sub, c::LISTEN), Some(0));
        assert_eq!(r.devices.can.total, heard);
    }

    #[test]
    fn a_radio_sends_only_when_armed_and_is_kept_armed_by_the_host() {
        use crate::protocol::field::{radio as f, radio_rule as rule};
        let mut r = Rig::new();
        r.run(1_000_000);
        let sub = Radio::Lora.subsystem();
        let send = |r: &mut Rig| r.devices.send_packet(r.now, Radio::Lora, b"MV-DECK 1");
        let set = |r: &mut Rig, f, v| r.devices.set(r.now, sub, f, v, "radio").map(|_| ());
        assert_eq!(send(&mut r), Err(SetError::NotArmed));
        assert_eq!(r.devices.value(sub, f::POWER), Some(200), "1 % at first");
        set(&mut r, f::POWER_PERCENT, 16).unwrap();
        r.run(200_000);
        assert_eq!(r.devices.value(sub, f::POWER), Some(1_400));
        assert_eq!(r.devices.value(sub, f::RULE), Some(rule::PERMITTED));
        let refused = SetError::OutOfRange { min: 1, max: 100 };
        assert_eq!(set(&mut r, f::POWER_PERCENT, 101), Err(refused));
        set(&mut r, f::ARMED, 1).unwrap();
        r.run(5_000_000);
        assert_eq!(r.devices.armed(), Some(Radio::Lora), "kept alive");
        send(&mut r).unwrap();
        r.run(500_000);
        let log = &r.devices.radios[0];
        assert_eq!((log.total, log.sent), (0, 1));
        assert!(log.packets[0].sent);
        assert_eq!(r.devices.value(sub, f::SENT), Some(1));
        // Outside the limits each new setting needs a confirmation.
        for (field, v, why) in [
            (f::FREQUENCY, 915_000, rule::BAND),
            (f::POWER_PERCENT, 100, rule::BAND),
            (f::FREQUENCY, 868_100, rule::POWER),
        ] {
            set(&mut r, field, v).unwrap();
            r.run(200_000);
            assert_eq!(r.devices.value(sub, f::RULE), Some(why));
            assert_eq!(r.devices.value(sub, f::ARMED), Some(1));
            assert_eq!(send(&mut r), Err(SetError::NotConfirmed));
            set(&mut r, f::ARMED, 2).unwrap();
            r.run(200_000);
            assert_eq!(r.devices.armed(), Some(Radio::Lora));
            send(&mut r).unwrap();
            r.run(500_000);
        }
        set(&mut r, f::POWER_PERCENT, 16).unwrap();
        // The deck does not send into other people's networks at all.
        set(&mut r, f::PRESET, 7).unwrap();
        r.run(200_000);
        assert_eq!(send(&mut r), Err(SetError::NotAllowed));
        // SF12: one second a packet, and then the hour's share is used up.
        set(&mut r, f::PRESET, 5).unwrap();
        r.run(200_000);
        let mut n = 0;
        while send(&mut r).is_ok() {
            r.run(1_500_000);
            n += 1;
        }
        assert_eq!((n, send(&mut r)), (3, Err(SetError::Airtime)));
        assert_eq!(r.devices.radios[0].sent, 7);
        let no = r.devices.check_send(Radio::Lora, &[0; 61]);
        assert_eq!(no, Err(SetError::Length));
    }

    #[test]
    fn radios_hear_only_when_asked_and_only_what_matches() {
        use crate::protocol::field::{radio as f, radio_mode as mode};
        use crate::protocol::radio::Measure;
        let mut r = Rig::new();
        r.run(1_000_000);
        for radio in Radio::ALL {
            let (sub, k) = (radio.subsystem(), radio as usize);
            let set = |r: &mut Rig, f, v| {
                r.devices.set(r.now, sub, f, v, "radio").unwrap();
                r.run(100_000);
                assert_eq!(r.devices.value(sub, f), Some(v), "{radio:?}");
            };
            assert_eq!(r.devices.value(sub, f::MODE), Some(mode::OFF));
            assert_eq!(r.devices.radios[k].total, 0);
            set(&mut r, f::MODE, mode::LISTEN);
            r.run(10_000_000);
            let heard = r.devices.radios[k].total;
            assert!(heard >= 3, "{radio:?} heard {heard}");
            let last = r.devices.radios[k].packets.back().unwrap();
            assert_eq!(last.preset, Some(radio.presets()[0]));
            assert!(last.text().is_some());
            // Another modulation: the same signal is there but unreadable.
            set(&mut r, f::PRESET, 1);
            r.run(10_000_000);
            assert!(r.devices.radios[k].total <= heard + 1, "{radio:?}");
            set(&mut r, f::MODE, mode::SCAN);
            r.run(3_000_000);
            let scan = r.devices.radios[k].scan.clone().unwrap();
            assert!(scan.values.iter().all(Option::is_some), "{radio:?}");
            assert_eq!(scan.measure == Measure::Busy, radio == Radio::Nrf24);
            // The made-up node stands out where it sends.
            let khz = r.devices.value(sub, f::FREQUENCY).unwrap();
            let near = (scan.khz(scan.strongest().unwrap().0) - khz).abs();
            assert!(near <= scan.step_khz, "{radio:?} is {near} kHz off");
            assert_eq!(
                r.devices.check_set(sub, f::MODE, 3),
                Err(SetError::NotOffered)
            );
            assert_eq!(
                r.devices.check_set(sub, f::PRESET, 20),
                Err(SetError::NotOffered)
            );
            assert_eq!(
                r.devices.check_set(sub, f::LOST, 0),
                Err(SetError::ReadOnly)
            );
        }
        assert_eq!(r.session.stats.crc_errors, 0);
        r.dev.reboot();
        r.now = 0;
        r.run(1_000_000);
        for radio in Radio::ALL {
            let sub = radio.subsystem();
            assert_eq!(r.devices.value(sub, f::MODE), Some(mode::OFF));
        }
    }

    use crate::protocol::field::dc;

    #[test]
    fn the_clock_runs_and_takes_a_new_time() {
        use crate::protocol::{clock, field::clock as c, field::clock_status as is};
        let mut r = Rig::new();
        r.run(2_500_000);
        let (state, t) = r.devices.clock(r.now).unwrap();
        assert_eq!(state, is::RUNS);
        let first = t.unwrap();
        r.run(2_000_000);
        let (_, t) = r.devices.clock(r.now).unwrap();
        assert!((t.unwrap() - first - 2_000).abs() < 60, "{t:?} {first}");
        let new = clock::PLAUSIBLE + 1_000;
        r.devices
            .set(r.now, subsystem::CLOCK, c::TIME, new, "clock")
            .unwrap();
        r.run(1_500_000);
        let (_, t) = r.devices.clock(r.now).unwrap();
        let ms = t.unwrap() - (clock::EPOCH + i64::from(new)) * 1_000;
        assert!((1_300..1_600).contains(&ms), "{ms}");
        // An old time is not carried on by itself.
        assert_eq!(r.devices.clock(r.now + 4_000_000), Some((is::RUNS, None)));
    }

    #[test]
    fn the_fm_transmitter_needs_its_box_and_a_host() {
        use crate::protocol::field::fm as f;
        const SUB: u8 = subsystem::FM_TRANSMITTER;
        let mut r = Rig::new();
        r.run(600_000);
        let set = |r: &mut Rig, x, v| r.devices.set(r.now, SUB, x, v, "fm");
        for (x, v) in [(f::PERCENT, 0), (f::FREQUENCY, 108_000), (f::ON, 2)] {
            assert!(set(&mut r, x, v).is_err());
        }
        set(&mut r, f::ON, 1).unwrap();
        r.run(300_000);
        assert_eq!(
            r.devices.value(SUB, f::ON),
            Some(0),
            "refused without a box"
        );
        for (x, v) in [(f::PERCENT, 100), (f::SHIELDED, 1), (f::ON, 1)] {
            set(&mut r, x, v).unwrap();
        }
        r.run(3_000_000);
        // The host keeps it alive.
        assert_eq!(r.devices.value(SUB, f::ON), Some(1));
        assert_eq!(r.devices.value(SUB, f::LEVEL), Some(115));
        set(&mut r, f::ON, 0).unwrap();
        r.run(300_000);
        assert_eq!(r.devices.value(SUB, f::ON), Some(0));
        assert_eq!(r.devices.value(SUB, f::SHIELDED), Some(0));
    }

    #[test]
    fn simulator_reports_its_supply_and_accepts_settings() {
        let mut r = Rig::new();
        r.run(600_000);
        let d = &r.devices;
        assert!(d.has(capability::DC_SUPPLY) && d.has(capability::GENERATOR));
        for f in [
            dc::OUTPUT,
            dc::VOLTAGE_SET,
            dc::CURRENT_SET,
            dc::VOLTAGE_MIN,
            dc::VOLTAGE_MAX,
            dc::VOLTAGE_STEP,
            dc::MODE,
            dc::PROTECTION,
        ] {
            assert!(d.field(subsystem::DC_SUPPLY, f).is_some(), "field {f:#x}");
        }
        assert!(!d.field(subsystem::DC_SUPPLY, dc::MODE).unwrap().writable);
        assert_eq!(d.requests.accepted, 17, "every GET_STATE answered");
        // Set 5 V and 1 A, switch on, and watch the output follow.
        r.devices
            .set(
                r.now,
                subsystem::DC_SUPPLY,
                dc::VOLTAGE_SET,
                5_000_000,
                "5 V",
            )
            .unwrap();
        r.devices
            .set(
                r.now,
                subsystem::DC_SUPPLY,
                dc::CURRENT_SET,
                1_000_000,
                "1 A",
            )
            .unwrap();
        r.devices
            .set(r.now, subsystem::DC_SUPPLY, dc::OUTPUT, 1, "on")
            .unwrap();
        r.run(1_500_000);
        let d = &r.devices;
        assert_eq!(d.requests.refused + d.requests.timeouts, 0);
        assert_eq!(d.value(subsystem::DC_SUPPLY, dc::OUTPUT), Some(1));
        assert_eq!(
            d.value(subsystem::DC_SUPPLY, dc::VOLTAGE_SET),
            Some(5_000_000)
        );
        let v = d
            .sensor(crate::protocol::channel::DC_VOLTAGE, Unit::Microvolt)
            .unwrap();
        assert_eq!(v.calibration, Calibration::Synthetic);
        let last = v.last_valid().unwrap().value;
        assert!(
            (last - 5_000_000).abs() < 100_000
                || d.value(subsystem::DC_SUPPLY, dc::MODE) == Some(2),
            "{last}"
        );
    }

    #[test]
    fn mode_changes_are_reported_at_once() {
        let mut r = Rig::new();
        r.run(600_000);
        for (f, v) in [
            (dc::VOLTAGE_SET, 5_000_000),
            (dc::CURRENT_SET, 1_000_000),
            (dc::OUTPUT, 1),
        ] {
            r.devices
                .set(r.now, subsystem::DC_SUPPLY, f, v, "x")
                .unwrap();
        }
        // The mode is reported within one regulator step, not at the next
        // periodic status.
        r.run(200_000);
        assert_eq!(r.devices.value(subsystem::DC_SUPPLY, dc::MODE), Some(1));
        // The load steps to 4 Ω at 8 s: constant current at the 1 A limit.
        r.run(8_000_000 - r.now + 200_000);
        assert_eq!(r.devices.value(subsystem::DC_SUPPLY, dc::MODE), Some(2));
    }

    #[test]
    fn keepalives_hold_the_output_and_silence_drops_it() {
        let mut r = Rig::new();
        r.run(600_000);
        for (f, v) in [(dc::VOLTAGE_SET, 5_000_000), (dc::OUTPUT, 1)] {
            r.devices
                .set(r.now, subsystem::DC_SUPPLY, f, v, "x")
                .unwrap();
        }
        r.run(3_000_000);
        let d = &r.devices;
        assert_eq!(d.value(subsystem::DC_SUPPLY, dc::OUTPUT), Some(1));
        assert!(d.requests.keepalives >= 10, "{:?}", d.requests);
        assert!(d.requests.keepalive_acks >= 10);
        assert_eq!(d.requests.unmatched, 0);
        assert_eq!(d.requests.timeouts, 0);
        // The host goes quiet: the controller switches off and latches.
        r.devices.passive = true;
        r.run(1_600_000);
        r.devices.passive = false;
        let d = &r.devices;
        assert_eq!(d.value(subsystem::DC_SUPPLY, dc::OUTPUT), Some(0));
        assert_eq!(
            d.value(subsystem::DC_SUPPLY, dc::PROTECTION),
            Some(crate::protocol::field::protection::LINK_LOST)
        );
        assert!(d.logs.iter().any(|l| l.2.contains("no host frame")));
    }

    #[test]
    fn rf_and_multimeter_follow_the_same_rules() {
        use crate::protocol::field::{meter, meter_function as mf, rf};
        const RF: u8 = subsystem::RF_GENERATOR;
        const METER: u8 = subsystem::MULTIMETER;
        let mut r = Rig::new();
        r.run(600_000);
        let d = &r.devices;
        assert_eq!(d.value(RF, rf::OUTPUT), Some(0), "off at boot");
        assert_eq!(d.value(RF, rf::LEVEL_POWER + 3), Some(500));
        assert!(matches!(
            d.check_set(RF, rf::FREQUENCY, 34_999),
            Err(SetError::OutOfRange { .. })
        ));
        assert_eq!(d.check_set(RF, rf::LEVEL, 4), Err(SetError::NotOffered));
        assert_eq!(d.check_set(RF, rf::OUTPUT, 2), Err(SetError::NotOffered));
        assert_eq!(d.check_set(RF, rf::LOCKED, 1), Err(SetError::ReadOnly));
        assert_eq!(
            d.check_set(METER, meter::FUNCTION, 9),
            Err(SetError::NotOffered)
        );
        // No reading before a function is chosen; the right unit after.
        assert!(d
            .sensor(crate::protocol::channel::METER, Unit::Milliohm)
            .is_none());
        for (sub, f, v) in [
            (METER, meter::FUNCTION, mf::RESISTANCE),
            (RF, rf::FREQUENCY, 868_300),
            (RF, rf::OUTPUT, 1),
        ] {
            r.devices.set(r.now, sub, f, v, "x").unwrap();
        }
        r.run(2_500_000);
        let d = &r.devices;
        assert!(d
            .sensor(crate::protocol::channel::METER, Unit::Milliohm)
            .and_then(|s| s.last_valid())
            .is_some());
        assert_eq!(d.value(RF, rf::FREQUENCY), Some(868_300));
        assert_eq!(d.value(RF, rf::OUTPUT), Some(1), "keepalives hold it");
        assert_eq!(d.value(RF, rf::LOCKED), Some(1));
        // The host goes quiet: the transmitter stops by itself.
        r.devices.passive = true;
        r.run(1_600_000);
        assert_eq!(r.devices.value(RF, rf::OUTPUT), Some(0));
        assert!(r.devices.logs.iter().any(|l| l.2.contains("RF output off")));
    }

    #[test]
    fn host_refuses_what_the_controller_did_not_offer() {
        let mut d = Devices::default();
        // Nothing reported yet: nothing can be set.
        assert_eq!(
            d.check_set(subsystem::DC_SUPPLY, dc::VOLTAGE_SET, 1),
            Err(SetError::Unknown)
        );
        let put = |d: &mut Devices, f: u8, v: i32, w: bool| {
            d.state.entry(subsystem::DC_SUPPLY).or_default().insert(
                f,
                Field {
                    value: v,
                    writable: w,
                    at_us: 0,
                },
            );
        };
        put(&mut d, dc::VOLTAGE_SET, 0, true);
        assert_eq!(
            d.check_set(subsystem::DC_SUPPLY, dc::VOLTAGE_SET, 1),
            Err(SetError::NoLimits),
            "a writable setpoint without limits is still refused"
        );
        put(&mut d, dc::VOLTAGE_MIN, 0, false);
        put(&mut d, dc::VOLTAGE_MAX, 10_000_000, false);
        put(&mut d, dc::VOLTAGE_STEP, 10_000, false);
        assert_eq!(
            d.check_set(subsystem::DC_SUPPLY, dc::VOLTAGE_SET, 5_000_000),
            Ok(())
        );
        assert_eq!(
            d.check_set(subsystem::DC_SUPPLY, dc::VOLTAGE_SET, 10_010_000),
            Err(SetError::OutOfRange {
                min: 0,
                max: 10_000_000
            })
        );
        assert_eq!(
            d.check_set(subsystem::DC_SUPPLY, dc::VOLTAGE_SET, 5_000_001),
            Err(SetError::NotAligned { step: 10_000 })
        );
        put(&mut d, dc::MODE, 1, false);
        assert_eq!(
            d.check_set(subsystem::DC_SUPPLY, dc::MODE, 2),
            Err(SetError::ReadOnly)
        );
        put(&mut d, dc::OUTPUT, 0, true);
        assert_eq!(
            d.check_set(subsystem::DC_SUPPLY, dc::OUTPUT, 2),
            Err(SetError::NotOffered)
        );
        assert!(d.take_outbox().is_empty(), "checks send nothing");
    }

    #[test]
    fn device_refusals_and_silence_are_reported() {
        let mut r = Rig::new();
        r.run(600_000);
        // Protection latched: switching on is refused as unsafe.
        r.dev.trip_protection();
        r.run(300_000);
        assert_ne!(
            r.devices.value(subsystem::DC_SUPPLY, dc::PROTECTION),
            Some(0)
        );
        r.devices
            .set(r.now, subsystem::DC_SUPPLY, dc::OUTPUT, 1, "on")
            .unwrap();
        r.run(200_000);
        let res = r
            .devices
            .result_for(subsystem::DC_SUPPLY, dc::OUTPUT)
            .unwrap();
        assert_eq!(res.outcome, Outcome::Refused(status::UNSAFE));
        // Clearing protection is a write of 0, then switching on works.
        r.devices
            .set(r.now, subsystem::DC_SUPPLY, dc::PROTECTION, 0, "clear")
            .unwrap();
        r.devices
            .set(r.now, subsystem::DC_SUPPLY, dc::OUTPUT, 1, "on")
            .unwrap();
        r.run(300_000);
        assert_eq!(
            r.devices.value(subsystem::DC_SUPPLY, dc::PROTECTION),
            Some(0)
        );
        assert_eq!(r.devices.value(subsystem::DC_SUPPLY, dc::OUTPUT), Some(1));
        // A request into the void times out.
        let mut passive = Devices {
            passive: true,
            ..Devices::default()
        };
        passive
            .state
            .entry(subsystem::DC_SUPPLY)
            .or_default()
            .insert(
                dc::OUTPUT,
                Field {
                    value: 0,
                    writable: true,
                    at_us: 0,
                },
            );
        assert_eq!(
            passive.set(0, subsystem::DC_SUPPLY, dc::OUTPUT, 1, "on"),
            Err(SetError::Recording)
        );
        assert!(passive.take_outbox().is_empty());
        let mut lonely = Devices::default();
        lonely.request(0, command::PING, &[], None, "ping");
        lonely.tick(REQUEST_TIMEOUT_US + 1);
        assert_eq!(lonely.results.back().unwrap().outcome, Outcome::Timeout);
        assert_eq!(lonely.requests.timeouts, 1);
        assert!(lonely.pending.is_empty());
    }

    #[test]
    fn a_reboot_forgets_reported_state() {
        let mut r = Rig::new();
        r.run(600_000);
        assert!(!r.devices.state.is_empty());
        r.dev.reboot();
        r.now = 0;
        // The device clock restarts; the session sees a new boot id.
        let mut bytes = Vec::new();
        r.dev.advance(10, &mut bytes);
        let (s, d) = (&mut r.session, &mut r.devices);
        r.deframer.push(&bytes, |x| {
            if let Ok(f) = x {
                s.frame(f, 10_000_000, |e| d.ingest(&e, 10_000_000));
            }
        });
        assert!(r.devices.state.is_empty());
    }

    #[test]
    fn synthetic_spectrum_is_bounded_and_tunes_only_its_presets() {
        let mut s = SyntheticSpectrum::new(1);
        assert_eq!(s.origin(), Origin::Simulated);
        let w = s.sweep(100_000).unwrap();
        assert_eq!(w.db.len(), 512);
        assert!(w
            .db
            .iter()
            .all(|v| v.is_finite() && (-110.0..0.0).contains(v)));
        // The steady carrier stands out of the floor.
        let peak = w.db.iter().copied().fold(f32::MIN, f32::max);
        assert!(peak > -55.0, "{peak}");
        let i = w.db.iter().position(|v| *v == peak).unwrap();
        assert!((w.bin_hz(i) - (433_920_000.0 - 420_000.0)).abs() < 8_000.0);
        assert!(s.tune(868_300_000).is_ok());
        assert_eq!(s.sweep(100_000).unwrap().center_hz, 868_300_000);
        assert!(s.tune(100_000_000).is_err());
        assert_eq!(s.center_hz(), 868_300_000);
    }

    #[test]
    fn a_recorded_session_plays_back_in_time_and_takes_no_commands() {
        use crate::rawlog::{Limits, RawLog, TX};
        let dir = std::env::temp_dir().join(format!("mv-deck-rec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Record 300 ms of the simulator, and one request the host sent.
        let mut dev = SimDevice::new(4);
        let mut log = RawLog::create(&dir, Limits::default(), "test").unwrap();
        let mut sent = 0;
        for step in 1..=15u64 {
            let mut bytes = Vec::new();
            dev.advance(step * 20_000, &mut bytes);
            sent += bytes.len();
            log.write(1_000_000 + step * 20_000, &bytes).unwrap();
        }
        drop(log);
        let mut tx = RawLog::create_named(&dir, TX, Limits::default()).unwrap();
        tx.write(1_100_000, &[1, 2, 3]).unwrap();
        drop(tx);
        assert_eq!(
            crate::rawlog::read_named(&dir, TX).unwrap(),
            [(1_100_000, vec![1, 2, 3])]
        );
        // Played back: every byte, in order, no sooner than recorded.
        let mut t = RecordingTransport::open(&dir).unwrap();
        t.tick = Duration::from_millis(2);
        assert_eq!(t.origin(), Origin::Recorded);
        let start = Instant::now();
        let mut got = Vec::new();
        let mut buf = [0u8; 64];
        while !t.finished() && start.elapsed() < Duration::from_secs(3) {
            let n = t.read(&mut buf).unwrap();
            got.extend_from_slice(&buf[..n]);
        }
        assert_eq!(got.len(), sent);
        assert!(
            start.elapsed() >= Duration::from_millis(250),
            "{:?}",
            start.elapsed()
        );
        let mut d = Deframer::default();
        let mut ok = 0;
        d.push(&got, |r| {
            assert!(r.is_ok());
            ok += 1;
        });
        assert!(ok > 5);
        assert_eq!(
            t.write(&[0]).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(RecordingTransport::open(&empty).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sim_transport_speaks_the_wire_format() {
        let mut t = SimTransport::new(9);
        t.tick = Duration::from_millis(1);
        let mut buf = [0u8; 4096];
        let mut d = Deframer::default();
        let mut frames = 0;
        let end = Instant::now() + Duration::from_millis(300);
        while Instant::now() < end {
            let n = t.read(&mut buf).unwrap();
            d.push(&buf[..n], |r| {
                assert!(r.is_ok());
                frames += 1;
            });
        }
        assert!(frames > 3, "{frames}");
        assert!(t.simulate(SimControl::Cable(false)));
        assert!(t.write(&[0]).is_err(), "unplugged cable refuses writes");
    }

    #[test]
    fn the_battery_empties_and_a_missing_reading_is_no_battery() {
        use crate::battery::{Guard, State};
        let mut dev = SimDevice::new(3);
        let mut d = Devices::default();
        assert_eq!(d.battery(), None);
        let mut session = crate::link::Session::default();
        let mut deframer = crate::protocol::Deframer::default();
        let mut guard = Guard::default();
        let mut run = |dev: &mut SimDevice, d: &mut Devices, from: u64, to: u64| {
            let mut state = guard.state();
            for k in from * 10..to * 10 {
                let now = k * 100_000;
                let mut bytes = Vec::new();
                dev.receive(&d.take_outbox());
                dev.advance(now, &mut bytes);
                deframer.push(&bytes, |r| {
                    session.frame(r.unwrap(), now, |e| d.ingest(&e, now));
                });
                d.tick(now);
                state = guard.update(now, d.battery());
            }
            state
        };
        assert_eq!(run(&mut dev, &mut d, 0, 5), State::Good);
        let b = d.battery().unwrap();
        assert_eq!((b.external, b.ua), (Some(false), Some(1_400_000)));
        dev.next_battery();
        assert!(matches!(
            run(&mut dev, &mut d, 5, 30),
            State::Countdown { .. }
        ));
        dev.next_battery();
        assert_eq!(run(&mut dev, &mut d, 30, 32), State::External);
        // Nothing here can be switched off, so nothing is offered.
        use field::power::OFF_IN;
        assert_eq!(
            d.check_set(subsystem::POWER, OFF_IN, 10),
            Err(SetError::ReadOnly)
        );
    }

    #[test]
    fn a_click_is_dropped_rather_than_late() {
        let mut d = Devices::default();
        assert!(!d.vibrate(0, 1, 2), "no motor");
        let there = Field {
            value: 1,
            writable: false,
            at_us: 0,
        };
        d.state
            .entry(subsystem::HAPTIC)
            .or_default()
            .insert(field::haptic::PRESENT, there);
        assert!(d.vibrate(0, 1, 2));
        assert!(!d.vibrate(50_000, 1, 2), "the last one is unanswered");
        assert_eq!(d.requests.sent, 1);
        assert!(!d.awaited());
        d.request(0, command::GET_STATE, &[], None, "read state");
        assert!(d.awaited());
        d.pending.clear();
        d.passive = true;
        assert!(!d.vibrate(0, 1, 2), "a recording is only read");
    }
}
