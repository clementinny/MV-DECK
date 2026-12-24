//! MV-DECK ZERO panel controller, RP2040-Zero (U14), hardware revision P03.
//!
//! One composite USB device:
//! - HID keyboard: five-way pad, ESC, FN (F13) and encoder push (F14);
//! - HID mouse: joystick pointer, left and right buttons, encoder wheel;
//! - CDC ACM: status in wire format version 1 (HELLO, HEARTBEAT, LOG, ACK);
//! - four more CDC ACM ports: RS232, RS485, GPS and the tag reader.
//!
//! With the build feature `speaker` it is also a sound card with a speaker
//! and a microphone, and the status link carries the continuity tone of the
//! multimeter (subsystem 11).
//!
//! On request it restarts into the loader in the ROM, for a new program.
//!
//! It draws the running lights round the deck's edge (subsystem 18), dark
//! until the computer asks for them and again when that falls silent.
//!
//! It also hears infrared remote controls and sends their signals (subsystem
//! 14).
//!
//! No input event is ever sent on CDC (protocol P-04). If the MCP23017
//! stops answering, every key and button is released at once. A watchdog
//! resets the controller if the input loop stalls; the host then sees the
//! device disappear and releases anything it still holds.
//!
//! Untested on hardware. See docs/firmware.md for the bench checklist.
#![no_std]
#![no_main]

mod infrared;
mod ports;
#[cfg(feature = "speaker")]
mod speaker;
mod strip;

use core::cell::Cell;

use embassy_executor::Spawner;
use embassy_futures::join::{join, join3, join4, join5};
use embassy_futures::select::select;
use embassy_rp::adc::{self, Adc, Channel as AdcChannel};
use embassy_rp::bind_interrupts;
use embassy_rp::clocks::RoscRng;
use embassy_rp::dma;
use embassy_rp::gpio::{Input, Level, Output, Pull};
use embassy_rp::i2c::{self, I2c};
use embassy_rp::peripherals::{DMA_CH0, I2C1, PIO0, PIO1, UART0, UART1, USB};
use embassy_rp::pio::{self, Pio};
use embassy_rp::pio_programs::uart::{PioUartRx, PioUartRxProgram};
use embassy_rp::pio_programs::ws2812::{PioWs2812, PioWs2812Program};
use embassy_rp::uart;
use embassy_rp::usb::{self, Driver};
use embassy_rp::watchdog::Watchdog;
use embassy_time::{with_timeout, Duration, Instant, Ticker, Timer};
use embassy_usb::class::cdc_acm::{self, CdcAcmClass};
use embassy_usb::class::hid::{self, HidBootProtocol, HidSubclass, HidWriter};
use embassy_usb::Builder;
use mv_deck_panel_logic as logic;
use mv_deck_panel_logic::lights::Lights;
use mv_deck_panel_logic::serial::Faults;
use mv_deck_panel_logic::sound::{Answer, Answers, Speaker};
use mv_deck_protocol::{
    capability, command, heartbeat, level, panel_usb, state_flag, status, subsystem, Deframer,
    Device, Frame, Message, MAX_WIRE,
};
use panic_halt as _;

bind_interrupts!(struct Irqs {
    USBCTRL_IRQ => usb::InterruptHandler<USB>;
    I2C1_IRQ => i2c::InterruptHandler<I2C1>;
    ADC_IRQ_FIFO => adc::InterruptHandler;
    UART0_IRQ => uart::BufferedInterruptHandler<UART0>;
    UART1_IRQ => uart::BufferedInterruptHandler<UART1>;
    PIO1_IRQ_0 => pio::InterruptHandler<PIO1>;
    PIO0_IRQ_0 => pio::InterruptHandler<PIO0>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH0>;
});

/// The version in `Cargo.toml`.
const FIRMWARE: [u8; 3] = mv_deck_protocol::update::version(env!("CARGO_PKG_VERSION"));
/// Tells the computer what a program file is, see `PANEL_MARK` in
/// `protocol/src/update.rs`.
static MARK: &str = concat!("mv-deck-panel firmware ", env!("CARGO_PKG_VERSION"), "\0");
const HW_REV: u8 = 3;

