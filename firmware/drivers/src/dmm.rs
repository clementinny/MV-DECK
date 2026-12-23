//! The multimeter on MVZ-DMM A2, behind the ISO1640: ADS1115 at 0x49, INA226
//! at 0x44 and the TCA9535 at 0x22 that switches the ranges and the relay.
//!
//! [`Dmm::step`] does one short bus transfer at a time, so the main loop goes
//! on while a reading takes shape. Voltages are relative to COM. The circuit
//! and its limits are in `docs/hardware/dmm.md`.
//!
//! The relay K1 connects the V terminal to the circuit that sends a current
//! out. It stays open in the voltage, current and power functions, because
//! only 10 MΩ then hangs on the terminal. It closes only after the terminal
//! has been found free of a foreign voltage.
//!
//! Readings use the nominal parts. Calibration is not done here.
use crate::ads1115::{self, Ads1115, Input, Range, Rms, CONVERSION_860_US};
use crate::expander::Expander;
use crate::ina226::{self, Ina226};
use embedded_hal::i2c::I2c;
use mv_deck_protocol::field::{meter as f, meter_function as mf, meter_status as st};
use mv_deck_protocol::{meter, status, Quality, Unit};

pub const CONTROL_LINES: u8 = 0x22;

/// Contacts of the TCA9535. The lowest three are the switch's address.
mod pin {
    pub const ADDRESS: u16 = 0b111;
    pub const ENABLE: u16 = 1 << 3;
    pub const RELAY: u16 = 1 << 4;
    pub const UNUSED: u16 = 0xFF00;
}
/// Switch position that discharges through 499 Ω.
const DISCHARGE: u16 = 4;

const AIN_SENSE: Input = Input::Single(1);
const AIN_SOURCE: Input = Input::Single(2);
const AIN_BIAS: Input = Input::Single(3);

/// The divider at the V terminal, and what it leaves of a voltage.
const DIVIDER_OHM: i64 = 10_030_000;
const DIVIDER_RATIO_PERCENT: i64 = 1_003;
/// Range resistors, 0.1 %, and the switch in series with each: 4 Ω typical
/// at 3.3 V.
const RANGE_OHM: [i64; 4] = [499, 10_000, 100_000, 1_000_000];
const SWITCH_OHM: i64 = 4;
/// R18 and R19 between the switch and the relay.
const PROTECT_OHM: i64 = 2_200;
/// At this resistance the next range takes over, and a tenth below it the
/// range gives back.
const RANGE_UP_MILLIOHM: [i64; 3] = [5_000_000, 60_000_000, 600_000_000];

/// Below this the divider's lower end nears the amplifier's rail.
const LINEAR_UV: i32 = 1_450_000;
/// The terminal may carry this much before K1 closes: a capacitor left from
/// the last measurement, not a live circuit.
const FREE_UV: (i32, i32) = (-300_000, 3_300_000);
/// The sense input this far outside the source means a foreign voltage.
const FOREIGN_UV: i32 = 50_000;
const REFERENCE_UV: (i32, i32) = (2_900_000, 3_100_000);

const SHORT_US: u64 = 20_000;
const HALF_US: u64 = 100_000;
const FULL_US: u64 = ads1115::RMS_WINDOW_US;
/// The relay closes and stops bouncing within 5 ms; the 1 MΩ range charges
/// the leads.
const SETTLE_US: u64 = 20_000;
const BLOCKED_US: u64 = 1_000_000;

/// The capacitor's voltage is followed between these two.
const CHARGE_FROM_UV: i32 = 250_000;
const CHARGE_TO_UV: i32 = 1_250_000;
const DISCHARGED_UV: i32 = 100_000;
/// Fewer samples between them and the next larger resistor is tried.
const CHARGE_SAMPLES: u32 = 15;
const CHARGE_LIMIT_US: u64 = 1_500_000;
/// With the smallest resistor there is no other range to try.
const CHARGE_LIMIT_LAST_US: u64 = 3_000_000;
const DISCHARGE_LIMIT_US: u64 = 30_000_000;
/// A capacitor that takes longer than this is announced as slow.
const SLOW_US: u64 = 500_000;
/// Bus errors in a row before the board counts as gone.
const ERRORS: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output {
    pub unit: Unit,
    pub quality: Quality,
    pub value: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    /// A function was chosen: everything off, then its first phase.
    Enter,
    /// Bias, then the terminal, before K1 may close.
    CheckBias,
    CheckTerminal,
    /// The reference through an unloaded range resistor.
    Reference,
    /// Bias, then terminal against bias.
    Bias,
    Terminal,
    Alternating,
    Current,
    Source,
    Sense,
    Discharge,
    Charge,
    Blocked,
}

/// One charging curve: the integral of what is missing to the final voltage.
#[derive(Clone, Copy, Debug, Default)]
struct Curve {
    /// Time and voltage of the first sample and of the last one.
    first: Option<(u64, i32)>,
    last: (u64, i32),
    /// µV · µs, doubled.
    area: i64,
    samples: u32,
}

pub struct Dmm {
    adc: Ads1115,
    ina: Ina226,
    lines: Expander,
    pub present: bool,
    function: i32,
    status: i32,
    phase: Phase,
    since: u64,
    /// Nothing is read before this.
    next: u64,
    window: Rms,
    /// What the converter measures in this phase.
    input: Input,
    range: Range,
    terminal_range: Range,
    sense_range: Range,
    bias_uv: i32,
    reference_uv: i32,
    source_uv: i32,
    /// Position of the range switch.
    k: usize,
    curve: Curve,
    /// When the present single conversion started.
    started: Option<u64>,
    errors: u8,
}

