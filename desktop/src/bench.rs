//! The bench checklist from docs/firmware.md, B1 to B42, as a guided list.
//!
//! The person decides every verdict. The app only shows evidence it has
//! counted itself, and only from links opened on a real serial port: a
//! simulated or recorded link is never evidence. When a verdict is set, the
//! evidence of that moment is kept with it, and both go into the report.
use crate::live::Live;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Verdict {
    #[default]
    Untested,
    Pass,
    Fail,
    Skipped,
}

impl Verdict {
    pub fn key(self) -> &'static str {
        match self {
            Self::Untested => "untested",
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Skipped => "skipped",
        }
    }

    fn from_key(k: &str) -> Option<Self> {
        [Self::Untested, Self::Pass, Self::Fail, Self::Skipped]
            .into_iter()
            .find(|v| v.key() == k)
    }
}

/// Which links can back a check with evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    /// Nothing the app can count: keys, dial, joystick, distances by hand.
    None,
    /// Links whose HELLO names the panel controller.
    Panel,
    /// Links whose HELLO names the radio and sensor controller.
    Sensor,
    /// Every hardware link.
    AnyController,
    /// The computer's own serial port checks.
    Ports,
}

pub struct Check {
    pub id: &'static str,
    pub title: &'static str,
    pub steps: &'static str,
    pub pass: &'static str,
    pub evidence: Evidence,
}

