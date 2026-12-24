//! MV-DECK ZERO controller wire format, wire version 1.
//!
//! Every frame is `COBS(body) 0x00`. The body is
//! `version u8 · type u8 · seq u16 · ticks u32 · payload · crc u16`, all
//! little-endian. The CRC is CRC-16/CCITT-FALSE over everything before it.
//!
//! This crate is the single implementation of the format. It needs no
//! standard library and no allocator, so the RP2040 and ESP32 firmware and
//! the Linux host all link the same code. Semantics are in
//! `docs/protocol.md`.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

use core::fmt;

pub mod can;
pub mod clock;
pub mod infrared;
pub mod lights;
pub mod nfc;
pub mod onair;
pub mod power;
pub mod radio;
pub mod tone;
pub mod transmit;
pub mod update;

/// Wire version carried in every frame. Incompatible changes increment it.
pub const VERSION: u8 = 1;
/// Largest decoded body, header and CRC included.
pub const MAX_BODY: usize = 128;
/// Header bytes before the payload.
pub const HEADER_LEN: usize = 8;
/// Largest payload.
pub const MAX_PAYLOAD: usize = MAX_BODY - HEADER_LEN - 2;
/// Largest encoded frame, delimiter excluded.
pub const MAX_ENCODED: usize = MAX_BODY + MAX_BODY.div_ceil(254);
/// Buffer size that always holds one encoded frame and its delimiter.
pub const MAX_WIRE: usize = MAX_ENCODED + 1;

/// The panel controller on USB: which interface is what. The first interface
/// of each serial port is the one operating systems report for it.
pub mod panel_usb {
    /// pid.codes test identifiers. Replace before any device leaves the bench.
    pub const VID: u16 = 0x1209;
    pub const PID: u16 = 0x0001;
    /// The controller link that carries this protocol.
    pub const LINK: u8 = 2;
    pub const RS232: u8 = 4;
    pub const RS485: u8 = 6;
    pub const GPS: u8 = 8;
    pub const RFID: u8 = 10;
    /// Interfaces in all: keyboard, mouse and five serial ports of two each.
    pub const COUNT: u8 = 12;

    /// The connector behind a serial port, or `None` for the controller link
    /// and for anything that is not a serial port.
    pub fn connector(interface: u8) -> Option<&'static str> {
        match interface {
            RS232 => Some("RS232"),
            RS485 => Some("RS485"),
            GPS => Some("GPS"),
            RFID => Some("RFID"),
            _ => None,
        }
    }
}

/// REQUEST command codes defined in wire version 1.
pub mod command {
    pub const PING: u8 = 0x01;
    pub const GET_HELLO: u8 = 0x02;
    /// Arguments: subsystem u8, field u8, value i32. Changes one writable
    /// STATE field. ACK OK means the device accepted it; the new value is
    /// confirmed by the next STATE frame for that field.
    pub const SET: u8 = 0x10;
    /// Arguments: subsystem u8. The device sends one STATE frame for every
    /// field it supports in that subsystem, then the ACK.
    pub const GET_STATE: u8 = 0x11;
    /// Arguments: subsystem u8 of a radio, then 1 to 60 bytes. Sends them as
    /// one packet. Refused with UNSAFE unless that radio is ARMED, and with
    /// BUSY while a packet is on the air or its time is used up. A PACKET
    /// with the SENT flag follows when the radio has finished.
    pub const TRANSMIT: u8 = 0x12;
    /// Arguments: lengths in the whole signal u16, place of the first one in
    /// this part u16, carrier in 0.1 kHz u16, then 1 to 54 lengths u16 in
    /// 10 µs, marks and spaces in turn. Parts come in order. The infrared
    /// LED sends the signal once it is complete, see [`super::infrared`].
    pub const SEND_INFRARED: u8 = 0x13;
    /// Arguments: length u32 and CRC-32 u32 of a new program for this
    /// controller, see [`super::update`]. Length 0 gives an update up.
    /// Refused with UNSAFE while an output is on or a radio is armed, and
    /// with INVALID when it does not fit.
    pub const UPDATE_BEGIN: u8 = 0x14;
    /// Arguments: offset u32, then up to [`super::update::BLOCK`] bytes, in
    /// order, each part but the last a multiple of 4. The ACK comes once
    /// they are written; the host waits for it before the next part, and
    /// may send a part again.
    pub const UPDATE_DATA: u8 = 0x15;
    /// No arguments. The controller reads the program back, compares its
    /// CRC-32 and restarts with it. When it is wrong, a LOG says so, STATUS
    /// goes back to IDLE and the running program stays in use.
    pub const UPDATE_END: u8 = 0x16;
    /// No arguments. Keeps a program that is on trial.
    pub const UPDATE_CONFIRM: u8 = 0x17;
    /// Arguments: [`super::update::LOADER_KEY`]. The RP2040 restarts into
    /// its ROM loader and leaves this link.
    pub const ENTER_LOADER: u8 = 0x18;
    /// Arguments: effect u8 and strength u8, see [`super::haptic`]. Shakes
    /// the deck once.
    pub const VIBRATE: u8 = 0x19;
}

/// STATE subsystems. A device reports only the subsystems and fields it
/// really has; the host offers a control only for a field the device marks
/// writable, within the limits the device reports.
pub mod subsystem {
    /// A programmable DC power supply.
    pub const DC_SUPPLY: u8 = 1;
    /// A waveform generator such as the AD9833.
    pub const GENERATOR: u8 = 2;
    /// RF signal generator (ADF4351).
    pub const RF_GENERATOR: u8 = 3;
    /// Isolated multimeter.
    pub const MULTIMETER: u8 = 4;
    /// The modules on the controller's I²C bus. Fields are the ids in
    /// [`super::module`], values are packed by [`super::module::pack`], and
    /// writing 1 to [`super::module::CHECK`] checks them all again.
    pub const MODULES: u8 = 5;
    /// CAN listener. Frames arrive as CAN messages, see [`super::can`].
    pub const CAN: u8 = 6;
    /// The battery and power board, MVZ-PWR.
    pub const POWER: u8 = 7;
    /// The three radios, listening only. Fields are in [`super::field::radio`].
    pub const LORA: u8 = 8;
    pub const CC1101: u8 = 9;
    pub const NRF24: u8 = 10;
    /// The panel's speaker. Fields are in [`super::field::sound`].
    pub const SOUND: u8 = 11;
    /// The FM transmitter. Fields are in [`super::field::fm`].
    pub const FM_TRANSMITTER: u8 = 12;
    /// The deck's clock. Fields are in [`super::field::clock`].
    pub const CLOCK: u8 = 13;
    /// Infrared receiver and LED. Fields are in [`super::field::infrared`].
    pub const INFRARED: u8 = 14;
    /// The reader for NFC tags. Fields are in [`super::field::nfc`].
    pub const NFC: u8 = 15;
    /// Replacing the controller's program. Fields are in
    /// [`super::field::update`].
    pub const UPDATE: u8 = 16;
    /// The vibration motor. Fields are in [`super::field::haptic`].
    pub const HAPTIC: u8 = 17;
    /// The running lights. Fields are in [`super::field::lights`].
    pub const LIGHTS: u8 = 18;
}