impl Default for Dmm {
    fn default() -> Self {
        Self {
            adc: Ads1115 {
                address: ads1115::MULTIMETER_ADDRESS,
            },
            ina: Ina226 {
                address: ina226::MULTIMETER_ADDRESS,
            },
            lines: Expander::tca9535(CONTROL_LINES),
            present: false,
            function: mf::OFF,
            status: st::READY,
            phase: Phase::Idle,
            since: 0,
            next: 0,
            window: Rms::default(),
            input: AIN_BIAS,
            range: Range::Mv4096,
            terminal_range: Range::Mv2048,
            sense_range: Range::Mv4096,
            bias_uv: 0,
            reference_uv: 0,
            source_uv: 0,
            k: 0,
            curve: Curve::default(),
            started: None,
            errors: 0,
        }
    }
}

fn valid(unit: Unit, value: i64) -> Option<Output> {
    i32::try_from(value).ok().map(|value| Output {
        unit,
        quality: Quality::Valid,
        value,
    })
}

fn no_value(unit: Unit, quality: Quality) -> Option<Output> {
    Some(Output {
        unit,
        quality,
        value: 0,
    })
}

/// `value` when it is inside the design range with `percent` to spare.
fn within(unit: Unit, function: i32, value: i64, percent: i64) -> Option<Output> {
    let (_, hi) = meter::design_range(function)?;
    if value.abs() > i64::from(hi) * (100 + percent) / 100 {
        return no_value(unit, Quality::OutOfRange);
    }
    valid(unit, value)
}

impl Dmm {
    /// Look for the board and put everything at rest. The INA226 is the only
    /// part that says what it is, so all three have to answer.
    pub fn find<B: I2c>(&mut self, bus: &mut B) -> bool {
        self.present = self.ina.identify(bus).unwrap_or(false)
            && self.adc.answers(bus)
            && self.lines.release(bus).is_ok()
            && self.lines.drive_group(bus, pin::UNUSED, 0).is_ok();
        self.errors = 0;
        self.choose(mf::OFF);
        self.present
    }

    fn choose(&mut self, function: i32) {
        self.function = function;
        self.status = st::READY;
        self.phase = Phase::Enter;
        self.next = 0;
    }

    pub fn set(&mut self, field: u8, v: i32) -> u8 {
        if field != f::FUNCTION {
            return status::UNSUPPORTED;
        }
        if !self.present {
            return status::BUSY;
        }
        if !(mf::OFF..=mf::POWER).contains(&v) {
            return status::INVALID;
        }
        if v != self.function {
            self.choose(v);
        }
        status::OK
    }

    /// Changes when a field does.
    pub fn state(&self) -> (bool, i32, i32, i32) {
        (self.present, self.function, self.status, self.resistor())
    }

    /// The range resistor in use. Reported before the readings taken with it.
    fn resistor(&self) -> i32 {
        match self.function {
            mf::RESISTANCE | mf::CONTINUITY | mf::CAPACITANCE => self.k as i32,
            _ => 0,
        }
    }

    pub fn fields(&self) -> [(u8, i32, bool); 7] {
        let (lo, hi) = meter::design_range(self.function).unwrap_or((0, 0));
        let open = if self.function == mf::DC_VOLTAGE {
            meter::OPEN_VOLTAGE_UV
        } else {
            0
        };
        let offered = if self.present {
            (1 << (mf::POWER + 1)) - 1
        } else {
            0
        };
        // The range first: a new function never shows an old range.
        [
            (f::RANGE_MIN, lo, false),
            (f::RANGE_MAX, hi, false),
            (f::OPEN_READS, open, false),
            (f::STATUS, self.status, false),
            (f::RANGE, self.resistor(), false),
            (f::FUNCTION, self.function, self.present),
            (f::FUNCTIONS, offered, false),
        ]
    }

    /// These functions need regular samples; slow work elsewhere should wait.
    pub fn hurried(&self) -> bool {
        matches!(self.function, mf::AC_VOLTAGE | mf::CAPACITANCE)
    }

    /// One short piece of work. `clock` gives the time in µs. After three
    /// errors in a row `present` is false and the function is off.
    pub fn step<B: I2c>(&mut self, bus: &mut B, clock: impl Fn() -> u64) -> Option<Output> {
        if !self.present || self.phase == Phase::Idle || clock() < self.next {
            return None;
        }
        match self.work(bus, &clock) {
            Ok(out) => {
                self.errors = 0;
                out
            }
            Err(_) => {
                self.errors += 1;
                let function = self.function;
                self.choose(function);
                if self.errors >= ERRORS {
                    self.present = false;
                    self.function = mf::OFF;
                    self.phase = Phase::Idle;
                }
                None
            }
        }
    }

    /// Everything off: K1 open, the switch open.
    fn rest<B: I2c>(&mut self, bus: &mut B) -> Result<(), B::Error> {
        let all = pin::ADDRESS | pin::ENABLE | pin::RELAY;
        self.lines.drive_group(bus, all, 0)
    }

    /// Switch position with the relay open or closed.
    fn connect<B: I2c>(&mut self, bus: &mut B, to: u16, relay: bool) -> Result<(), B::Error> {
        let all = pin::ADDRESS | pin::ENABLE | pin::RELAY;
        let relay = if relay { pin::RELAY } else { 0 };
        self.lines.drive_group(bus, all, to | pin::ENABLE | relay)
    }

    /// Begin a phase that averages one input for `window` µs, `settle` µs
    /// from now.
    fn average(
        &mut self,
        now: u64,
        phase: Phase,
        (input, range): (Input, Range),
        (settle, window): (u64, u64),
    ) {
        self.phase = phase;
        self.since = now;
        self.input = input;
        self.range = range;
        self.started = None;
        self.window = Rms::over(window);
        self.next = now + settle;
    }