pub const CHECKS: [Check; 42] = [
    Check {
        id: "B1",
        title: "RP2040 enumerates on Linux",
        steps: "Plug the panel RP2040 into a USB port. Run lsusb, then add its /dev/ttyACM port in Sources.",
        pass: "lsusb shows 1209:0001. A keyboard, a mouse and /dev/ttyACM* appear. HELLO arrives, then a HEARTBEAT every 0.5 s.",
        evidence: Evidence::Panel,
    },
    Check {
        id: "B2",
        title: "Every panel key",
        steps: "Run evtest on the panel keyboard. Press each of the 11 contacts 50 times.",
        pass: "Each push gives exactly one press and one release, with no duplicates.",
        evidence: Evidence::None,
    },
    Check {
        id: "B3",
        title: "Expander unplugged while a key is held",
        steps: "Hold a key and unplug the key expander. Plug it back in and press keys again.",
        pass: "The key is released within 10 ms. A LOG line and DEGRADED appear. Keys work again without a reset.",
        evidence: Evidence::Panel,
    },
    Check {
        id: "B4",
        title: "EC11 detents",
        steps: "Turn the dial 100 detents one way, then 100 detents back.",
        pass: "100 wheel notches each way. If not, set EDGES_PER_DETENT to 2.",
        evidence: Evidence::None,
    },
    Check {
        id: "B5",
        title: "Joystick",
        steps: "Leave the joystick at rest, then push it fully in all four directions.",
        pass: "No drift at rest. Full deflection moves the pointer at full speed every way. Flip INVERT_Y if needed.",
        evidence: Evidence::None,
    },
    Check {
        id: "B6",
        title: "R76S UART6 loopback",
        steps: "Join CON7 pins 4 and 6. Write bytes to /dev/ttyS6 and read them back.",
        pass: "Every byte reads back unchanged.",
        evidence: Evidence::Ports,
    },
    Check {
        id: "B7",
        title: "ESP32 link",
        steps: "Connect the ESP32 to UART6 and open /dev/ttyS6 in Sources. Leave it 10 minutes, then repeat at 921 600 baud.",
        pass: "HELLO, a HEARTBEAT every 0.5 s, and zero CRC and framing errors over 10 minutes at both rates.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B8",
        title: "Sensor identity and calibration",
        steps: "Read the LOG lines. Compare channel 0 with a multimeter. Enter the shunt value in Settings and check the current with a meter in series.",
        pass: "INA226 and VL53L0X reported. Voltage within the INA226 bus accuracy before correction. Both errors recorded, and the one-point correction checked at a second voltage.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B9",
        title: "Reboot",
        steps: "Reset each controller in turn while its link is open.",
        pass: "Each reset starts a new epoch, and no key stays pressed.",
        evidence: Evidence::AnyController,
    },
    Check {
        id: "B10",
        title: "Distance",
        steps: "Matte target at 100, 300, 500 and 1000 mm, 20 readings each, with and without the enclosure mask.",
        pass: "Valid count and median error recorded at each distance.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B11",
        title: "TH06 identity and readings",
        steps: "Read the LOG line for the TH06 and note its device-type byte. Leave the deck 10 minutes in still air beside a reference.",
        pass: "TH06 found on channel 0. Temperature and humidity within the TH06 data sheet accuracy of the reference.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B12",
        title: "AD9833 waveforms",
        steps: "Flash the build with the generator feature. Scope the BNC with no load: 1 kHz sine, triangle and square, then a phase step against a second channel.",
        pass: "Each waveform at the set frequency, and the phase step visible. Oscillator and measured levels recorded.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B13",
        title: "TPS55289 registers, output locked",
        steps: "Only after the MVZ-PSU-A1 design checks. Flash the build with dc-supply, set a voltage and a limit, then try to switch the output on.",
        pass: "Converter found and output confirmed off. Setpoints accepted, OUTPUT on refused as unsafe, terminals at 0 V.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B14",
        title: "DC supply output meter",
        steps: "Before the R010 module is joined to the converter: pass current from an external current-limited source through it into a load, and read both values in DC supply.",
        pass: "INA226 found at 0x41 on channel 1. Both readings agree with a trusted meter; errors and shunt resistance recorded.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B15",
        title: "RS232 port",
        steps: "Join TXD and RXD at the RS232 connector. In Terminal choose RS232 and send text at 9600 and at 115200 baud, with each parity.",
        pass: "Every text comes back unchanged, once. A scope shows the line at rest while the port is closed.",
        evidence: Evidence::Panel,
    },
    Check {
        id: "B16",
        title: "RS485 port",
        steps: "Connect a USB RS485 adapter to the RS485 connector. Exchange text both ways at 9600 and 115200 baud, then query a Modbus device.",
        pass: "Nothing is lost in either direction. The direction signal goes low within 0.2 ms of the last stop bit, and stays low with the port closed.",
        evidence: Evidence::Panel,
    },
    Check {
        id: "B17",
        title: "CAN listener",
        steps: "Join two USB CAN adapters to each other and to the CAN connector, with 120 Ω at both ends. Send counted frames at 125, 500 and 1000 kbit/s and use Find the bit rate each time.",
        pass: "Every bit rate found. No frame lost at 500 frames a second. A scope on the transmitter input of the transceiver shows no edge, and the adapters report no error.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B18",
        title: "Battery and shutdown",
        steps: "With a bench supply of 7.4 V and a current limit of 2 A in place of the pack, and nothing on the DC output, start the app on the deck. Compare the battery voltage with a multimeter. Lower the supply to 6.55 V and wait for the countdown; then connect the charger, remove it, and let the countdown end.",
        pass: "Voltage within 1 %, and the current has the right sign. The charger ends the countdown within 3 s. At zero Linux shuts down and closes its logs, and MVZ-PWR switches off about 10 s after Linux has stopped. A restart does not switch anything off.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B19",
        title: "Multimeter",
        steps: "With MVZ-DMM connected and its terminals free, open the Multimeter and go through every function. Then resistance: leads shorted, and 100 Ω, 10 kΩ and 1 MΩ of 0.1 %. Continuity with 20 Ω and 40 Ω. Last, 12 V from a supply limited to 0.05 A in resistance mode, then in DC voltage.",
        pass: "LOG reports MVZ-DMM found. Open leads read about 1.5 V with a note. Resistance within 1 % before calibration, 3 % at 1 MΩ. Contact at 20 Ω and not at 40 Ω, within 0.1 s. With 12 V the relay does not close and the app says why; DC voltage reads it within 2 %.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B20",
        title: "Radio reception",
        steps: "Fit an antenna on every module. In Radio, open LoRa, CC1101 and nRF24 in turn. Send counted packets from a second module of each kind, 1 m away: LoRa SF7 at 868.1 MHz, 2-GFSK 38.4 kBaud with sync word D391 in the band of the CC1101 module, and 32 bytes to address MVDZ1 at 2476 MHz. Then use Scan while the sender repeats. A second SDR watches all three frequencies during the whole check.",
        pass: "Every radio is ready within 5 s of start. At least 99 of 100 packets arrive with the right bytes, and Scan shows the peak within one step of the sender. Pulling a module's plug shows NOT FOUND within 6 s and the other two go on. The SDR sees nothing from the deck, and TXEN stays at 0 V.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B21",
        title: "Radio sending",
        steps: "Firmware built with radio-transmit. Every radio has its antenna and a second receiver of its kind stands 1 m away. In Radio, open Transmit, leave the power at 1 % and send ten messages with each radio. Repeat at the strongest power that shows no warning. Then set LoRa to 915 MHz, with a cable and a 30 dB attenuator to the SDR instead of its antenna. Then stop the program while a transmitter is on. An SDR watches throughout.",
        pass: "Nothing is sent before the second press, nor at 915 MHz before that is allowed. The other receiver gets every message with the right bytes. The SDR sees each radio only on its own frequency and only while it sends, and stronger at the higher power. After the program stops, the transmitter is off within 1.5 s.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B22",
        title: "RF generator on cable",
        steps: "Cables only, no antenna anywhere. With the board unpowered, measure PDR to 3V3. Then power it with the output off and measure CE and PDR. Join AOUT+ to the SDR through 30 dB and 20 dB, with 50 Ω on AOUT−. Firmware built with rf-output-unlocked. In RF bench state the cable and both attenuators, and switch on 100, 433.92, 868.3 and 1500 MHz, each with all four levels. Then stop the program with the output on. Last, with the output on, take the 5 V away from the board.",
        pass: "CE and PDR stay below 0.4 V at rest and while the ESP32 restarts. Every frequency locks, and the SDR sees it within 0.01 % and stronger at each higher level. Nothing is seen before the output is switched on or while a new frequency is set. After the program stops, the signal is gone within 1.5 s. Without 5 V, LOG says within 1 s that the ADF4351 does not lock, and the output is off.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B23",
        title: "Tone on the deck's speaker",
        steps: "Panel firmware built with speaker, MVZ-DMM connected, the volume of any other sound off. First measure the amplifier's supply current with the tone off. In Multimeter choose Continuity and touch the probes together 20 times, then hold them for 10 s. Record probe voltage and speaker with a scope. Turn the encoder and press keys during the tone. Last, stop the program while it sounds.",
        pass: "The tone follows every touch within 100 ms and is clean, without clicks or gaps. At the end of the fade BCLK stops. No key press or detent is lost. After the program stops, the tone ends within 1.2 s.",
        evidence: Evidence::Panel,
    },
    Check {
        id: "B24",
        title: "GPS under open sky",
        steps: "Antenna fitted, sky side up, outdoors. In GPS press Start and wait up to 5 min. Compare the position with a map and the time with a radio clock. Walk 200 m around a block, then save the track and open it in a map program. Take the antenna off for 1 min and put it back. Then switch on the RF generator on cable, the DC supply under load and the radios, one after another, and watch the signals.",
        pass: "Sentences are readable at 9600 baud and none fails its checksum. The position is within 10 m and the time within 1 s. The track follows the street. Without the antenna no position is shown. No other part of the deck lowers the signals by more than 3 dB.",
        evidence: Evidence::Panel,
    },
    Check {
        id: "B25",
        title: "Motion sensor and tilt",
        steps: "Before the MPU is connected, read the marking on its chip and write it down. Open Modules, then Tilt. Lay the deck on a surface checked with a good spirit level and press Set level. Turn it by half a turn on the same spot. Lift the right side, then the far edge; use Turn the picture 90° if the bubble goes the wrong way. Then stand it on the edge of a set square at 30°, 45° and 90°. Last, start Turned at 0, turn the deck once around on the table and leave it for 1 min.",
        pass: "LOG names the part: WHO_AM_I 0x68 for an MPU6050, 0x70 for an MPU6500. After half a turn the tilt is below 0.5°. The bubble goes to the side that is lifted. The angles are within 1°. Force is 0.95 to 1.05 g at rest in every position. One turn reads 360° ± 10°, and in 1 min at rest it moves by less than 5°.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B26",
        title: "FM transmitter in its box",
        steps: "Firmware built with fm-transmit. Module and antenna inside the closed shielded box, an FM radio inside with it and a second one outside. Before the first start look at 76 to 108 MHz with the SDR: nothing new may be there. In FM transmitter choose 91.0 MHz and 1 %, play a song and confirm. Go up to 100 % step by step and listen outside each time. Speak into the microphone. Change the frequency while it transmits. Then pull the USB cable of the deck's link, and last let a song end by itself.",
        pass: "LOG reports the Si4713. Nothing is sent before the confirmation. The radio inside plays song and voice cleanly and at the right frequency. Outside the box nothing is heard at any power; if something is, use only the power below. Without the link and at the end of the song the transmitter is off within 2 s. The deck's GPS, sensors and touch keep working while it transmits.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B27",
        title: "Clock without a network",
        steps: "Fit the clock's battery first; with a CR2032 the module's charging resistor must be off. Deck on the network: open Clock and wait 2 min. Then take the network away, switch the deck off, disconnect its battery and charger, wait 10 min and start it again. Compare with a radio clock. Leave it for two weeks and compare again. Last, take the clock's battery out for 1 min with the deck off, and start.",
        pass: "With the network the clock is set by itself and agrees. After the start without a network the deck shows the right time within 2 s, and journalctl -u mv-deck-clock says it was set. After two weeks it is within 5 s. Without its battery the clock is shown as TIME LOST and the deck does not take its time.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B28",
        title: "The deck's speaker and microphone",
        steps: "Panel firmware built with speaker, after check B23. aplay -l and arecord -l name the panel controller. Choose it as output and input in the sound settings. Play music for 10 min in FM radio while turning the encoder, pressing keys and sending text over RS232. Measure the amplifier's supply current at the loudest passage. Record your voice from 0.5 m with arecord -f S16_LE -r 48000 -c 1 and listen to it. Then play and record at once, and pull and replug the USB cable while music plays.",
        pass: "Music has no gap, click or change of pitch, and keys and serial ports lose nothing meanwhile. The peak at the speaker stays below a tenth of the amplifier's range. The voice is clear and not overdriven, and silence is below 1 % of full scale. Both directions work together. After replugging, sound works again without a restart. With nothing playing or recording the clocks stand still.",
        evidence: Evidence::Panel,
    },
    Check {
        id: "B29",
        title: "Infrared remote control",
        steps: "First measure the current through the infrared LED while a key repeats, and look at GP29 with a scope: off at rest, also during a reset. Open Remote control, make a remote and learn five keys from a TV remote at 10 cm, then one of an air conditioner. Send each to the device from 1, 3 and 5 m. Compare a learned signal with the remote's own on a scope. Let the lamp of the workshop shine on the receiver while learning. Then pull the USB cable while a key repeats.",
        pass: "The LED is dark at rest and never on for longer than 30 ms, with at most 0.1 A. All keys are learned at the first or second press, and known kinds are named. The device obeys from 3 m. Lengths differ by less than 10 % from the remote's own. Light alone is never taken for a key. After the cable is pulled the LED is dark within a second.",
        evidence: Evidence::Panel,
    },
    Check {
        id: "B30",
        title: "Tag readers",
        steps: "Set the two switches of the PN532 to I2C first. Measure its current with reading off and on. In Tags press Start reading. Lay on: an NTAG with a link written by a phone, an empty one, an access card, a phone with NFC on, and a 125 kHz fob whose number is printed on it. Take each away and lay it on again ten times, also moving. Watch the readings of the other sensors meanwhile. Then take the PN532's cable off and put it back, and last pull the USB cable while it reads.",
        pass: "LOG reports the PN532. Every tag is named within a second, and its number is always the same; only the phone's may change. The link is exactly what the phone wrote. The number of the fob agrees with the printed one. The current is noted for both states and is lower with reading off. The other sensors miss no reading. The module is found again within 10 s, and without the link the field is off within 2 s.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B31",
        title: "Infrared thermometer",
        steps: "Fit the MLX90614 and the distance sensor side by side with the Y cable at J139. Let the deck stand for 15 min. In Thermometer look at: a matt wall, water with ice in a dark mug while you stir, and hot water in the same mug with a contact thermometer in it, each from 5 cm and at 0.95. Then look at a resistor of 10 mm that takes 1 W, from 1 cm and from 10 cm, and at a shiny metal pot of hot water with and without matt tape. Watch the distance readings meanwhile.",
        pass: "LOG reports the MLX90614 without a warning. Ice water reads 0 °C and hot water agrees with the contact thermometer, both within 2 °C. The wall agrees with the room within 2 °C. The resistor is found from 1 cm and reads much too low from 10 cm, as the size of the spot says. The pot reads right only on the tape. Neither the distance nor the thermometer misses readings.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B32",
        title: "Limits for the battery",
        steps: "On the deck with MVZ-PWR and a charged pack, after B14 and the battery test. Open Battery and compare voltage and current with a meter. Note the current at rest and with all processor cores busy (stress-ng --cpu 8), above 7.7 V and again below 7.5 V. Discharge to 7.4 V and keep the cores busy for 5 min. Then set the DC supply to 5 V and 1 A on a load of 5 ohm, and raise it to 9 V. Last, load the deck until the battery gives more than 2.3 A with the output on.",
        pass: "Voltage and current agree with the meter within 2 %. Below 7.5 V the processor's top speed falls within 5 s and the current stays below 2.23 A; above 7.7 V it is back within 2 min. 9 V at 1 A is refused with the reason. With more than 2.23 A the DC output goes off by itself within 2 s and the deck stays on. The estimated time covers the time that a discharge really takes.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B33",
        title: "Current against voltage",
        steps: "On the deck with MVZ-PSU, after B6 and B20 and with the output unlocked. In I–V curve measure a resistor of 100 ohm and 1 W from 1 to 8 V at 100 mA, and compare with an ohmmeter. Then a red LED with 100 ohm in series from 1 to 5 V at 20 mA, right and wrong way round. Then a 12 V lamp at 300 mA. Then nothing, and last a wire across the output at 50 mA. During one sweep leave the screen, and during another pull the USB cable of the ESP32. Watch the output with an oscilloscope. For each current limit also note what the oscilloscope shows across a 1 ohm resistor when the wire is connected.",
        pass: "The resistor agrees within 2 %. The LED begins near 1.8 V, and takes nothing the wrong way round. The sweep ends at the limit and never passes it by more than a short peak, which you note. The wire is named as a short circuit. The output is off within 1 s after every end, and the settings from before are back.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B34",
        title: "Link test",
        steps: "On the deck with one radio and its antenna, after B21. Let a second device send “node 1”, “node 2” and so on once a second, with the same frequency and modulation. In Link test count 100 packets from 5 m away. Switch the sender off for 10 s without restarting its count, then restart it. Start the GPS outside, walk away until packets are lost, and come back. Save the CSV. Repeat for the other radios you have.",
        pass: "At 5 m fewer than 2 % are lost. The count on the sender minus the lost ones equals Arrived. The pause appears as lost packets, and the restart does not. On the map the signal gets weaker with the distance, and the way agrees with the real one.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B35",
        title: "Wi-Fi networks",
        steps: "On the deck with the M.2 module and its antennas, with FriendlyELEC's image. Open Wi-Fi and wait for the list. Compare it with a phone's list in the same place, and the channel of your own router with its settings page. Follow your own network and walk to another room and back. Switch Wi-Fi off in Linux, then on. Watch a ping to the router for 2 min with this screen open and 2 min with it closed.",
        pass: "Your own network is listed with the right channel and marked IN USE. The signal falls with the distance and rises again. Switched off, the screen says so, and it recovers by itself. Note how many pings are lost or slow while it searches.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B36",
        title: "Charging",
        steps: "Only after the battery test, with its sensor on J2 and somebody beside the deck. Discharge to about 7.4 V. Open Battery and plug in, one after the other: a USB PD charger with 15 V, one with 9 V and a plain 5 V one. Compare the current with a meter in the battery's red wire. With the 15 V charger, put the sensor into a bag of ice water for 5 min, then back; unplug the sensor, then plug it in again. Last, charge until it is full.",
        pass: "Each charger is recognised within 5 s, and the current agrees within 3 %. With 5 V the screen says that the charger is too weak or at its limit. In ice water and without the sensor charging stops and the screen says why; it goes on by itself afterwards. At the end it says FULL at 8.35 to 8.45 V, and the estimated time covered the real one. The pack stays below 45 °C.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B37",
        title: "New programs without a cable",
        steps: "Everything switched off and the battery above half. Note both versions in Modules, Programs. Install a newer program on the ESP32 and time it, then the older one again. Start once more and pull the power at about half. Then install the test program that stops at its start, and one that nobody confirms, with the application closed after the restart. Last, install the panel's program, and once more with BOOT held while plugging in.",
        pass: "Each good program runs and is kept, and its version is shown. Sending takes less than a minute. After the power cut, the stopped program and the unconfirmed one, the old version runs again within 2 min, without a cable. The screen and the computer stay on all the time. The panel comes back within 30 s and every key works. No output switches on at any restart.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B38",
        title: "Screen brightness and rest",
        steps: "On the deck with its screen. Write down the screen's maker and model. Open Screen and read whether it says SCREEN'S LIGHT or PICTURE ONLY; run ddcutil detect and keep what it prints. Measure the screen's supply current at 100, 50 and 10 %, then with the screen switched off by Switch the screen off now, once with its USB cable connected and once without. Wake it with the pad, then with a touch, ten times each. Switch it off once more and stop the program. Last, let it go off while the DC output is on.",
        pass: "The brightness follows within a second. Off takes the screen's current below 20 mA, also through its USB cable. It wakes within 5 s at the same size and place, and the touch or key that wakes it presses nothing. Without the program it comes on again within 5 s. While an output is on it does not go off by itself. The measured currents are written into hardware/loads.csv.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B39",
        title: "Vibration motor",
        steps: "Before connecting the motor, measure its resistance: a 1020 coin with a turning weight has about 20 to 60 ohm. On the DRV2605L module check that EN is tied to its supply. Glue the motor to the case. In Screen choose Light, Medium and Strong and press buttons on the screen and on the panel. Measure the module's supply current at rest and while it buzzes. Trip a protection of the DC supply. Then open Tilt, and last type quickly for a minute.",
        pass: "LOG names the DRV2605L. The three strengths can be told apart, and a click is felt within 0.1 s. At rest the current is below 0.1 mA, and while it buzzes below 150 mA. A tripped protection gives two buzzes once. In Tilt it is still. After fast typing it does not go on shaking. If the clicks feel blurred, try LIBRARY 3 to 5 in drv2605l.rs and note the best.",
        evidence: Evidence::Sensor,
    },
    Check {
        id: "B40",
        title: "Camera",
        steps: "First with any USB webcam in a free port of the deck. Open Camera and wait for the picture. Time how long it takes, hold still, enlarge a solder joint, turn the picture and take a photo; open it in Files. Leave the page and watch the webcam's own light. Pull the plug while the picture is on and put it back. Read the processor's load in Diagnostics with the page open. Do the same with the ESP32-S3-CAM once B42 has passed, with the RTL-SDR receiving at the same time.",
        pass: "The picture comes within 6 s and is less than half a second late. The photo looks as the picture did. The webcam's light goes off when the page is left. After the plug is back the picture returns by itself within 10 s. The load rises by less than 30 % of one core, and the receiver loses nothing.",
        evidence: Evidence::None,
    },
    Check {
        id: "B41",
        title: "Running lights",
        steps: "Solder a thin wire to the point GP17 on the back of the RP2040-Zero before it goes into its place, and lead it to J154. With no strip connected measure J155 pin 3: 0 V at rest, 5 V after choosing Steady in Lights. Connect the strip in the order GND, data, 5 V, entering at the top left corner. Try every effect and every colour. Measure the strip's current with White, Steady and 100 %. Close the application. Then open Spectrum with the RTL-SDR and compare its noise with the lights running and dark. Trip a protection of the DC supply.",
        pass: "The lights run clockwise from the top left corner, and the colours are the ones named. The current stays below 0.4 A and the strip is only warm. They are dark within 4 s after the application ends and at every start. While the receiver runs they are dark by themselves. A tripped protection makes them blink red.",
        evidence: Evidence::Panel,
    },
    Check {
        id: "B42",
        title: "The deck's own camera",
        steps: "Put the program on the board through the socket that Windows shows as a serial port, then connect the other socket. Read the camera's name in the Camera page: it ends with the image sensor's name. If it ends with no sensor, read the serial port at 115200 baud and look at the pins in main.rs. Aim at a solder joint and turn the lens until it is sharp. Measure the supply current with the page open and closed. Leave the page for ten seconds and come back. Read the frames per second that ffmpeg reports for 640 by 480, 1024 by 768 and 1600 by 1200.",
        pass: "The picture comes within 6 s, in true colours and without torn lines, and comes back after the page was left. The current falls within 5 s after the page is closed. At least 8 pictures a second at 640 by 480. Note the sensor, the current and the three rates.",
        evidence: Evidence::None,
    },
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub verdict: Verdict,
    /// Unix seconds when the verdict was set.
    pub at: u64,
    /// Evidence lines shown when the verdict was set.
    pub evidence: Vec<String>,
}