/// What [`command::VIBRATE`] takes. Every effect ends by itself.
pub mod haptic {
    /// A press was accepted.
    pub const CLICK: u8 = 1;
    /// Something needs attention: two short buzzes.
    pub const WARNING: u8 = 2;
    pub const LIGHT: u8 = 1;
    pub const MEDIUM: u8 = 2;
    pub const STRONG: u8 = 3;
}

/// STATE field numbers per subsystem. Fields 0x01 to 0x0F are settings and
/// status, 0x10 and up are limits the device reports about itself.
pub mod field {
    /// DC supply fields. Measured output voltage and current arrive as
    /// SAMPLE channels [`super::channel::DC_VOLTAGE`] and
    /// [`super::channel::DC_CURRENT`].
    pub mod dc {
        /// 0 off, 1 on.
        pub const OUTPUT: u8 = 0x01;
        /// Voltage setpoint, µV.
        pub const VOLTAGE_SET: u8 = 0x02;
        /// Current limit, µA.
        pub const CURRENT_SET: u8 = 0x03;
        /// 0 off, 1 constant voltage, 2 constant current.
        pub const MODE: u8 = 0x04;
        /// Bit set of [`super::protection`]. Writing 0 clears latched
        /// protection, when the field is writable.
        pub const PROTECTION: u8 = 0x05;
        pub const VOLTAGE_MIN: u8 = 0x10;
        pub const VOLTAGE_MAX: u8 = 0x11;
        pub const VOLTAGE_STEP: u8 = 0x12;
        pub const CURRENT_MIN: u8 = 0x13;
        pub const CURRENT_MAX: u8 = 0x14;
        pub const CURRENT_STEP: u8 = 0x15;
        /// What the battery can carry for the output now, mW, −1 not known.
        /// A setting that could take more is refused as unsafe while the
        /// output is on, and so is switching it on.
        pub const POWER_MAX: u8 = 0x16;
    }
    /// DC supply protection bits.
    pub mod protection {
        pub const OVER_VOLTAGE: i32 = 1 << 0;
        pub const OVER_CURRENT: i32 = 1 << 1;
        pub const OVER_TEMPERATURE: i32 = 1 << 2;
        pub const INPUT_LOW: i32 = 1 << 3;
        pub const FAULT: i32 = 1 << 4;
        /// The controller switched the output off because no host frame
        /// arrived for 1 s while it was on (protocol P-06).
        pub const LINK_LOST: i32 = 1 << 5;
        /// The independent hardware cut-off has disconnected the output and
        /// stays latched. Clearing is refused while its cause persists.
        pub const SAFETY_CUTOFF: i32 = 1 << 6;
    }
    /// Waveform generator fields.
    pub mod generator {
        /// 0 off, 1 on.
        pub const OUTPUT: u8 = 0x01;
        /// Frequency in centihertz (0.01 Hz).
        pub const FREQUENCY: u8 = 0x02;
        /// One of [`super::waveform`].
        pub const WAVEFORM: u8 = 0x03;
        /// Phase offset in millidegrees, 0 to 359 999.
        pub const PHASE: u8 = 0x04;
        /// Nominal output amplitude in µV peak to peak, read only; -1 when
        /// not characterised for the current waveform.
        pub const AMPLITUDE: u8 = 0x05;
        /// Nominal DC offset in µV, read only; -1 when not characterised.
        pub const OFFSET: u8 = 0x06;
        pub const FREQUENCY_MIN: u8 = 0x10;
        pub const FREQUENCY_MAX: u8 = 0x11;
        pub const FREQUENCY_STEP: u8 = 0x12;
        /// Bit n set when waveform n is supported.
        pub const WAVEFORMS: u8 = 0x13;
    }
    /// RF generator fields. Frequencies are in kHz, because 4.4 GHz in Hz
    /// does not fit an i32.
    pub mod rf {
        /// 0 off, 1 on. Off at boot, and off again after 1 s without a host
        /// frame.
        pub const OUTPUT: u8 = 0x01;
        pub const FREQUENCY: u8 = 0x02;
        /// Level code; its nominal power is in `LEVEL_POWER + code`.
        pub const LEVEL: u8 = 0x03;
        /// 1 while the synthesiser reports lock.
        pub const LOCKED: u8 = 0x04;
        pub const FREQUENCY_MIN: u8 = 0x10;
        pub const FREQUENCY_MAX: u8 = 0x11;
        pub const FREQUENCY_STEP: u8 = 0x12;
        /// Bit n set when level code n is offered.
        pub const LEVELS: u8 = 0x13;
        /// Nominal output power of level code 0, in 0.01 dBm; codes 1 to 7
        /// follow. A nominal figure, never a measurement.
        pub const LEVEL_POWER: u8 = 0x20;
    }
    /// Multimeter fields. The reading arrives as SAMPLE channel
    /// [`super::channel::METER`]; its unit follows the function.
    pub mod meter {
        /// One of [`super::meter_function`].
        pub const FUNCTION: u8 = 0x01;
        /// One of [`super::meter_status`].
        pub const STATUS: u8 = 0x02;
        /// Range resistor in use, 0 to 3, for resistance, continuity and
        /// capacitance. Each has its own calibration. 0 in other functions.
        pub const RANGE: u8 = 0x03;
        /// Range of the selected function, in the unit of its readings.
        /// Sent before FUNCTION when it changes. Both 0 when none is stated.
        pub const RANGE_MIN: u8 = 0x10;
        pub const RANGE_MAX: u8 = 0x11;
        /// What the function reads with nothing connected, in the unit of its
        /// readings, when that looks like a measurement. 0 when it does not.
        pub const OPEN_READS: u8 = 0x12;
        /// Bit n set when function n is offered. 0 while the board is absent.
        pub const FUNCTIONS: u8 = 0x13;
    }
    /// What the multimeter is doing.
    pub mod meter_status {
        pub const READY: i32 = 0;
        /// A slow measurement runs, such as a large capacitor.
        pub const MEASURING: i32 = 1;
        /// There is a voltage on the terminals, so the function that sends a
        /// current out of them waits.
        pub const VOLTAGE: i32 = 2;
        /// The capacitor does not discharge.
        pub const NOT_DISCHARGING: i32 = 3;
        /// The board's own reference is wrong.
        pub const FAULT: i32 = 4;
    }
    /// Multimeter function codes.
    pub mod meter_function {
        pub const OFF: i32 = 0;
        pub const DC_VOLTAGE: i32 = 1;
        /// RMS value.
        pub const AC_VOLTAGE: i32 = 2;
        pub const DC_CURRENT: i32 = 3;
        pub const RESISTANCE: i32 = 4;
        pub const CONTINUITY: i32 = 5;
        pub const DIODE: i32 = 6;
        pub const CAPACITANCE: i32 = 7;
        pub const POWER: i32 = 8;
    }
    /// CAN listener fields. There is none for sending.
    pub mod can {
        /// 0 off, 1 listening. Off at boot.
        pub const LISTEN: u8 = 0x01;
        /// Code of the bit rate, an index into [`crate::can::BIT_RATES`].
        /// Setting it starts the two counters again.
        pub const BIT_RATE: u8 = 0x02;
        /// Frames the controller received but could not pass on.
        pub const LOST: u8 = 0x03;
        /// Errors seen on the bus. They climb when the bit rate is wrong.
        pub const ERRORS: u8 = 0x04;
        /// Bit n set when bit rate code n is offered.
        pub const BIT_RATES: u8 = 0x13;
    }
    pub mod sound {
        /// 1 while the continuity tone sounds, else 0. It stops by itself
        /// when the host has sent nothing for a second.
        pub const TONE: u8 = 0x01;
    }
    /// Fields of each radio. There is none for sending.
    pub mod radio {
        /// One of [`super::radio_mode`]. Off at boot.
        pub const MODE: u8 = 0x01;
        /// Frequency, kHz.
        pub const FREQUENCY: u8 = 0x02;
        /// Modulation, an index into [`crate::radio::Radio::presets`].
        pub const PRESET: u8 = 0x03;
        /// 0 no answer, 1 it answers but not as this radio should, 2 ready.
        pub const PRESENT: u8 = 0x04;
        /// Packets the radio received but the controller could not pass on.
        pub const LOST: u8 = 0x05;
        /// May this radio send? 0 no, 1 inside the licence-free limits, 2
        /// also outside them, which the person has confirmed. Changing
        /// frequency, modulation or power turns 2 back into 1. Present only
        /// in a controller built to send. Off at boot; one radio at a time.
        pub const ARMED: u8 = 0x06;
        /// Packets sent since boot.
        pub const SENT: u8 = 0x07;
        /// Time on the air still allowed now, ms.
        pub const AIR_LEFT: u8 = 0x08;
        /// Nominal power at the antenna in 0.01 dBm, or `i32::MIN` where
        /// this frequency and modulation may not be sent.
        pub const POWER: u8 = 0x09;
        /// The power asked for, 1 to 100 % of the most the radio can do.
        /// The chip's next lower step is used, see `POWER`.
        pub const POWER_PERCENT: u8 = 0x0A;
        /// How these settings stand to the licence-free limits, a code of
        /// [`super::radio_rule`]. Read only.
        pub const RULE: u8 = 0x0B;
        pub const FREQUENCY_MIN: u8 = 0x10;
        pub const FREQUENCY_MAX: u8 = 0x11;
        pub const FREQUENCY_STEP: u8 = 0x12;
        /// Bit n set when preset n is offered.
        pub const PRESETS: u8 = 0x13;
        /// Bit n set when mode n is offered. Only 0 while the radio is absent.
        pub const MODES: u8 = 0x14;
    }
    /// How a frequency and power stand to the licence-free limits.
    /// NFC tags. Reading goes off when no host frame arrives for 1 s.
    pub mod nfc {
        /// 1 while tags are looked for. Off at boot.
        pub const READ: u8 = 0x01;
        /// 1 while the module answers.
        pub const PRESENT: u8 = 0x02;
        /// The number of the tag on the reader, 0 for none.
        pub const TAG: u8 = 0x03;
    }
    /// Infrared remote controls.
    pub mod infrared {
        /// 1 while signals are heard and passed on as INFRARED messages. Off
        /// at boot.
        pub const LISTEN: u8 = 0x01;
        /// 1 while the LED sends.
        pub const SENDING: u8 = 0x02;
    }
    /// The vibration motor's driver. Read only.
    pub mod haptic {
        /// 1 while it answers.
        pub const PRESENT: u8 = 0x01;
    }
    /// The running lights. All writable.
    pub mod lights {
        /// One of [`crate::lights::effect`], 0 when dark.
        pub const EFFECT: u8 = 0x01;
        /// One of [`crate::lights::colour`].
        pub const COLOUR: u8 = 0x02;
        /// 1 to 100 %.
        pub const BRIGHTNESS: u8 = 0x03;
        /// 1 to 10.
        pub const SPEED: u8 = 0x04;
    }
    /// Replacing the controller's program. All read only.
    pub mod update {
        /// One of [`crate::update::state`].
        pub const STATUS: u8 = 0x01;
        /// Bytes received so far.
        pub const RECEIVED: u8 = 0x02;
        /// Which of its places the running program is in, 0 or 1.
        pub const PLACE: u8 = 0x03;
        /// The largest program that fits, bytes. 0 when the controller's
        /// flash was not laid out for updates.
        pub const SPACE: u8 = 0x10;
    }
    /// The clock that runs on its own battery.
    pub mod clock {
        /// Seconds since the start of 2000, UTC. Sent when each second
        /// begins, and on GET_STATE. A SET takes effect when it arrives, so
        /// it is sent as the second begins.
        pub const TIME: u8 = 0x01;
        /// One of [`super::clock_status`].
        pub const STATUS: u8 = 0x02;
        /// Inside the clock's chip, m°C.
        pub const TEMPERATURE: u8 = 0x03;
    }
    pub mod clock_status {
        /// No clock answers.
        pub const MISSING: i32 = 0;
        pub const RUNS: i32 = 1;
        /// It had stopped, or stands still: its time is worth nothing until
        /// it is set.
        pub const LOST: i32 = 2;
    }
    /// FM transmitter. Goes off when no host frame arrives for 1 s.
    pub mod fm {
        /// 1 from the start until it is confirmed to be off. Refused as
        /// unsafe unless SHIELDED is 1.
        pub const ON: u8 = 0x01;
        /// kHz.
        pub const FREQUENCY: u8 = 0x02;
        /// 1 to 100 % of the greatest power, see [`crate::onair::level`].
        pub const PERCENT: u8 = 0x03;
        /// 1 while the module answers.
        pub const PRESENT: u8 = 0x04;
        /// The person has confirmed that the transmitter stands in a closed
        /// shielded box. 0 again whenever it goes off.
        pub const SHIELDED: u8 = 0x05;
        /// The level for this percentage, dBµV.
        pub const LEVEL: u8 = 0x06;
        /// The sound at its input, dB below the most it takes; -128 unknown.
        pub const AUDIO: u8 = 0x07;
        /// 1 while that is too loud.
        pub const TOO_LOUD: u8 = 0x08;
        pub const FREQUENCY_MIN: u8 = 0x10;
        pub const FREQUENCY_MAX: u8 = 0x11;
        pub const FREQUENCY_STEP: u8 = 0x12;
    }
    pub mod radio_rule {
        pub const PERMITTED: i32 = 0;
        /// Outside every licence-free band.
        pub const BAND: i32 = 1;
        /// Stronger than the band allows.
        pub const POWER: i32 = 2;
        /// The deck never sends with these settings.
        pub const NEVER: i32 = 3;
    }
    pub mod radio_mode {
        pub const OFF: i32 = 0;
        /// Packets at one frequency.
        pub const LISTEN: i32 = 1;
        /// Signal levels over the band around it.
        pub const SCAN: i32 = 2;
    }
    /// Battery and power board. Its voltage and current arrive as SAMPLE
    /// channels [`super::channel::BATTERY_VOLTAGE`] and
    /// [`super::channel::BATTERY_CURRENT`].
    pub mod power {
        /// 1 while the board's battery meter and charger both answer.
        pub const BOARD: u8 = 0x01;
        /// 1 while a good charger is connected, −1 not known.
        pub const EXTERNAL: u8 = 0x02;
        /// Charge state of the BQ25798 (CHG_STAT), −1 not known.
        pub const CHARGE: u8 = 0x03;
        /// Seconds until the controller switches the whole deck off, 0 for
        /// never. The deck's computer sets it as the last thing it does.
        pub const OFF_IN: u8 = 0x04;
        /// What the charger says about itself: bits of
        /// [`crate::power::charger`], −1 not known.
        pub const CHARGER: u8 = 0x05;
        /// 1 while the deck's screen has power, 0 while it is switched off,
        /// −1 when it cannot be switched. On after every start, and on again
        /// after 3 s without a host frame. Needs no power board.
        pub const SCREEN: u8 = 0x06;
        pub const OFF_MIN: u8 = 0x10;
        pub const OFF_MAX: u8 = 0x11;
    }
    /// Waveform codes.
    pub mod waveform {
        pub const SINE: i32 = 0;
        pub const TRIANGLE: i32 = 1;
        pub const SQUARE: i32 = 2;
    }
}