    fn block<B: I2c>(&mut self, bus: &mut B, now: u64, why: i32) -> Result<(), B::Error> {
        self.rest(bus)?;
        self.status = why;
        self.phase = Phase::Blocked;
        self.next = now + BLOCKED_US;
        Ok(())
    }

    fn unit(&self) -> Unit {
        match self.function {
            mf::DC_CURRENT => Unit::Microamp,
            mf::RESISTANCE | mf::CONTINUITY => Unit::Milliohm,
            mf::CAPACITANCE => Unit::Picofarad,
            mf::POWER => Unit::Microwatt,
            _ => Unit::Microvolt,
        }
    }

    fn half(&self) -> u64 {
        if self.function == mf::CONTINUITY {
            SHORT_US
        } else {
            HALF_US
        }
    }

    fn measure_source(&mut self, now: u64, settle: u64) {
        let input = (AIN_SOURCE, Range::Mv4096);
        let times = (settle, self.half());
        self.average(now, Phase::Source, input, times);
    }

    fn work<B: I2c>(
        &mut self,
        bus: &mut B,
        clock: &impl Fn() -> u64,
    ) -> Result<Option<Output>, B::Error> {
        let now = clock();
        match self.phase {
            Phase::Idle => return Ok(None),
            Phase::Enter | Phase::Blocked => {
                self.enter(bus, now)?;
                return Ok(None);
            }
            Phase::Current => {
                self.next = now + ina226::AVERAGED_US;
                let ua = self.current(bus)?;
                return Ok(within(Unit::Microamp, mf::DC_CURRENT, ua, 10));
            }
            Phase::Discharge | Phase::Charge => return self.capacitor(bus, clock),
            _ => {}
        }
        // Each sample is a conversion of its own, so the time it belongs to is
        // known whatever the main loop does between.
        let Some(t) = self.started.take() else {
            return self.convert(bus, clock).map(|()| None);
        };
        let (uv, mut clipped) = self.adc.latest(bus, self.range)?;
        if matches!(self.phase, Phase::Terminal | Phase::Alternating) {
            clipped |= uv.abs() > LINEAR_UV;
        }
        let Some(r) = self.window.push(t, uv, clipped) else {
            return Ok(None);
        };
        let Some(r) = r else {
            // Too few samples arrived. The window has started again.
            return Ok(None);
        };
        let short = |input, range| ((input, range), (0, SHORT_US));
        match self.phase {
            Phase::CheckBias => {
                self.bias_uv = r.mean_uv;
                let (i, t) = short(Input::Difference03, Range::Mv2048);
                self.average(now, Phase::CheckTerminal, i, t);
            }
            Phase::CheckTerminal => {
                let v = self.terminal_uv(r.mean_uv);
                if r.clipped || v < i64::from(FREE_UV.0) || v > i64::from(FREE_UV.1) {
                    self.block(bus, now, st::VOLTAGE)?;
                    return Ok(no_value(self.unit(), Quality::SensorError));
                }
                self.connect(bus, 1, false)?;
                let (i, t) = short(AIN_SOURCE, Range::Mv4096);
                self.average(now, Phase::Reference, i, t);
            }
            Phase::Reference => {
                if !(REFERENCE_UV.0..=REFERENCE_UV.1).contains(&r.mean_uv) {
                    self.block(bus, now, st::FAULT)?;
                    return Ok(no_value(self.unit(), Quality::SensorError));
                }
                self.reference_uv = r.mean_uv;
                self.status = st::READY;
                self.k = 0;
                if self.function == mf::CAPACITANCE {
                    self.discharge(bus, now)?;
                } else {
                    self.connect(bus, 0, true)?;
                    self.measure_source(now, SETTLE_US);
                }
            }
            Phase::Bias => {
                self.bias_uv = r.mean_uv;
                let input = (Input::Difference03, self.terminal_range);
                self.average(now, Phase::Terminal, input, (0, FULL_US));
            }
            Phase::Terminal => {
                self.terminal_range = if r.clipped {
                    Range::Mv2048
                } else {
                    Range::holding(r.mean_uv)
                };
                let input = (AIN_BIAS, Range::Mv2048);
                self.average(now, Phase::Bias, input, (0, SHORT_US));
                if r.clipped && self.range != Range::Mv2048 {
                    // Only this range was too small.
                    return Ok(None);
                }
                let v = self.terminal_uv(r.mean_uv);
                let volts = if r.clipped {
                    no_value(Unit::Microvolt, Quality::OutOfRange)
                } else {
                    within(Unit::Microvolt, mf::DC_VOLTAGE, v, 5)
                };
                if self.function != mf::POWER {
                    return Ok(volts);
                }
                let ua = self.current(bus)?;
                let amps = within(Unit::Microamp, mf::DC_CURRENT, ua, 10);
                let good = |o: Option<Output>| o.is_some_and(|o| o.quality == Quality::Valid);
                if !good(volts) || !good(amps) {
                    return Ok(no_value(Unit::Microwatt, Quality::OutOfRange));
                }
                return Ok(valid(Unit::Microwatt, v * ua / 1_000_000));
            }
            Phase::Alternating => {
                if r.clipped {
                    return Ok(no_value(Unit::Microvolt, Quality::OutOfRange));
                }
                // 60 Hz is then read 0.25 % low.
                let rms = i64::from(ads1115::undo_averaging(r.rms_uv, 50));
                let v = rms * DIVIDER_RATIO_PERCENT / 100;
                return Ok(within(Unit::Microvolt, mf::AC_VOLTAGE, v, 5));
            }
            Phase::Source => {
                self.source_uv = r.mean_uv;
                let input = (AIN_SENSE, self.sense_range);
                self.average(now, Phase::Sense, input, (0, self.half()));
            }
            Phase::Sense => return self.sensed(bus, now, r.mean_uv, r.clipped),
            _ => {}
        }
        Ok(None)
    }