pub struct Bench {
    pub entries: Vec<Entry>,
    pub selected: usize,
    /// Where the checklist is kept between runs; `None` keeps it in memory.
    state_file: Option<PathBuf>,
    /// The last report written, or why it failed.
    pub saved: Option<Result<PathBuf, String>>,
}

impl Default for Bench {
    fn default() -> Self {
        Self::in_memory()
    }
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `YYYY-MM-DD HH:MM:SS UTC` without a date library.
pub fn utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

fn clean(s: &str) -> String {
    s.replace(['\n', '\r', '|'], " ")
}

impl Bench {
    pub fn in_memory() -> Self {
        Self {
            entries: vec![Entry::default(); CHECKS.len()],
            selected: 0,
            state_file: None,
            saved: None,
        }
    }

    /// The checklist kept beside the settings file.
    pub fn open(file: PathBuf) -> Self {
        let mut b = Self::in_memory();
        if let Ok(text) = std::fs::read_to_string(&file) {
            b.parse(&text);
        }
        b.state_file = Some(file);
        b
    }

    pub fn default_file() -> Option<PathBuf> {
        crate::settings::config_root().map(|r| r.join("mv-deck").join("bench.conf"))
    }

    fn parse(&mut self, text: &str) {
        for line in text.lines() {
            let Some((id, rest)) = line.split_once('=') else {
                continue;
            };
            let Some(i) = CHECKS.iter().position(|c| c.id == id.trim()) else {
                continue;
            };
            let mut parts = rest.split('|');
            let Some(verdict) = parts.next().and_then(Verdict::from_key) else {
                continue;
            };
            let at = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let evidence = parts.map(str::to_owned).filter(|s| !s.is_empty());
            self.entries[i] = Entry {
                verdict,
                at,
                evidence: evidence.collect(),
            };
        }
    }