/// STATE flag bits.
pub mod state_flag {
    /// The host may change this field with SET.
    pub const WRITABLE: u8 = 1 << 0;
}

/// HELLO capability bits.
pub mod capability {
    /// Sends user input as USB HID (keyboard and mouse).
    pub const HID_INPUT: u32 = 1 << 0;
    /// Sends HELLO, HEARTBEAT and LOG on this link.
    pub const STATUS: u32 = 1 << 1;
    /// Sends SAMPLE frames.
    pub const SAMPLES: u32 = 1 << 2;
    /// Sends REPORT frames for radio links.
    pub const REPORTS: u32 = 1 << 3;
    /// Has a DC supply subsystem (STATE subsystem 1).
    pub const DC_SUPPLY: u32 = 1 << 4;
    /// Has a waveform generator subsystem (STATE subsystem 2).
    pub const GENERATOR: u32 = 1 << 5;
    /// Has an RF generator subsystem (STATE subsystem 3).
    pub const RF_GENERATOR: u32 = 1 << 6;
    /// Has a multimeter subsystem (STATE subsystem 4).
    pub const MULTIMETER: u32 = 1 << 7;
    /// Checks its I²C modules (STATE subsystem 5).
    pub const MODULES: u32 = 1 << 8;
    /// Listens on a CAN bus (STATE subsystem 6) and sends CAN messages.
    pub const CAN: u32 = 1 << 9;
    /// Looks for the battery and power board (STATE subsystem 7).
    pub const POWER: u32 = 1 << 10;
    /// Has the radio subsystems 8 to 10, which only listen.
    pub const RADIO: u32 = 1 << 11;
    /// Has a speaker (STATE subsystem 11).
    pub const SOUND: u32 = 1 << 12;
    /// Looks for the motion sensor and sends MOTION messages from it.
    pub const MOTION: u32 = 1 << 13;
    /// Has an FM transmitter (STATE subsystem 12).
    pub const FM_TRANSMITTER: u32 = 1 << 14;
    /// Looks for a clock that runs on battery (STATE subsystem 13).
    pub const CLOCK: u32 = 1 << 15;
    /// Hears and sends infrared signals (STATE subsystem 14).
    pub const INFRARED: u32 = 1 << 16;
    /// Reads NFC tags (STATE subsystem 15).
    pub const NFC: u32 = 1 << 17;
    /// Takes a new program over this link (STATE subsystem 16).
    pub const UPDATE: u32 = 1 << 18;
    /// Restarts into its ROM loader on request.
    pub const LOADER: u32 = 1 << 19;
    /// Can shake the deck (STATE subsystem 17).
    pub const HAPTIC: u32 = 1 << 20;
    /// Has running lights round its edge (STATE subsystem 18).
    pub const LIGHTS: u32 = 1 << 21;
}

