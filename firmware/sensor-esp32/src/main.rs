//! MV-DECK ZERO radio and sensor controller, ESP32-WROOM-32UE (U20), P04.
//!
//! No radio transmission is possible from this build:
//! - UART2 to the NanoPi R76S (`/dev/ttyS6`): RX on IO16, TX on IO17,
//!   115 200 baud 8N1, wire format version 1 (protocol P-01);
//! - HELLO at boot and every 5 s, HEARTBEAT every 500 ms, ACK to PING and
//!   GET_HELLO;
//! - TCA9548A on IO21/IO22: initialises the VL53L0X on channel 7 after
//!   checking its model ID (0xEE), then sends its range as SAMPLE channel
//!   2 in µm every 200 ms, with the device's own validity status;
//! - INA226 on channel 1, identified by its manufacturer and die IDs:
//!   bus voltage as SAMPLE channel 0 and shunt voltage as SAMPLE channel 3,
//!   both in µV every 100 ms and marked uncalibrated. The host turns the
//!   shunt voltage into current once the user enters the shunt resistance.
//!
//! - TH06 on channel 0: humidity and temperature as SAMPLE channels 5 and
//!   4 every second, its device-type byte logged at first contact;
//! - with the `generator` feature, the AD9833 on SPI (subsystem 2):
//!   frequency, phase and waveform; nominal amplitude and offset reported
//!   read only;
//! - with the `dc-supply` feature, the TPS55289 at 0x75 on the main bus
//!   (subsystem 1): setpoints, status and protection, output off, and the
//!   output's own INA226 at 0x41 when it is fitted, whose alert limit
//!   follows the setting. The watchdog of the independent cut-off is pulsed
//!   through the expander at 0x21 while the converter answers. Only
//!   `dc-output-unlocked` lets OUTPUT = 1 through, and only with both. While the output is on, a
//!   host frame must arrive at least every second or the output goes off
//!   and LINK_LOST latches.
//!
//! - with the `rf-generator` feature, the ADF4351 (subsystem 3) on the same
//!   SPI bus, with its latch, enable and lock lines on the expander at 0x21.
//!   For cables only. Only `rf-output-unlocked` lets OUTPUT = 1 through, and
//!   the output goes off without a host frame for 1 s or without lock.
//!
//! - CAN (subsystem 6), listening only and off at boot: frames as CAN
//!   messages, with lost frames and bus errors counted.
//!
//! - LoRa, CC1101 and nRF24L01+ (subsystems 8 to 10), listening only and
//!   off at boot: packets, and signal levels over a band. Every command
//!   passes `radio::Guard`, which lets nothing through that transmits.
//!
//! - with the `fm-transmit` feature, the Si4713 on channel 2 (subsystem 12),
//!   for use in a closed shielded box only. Off at boot, after every stop the
//!   box has to be confirmed again, and off without a host frame for 1 s.
//!
//! - MLX90614 on channel 7: the temperature of a surface and its own
//!   (channels 11 and 12), four times a second.
//!
//! - PN532 on channel 6 (subsystem 15): NFC tags, by reading only, and only
//!   while the host asks for it.
//!
//! - DRV2605L on channel 5 (subsystem 17): a click or a warning from the
//!   vibration motor, each ending by itself.
//!
//! - DS3231 on channel 2 (subsystem 13): the time as every second begins, its
//!   state, and setting it.
//!
//! - MPU6050 or MPU6500 on channel 3: all six axes as one MOTION message
//!   every 50 ms, uncalibrated.
//!
//! - a new program (subsystem 16), written beside the running one, checked,
//!   and started on trial. Only while every output is off.
//!
//! Untested on hardware; see docs/firmware.md.
#![no_std]
#![no_main]

mod canbus;
mod radios;
mod slots;

use esp_hal::delay::Delay;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::rng::Rng;
use esp_hal::time::{Instant, Rate};
use esp_hal::uart::{Config as UartConfig, Uart};
use esp_hal::Blocking;
use mv_deck_drivers::bq25798;
use mv_deck_drivers::dmm::Dmm;
use mv_deck_drivers::drv2605l::{self, Haptics};
use mv_deck_drivers::ds3231::{self, Clock};
use mv_deck_drivers::ina226::{self, Ina226};
use mv_deck_drivers::mlx90614 as mlx;
use mv_deck_drivers::mpu::{self, Mpu};
use mv_deck_drivers::pn532::{self, News, Nfc};
use mv_deck_drivers::power::{Act, Power};
use mv_deck_drivers::rf;
use mv_deck_drivers::screen::Screen;
use mv_deck_drivers::si4713::{self, Fm};
use mv_deck_drivers::update::{Todo, Update};
use mv_deck_drivers::{cutoff, cutoff::Cutoff, modules::Survey, outputs, tca9548a::Mux, th06};
use mv_deck_protocol::radio::Radio;
use mv_deck_protocol::{
    capability, channel, command, heartbeat, level, module, state_flag, status, subsystem,
    Calibration, Deframer, Device, Frame, Message, Quality, Unit, MAX_WIRE,
};
use mv_deck_vl53l0x::{Error as TofError, Vl53l0x};

esp_bootloader_esp_idf::esp_app_desc!();

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    // Restart cleanly; the host sees a new boot id and a new epoch.
    esp_hal::system::software_reset()
}

/// The version in `Cargo.toml`, which the program file carries too.
const FIRMWARE: [u8; 3] = mv_deck_protocol::update::version(env!("CARGO_PKG_VERSION"));
const HW_REV: u8 = 3;
const BAUD: u32 = 115_200;

const TCA9548A: u8 = 0x70;
const DECK_METER: Ina226 = Ina226 {
    address: ina226::DECK_ADDRESS,
};
/// Meter on the DC supply's output, after the disconnect, on channel 1 beside
/// the deck's own (HW-11). Used only when it identifies itself.
const OUTPUT_METER: Ina226 = Ina226 {
    address: ina226::SUPPLY_OUTPUT_ADDRESS,
};
const CH_TH06: u8 = 0;
const CH_INA226: u8 = 1;
const CLIMATE_US: u64 = 1_000_000;
const SURFACE_US: u64 = 250_000;
/// Readings in a row that fail until the thermometer counts as gone.
const SURFACE_FAILS: u8 = 4;
const STATUS_US: u64 = 100_000;
const CH_VL53L0X: u8 = 7;
/// Protocol channel for the supply bus voltage.
const CH_SUPPLY: u8 = 0;
/// Protocol channel for the VL53L0X distance.
const CH_DISTANCE: u8 = 2;
const CH_SHUNT: u8 = mv_deck_protocol::channel::SHUNT;
const RANGE_US: u64 = 200_000;
const MOTION_US: u64 = 50_000;

const SAMPLE_US: u64 = 100_000;
const HEARTBEAT_US: u64 = 500_000;
const HELLO_US: u64 = 5_000_000;
const REPROBE_US: u64 = 5_000_000;
/// Battery readings; the host averages them.
const BATTERY_US: u64 = 500_000;
/// Between two module checks; the whole list takes under a second.
const MODULE_US: u64 = 50_000;

