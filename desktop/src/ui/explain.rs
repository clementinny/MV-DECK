//! What every control does and what happens when it is pressed.
//!
//! While the explanations are open each control carries an "i", and a touch
//! explains it instead of pressing it. The controls are found in the
//! accessibility tree, where each has its name and place already, so none can
//! be forgotten here; a test asks for a text for every one of them.

use super::widgets::{self, chip, eyebrow, Tone};
use crate::i18n::{t as tr, td};
use crate::model::{Action as Act, View};
use crate::theme::*;
use egui::accesskit::Action;
use egui::{
    pos2, vec2, Align2, Color32, Context, FullOutput, Key, Modifiers, Rect, Sense, Stroke,
    StrokeKind, Ui, UiBuilder,
};
use View::{
    Battery, Bench, Bluetooth, CalBook, Camera, Can, Clock, Compare, Curve, Dashboard, Diagnostics,
    Files, Fm, Generator, Gps, Home, Jobs, Lights, LinkTest, Live, Lock, Meter, Modules, OnAir,
    Radio, Remote, Replay, Rf, Screen, Sensors, Settings, Sources, Spectrum, Supply, Surface, Tags,
    Terminal, Tilt, Timeline, Update, Wifi,
};

/// What pressing a control does beyond the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Only what is shown, kept or written on this computer.
    Here,
    /// Changes a setting of a connected board.
    Board,
    /// Can make something happen outside: a voltage, a signal, a restart.
    Real,
    /// Ends such a thing. It keeps working while the explanations are open.
    Off,
}

pub struct Entry {
    /// Where it applies; empty for everywhere.
    pub views: &'static [View],
    /// The control's name in English. `{}` stands for anything.
    pub name: &'static str,
    pub effect: Effect,
    pub text: &'static str,
}

const fn e(
    views: &'static [View],
    name: &'static str,
    effect: Effect,
    text: &'static str,
) -> Entry {
    Entry {
        views,
        name,
        effect,
        text,
    }
}

use Effect::{Board, Here, Off, Real};

const KEY_TEXT: &str = "Types this into the number. Nothing changes until you press Take it.";
const EXPORT_TEXT: &str =
    "Writes what is listed into a CSV file in the captures folder, for a spreadsheet. The list stays as it is.";
const CLEAR_TEXT: &str =
    "Empties the list on the screen and its counters. Files already saved stay.";
const DC_STEP_TEXT: &str = "Moves the new value by this much; hold it to keep moving. Nothing is sent yet: the supply changes only when you press Apply on the same row.";
const EDGE_TEXT: &str = "Moves the start or the end of the sweep by this many MHz; hold it to keep moving. Nothing is emitted by this.";
const SIM_PART_TEXT: &str = "Chooses which imaginary part the simulator measures, so the component tester can be tried without a board. It has no effect on real measurements.";
const LEVEL_STEP_TEXT: &str = "Moves the value your reference shows by this much; hold it to keep moving. The correction changes only when you save the point.";