/// The I²C modules a controller can check. The same list serves the
/// firmware and the host, and a test keeps it equal to `docs/addresses.csv`.
pub mod module {
    /// Field that starts a new check: 1 while one runs, else 0.
    pub const CHECK: u8 = 0xFF;

    /// Result of checking one module.
    pub mod status {
        pub const NOT_CHECKED: u8 = 0;
        /// Its identity register holds the expected value.
        pub const FOUND: u8 = 1;
        /// Something answers, but the part has no identity to compare.
        pub const ANSWERS: u8 = 2;
        /// Nothing acknowledges the address.
        pub const MISSING: u8 = 3;
        /// Another chip answers at this address.
        pub const OTHER: u8 = 4;
        /// The transfer failed in another way, such as a bus held low.
        pub const BUS_ERROR: u8 = 5;
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Place {
        Main,
        /// Behind the multimeter's isolator.
        Isolated,
        /// Behind this channel of the TCA9548A.
        Channel(u8),
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Module {
        /// STATE field number, never reused.
        pub id: u8,
        pub name: &'static str,
        pub place: Place,
        pub address: u8,
        /// In the drawings of revision P03. The others are decided for a
        /// later revision, so their absence is no fault.
        pub drawn: bool,
    }

    const fn m(id: u8, name: &'static str, place: Place, address: u8, drawn: bool) -> Module {
        Module {
            id,
            name,
            place,
            address,
            drawn,
        }
    }

    pub const MUX: u8 = 1;

    use Place::{Channel, Isolated, Main};
    pub const ALL: [Module; 19] = [
        m(MUX, "TCA9548A multiplexer", Main, 0x70, true),
        m(2, "TPS55289 DC supply converter", Main, 0x75, false),
        m(3, "MCP23017 control lines", Main, 0x21, false),
        m(4, "Multimeter control lines", Isolated, 0x22, false),
        m(5, "INA226 multimeter", Isolated, 0x44, false),
        m(6, "ADS1115 multimeter", Isolated, 0x49, false),
        m(7, "TH06 temperature and humidity", Channel(0), 0x40, true),
        m(8, "INA226 deck supply", Channel(1), 0x40, true),
        m(9, "INA226 DC supply output", Channel(1), 0x41, false),
        m(10, "DS3231 clock", Channel(2), 0x68, true),
        m(11, "MPU6500 motion", Channel(3), 0x68, true),
        m(12, "ADS1115 analogue inputs", Channel(4), 0x48, true),
        m(13, "MCP4725 analogue output", Channel(4), 0x60, true),
        m(14, "DRV2605L haptics", Channel(5), 0x5A, true),
        m(15, "PN532 NFC", Channel(6), 0x24, true),
        m(16, "VL53L0X distance", Channel(7), 0x29, true),
        m(17, "MLX90614 infrared thermometer", Channel(7), 0x5A, false),
        m(18, "BQ25798 battery charger", Channel(1), 0x6B, false),
        m(19, "Si4713 FM transmitter", Channel(2), 0x63, false),
    ];

    /// Status in the low byte, then a 16-bit identity when one was read.
    pub fn pack(status: u8, identity: Option<u16>) -> i32 {
        i32::from(status) | identity.map_or(0, |v| i32::from(v) << 8 | 1 << 24)
    }

    pub fn unpack(value: i32) -> (u8, Option<u16>) {
        (
            value as u8,
            (value >> 24 & 1 == 1).then_some((value >> 8) as u16),
        )
    }
}

/// The multimeter board MVZ-DMM as designed. Nothing has been measured.
pub mod meter {
    use super::field::meter_function as mf;

