//! MV-DECK ZERO radio and sensor controller, ESP32-WROOM-32U (U20), P03.
//!
//! First bench milestone, no radio activity:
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
//! SPI radios, the AD9833, CAN and the optional RF switch lines are left in
//! their reset state: no transmission, waveform or DAC change is possible
//! from this build. Untested on hardware; see docs/firmware.md.
#![no_std]
#![no_main]

use esp_hal::delay::Delay;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::rng::Rng;
use esp_hal::time::{Instant, Rate};
use esp_hal::uart::{Config as UartConfig, Uart};
use esp_hal::Blocking;
use mv_deck_protocol::{
    capability, command, heartbeat, level, status, Calibration, Deframer, Device, Frame, Message,
    Quality, Unit, MAX_WIRE,
};
use mv_deck_vl53l0x::{Error as TofError, Vl53l0x};

esp_bootloader_esp_idf::esp_app_desc!();

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    // Restart cleanly; the host sees a new boot id and a new epoch.
    esp_hal::system::software_reset()
}

const FIRMWARE: [u8; 3] = [0, 1, 0];
const HW_REV: u8 = 3;
const BAUD: u32 = 115_200;

const TCA9548A: u8 = 0x70;
const INA226: u8 = 0x40;
const CH_INA226: u8 = 1;
const CH_VL53L0X: u8 = 7;
/// Protocol channel for the supply bus voltage.
const CH_SUPPLY: u8 = 0;
/// Protocol channel for the VL53L0X distance.
const CH_DISTANCE: u8 = 2;
const CH_SHUNT: u8 = mv_deck_protocol::channel::SHUNT;
const RANGE_US: u64 = 200_000;

const SAMPLE_US: u64 = 100_000;
const HEARTBEAT_US: u64 = 500_000;
const HELLO_US: u64 = 5_000_000;
const REPROBE_US: u64 = 5_000_000;

type Bus = I2c<'static, Blocking>;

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

fn read_u16(bus: &mut Bus, addr: u8, reg: u8) -> Option<u16> {
    let mut b = [0u8; 2];
    bus.write_read(addr, &[reg], &mut b).ok()?;
    Some(u16::from_be_bytes(b))
}

/// INA226 manufacturer ID 0x5449 ("TI") and die ID 0x2260.
fn identify_ina226(bus: &mut Bus) -> bool {
    let ok = select(bus, CH_INA226)
        && read_u16(bus, INA226, 0xFE) == Some(0x5449)
        && read_u16(bus, INA226, 0xFF) == Some(0x2260);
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

/// Bus and shunt voltage in µV. The INA226 bus register LSB is 1.25 mV;
/// the shunt register is signed with a 2.5 µV LSB.
fn read_ina226_microvolts(bus: &mut Bus) -> Option<(i32, i32)> {
    let raw = if select(bus, CH_INA226) {
        read_u16(bus, INA226, 0x02).zip(read_u16(bus, INA226, 0x01))
    } else {
        None
    };
    deselect(bus);
    raw.map(|(v, s)| (i32::from(v) * 1_250, i32::from(s as i16) * 5 / 2))
}

#[esp_hal::main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    let mut delay = Delay::new();
    let boot_id = Rng::new().random();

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
        capabilities: capability::STATUS | capability::SAMPLES,
    };
    link.send(hello);

    let mut mux_ok = false;
    let mut ina_ok = false;
    let mut tof = Vl53l0x::default();
    let mut tof_ok = false;
    let mut tof_reported: Option<&'static str> = None;
    let mut next_range = RANGE_US;
    let mut next_probe = 0u64;
    let mut next_sample = SAMPLE_US;
    let mut next_heartbeat = HEARTBEAT_US;
    let mut next_hello = HELLO_US;
    let mut deframer = Deframer::new();
    let mut rx = [0u8; 64];

    loop {
        let now = now_us();

        // Identify peripherals at boot and again while any is missing.
        if now >= next_probe {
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
                ina_ok = identify_ina226(&mut bus);
                link.log(
                    level::INFO,
                    if ina_ok {
                        "INA226 identified on channel 1"
                    } else {
                        "INA226 not found on channel 1"
                    },
                );
            }
            if mux_ok && !tof_ok {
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

        // Host requests.
        if link.uart.read_ready() {
            if let Ok(n) = link.uart.read(&mut rx) {
                let mut reply: Option<(u16, u8, bool)> = None;
                deframer.push(&rx[..n], |r| {
                    if let Ok(Frame {
                        message:
                            Message::Request {
                                correlation,
                                command: c,
                                ..
                            },
                        ..
                    }) = r
                    {
                        reply = Some(match c {
                            command::PING => (correlation, status::OK, false),
                            command::GET_HELLO => (correlation, status::OK, true),
                            _ => (correlation, status::UNSUPPORTED, false),
                        });
                    }
                });
                if let Some((correlation, st, send_hello)) = reply {
                    link.send(Message::Ack {
                        correlation,
                        status: st,
                    });
                    if send_hello {
                        link.send(hello);
                    }
                }
            }
        }

        if ina_ok && now >= next_sample {
            next_sample += SAMPLE_US;
            let (quality, bus_uv, shunt_uv) = match read_ina226_microvolts(&mut bus) {
                Some((v, s)) => (Quality::Valid, v, s),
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
        if tof_ok && now >= next_range {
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
        if now >= next_heartbeat {
            next_heartbeat += HEARTBEAT_US;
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