/// MCP23017 with A0..A2 tied low (assumed; confirm on the board).
const MCP_ADDR: u8 = 0x20;
const MCP_IODIRA: u8 = 0x00;
const MCP_GPPUA: u8 = 0x0C;
const MCP_GPIOA: u8 = 0x12;
const MCP_OLATB: u8 = 0x15;
/// GPB3 opens the 5 V of the running lights (LED_EN). All others are keys.
const LED_EN: u8 = 1 << 3;

/// Switch poll period (design target 5 ms) and pointer report period.
const POLL: Duration = Duration::from_millis(5);
const POINTER_EVERY: u32 = 2;
/// Edges per EC11 detent: 4 for full-cycle types. Set after the bench count.
const EDGES_PER_DETENT: i16 = 4;
/// Joystick Y grows downward on screen; flip if the stick reads inverted.
const INVERT_Y: bool = false;
/// Longest wait for the host to take a HID report before moving on.
const REPORT_TIMEOUT: Duration = Duration::from_millis(20);

const CAPABILITIES: u32 = capability::HID_INPUT
    | capability::STATUS
    | capability::INFRARED
    | capability::LOADER
    | capability::LIGHTS
    | if cfg!(feature = "speaker") {
        capability::SOUND
    } else {
        0
    };

/// State shared between the concurrent futures of the single executor.
struct Shared {
    wheel: Cell<i32>,
    expander_ok: Cell<bool>,
    expander_lost_log: Cell<bool>,
    answers: Cell<Answers>,
    speaker: Cell<Speaker>,
    infrared: infrared::Shared,
    lights: Cell<Lights>,
    /// The strip wants its 5 V.
    light_power: Cell<bool>,
    /// When the computer was last heard, µs.
    heard: Cell<u64>,
    hello_requested: Cell<bool>,
    /// The computer wants to replace this program.
    leave: Cell<bool>,
    seq: Cell<u16>,
    dropped: Cell<u32>,
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    // Used here, so that the linker keeps it.
    core::hint::black_box(MARK);
    let p = embassy_rp::init(Default::default());
    let mut watchdog = Watchdog::new(p.WATCHDOG);
    watchdog.start(Duration::from_millis(1_000));
    let boot_id = RoscRng.next_u32();

    // USB composite: keyboard, mouse, CDC. IADs let Linux bind CDC correctly.
    let mut config = embassy_usb::Config::new(panel_usb::VID, panel_usb::PID);
    config.manufacturer = Some("MV-DECK ZERO");
    config.product = Some("Panel controller");
    config.max_power = 100;
    config.max_packet_size_0 = 64;
    config.composite_with_iads = true;
    config.device_class = 0xEF;
    config.device_sub_class = 0x02;
    config.device_protocol = 0x01;