type Bus = I2c<'static, Blocking>;
/// A request copied out of the receive buffer: correlation, command,
/// its argument bytes and their real number.
type HostRequest = (u16, u8, [u8; ARGS], usize);
/// The longest request: part of a new program, after its offset.
const ARGS: usize = mv_deck_protocol::update::BLOCK + 4;

/// The UART link with sequence numbers and a drop counter.
struct Link {
    uart: Uart<'static, Blocking>,
    seq: u16,
    dropped: u32,
    out: [u8; MAX_WIRE],
}

impl Link {
    fn send(&mut self, message: Message<'_>) {
        let frame = Frame {
            seq: self.seq,
            ticks: now_us() as u32,
            message,
        };
        self.seq = self.seq.wrapping_add(1);
        let Ok(n) = frame.encode(&mut self.out) else {
            self.dropped = self.dropped.wrapping_add(1);
            return;
        };
        let mut rest = &self.out[..n];
        while !rest.is_empty() {
            match self.uart.write(rest) {
                Ok(k) => rest = &rest[k..],
                Err(_) => {
                    self.dropped = self.dropped.wrapping_add(1);
                    return;
                }
            }
        }
    }

    fn log(&mut self, lvl: u8, text: &str) {
        self.send(Message::Log {
            level: lvl,
            text: text.as_bytes(),
        });
    }
}

/// Send every field of a subsystem as STATE.
fn send_fields(link: &mut Link, sub: u8, fields: &[(u8, i32, bool)]) {
    for &(field, value, writable) in fields {
        link.send(Message::State {
            subsystem: sub,
            field,
            flags: if writable { state_flag::WRITABLE } else { 0 },
            value,
        });
    }
}

/// SET arguments: subsystem, field, value as i32 little-endian.
fn parse_set(args: &[u8]) -> Option<(u8, u8, i32)> {
    match args {
        [sub, f, a, b, c, d] => Some((*sub, *f, i32::from_le_bytes([*a, *b, *c, *d]))),
        _ => None,
    }
}

/// Room for a new program, 0 without a second place.
fn slots_space(slots: &mut slots::Slots, laid_out: bool) -> u32 {
    use mv_deck_drivers::update::Store;
    if laid_out {
        slots.space()
    } else {
        0
    }
}

fn now_us() -> u64 {
    Instant::now().duration_since_epoch().as_micros()
}

/// Route the I²C bus to one mux channel. Exactly one is selected at a time.
fn select(bus: &mut Bus, channel: u8) -> bool {
    bus.write(TCA9548A, &[1 << channel]).is_ok()
}

fn deselect(bus: &mut Bus) {
    let _ = bus.write(TCA9548A, &[0]);
}

/// One short piece of the multimeter's work. Called between the others, so
/// that its samples are never far apart.
fn meter_step(dmm: &mut Dmm, bus: &mut Bus, link: &mut Link) {
    let before = dmm.state();
    let reading = dmm.step(bus, now_us);
    let after = dmm.state();
    if after != before {
        if !after.0 {
            link.log(level::WARNING, "MVZ-DMM stopped answering");
        }
        send_fields(link, subsystem::MULTIMETER, &dmm.fields());
    }
    if let Some(r) = reading {
        link.send(Message::Sample {
            channel: channel::METER,
            unit: r.unit,
            quality: r.quality,
            calibration: Calibration::Uncalibrated,
            value: r.value,
        });
    }
}

/// Is there an INA226 at this address on mux channel 1?
fn identify_ina226(bus: &mut Bus, meter: &Ina226) -> bool {
    let ok = select(bus, CH_INA226) && meter.identify(bus) == Ok(true);
    deselect(bus);
    ok
}

/// Check the model ID (0xEE) and run the ST initialisation sequence.
fn init_vl53l0x(bus: &mut Bus, delay: &mut Delay, tof: &mut Vl53l0x) -> Result<(), &'static str> {
    if !select(bus, CH_VL53L0X) {
        return Err("mux channel 7 not selectable");
    }
    let r = tof.init(bus, delay, true);
    deselect(bus);
    match r {
        Ok(()) => Ok(()),
        Err(TofError::WrongModel(_)) => Err("device on channel 7 is not a VL53L0X"),
        Err(TofError::Timeout) => Err("VL53L0X timed out during init"),
        Err(TofError::Bus(_)) => Err("VL53L0X not found on channel 7"),
        Err(TofError::Budget) => Err("VL53L0X timing budget rejected"),
    }
}

/// One range in µm with its validity, or None on a bus or timeout error.
fn read_range(bus: &mut Bus, delay: &mut Delay, tof: &mut Vl53l0x) -> Option<(Quality, i32)> {
    if !select(bus, CH_VL53L0X) {
        return None;
    }
    let r = tof.read_single(bus, delay);
    deselect(bus);
    let reading = r.ok()?;
    let quality = if reading.valid() {
        Quality::Valid
    } else {
        Quality::OutOfRange
    };
    Some((quality, i32::from(reading.mm) * 1000))
}

/// Bus and shunt voltage from an INA226 on mux channel 1.
fn read_ina226(bus: &mut Bus, meter: &Ina226) -> Option<ina226::Reading> {
    let r = if select(bus, CH_INA226) {
        meter.read(bus).ok()
    } else {
        None
    };
    deselect(bus);
    r
}

/// Program the converter from `supply` and check that an off request
/// really took effect.
fn apply_supply(
    bus: &mut Bus,
    converter: &mv_deck_drivers::tps55289::Tps55289,
    supply: &mut outputs::DcSupply,
    link: &mut Link,
) {
    if !cfg!(feature = "dc-supply") {
        return;
    }
    let ok = converter
        .apply(
            bus,
            supply.output && supply.unlocked,
            supply.voltage_uv as u32,
            supply.current_ua as u32,
        )
        .is_ok();
    if !supply.output && (!ok || converter.output_enabled(bus) != Some(false)) {
        supply.off_unconfirmed();
        link.log(level::ERROR, "DC output off not confirmed: state unknown");
    } else if !ok {
        supply.off_unconfirmed();
        link.log(level::ERROR, "TPS55289 write failed; output switched off");
        let _ = converter.apply(
            bus,
            false,
            supply.voltage_uv as u32,
            supply.current_ua as u32,
        );
    }
}

/// Write the output meter's alert limit when it is due. False on failure.
fn apply_alert(
    bus: &mut Bus,
    alert: &mut outputs::AlertLimit,
    supply: &outputs::DcSupply,
    now: u64,
) -> bool {
    let Some(uv) = alert.due(supply, now) else {
        return true;
    };
    let ok = select(bus, CH_INA226) && OUTPUT_METER.alert_above(bus, uv) == Ok(true);
    deselect(bus);
    if ok {
        alert.written(uv);
    } else {
        alert.unknown();
    }
    ok
}