    /// Range of a function in the unit of its readings.
    pub fn design_range(function: i32) -> Option<(i32, i32)> {
        Some(match function {
            mf::DC_VOLTAGE => (-12_000_000, 12_000_000),
            mf::AC_VOLTAGE => (0, 6_000_000),
            mf::DC_CURRENT => (-500_000, 500_000),
            mf::RESISTANCE => (0, 1_000_000_000),
            mf::CONTINUITY => (0, 1_000_000),
            mf::DIODE => (0, 2_500_000),
            mf::CAPACITANCE => (100_000, 1_000_000_000),
            mf::POWER => (-6_000_000, 6_000_000),
            _ => return None,
        })
    }

    /// The input divider ends at half the reference, so open leads settle
    /// there in the DC voltage function.
    pub const OPEN_VOLTAGE_UV: i32 = 1_500_000;
}

/// SAMPLE channel numbers used by MV-DECK ZERO controllers. Receivers
/// match the unit as well as the number.
pub mod channel {
    /// Supply voltage, µV.
    pub const SUPPLY: u8 = 0;
    /// Load current, µA.
    pub const CURRENT: u8 = 1;
    /// VL53L0X distance, µm.
    pub const DISTANCE: u8 = 2;
    /// Voltage across the current shunt, µV. The host turns it into load
    /// current only once the user has entered the shunt resistance.
    pub const SHUNT: u8 = 3;
    /// Ambient temperature, m°C.
    pub const TEMPERATURE: u8 = 4;
    /// Relative humidity, m%RH.
    pub const HUMIDITY: u8 = 5;
    /// Battery voltage, µV. Sent only while the power board answers.
    pub const BATTERY_VOLTAGE: u8 = 6;
    /// Current out of the battery, µA; negative while it charges.
    pub const BATTERY_CURRENT: u8 = 7;
    /// DC supply output voltage, µV.
    pub const DC_VOLTAGE: u8 = 8;
    /// DC supply output current, µA.
    pub const DC_CURRENT: u8 = 9;
    /// Multimeter reading, in the unit of the selected function. Quality
    /// OutOfRange is an open circuit or an overload.
    pub const METER: u8 = 10;
    /// What the infrared thermometer sees, m°C, for a perfectly black
    /// surface. The host corrects it for the real one.
    pub const SURFACE: u8 = 11;
    /// The infrared thermometer's own temperature, m°C.
    pub const SURFACE_SENSOR: u8 = 12;
}

/// HEARTBEAT flag bits.
pub mod heartbeat {
    /// A peripheral the controller needs is not responding. A LOG frame
    /// names it when the condition starts.
    pub const DEGRADED: u8 = 1 << 0;
}

/// LOG levels.
pub mod level {
    pub const INFO: u8 = 1;
    pub const WARNING: u8 = 2;
    pub const ERROR: u8 = 3;
}

/// ACK status codes.
pub mod status {
    pub const OK: u8 = 0;
    pub const UNSUPPORTED: u8 = 1;
    pub const INVALID: u8 = 2;
    pub const BUSY: u8 = 3;
    pub const UNSAFE: u8 = 4;
}

/// CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF, no reflection, no xorout.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Consistent Overhead Byte Stuffing into `out`, without a delimiter.
/// Returns the encoded length.
pub fn cobs_encode(data: &[u8], out: &mut [u8]) -> Result<usize, EncodeError> {
    let mut put = |i: usize, b: u8| -> Result<(), EncodeError> {
        *out.get_mut(i).ok_or(EncodeError::BufferTooSmall)? = b;
        Ok(())
    };
    let mut code_at = 0;
    let mut n = 1;
    let mut code = 1u8;
    put(0, 0)?;
    for (i, &b) in data.iter().enumerate() {
        if b == 0 {
            put(code_at, code)?;
            code_at = n;
            put(n, 0)?;
            n += 1;
            code = 1;
            continue;
        }
        put(n, b)?;
        n += 1;
        code += 1;
        // A full block of 254 data bytes ends without an implied zero.
        if code == 0xFF && i + 1 < data.len() {
            put(code_at, code)?;
            code_at = n;
            put(n, 0)?;
            n += 1;
            code = 1;
        }
    }
    put(code_at, code)?;
    Ok(n)
}

/// Decode one COBS block (no delimiter) into `out`. Returns the length.
pub fn cobs_decode(data: &[u8], out: &mut [u8]) -> Result<usize, FrameError> {
    let mut i = 0;
    let mut n = 0;
    while i < data.len() {
        let code = data[i];
        if code == 0 {
            return Err(FrameError::Cobs);
        }
        let end = i + code as usize;
        if end > data.len() {
            return Err(FrameError::Cobs);
        }
        for &b in &data[i + 1..end] {
            if b == 0 {
                return Err(FrameError::Cobs);
            }
            *out.get_mut(n).ok_or(FrameError::TooLong)? = b;
            n += 1;
        }
        i = end;
        if code != 0xFF && i < data.len() {
            *out.get_mut(n).ok_or(FrameError::TooLong)? = 0;
            n += 1;
        }
    }
    Ok(n)
}

macro_rules! code_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $n:expr),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($(#[$vm])* $v,)*
            /// A code this build does not know, kept as received.
            Other(u8),
        }

        impl $name {
            pub fn from_u8(v: u8) -> Self {
                match v {
                    $($n => Self::$v,)*
                    x => Self::Other(x),
                }
            }

            pub fn to_u8(self) -> u8 {
                match self {
                    $(Self::$v => $n,)*
                    Self::Other(x) => x,
                }
            }
        }
    };
}

code_enum!(
    /// Which controller sent a HELLO.
    Device { Panel = 1, RadioSensor = 2, Simulator = 0x7F }
);
code_enum!(
    /// Physical unit of a SAMPLE value. Values are integers.
    Unit {
        Microvolt = 1, Microamp = 2, Micrometre = 3, MilliCelsius = 4, MilliPercentRh = 5,
        Milliohm = 6, Picofarad = 7, Microwatt = 8
    }
);
code_enum!(
    Quality { Valid = 0, OutOfRange = 1, SensorError = 2, NotReady = 3 }
);
code_enum!(
    Calibration { Uncalibrated = 0, Factory = 1, User = 2, Synthetic = 3 }
);

impl Device {
    pub fn name(self) -> &'static str {
        match self {
            Self::Panel => "Panel controller (RP2040)",
            Self::RadioSensor => "Radio and sensor controller (ESP32)",
            Self::Simulator => "Simulated controller",
            Self::Other(_) => "Unknown controller",
        }
    }
}

/// One reading of the motion sensor, in the axes printed on its module. At
/// rest the acceleration is 1000 mg upwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    pub quality: Quality,
    pub calibration: Calibration,
    /// X, Y, Z in mg.
    pub acceleration: [i16; 3],
    /// About X, Y, Z in 1/50 °/s, right-handed.
    pub rotation: [i16; 3],
}

impl Motion {
    /// Units of [`Self::rotation`] in 1 °/s.
    pub const PER_DEGREE: i32 = 50;
}