    // Class state must outlive the builder that borrows it.
    let mut kb_state = hid::State::new();
    let mut mouse_state = hid::State::new();
    let mut cdc_state = cdc_acm::State::new();
    let mut port_states = [(); 4].map(|()| cdc_acm::State::new());
    let mut config_descriptor = [0; 640];
    let mut bos_descriptor = [0; 256];
    let mut control_buf = [0; 64];
    let mut builder = Builder::new(
        Driver::new(p.USB, Irqs),
        config,
        &mut config_descriptor,
        &mut bos_descriptor,
        &mut [],
        &mut control_buf,
    );
    let mut keyboard = HidWriter::<_, 8>::new(
        &mut builder,
        &mut kb_state,
        hid::Config {
            report_descriptor: logic::KEYBOARD_DESCRIPTOR,
            request_handler: None,
            poll_ms: 5,
            max_packet_size: 8,
            hid_subclass: HidSubclass::Boot,
            hid_boot_protocol: HidBootProtocol::Keyboard,
        },
    );
    let mut mouse = HidWriter::<_, 4>::new(
        &mut builder,
        &mut mouse_state,
        hid::Config {
            report_descriptor: logic::MOUSE_DESCRIPTOR,
            request_handler: None,
            poll_ms: 5,
            max_packet_size: 8,
            hid_subclass: HidSubclass::No,
            hid_boot_protocol: HidBootProtocol::None,
        },
    );
    let cdc = CdcAcmClass::new(&mut builder, &mut cdc_state, 64);
    // The order gives the interface numbers in `panel_usb`.
    let [st_rs232, st_rs485, st_gps, st_rfid] = &mut port_states;
    let usb_rs232 = CdcAcmClass::new(&mut builder, st_rs232, 64);
    let usb_rs485 = CdcAcmClass::new(&mut builder, st_rs485, 64);
    let usb_gps = CdcAcmClass::new(&mut builder, st_gps, 64);
    let usb_rfid = CdcAcmClass::new(&mut builder, st_rfid, 64);
    #[cfg(feature = "speaker")]
    let card = mv_deck_panel_logic::usb_audio::SoundCard::new(&mut builder);
    let mut usb = builder.build();

    // Serial ports (P04): RS232 on GP0/GP1, RS485 on GP4/GP5 with its driver
    // on GP6, GPS on GP14 and the tag reader on GP15.
    let faults = [Cell::new(Faults::default()), Cell::new(Faults::default())];
    let Pio {
        mut common,
        sm0,
        sm1,
        sm2,
        sm3,
        ..
    } = Pio::new(p.PIO1, Irqs);
    let program = PioUartRxProgram::new(&mut common);
    let gps = PioUartRx::new(9_600, &mut common, sm0, p.PIN_14, &program);
    let rfid = PioUartRx::new(9_600, &mut common, sm1, p.PIN_15, &program);
    let ir_receiver = infrared::Receiver::new(&mut common, sm2, p.PIN_7);
    let ir_led = infrared::Led::new(&mut common, sm3, p.PIN_29);
    let driver = Output::new(p.PIN_6, Level::Low);
    let serial = join4(
        ports::uart_port(p.UART0, p.PIN_0, p.PIN_1, Irqs, None, usb_rs232, &faults[0]),
        ports::uart_port(
            p.UART1,
            p.PIN_4,
            p.PIN_5,
            Irqs,
            Some(driver),
            usb_rs485,
            &faults[1],
        ),
        ports::listen_port(gps, usb_gps),
        ports::listen_port(rfid, usb_rfid),
    );

    // Panel inputs (P03): expander on GP2/GP3, encoder on GP12/GP13,
    // joystick on GP26/GP27 with its push on GP28.
    let mut i2c_config = i2c::Config::default();
    i2c_config.frequency = 100_000;
    let mut bus = I2c::new_async(p.I2C1, p.PIN_3, p.PIN_2, Irqs, i2c_config);
    let mut adc = Adc::new(p.ADC, Irqs, adc::Config::default());
    let mut joy_x = AdcChannel::new_pin(p.PIN_26, Pull::None);
    let mut joy_y = AdcChannel::new_pin(p.PIN_27, Pull::None);
    let joy_push = Input::new(p.PIN_28, Pull::Up);
    let mut enc_a = Input::new(p.PIN_12, Pull::Up);
    let mut enc_b = Input::new(p.PIN_13, Pull::Up);
    enc_a.set_schmitt(true);
    enc_b.set_schmitt(true);

    let shared = Shared {
        wheel: Cell::new(0),
        expander_ok: Cell::new(false),
        expander_lost_log: Cell::new(false),
        answers: Cell::new(Answers::default()),
        speaker: Cell::new(Speaker::default()),
        infrared: infrared::Shared::default(),
        lights: Cell::new(Lights::default()),
        light_power: Cell::new(false),
        heard: Cell::new(0),
        hello_requested: Cell::new(true),
        leave: Cell::new(false),
        seq: Cell::new(0),
        dropped: Cell::new(0),
    };
    let s = &shared;