/// The first entry that fits wins.
pub const ENTRIES: &[Entry] = &[
    // The bar at the top.
    e(&[], "Home", Here, "Goes back to the list of applications. What you started, such as a link or a recording, keeps running; the RF generator is the exception and switches off."),
    e(&[Settings], "Graphite", Here, "The quiet look: grey, with colour only where it means something."),
    e(&[Settings], "Neon", Here, "The bright look: night blue with cyan, magenta and yellow, like the deck itself. Red still means alarm and yellow attention."),
    e(&[Settings], "Settings", Here, "You are in the settings now."),
    e(&[], "Settings", Here, "Opens the settings: calibration, language, animations, connection speed, captures folder and start-up."),
    e(&[], "Full screen", Here, "Fills the whole screen with this program. F11 does the same."),
    e(&[], "Windowed", Here, "Puts the program back in a window. F11 does the same."),
    e(&[], "Quit", Here, "Closes the program. Links end too, and boards that no longer hear the deck switch the DC supply and the RF generator off within a second."),
    e(&[], "Dismiss", Here, "Hides this message. What caused it is not changed."),
    e(&[Dashboard, Replay, Compare], "Dashboard", Here, "Shows the summary of the open recording: how many reports were lost, when, and the lowest supply voltage."),
    e(&[Dashboard, Replay, Compare], "Replay", Here, "Shows the open recording report by report, so you can see what happened just before a loss."),
    e(&[Dashboard, Replay, Compare], "Compare", Here, "Puts two recordings side by side, for example before and after a repair."),
    e(&[], "Start simulator", Here, "Starts an imaginary controller, so you can try everything without any board. Its values are always marked SIMULATED."),
    e(&[], "Sources…", Here, "Opens Sources, where you connect a real board, start the simulator or play a recording."),
    // Launcher. Its tiles are explained by the application they open.
    e(&[Home], "Open {}", Here, "Opens the chosen application. Nothing is switched on by opening it."),
    // Recordings.
    e(&[Dashboard], "Investigate in Replay  →", Here, "Opens the recording at the first lost report, where you can step through what happened around it."),
    e(&[], "Load demo", Here, "Opens a small invented recording that comes with the program. The recording open now is closed; its file stays."),
    e(&[Compare], "Open CSV…", Here, "Chooses the second recording from your files. The first one stays open."),
    e(&[], "Open CSV…", Here, "Chooses a saved recording from your files and opens it. The file is only read, never changed."),
    e(&[Compare], "Swap A and B", Here, "Exchanges the two recordings, so that before becomes after."),
    e(&[Compare], "Change…", Here, "Chooses another file as the second recording."),
    e(&[Compare], "Export report", Here, "Saves a picture (SVG) of the first recording in the reports folder, ready to send to someone. It holds only numbers and labels."),
    e(&[Replay], "Replay from start", Here, "Jumps to the first report of the recording."),
    e(&[Replay], "Step back", Here, "Goes one report back. Playing stops."),
    e(&[Replay], "Step forward", Here, "Goes one report forward. Playing stops."),
    e(&[Replay], "Play", Here, "Plays the recording at the chosen speed. Nothing is sent to any board."),
    e(&[Replay], "Pause", Here, "Stops playing at this report."),
    e(&[Replay], "Next miss", Here, "Jumps to the next lost report, also in later parts of a long file."),
    e(&[Replay], "−", Here, "Plays slower."),
    e(&[Replay], "+", Here, "Plays faster."),
    e(&[Replay], "Dial ×{}", Here, "Chooses how far one click of the dial moves: one report, or many at a time."),
    e(&[Replay], "Earlier records", Here, "Opens the part of this long file that comes before."),
    e(&[Replay], "Later records", Here, "Opens the part of this long file that comes after."),
    e(&[Replay], "File map", Here, "The whole long file, with its losses. Touch a place to open that part."),
    e(&[Replay], "Replay chart", Here, "The supply voltage, with every lost report below it. Touch or drag to choose a moment."),
    e(&[Replay], "Timeline", Here, "The whole recording in one strip. Touch or drag to jump to a moment."),
    // The live link.
    e(&[Live], "Start", Here, "Opens the link again and records from this moment."),
    e(&[Live], "Stop", Here, "Ends the link and the recording. Real boards that no longer hear the deck switch the DC supply and the RF generator off within a second."),
    e(&[Live], "Save and replay", Here, "Saves what was recorded as a CSV file and opens it in Replay."),
    e(&[Live], "Unplug", Here, "Simulator only: pretends that the cable was pulled out, to see how the program shows a lost link."),
    e(&[Live], "Replug", Here, "Simulator only: puts the imaginary cable back."),
    e(&[Live], "Reboot device", Here, "Simulator only: the imaginary controller restarts, as after a power failure. A real board is never restarted from here."),
    e(&[Live], "Corrupt 5", Here, "Simulator only: damages the next five messages, to see that the errors are found and counted."),
    e(&[Live], "Drop 20", Here, "Simulator only: loses the next twenty messages, to see how a gap looks."),
    e(&[Live], "Battery", Here, "Simulator only: takes the imaginary battery from normal to almost empty, then to charging, too cold to charge, and full. The low battery warning can be tried this way."),
    // DC supply.
    e(&[Supply], "{} V", Here, DC_STEP_TEXT),
    e(&[Supply], "{} mA", Here, DC_STEP_TEXT),
    e(&[Supply], "{} A", Here, DC_STEP_TEXT),
    e(&[Supply], "Apply", Real, "Sends the new value of this row to the supply. If the output is already on, the terminals follow at once: check that what you have connected can take it."),
    e(&[Supply], "Switch output on…", Here, "First of two presses. It shows the voltage and the current limit and asks you to confirm; nothing is switched on yet."),
    e(&[Supply], "Confirm: switch on", Real, "Puts the voltage on the terminals. Check the voltage, the current limit and the polarity of what is connected before you press it."),
    e(&[Supply], "Switch output off", Off, "Takes the voltage off the terminals at once, without asking. It works even while these explanations are open."),
    e(&[Supply], "Clear protection", Board, "Tells the supply that you have dealt with the cause of the trip. The output stays off until you switch it on again."),
    e(&[Supply], "Simulate over-current", Here, "Simulator only: pretends that too much current flowed, to see how the protection switches the output off and reports it."),
    e(&[Supply], "Simulate cut-off", Here, "Simulator only: pretends that the independent safety circuit cut the output, as it would on a dangerous voltage."),
    // Signal generator.
    e(&[Generator], "Switch output on", Real, "Sends the signal to the output connector at once. Its strength is fixed by the board; check that what is connected can take it."),
    e(&[Generator], "Switch output off", Off, "Stops the signal at the output connector at once. It works even while these explanations are open."),
    e(&[Generator], "Sine", Real, "A smooth wave, for testing amplifiers and filters. The output changes at once if it is on."),
    e(&[Generator], "Triangle", Real, "A wave with straight slopes, which shows distortion easily. The output changes at once if it is on."),
    e(&[Generator], "Square", Real, "A wave that jumps between two levels, for testing digital inputs. The output changes at once if it is on."),
    e(&[Generator], "Apply frequency", Real, "Sends the new frequency to the generator. The output changes at once if it is on."),
    e(&[Generator], "− {}°", Real, "Moves the start of the wave back by this angle. It is sent at once."),
    e(&[Generator], "+ {}°", Real, "Moves the start of the wave forward by this angle. It is sent at once."),
    e(&[Generator], "− {}", Here, "Lowers the new frequency by the chosen step. Nothing is sent until you press Apply frequency."),
    e(&[Generator], "+ {}", Here, "Raises the new frequency by the chosen step. Nothing is sent until you press Apply frequency."),
    e(&[Generator], "{}Hz", Here, "Chooses how much one press of plus or minus, or one click of the dial, changes the frequency."),
    // Multimeter.
    e(&[Meter], "Calibrate", Here, "Opens the calibration panel, where you compare the meter with a better one and save the difference."),
    e(&[Meter], "V DC", Board, "Measures steady voltage, such as a battery or a power supply. Low voltage only: never touch mains wiring with these probes."),
    e(&[Meter], "V AC", Board, "Measures alternating voltage. Low voltage only: never touch mains wiring with these probes."),
    e(&[Meter], "A DC", Board, "Measures the current through the meter, connected in series. In this function the meter is almost a short circuit: never put it across a battery."),
    e(&[Meter], "Resistance", Board, "Measures ohms. The part must have no power, otherwise the reading is wrong and the input can be damaged."),
    e(&[Meter], "Continuity", Board, "Tells whether two points are connected, for finding broken wires. The circuit must have no power."),
    e(&[Meter], "Sound on contact", Here, "Plays a tone while the two probes are connected, also behind another screen: on the deck's speaker if it has one, else on this computer. Hold silences it."),
    e(&[Meter], "Diode", Board, "Measures the forward voltage of a diode or an LED. The circuit must have no power."),
    e(&[Meter], "Capacitance", Board, "Measures a capacitor. Discharge it before you connect it."),
    e(&[Meter], "Power, W", Board, "Multiplies the measured voltage and current into watts."),
    e(&[Meter], "Hold", Here, "Freezes the value on the display so you can look away; press again to release it. Measuring goes on behind it."),
    e(&[Meter], "Reset", Here, "Starts the minimum, maximum and average again from now."),
    e(&[Meter], "Save CSV", Here, "Saves the readings of this function as a CSV file in the captures folder."),
    e(&[Meter], "Done", Here, "Closes the calibration panel. Points you saved stay."),
    e(&[Meter], "Save zero", Here, "Takes the present reading as zero. Join the two probes first, or leave them open if the text above says so."),
    e(&[Meter], "Save this point", Here, "Saves the difference between this meter and your reference. Later readings of this range are corrected and marked USER."),
    e(&[Meter], "Clear", Here, "Asks before it deletes the saved points of this range."),
    e(&[Meter], "Clear for good", Here, "Deletes the saved points of this range. Its readings are no longer corrected."),
    e(&[Meter], "−{}", Here, LEVEL_STEP_TEXT),
    e(&[Meter], "+{}", Here, LEVEL_STEP_TEXT),
    // RF bench.
    e(&[Rf], "Generator", Here, "One steady signal on a frequency you choose. Changing the page switches the RF output off."),
    e(&[Rf], "Sweep", Here, "Walks through a range of frequencies and draws what the receiver hears at each. Changing the page switches the RF output off."),
    e(&[Rf], "Component tester", Here, "Compares a plain cable with a part, to show what a filter or an attenuator does. Changing the page switches the RF output off."),
    e(&[Rf], "Type it…", Here, "Opens number keys, to write the frequency in MHz directly."),
    e(&[Rf], "Apply frequency", Real, "Sends the new frequency to the generator. If RF is on, the signal moves there at once."),
    e(&[Rf], "Switch RF on…", Here, "First of two presses. It is offered only when you have confirmed the cable and enough attenuation; nothing is emitted yet."),
    e(&[Rf], "Confirm: RF on", Real, "The generator starts to send its signal into the cable. It switches off by itself when you leave this screen or the link is lost."),
    e(&[Rf], "Switch RF off", Off, "Stops the signal at once. It works even while these explanations are open."),
    e(&[Rf], "Stop · {} %", Off, "Ends the sweep and switches the signal off. It works even while these explanations are open."),
    e(&[Rf], "Start sweep", Real, "Switches the signal on, walks from the first to the last frequency and switches it off at the end."),
    e(&[Rf], "1 · Measure cable", Real, "Measures the plain cable first, as the reference. The signal is on during the measurement and off at the end."),
    e(&[Rf], "2 · Measure part", Real, "Put the part in the middle of the cable, then press. The signal is on during the measurement, and the difference is what the part does."),
    e(&[Rf], "Joined by cable, no antenna", Here, "Your confirmation that the generator goes into the receiver through a cable. Without it nothing can be switched on; changing it switches RF off."),
    e(&[Rf], "No amplifier", Here, "Tells the program that no amplifier is fitted. It only changes the calculation; RF is switched off when you change it."),
    e(&[Rf], "Amplifier +20 dB", Here, "Tells the program that the amplifier is fitted, so it asks for more attenuation to protect the receiver. RF is switched off when you change it."),
    e(&[Rf], "{} dBm · {} mW", Board, "Chooses how strong the generator's signal is. The program refuses a level that is too strong for the receiver while RF is on."),
    e(&[Rf], "Simulated {}", Here, SIM_PART_TEXT),
    e(&[Rf], "Save CSV", Here, "Saves the measured response of the part as a CSV file in the captures folder."),
    e(&[Rf], "− {}Hz", Here, "Lowers the new frequency by the chosen step; hold it to keep moving. Nothing is sent until you press Apply frequency."),
    e(&[Rf], "+ {}Hz", Here, "Raises the new frequency by the chosen step; hold it to keep moving. Nothing is sent until you press Apply frequency."),
    e(&[Rf], "{}Hz", Here, "Chooses how much one press of plus or minus, or one click of the dial, changes the frequency."),
    e(&[Rf], "−50", Here, EDGE_TEXT),
    e(&[Rf], "−5", Here, EDGE_TEXT),
    e(&[Rf], "+5", Here, EDGE_TEXT),
    e(&[Rf], "+50", Here, EDGE_TEXT),
    e(&[Rf], "51", Here, "Measures 51 frequencies: quick, with less detail."),
    e(&[Rf], "101", Here, "Measures 101 frequencies: a good start."),
    e(&[Rf], "201", Here, "Measures 201 frequencies: slower, with the most detail."),
    e(&[Rf], "−", Here, "Says that less attenuation is fitted between generator and receiver. It must match the real part: this number protects the receiver. RF is switched off when you change it."),
    e(&[Rf], "+", Here, "Says that more attenuation is fitted between generator and receiver. It must match the real part: this number protects the receiver. RF is switched off when you change it."),
    // Radios.
    e(&[Radio], "LoRa", Here, "Shows the LoRa radio, which hears far with little power. The other radios keep doing what they did."),
    e(&[Radio], "CC1101", Here, "Shows the CC1101 radio, for simple packets in the band its module is made for. The other radios keep doing what they did."),
    e(&[Radio], "nRF24", Here, "Shows the nRF24 radio, for your own small devices at 2.4 GHz. The other radios keep doing what they did."),
    e(&[Radio], "Transmit", Here, "Opens the panel for sending a message. Opening it sends nothing; closing it switches the transmitter off."),
    e(&[Radio], "Listen", Board, "Lets the radio receive on this frequency. It only listens and sends nothing."),
    e(&[Radio], "Scan", Board, "Measures how strong the signals are across the whole band. It only listens and sends nothing."),
    e(&[Radio], "Stop", Board, "Ends listening or scanning. What was heard stays in the list."),
    e(&[Radio], "Band", Here, "How strong the signals are across the band. Touch a peak to listen on that frequency."),
    e(&[Radio], "Lower frequency", Board, "Goes one step down in frequency; hold it to keep moving. It is sent at once, also when the transmitter is on."),
    e(&[Radio], "Higher frequency", Board, "Goes one step up in frequency; hold it to keep moving. It is sent at once, also when the transmitter is on."),
    e(&[Radio], "Go to {} MHz", Board, "Goes to the frequency most devices of this kind use."),
    e(&[Radio], "{} MHz", Here, "Opens number keys, to type any frequency this radio can reach. You are warned when it is outside the licence-free bands."),
    e(&[Radio], "Previous setting", Board, "Goes to the previous speed and range setting. Both ends must use the same one to hear each other."),
    e(&[Radio], "Next setting", Board, "Goes to the next speed and range setting. Both ends must use the same one to hear each other."),
    e(&[Radio], "Export CSV", Here, EXPORT_TEXT),
    e(&[Radio], "Clear", Here, CLEAR_TEXT),
    e(&[Radio], "Less power", Board, "Lowers the sending power; hold it to keep moving. The value in dBm and mW is shown beside it."),
    e(&[Radio], "More power", Board, "Raises the sending power; hold it to keep moving. You are warned when it passes what is allowed without a licence."),
    e(&[Radio], "Message", Here, "The text to send. The sign # is replaced by the number of the packet, so you can count what arrives."),
    e(&[Radio], "Switch transmitter on…", Here, "First of two presses. It asks you to confirm; nothing is sent yet."),
    e(&[Radio], "Yes, on", Real, "Allows this radio to send. A packet leaves only when you press Send. The antenna must be fitted, otherwise the module can be damaged."),
    e(&[Radio], "Send", Real, "Sends one packet by radio now, with the message above. Anyone nearby with the same settings can read it."),
    e(&[Radio], "Switch off", Off, "Switches the transmitter off at once. It works even while these explanations are open."),
    e(&[Radio], "Allow it…", Here, "The chosen frequency or power is outside the licence-free limits. This asks once more; nothing is sent yet."),
    e(&[Radio], "Yes, allow", Real, "Allows sending outside the licence-free limits. You answer for it: it can disturb others and can be fined."),
    e(&[Rf, Radio, OnAir], "Take it", Here, "Uses the typed frequency, if the hardware can reach it."),
    e(&[Rf, Radio, OnAir], "Erase", Here, "Removes the last digit."),
    e(&[Rf, Radio, OnAir], "Cancel", Here, "Goes back without changing anything."),
    e(&[Rf, Radio, OnAir], ".", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "0", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "1", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "2", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "3", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "4", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "5", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "6", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "7", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "8", Here, KEY_TEXT),
    e(&[Rf, Radio, OnAir], "9", Here, KEY_TEXT),
    e(&[], "Cancel", Here, "Goes back without changing anything."),
    e(&[Radio], "{}", Here, "A packet that was heard. Touch it to see all of it, its strength and its bytes; touch again to close it."),
    // FM radio.
    e(&[Fm], "Listen", Here, "Starts the radio on this frequency. The Spectrum cannot use the receiver at the same time and lets go of it."),
    e(&[Fm], "Stop", Here, "Switches the radio off and lets go of the receiver."),
    e(&[Fm], "Lower frequency", Here, "Goes 0.1 MHz down; hold it to keep moving."),
    e(&[Fm], "Higher frequency", Here, "Goes 0.1 MHz up; hold it to keep moving."),
    e(&[Fm], "Search down", Here, "Looks for the next station below and stops there. The radio must be listening."),
    e(&[Fm], "Search up", Here, "Looks for the next station above and stops there. The radio must be listening."),
    e(&[Fm], "Dial", Here, "The whole FM band. Touch or drag to tune there."),
    e(&[Fm], "Quieter", Here, "Lowers the volume; hold it to keep moving."),
    e(&[Fm], "Louder", Here, "Raises the volume; hold it to keep moving."),
    e(&[Fm], "Keep {}", Here, "Remembers this station as a key at the bottom, also after a restart."),
    e(&[Fm], "Forget {}", Here, "Removes this station from your keys. You can keep it again at any time."),
    e(&[Fm], "Simulated", Here, "Uses an imaginary band with invented stations, to try the radio without a receiver."),
    e(&[Fm], "RTL-SDR", Here, "Uses the real receiver on USB, with its antenna. It only listens and sends nothing."),
    e(&[Fm], "{}", Here, "One of your stations. Touch it to tune there."),
    // Spectrum.
    e(&[Spectrum], "{} MHz", Here, "Looks at the band around this frequency. The picture starts again."),
    e(&[Spectrum], "Peak hold", Here, "Keeps the highest value seen at each frequency, so short signals stay visible. Press again to switch it off."),
    e(&[Spectrum], "Clear", Here, "Forgets the highest values and starts collecting them again."),
    e(&[Spectrum], "Pause", Here, "Freezes the picture so you can look at it."),
    e(&[Spectrum], "Run", Here, "Continues with new measurements."),
    e(&[Spectrum], "Synthetic", Here, "Shows an invented spectrum, to try the screen without a receiver."),
    e(&[Spectrum], "RTL-SDR", Here, "Uses the real receiver on USB. It only listens; the FM radio stops, because one program part at a time can use it."),
    // Terminal.
    e(&[Terminal], "Previous port", Here, "Chooses the previous connector or serial port. The open one is closed and the list is emptied."),
    e(&[Terminal], "Next port", Here, "Chooses the next connector or serial port. The open one is closed and the list is emptied."),
    e(&[Terminal], "Open port", Here, "Opens the chosen port and shows what arrives. Nothing is sent by opening it."),
    e(&[Terminal], "Close", Here, "Closes the port, so another program can use it. The list stays."),
    e(&[Terminal], "Slower", Here, "Chooses a lower speed in baud. It must be the same as the other device's, otherwise you see nonsense."),
    e(&[Terminal], "Faster", Here, "Chooses a higher speed in baud. It must be the same as the other device's, otherwise you see nonsense."),
    e(&[Terminal], "Find the speed", Here, "Listens at one speed after another until the text makes sense. The other device must be sending."),
    e(&[Terminal], "Stop searching", Here, "Ends the search. The port is closed and the speed stays as it was."),
    e(&[Terminal], "None", Here, "No parity bit. Most devices use this."),
    e(&[Terminal], "Even", Here, "Even parity, common with Modbus. Both ends must use the same."),
    e(&[Terminal], "Odd", Here, "Odd parity. Both ends must use the same."),
    e(&[Terminal], "Text", Here, "Shows what arrives as lines of text. It changes only the display."),
    e(&[Terminal], "Hex", Here, "Shows every byte as a number, for devices that do not send text."),
    e(&[Terminal], "NMEA", Here, "Reads the sentences of a GPS receiver: position, time, satellites."),
    e(&[Terminal], "Modbus", Here, "Reads the messages of industrial devices on RS485: address, function, values."),
    e(&[Terminal], "CR LF", Here, "What is added at the end of each line you send. Each press goes to the next choice; most devices want CR LF."),
    e(&[Terminal], "CR", Here, "What is added at the end of each line you send. Each press goes to the next choice; most devices want CR LF."),
    e(&[Terminal], "LF", Here, "What is added at the end of each line you send. Each press goes to the next choice; most devices want CR LF."),
    e(&[Terminal], "—", Here, "What is added at the end of each line you send. Each press goes to the next choice; most devices want CR LF."),
    e(&[Terminal], "Text to send", Here, "Write the line here. It leaves only when you press Send or Enter."),
    e(&[Terminal], "Send", Real, "Sends the line to the device on the other end. What happens there depends on that device: a command can move or switch something."),
    e(&[Terminal], "Export CSV", Here, EXPORT_TEXT),
    e(&[Terminal], "Clear", Here, CLEAR_TEXT),
    // CAN.
    e(&[Can], "Listen", Board, "Opens the CAN port and shows the messages. The deck only listens and never writes on the bus."),
    e(&[Can], "Stop", Board, "Closes the CAN port. The list stays."),
    e(&[Can], "Slower", Board, "Chooses the next lower bit rate. It must be the bus's own, otherwise only errors are counted."),
    e(&[Can], "Faster", Board, "Chooses the next higher bit rate. It must be the bus's own, otherwise only errors are counted."),
    e(&[Can], "Find the bit rate", Board, "Tries every bit rate until messages arrive, listening only. The bus must be busy."),
    e(&[Can], "Stop searching", Here, "Ends the search and keeps listening at the bit rate being tried."),
    e(&[Can], "Export CSV", Here, EXPORT_TEXT),
    e(&[Can], "Clear", Here, CLEAR_TEXT),
    // GPS.
    e(&[Gps], "Previous port", Here, "Chooses the previous receiver: the one in the deck, another serial port, or the simulated line. An open one is closed."),
    e(&[Gps], "Next port", Here, "Chooses the next receiver: the one in the deck, another serial port, or the simulated line. An open one is closed."),
    e(&[Gps], "Find the speed", Here, "Listens at one speed after another until GPS sentences appear, then starts. The receiver in the deck always uses 9600 baud."),
    e(&[Gps], "Stop searching", Here, "Ends the search. The port is closed and the speed stays as it was."),
    e(&[Gps], "Start", Here, "Opens the receiver and only listens. The way is remembered from now on; a break leaves a gap. Changing between a real and a simulated receiver begins a new one."),
    e(&[Gps], "Stop", Here, "Closes the receiver. The way so far stays until you clear it or close the program."),
    e(&[Gps], "Save track", Here, "Writes the way so far into a GPX file, which map programs open. It shows where you were and when, so think before you share it."),
    e(&[Gps], "Clear track", Here, "Forgets the way so far. Files already saved stay."),
    // Tilt.
    e(&[Tilt], "Measure from here", Here, "Keeps the present position as 0° and shows the angle from it, for example between two surfaces. It waits until the deck lies still."),
    e(&[Tilt], "Measure from level", Here, "Forgets the kept position and shows the angle from level again."),
    e(&[Tilt], "Turned: start at 0", Here, "Counts the turn to the right or left from this moment."),
    e(&[Tilt], "Set level", Here, "Keeps the present position as level, for good. First lay the deck on a surface that is surely flat; it waits until the deck lies still."),
    e(&[Tilt], "Turn the picture 90°", Here, "For a module that sits turned in the deck: press until the bubble goes to the side you lift."),
    // FM transmitter.
    e(&[OnAir], "1 MHz lower", Board, "Moves the frequency at once, also while it transmits."),
    e(&[OnAir], "0.1 MHz lower", Board, "Moves the frequency at once, also while it transmits."),
    e(&[OnAir], "0.1 MHz higher", Board, "Moves the frequency at once, also while it transmits."),
    e(&[OnAir], "1 MHz higher", Board, "Moves the frequency at once, also while it transmits."),
    e(&[OnAir], "Type a frequency", Here, "Opens number keys. Any frequency from 76 to 107.9 MHz, in steps of 0.05 MHz."),
    e(&[OnAir], "Less power", Board, "Chooses the next lower share of the greatest power, at once. 1 % is the weakest the module has."),
    e(&[OnAir], "More power", Board, "Chooses the next higher share of the greatest power, at once. Every level can be above what is allowed without a licence."),
    e(&[OnAir], "Microphone", Here, "The transmitter gets what this computer's microphone hears."),
    e(&[OnAir], "Song", Here, "The transmitter gets a song from a file. It switches off when the song ends."),
    e(&[OnAir], "Choose a song…", Here, "Shows folders and songs. WAV always works; MP3 and the others need the program ffmpeg."),
    e(&[OnAir], "Quieter", Here, "Lowers the sound for the transmitter. The power stays the same."),
    e(&[OnAir], "Louder", Here, "Raises the sound for the transmitter. The power stays the same."),
    e(&[OnAir], "Transmit…", Here, "Asks first whether the transmitter is inside a closed shielded box. Nothing is sent yet."),
    e(&[OnAir], "Yes, transmit", Real, "Switches the transmitter on, starts the sound and stops the FM radio. Every start asks again."),
    e(&[OnAir], "Stop transmitting", Off, "Switches the transmitter off and stops the sound."),
    // Clock.
    e(&[Clock], "From this computer", Board, "Gives this computer's time to the deck's clock, as the next second begins. Look first whether this computer is right."),
    e(&[Clock], "From the satellites", Board, "Gives the satellites' time to the deck's clock. Start GPS first and wait for a position. The computer takes it over at the next start."),
    // Lock.
    e(&[], "Lock now", Here, "Covers the screen until the PIN is typed. Recording and running outputs go on."),
    e(&[Camera], "Picture", Here, "What the camera sees. Drag it to see another part when it is enlarged."),
    e(&[Camera], "Take a photo", Here, "Saves the whole picture as a file in the captures folder, or in the open job. You find it in Files."),
    e(&[Camera], "Hold still", Here, "Keeps this picture on the screen, for example to look at a solder joint calmly."),
    e(&[Camera], "Go on", Here, "Shows the live picture again."),
    e(&[Camera], "Turn", Here, "Turns the picture by a quarter. The deck remembers it."),
    e(&[Camera], "Detail", Here, "Asks the camera for pictures six times as large. A solder joint stays sharp when enlarged, but only a few pictures come each second."),
    e(&[Camera], "{}×", Here, "Enlarges the middle of the picture this many times. The photo still has all of it."),
    e(&[Camera], "Next camera", Here, "Shows the next one of the connected USB cameras."),
    e(&[Camera], "Show an example", Here, "Shows an invented picture, to try this page without a camera."),
    e(&[Camera], "Back to the camera", Here, "Ends the example and looks for a real camera."),
    e(&[Lights], "Dark", Here, "Switches the lights off, and takes the strip's supply away."),
    e(&[Lights], "Steady", Here, "All lights stand still in the chosen colour."),
    e(&[Lights], "Running", Here, "Four comets run round the deck."),
    e(&[Lights], "Breathing", Here, "All lights grow and fade together."),
    e(&[Lights], "Sweep", Here, "One light sweeps across the top and the bottom, and back."),
    e(&[Lights], "Neon", Here, "Cyan, blue, magenta and violet, taking turns."),
    e(&[Lights], "{} %", Here, "Sets how bright the lights are. The dial does this too. Brighter lights empty the battery sooner."),
    e(&[Lights], "Slower", Here, "Makes the lights move more slowly."),
    e(&[Lights], "Faster", Here, "Makes the lights move faster."),
    e(&[Lights], "Cyan", Here, "The colour of the lights."),
    e(&[Lights], "Magenta", Here, "The colour of the lights."),
    e(&[Lights], "Yellow", Here, "The colour of the lights."),
    e(&[Lights], "Green", Here, "The colour of the lights."),
    e(&[Lights], "Red", Here, "The colour of the lights."),
    e(&[Lights], "White", Here, "The colour of the lights."),
    e(&[Screen], "Brightness", Here, "Drag along the bar, or turn the dial, to make the screen brighter or darker. It never goes below 10 %, so that it can always be read."),
    e(&[Screen], "{} %", Here, "Sets this brightness."),
    e(&[Screen], "Never", Here, "It does not do this by itself."),
    e(&[Screen], "{} min", Here, "It rests after this time without a touch or key. The first touch only wakes it."),
    e(&[Screen], "1 h", Here, "It rests after an hour without a touch or key. The first touch only wakes it."),
    e(&[Screen], "Not at all", Here, "The deck never shakes, not even as a warning."),
    e(&[Screen], "Light", Here, "A light click for every press on the screen or a key. You feel it now."),
    e(&[Screen], "Medium", Here, "A medium click for every press on the screen or a key. You feel it now."),
    e(&[Screen], "Strong", Here, "A strong click for every press on the screen or a key. You feel it now."),
    e(&[Screen], "Switch the screen off now", Here, "Makes the screen dark until the next touch or key. Everything goes on meanwhile."),
    e(&[Lock], "Set a PIN…", Here, "Opens number keys to choose a PIN of 4 to 8 digits. From then on the deck is locked after every start."),
    e(&[Lock], "Change PIN…", Here, "Asks for the present PIN, then for a new one."),
    e(&[Lock], "Remove PIN…", Here, "Asks for the present PIN, then removes it. Anyone can use the deck afterwards."),
    e(&[Lock], "5 min", Here, "Locks after 5 minutes without a touch or key."),
    e(&[Lock], "15 min", Here, "Locks after 15 minutes without a touch or key."),
    e(&[Lock], "1 h", Here, "Locks after an hour without a touch or key."),
    e(&[Lock], "Never", Here, "Locks only with the padlock at the top and after a start."),
    // Calibrations.
    e(&[CalBook], "History of {}", Here, "Shows every calibration of this function: the date, the reference, how far off it was before, and what it was compared with."),
    e(&[CalBook], "Trusted instrument", Here, "Write here what you compare with, such as maker and model. It goes into the calibrations from now on, not into the old ones."),
    e(&[CalBook], "Set", Here, "Keeps the name for the next calibrations. An empty field removes it."),
    e(&[CalBook], "Save CSV", Here, "Writes the whole book into a file in the captures folder."),
    e(&[CalBook], "Show an example", Here, "Shows an invented book. Your own is not changed."),
    e(&[CalBook], "Back to my book", Here, "Removes the invented book from the screen."),
    // Wi-Fi.
    e(&[Wifi], "2.4 GHz", Here, "Shows the 2.4 GHz band: it reaches far, but only channels 1, 6 and 11 stay clear of one another."),
    e(&[Wifi], "5 GHz", Here, "Shows the 5 GHz band: more room and speed, but walls stop it sooner."),
    e(&[Wifi], "6 GHz", Here, "Shows the 6 GHz band of the newest routers."),
    e(&[Wifi], "Follow {}", Here, "Follows this network's signal while you walk, to find a good place or the router. Press it again to stop. Nothing is joined."),
    e(&[Wifi], "Show an example", Here, "Shows invented networks, so that you can try the screen on a computer without Linux or Wi-Fi."),
    e(&[Wifi], "Back to real networks", Here, "Removes the invented networks and searches again."),
    // Link test.
    e(&[LinkTest], "LoRa", Here, "Counts what the LoRa radio hears. Changing the radio clears the count."),
    e(&[LinkTest], "CC1101", Here, "Counts what the CC1101 hears. Changing the radio clears the count."),
    e(&[LinkTest], "nRF24", Here, "Counts what the nRF24 hears. It reports no signal strength, only what is lost. Changing the radio clears the count."),
    e(&[LinkTest], "Change it in Radio", Here, "Opens Radio, where frequency and modulation are chosen. Both must match the sender's."),
    e(&[LinkTest], "Start counting", Board, "Clears the count, sets the radio to listening and follows the first sender whose text ends in a number. The deck sends nothing. It goes on while you use other applications."),
    e(&[LinkTest], "Stop counting", Here, "Ends the count. The result stays, and the radio goes on listening."),
    e(&[LinkTest], "Save CSV", Here, "Writes every counted packet into a file in the captures folder. With the GPS running it contains the places where you were: think before you share it."),
    e(&[LinkTest], "Open GPS", Here, "Opens GPS, to start the receiver. The count goes on."),
    e(&[LinkTest], "GPS is running", Here, "Opens GPS. The count goes on."),
    // I–V curve.
    e(&[Curve], "− 0.5 V", Here, "Moves this end of the sweep down. Nothing is sent before you measure."),
    e(&[Curve], "+ 0.5 V", Here, "Moves this end of the sweep up. Nothing is sent before you measure."),
    e(&[Curve], "Less", Here, "A smaller current limit. The sweep ends when the part takes this much, so choose what it survives: about 20 mA for a LED."),
    e(&[Curve], "More", Here, "A larger current limit. The part may then get hot."),
    e(&[Curve], "11", Here, "Eleven voltages: about 10 seconds."),
    e(&[Curve], "21", Here, "Twenty-one voltages: about 20 seconds."),
    e(&[Curve], "41", Here, "Forty-one voltages: a finer curve in about 40 seconds."),
    e(&[Curve], "Resistor", Here, "Simulator only: measures an imaginary resistor of 47 ohm."),
    e(&[Curve], "LED", Here, "Simulator only: measures an imaginary red LED behind 100 ohm."),
    e(&[Curve], "Lamp", Here, "Simulator only: measures an imaginary filament lamp."),
    e(&[Curve], "Measure…", Here, "First of two presses. The output is still off."),
    e(&[Curve], "Confirm: measure", Real, "Switches the DC output on at the first voltage and raises it step by step. Check the part and its plus and minus first. The output goes off at the end, at the current limit, and when you leave this screen."),
    e(&[Curve], "Stop, output off", Off, "Ends the sweep and switches the output off. What was measured stays on screen."),
    e(&[Curve], "Save CSV", Here, "Writes voltage and current of every point into a file in the captures folder."),
    e(&[Curve], "Keep to compare", Here, "Keeps this curve in grey, so that the next part can be compared with it: a good one with a doubtful one."),
    e(&[Curve], "Forget the kept one", Here, "Removes the grey curve."),
    // Battery.
    e(&[Battery], "Save battery", Here, "What nobody uses rests: the SDR receiver a minute after you leave its screens and, on battery, listening radios after ten minutes and the fast redrawing of an untouched screen after two. Everything wakes by itself when you open it."),
    e(&[Battery], "Keep all on", Here, "Nothing is switched off by itself. A forgotten SDR receiver may cost about a tenth of the running time or more."),
    e(&[Battery], "One pack", Here, "For working out the time left: one pack of 7.4 V and 3600 mAh is connected."),
    e(&[Battery], "Two packs", Here, "For working out the time left: two such packs are connected side by side, each with its own fuse."),
    // Thermometer.
    e(&[Surface], "Hold", Here, "Keeps this reading on screen. The sensor goes on measuring."),
    e(&[Surface], "Release", Here, "Shows the present reading again."),
    e(&[Surface], "Warmest and coldest anew", Here, "Forgets both and begins with the next reading, for example before you go over a circuit board."),
    e(&[Surface], "Lower emissivity", Here, "For surfaces that shine a little. The temperature is worked out anew at once, held and warmest too."),
    e(&[Surface], "Higher emissivity", Here, "For matt and dark surfaces. The temperature is worked out anew at once, held and warmest too."),
    e(&[Surface], "Back to 0.95", Here, "The value for most surfaces."),
    // Tags.
    e(&[Tags], "Start reading", Board, "Switches both readers on until you stop them or leave this screen. They only read: nothing is written, and no keys are tried."),
    e(&[Tags], "Stop reading", Off, "Switches both readers off. The list stays."),
    e(&[Tags], "Tag {}", Here, "Shows this tag on the right: its kind and what is written on it."),
    e(&[Tags], "Save the list", Here, "Writes the list as a CSV file. The numbers of cards can identify people, so mind who gets the file."),
    e(&[Tags], "Clear the list", Here, "Forgets all tags seen. Saved files stay."),
    // Remote control.
    e(&[Remote], "Key {}", Real, "Sends this key with the infrared LED. Point the front of the deck at the device. A held key repeats."),
    e(&[Remote], "Previous remote", Here, "Shows the previous remote."),
    e(&[Remote], "Next remote", Here, "Shows the next remote."),
    e(&[Remote], "New remote", Here, "Asks for a name and makes an empty remote. Nothing is made yet."),
    e(&[Remote], "Name of the remote", Here, "The name of the remote and of its file."),
    e(&[Remote], "Create", Here, "Makes the remote and begins with its first key."),
    e(&[Remote], "Learn a key", Here, "Listens for a key of your own remote and keeps it under a name."),
    e(&[Remote], "Remove a key", Here, "The next key you touch is removed from this remote, for good. It is not sent."),
    e(&[Remote], "Previous name", Here, "Another of the usual names. You can also type one."),
    e(&[Remote], "Next name", Here, "Another of the usual names. You can also type one."),
    e(&[Remote], "Name of the key", Here, "What is written on the key. Collections of remotes use the English names."),
    e(&[Remote], "Save key", Here, "Keeps the key in the remote's file and goes on with the next one."),
    e(&[Remote], "Listen again", Here, "Forgets what was heard and listens again."),
    e(&[Remote], "Done", Here, "Ends learning. The receiver is switched off; saved keys stay."),
    e(&[Remote], "Cancel", Here, "Goes back without changing anything."),
    // Jobs.
    e(&[Jobs], "New job", Here, "Asks for the name of a new job. Nothing is made yet."),
    e(&[Jobs], "Job: {}", Here, "Shows the notes and settings of this job. It does not open it."),
    e(&[Jobs], "Job name", Here, "The name of the job and of its folder. The date is only a suggestion."),
    e(&[Jobs], "Create and open", Here, "Makes the folder of the job and opens it: from now on what you save goes into it."),
    e(&[Jobs], "Cancel", Here, "Leaves everything as it was."),
    e(&[Jobs], "Open job", Here, "From now on sessions, exports, events and reports go into this job, also after a restart. A session already being recorded stays where it began."),
    e(&[Jobs], "Close job", Here, "What you save goes into the captures folder again. The job and everything in it stay."),
    e(&[Jobs], "Show files", Here, "Opens the folder of this job in Files, where it can also be copied, renamed or deleted."),
    e(&[Jobs], "Keep settings", Here, "Writes the present settings of Terminal, DC supply and Generator and the CAN speed into the job, over those kept before."),
    e(&[Jobs], "Use settings", Here, "Sets Terminal and puts the values into DC supply and Generator, where they wait for you to apply them. Nothing is sent to a board. The CAN speed is only shown."),
    e(&[Jobs], "Note text", Here, "What you found or did. It is saved only when you press Save note."),
    e(&[Jobs], "Save note", Here, "Adds the note with date and time, or puts the changed text in place of the old one."),
    e(&[Jobs], "Remove note", Here, "The text is empty, so this removes the note from the job."),
    e(&[Jobs], "Note reading", Here, "Writes what the multimeter and the DC output show now as a note, with the time and whether it was measured or simulated."),
    e(&[Jobs], "Note: {}", Here, "Takes this note into the text field so you can change it. Empty the field to remove the note."),
    // Files.
    e(&[Files], "Captures", Here, "The captures folder, where the deck keeps sessions, exports and saved events."),
    e(&[Files], "Stick {}", Here, "Shows what is on this memory stick. There files are only read and copied, never changed or deleted."),
    e(&[Files], "Up a folder", Here, "Goes to the folder that contains this one."),
    e(&[Files], "Folder: {}", Here, "Shows how much is in this folder and what can be done with it. Touch it again to go in."),
    e(&[Files], "File: {}", Here, "Shows what this file is, its first lines and what can be done with it. Nothing is changed."),
    e(&[Files], "Open", Here, "Goes into the selected folder."),
    e(&[Files], "Play again", Here, "Stops the source that is running and plays this session as if it were live, in every application. The files stay as they are."),
    e(&[Files], "Open in Replay", Here, "Loads it into Replay, to go through it report by report. What was loaded there before is replaced on the screen, not on disk."),
    e(&[Files], "Rename", Here, "Asks for a new name. Nothing changes until you press Save name."),
    e(&[Files], "New name", Here, "Type the new name here. The ending, and hardware- or simulated- at the beginning, stay."),
    e(&[Files], "Save name", Here, "Gives the file or folder the new name. A name that is already taken is refused."),
    e(&[Files], "Delete…", Here, "First of two presses. It says how much would be deleted and asks you to confirm; nothing is deleted yet."),
    e(&[Files], "Delete for good", Here, "Deletes the selected file, or the folder with everything in it. There is no way back."),
    e(&[Files], "Cancel", Here, "Leaves everything as it is."),
    e(&[Files], "Copy to captures", Here, "Copies the selected file or folder from the stick into the captures folder, under imported."),
    e(&[Files], "Copy to {}", Here, "Copies the selected entry, or this whole folder if none is selected, into MV-DECK on that stick. Nothing there is replaced."),
    e(&[Files], "Stop copying", Here, "Stops the copy and removes the half-copied part. The original stays."),
    // Timeline.
    e(&[Timeline], "Timeline chart", Here, "Everything that happened, on one time axis. Touch an event to read it; drag to move through time."),
    e(&[Timeline], "Previous event", Here, "Goes to the event before the chosen moment, from any source."),
    e(&[Timeline], "Next event", Here, "Goes to the event after the chosen moment, from any source."),
    e(&[Timeline], "Previous problem", Here, "Goes back to the last thing that went wrong: a loss, a protection trip, an error."),
    e(&[Timeline], "Next problem", Here, "Goes to the next thing that went wrong: a loss, a protection trip, an error."),
    e(&[Timeline], "Shorter time", Here, "Shows less time, with more detail."),
    e(&[Timeline], "Longer time", Here, "Shows more time at once."),
    e(&[Timeline], "Other trace", Here, "Draws another measured value above the events."),
    e(&[Timeline], "Follow", Here, "Keeps the present in view while things happen. Press it again to stand still and look back."),
    e(&[Timeline], "Export CSV", Here, "Writes the whole timeline into a CSV file in the captures folder now, for a spreadsheet. Nothing is cleared."),
    e(&[Timeline], "Saving", Here, "Shows which events are saved by themselves and what was saved. Press it again for the chart."),
    e(&[Timeline], "Off", Here, "Nothing is saved by itself any more. Files already saved stay."),
    e(&[Timeline], "DC supply protection", Here, "Saves the seconds around every protection trip of the DC supply, on whatever screen you are."),
    e(&[Timeline], "Any fault", Here, "Saves the seconds around every fault: a trip, a restart, a missed report, a missing module or a controller's error."),
    e(&[Timeline], "Any problem", Here, "Saves the seconds around faults, warnings and damaged data. With a weak link this writes many files."),
    e(&[Timeline], "{} s", Here, "This many seconds before the event and as many after it go into its file."),
    // Diagnostics, modules, Bluetooth.
    e(&[Diagnostics], "Run again", Here, "Checks this computer again: ports, permissions, storage, temperature. It only looks."),
    e(&[Diagnostics], "Bluetooth…", Here, "Opens the Bluetooth page: the adapter and the devices around."),
    e(&[Diagnostics], "Modules…", Here, "Opens the list of modules on the board and whether each one answers."),
    e(&[Modules], "Programs…", Here, "Opens the page with the programs of the ESP32 and the RP2040, where a new version is installed."),
    e(&[Update], "Install {}", Here, "Asks once more before anything happens. Then the new program goes into the controller."),
    e(&[Update], "Install", Here, "Asks once more before anything happens. Then the new program goes into the controller."),
    e(&[Update], "Yes, install {}", Real, "Puts this program into the controller, which then restarts. The ESP32 goes back to its old program by itself if the new one does not work. The panel's keys do not work for about half a minute."),
    e(&[Update], "Cancel", Here, "Installs nothing."),
    e(&[Update], "Stop", Off, "Stops sending. The controller keeps the program it has."),
    e(&[Update], "Another file", Here, "Shows the next file that was found for this controller, such as an older version."),
    e(&[Update], "Look again", Here, "Looks for program files again, in the folder below, beside this program and in its package."),
    e(&[Update], "Back to Modules", Here, "Goes back to the list of modules."),
    e(&[Modules], "Check again", Board, "Asks the board to look for every module again and shows which one answers."),
    e(&[Modules], "Simulate: {}", Here, "Simulator only: pretends that a sensor was unplugged or put back, to see how it is reported."),
    e(&[Modules, Bluetooth], "Back to Diagnostics", Here, "Goes back to Diagnostics."),
    e(&[Bluetooth], "Switch Bluetooth on", Here, "Switches this computer's Bluetooth on."),
    e(&[Bluetooth], "Switch Bluetooth off", Here, "Switches this computer's Bluetooth off. A Bluetooth keyboard or mouse stops working."),
    e(&[Bluetooth], "Search for {} s", Here, "Looks for Bluetooth devices nearby. It does not connect to any of them."),
    e(&[Bluetooth], "Stop · {} s left", Here, "Ends the search. The devices found stay listed."),
    // Bench tests.
    e(&[Bench], "Pass", Here, "Notes that this check went well, with the time and what the program saw. You decide; the program never marks it for you."),
    e(&[Bench], "Fail", Here, "Notes that this check did not go well, with the time and what the program saw."),
    e(&[Bench], "Skip", Here, "Notes that you left this check out for now."),
    e(&[Bench], "Clear", Here, "Removes the result of this check, as if it had not been done."),
    e(&[Bench], "Save report", Here, "Writes all results and the state of this computer into a text file, for the hardware review."),
    e(&[Bench], "B{}", Here, "A check to do at the workbench. Touch it to read what you need and what to do."),
    // Sources.
    e(&[Sources], "Start", Here, "Starts the simulated controller and shows it in Power. A real board connected as the main link is let go."),
    e(&[Sources], "Play…", Here, "Chooses a recorded session and plays it back in every application, as if it happened now. Nothing is sent to a board."),
    e(&[Sources], "Refresh", Here, "Looks for serial ports again. Press it after you plug in a board."),
    e(&[Sources], "Connect", Here, "Opens this port as the main link and starts recording. Nothing is switched on by connecting."),
    e(&[Sources], "Add", Here, "Opens this port besides the main link, so two boards work at the same time."),
    e(&[Sources], "Close", Here, "Ends this additional link. The main link goes on."),
    e(&[Sources], "{} baud", Here, "The speed of the next connection. Each press goes to the next one. It must be the speed the board uses; 115200 is usual."),
    // Settings.
    e(&[Settings], "−0.10", Here, "Lowers the value your multimeter shows by 0.10 V. Nothing changes until you press Apply correction."),
    e(&[Settings], "−0.01", Here, "Lowers the value your multimeter shows by 0.01 V. Nothing changes until you press Apply correction."),
    e(&[Settings], "+0.01", Here, "Raises the value your multimeter shows by 0.01 V. Nothing changes until you press Apply correction."),
    e(&[Settings], "+0.10", Here, "Raises the value your multimeter shows by 0.10 V. Nothing changes until you press Apply correction."),
    e(&[Settings], "Apply correction", Here, "From now on the shown supply voltage is corrected to match your multimeter, and marked USER. The recorded raw values stay as they were."),
    e(&[Settings], "Remove", Here, "Removes the correction: the supply voltage is shown exactly as the board sends it."),
    e(&[Settings], "Other shunt value", Here, "Write the resistance in milliohms here if it is not among the keys, then press Set."),
    e(&[Settings], "Set", Here, "Uses the written resistance to calculate the load current. A wrong value gives a wrong current."),
    e(&[Settings], "Clear", Here, "Forgets the resistance. The load current is no longer shown, because it cannot be calculated."),
    e(&[Settings], "Full", Here, "Animations on: transitions between screens and movement in the menu."),
    e(&[Settings], "None", Here, "Animations off: the screens change at once, with less work for the processor."),
    e(&[Settings], "{} baud", Here, "The speed of the next serial connection. The link that is open now is not changed."),
    e(&[Settings], "Folder path", Here, "Write here the folder where recordings and reports should go, for example on a memory card. Then press Use."),
    e(&[Settings], "Use", Here, "From the next recording, files go into the written folder. Older files are not moved."),
    e(&[Settings], "Default", Here, "Goes back to the usual captures folder. Files in the other folder stay there."),
    e(&[Settings], "Dashboard", Here, "The program opens on the recording summary at its next start."),
    e(&[Settings], "Power", Here, "The program opens on the live power screen at its next start."),
    e(&[Settings], "DC supply", Here, "The program opens on the DC supply at its next start. The output stays off."),
    e(&[Settings], "On", Here, "The program starts by itself, full screen, when the deck starts."),
    e(&[Settings], "Off", Here, "The program no longer starts by itself."),
    e(&[Settings], "Keys and controls", Here, "Shows all keyboard shortcuts and what the deck's own keys do."),
    e(&[Settings], "English", Here, "The whole program in English, at once."),
    e(&[Settings], "Română", Here, "The whole program in Romanian, at once."),
    e(&[Settings], "{}", Here, "The resistance of the current shunt, in milliohms. Choose the one printed on it: R010 is 10. The load current is calculated from it."),
];