    fn enter<B: I2c>(&mut self, bus: &mut B, now: u64) -> Result<(), B::Error> {
        self.rest(bus)?;
        self.started = None;
        self.sense_range = Range::Mv4096;
        self.terminal_range = Range::Mv2048;
        let bias = (AIN_BIAS, Range::Mv2048);
        match self.function {
            mf::OFF => {
                // The converter sleeps after its last conversion.
                self.phase = Phase::Idle;
            }
            mf::DC_VOLTAGE | mf::POWER => {
                if self.function == mf::POWER {
                    self.ina.average_shunt(bus)?;
                }
                self.average(now, Phase::Bias, bias, (0, SHORT_US));
            }
            mf::AC_VOLTAGE => {
                let input = (Input::Difference03, Range::Mv2048);
                self.average(now, Phase::Alternating, input, (0, FULL_US));
            }
            mf::DC_CURRENT => {
                self.ina.average_shunt(bus)?;
                self.phase = Phase::Current;
                // The average under way ends first.
                self.next = now + 2 * ina226::AVERAGED_US;
            }
            _ => self.average(now, Phase::CheckBias, bias, (SETTLE_US, SHORT_US)),
        }
        Ok(())
    }

    /// The V terminal, from the difference between divider and bias.
    fn terminal_uv(&self, difference_uv: i32) -> i64 {
        i64::from(self.bias_uv) + i64::from(difference_uv) * DIVIDER_RATIO_PERCENT / 100
    }

    fn current<B: I2c>(&self, bus: &mut B) -> Result<i64, B::Error> {
        let uv = self.ina.shunt_uv(bus)?;
        Ok(i64::from(uv) * 1000 / i64::from(ina226::MULTIMETER_SHUNT_MILLIOHM))
    }

    /// Source and sense are known: resistance, continuity or a diode.
    fn sensed<B: I2c>(
        &mut self,
        bus: &mut B,
        now: u64,
        uv: i32,
        clipped: bool,
    ) -> Result<Option<Output>, B::Error> {
        let unit = self.unit();
        let top = self.reference_uv + FOREIGN_UV;
        if self.source_uv > top || uv > top || uv < -FOREIGN_UV {
            self.block(bus, now, st::VOLTAGE)?;
            return Ok(no_value(unit, Quality::SensorError));
        }
        let used = self.sense_range;
        self.sense_range = if clipped {
            Range::Mv4096
        } else {
            Range::holding(uv)
        };
        if clipped && used != Range::Mv4096 {
            self.measure_source(now, 0);
            return Ok(None);
        }
        if self.function == mf::DIODE {
            self.measure_source(now, 0);
            // With no current left there is nothing between the leads.
            return Ok(within(unit, mf::DIODE, i64::from(uv.max(0)), 0));
        }
        // The current through the range resistor, less what the divider takes.
        let drop = i64::from(self.reference_uv - self.source_uv);
        let divider = i64::from(uv - self.bias_uv) * 1_000_000 / DIVIDER_OHM;
        let pa = drop * 1_000_000 / (RANGE_OHM[self.k] + SWITCH_OHM) - divider;
        let milliohm = if pa > 0 {
            i64::from(uv.max(0)) * 1_000_000_000 / pa
        } else {
            i64::MAX / 200
        };
        if self.function == mf::RESISTANCE {
            let k = range_for(self.k, milliohm);
            if k != self.k {
                self.k = k;
                self.connect(bus, k as u16, true)?;
                self.sense_range = Range::Mv4096;
                self.measure_source(now, SETTLE_US);
                return Ok(None);
            }
        }
        self.measure_source(now, 0);
        Ok(within(unit, self.function, milliohm, 10))
    }

    fn discharge<B: I2c>(&mut self, bus: &mut B, now: u64) -> Result<(), B::Error> {
        self.connect(bus, DISCHARGE, true)?;
        self.phase = Phase::Discharge;
        self.input = AIN_SENSE;
        self.range = Range::Mv4096;
        self.since = now;
        self.started = None;
        self.next = now + SETTLE_US;
        Ok(())
    }

    /// Final voltage in µV and source resistance in Ω of the charging circuit,
    /// with the divider beside it.
    fn charger(&self) -> (i64, i64) {
        let r = RANGE_OHM[self.k] + SWITCH_OHM + PROTECT_OHM;
        let sum = r + DIVIDER_OHM;
        let v = i64::from(self.reference_uv) * DIVIDER_OHM + i64::from(self.bias_uv) * r;
        (v / sum, r * DIVIDER_OHM / sum)
    }

    fn convert<B: I2c>(&mut self, bus: &mut B, clock: &impl Fn() -> u64) -> Result<(), B::Error> {
        let rate = ads1115::Rate::Sps860;
        self.adc.start(bus, self.input, self.range, rate)?;
        let t = clock();
        self.started = Some(t);
        self.next = t + CONVERSION_860_US;
        Ok(())
    }