    // Encoder: count detents on every edge of either pin.
    let encoder = async {
        let mut q = logic::Quadrature::new(EDGES_PER_DETENT, enc_a.is_high(), enc_b.is_high());
        loop {
            select(enc_a.wait_for_any_edge(), enc_b.wait_for_any_edge()).await;
            let d = q.update(enc_a.is_high(), enc_b.is_high());
            if d != 0 {
                s.wheel.set(s.wheel.get() + i32::from(d));
            }
        }
    };

    // Switches, joystick and HID reports.
    let inputs = async {
        // Calibrate the joystick center while nobody should touch it.
        let mut sum = [0u32; 2];
        for _ in 0..32 {
            sum[0] += u32::from(adc.read(&mut joy_x).await.unwrap_or(2048));
            sum[1] += u32::from(adc.read(&mut joy_y).await.unwrap_or(2048));
            Timer::after_millis(1).await;
        }
        let stick = logic::Joystick::calibrated([(sum[0] / 32) as u16, (sum[1] / 32) as u16]);
        let mut debouncer = logic::Debouncer::default();
        let mut last_keys = [0u8; 8];
        let mut last_buttons = 0u8;
        let mut push_history = 0u8;
        let mut led_en = false;
        let mut tick = 0u32;
        let mut ticker = Ticker::every(POLL);
        loop {
            ticker.next().await;
            watchdog.feed(Duration::from_millis(1_000));
            tick = tick.wrapping_add(1);

            if !s.expander_ok.get() {
                // Inputs with pull-ups; GPA7 (touchpad reset) stays an input.
                // The level of LED_EN before the pin drives it.
                led_en = false;
                let ok = bus.write_async(MCP_ADDR, [MCP_OLATB, 0x00]).await.is_ok()
                    && bus
                        .write_async(MCP_ADDR, [MCP_IODIRA, 0xFF, !LED_EN])
                        .await
                        .is_ok()
                    && bus
                        .write_async(MCP_ADDR, [MCP_GPPUA, 0xFF, 0x07])
                        .await
                        .is_ok();
                s.expander_ok.set(ok);
            }
            let want = s.light_power.get();
            if s.expander_ok.get() && want != led_en {
                let level = if want { LED_EN } else { 0 };
                if bus.write_async(MCP_ADDR, [MCP_OLATB, level]).await.is_ok() {
                    led_en = want;
                }
            }
            let mut ports = [0xFFu8; 2];
            let pressed = if s.expander_ok.get() {
                match bus
                    .write_read_async(MCP_ADDR, [MCP_GPIOA], &mut ports)
                    .await
                {
                    Ok(()) => debouncer.update(logic::pressed_from_ports(ports[0], ports[1])),
                    Err(_) => {
                        // Release everything at once and say why.
                        s.expander_ok.set(false);
                        s.expander_lost_log.set(true);
                        debouncer.reset();
                        0
                    }
                }
            } else {
                0
            };

            let keys = logic::keyboard_report(pressed);
            if keys != last_keys
                && with_timeout(REPORT_TIMEOUT, keyboard.write(&keys))
                    .await
                    .is_ok()
            {
                last_keys = keys;
            }

            if tick.is_multiple_of(POINTER_EVERY) {
                push_history = push_history << 1 | u8::from(joy_push.is_low());
                let push = push_history & 0b11 == 0b11;
                let x = adc.read(&mut joy_x).await.unwrap_or(stick.center[0]);
                let y = adc.read(&mut joy_y).await.unwrap_or(stick.center[1]);
                let (dx, mut dy) = stick.motion(x, y);
                if INVERT_Y {
                    dy = dy.saturating_neg();
                }
                let detents = s.wheel.replace(0).clamp(-127, 127) as i8;
                let wheel = logic::wheel_for_detents(detents);
                let buttons = logic::mouse_buttons(pressed, push);
                if dx != 0 || dy != 0 || wheel != 0 || buttons != last_buttons {
                    let report = logic::mouse_report(buttons, dx, dy, wheel);
                    if with_timeout(REPORT_TIMEOUT, mouse.write(&report))
                        .await
                        .is_ok()
                    {
                        last_buttons = buttons;
                    } else {
                        // Keep the detents for the next report.
                        s.wheel.set(s.wheel.get() + i32::from(detents));
                    }
                }
            }
        }
    };