/// What an application is for.
pub fn about(v: View) -> &'static str {
    tr(match v {
        Home => "The list of applications. Touch one to open it, or move with the pad and press OK. The right side shows what it is doing now.",
        Dashboard => "Reads a recording of the controller link and says what was lost, when, and whether the supply voltage dipped at the same time.",
        Replay => "Steps through a recording report by report, to find what happened before a loss.",
        Compare => "Shows two recordings side by side, to see whether a repair helped.",
        Live => "The deck's own supply voltage and current, live, with the state of the link to the controller. It records while it runs.",
        Supply => "The adjustable power supply. You choose a voltage and a current limit, apply them, then switch the output on in two presses.",
        Sensors => "All sensors of the board: temperature, humidity, distance, light and so on. This screen only shows them; there is nothing to set.",
        Generator => "Makes test signals: sine, triangle or square, with a frequency you choose.",
        Meter => "Measures voltage, current, resistance, capacitance, diodes and power. For low voltage only, never for the 230 V mains.",
        Rf => "Makes high-frequency signals and measures cables, filters and attenuators with them. Everything stays inside a cable; no antenna.",
        Spectrum => "Shows which radio frequencies are busy around you. It only listens.",
        Diagnostics => "Checks this computer and the links, and says in words what is wrong.",
        Bluetooth => "This computer's Bluetooth: switch it on and see the devices around.",
        Modules => "Every module that belongs on the board, and whether it answers.",
        Update => "Which program the ESP32 and the RP2040 run, and a newer one to install, without a computer or a cable.",
        Bench => "The checks to do at the workbench when the boards arrive, one by one, with room for the result.",
        Terminal => "Talks to devices over RS232, RS485, the GPS or any serial port. It shows what arrives and sends what you write.",
        Can => "Listens to a CAN bus, as in cars and machines, and lists each message. It never writes on the bus.",
        Radio => "The three packet radios: LoRa, CC1101 and nRF24. They listen, scan a band and, after you confirm, send.",
        Fm => "An FM radio with search and your own station keys.",
        Gps => "Shows where the deck is, the exact time, and which satellites it hears. It only listens: nothing is sent to the receiver.",
        Lights => "The strip of 48 lights round the edge of the deck: what they show, in which colour and how bright.",
        Camera => "What a USB camera sees, normally the one in the deck. Enlarged it helps to look at solder joints. It is on only while this page is open.",
        Screen => "How bright the screen is, and when it gets darker or goes off while nobody touches the deck.",
        Lock => "A PIN that keeps others from using the deck. It is no encryption: read on the right what it does not do.",
        CalBook => "A diary of every calibration. It shows how far each meter had drifted when it was compared again. Nothing here changes a reading, and nothing is deleted.",
        Wifi => "Lists the Wi-Fi networks nearby with channel, protection and strength. It only listens for their names: it joins nothing and keeps nothing.",
        LinkTest => "Counts numbered packets from another device while you walk away with the deck. It shows how many are lost, how strong the rest are and, with the GPS, where.",
        Curve => "Raises the DC supply's voltage step by step and draws the current that a part takes. It tells a resistor, a LED and a lamp apart, and shows whether two parts behave alike.",
        Battery => "Shows the battery's voltage and current, how long it may last, and what the deck holds back so that it does not go dark.",
        Surface => "Measures how warm a surface is from a distance, for finding parts that run hot. It sees a spot, not a point, and no bare metal.",
        Tags => "Reads NFC tags and 125 kHz cards: the number, and on open NFC tags what is written there. It cannot copy or change them.",
        Remote => "Learns the keys of your infrared remote controls and sends them, for the TV, the amplifier or the lamp.",
        Clock => "The time the deck keeps with its own small battery, without a network. Here you compare it and set it.",
        OnAir => "Sends the microphone or a song on an FM frequency. Only for use inside a closed shielded box: outside it, this needs a licence.",
        Tilt => "A spirit level: how the deck lies, in degrees, and how far you have turned it. The bubble goes to the higher side.",
        Jobs => "One folder for each repair: everything captured, your notes and the settings used. Open a job, and what you save goes into it.",
        Files => "Everything the deck has saved, and memory sticks. Look at a file, play it again, copy it to a stick, rename it or delete it.",
        Timeline => "Everything on one time axis: supply, protections, lost messages, serial, CAN and radio. It shows what happened just before a problem.",
        Sources => "Where the data comes from: a real board, the simulator, a recording or a file.",
        Settings => "Calibration of the supply reading, connection, files, start-up, animations and language.",
    })
}