/// A message. Variable-length fields borrow from the frame buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message<'a> {
    /// First frame after boot, every 5 s, and the answer to GET_HELLO.
    Hello {
        device: Device,
        hw_rev: u8,
        firmware: [u8; 3],
        boot_id: u32,
        tick_hz: u32,
        capabilities: u32,
    },
    /// Sent at least every 500 ms. `dropped` counts frames the device could
    /// not queue since boot.
    Heartbeat {
        flags: u8,
        dropped: u32,
    },
    Sample {
        channel: u8,
        unit: Unit,
        quality: Quality,
        calibration: Calibration,
        value: i32,
    },
    /// One expected report opportunity on a radio link.
    Report {
        link: u8,
        received: bool,
        node_seq: Option<u16>,
    },
    /// CAN frames in the order received, as [`can::Records`]. The time of
    /// the message is when the controller sent it, not when they arrived.
    Can {
        records: &'a [u8],
    },
    /// A packet a radio heard, as [`radio::Packet`].
    Packet {
        packet: radio::Packet<'a>,
    },
    /// Signal levels a radio measured, as [`radio::Levels`].
    Levels {
        levels: radio::Levels<'a>,
    },
    /// All six axes of the motion sensor, read at the same moment.
    Motion {
        motion: Motion,
    },
    /// Part of an infrared signal that was heard.
    Infrared {
        part: infrared::Part<'a>,
    },
    /// An NFC tag was laid on the reader.
    Tag {
        tag: nfc::Tag<'a>,
    },
    /// Part of the memory of that tag.
    TagMemory {
        part: nfc::Memory<'a>,
    },
    Request {
        correlation: u16,
        command: u8,
        args: &'a [u8],
    },
    Ack {
        correlation: u16,
        status: u8,
    },
    /// One field of a subsystem: a setting, a status or a limit the device
    /// reports about itself. Sent when it changes and on GET_STATE.
    State {
        subsystem: u8,
        field: u8,
        flags: u8,
        value: i32,
    },
    /// `text` is UTF-8 as sent; receivers decode it lossily.
    Log {
        level: u8,
        text: &'a [u8],
    },
    /// A type this build does not know. Counted and ignored.
    Unknown {
        kind: u8,
        payload: &'a [u8],
    },
}

impl Message<'_> {
    pub fn kind(&self) -> u8 {
        match self {
            Self::Hello { .. } => 0x01,
            Self::Heartbeat { .. } => 0x02,
            Self::Sample { .. } => 0x10,
            Self::Report { .. } => 0x11,
            Self::State { .. } => 0x12,
            Self::Can { .. } => 0x13,
            Self::Packet { .. } => 0x14,
            Self::Levels { .. } => 0x15,
            Self::Motion { .. } => 0x16,
            Self::Infrared { .. } => 0x17,
            Self::Tag { .. } => 0x18,
            Self::TagMemory { .. } => 0x19,
            Self::Request { .. } => 0x20,
            Self::Ack { .. } => 0x21,
            Self::Log { .. } => 0x30,
            Self::Unknown { kind, .. } => *kind,
        }
    }
}

/// Appends into a fixed buffer.
struct Writer<'b> {
    buf: &'b mut [u8],
    len: usize,
}

impl Writer<'_> {
    fn put(&mut self, bytes: &[u8]) -> Result<(), EncodeError> {
        let end = self.len + bytes.len();
        self.buf
            .get_mut(self.len..end)
            .ok_or(EncodeError::PayloadTooLong)?
            .copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

/// A frame. `ticks` is the sender's monotonic clock at send time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    pub seq: u16,
    pub ticks: u32,
    pub message: Message<'a>,
}

impl<'a> Frame<'a> {
    /// Encode into `out` as COBS plus the 0x00 delimiter. `out` should be
    /// at least [`MAX_WIRE`] bytes. Returns the number of bytes written.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, EncodeError> {
        let mut body = [0u8; MAX_BODY];
        let mut w = Writer {
            buf: &mut body[..MAX_BODY - 2],
            len: 0,
        };
        w.put(&[VERSION, self.message.kind()])?;
        w.put(&self.seq.to_le_bytes())?;
        w.put(&self.ticks.to_le_bytes())?;
        match self.message {
            Message::Hello {
                device,
                hw_rev,
                firmware,
                boot_id,
                tick_hz,
                capabilities,
            } => {
                w.put(&[
                    device.to_u8(),
                    hw_rev,
                    firmware[0],
                    firmware[1],
                    firmware[2],
                    0,
                ])?;
                w.put(&boot_id.to_le_bytes())?;
                w.put(&tick_hz.to_le_bytes())?;
                w.put(&capabilities.to_le_bytes())?;
            }
            Message::Heartbeat { flags, dropped } => {
                w.put(&[flags])?;
                w.put(&dropped.to_le_bytes())?;
            }
            Message::Sample {
                channel,
                unit,
                quality,
                calibration,
                value,
            } => {
                w.put(&[channel, unit.to_u8(), quality.to_u8(), calibration.to_u8()])?;
                w.put(&value.to_le_bytes())?;
            }
            Message::Report {
                link,
                received,
                node_seq,
            } => {
                w.put(&[link, u8::from(received)])?;
                w.put(&node_seq.unwrap_or(0xFFFF).to_le_bytes())?;
            }
            Message::Request {
                correlation,
                command,
                args,
            } => {
                w.put(&correlation.to_le_bytes())?;
                w.put(&[command])?;
                w.put(args)?;
            }
            Message::Ack {
                correlation,
                status,
            } => {
                w.put(&correlation.to_le_bytes())?;
                w.put(&[status])?;
            }
            Message::State {
                subsystem,
                field,
                flags,
                value,
            } => {
                w.put(&[subsystem, field, flags, 0])?;
                w.put(&value.to_le_bytes())?;
            }
            Message::Log { level, text } => {
                w.put(&[level])?;
                w.put(text)?;
            }
            Message::Can { records } => w.put(records)?,
            Message::Packet { packet } => w.put(packet.write(&mut [0; MAX_PAYLOAD]))?,
            Message::Levels { levels } => w.put(levels.write(&mut [0; MAX_PAYLOAD]))?,
            Message::Motion { motion: m } => {
                w.put(&[m.quality.to_u8(), m.calibration.to_u8()])?;
                for v in m.acceleration.into_iter().chain(m.rotation) {
                    w.put(&v.to_le_bytes())?;
                }
            }
            Message::Infrared { part } => w.put(part.write(&mut [0; MAX_PAYLOAD]))?,
            Message::Tag { tag } => w.put(tag.write(&mut [0; MAX_PAYLOAD]))?,
            Message::TagMemory { part } => w.put(part.write(&mut [0; MAX_PAYLOAD]))?,
            Message::Unknown { payload, .. } => w.put(payload)?,
        }
        let len = w.len;
        let crc = crc16(&body[..len]);
        body[len..len + 2].copy_from_slice(&crc.to_le_bytes());
        let n = cobs_encode(&body[..len + 2], out)?;
        *out.get_mut(n).ok_or(EncodeError::BufferTooSmall)? = 0;
        Ok(n + 1)
    }

    /// Decode one body after COBS decoding. Variable fields borrow `body`.
    pub fn decode_body(body: &'a [u8]) -> Result<Self, FrameError> {
        if body.len() < HEADER_LEN + 2 {
            return Err(FrameError::Short);
        }
        let (data, crc) = body.split_at(body.len() - 2);
        if crc16(data) != u16::from_le_bytes([crc[0], crc[1]]) {
            return Err(FrameError::Crc);
        }
        if data[0] != VERSION {
            return Err(FrameError::Version(data[0]));
        }
        Ok(Self {
            seq: u16::from_le_bytes([data[2], data[3]]),
            ticks: u32::from_le_bytes([data[4], data[5], data[6], data[7]]),
            message: parse(data[1], &data[HEADER_LEN..])?,
        })
    }
}