    /// Discharge and charge.
    fn capacitor<B: I2c>(
        &mut self,
        bus: &mut B,
        clock: &impl Fn() -> u64,
    ) -> Result<Option<Output>, B::Error> {
        let Some(t) = self.started.take() else {
            return self.convert(bus, clock).map(|()| None);
        };
        let (uv, _) = self.adc.latest(bus, self.range)?;
        let now = clock();
        let unit = Unit::Picofarad;
        if uv > self.reference_uv + FOREIGN_UV || uv < -FOREIGN_UV {
            self.block(bus, now, st::VOLTAGE)?;
            return Ok(no_value(unit, Quality::SensorError));
        }
        if self.phase == Phase::Discharge {
            if uv < DISCHARGED_UV {
                if self.status == st::NOT_DISCHARGING {
                    self.status = st::READY;
                }
                self.connect(bus, self.k as u16, true)?;
                self.phase = Phase::Charge;
                self.since = clock();
                self.curve = Curve::default();
            } else if now - self.since > DISCHARGE_LIMIT_US {
                self.since = now;
                self.status = st::NOT_DISCHARGING;
                return Ok(no_value(unit, Quality::SensorError));
            } else {
                self.slow(now);
            }
            return Ok(None);
        }
        self.slow(now);
        let (end, ohm) = self.charger();
        let c = &mut self.curve;
        if uv >= CHARGE_FROM_UV {
            if c.first.is_none() {
                c.first = Some((t, uv));
            } else {
                let missing = 2 * end - i64::from(uv) - i64::from(c.last.1);
                c.area += missing * (t - c.last.0) as i64;
            }
            c.last = (t, uv);
            c.samples += 1;
        }
        if uv < CHARGE_TO_UV {
            let limit = if self.k == 0 {
                CHARGE_LIMIT_LAST_US
            } else {
                CHARGE_LIMIT_US
            };
            if now - self.since < limit {
                return Ok(None);
            }
            let hopeless = uv < CHARGE_FROM_UV;
            let last = self.k == 0;
            self.k = if hopeless {
                0
            } else {
                self.k.saturating_sub(1)
            };
            self.discharge(bus, now)?;
            return Ok(if last {
                no_value(unit, Quality::OutOfRange)
            } else {
                None
            });
        }
        let c = *c;
        let quick = now - self.since < SLOW_US;
        if c.samples < CHARGE_SAMPLES {
            let last = self.k == RANGE_OHM.len() - 1;
            self.k = (self.k + 1).min(RANGE_OHM.len() - 1);
            self.discharge(bus, now)?;
            if quick {
                self.status = st::READY;
            }
            // Nothing connected, or too small.
            return Ok(if last {
                no_value(unit, Quality::OutOfRange)
            } else {
                None
            });
        }
        self.discharge(bus, now)?;
        if quick {
            self.status = st::READY;
        }
        let rise = i64::from(c.last.1 - c.first.map_or(0, |f| f.1));
        // Time constant over resistance; µs / Ω is µF.
        let pf = i128::from(c.area) * 500_000 / (i128::from(rise) * i128::from(ohm));
        let pf = i64::try_from(pf).unwrap_or(i64::MAX / 200);
        Ok(within(unit, mf::CAPACITANCE, pf, 10))
    }

    fn slow(&mut self, now: u64) {
        if self.status == st::READY && now - self.since > SLOW_US {
            self.status = st::MEASURING;
        }
    }
}

/// The range for a resistance, with a tenth between going up and down.
fn range_for(mut k: usize, milliohm: i64) -> usize {
    while k < 3 && milliohm > RANGE_UP_MILLIOHM[k] {
        k += 1;
    }
    while k > 0 && milliohm < RANGE_UP_MILLIOHM[k - 1] * 9 / 10 {
        k -= 1;
    }
    k
}

#[cfg(test)]
mod tests {
    //! The driver against a model of the board: the converter's timing, the
    //! switch, the relay, the divider, and what is on the terminals.
    use super::*;
    use core::cell::Cell;
    use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
    use std::boxed::Box;
    use std::rc::Rc;
    use std::vec::Vec;

    enum Load {
        Open,
        Ohm(f64),
        Volts(Box<dyn Fn(f64) -> f64>),
        /// Forward voltage at 1 mA, with 60 mV a decade.
        Diode(f64),
        /// Capacitance in F and its voltage.
        Farad(f64, f64),
    }

    struct Board {
        us: Rc<Cell<f64>>,
        regs: [u16; 4],
        config: u16,
        /// Settings of the conversion under way, its end, and the last result.
        running: Option<(u16, f64, f64)>,
        result: i16,
        /// Period of a conversion; its clock may be 10 % off.
        period: f64,
        load: Load,
        amps: f64,
        ina_config: u16,
        dead: bool,
        reference: f64,
        switch: f64,
        /// The highest voltage on the terminal while K1 was closed.
        closed_at: f64,
        relay_moves: u32,
    }