    pub fn serialize(&self) -> String {
        let mut s =
            String::from("# MV-DECK ZERO bench checklist: id=verdict|unix time|evidence|...\n");
        for (c, e) in CHECKS.iter().zip(&self.entries) {
            if e.verdict == Verdict::Untested {
                continue;
            }
            let _ = write!(s, "{}={}|{}", c.id, e.verdict.key(), e.at);
            for line in &e.evidence {
                let _ = write!(s, "|{}", clean(line));
            }
            s.push('\n');
        }
        s
    }

    fn store(&self) -> Result<(), String> {
        let Some(f) = &self.state_file else {
            return Ok(());
        };
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(f, self.serialize()).map_err(|e| e.to_string())
    }

    pub fn select(&mut self, delta: i32) {
        self.selected = (self.selected as i32 + delta).clamp(0, CHECKS.len() as i32 - 1) as usize;
    }

    /// Set the selected check's verdict with the evidence shown right now.
    pub fn mark(
        &mut self,
        verdict: Verdict,
        evidence: Vec<String>,
        now: u64,
    ) -> Result<(), String> {
        self.entries[self.selected] = if verdict == Verdict::Untested {
            Entry::default()
        } else {
            Entry {
                verdict,
                at: now,
                evidence: evidence.iter().map(|l| clean(l)).collect(),
            }
        };
        self.store()
    }