    // Status link: HELLO, HEARTBEAT, LOG and request handling.
    let status_link = async {
        let (mut tx, mut rx) = cdc.split();
        let send = |message: Message<'_>, out: &mut [u8; MAX_WIRE]| -> usize {
            let frame = Frame {
                seq: s.seq.get(),
                ticks: Instant::now().as_micros() as u32,
                message,
            };
            s.seq.set(s.seq.get().wrapping_add(1));
            frame.encode(out).unwrap_or(0)
        };
        let hello = Message::Hello {
            device: Device::Panel,
            hw_rev: HW_REV,
            firmware: FIRMWARE,
            boot_id,
            tick_hz: 1_000_000,
            capabilities: CAPABILITIES,
        };
        let writer = async {
            let mut out = [0u8; MAX_WIRE];
            let mut ticker = Ticker::every(Duration::from_millis(50));
            let mut n = 0u32;
            loop {
                tx.wait_connection().await;
                ticker.next().await;
                n = n.wrapping_add(1);
                let mut queue: [Option<Message<'_>>; 3] = [None; 3];
                if s.hello_requested.replace(false) || n.is_multiple_of(100) {
                    queue[0] = Some(hello);
                }
                if s.expander_lost_log.replace(false) {
                    queue[1] = Some(Message::Log {
                        level: level::WARNING,
                        text: b"MCP23017 not responding; keys released",
                    });
                }
                if n.is_multiple_of(10) {
                    let flags = if s.expander_ok.get() {
                        0
                    } else {
                        heartbeat::DEGRADED
                    };
                    queue[2] = Some(Message::Heartbeat {
                        flags,
                        dropped: s.dropped.get(),
                    });
                }
                let mut lights = s.lights.get();
                if lights.tick(Instant::now().as_micros(), s.heard.get()) {
                    let mut a = s.answers.get();
                    a.push(lights.gone());
                    s.answers.set(a);
                }
                s.lights.set(lights);
                let answers = s.answers.take();
                let answers = answers.iter().map(|a| match a {
                    Answer::Ack {
                        correlation,
                        status,
                    } => Message::Ack {
                        correlation,
                        status,
                    },
                    Answer::State(subsystem, field, value, writable) => Message::State {
                        subsystem,
                        field,
                        flags: if writable { state_flag::WRITABLE } else { 0 },
                        value,
                    },
                });
                for m in queue.into_iter().flatten().chain(answers) {
                    let len = send(m, &mut out);
                    if write_frame(&mut tx, &out[..len]).await.is_err() {
                        s.dropped.set(s.dropped.get().wrapping_add(1));
                    }
                }
                if s.leave.get() {
                    // The answer has left. The ROM's loader appears as a
                    // drive; no program can damage it. USB goes away, so
                    // the computer releases every key.
                    Timer::after_millis(50).await;
                    embassy_rp::rom_data::reset_to_usb_boot(0, 0);
                }
                // What the infrared receiver heard, three parts at a time.
                for _ in 0..3 {
                    let mut part = [0; 118];
                    let Some(part) = s.infrared.next_part(&mut part) else {
                        break;
                    };
                    let len = send(Message::Infrared { part }, &mut out);
                    if write_frame(&mut tx, &out[..len]).await.is_err() {
                        s.dropped.set(s.dropped.get().wrapping_add(1));
                    }
                }
                // Line errors, at most one note per port every five seconds.
                if n.is_multiple_of(100) {
                    for (port, cell) in ["RS232", "RS485"].into_iter().zip(&faults) {
                        let f = cell.take();
                        if f.any() {
                            let mut text = [0; 96];
                            let note = Message::Log {
                                level: level::WARNING,
                                text: f.note(port, &mut text),
                            };
                            let len = send(note, &mut out);
                            if write_frame(&mut tx, &out[..len]).await.is_err() {
                                s.dropped.set(s.dropped.get().wrapping_add(1));
                            }
                        }
                    }
                }
            }
        };
        let reader = async {
            let mut deframer = Deframer::new();
            let mut buf = [0u8; 64];
            loop {
                rx.wait_connection().await;
                let Ok(n) = rx.read_packet(&mut buf).await else {
                    continue;
                };
                deframer.push(&buf[..n], |r| {
                    let Ok(frame) = r else { return };
                    let mut speaker = s.speaker.get();
                    speaker.heard(Instant::now().as_micros());
                    s.heard.set(Instant::now().as_micros());
                    if let Message::Request {
                        correlation,
                        command: c,
                        args,
                    } = frame.message
                    {
                        let mut report = false;
                        let mut answers = s.answers.get();
                        let st = match c {
                            command::SEND_INFRARED => s.infrared.part(args),
                            command::SET | command::GET_STATE
                                if args.first() == Some(&subsystem::INFRARED) =>
                            {
                                s.infrared.request(c, args, &mut answers)
                            }
                            command::SET | command::GET_STATE
                                if args.first() == Some(&subsystem::LIGHTS) =>
                            {
                                let mut lights = s.lights.get();
                                let st = lights.request(c, args, &mut answers);
                                s.lights.set(lights);
                                st
                            }
                            command::PING => status::OK,
                            command::ENTER_LOADER => {
                                if args == mv_deck_protocol::update::LOADER_KEY {
                                    s.leave.set(true);
                                    status::OK
                                } else {
                                    status::INVALID
                                }
                            }
                            command::GET_HELLO => {
                                s.hello_requested.set(true);
                                status::OK
                            }
                            command::SET | command::GET_STATE if cfg!(feature = "speaker") => {
                                let (st, r) = speaker.request(c, args);
                                report = r;
                                st
                            }
                            _ => status::UNSUPPORTED,
                        };
                        if report {
                            answers.push(Answer::tone(speaker.on()));
                        }
                        answers.push(Answer::Ack {
                            correlation,
                            status: st,
                        });
                        s.answers.set(answers);
                    }
                    s.speaker.set(speaker);
                });
            }
        };
        join(writer, reader).await;
    };