fn parse(kind: u8, p: &[u8]) -> Result<Message<'_>, FrameError> {
    let u16_at = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]);
    let need = |n: usize| {
        if p.len() == n {
            Ok(())
        } else {
            Err(FrameError::Length { kind })
        }
    };
    Ok(match kind {
        0x01 => {
            need(18)?;
            Message::Hello {
                device: Device::from_u8(p[0]),
                hw_rev: p[1],
                firmware: [p[2], p[3], p[4]],
                boot_id: u32_at(6),
                tick_hz: u32_at(10),
                capabilities: u32_at(14),
            }
        }
        0x02 => {
            need(5)?;
            Message::Heartbeat {
                flags: p[0],
                dropped: u32_at(1),
            }
        }
        0x10 => {
            need(8)?;
            Message::Sample {
                channel: p[0],
                unit: Unit::from_u8(p[1]),
                quality: Quality::from_u8(p[2]),
                calibration: Calibration::from_u8(p[3]),
                value: u32_at(4) as i32,
            }
        }
        0x11 => {
            need(4)?;
            let received = match p[1] {
                0 => false,
                1 => true,
                _ => return Err(FrameError::Length { kind }),
            };
            let seq = u16_at(2);
            Message::Report {
                link: p[0],
                received,
                node_seq: (seq != 0xFFFF).then_some(seq),
            }
        }
        0x12 => {
            need(8)?;
            Message::State {
                subsystem: p[0],
                field: p[1],
                flags: p[2],
                value: u32_at(4) as i32,
            }
        }
        0x13 => {
            if !can::Records::well_formed(p) {
                return Err(FrameError::Length { kind });
            }
            Message::Can { records: p }
        }
        0x14 => Message::Packet {
            packet: radio::Packet::parse(p).ok_or(FrameError::Length { kind })?,
        },
        0x15 => Message::Levels {
            levels: radio::Levels::parse(p).ok_or(FrameError::Length { kind })?,
        },
        0x16 => {
            need(14)?;
            let axes = |at: usize| [0, 2, 4].map(|k| u16_at(at + k) as i16);
            Message::Motion {
                motion: Motion {
                    quality: Quality::from_u8(p[0]),
                    calibration: Calibration::from_u8(p[1]),
                    acceleration: axes(2),
                    rotation: axes(8),
                },
            }
        }
        0x17 => Message::Infrared {
            part: infrared::Part::parse(p).ok_or(FrameError::Length { kind })?,
        },
        0x18 => Message::Tag {
            tag: nfc::Tag::parse(p).ok_or(FrameError::Length { kind })?,
        },
        0x19 => Message::TagMemory {
            part: nfc::Memory::parse(p).ok_or(FrameError::Length { kind })?,
        },
        0x20 => {
            if p.len() < 3 {
                return Err(FrameError::Length { kind });
            }
            Message::Request {
                correlation: u16_at(0),
                command: p[2],
                args: &p[3..],
            }
        }
        0x21 => {
            need(3)?;
            Message::Ack {
                correlation: u16_at(0),
                status: p[2],
            }
        }
        0x30 => {
            if p.is_empty() {
                return Err(FrameError::Length { kind });
            }
            Message::Log {
                level: p[0],
                text: &p[1..],
            }
        }
        _ => Message::Unknown { kind, payload: p },
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// The payload exceeds [`MAX_PAYLOAD`].
    PayloadTooLong,
    /// The output buffer is smaller than the encoded frame.
    BufferTooSmall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Malformed COBS block.
    Cobs,
    /// More than [`MAX_ENCODED`] bytes before a delimiter.
    TooLong,
    /// Fewer bytes than a header and CRC.
    Short,
    Crc,
    /// A wire version this build does not speak.
    Version(u8),
    /// Payload length or field value invalid for a known type.
    Length {
        kind: u8,
    },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cobs => write!(f, "malformed COBS"),
            Self::TooLong => write!(f, "frame longer than {MAX_ENCODED} bytes"),
            Self::Short => write!(f, "frame shorter than header and CRC"),
            Self::Crc => write!(f, "CRC mismatch"),
            Self::Version(v) => write!(f, "unsupported wire version {v}"),
            Self::Length { kind } => write!(f, "invalid payload for type 0x{kind:02x}"),
        }
    }
}

/// Splits a byte stream into frames. Memory is fixed: one encoded frame.
/// After an error it resynchronises at the next 0x00.
pub struct Deframer {
    buf: [u8; MAX_ENCODED],
    len: usize,
    overflow: bool,
}

impl Default for Deframer {
    fn default() -> Self {
        Self::new()
    }
}

impl Deframer {
    pub const fn new() -> Self {
        Self {
            buf: [0; MAX_ENCODED],
            len: 0,
            overflow: false,
        }
    }

    /// Feed bytes in any chunking; `emit` receives each frame or error. A
    /// frame borrows a scratch buffer and is only valid inside the call.
    pub fn push(&mut self, bytes: &[u8], mut emit: impl FnMut(Result<Frame<'_>, FrameError>)) {
        for &b in bytes {
            if b != 0 {
                if self.len == MAX_ENCODED {
                    self.overflow = true;
                } else {
                    self.buf[self.len] = b;
                    self.len += 1;
                }
                continue;
            }
            let (len, overflow) = (self.len, self.overflow);
            self.len = 0;
            self.overflow = false;
            if overflow {
                emit(Err(FrameError::TooLong));
            } else if len > 0 {
                let mut body = [0u8; MAX_BODY];
                match cobs_decode(&self.buf[..len], &mut body) {
                    Ok(n) => emit(Frame::decode_body(&body[..n])),
                    Err(e) => emit(Err(e)),
                }
            }
            // Empty frames (repeated delimiters) are idle fill and ignored.
        }
    }

    /// Bytes held for an unfinished frame.
    pub fn pending(&self) -> usize {
        self.len
    }
}

/// Golden vectors shared with the host tests and docs/protocol.md.
/// Changing one is a wire change.
pub mod golden {
    use super::*;

    pub const HELLO: Frame<'static> = Frame {
        seq: 0,
        ticks: 0,
        message: Message::Hello {
            device: Device::Simulator,
            hw_rev: 3,
            firmware: [0, 1, 0],
            boot_id: 0x1234_5678,
            tick_hz: 1_000_000,
            capabilities: 0x0000_0003,
        },
    };
    pub const HELLO_WIRE: &[u8] = &[
        0x03, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x03, 0x7f, 0x03, 0x02, 0x01, 0x01, 0x08,
        0x78, 0x56, 0x34, 0x12, 0x40, 0x42, 0x0f, 0x02, 0x03, 0x01, 0x01, 0x03, 0x77, 0x44, 0x00,
    ];