    pub fn count(&self, v: Verdict) -> usize {
        self.entries.iter().filter(|e| e.verdict == v).count()
    }

    /// A Markdown report: the checklist, then the computer checks.
    pub fn report(&self, host: &str, now: u64) -> String {
        let mut s = format!(
            "# MV-DECK ZERO bench report\n\nWritten {} by mv-deck-desktop {} ({}).\n\n",
            utc(now),
            env!("CARGO_PKG_VERSION"),
            std::env::consts::ARCH
        );
        let _ = writeln!(
            s,
            "{} pass · {} fail · {} skipped · {} untested\n",
            self.count(Verdict::Pass),
            self.count(Verdict::Fail),
            self.count(Verdict::Skipped),
            self.count(Verdict::Untested)
        );
        s.push_str("Verdicts were set by the person at the bench. Evidence lines are what the app counted on real serial links at that moment; simulated and recorded links are never evidence.\n\n");
        for (c, e) in CHECKS.iter().zip(&self.entries) {
            let _ = writeln!(
                s,
                "## {} · {} · {}\n",
                c.id,
                c.title,
                e.verdict.key().to_uppercase()
            );
            let _ = writeln!(s, "Pass when: {}\n", c.pass);
            if e.verdict != Verdict::Untested {
                let _ = writeln!(s, "Set {}.\n", utc(e.at));
            }
            for line in &e.evidence {
                let _ = writeln!(s, "- {line}");
            }
            if !e.evidence.is_empty() {
                s.push('\n');
            }
        }
        s.push_str("## This computer\n\n```\n");
        s.push_str(host);
        if !host.ends_with('\n') {
            s.push('\n');
        }
        s.push_str("```\n");
        s
    }