    let mut pio0 = Pio::new(p.PIO0, Irqs);
    let bits = PioWs2812Program::new(&mut pio0.common);
    let strip = PioWs2812::new(&mut pio0.common, pio0.sm1, p.DMA_CH0, Irqs, p.PIN_17, &bits);
    #[cfg(feature = "speaker")]
    let sound = {
        speaker::start(
            p.CORE1,
            &mut pio0.common,
            pio0.sm0,
            p.PIN_8,
            p.PIN_9,
            p.PIN_10,
            p.PIN_11,
        );
        speaker::serve(card, s)
    };
    #[cfg(not(feature = "speaker"))]
    let sound = core::future::pending::<()>();
    let remote = join(ir_receiver.run(s), ir_led.run(s));
    join3(
        join5(usb.run(), encoder, inputs, status_link, serial),
        sound,
        join(remote, strip::run(strip, s)),
    )
    .await;
}

/// Write one encoded frame as 64-byte packets, ending with a short packet.
async fn write_frame<'d>(
    tx: &mut cdc_acm::Sender<'d, Driver<'d, USB>>,
    bytes: &[u8],
) -> Result<(), embassy_usb::driver::EndpointError> {
    for chunk in bytes.chunks(64) {
        tx.write_packet(chunk).await?;
    }
    if bytes.len().is_multiple_of(64) {
        tx.write_packet(&[]).await?;
    }
    Ok(())
}