/// Whether `label` is `name`, where `{}` stands for any text.
fn fits(name: &str, label: &str) -> bool {
    let mut parts = name.split("{}");
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = label.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for m in middle {
        match rest.find(m) {
            Some(i) => rest = &rest[i + m.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// The entry of the control called `label` in the present language.
pub fn find(view: View, label: &str) -> Option<&'static Entry> {
    let label = label.replace('\n', " ");
    ENTRIES.iter().find(|x| {
        (x.views.is_empty() || x.views.contains(&view))
            && fits(&td(x.name).replace('\n', " "), &label)
    })
}

/// The effect and the text of a control.
fn explained(view: View, label: &str) -> Option<(Effect, &'static str)> {
    if view == Home {
        // A tile is explained by what it opens.
        let tile = crate::model::TILES
            .iter()
            .find(|v| super::home::tile_title(**v) == label);
        if let Some(v) = tile {
            return Some((Here, about(*v)));
        }
    }
    find(view, label).map(|x| (x.effect, tr(x.text)))
}

/// One control as drawn in the last frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub rect: Rect,
    pub label: String,
}

/// Reads each frame's accessibility tree while the explanations are open.
#[derive(Default)]
pub struct Watch {
    pub on: bool,
    pub seen: Vec<Seen>,
}

impl egui::Plugin for Watch {
    fn debug_name(&self) -> &'static str {
        "mv-deck-explain"
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        if !self.on {
            return;
        }
        let Some(tree) = &output.platform_output.accesskit_update else {
            return;
        };
        let own = [tr(MOVE), tr(CLOSE), tr(EXPLAIN)];
        let mut seen: Vec<Seen> = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.supports_action(Action::Click))
            .filter_map(|(_, n)| {
                let (b, label) = (n.bounds()?, n.label()?);
                Some(Seen {
                    rect: Rect::from_min_max(
                        pos2(b.x0 as f32, b.y0 as f32),
                        pos2(b.x1 as f32, b.y1 as f32),
                    ),
                    label: label.to_owned(),
                })
            })
            .filter(|s| !own.contains(&s.label.as_str()))
            .collect();
        // As one reads: rows from the top, each from the left.
        seen.sort_by_key(|s| ((s.rect.top() / 12.0) as i32, s.rect.left() as i32));
        if seen != self.seen {
            self.seen = seen;
            ctx.request_repaint();
        }
    }
}