    impl Board {
        fn new(load: Load) -> Self {
            Self {
                us: Rc::new(Cell::new(1.0)),
                regs: [0xFFFF, 0xFFFF, 0, 0xFFFF],
                config: 0x8583,
                running: None,
                result: 0,
                period: 1e6 / 860.0,
                load,
                amps: 0.0,
                ina_config: 0x4127,
                dead: false,
                reference: 3.004,
                switch: 4.6,
                closed_at: 0.0,
                relay_moves: 0,
            }
        }
        /// A contact that is not an output rests low.
        fn lines(&self) -> u16 {
            self.regs[1] & !self.regs[3]
        }
        fn relay(&self) -> bool {
            self.lines() & pin::RELAY != 0
        }
        /// What the switch connects: voltage and resistance.
        fn source(&self) -> Option<(f64, f64)> {
            let l = self.lines();
            (l & pin::ENABLE != 0).then(|| match l & pin::ADDRESS {
                k @ 0..=3 => (
                    self.reference,
                    [499.0, 1e4, 1e5, 1e6][k as usize] + self.switch,
                ),
                _ => (0.0, 499.0 + self.switch),
            })
        }
        fn bias(&self) -> f64 {
            self.reference / 2.0
        }
        /// Everything that feeds the terminal: open voltage and resistance.
        fn feed(&self) -> (f64, f64) {
            let (g, mut i) = (1.0 / 10.03e6, self.bias() / 10.03e6);
            let mut g = g;
            if let (true, Some((v, r))) = (self.relay(), self.source()) {
                g += 1.0 / (r + 2200.0);
                i += v / (r + 2200.0);
            }
            (i / g, 1.0 / g)
        }
        fn terminal(&self, t: f64) -> f64 {
            let (v, r) = self.feed();
            match &self.load {
                Load::Open => v,
                Load::Ohm(x) => v * x / (x + r),
                Load::Volts(f) => f(t / 1e6),
                Load::Diode(vf) => {
                    let (mut lo, mut hi) = (0.0, v);
                    for _ in 0..60 {
                        let m = (lo + hi) / 2.0;
                        if 1e-3 * 10f64.powf((m - vf) / 0.06) > (v - m) / r {
                            hi = m;
                        } else {
                            lo = m;
                        }
                    }
                    lo
                }
                Load::Farad(_, v) => *v,
            }
        }
        fn input(&self, config: u16, t: f64) -> f64 {
            let v = self.terminal(t);
            let source = match self.source() {
                Some((s, r)) if self.relay() => v + (s - v) * 2200.0 / (2200.0 + r),
                Some((s, _)) => s,
                None => v,
            };
            let rail = |x: f64| x.clamp(-0.2, 3.27);
            let single = [
                rail(self.bias() + (v - self.bias()) / 10.03),
                rail(if self.relay() { v } else { 0.0 }),
                rail(source),
                self.bias(),
            ];
            match config >> 12 & 7 {
                1 => single[0] - single[3],
                n @ 4..=7 => single[usize::from(n) - 4],
                _ => panic!("input not used on this board"),
            }
        }
        fn begin(&mut self, at: f64) {
            let full =
                [6.144, 4.096, 2.048, 1.024, 0.512, 0.256][usize::from(self.config >> 9 & 7)];
            // The converter integrates over the whole conversion.
            let mean = (0..8)
                .map(|k| self.input(self.config, at + (f64::from(k) + 0.5) * self.period / 8.0))
                .sum::<f64>()
                / 8.0;
            let raw = (mean / full * 32768.0).round().clamp(-32768.0, 32767.0);
            self.running = Some((self.config, at + self.period, raw));
        }
        /// Let time pass, charging a capacitor and finishing conversions.
        fn pass(&mut self, us: f64) {
            let end = self.us.get() + us;
            loop {
                let next = self.running.map_or(end, |r| r.1.min(end));
                let (v, r) = self.feed();
                let dt = (next - self.us.get()) / 1e6;
                if let Load::Farad(c, u) = &mut self.load {
                    *u = v + (*u - v) * (-dt / (r * *c)).exp();
                }
                self.us.set(next);
                if self.relay() {
                    self.closed_at = self.closed_at.max(self.terminal(next).abs());
                }
                match self.running {
                    Some((config, at, raw)) if at <= end => {
                        self.result = raw as i16;
                        if config & 0x100 == 0 && self.config & 0x100 == 0 {
                            self.begin(at);
                        } else {
                            self.running = None;
                        }
                    }
                    _ => return,
                }
            }
        }
    }

    impl ErrorType for Board {
        type Error = ErrorKind;
    }

    impl I2c for Board {
        fn transaction(&mut self, a: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            let bytes: usize = ops
                .iter()
                .map(|o| match o {
                    Operation::Read(b) => b.len() + 1,
                    Operation::Write(b) => b.len() + 1,
                })
                .sum();
            // 100 kHz, nine bits a byte.
            self.pass(bytes as f64 * 90.0);
            if self.dead || ![0x22, 0x44, 0x49].contains(&a) {
                return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
            }
            let mut reg = 0;
            for op in ops {
                match op {
                    Operation::Write(b) => {
                        reg = b[0];
                        let Ok([x, y]) = <[u8; 2]>::try_from(&b[1..]) else {
                            continue;
                        };
                        match a {
                            0x22 => {
                                let was = self.relay();
                                self.regs[usize::from(reg / 2)] = u16::from_le_bytes([x, y]);
                                self.relay_moves += u32::from(was != self.relay());
                            }
                            0x44 => self.ina_config = u16::from_be_bytes([x, y]),
                            _ => {
                                self.config = u16::from_be_bytes([x, y]);
                                if self.running.is_none() {
                                    self.begin(self.us.get());
                                }
                            }
                        }
                    }
                    Operation::Read(b) => {
                        let v = match (a, reg) {
                            (0x44, 0xFE) => 0x5449,
                            (0x44, 0xFF) => 0x2260,
                            (0x44, 1) => (self.amps * 0.1 / 2.5e-6).round() as i16 as u16,
                            (0x49, 0) => self.result as u16,
                            (0x49, 1) => self.config,
                            _ => 0,
                        };
                        b.copy_from_slice(&v.to_be_bytes());
                    }
                }
            }
            Ok(())
        }
    }

    /// Runs for `seconds` in a main loop that does other things between two
    /// steps: usually 0.1 ms, and ten times a second the 2.4 ms that reading
    /// the other meters takes. That is locked to 50 Hz, the worst case.
    fn go(b: &mut Board, d: &mut Dmm, seconds: f64) -> Vec<Output> {
        let us = Rc::clone(&b.us);
        let clock = move || us.get() as u64;
        let end = b.us.get() + seconds * 1e6;
        let mut out = Vec::new();
        let mut other = b.us.get();
        while b.us.get() < end {
            out.extend(d.step(b, &clock));
            if b.us.get() >= other {
                other += 100_000.0;
                b.pass(2_400.0);
            }
            b.pass(100.0);
        }
        out
    }