    pub const SAMPLE: Frame<'static> = Frame {
        seq: 1,
        ticks: 100_000,
        message: Message::Sample {
            channel: 0,
            unit: Unit::Microvolt,
            quality: Quality::Valid,
            calibration: Calibration::Synthetic,
            value: 3_300_000,
        },
    };
    pub const SAMPLE_WIRE: &[u8] = &[
        0x04, 0x01, 0x10, 0x01, 0x04, 0xa0, 0x86, 0x01, 0x01, 0x02, 0x01, 0x05, 0x03, 0xa0, 0x5a,
        0x32, 0x03, 0xe2, 0x62, 0x00,
    ];

    pub const REPORT: Frame<'static> = Frame {
        seq: 2,
        ticks: 1_400_000,
        message: Message::Report {
            link: 0,
            received: false,
            node_seq: None,
        },
    };
    pub const REPORT_WIRE: &[u8] = &[
        0x04, 0x01, 0x11, 0x02, 0x04, 0xc0, 0x5c, 0x15, 0x01, 0x01, 0x05, 0xff, 0xff, 0x55, 0x23,
        0x00,
    ];

    pub const STATE: Frame<'static> = Frame {
        seq: 3,
        ticks: 1_500_000,
        message: Message::State {
            subsystem: subsystem::DC_SUPPLY,
            field: field::dc::VOLTAGE_SET,
            flags: state_flag::WRITABLE,
            value: 5_000_000,
        },
    };
    pub const STATE_WIRE: &[u8] = &[
        0x04, 0x01, 0x12, 0x03, 0x04, 0x60, 0xe3, 0x16, 0x04, 0x01, 0x02, 0x01, 0x04, 0x40, 0x4b,
        0x4c, 0x03, 0x19, 0xae, 0x00,
    ];

    /// 0x123 with two bytes, then a remote request for 29-bit 0x18DA10F1.
    pub const CAN: Frame<'static> = Frame {
        seq: 4,
        ticks: 1_600_000,
        message: Message::Can {
            records: &[
                0x23, 0x01, 0x00, 0x00, 0x02, 0xAB, 0x00, 0xF1, 0x10, 0xDA, 0xD8, 0x08,
            ],
        },
    };
    pub const CAN_WIRE: &[u8] = &[
        0x04, 0x01, 0x13, 0x04, 0x01, 0x03, 0x6a, 0x18, 0x03, 0x23, 0x01, 0x01, 0x03, 0x02, 0xab,
        0x08, 0xf1, 0x10, 0xda, 0xd8, 0x08, 0x6f, 0x02, 0x00,
    ];

    pub const ALL: [(Frame<'static>, &[u8]); 5] = [
        (HELLO, HELLO_WIRE),
        (SAMPLE, SAMPLE_WIRE),
        (REPORT, REPORT_WIRE),
        (STATE, STATE_WIRE),
        (CAN, CAN_WIRE),
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(f: &Frame) -> Vec<u8> {
        let mut out = [0u8; MAX_WIRE];
        let n = f.encode(&mut out).unwrap();
        out[..n].to_vec()
    }

    #[test]
    fn golden_vectors_without_allocation() {
        for (frame, bytes) in golden::ALL {
            let mut out = [0u8; MAX_WIRE];
            let n = frame.encode(&mut out).unwrap();
            assert_eq!(&out[..n], bytes);
            let mut d = Deframer::new();
            let mut seen = 0;
            d.push(bytes, |r| {
                assert_eq!(r, Ok(frame));
                seen += 1;
            });
            assert_eq!(seen, 1);
        }
    }

    #[test]
    fn crc_check_value() {
        assert_eq!(crc16(b"123456789"), 0x29B1);
    }

    #[test]
    fn cobs_reference_vectors_and_buffer_limits() {
        for (raw, cobs) in [
            (&[][..], &[0x01][..]),
            (&[0x00][..], &[0x01, 0x01][..]),
            (
                &[0x11, 0x22, 0x00, 0x33][..],
                &[0x03, 0x11, 0x22, 0x02, 0x33][..],
            ),
        ] {
            let mut out = [0u8; 8];
            let n = cobs_encode(raw, &mut out).unwrap();
            assert_eq!(&out[..n], cobs);
        }
        let mut tiny = [0u8; 3];
        assert_eq!(
            cobs_encode(&[1, 2, 3], &mut tiny),
            Err(EncodeError::BufferTooSmall)
        );
    }

    #[test]
    fn oversized_payload_is_refused() {
        let text = [b'x'; MAX_PAYLOAD];
        let f = Frame {
            seq: 0,
            ticks: 0,
            message: Message::Log {
                level: 0,
                text: &text,
            },
        };
        assert_eq!(
            f.encode(&mut [0u8; MAX_WIRE]),
            Err(EncodeError::PayloadTooLong)
        );
        let ok = Frame {
            message: Message::Log {
                level: 0,
                text: &text[..MAX_PAYLOAD - 1],
            },
            ..f
        };
        assert!(wire(&ok).len() <= MAX_WIRE);
    }

    #[test]
    fn request_borrows_arguments() {
        let f = Frame {
            seq: 9,
            ticks: 0,
            message: Message::Request {
                correlation: 7,
                command: command::PING,
                args: &[1, 2, 3],
            },
        };
        let bytes = wire(&f);
        let mut d = Deframer::new();
        d.push(&bytes, |r| assert_eq!(r, Ok(f)));
    }

    #[test]
    fn motion_survives_the_wire() {
        let motion = Motion {
            quality: Quality::Valid,
            calibration: Calibration::Uncalibrated,
            acceleration: [-4000, 3, 1000],
            rotation: [-25_013, 0, 25_012],
        };
        let f = Frame {
            seq: 7,
            ticks: 9,
            message: Message::Motion { motion },
        };
        let mut wire = [0u8; MAX_WIRE];
        let n = f.encode(&mut wire).unwrap();
        let mut d = Deframer::new();
        let mut seen = 0;
        d.push(&wire[..n], |r| {
            assert_eq!(r, Ok(f));
            seen += 1;
        });
        assert_eq!(seen, 1);
        // Another length is refused, not guessed.
        assert!(parse(0x16, &[0; 13]).is_err());
    }

    #[test]
    fn module_list_matches_the_address_map() {
        use module::{Place, ALL};
        let csv = include_str!("../../docs/addresses.csv");
        // The panel's own expander hangs on the RP2040, not on this bus.
        let rows: std::vec::Vec<(&str, u8, &str, bool)> = csv
            .lines()
            .skip(1)
            .filter(|l| !l.starts_with("panel,"))
            .map(|l| {
                let f: std::vec::Vec<&str> = l.split(',').collect();
                let a = u8::from_str_radix(f[1].trim_start_matches("0x"), 16).unwrap();
                (f[0], a, f[2], f[4] == "drawn")
            })
            .collect();
        assert_eq!(rows.len(), ALL.len());
        for (k, m) in ALL.iter().enumerate() {
            assert_eq!(usize::from(m.id), k + 1, "ids are positions, never reused");
            let place = match m.place {
                Place::Main => "main".into(),
                Place::Isolated => "isolated".into(),
                Place::Channel(c) => std::format!("channel {c}"),
            };
            let row = rows
                .iter()
                .find(|r| r.0 == place && r.1 == m.address)
                .unwrap_or_else(|| panic!("{} is not in the map", m.name));
            assert_eq!(row.3, m.drawn, "{}", m.name);
            let part = m.name.split(' ').next().unwrap();
            assert!(
                part == "Multimeter" || row.2.starts_with(part),
                "{}",
                m.name
            );
        }
        for v in [None, Some(0), Some(0x2260), Some(0xFFFF)] {
            assert_eq!(module::unpack(module::pack(4, v)), (4, v));
        }
    }
}