const MOVE: &str = "Move this text";
const CLOSE: &str = "Close the explanations";
/// The name of the key that opens them.
pub const EXPLAIN: &str = "Explain this screen";

#[derive(Default)]
pub struct Explain {
    view: Option<View>,
    chosen: Option<Seen>,
    /// The panel stands at the top, because the control is at the bottom.
    top: bool,
}

/// The nearest control in this direction.
fn beside(seen: &[Seen], from: &Seen, dir: egui::Vec2) -> Option<usize> {
    let ahead = |s: &Seen| {
        // From edge to edge, so wide controls are not far away.
        let d = vec2(
            (s.rect.left() - from.rect.right()).max(0.0)
                - (from.rect.left() - s.rect.right()).max(0.0),
            (s.rect.top() - from.rect.bottom()).max(0.0)
                - (from.rect.top() - s.rect.bottom()).max(0.0),
        );
        let c = s.rect.center() - from.rect.center();
        let along = d.x * dir.x + d.y * dir.y;
        let across = (d.x * dir.y).abs() + (d.y * dir.x).abs();
        let skew = (c.x * dir.y).abs() + (c.y * dir.x).abs();
        (c.x * dir.x + c.y * dir.y > 1.0 && s != from && along >= 0.0)
            .then_some(along + across * 4.0 + skew * 0.05)
            .filter(|_| along > 0.0 || across == 0.0)
    };
    (0..seen.len())
        .filter_map(|i| ahead(&seen[i]).map(|d| (i, d)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|x| x.0)
}

impl Explain {
    /// Keys while the explanations are open. They take every key, so none
    /// presses anything behind them.
    pub fn keys(&mut self, ctx: &Context) -> Vec<Act> {
        let seen = ctx
            .with_plugin(|w: &mut Watch| w.seen.clone())
            .unwrap_or_default();
        let (mut out, mut to) = (Vec::new(), None);
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        ctx.input_mut(|i| {
            let mut key = |k| i.consume_key(Modifiers::NONE, k);
            if key(Key::Escape) | key(Key::I) | key(Key::F13) {
                out.push(Act::Back);
            }
            let _ = key(Key::Enter) | key(Key::Space);
            let dir = [
                (Key::ArrowLeft, vec2(-1.0, 0.0)),
                (Key::ArrowRight, vec2(1.0, 0.0)),
                (Key::ArrowUp, vec2(0.0, -1.0)),
                (Key::ArrowDown, vec2(0.0, 1.0)),
            ]
            .into_iter()
            .filter(|(k, _)| key(*k))
            .map(|(_, d)| d)
            .last();
            let at = self.chosen.as_ref().and_then(|c| {
                seen.iter()
                    .position(|s| s.label == c.label && s.rect == c.rect)
            });
            if let Some(d) = dir {
                to = match at {
                    Some(i) => beside(&seen, &seen[i], d),
                    // The first of the application, below the bar.
                    None => seen.iter().position(|s| s.rect.top() >= super::TOP_H),
                };
            }
            if key(Key::Tab) && !seen.is_empty() {
                to = Some(at.map_or(0, |i| (i + 1) % seen.len()));
            }
        });
        if let Some(i) = to {
            self.chosen = Some(seen[i].clone());
        }
        out
    }

    /// Nothing is explained now: stop reading the frames.
    pub fn rest(&mut self, ctx: &Context) {
        if self.view.take().is_some() {
            self.chosen = None;
            ctx.with_plugin(|w: &mut Watch| (w.on, w.seen) = (false, Vec::new()));
        }
    }

    /// Marks every control, takes its touches and explains the chosen one.
    pub fn show(&mut self, ui: &mut Ui, full: Rect, view: View) -> Vec<Act> {
        let ctx = ui.ctx().clone();
        ctx.enable_accesskit();
        if ctx.with_plugin(|w: &mut Watch| w.on = true).is_none() {
            ctx.add_plugin(Watch {
                on: true,
                ..Watch::default()
            });
        }
        if self.view != Some(view) {
            *self = Self {
                view: Some(view),
                ..Self::default()
            };
            ctx.request_repaint();
        }
        let seen = ctx
            .with_plugin(|w: &mut Watch| w.seen.clone())
            .unwrap_or_default();
        let place = |top: bool| {
            let y = if top {
                full.top() + super::TOP_H + 6.0
            } else {
                full.bottom() - PANEL_H - 6.0
            };
            Rect::from_min_size(
                pos2(full.left() + 12.0, y),
                vec2(full.width() - 24.0, PANEL_H),
            )
        };
        for (i, s) in seen.iter().enumerate() {
            let what = explained(view, &s.label);
            let effect = what.map_or(Here, |w| w.0);
            // Above the control, so that it does not feel the touch. A key
            // that switches something off is left free.
            if effect != Off {
                let id = ui.scope_id().with(("explain", i));
                if ui.interact(s.rect, id, Sense::click_and_drag()).clicked() {
                    self.chosen = Some(s.clone());
                }
            }
            let on = self
                .chosen
                .as_ref()
                .is_some_and(|c| c.label == s.label && c.rect == s.rect);
            mark(ui, s.rect, color(effect), on);
        }
        // The text never covers what it explains, where there is a choice.
        if let Some(c) = &self.chosen {
            let covers = |top| place(top).intersects(c.rect);
            if covers(self.top) && !covers(!self.top) {
                self.top = !self.top;
            }
        }
        let mut out = Vec::new();
        let rect = place(self.top);
        egui::Area::new(egui::Id::unique("mv-deck-explain"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(&ctx, |ui| {
                ui.set_min_size(rect.size());
                let a = self.panel(ui, rect, view);
                let key = |ui: &mut Ui, y: f32, text: &str, name: &'static str, tone| {
                    let r = Rect::from_min_size(pos2(a.right() - KEY_W, y), vec2(KEY_W, TOUCH));
                    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
                    let b = widgets::button(&mut u, text, tone, r.size());
                    b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr(name)));
                    b.clicked()
                };
                if key(ui, a.top(), tr("Close"), CLOSE, Tone::Primary) {
                    out.push(Act::Back);
                }
                let y = a.bottom() - TOUCH;
                let to = if self.top {
                    tr("Lower ↓")
                } else {
                    tr("Higher ↑")
                };
                if key(ui, y, to, MOVE, Tone::Normal) {
                    self.top = !self.top;
                    self.chosen = None;
                }
            });
        out
    }

    fn panel(&self, ui: &mut Ui, rect: Rect, view: View) -> Rect {
        ui.interact(rect, ui.scope_id().with("panel"), Sense::click_and_drag());
        let p = ui.painter();
        p.rect_filled(rect, 2, CARD);
        let a = rect.shrink2(vec2(16.0, 10.0));
        let what = self
            .chosen
            .as_ref()
            .map(|c| (c.label.replace('\n', " "), explained(view, &c.label)));
        let (title, effect, text) = match what {
            Some((label, Some((effect, text)))) => (label, effect, text),
            Some((label, None)) => (label, Here, tr("This has no explanation yet.")),
            None => (view.title().to_owned(), Here, about(view)),
        };
        let ink = color(effect);
        p.rect_stroke(rect, 2, Stroke::new(1.5, ink), StrokeKind::Inside);
        let title = super::truncate(&title, 60);
        let t = p.text(a.min, Align2::LEFT_TOP, &title, strong(17.0), TEXT);
        let tag = match effect {
            Here => None,
            Board => Some(tr("CHANGES THE BOARD")),
            Real => Some(tr("REAL EFFECT · CHECK FIRST")),
            Off => Some(tr("SWITCHES OFF · WORKS NOW")),
        };
        if let Some(tag) = tag {
            let at = pos2(t.right() + 14.0, t.center().y);
            chip(ui, at, Align2::LEFT_CENTER, tag, ink, effect == Real);
        }
        let h = widgets::paragraph(
            ui,
            a.min + vec2(0.0, 28.0),
            text_width(a),
            text,
            TEXT_SIZE,
            TEXT,
        );
        let spoken = Rect::from_min_size(a.min, vec2(text_width(a), 28.0 + h));
        widgets::announce(ui, spoken, "explanation", &format!("{title}. {text}"));
        if self.chosen.is_none() {
            let hint = tr("Touch anything marked i. It is explained, not pressed; only switching an output off still works.");
            eyebrow(ui, pos2(a.left(), a.bottom() - 16.0), hint, MUTED);
        }
        a
    }
}