    /// Write the report into `dir` and remember where it went.
    pub fn save_report(&mut self, dir: &Path, host: &str, now: u64) {
        let path = dir.join(format!("bench-{now}.md"));
        let result = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&path, self.report(host, now)))
            .map(|()| path)
            .map_err(|e| format!("cannot write the report in {}: {e}", dir.display()));
        self.saved = Some(result);
    }
}

fn uptime(us: u64) -> String {
    let s = us / 1_000_000;
    format!("{}:{:02}", s / 60, s % 60)
}

/// One line per hardware link of the kind this check needs.
pub fn link_lines(check: &Check, links: &[&Live]) -> (Vec<String>, usize) {
    use mv_deck::protocol::Device;
    let mut lines = Vec::new();
    let mut ignored = 0;
    for l in links {
        if !l.source.is_hardware() {
            if l.running() {
                ignored += 1;
            }
            continue;
        }
        let device = l.session.epoch().map(|e| e.device);
        let wanted = match check.evidence {
            Evidence::Panel => device == Some(Device::Panel),
            Evidence::Sensor => device == Some(Device::RadioSensor),
            Evidence::AnyController => true,
            Evidence::None | Evidence::Ports => false,
        };
        if !wanted {
            continue;
        }
        let st = &l.session.stats;
        let state = match l.state() {
            None => "stopped",
            Some(mv_deck::link::LinkState::Waiting) => "waiting",
            Some(mv_deck::link::LinkState::Live) => "live",
            Some(mv_deck::link::LinkState::Stale) => "stale",
        };
        let who = l.session.epoch().map_or_else(
            || "no HELLO yet".to_owned(),
            |e| {
                format!(
                    "{} fw {}.{}.{} boot {:08x}",
                    e.device.name(),
                    e.firmware[0],
                    e.firmware[1],
                    e.firmware[2],
                    e.boot_id
                )
            },
        );
        let open = l.started_us.map_or(0, |s| l.now_us().saturating_sub(s));
        lines.push(format!(
            "{} · {who} · {state} for {} · {} frames · CRC {} · framing {} · lost {} · epochs {}",
            l.source.label(),
            uptime(open),
            st.frames,
            st.crc_errors,
            st.framing_errors,
            st.lost_frames,
            st.epochs
        ));
    }
    (lines, ignored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_utc() {
        assert_eq!(utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00:00 UTC");
        assert_eq!(utc(1_798_243_199), "2026-12-25 23:59:59 UTC");
    }

    #[test]
    fn checks_follow_the_firmware_doc() {
        let doc = include_str!("../../docs/firmware.md");
        for (i, c) in CHECKS.iter().enumerate() {
            assert_eq!(c.id, format!("B{}", i + 1));
            assert!(
                doc.contains(&format!("| {} | {} |", c.id, c.title)),
                "{} differs from docs/firmware.md",
                c.id
            );
        }
    }

    #[test]
    fn verdicts_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("mv-bench-{}", std::process::id()));
        let file = dir.join("bench.conf");
        let _ = std::fs::remove_dir_all(&dir);
        let mut b = Bench::open(file.clone());
        b.select(6);
        b.mark(
            Verdict::Pass,
            vec!["/dev/ttyS6 · CRC 0 | odd".into()],
            1_798_000_000,
        )
        .unwrap();
        b.select(-5);
        b.mark(Verdict::Fail, vec![], 1_798_000_100).unwrap();
        let again = Bench::open(file.clone());
        assert_eq!(again.entries, b.entries);
        assert_eq!(again.entries[6].evidence, ["/dev/ttyS6 · CRC 0   odd"]);
        assert_eq!(again.entries[6].verdict, Verdict::Pass);
        assert_eq!(again.entries[1].verdict, Verdict::Fail);
        assert_eq!(again.count(Verdict::Untested), 40);
        // Back to untested drops the line.
        let mut b = again;
        b.selected = 1;
        b.mark(Verdict::Untested, vec!["ignored".into()], 1)
            .unwrap();
        assert_eq!(Bench::open(file).count(Verdict::Untested), 41);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn report_lists_every_check_and_the_computer() {
        let mut b = Bench::in_memory();
        b.selected = 9;
        b.mark(
            Verdict::Skipped,
            vec!["no target yet".into()],
            1_798_243_199,
        )
        .unwrap();
        let r = b.report("OK    system     test host\n", 1_798_243_199);
        for c in &CHECKS {
            assert!(r.contains(&format!("## {} · {}", c.id, c.title)));
        }
        assert!(r.contains("0 pass · 0 fail · 1 skipped · 41 untested"));
        assert!(r.contains("## B10 · Distance · SKIPPED"));
        assert!(r.contains("- no target yet"));
        assert!(r.contains("OK    system     test host"));
        assert!(r.contains("Written 2026-12-25 23:59:59 UTC"));

        let dir = std::env::temp_dir().join(format!("mv-bench-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        b.save_report(&dir, "host", 7);
        let path = b.saved.clone().unwrap().unwrap();
        assert_eq!(path, dir.join("bench-7.md"));
        assert!(std::fs::read_to_string(&path).unwrap().contains("## B1 · "));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn simulated_links_are_never_evidence() {
        let mut sim = Live::default();
        sim.start();
        std::thread::sleep(std::time::Duration::from_millis(300));
        sim.poll();
        let (lines, ignored) = link_lines(&CHECKS[0], &[&sim]);
        assert!(lines.is_empty());
        assert_eq!(ignored, 1);
        let (lines, _) = link_lines(&CHECKS[8], &[&sim]);
        assert!(lines.is_empty());
        sim.stop();
    }
}