/// Lend the ADF4351 its SPI bus and its lines on the expander.
fn with_rf<R>(
    radios: &mut mv_deck_drivers::radio::Radios<radios::Wires>,
    bus: &mut Bus,
    cutoff: &Cutoff,
    run: impl FnOnce(
        &mut rf::Board<'_, &mut esp_hal::spi::master::Spi<'static, Blocking>, &mut Bus>,
    ) -> R,
) -> R {
    run(&mut rf::Board {
        spi: &mut radios.lines().spi,
        bus: &core::cell::RefCell::new(bus),
        lines: cutoff.lines(),
    })
}

#[cfg(feature = "generator")]
fn apply_generator(wires: &mut radios::Wires, s: &outputs::Generator) -> bool {
    use mv_deck_drivers::ad9833::{Ad9833, Waveform, MCLK_HZ};
    let Some(w) = Waveform::from_code(s.waveform) else {
        return false;
    };
    wires.generator(|spi, fsync| {
        Ad9833::new(spi, fsync, MCLK_HZ)
            .apply(s.output, s.frequency_chz as u32, w, s.phase_mdeg as u32)
            .is_ok()
    })
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    let mut delay = Delay::new();
    let boot_id = Rng::new().random();

    // Before anything else: is this a new program that did not work?
    let mut slots = slots::Slots::new(esp_hal::flash::Flash::new(p.FLASH, Default::default()).ok());
    let start = slots.start();
    if let Some((place, slots::Start::Failed)) = start {
        slots.go_back(place);
        esp_hal::system::software_reset();
    }
    let trial = start.is_some_and(|(_, s)| s == slots::Start::Trial);
    let mut update = Update::new(
        slots_space(&mut slots, start.is_some()),
        start.map_or(0, |(place, _)| place),
        trial,
        now_us(),
    );
    // A new program that hangs is stopped as well.
    let mut guard = esp_hal::timer::timg::TimerGroup::new(p.TIMG0).wdt;
    if trial {
        guard.set_timeout(
            esp_hal::timer::timg::MwdtStage::Stage0,
            esp_hal::time::Duration::from_secs(8),
        );
        guard.enable();
    }

    let uart = Uart::new(p.UART2, UartConfig::default().with_baudrate(BAUD))
        .expect("UART2 config")
        .with_rx(p.GPIO16)
        .with_tx(p.GPIO17);
    let mut bus = I2c::new(
        p.I2C0,
        I2cConfig::default().with_frequency(Rate::from_khz(100)),
    )
    .expect("I2C0 config")
    .with_sda(p.GPIO21)
    .with_scl(p.GPIO22);
    let mut link = Link {
        uart,
        seq: 0,
        dropped: 0,
        out: [0; MAX_WIRE],
    };
    let hello = Message::Hello {
        device: Device::RadioSensor,
        hw_rev: HW_REV,
        firmware: FIRMWARE,
        boot_id,
        tick_hz: 1_000_000,
        capabilities: capability::STATUS
            | capability::SAMPLES
            | capability::MODULES
            | capability::CAN
            | capability::POWER
            | capability::MULTIMETER
            | capability::RADIO
            | capability::MOTION
            | capability::CLOCK
            | capability::NFC
            | capability::HAPTIC
            | if start.is_some() {
                capability::UPDATE
            } else {
                0
            }
            | if cfg!(feature = "fm-transmit") {
                capability::FM_TRANSMITTER
            } else {
                0
            }
            | if cfg!(feature = "generator") {
                capability::GENERATOR
            } else {
                0
            }
            | if cfg!(feature = "dc-supply") {
                capability::DC_SUPPLY
            } else {
                0
            }
            | if cfg!(feature = "rf-generator") {
                capability::RF_GENERATOR
            } else {
                0
            },
    };
    link.send(hello);
    if trial {
        link.log(level::INFO, "New program on trial: waiting to be confirmed");
        send_fields(&mut link, subsystem::UPDATE, &update.fields());
    }

    let input = |pin: esp_hal::gpio::AnyPin<'static>| {
        esp_hal::gpio::Input::new(pin, esp_hal::gpio::InputConfig::default())
    };
    let mut radios = mv_deck_drivers::radio::Radios::new(radios::Wires {
        spi: esp_hal::spi::master::Spi::new(p.SPI2, radios::config())
            .expect("SPI2 config")
            .with_sck(p.GPIO18)
            .with_mosi(p.GPIO23)
            .with_miso(p.GPIO19),
        select: [
            radios::resting(p.GPIO27, true),
            radios::resting(p.GPIO14, true),
            radios::resting(p.GPIO13, true),
        ],
        fsync: radios::resting(p.GPIO5, true),
        reset: radios::resting(p.GPIO33, true),
        receive: radios::resting(p.GPIO26, false),
        transmit: radios::resting(p.GPIO4, false),
        enable: radios::resting(p.GPIO32, false),
        busy: input(p.GPIO36.into()),
        lora_event: input(p.GPIO35.into()),
        cc1101_event: input(p.GPIO34.into()),
        delay: Delay::new(),
    });
    let mut gen = outputs::Generator::default();
    #[cfg(feature = "generator")]
    let gen_ok = {
        let ok = apply_generator(radios.lines(), &gen);
        link.log(
            if ok { level::INFO } else { level::ERROR },
            if ok {
                "AD9833 programmed, output off (MCLK 25 MHz assumed)"
            } else {
                "AD9833 SPI write failed"
            },
        );
        ok
    };
    #[cfg(not(feature = "generator"))]
    let gen_ok = false;

    let converter = mv_deck_drivers::tps55289::Tps55289::default();
    let mut supply = outputs::DcSupply::new(cfg!(feature = "dc-output-unlocked"));
    let mut supply_ok = false;
    if cfg!(feature = "dc-supply") {
        supply_ok =
            converter.init(&mut bus).is_ok() && converter.output_enabled(&mut bus) == Some(false);
        link.log(
            if supply_ok { level::INFO } else { level::ERROR },
            if supply_ok {
                "TPS55289 found at 0x75, output confirmed off"
            } else {
                "TPS55289 not answering at 0x75; DC supply unavailable"
            },
        );
        if !supply_ok {
            supply.off_unconfirmed();
        }
    }
    // The expander keeps its outputs when only the program restarts, so every
    // build returns them to rest first. Nothing happens when it is absent.
    let mut cutoff = Cutoff::default();
    let mut cutoff_ok = cutoff.release(&mut bus).is_ok();
    let mut next_pulse = 0u64;
    let mut rf_gen = rf::RfGenerator::new(cfg!(feature = "rf-output-unlocked"));
    let mut alert = outputs::AlertLimit::default();
    let mut next_status = STATUS_US;
    let mut output_meter_ok = false;
    let mut next_output_sample = SAMPLE_US;

    let mut can = canbus::CanBus::new(p.TWAI0, p.GPIO39);

    let tca = Mux::default();
    let mut th06_ok = false;
    let mut th06_started = false;
    let mut next_climate = CLIMATE_US;
    let mut haptics = Haptics::default();
    let mut surface_ok = false;
    let mut surface_fails = 0u8;
    let mut next_surface = SURFACE_US;
    let mut motion = Mpu::default();
    let mut fm = Fm::default();
    let mut clock = Clock::default();
    let mut nfc = Nfc::new();
    let mut motion_reported: Option<Option<u8>> = None;
    let mut next_motion = MOTION_US;

    let mut mux_ok = false;
    let mut ina_ok = false;
    let mut power = Power::default();
    let mut screen = Screen::default();
    let mut dmm = Dmm::default();
    let mut next_battery = BATTERY_US;
    // The default wait of 500 ms would hold up the loop for as long as the
    // independent watchdog allows (HW-12). A range takes about 33 ms.
    let mut tof = Vl53l0x::default();
    tof.timeout_ms = 80;
    let mut tof_ok = false;
    let mut tof_reported: Option<&'static str> = None;
    let mut next_range = RANGE_US;
    let mut next_probe = 0u64;
    let mut survey = Survey::default();
    let mut next_module = 0u64;
    let mut next_sample = SAMPLE_US;
    let mut next_heartbeat = HEARTBEAT_US;
    let mut next_hello = HELLO_US;
    let mut deframer = Deframer::new();
    let mut rx = [0u8; 64];

    loop {
        let now = now_us();

        // Identify peripherals at boot and again while any is missing. While
        // a new program arrives, only the link is served.
        if now >= next_probe && !update.busy() {
            next_probe = now + REPROBE_US;
            let mux = bus.write(TCA9548A, &[0]).is_ok();
            if mux != mux_ok {
                link.log(
                    if mux { level::INFO } else { level::WARNING },
                    if mux {
                        "TCA9548A found"
                    } else {
                        "TCA9548A not responding"
                    },
                );
                mux_ok = mux;
            }
            if mux_ok && !ina_ok {
                ina_ok = identify_ina226(&mut bus, &DECK_METER);
                link.log(
                    level::INFO,
                    if ina_ok {
                        "INA226 identified on channel 1"
                    } else {
                        "INA226 not found on channel 1"
                    },
                );
            }
            // The builds without the DC supply use the expander for PWR_OFF
            // and the ADF4351.
            if !cfg!(feature = "dc-supply") && !cutoff_ok {
                cutoff_ok = cutoff.release(&mut bus).is_ok();
                screen.at_rest();
            }
            if ina_ok && !power.board {
                power.board =
                    select(&mut bus, CH_INA226) && bq25798::identify(&mut bus) == Ok(true);
                if power.board {
                    link.log(level::INFO, "MVZ-PWR found: battery meter and charger");
                }
            }
            if !dmm.present && dmm.find(&mut bus) {
                link.log(level::INFO, "MVZ-DMM found: multimeter ready");
                send_fields(&mut link, subsystem::MULTIMETER, &dmm.fields());
            }
            if cfg!(feature = "dc-supply") && mux_ok && !output_meter_ok {
                output_meter_ok = identify_ina226(&mut bus, &OUTPUT_METER);
                if output_meter_ok {
                    link.log(level::INFO, "INA226 at 0x41 on channel 1: DC output meter");
                }
            }
            if mux_ok && !th06_ok {
                if let Ok(t) = tca.with(&mut bus, CH_TH06, |b| {
                    th06::device_type(b).map_err(|e| match e {
                        th06::Th06Error::Bus(e) => e,
                        th06::Th06Error::Checksum => esp_hal::i2c::master::Error::ArbitrationLost,
                    })
                }) {
                    th06_ok = true;
                    let mut msg = *b"TH06 on channel 0, device type 0x00";
                    let hex = b"0123456789ABCDEF";
                    msg[33] = hex[usize::from(t >> 4)];
                    msg[34] = hex[usize::from(t & 15)];
                    link.log(
                        level::INFO,
                        core::str::from_utf8(&msg).unwrap_or("TH06 found"),
                    );
                }
            }
            if mux_ok && !haptics.present {
                let found = tca.with(&mut bus, drv2605l::CHANNEL, |b| haptics.find(b));
                if found == Ok(true) {
                    link.log(level::INFO, "DRV2605L on channel 5: vibration motor");
                    send_fields(&mut link, subsystem::HAPTIC, &[haptics.field()]);
                }
            }
            if mux_ok && !surface_ok {
                let found = tca.with(&mut bus, mlx::CHANNEL, |b| {
                    mlx::find(b).map_err(|e| match e {
                        mlx::MlxError::Bus(e) => e,
                        mlx::MlxError::Checksum => esp_hal::i2c::master::Error::ArbitrationLost,
                    })
                });
                if let Ok(as_made) = found {
                    (surface_ok, surface_fails) = (true, 0);
                    link.log(level::INFO, "MLX90614 on channel 7: infrared thermometer");
                    if !as_made {
                        link.log(
                            level::WARNING,
                            "MLX90614: its emissivity is not 1, readings are wrong",
                        );
                    }
                }
            }
            if mux_ok && !motion.present() {
                // Log only when the outcome changes, not every retry.
                let id = tca
                    .with(&mut bus, mpu::CHANNEL, |b| motion.find(b, now))
                    .ok();
                if motion_reported != Some(id) {
                    motion_reported = Some(id);
                    if let Some(id) = id {
                        let hex = b"0123456789ABCDEF";
                        let mut msg = if motion.present() {
                            *b"Motion sensor on channel 3, WHO_AM_I 0x00"
                        } else {
                            *b"Unknown part  on channel 3, WHO_AM_I 0x00"
                        };
                        msg[39] = hex[usize::from(id >> 4)];
                        msg[40] = hex[usize::from(id & 15)];
                        link.log(
                            level::INFO,
                            core::str::from_utf8(&msg).unwrap_or("Motion sensor found"),
                        );
                    } else {
                        link.log(level::INFO, "No motion sensor on channel 3");
                    }
                }
            }
            // Starting the distance sensor blocks for tens of milliseconds, so
            // it waits until the DC output is off.
            if mux_ok && !tof_ok && !supply.output {
                // Log only when the outcome changes, not every retry.
                let outcome = match init_vl53l0x(&mut bus, &mut delay, &mut tof) {
                    Ok(()) => "VL53L0X initialised on channel 7 (model 0xEE)",
                    Err(e) => e,
                };
                tof_ok = outcome.starts_with("VL53L0X initialised");
                if tof_reported != Some(outcome) {
                    link.log(level::INFO, outcome);
                    tof_reported = Some(outcome);
                }
            }
        }

        // One module at a time, and not while the TH06 converts: it does not
        // answer then.
        if survey.running() && now >= next_module && !th06_started && !update.busy() {
            next_module = now + MODULE_US;
            if let Some((id, value)) = survey.step(&mut bus, &tca) {
                send_fields(&mut link, subsystem::MODULES, &[(id, value, false)]);
            }
            if !survey.running() {
                send_fields(&mut link, subsystem::MODULES, &[(module::CHECK, 0, true)]);
            }
        }

        // Host requests.
        if link.uart.read_ready() {
            if let Ok(n) = link.uart.read(&mut rx) {
                let mut requests: [Option<HostRequest>; 4] = [None; 4];
                let mut seen = false;
                deframer.push(&rx[..n], |r| {
                    let Ok(f) = r else { return };
                    seen = true;
                    if let Message::Request {
                        correlation,
                        command: c,
                        args,
                    } = f.message
                    {
                        if let Some(slot) = requests.iter_mut().find(|s| s.is_none()) {
                            let mut a = [0u8; ARGS];
                            let len = args.len().min(ARGS);
                            a[..len].copy_from_slice(&args[..len]);
                            *slot = Some((correlation, c, a, args.len()));
                        }
                    }
                });
                if seen {
                    supply.host_seen(now);
                    rf_gen.host_seen(now);
                    fm.host_seen(now);
                    nfc.host_seen(now);
                    screen.host_seen(now);
                    #[cfg(feature = "radio-transmit")]
                    radios.host_seen(now);
                }
                for (correlation, c, a, len) in requests.into_iter().flatten() {
                    let args = &a[..len.min(ARGS)];
                    let mut changed: Option<u8> = None;
                    let st = match c {
                        command::PING | command::GET_HELLO => status::OK,
                        command::UPDATE_BEGIN if len <= ARGS => {
                            changed = Some(subsystem::UPDATE);
                            let armed = Radio::ALL.iter().any(|&r| {
                                radios.fields(r, now).iter().any(|f| {
                                    f.0 == mv_deck_protocol::field::radio::ARMED && f.1 > 0
                                })
                            });
                            let quiet = !supply.output
                                && !rf_gen.output
                                && !gen.output
                                && !fm.on()
                                && !armed
                                && !power.going();
                            update.begin(args, quiet, &mut slots, now)
                        }
                        command::UPDATE_DATA if len <= ARGS => update.data(args, &mut slots, now),
                        command::UPDATE_END => {
                            changed = Some(subsystem::UPDATE);
                            update.end()
                        }
                        command::UPDATE_CONFIRM => {
                            changed = Some(subsystem::UPDATE);
                            let st = update.confirm(&mut slots);
                            if !update.trial() {
                                guard.disable();
                            }
                            st
                        }
                        command::SET | command::VIBRATE if update.busy() => status::BUSY,
                        command::VIBRATE if !haptics.present => status::BUSY,
                        command::VIBRATE if len <= ARGS => {
                            let done = tca
                                .with(&mut bus, drv2605l::CHANNEL, |b| haptics.play(b, args, now));
                            done.unwrap_or_else(|_| {
                                haptics.lost();
                                changed = Some(subsystem::HAPTIC);
                                status::BUSY
                            })
                        }
                        #[cfg(feature = "radio-transmit")]
                        command::TRANSMIT if update.busy() => status::BUSY,
                        command::GET_STATE => match args.first() {
                            Some(&subsystem::DC_SUPPLY) if cfg!(feature = "dc-supply") => {
                                changed = Some(subsystem::DC_SUPPLY);
                                status::OK
                            }
                            Some(&subsystem::GENERATOR) if gen_ok => {
                                changed = Some(subsystem::GENERATOR);
                                status::OK
                            }
                            Some(&subsystem::RF_GENERATOR) if cfg!(feature = "rf-generator") => {
                                changed = Some(subsystem::RF_GENERATOR);
                                status::OK
                            }
                            Some(&subsystem::FM_TRANSMITTER) if cfg!(feature = "fm-transmit") => {
                                changed = Some(subsystem::FM_TRANSMITTER);
                                status::OK
                            }
                            Some(
                                &sub @ (subsystem::MODULES
                                | subsystem::UPDATE
                                | subsystem::HAPTIC
                                | subsystem::CAN
                                | subsystem::POWER
                                | subsystem::CLOCK
                                | subsystem::NFC
                                | subsystem::MULTIMETER
                                | subsystem::LORA
                                | subsystem::CC1101
                                | subsystem::NRF24),
                            ) => {
                                changed = Some(sub);
                                status::OK
                            }
                            _ => status::UNSUPPORTED,
                        },
                        #[cfg(feature = "radio-transmit")]
                        command::TRANSMIT if len <= ARGS => {
                            match args
                                .split_first()
                                .map(|(s, d)| (Radio::from_subsystem(*s), d))
                            {
                                Some((Some(r), data)) => {
                                    changed = Some(r.subsystem());
                                    radios.send(r, data, now)
                                }
                                _ => status::INVALID,
                            }
                        }
                        command::SET => match parse_set(args).filter(|_| len == 6) {
                            Some((subsystem::DC_SUPPLY, f, v)) if cfg!(feature = "dc-supply") => {
                                let before = supply.clone();
                                let mut st = supply.set(f, v, now);
                                // The meter's alert limit rises before the converter does.
                                if output_meter_ok
                                    && !apply_alert(&mut bus, &mut alert, &supply, now)
                                {
                                    output_meter_ok = false;
                                    if supply.guard(false) {
                                        st = status::UNSAFE;
                                    }
                                    link.log(level::ERROR, "DC output meter refused its limit");
                                }
                                if st == status::OK
                                    && f == mv_deck_protocol::field::dc::PROTECTION
                                    && cutoff_ok
                                {
                                    cutoff_ok = cutoff.reset(&mut bus).is_ok();
                                }
                                if st == status::OK && !supply_ok {
                                    supply = before;
                                    st = status::BUSY;
                                } else if st == status::OK {
                                    apply_supply(&mut bus, &converter, &mut supply, &mut link);
                                }
                                changed = Some(subsystem::DC_SUPPLY);
                                st
                            }
                            Some((subsystem::GENERATOR, f, v)) if gen_ok => {
                                let st = gen.set(f, v);
                                #[cfg(feature = "generator")]
                                if st == status::OK && !apply_generator(radios.lines(), &gen) {
                                    link.log(level::ERROR, "AD9833 SPI write failed");
                                }
                                changed = Some(subsystem::GENERATOR);
                                st
                            }
                            Some((subsystem::RF_GENERATOR, f, v))
                                if cfg!(feature = "rf-generator") =>
                            {
                                let st = with_rf(&mut radios, &mut bus, &cutoff, |board| {
                                    rf_gen.set(f, v, now, board)
                                });
                                // Only what can have changed: a sweep sets one
                                // frequency after another.
                                send_fields(
                                    &mut link,
                                    subsystem::RF_GENERATOR,
                                    &rf_gen.fields()[..4],
                                );
                                st
                            }
                            Some((subsystem::NFC, f, v)) => {
                                changed = Some(subsystem::NFC);
                                nfc.set(f, v, now)
                            }
                            Some((subsystem::CLOCK, f, v)) => {
                                changed = Some(subsystem::CLOCK);
                                tca.with(&mut bus, ds3231::CHANNEL, |b| {
                                    Ok::<_, esp_hal::i2c::master::Error>(clock.set(b, f, v, now))
                                })
                                .unwrap_or(status::BUSY)
                            }
                            Some((subsystem::FM_TRANSMITTER, f, v))
                                if cfg!(feature = "fm-transmit") =>
                            {
                                changed = Some(subsystem::FM_TRANSMITTER);
                                fm.set(f, v, now)
                            }
                            Some((subsystem::MODULES, module::CHECK, 1)) => {
                                survey.restart();
                                changed = Some(subsystem::MODULES);
                                status::OK
                            }
                            Some((subsystem::MODULES, module::CHECK, _)) => status::INVALID,
                            Some((subsystem::CAN, f, v)) => {
                                let st = can.settings.set(f, v);
                                if st == status::OK {
                                    can.apply();
                                }
                                changed = Some(subsystem::CAN);
                                st
                            }
                            Some((subsystem::MULTIMETER, f, v)) => {
                                let st = dmm.set(f, v);
                                changed = Some(subsystem::MULTIMETER);
                                st
                            }
                            Some((sub, f, v)) if Radio::from_subsystem(sub).is_some() => {
                                changed = Some(sub);
                                Radio::from_subsystem(sub)
                                    .map_or(status::UNSUPPORTED, |r| radios.set(r, f, v, now))
                            }
                            Some((subsystem::POWER, mv_deck_protocol::field::power::SCREEN, v)) => {
                                changed = Some(subsystem::POWER);
                                match screen.set(v) {
                                    Ok(on) if cutoff.screen(&mut bus, on).is_ok() => status::OK,
                                    Ok(_) => {
                                        cutoff_ok = false;
                                        status::BUSY
                                    }
                                    Err(st) => st,
                                }
                            }
                            Some((subsystem::POWER, f, v)) => {
                                let st = power.set(f, v, now);
                                changed = Some(subsystem::POWER);
                                st
                            }
                            Some(_) => status::UNSUPPORTED,
                            None => status::INVALID,
                        },
                        _ => status::UNSUPPORTED,
                    };
                    match changed {
                        Some(subsystem::DC_SUPPLY) => {
                            send_fields(&mut link, subsystem::DC_SUPPLY, &supply.fields())
                        }
                        Some(subsystem::GENERATOR) => {
                            send_fields(&mut link, subsystem::GENERATOR, &gen.fields())
                        }
                        Some(subsystem::RF_GENERATOR) => {
                            send_fields(&mut link, subsystem::RF_GENERATOR, &rf_gen.fields())
                        }
                        Some(subsystem::NFC) => {
                            send_fields(&mut link, subsystem::NFC, &nfc.fields())
                        }
                        Some(subsystem::HAPTIC) => {
                            send_fields(&mut link, subsystem::HAPTIC, &[haptics.field()])
                        }
                        Some(subsystem::UPDATE) => {
                            send_fields(&mut link, subsystem::UPDATE, &update.fields())
                        }
                        Some(subsystem::CLOCK) => {
                            send_fields(&mut link, subsystem::CLOCK, &clock.fields())
                        }
                        Some(subsystem::FM_TRANSMITTER) => {
                            send_fields(&mut link, subsystem::FM_TRANSMITTER, &fm.fields())
                        }
                        Some(subsystem::CAN) => {
                            send_fields(&mut link, subsystem::CAN, &can.settings.fields())
                        }
                        Some(subsystem::MULTIMETER) => {
                            send_fields(&mut link, subsystem::MULTIMETER, &dmm.fields())
                        }
                        Some(subsystem::POWER) => {
                            send_fields(&mut link, subsystem::POWER, &[screen.field()]);
                            send_fields(&mut link, subsystem::POWER, &power.fields(now))
                        }
                        Some(subsystem::MODULES) => {
                            for (id, value) in survey.fields() {
                                send_fields(&mut link, subsystem::MODULES, &[(id, value, false)]);
                            }
                            let running = i32::from(survey.running());
                            send_fields(
                                &mut link,
                                subsystem::MODULES,
                                &[(module::CHECK, running, true)],
                            );
                        }
                        Some(sub) => {
                            if let Some(r) = Radio::from_subsystem(sub) {
                                send_fields(&mut link, sub, &radios.fields(r, now));
                            }
                        }
                        None => {}
                    }
                    link.send(Message::Ack {
                        correlation,
                        status: st,
                    });
                    if c == command::GET_HELLO {
                        link.send(hello);
                    }
                }
            }
        }

        if update.trial() {
            guard.feed();
        }
        let todo = update.step(&mut slots, now);
        if let Some((lvl, text)) = match todo {
            Todo::GaveUp => Some((level::WARNING, "Update given up: the host fell silent")),
            Todo::Refused => Some((level::ERROR, "Update refused: damaged or for another board")),
            Todo::Accepted => Some((level::INFO, "New program checked: restarting with it")),
            _ => None,
        } {
            link.log(lvl, text);
            send_fields(&mut link, subsystem::UPDATE, &update.fields());
        }
        if matches!(todo, Todo::Restart | Todo::GoBack) {
            if todo == Todo::GoBack {
                link.log(level::WARNING, "New program not confirmed: going back");
                slots.go_back(update.place);
            }
            let _ = link.uart.flush();
            esp_hal::system::software_reset();
        }
        if update.busy() {
            if now >= next_heartbeat {
                next_heartbeat = now + HEARTBEAT_US;
                let dropped = link.dropped;
                let flags = if mux_ok { 0 } else { heartbeat::DEGRADED };
                link.send(Message::Heartbeat { flags, dropped });
            }
            continue;
        }

        // One message a turn, so a busy bus never holds up the rest.
        if let Some(batch) = can.poll(now) {
            link.send(Message::Can {
                records: batch.records(),
            });
        }

        if let Some(r) = radios.step(now, &mut |m| link.send(m)) {
            send_fields(&mut link, r.subsystem(), &radios.fields(r, now));
        }

        if cfg!(feature = "rf-generator") {
            let before = rf_gen.fields();
            let said = with_rf(&mut radios, &mut bus, &cutoff, |board| {
                rf_gen.step(now, board)
            });
            if let Some(text) = said {
                link.log(level::WARNING, text);
            }
            let after = rf_gen.fields();
            if after != before {
                send_fields(&mut link, subsystem::RF_GENERATOR, &after[..4]);
            }
        }

        if mux_ok && nfc.due(now) {
            let news = tca.with(&mut bus, pn532::CHANNEL, |b| {
                Ok::<_, esp_hal::i2c::master::Error>(nfc.step(b, now))
            });
            match news {
                Ok(News::Tag) => {
                    if let Some(tag) = nfc.tag() {
                        link.send(Message::Tag { tag });
                    }
                }
                Ok(News::Module) => link.log(
                    level::INFO,
                    if nfc.present {
                        "PN532 found: NFC reader, off"
                    } else {
                        "PN532 not responding: NFC reader off"
                    },
                ),
                Ok(News::Off) => link.log(level::INFO, "NFC reader off: no host frame for 1 s"),
                _ => {}
            }
            if !matches!(news, Ok(News::Nothing | News::Memory) | Err(_)) {
                send_fields(&mut link, subsystem::NFC, &nfc.fields());
            }
        }
        // One part in each loop, so that a large tag holds nothing up.
        if let Some(part) = nfc.part() {
            link.send(Message::TagMemory { part });
        }

        if mux_ok && clock.due(now) {
            let before = clock;
            let ticked = tca.with(&mut bus, ds3231::CHANNEL, |b| {
                Ok::<_, esp_hal::i2c::master::Error>(clock.step(b, now))
            });
            if let Ok(true) = ticked {
                send_fields(&mut link, subsystem::CLOCK, &clock.fields()[1..2]);
            }
            let (old, new) = (before.fields(), clock.fields());
            for k in [0, 2] {
                if old[k] != new[k] {
                    send_fields(&mut link, subsystem::CLOCK, &new[k..=k]);
                }
            }
        }

        if cfg!(feature = "fm-transmit") && mux_ok && fm.due(now) {
            let before = fm;
            let said = tca.with(&mut bus, si4713::CHANNEL, |b| {
                Ok::<_, esp_hal::i2c::master::Error>(fm.step(b, now))
            });
            if let Ok(Some(text)) = said {
                link.log(level::INFO, text);
            }
            let (old, new) = (before.fields(), fm.fields());
            for (o, n) in old.iter().zip(&new) {
                if o != n {
                    send_fields(&mut link, subsystem::FM_TRANSMITTER, &[*n]);
                }
            }
        }

        meter_step(&mut dmm, &mut bus, &mut link);
        if ina_ok && now >= next_sample {
            next_sample += SAMPLE_US;
            let (quality, bus_uv, shunt_uv) = match read_ina226(&mut bus, &DECK_METER) {
                Some(r) => (Quality::Valid, r.bus_uv, r.shunt_uv),
                None => {
                    ina_ok = false;
                    link.log(level::WARNING, "INA226 stopped answering");
                    (Quality::SensorError, 0, 0)
                }
            };
            for (channel, value) in [(CH_SUPPLY, bus_uv), (CH_SHUNT, shunt_uv)] {
                link.send(Message::Sample {
                    channel,
                    unit: Unit::Microvolt,
                    quality,
                    calibration: Calibration::Uncalibrated,
                    value,
                });
            }
        }
        meter_step(&mut dmm, &mut bus, &mut link);
        if motion.present() && now >= next_motion {
            // After a delay the readings go on from now, never in a burst.
            next_motion = (next_motion + MOTION_US).max(now);
            let r = tca.with(&mut bus, mpu::CHANNEL, |b| {
                Ok::<_, esp_hal::i2c::master::Error>(motion.read(b, now))
            });
            if let Ok(m) = r {
                link.send(Message::Motion { motion: m });
            }
            if !motion.present() {
                motion_reported = None;
                link.log(level::WARNING, "The motion sensor stopped answering");
            }
            meter_step(&mut dmm, &mut bus, &mut link);
        }
        // The battery, only while the whole power board answers: without it
        // the meter at 0x40 measures something else.
        let before = power.clone();
        power.line = cutoff_ok;
        let screen_before = screen.field();
        screen.line = cutoff_ok;
        if screen.left_dark(now) && cutoff.screen(&mut bus, true).is_ok() {
            screen.at_rest();
            link.log(level::INFO, "Screen on again: no host frame for 3 s");
        }
        if screen.field() != screen_before {
            send_fields(&mut link, subsystem::POWER, &[screen.field()]);
        }
        if !ina_ok {
            power.lost();
        }
        let supply_before = supply.clone();
        if power.board && now >= next_battery {
            next_battery = now + BATTERY_US;
            let charger = select(&mut bus, CH_INA226)
                .then(|| bq25798::status(&mut bus).ok())
                .flatten();
            match (charger, read_ina226(&mut bus, &DECK_METER)) {
                (Some(c), Some(r)) => {
                    power.external = Some(c.external);
                    power.charge = Some(c.charge);
                    power.notes = Some(c.notes);
                    let ua = r.current_ua(ina226::DECK_SHUNT_MILLIOHM);
                    if supply.battery(ua.map(|ua| (r.bus_uv, ua))) {
                        link.log(
                            level::ERROR,
                            "DC output off: more than the battery can carry",
                        );
                        apply_supply(&mut bus, &converter, &mut supply, &mut link);
                    }
                    for (ch, unit, value) in [
                        (channel::BATTERY_VOLTAGE, Unit::Microvolt, Some(r.bus_uv)),
                        (channel::BATTERY_CURRENT, Unit::Microamp, ua),
                    ] {
                        link.send(Message::Sample {
                            channel: ch,
                            unit,
                            quality: if value.is_some() {
                                Quality::Valid
                            } else {
                                Quality::SensorError
                            },
                            calibration: Calibration::Uncalibrated,
                            value: value.unwrap_or(0),
                        });
                    }
                }
                _ => {
                    power.lost();
                    link.log(level::WARNING, "MVZ-PWR stopped answering");
                }
            }
        }
        if !power.board {
            supply.battery(None);
        }
        if cfg!(feature = "dc-supply") && supply.fields() != supply_before.fields() {
            send_fields(&mut link, subsystem::DC_SUPPLY, &supply.fields());
        }
        match power.step(now) {
            Act::Nothing => {}
            Act::Cut => {
                if supply.output {
                    supply.set(mv_deck_protocol::field::dc::OUTPUT, 0, now);
                    apply_supply(&mut bus, &converter, &mut supply, &mut link);
                }
                if rf_gen.output {
                    with_rf(&mut radios, &mut bus, &cutoff, |board| {
                        rf_gen.off(now, board)
                    });
                }
                fm.off(now);
                link.log(level::INFO, "Switching the deck off");
                cutoff_ok = cutoff.power_off(&mut bus, true).is_ok();
                if !cutoff_ok {
                    power.retry(now);
                }
            }
            Act::Release => {
                cutoff_ok = cutoff.power_off(&mut bus, false).is_ok();
                link.log(level::WARNING, "The power stayed on: PWR_OFF had no effect");
            }
        }
        if power != before {
            send_fields(&mut link, subsystem::POWER, &power.fields(now));
        }
        meter_step(&mut dmm, &mut bus, &mut link);
        if cfg!(feature = "dc-supply") && now >= next_pulse {
            next_pulse = now + cutoff::PULSE_US;
            if !cutoff_ok {
                cutoff_ok = cutoff.release(&mut bus).is_ok();
                screen.at_rest();
            }
            // The pulse stands for a converter that answers and does what was
            // asked. Without it the hardware disconnects the output.
            let obeys = supply_ok && converter.output_enabled(&mut bus) == Some(supply.output);
            if cutoff_ok && obeys {
                cutoff_ok = cutoff.pulse(&mut bus).is_ok();
            }
            let before = supply.clone();
            if output_meter_ok && !apply_alert(&mut bus, &mut alert, &supply, now) {
                output_meter_ok = false;
                link.log(level::ERROR, "DC output meter refused its limit");
            }
            if let (true, Ok((latched, cause))) = (cutoff_ok, cutoff.status(&mut bus)) {
                supply.cutoff_status(latched, cause);
            } else {
                cutoff_ok = false;
            }
            if supply.guard(cutoff_ok && output_meter_ok) {
                link.log(level::ERROR, "DC output off: its guard stopped answering");
            }
            if supply.output != before.output {
                apply_supply(&mut bus, &converter, &mut supply, &mut link);
            }
            if supply != before {
                send_fields(&mut link, subsystem::DC_SUPPLY, &supply.fields());
            }
        }
        meter_step(&mut dmm, &mut bus, &mut link);
        if output_meter_ok && now >= next_output_sample {
            next_output_sample = now + SAMPLE_US;
            let r = read_ina226(&mut bus, &OUTPUT_METER);
            if r.is_none() {
                output_meter_ok = false;
                alert.unknown();
                link.log(level::WARNING, "DC output meter stopped answering");
            }
            if r.is_some_and(|r| supply.measured(r.bus_uv, now)) {
                link.log(level::ERROR, "DC output off: above its setting");
                apply_supply(&mut bus, &converter, &mut supply, &mut link);
                send_fields(&mut link, subsystem::DC_SUPPLY, &supply.fields());
            }
            let amps = r.and_then(|r| r.current_ua(ina226::SUPPLY_OUTPUT_SHUNT_MILLIOHM));
            supply.output_power(r.map_or(0, |r| r.bus_uv), amps.unwrap_or(0));
            for (ch, unit, value) in [
                (channel::DC_VOLTAGE, Unit::Microvolt, r.map(|r| r.bus_uv)),
                (channel::DC_CURRENT, Unit::Microamp, amps),
            ] {
                link.send(Message::Sample {
                    channel: ch,
                    unit,
                    quality: if value.is_some() {
                        Quality::Valid
                    } else {
                        Quality::SensorError
                    },
                    calibration: Calibration::Uncalibrated,
                    value: value.unwrap_or(0),
                });
            }
        }
        meter_step(&mut dmm, &mut bus, &mut link);
        // A range takes 33 ms, too long a gap for some meter functions.
        if tof_ok && now >= next_range && !dmm.hurried() {
            next_range = now_us() + RANGE_US;
            let (quality, value) = match read_range(&mut bus, &mut delay, &mut tof) {
                Some(r) => r,
                None => {
                    tof_ok = false;
                    tof_reported = None;
                    link.log(level::WARNING, "VL53L0X stopped answering");
                    (Quality::SensorError, 0)
                }
            };
            link.send(Message::Sample {
                channel: CH_DISTANCE,
                unit: Unit::Micrometre,
                quality,
                calibration: Calibration::Uncalibrated,
                value,
            });
        }
        if supply.tick(now) {
            link.log(level::WARNING, "DC output off: no host frame for 1 s");
            apply_supply(&mut bus, &converter, &mut supply, &mut link);
            send_fields(&mut link, subsystem::DC_SUPPLY, &supply.fields());
        }
        if supply_ok && now >= next_status {
            next_status = now + STATUS_US;
            let before = supply.clone();
            match converter.status(&mut bus) {
                Ok(s) => supply.converter_status(s.short_circuit, s.over_voltage, s.current_limit),
                Err(_) => {
                    supply_ok = false;
                    supply.off_unconfirmed();
                    link.log(
                        level::ERROR,
                        "TPS55289 stopped answering; output state unknown",
                    );
                }
            }
            if supply.output != before.output {
                apply_supply(&mut bus, &converter, &mut supply, &mut link);
            }
            if supply != before {
                send_fields(&mut link, subsystem::DC_SUPPLY, &supply.fields());
            }
        }
        if th06_ok && now >= next_climate {
            if !th06_started {
                th06_started = tca.with(&mut bus, CH_TH06, th06::start).is_ok();
                next_climate = now + th06::CONVERSION_US;
                if !th06_started {
                    th06_ok = false;
                    link.log(level::WARNING, "TH06 stopped answering");
                }
            } else {
                th06_started = false;
                next_climate = now + CLIMATE_US - th06::CONVERSION_US;
                let r = tca.with(&mut bus, CH_TH06, |b| {
                    th06::read(b).map_err(|e| match e {
                        th06::Th06Error::Bus(e) => e,
                        th06::Th06Error::Checksum => esp_hal::i2c::master::Error::ArbitrationLost,
                    })
                });
                let (quality, rh, t) = match r {
                    Ok((rh, t)) => (Quality::Valid, rh, t),
                    Err(_) => (Quality::SensorError, 0, 0),
                };
                for (ch, unit, value) in [
                    (channel::TEMPERATURE, Unit::MilliCelsius, t),
                    (channel::HUMIDITY, Unit::MilliPercentRh, rh),
                ] {
                    link.send(Message::Sample {
                        channel: ch,
                        unit,
                        quality,
                        calibration: Calibration::Factory,
                        value,
                    });
                }
            }
        }
        if haptics.tired(now) {
            let _ = tca.with(&mut bus, drv2605l::CHANNEL, |b| haptics.sleep(b));
        }
        if surface_ok && mux_ok && now >= next_surface {
            next_surface = now + SURFACE_US;
            let r = tca.with(&mut bus, mlx::CHANNEL, |b| {
                mlx::read(b).map_err(|e| match e {
                    mlx::MlxError::Bus(e) => e,
                    mlx::MlxError::Checksum => esp_hal::i2c::master::Error::ArbitrationLost,
                })
            });
            surface_fails = if r.is_ok() { 0 } else { surface_fails + 1 };
            let (quality, seen, own) = match r {
                Ok(Some(r)) => (Quality::Valid, r.seen_mc, r.own_mc),
                Ok(None) => (Quality::OutOfRange, 0, 0),
                Err(_) => (Quality::SensorError, 0, 0),
            };
            for (ch, value) in [(channel::SURFACE_SENSOR, own), (channel::SURFACE, seen)] {
                link.send(Message::Sample {
                    channel: ch,
                    unit: Unit::MilliCelsius,
                    quality,
                    calibration: Calibration::Factory,
                    value,
                });
            }
            if surface_fails >= SURFACE_FAILS {
                surface_ok = false;
                link.log(level::WARNING, "MLX90614 stopped answering");
            }
        }
        let _ = &mut gen;
        if now >= next_heartbeat {
            next_heartbeat += HEARTBEAT_US;
            if can.count() {
                // Lost frames and errors, the third and fourth field.
                send_fields(&mut link, subsystem::CAN, &can.settings.fields()[2..4]);
            }
            let flags = if mux_ok { 0 } else { heartbeat::DEGRADED };
            let dropped = link.dropped;
            link.send(Message::Heartbeat { flags, dropped });
        }
        if now >= next_hello {
            next_hello += HELLO_US;
            link.send(hello);
        }
        delay.delay_micros(200);
    }
}