const PANEL_H: f32 = 122.0;
const KEY_W: f32 = 112.0;
const TEXT_SIZE: f32 = 15.5;

fn text_width(a: Rect) -> f32 {
    a.width() - KEY_W - 20.0
}

fn color(e: Effect) -> Color32 {
    match e {
        Here => CYAN,
        Board => MINT,
        Real => ORANGE,
        Off => TEXT,
    }
}

/// An outline and a small "i" in its corner.
fn mark(ui: &Ui, r: Rect, c: Color32, on: bool) {
    let p = ui.painter();
    if on {
        p.rect_filled(r, 2, c.gamma_multiply(0.16));
    }
    let line = if on { 2.0 } else { 1.0 };
    p.rect_stroke(
        r,
        2,
        Stroke::new(line, c.gamma_multiply(if on { 1.0 } else { 0.6 })),
        StrokeKind::Inside,
    );
    let at = pos2(r.right() - 9.0, r.top() + 9.0);
    p.circle_filled(at, 7.0, c);
    p.rect_filled(
        Rect::from_center_size(at - vec2(0.0, 3.5), vec2(1.8, 1.8)),
        0,
        BG,
    );
    p.rect_filled(
        Rect::from_center_size(at + vec2(0.0, 1.4), vec2(1.8, 5.2)),
        0,
        BG,
    );
}

/// The controls the pad cannot reach from the first one it goes to.
#[cfg(test)]
pub fn unreachable(seen: &[Seen]) -> Vec<String> {
    let first = seen
        .iter()
        .position(|s| s.rect.top() >= super::TOP_H)
        .unwrap_or(0);
    let mut reached = vec![false; seen.len()];
    let mut todo = vec![first];
    while let Some(i) = todo.pop() {
        if !std::mem::replace(&mut reached[i], true) {
            for d in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                todo.extend(beside(seen, &seen[i], vec2(d.0, d.1)));
            }
        }
    }
    let left = seen.iter().zip(reached).filter(|(_, r)| !r);
    left.map(|(s, _)| s.label.clone()).collect()
}