    fn start(b: &mut Board, function: i32) -> Dmm {
        let mut d = Dmm::default();
        assert_eq!(d.set(f::FUNCTION, function), status::BUSY, "not found yet");
        assert!(d.find(b));
        assert_eq!(d.set(f::FUNCTION, function), status::OK);
        d
    }

    fn read(load: Load, function: i32, seconds: f64) -> (Output, Board, Dmm) {
        let mut b = Board::new(load);
        let mut d = start(&mut b, function);
        let out = go(&mut b, &mut d, seconds);
        let last = *out.last().unwrap_or_else(|| panic!("no reading"));
        (last, b, d)
    }

    fn near(o: Output, unit: Unit, want: f64, relative: f64, floor: f64) {
        assert_eq!((o.unit, o.quality), (unit, Quality::Valid), "{want}: {o:?}");
        let e = (f64::from(o.value) - want).abs();
        assert!(e <= want.abs() * relative + floor, "{want}: {o:?}");
    }

    #[test]
    fn dc_voltage_with_hum_and_the_relay_never_closes() {
        for v in [-12.0, -1.0, 0.0, 0.05, 1.5, 5.0, 12.0] {
            // 0.5 V of hum at 50 Hz rides on it.
            let hum = move |t: f64| v + 0.5 * (core::f64::consts::TAU * 50.0 * t).sin();
            for load in [
                Load::Volts(Box::new(move |_| v)),
                Load::Volts(Box::new(hum)),
            ] {
                let (o, b, _) = read(load, mf::DC_VOLTAGE, 1.5);
                near(o, Unit::Microvolt, v * 1e6, 0.002, 6_000.0);
                assert_eq!(b.relay_moves, 0);
            }
        }
        let (o, ..) = read(Load::Volts(Box::new(|_| 18.0)), mf::DC_VOLTAGE, 1.5);
        assert_eq!(o.quality, Quality::OutOfRange);
        let (o, _, d) = read(Load::Open, mf::DC_VOLTAGE, 1.5);
        near(o, Unit::Microvolt, 1.502e6, 0.001, 0.0);
        assert!(d.fields().contains(&(f::OPEN_READS, 1_500_000, false)));
    }

    #[test]
    fn ac_voltage_through_a_busy_main_loop() {
        for (hz, tolerance) in [(50.0, 0.01), (60.0, 0.014)] {
            for period in [1046.0, 1163.0, 1279.0] {
                for (k, rms) in [0.1, 1.0, 6.0].into_iter().cycle().take(21).enumerate() {
                    let wave = move |t: f64| {
                        let phase = core::f64::consts::TAU * (hz * t + k as f64 / 20.0);
                        0.8 + rms * 2f64.sqrt() * phase.sin()
                    };
                    let mut b = Board::new(Load::Volts(Box::new(wave)));
                    b.period = period;
                    let mut d = start(&mut b, mf::AC_VOLTAGE);
                    let out = go(&mut b, &mut d, 1.5);
                    assert!(out.len() >= 5);
                    for o in out {
                        near(o, Unit::Microvolt, rms * 1e6, tolerance, 2_000.0);
                    }
                    assert_eq!(b.relay_moves, 0);
                }
            }
        }
        let (o, ..) = read(
            Load::Volts(Box::new(|t| 14.0 * (314.16 * t).sin())),
            mf::AC_VOLTAGE,
            1.0,
        );
        assert_eq!(o.quality, Quality::OutOfRange);
    }

    #[test]
    fn resistance_in_every_range() {
        for ohm in [
            0.0, 1.0, 30.0, 470.0, 4_700.0, 10e3, 56e3, 100e3, 470e3, 1e6,
        ] {
            let (o, _, d) = read(Load::Ohm(ohm), mf::RESISTANCE, 3.0);
            near(o, Unit::Milliohm, ohm * 1e3, 0.005, 20.0);
            let k = [5e3, 6e4, 6e5].iter().filter(|x| ohm > **x).count() as i32;
            assert!(d.fields().contains(&(f::RANGE, k, false)), "{ohm}");
        }
        for load in [Load::Open, Load::Ohm(1.5e6)] {
            let (o, ..) = read(load, mf::RESISTANCE, 3.0);
            assert_eq!(o.quality, Quality::OutOfRange);
        }
    }

    #[test]
    fn ranges_do_not_flutter() {
        for (k, mohm) in RANGE_UP_MILLIOHM.into_iter().enumerate() {
            assert_eq!(range_for(k, mohm), k);
            assert_eq!(range_for(k, mohm + 1), k + 1);
            assert_eq!(range_for(k + 1, mohm * 95 / 100), k + 1);
            assert_eq!(range_for(3, mohm / 2), k);
        }
        assert_eq!(range_for(3, 0), 0);
    }

    #[test]
    fn continuity_answers_within_a_tenth_of_a_second() {
        let mut b = Board::new(Load::Open);
        let mut d = start(&mut b, mf::CONTINUITY);
        assert_eq!(
            go(&mut b, &mut d, 1.0).last().unwrap().quality,
            Quality::OutOfRange
        );
        for ohm in [20.0, 40.0] {
            b.load = Load::Ohm(ohm);
            let first = b.us.get();
            loop {
                let out = go(&mut b, &mut d, 0.005);
                if let Some(o) = out.iter().find(|o| {
                    o.quality == Quality::Valid
                        && (f64::from(o.value) - ohm * 1e3).abs() < ohm * 20.0
                }) {
                    assert!(o.value < 30_000 || ohm > 30.0);
                    break;
                }
                assert!(b.us.get() - first < 100_000.0, "{ohm} Ω too late");
            }
        }
    }

    #[test]
    fn diode_forward_and_reversed() {
        let (o, b, _) = read(Load::Diode(0.6), mf::DIODE, 1.5);
        // 60 mV a decade: 0.6 V at 1 mA is 0.597 V at the 0.89 mA flowing here.
        near(o, Unit::Microvolt, b.terminal(0.0) * 1e6, 0.002, 500.0);
        let (o, ..) = read(Load::Diode(1.9), mf::DIODE, 1.5);
        assert_eq!(o.quality, Quality::Valid, "a red LED");
        let (o, ..) = read(Load::Open, mf::DIODE, 1.5);
        assert_eq!(o.quality, Quality::OutOfRange);
    }

    #[test]
    fn capacitance_over_four_decades() {
        for (uf, seconds) in [
            (0.1, 2.0),
            (0.47, 3.0),
            (1.0, 4.0),
            (4.7, 4.0),
            (10.0, 4.0),
            (47.0, 4.0),
            (100.0, 4.0),
            (1000.0, 20.0),
        ] {
            for period in [1046.0, 1163.0, 1279.0] {
                // It arrives charged, as after another measurement.
                let mut b = Board::new(Load::Farad(uf * 1e-6, 2.0));
                b.period = period;
                let mut d = start(&mut b, mf::CAPACITANCE);
                let out = go(&mut b, &mut d, seconds);
                let o = *out.last().unwrap_or_else(|| panic!("{uf} µF"));
                near(o, Unit::Picofarad, uf * 1e6, 0.02, 0.0);
            }
        }
        for load in [Load::Open, Load::Farad(1e-9, 0.0), Load::Farad(5e-3, 0.0)] {
            let (o, ..) = read(load, mf::CAPACITANCE, 12.0);
            assert_eq!(o.quality, Quality::OutOfRange);
        }
        let (_, _, d) = read(Load::Farad(1e-3, 0.0), mf::CAPACITANCE, 20.0);
        assert_eq!(d.status, st::MEASURING, "it says that it is slow");
        let mut b = Board::new(Load::Volts(Box::new(|_| 1.0)));
        let mut d = start(&mut b, mf::CAPACITANCE);
        go(&mut b, &mut d, 32.0);
        assert_eq!(d.status, st::NOT_DISCHARGING);
    }

    #[test]
    fn the_relay_does_not_close_on_a_live_circuit() {
        for function in [mf::RESISTANCE, mf::CONTINUITY, mf::DIODE, mf::CAPACITANCE] {
            for v in [-12.0, -1.0, 5.0, 12.0] {
                let (o, mut b, mut d) = read(Load::Volts(Box::new(move |_| v)), function, 3.0);
                assert_eq!(o.quality, Quality::SensorError);
                assert_eq!((d.status, b.relay_moves), (st::VOLTAGE, 0));
                // It goes on by itself when the voltage is gone.
                b.load = Load::Ohm(100.0);
                go(&mut b, &mut d, 2.0);
                assert_ne!(d.status, st::VOLTAGE);
                assert!(b.relay());
                // A voltage that comes later opens the relay again.
                b.load = Load::Volts(Box::new(move |_| v));
                go(&mut b, &mut d, 0.5);
                assert_eq!(d.status, st::VOLTAGE);
                assert!(!b.relay());
            }
        }
    }

    #[test]
    fn current_and_power() {
        for amps in [0.5, 0.01, 0.0, -0.2] {
            let mut b = Board::new(Load::Volts(Box::new(|_| 5.0)));
            b.amps = amps;
            let mut d = start(&mut b, mf::DC_CURRENT);
            let o = *go(&mut b, &mut d, 1.0).last().unwrap();
            near(o, Unit::Microamp, amps * 1e6, 0.001, 25.0);
            assert_eq!(b.ina_config, 0x4925);
            assert_eq!(d.set(f::FUNCTION, mf::POWER), status::OK);
            let o = *go(&mut b, &mut d, 1.0).last().unwrap();
            near(o, Unit::Microwatt, amps * 5e6, 0.003, 200.0);
        }
        let mut b = Board::new(Load::Open);
        b.amps = 0.7;
        let mut d = start(&mut b, mf::DC_CURRENT);
        let o = *go(&mut b, &mut d, 1.0).last().unwrap();
        assert_eq!(o.quality, Quality::OutOfRange);
    }

    #[test]
    fn off_opens_the_relay_and_a_lost_board_is_noticed() {
        let (_, mut b, mut d) = read(Load::Ohm(1e3), mf::RESISTANCE, 1.5);
        assert!(b.relay());
        assert_eq!(d.set(f::FUNCTION, mf::OFF), status::OK);
        assert!(go(&mut b, &mut d, 0.5).is_empty());
        assert_eq!(b.lines() & 0x1F, 0);
        assert_eq!(d.set(f::FUNCTION, 9), status::INVALID);
        assert_eq!(d.set(f::RANGE_MAX, 1), status::UNSUPPORTED);
        assert_eq!(d.set(f::FUNCTION, mf::DC_VOLTAGE), status::OK);
        b.dead = true;
        assert!(go(&mut b, &mut d, 0.5).is_empty());
        assert_eq!(d.state(), (false, mf::OFF, st::READY, 0));
        assert_eq!(d.fields()[6], (f::FUNCTIONS, 0, false));
        assert!(!d.find(&mut b));
        b.dead = false;
        assert!(d.find(&mut b));
    }

    #[test]
    fn a_wrong_reference_is_a_fault() {
        let mut b = Board::new(Load::Ohm(1e3));
        b.reference = 2.7;
        let mut d = start(&mut b, mf::RESISTANCE);
        let o = *go(&mut b, &mut d, 1.0).last().unwrap();
        assert_eq!((o.quality, d.status), (Quality::SensorError, st::FAULT));
        assert_eq!(b.relay_moves, 0);
    }
}
