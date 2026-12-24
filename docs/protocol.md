# MV-DECK ZERO · Controller link protocol

**Status: draft 0.28, wire version 1. Not frozen.** Firmware and Linux must speak the same wire version. Any incompatible change increments the version byte and is recorded in the change log at the end. Pin, baud and transport choices are proposed under *Transport decisions*. The reviewed hardware notes stay authoritative.

The only implementation of the format is the `no_std` crate [`protocol/`](../protocol/src/lib.rs), linked by both firmware images and by the Linux tools through [`rust/protocol.rs`](../rust/protocol.rs). The session rules are in [`rust/link.rs`](../rust/link.rs). A synthetic controller that speaks this protocol is [`rust/sim.rs`](../rust/sim.rs). The golden vectors below are checked by `cargo test` in `rust/`.

The host side implements framing, the session rules and time alignment, and the desktop app runs them against the simulator. Both firmware skeletons ([firmware.md](firmware.md)) send HELLO, HEARTBEAT and LOG and answer PING and GET_HELLO; neither has run on hardware yet. The host does not send requests yet.

## Scope

| Link | Transport | Direction |
| --- | --- | --- |
| U14 RP2040 panel controller → NanoPi | USB CDC interface, alongside HID | both |
| U20 ESP32 radio and sensor controller → NanoPi | UART, proposed UART6 | both |

Both links carry the same frames and message types. The protocol is for low-rate control and telemetry, up to a few hundred frames per second. Camera video, SDR samples and raw audio never travel on it.

User input from the panel goes over **HID only**. The CDC link reports panel status and never repeats an input event, so a single detent or click cannot arrive twice. The RP2040 enumerates as a composite device: HID keyboard, HID mouse and CDC.

| Control | HID report | App action |
| --- | --- | --- |
| J1 joystick | mouse X/Y, after dead zone and calibration | pointer |
| J1 push | mouse left button | click |
| J2 up/down/left/right/OK | keyboard arrows and Enter | focus and press, or step and play |
| J3 EC11 turn | mouse wheel, one notch per detent | scrub one report |
| J3 EC11 push | keyboard F14 | ×1 / ×10 dial |
| J4 left/right | mouse buttons 1 and 2 | click |
| J5 ESC | keyboard Escape | back |
| J5 FN | keyboard F13 | home: the application launcher |

The firmware sends an all-keys-up and no-buttons report when the MCP23017 stops answering, before USB suspend and on any watchdog reset, so a key is never left held.

## Framing

```
wire  = COBS(body) 0x00
body  = version u8 | type u8 | seq u16 | ticks u32 | payload | crc u16
```

- **COBS** (Consistent Overhead Byte Stuffing) removes every 0x00 from the body, so 0x00 only ever marks the end of a frame. A receiver that joins mid-stream, or loses bytes, resynchronises at the next 0x00. Repeated 0x00 bytes are idle fill and are ignored. A sender may emit one 0x00 before its first frame.
- **Byte order:** little-endian everywhere. Both the RP2040 and the ESP32 are little-endian.
- **Length:** the body is at most 128 bytes, header and CRC included, so the payload is at most 118 bytes. An encoded frame is at most 129 bytes before its delimiter. A receiver drops anything longer up to the next 0x00 and counts a framing error. The receive buffer is fixed at 129 bytes.
- **Integrity:** CRC-16/CCITT-FALSE (polynomial 0x1021, initial value 0xFFFF, no reflection, no final XOR) over `version` through the end of the payload. The check value for `"123456789"` is `0x29B1`.
- **version** is 1. A receiver rejects any other value and counts a framing error.
- **seq** increments by one per frame sent, per sender, and wraps at 65535 to 0.
- **ticks** is the sender's free-running monotonic clock at the moment the frame is queued. The tick rate is announced in HELLO. Frames from the host carry ticks 0.

## Messages

All values are integers. Physical values are in micro-units, so no floating point is needed on the controllers.

| Type | Name | Payload | Bytes |
| --- | --- | --- | ---: |
| 0x01 | HELLO | device u8, hw_rev u8, firmware major u8, minor u8, patch u8, reserved u8 (0), boot_id u32, tick_hz u32, capabilities u32 | 18 |
| 0x02 | HEARTBEAT | flags u8, dropped u32 | 5 |
| 0x10 | SAMPLE | channel u8, unit u8, quality u8, calibration u8, value i32 | 8 |
| 0x11 | REPORT | link u8, outcome u8 (0 missed, 1 received), node_seq u16 (0xFFFF unknown) | 4 |
| 0x12 | STATE | subsystem u8, field u8, flags u8, reserved u8 (0), value i32 | 8 |
| 0x13 | CAN | 1 to 23 records: id u32 (bit 31: 29-bit identifier, bit 30: remote request), len u8 (0 to 8), data (len bytes; none for a remote request) | 5 to 118 |
| 0x14 | PACKET | radio u8 (0 LoRa, 1 CC1101, 2 nRF24), flags u8 (bit 0: damaged), frequency u32 in kHz, RSSI i16 in ½ dBm (−32768 not measured), SNR i8 in ¼ dB (−128 not measured), length u8 on the air, data (at most 108 bytes; the rest is cut off) | 10 to 118 |
| 0x15 | LEVELS | radio u8, measure u8 (0 dBm, 1 percent of the time above −64 dBm), first frequency u32 in kHz, step u16 in kHz, values i8 (1 to 110). One value with step 0 is the level at the frequency in use | 9 to 118 |
| 0x16 | MOTION | quality u8, calibration u8, acceleration i16 × 3 (X, Y, Z in mg, 1000 upwards at rest), rotation i16 × 3 (about X, Y, Z in 1/50 °/s, right-handed) | 14 |
| 0x17 | INFRARED | part of a signal that was heard: number u8 (counts signals), lengths in the whole signal u16 (at most 600), place of the first one here u16, then 1 to 56 lengths u16 in 10 µs, marks and spaces in turn, beginning with a mark | 7 to 117 |
| 0x18 | TAG | an NFC tag was laid on the reader: number u8 (counts tags from 1), ATQA u16, SAK u8, then its UID of 4, 7 or 10 bytes | 8 to 14 |
| 0x19 | TAG_MEMORY | part of that tag's memory, from page 0 up to the end of its message: number u8, whole length u16 (at most 888), place of the first byte here u16, then 1 to 100 bytes | 6 to 105 |
| 0x20 | REQUEST | correlation u16, command u8, arguments | 3 + n |
| 0x21 | ACK | correlation u16, status u8 | 3 |
| 0x30 | LOG | level u8, UTF-8 text | 1 + n |

A receiver counts and ignores unknown types, so new types can be added without a version change. A known type with the wrong payload length, or an out-of-range outcome, is a framing error.

**Device codes:** 1 panel controller (RP2040), 2 radio and sensor controller (ESP32), 0x7F simulator.

**Units:** 1 µV, 2 µA, 3 µm, 4 m°C, 5 m%RH (relative humidity). Other codes are shown raw.

**Channels** are numbered per controller. In wire version 1: channel 0 is the supply voltage (µV), channel 1 the load current (µA), channel 2 the VL53L0X distance (µm), channel 3 the voltage across the current shunt (µV, signed), channel 4 the ambient temperature (m°C), channel 5 the relative humidity (m%RH), channel 6 the battery voltage (µV), channel 7 the current out of the battery (µA, negative while it charges), channel 8 the DC supply's output voltage (µV) and channel 9 its output current (µA). Receivers match both the channel and the unit, so a mismatched sample is never plotted as the wrong quantity.

A controller that cannot know its shunt resistance sends channel 3 instead of channel 1. The host turns it into current only after the user enters the resistance, and labels the result as user calibration. If a controller sends channel 1 itself, channel 3 is ignored, so current is never counted twice.

**Quality:** 0 valid, 1 out of range, 2 sensor error, 3 not ready. Only valid values are plotted or used in calculations. A missing or invalid value is never treated as zero.

**Calibration:** 0 uncalibrated, 1 factory, 2 user, 3 synthetic. The user interface shows this state next to every measurement.

**Capabilities:** bit 0 HID input, bit 1 status (HELLO, HEARTBEAT, LOG), bit 2 SAMPLE frames, bit 3 REPORT frames, bit 4 a DC supply subsystem, bit 5 a waveform generator subsystem, bit 6 an RF generator, bit 7 a multimeter, bit 8 checks its I²C modules, bit 9 a CAN listener, bit 10 looks for the battery and power board, bit 11 receives with its radios, bits 12 to 17 in the change log, bit 18 takes a new program over the link, bit 19 restarts into its ROM loader, bit 20 can shake the deck, bit 21 has running lights. HELLO carries those that the running program was built with.

**HEARTBEAT flags:** bit 0 DEGRADED, meaning a peripheral the controller needs is not responding. A LOG frame names it when the condition starts.

**LOG levels:** 1 info, 2 warning, 3 error.

**REPORT** stands for one expected report opportunity on a radio link. The controller decides when one was due, for example when a node's period elapsed. `outcome 0` is an **explicit radio miss**. It is not the same as a frame lost on the serial link, which shows up as a sequence gap.

**Commands** (REQUEST):

| Code | Name | Arguments | Answer |
| --- | --- | --- | --- |
| 0x01 | PING | none | ACK |
| 0x02 | GET_HELLO | none | HELLO, then ACK |
| 0x10 | SET | subsystem u8, field u8, value i32 | ACK; if accepted, a STATE frame with the new value |
| 0x11 | GET_STATE | subsystem u8 | one STATE frame per supported field, then ACK |
| 0x12 | TRANSMIT | subsystem u8 (8 to 10), then 1 to 60 bytes to send | ACK: accepted when the packet goes on the air, unsafe if the radio is not armed or ARMED is below 2 outside the licence-free limits, invalid where the deck never sends, busy while a packet is on the air or the permitted time is used up |
| 0x13 | SEND_INFRARED | lengths in the whole signal u16, place of the first one here u16, carrier u16 in 0.1 kHz (30 to 60 kHz), then 1 to 54 lengths u16 in 10 µs | ACK for each part. Parts come in order; the LED sends the signal once it is complete. Invalid for a mark longer than 30 ms, busy while a signal is being sent |
| 0x14 | UPDATE_BEGIN | length u32 of a new program, its CRC-32 u32 | ACK: unsafe while an output is on or a radio is armed, busy while a program is on trial, invalid when it does not fit. Length 0 gives an update up |
| 0x15 | UPDATE_DATA | offset u32, then up to 108 bytes, in order; every part but the last is a multiple of 4 | ACK once they are written. The same part may come again |
| 0x16 | UPDATE_END | none | ACK, then the program is read back. It restarts with it, or a LOG says why not |
| 0x17 | UPDATE_CONFIRM | none | ACK: the program on trial is kept |
| 0x18 | ENTER_LOADER | the four bytes `LOAD` | ACK, then the RP2040 restarts into its ROM loader |
| 0x19 | VIBRATE | effect u8 (1 click, 2 warning), strength u8 (1 light, 2 medium, 3 strong) | ACK: busy without a motor or while a program is being installed. Every effect ends by itself within a second |

RS485 transmit and any other output stay undefined. A controller answers any command it does not implement with ACK 1 (unsupported); the RP2040 firmware does so for SET and GET_STATE unless it is built with `speaker`.

**ACK status:** 0 ok, 1 unsupported, 2 invalid arguments, 3 busy, 4 refused as unsafe.

### Subsystems and STATE fields

A subsystem is something the host can read and, where the controller allows, set: today a DC power supply (subsystem 1), a waveform generator (2), an RF generator (3), a multimeter (4), the I²C modules (5), a CAN listener (6), the battery and power board (7) and the LoRa, CC1101 and nRF24 receivers (8, 9 and 10), and the panel's speaker (11). **The controller describes itself.** It reports every field it supports with GET_STATE and whenever a value changes. Each STATE frame carries `flags` bit 0, **writable**. The host:
- offers a control only for a field the controller reports as writable;
- accepts a value only inside the minimum and maximum the controller reports, and on its reported step;
- offers nothing where nothing is reported.

So no electrical limit and no control feature is assumed on the host. The numbers come from the device, and the DC supply board's real limits will come from its own firmware once its specification is final (HW-08).

| Subsystem | Field | Meaning | Unit |
| --- | --- | --- | --- |
| 1 DC supply | 0x01 OUTPUT | 0 off, 1 on | |
| | 0x02 VOLTAGE_SET | voltage setpoint | µV |
| | 0x03 CURRENT_SET | current limit | µA |
| | 0x04 MODE | 0 off, 1 constant voltage, 2 constant current (status) | |
| | 0x05 PROTECTION | bit 0 over-voltage, 1 over-current, 2 over-temperature, 3 input low, 4 fault (including an off that could not be confirmed), 5 link lost (P-06), 6 safety cut-off: the independent hardware has disconnected the output (HW-12). Writing 0 clears latched protection, if writable; it is refused as unsafe while the cut-off's cause lasts. | |
| | 0x10–0x15 | VOLTAGE_MIN, VOLTAGE_MAX, VOLTAGE_STEP, CURRENT_MIN, CURRENT_MAX, CURRENT_STEP (limits, read-only) | µV, µA |
| | 0x16 | POWER_MAX: what the battery can carry for the output now, −1 not known (read-only). Switching on, or raising a setting while on, is refused as `UNSAFE` when voltage × current limit is more. When the battery gives more than 2.23 A twice in a row, the output goes off with INPUT_LOW | mW |
| 2 generator | 0x01 OUTPUT | 0 off, 1 on | |
| | 0x02 FREQUENCY | output frequency | 0.01 Hz |
| | 0x03 WAVEFORM | 0 sine, 1 triangle, 2 square | |
| | 0x04 PHASE | phase offset, 0 to 359 999 | millidegree |
| | 0x05 AMPLITUDE | nominal output amplitude, read-only; −1 when not characterised for the waveform | µV peak to peak |
| | 0x06 OFFSET | nominal DC offset, read-only; −1 when not characterised | µV |
| | 0x10–0x13 | FREQUENCY_MIN, FREQUENCY_MAX, FREQUENCY_STEP (0.01 Hz), WAVEFORMS (bit n set when waveform n is offered) | |
| 3 RF generator | 0x01 OUTPUT | 0 off, 1 on. Off at boot and after 1 s without a host frame (P-07) | |
| | 0x02 FREQUENCY | output frequency; in kHz because 4.4 GHz in Hz does not fit | kHz |
| | 0x03 LEVEL | level code | |
| | 0x04 LOCKED | 1 while the synthesiser reports lock (status) | |
| | 0x10–0x13 | FREQUENCY_MIN, FREQUENCY_MAX, FREQUENCY_STEP, LEVELS (bit n set when code n is offered) | kHz |
| | 0x20–0x27 | LEVEL_POWER, nominal power of codes 0 to 7, never a measurement | 0.01 dBm |
| 4 multimeter | 0x01 FUNCTION | 0 off, 1 DC voltage, 2 AC voltage RMS, 3 DC current, 4 resistance, 5 continuity, 6 diode, 7 capacitance, 8 power | |
| | 0x02 STATUS | 0 ready, 1 a slow measurement runs, 2 voltage on the terminals, 3 the capacitor does not discharge, 4 the board's reference is wrong | |
| | 0x03 RANGE | Range resistor in use, 0 to 3, for resistance, continuity and capacitance; 0 otherwise. Sent before the first reading taken with it | |
| | 0x10, 0x11 | RANGE_MIN, RANGE_MAX of the selected function, sent before FUNCTION when it changes; both 0 when off or not stated | of the reading |
| | 0x12 OPEN_READS | What the function reads with nothing connected, when that looks like a measurement: 1.5 V in DC voltage. 0 otherwise | of the reading |
| | 0x13 FUNCTIONS | bit n set when function n is offered; 0 while the measuring board does not answer | |
| 5 modules | 1 to 18 | One I²C module, numbered as in `protocol::module`. Bits 0 to 7: 0 not checked, 1 found with the expected identity, 2 answers but has no identity to compare, 3 missing, 4 another chip, 5 bus error. Bits 8 to 23: the identity, when bit 24 is set | packed |
| | 0xFF CHECK | 1 while a check runs, else 0. Writing 1 starts one; the controller also checks at boot | |
| 6 CAN listener | 0x01 LISTEN | 0 off, 1 listening. Off at boot | |
| | 0x02 BIT_RATE | code 0 to 8: 33.333, 50, 83.333, 100, 125, 250, 500, 800, 1000 kbit/s. 500 at boot | |
| | 0x03 LOST | frames received but not passed on, because the link or the queue was full | |
| | 0x04 ERRORS | errors seen on the bus; they climb when the bit rate is wrong | |
| | 0x13 BIT_RATES | bit n set when code n is offered | |
| 7 power | 0x01 BOARD | 1 while the battery meter (0x40) and the charger (0x6B) of MVZ-PWR both answer | |
| | 0x02 EXTERNAL | 1 while a good charger is connected, −1 not known | |
| | 0x03 CHARGE | CHG_STAT of the BQ25798: 0 not charging, 1 trickle, 2 pre-charge, 3 fast, 4 taper, 6 top-off, 7 done, −1 not known | |
| | 0x05 CHARGER | What the charger says about itself, −1 not known. Bits: 0 the USB source is at its limit, 1 too cold or no sensor (charging waits), 2 cool, 3 warm, 4 too hot (charging waits), 5 a safety timer ran out, 6 the charger itself is hot, 7 no battery, 8 voltage or current fault, 9 a source that is not accepted (read-only) | |
| | 0x06 SCREEN | 1 while the deck's screen has power, 0 while it is switched off, −1 when it cannot be switched. Writable while the expander at 0x21 answers; needs no power board. On after every start, and on again after 3 s without a host frame (P-10) | |
| | 0x04 OFF_IN | seconds until the controller switches the whole deck off, 0 for never. Writable only while the board and the expander that carries PWR_OFF both answer | s |
| | 0x10, 0x11 | OFF_MIN, OFF_MAX of OFF_IN | s |
| 8 LoRa, 9 CC1101, 10 nRF24 | 0x01 MODE | 0 off, 1 listen at one frequency, 2 scan the band around it. Off at boot | |
| | 0x02 FREQUENCY | 868.1, 433.92 and 2476 MHz at boot. The CC1101 has gaps between its bands and refuses a frequency inside one | kHz |
| | 0x03 PRESET | modulation, an index into the list in `protocol::radio`. Codes are never reused | |
| | 0x04 PRESENT | 0 no answer, 1 it answers but not as this radio should, 2 ready. Looked for every 5 s until it is ready | |
| | 0x05 LOST | packets the radio received and the controller could not read out. Starts again with every setting | |
| | 0x06 ARMED | 1 while this radio may send inside the licence-free limits, 2 also outside them, after the person confirmed it. 2 is accepted only after 1; writing FREQUENCY, PRESET or POWER_PERCENT turns it back into 1. Reported only by a controller built to send. Off at boot; one radio at a time | |
| | 0x07 SENT | packets sent since boot | |
| | 0x08 AIR_LEFT | time on the air still permitted | ms |
| | 0x09 POWER | nominal power of the next packet, not measured; −2147483648 where the deck never sends | 0.01 dBm |
| | 0x0A POWER_PERCENT | 1 to 100 % of the most the radio can do, writable. Starts at `TRANSMIT_POWER_PERCENT` | % |
| | 0x0B RULE | these settings and the licence-free limits: 0 inside them, 1 outside every licence-free band, 2 stronger than the band allows, 3 never sent | |
| 11 speaker | 0x01 TONE | 1 while the continuity tone sounds, else 0. Off at boot and after 1 s without a host frame (P-08) | |
| 12 FM transmitter | 0x01 ON | 1 from the start until it is confirmed to be off. Off at boot and after 1 s without a host frame (P-09). Refused as unsafe unless SHIELDED is 1 | |
| | 0x02 FREQUENCY | 76 000 to 107 900 in steps of 50. The signal stays below 108 MHz, where air navigation begins; nothing overrides this | kHz |
| | 0x03 PERCENT | 1 to 100 % of the greatest power. 1 is the weakest level of the module | |
| | 0x04 PRESENT | 1 while the module answers | |
| | 0x05 SHIELDED | the person has confirmed that the transmitter is inside a closed shielded box. 0 again whenever it goes off | |
| | 0x06 LEVEL | the level for PERCENT, 88 to 115 | dBµV |
| | 0x07 AUDIO | the sound at the module, below the most it takes; −128 unknown | dB |
| | 0x08 TOO_LOUD | 1 while that is too loud | |
| | 0x10–0x12 | FREQUENCY_MIN, FREQUENCY_MAX, FREQUENCY_STEP | kHz |
| 13 clock | 0x01 TIME | seconds since the start of 2000, UTC. Sent within 20 ms of the moment each second begins, and on GET_STATE, where it can be up to a second old. A SET starts its second when it arrives, so the host sends it as the second begins | s |
| | 0x02 STATUS | 0 no clock answers, 1 it runs, 2 it had stopped or stands still, so its time is worth nothing until it is set | |
| | 0x03 TEMPERATURE | inside the chip | m°C |
| 14 infrared | 0x01 LISTEN | 1 while signals are heard and passed on. Off at boot | |
| | 0x02 SENDING | 1 while the LED sends | |
| 15 NFC | 0x01 READ | 1 while tags are looked for. Off at boot and after 1 s without a host frame | |
| | 0x02 PRESENT | 1 while the PN532 answers | |
| | 0x03 TAG | number of the tag on the reader, 0 for none | |
| | 0x10–0x12 | FREQUENCY_MIN, FREQUENCY_MAX, FREQUENCY_STEP | kHz |
| | 0x13 PRESETS | bit n set when preset n is offered | |
| | 0x14 MODES | bit n set when mode n is offered; only off while the radio is not ready | |

Measured DC supply output arrives as SAMPLE channels 8 and 9, and the multimeter's reading as channel 10, not as STATE, so they carry quality and calibration like every other measurement. Channel 10 uses the unit of the selected function: µV, µA, mΩ (unit 6), pF (7) or µW (8). Quality 1, out of range, means an open circuit or an overload. Quality 3, sensor error, means no measurement was made, and STATUS says why. The controller always sends channel 10 uncalibrated. The host applies the person's calibration to those readings, by function and RANGE, and labels the result as user calibration; the log on disk keeps what was sent. Capability bit 7 announces the subsystem, not the board: FUNCTION is read-only until the board answers. Capability bits 6 and 7 announce the two subsystems.

**Switching the deck off.** Channels 6 and 7 are sent twice a second, and only while BOARD is 1: without that board the meter at 0x40 measures something else. The computer decides when to shut down. As its last step, after the file systems are at rest, it sets OFF_IN to 10. When the time is up the controller switches the DC output off and raises PWR_OFF, which clears the power latch. Writing 0 before that calls it off. If the deck is still running 2 s later, the controller lets the line go and says so in a LOG frame. Capability bit 10 announces the subsystem, not the board. The simulator has a battery but nothing to switch off, so OFF_IN is read-only there.

**CAN** (capability bit 9) only listens: there is no request to send a frame. Setting LISTEN or BIT_RATE starts both counters again, and the controller drops frames of the old bit rate before it reports the new one. LOST and ERRORS are sent with the heartbeat when they changed. Frames keep the order of the bus. A record has no time of its own: the time of the message is when the controller sent it, normally within 10 ms of the frames. At 115 200 baud the link carries about 750 full-length frames a second beside the other traffic; a busier bus shows up in LOST, never silently.

**The motion sensor** (capability bit 13) sends MOTION 20 times a second while it answers: all axes read at the same moment, in the axes printed on the module, uncalibrated and through a 10 Hz filter. Quality is out of range when one axis is at its end (±4 g, ±500 °/s). It has no settings. The host works out the tilt, because only the person knows what is level and how the module sits in the deck.

**The radios** (capability bit 11) listen, and a controller built to send can also send single packets, as described below. Each of the three has its own settings, and all may listen at once. While a radio listens, its packets arrive as PACKET, and the LoRa radio and the CC1101 send the level at their frequency five times a second. While it scans, LEVELS covers the band again and again: 863 to 870 MHz in steps of 100 kHz, 433.0 to 434.8 or 314 to 316 MHz in steps of 50 kHz, or 2400 to 2525 MHz in steps of 1 MHz, which takes two messages. The nRF24L01+ can only tell whether a signal is above −64 dBm, so its values are the share of 20 passes in which it was. A packet with a wrong checksum is passed on with its flag where the radio delivers it; the nRF24L01+ drops such packets by itself. nRF24L01+ nodes have to send 32 bytes to address `MVDZ1` with a 2-byte checksum and without asking for an acknowledgement.

**Sending** needs a controller that reports ARMED. The host sets ARMED to 1, sends a frame at least every 250 ms while it is on, and asks for each packet with TRANSMIT. A radio goes back to off after 1 s without a host frame, after 5 minutes without a packet, after a fault and when another radio is armed. A packet that was sent comes back as PACKET with flag bit 1, without strength. The controller, not the host, holds the rules, in [`protocol/src/transmit.rs`](../protocol/src/transmit.rs):

The person chooses frequency and power over the whole range of the radio. RULE says how that stands to the licence-free limits. Outside them the application warns, and nothing is sent before the person confirms it for exactly these settings (ARMED = 2). Such a transmission needs a licence, or a cable with an attenuator instead of the antenna; the deck cannot check either.

| Radio | Licence-free at | Up to | 100 % is |
| --- | --- | --- | --- |
| LoRa | 868.0–868.6 and 869.4–869.65 MHz | 25 mW | 22 dBm, 158 mW |
| CC1101 | 433.05–434.79 MHz, and 868.0–868.6 MHz | 10 mW, and 25 mW | 10 dBm, 10 mW |
| nRF24L01+ | 2400–2483.5 MHz | 5 mW, half of the limit, to leave room for the antenna | 20 dBm, 100 mW, with an amplifier module |

Three things are never sent, confirmed or not: anything at 380–400 MHz, the networks of police, ambulance and fire brigade; anything at 406.0–406.1 MHz, distress beacons; and packets with a LoRaWAN or Meshtastic setting, which other people's networks would receive.

All three are held to 1 % of the time: 3.6 s on the air, refilled over six minutes. The whole signal has to fit inside the band, so a frequency at its edge counts as outside. These figures follow the European rules for short-range devices without a licence; the 868 MHz row was read in [ANCOM's document](https://www.ancom.ro/wp-content/uploads/2025/11/RO_IR_SRD_01_Dispozitive_radio_de_proximitate_nespecifice_v4_ro1.pdf), the others were not checked against the source. Read it before the first real transmission. A chip has fixed steps, so the controller takes the strongest one that is not above the setting, or the weakest it has. For the nRF24L01+ that is counted with an amplifier module, +2 dBm, which is more than 1 %. POWER always tells the step in use.

### Vibration motor, subsystem 17

Read only: PRESENT (0x01, 1 while the DRV2605L answers). The host sends VIBRATE after the request that the press itself caused, and never a second one before the first is answered: a click that comes late is worse than none.

### Running lights, subsystem 18

Four writable fields: EFFECT (0x01: 0 dark, 1 steady, 2 running, 3 breathing, 4 sweep, 5 blinking), COLOUR (0x02: 0 neon, 1 cyan, 2 magenta, 3 yellow, 4 green, 5 red, 6 white), BRIGHTNESS (0x03, 1 to 100 %) and SPEED (0x04, 1 to 10). What each one looks like is in [`lights.rs`](../protocol/src/lights.rs), the same for the strip and for the application's picture.

The panel keeps the strip below 400 mA by darkening the whole picture. Dark also takes away its 5 V. It is dark after every start and after 3 s without a frame from the host. It never blinks more than 2.5 times a second.

### New programs, subsystem 16

Read only: STATUS (0x01: 0 idle, 1 receiving, 2 restarting, 3 on trial, 4 checking), RECEIVED (0x02, bytes), PLACE (0x03, which of the two places runs) and SPACE (0x10, the largest program that fits).

The ESP32 has two places for its program. The new one is written into the place that does not run, one part at a time: the UART holds 128 bytes and the controller cannot listen while it erases, so the host waits for each ACK and sends a part again after 1 s without one. This is the one case in which the host repeats a request by itself. After 5 s without a part the controller gives up. While a program arrives, nothing else is measured and every SET is refused as busy.

The program must begin like this project's program for the ESP32 and its CRC-32 must be right after reading it back. It then starts **on trial**. The host confirms it after 5 s of running. Without that, after 60 s, after a second start or after 8 s of standing still, the previous program runs again. A program that crashes before it can count its starts is not caught: that needs the header J120.

The CRC protects against damage, not against forgery. Whoever controls the deck's computer can install any program that carries the right name.

The RP2040 has no such subsystem. It answers ENTER_LOADER and appears as the drive `RPI-RP2`, which takes a UF2 file. The loader is in its ROM and cannot be overwritten.

## Error handling

| Where | What happens |
| --- | --- |
| Bytes on the link | COBS resynchronises at the next 0x00. A bad CRC, version, length or field value is counted (CRC or framing error) and the frame is dropped. A sequence gap is counted as lost frames. |
| Timing | A link with no valid frame for 1.5 s is **stale**: last values are shown dimmed, never as zero. A clock reset ends the epoch and data waits for the next HELLO. |
| Before a SET | The host checks the field is reported, writable and, for setpoints and frequency, inside the reported range and step. Otherwise nothing is sent and the reason is shown. |
| The controller's answer | ACK 0 ok, 1 unsupported (unknown command, subsystem or read-only field), 2 invalid (out of range, off the step, bad length), 3 busy, 4 unsafe (for example switching a DC output on while protection is latched). The UI shows the refusal and keeps the controller's reported value. |
| No answer | A request without an ACK after **1 s** is shown as "no answer". The host does not retry on its own; the person decides. |
| Reboot | A HELLO with a new boot id voids every STATE value the old boot reported. The host asks again with GET_STATE. |
| Link loss | The host never re-sends a SET after a reconnect. While a DC output is reported on, the host sends a PING at least every 250 ms; the controller switches the output off when no valid host frame has arrived for 1 s, latches protection bit 5, and leaves the output off after a reconnect (P-06). The host shows OUTPUT STATE UNKNOWN while the link is not live and the last report said on. |
| Switching a DC output on | Needs two presses in the UI: arm, then confirm within 5 s, showing the setpoint and the current limit. The encoder dial never changes a supply setpoint. |

## Session rules

1. **Epochs.** A controller sends HELLO first after boot, then every 5 seconds and in answer to GET_HELLO. A HELLO with a new `boot_id` (random per boot) starts a new epoch. Device time is only comparable within one epoch. Data frames received before any HELLO are counted as unsynced and discarded.
2. **Sequence.** Within an epoch, a forward jump of *n* in `seq` means *n − 1* frames were lost on the link. A repeated or older `seq` is counted as out of order and discarded.
3. **Tick wrap versus clock reset.** `ticks` going backwards from the top quarter of the u32 range to the bottom quarter is a wrap, and the host extends the clock by 2³². Any other backward jump is a clock reset: the host ends the epoch and holds data until the next HELLO. At 1 MHz the counter wraps every 71.6 minutes, so a heartbeat every 500 ms keeps wraps unambiguous.
4. **Heartbeat.** A controller sends HEARTBEAT at least every 500 ms. `dropped` counts frames the controller could not queue since boot.
5. **Health.** The host marks a link **stale** after 1.5 s without a valid frame. A stale link shows its last values as not current. The host never substitutes demo data or zeros.
6. **Requests.** Every REQUEST carries a fresh correlation id and expects an ACK within 1 s; see *Error handling*. The host does not retry by itself and never repeats a command after a reconnect. When the link drops, a controller returns its outputs to a safe idle state on its own.

## Time alignment

The host records its own monotonic receive time for every chunk of bytes, as close to the read as possible, separately from the device time.

Within an epoch, device ticks convert to microseconds. The host estimates the offset to its own clock as the smallest observed `host_rx − device_time`, which comes from the least-delayed frame. An aligned time is `device_time + offset`. The spread is the largest observed delay above that floor, and the UI shows it as the alignment uncertainty. With the simulator and a 20 ms reader loop it reads about ±20 ms.

Limits of this draft:
- clock drift between controller and host is not corrected (a 50 ppm crystal drifts about 3 ms per minute);
- the offset is never re-estimated within an epoch, so a long session can accumulate error.

A sliding-window estimate is planned with the first real hardware. Two events that line up in aligned time are a lead to investigate, not evidence of cause.

## Golden vectors

Wire bytes in hex, delimiter included. Firmware must produce these bytes exactly for the same field values.

| Frame | Bytes |
| --- | --- |
| HELLO, seq 0, ticks 0: simulator, hw_rev 3, firmware 0.1.0, boot_id 0x12345678, tick_hz 1 000 000, capabilities 0x3 | `03 01 01 01 01 01 01 01 03 7f 03 02 01 01 08 78 56 34 12 40 42 0f 02 03 01 01 03 77 44 00` |
| SAMPLE, seq 1, ticks 100 000: channel 0, µV, valid, synthetic, 3 300 000 | `04 01 10 01 04 a0 86 01 01 02 01 05 03 a0 5a 32 03 e2 62 00` |
| REPORT, seq 2, ticks 1 400 000: link 0, missed, node_seq unknown | `04 01 11 02 04 c0 5c 15 01 01 05 ff ff 55 23 00` |
| STATE, seq 3, ticks 1 500 000: DC supply, VOLTAGE_SET, writable, 5 000 000 µV | `04 01 12 03 04 60 e3 16 04 01 02 01 04 40 4b 4c 03 19 ae 00` |
| CAN, seq 4, ticks 1 600 000: 0x123 with AB 00, then a remote request of length 8 for 29-bit 0x18DA10F1 | `04 01 13 04 01 03 6a 18 03 23 01 01 03 02 ab 08 f1 10 da d8 08 6f 02 00` |

The STATE and CAN vectors were computed by an independent Python implementation of CRC-16/CCITT-FALSE and COBS, which reproduces the SAMPLE vector above byte for byte, and is checked in both the `no_std` crate and the host tests.

Worked decode of the SAMPLE:
- **COBS blocks:** `04 [01 10 01]` `04 [a0 86 01]` `01 []` `02 [01]` `05 [03 a0 5a 32]` `03 [e2 62]`, then the delimiter.
- **Decoded body:** `01 10 01 00 a0 86 01 00 00 01 00 03 a0 5a 32 00 e2 62`.
- **Fields:** version 1, type 0x10, seq 1, ticks 0x000186a0, channel 0, unit 1, quality 0, calibration 3, value 0x00325aa0, CRC 0x62e2.

The same tests also cover:
- published COBS reference vectors;
- byte-at-a-time and concatenated delivery, and idle delimiters;
- a corrupted frame between two good ones;
- 5 000 bytes of garbage without a delimiter;
- short frames, a wrong version, and a bad length or outcome;
- the largest payload;
- sequence wrap, duplicates and stale frames;
- tick wrap and clock reset;
- reboot with a new boot id;
- stale-link timing.

## Transport decisions

These were reviewed in the software session from the P03 pin map, the design notes and the controller datasheets, because Codex was not available. Each one still needs the bench check in the last column. Codex can overturn any of them.

| ID | Decision | Basis | Still to verify on the bench |
| --- | --- | --- | --- |
| P-01 | ESP32 link: ESP32 UART2 with **RX on IO16 and TX on IO17**. Wiring: R76S CON7 pin 4 (UART6_TX) → ESP32 IO16, ESP32 IO17 → CON7 pin 6 (UART6_RX), and GND to CON7 pin 8. Settings: 8N1, **no hardware flow control**. Bring-up at **115 200 baud**, then **921 600 baud** once the error counters stay at zero for ten minutes. Linux device: `/dev/ttyS6`. | **R76S side, from the [FriendlyELEC wiki](https://wiki.friendlyelec.com/wiki/index.php/NanoPi_R76S):** UART6 is enabled by default as `/dev/ttyS6`. It comes out on CON7, the 8-pin 0.5 mm FPC GPIO connector, as UART6_TX_M0 on pin 4 and UART6_RX_M0 on pin 6, at 3.3 V through 22 Ω series resistors. The Linux console uses UART0 on the separate 3-pin debug header at 1 500 000 baud, so it does not clash. **ESP32 side:** the P03 pin map has TX and RX only, no RTS or CTS. IO16 and IO17 are free on the WROOM-32U (they are taken by PSRAM only on WROVER modules) and are not strapping pins. The ESP32 boot log goes to UART0, not to this link. A SAMPLE frame is 20 bytes on the wire, so 115 200 baud carries about 570 frames per second and 921 600 baud about 4 600. Loss is detected by sequence and CRC, so occasional overruns are visible, not silent. | An FPC breakout or cable for the 0.5 mm, 8-pin CON7 (a mechanical item for the enclosure). Loopback on `/dev/ttyS6` with pins 4 and 6 joined, then the link to the ESP32 with the error counters at zero. CON7 pin 1 supplies 3.3 V shared with the eMMC, SD card and M.2 slot, limited to 300 mA, so do not power the ESP32 from it. |
| P-02 | RP2040 resource plan. Hardware UART0 on GP0/1 for RS232 and UART1 on GP4/5 for RS485. **PIO0:** I²S for amplifier and microphone, in one program. **PIO1:** GPS receive on GP14, RFID receive on GP15, infrared receive on GP7 and the infrared LED with its carrier on GP29. **GPIO interrupts** for the EC11 on GP12/13, not PIO. ADC for the joystick on GP26/27. USB uses the native controller with TinyUSB, not PIO. | GP14 and GP15 are not UART receive pins on the RP2040, so they need PIO. Each PIO block has four state machines and 32 instruction words. The common PIO quadrature program must load at address 0 and takes most of a block's instruction memory, so the slow mechanical encoder is better on interrupts. That leaves five of eight state machines used and room to spare. | A ten-minute run with audio, IR, GPS, RFID, RS232/RS485 and USB HID + CDC together, logging dropped frames and USB resets (the shared-interfaces test in [design.md](design.md#validation-plan)). Whether GP29 is reachable on the RP2040-Zero board in hand. |
| P-03 | Both controllers count ticks at **1 MHz**: `time_us_32()` on the RP2040 and the low 32 bits of `esp_timer_get_time()` on the ESP32. HELLO reports `tick_hz = 1 000 000`. | Both SDKs provide a free-running 64-bit microsecond timer from boot. The low 32 bits wrap every 71.6 minutes, which the session rules handle. | None for the format. Crystal drift is measured when the first real capture is aligned. |
| P-04 | **No input events on CDC.** The panel's inputs use the HID mapping in the table under *Scope*. | A detent or click must arrive exactly once. Linux treats HID input natively, so it also works outside MV-DECK ZERO. | The EC11 type: 20 detents with 20 pulses, or 30 detents with 15 pulses. The firmware divides quadrature edges by 4 or 2 per detent, set after counting 100 known detents. |
| P-05 | The panel's **FN key (F13) opens the launcher** from anywhere. Esc goes back one level, and from an application to the launcher. | FN had no action. A dedicated home key keeps the five-way pad free for moving between tiles. | None beyond B2 (each key once). |
| P-06 | **DC output link watchdog.** While a DC supply output is on, the host sends a frame (a PING) at least every **250 ms**. The controller switches the output off (TPS55289 MODE register, OE = 0) when no valid host frame arrives for **1 000 ms**, latches PROTECTION bit 5 (link lost) and reports it. A reconnect leaves the output off; the person clears protection and switches on again with the two-step confirmation. The output is off at boot and after any reset. If the off cannot be read back from the converter, FAULT is latched and the host shows the output state as unknown. | Codex's HW-08 answer. The firmware rules live in `firmware/drivers/src/outputs.rs` and are tested on the host; the simulator follows the same rule. | Revision A1 cannot guarantee the off if the ESP32 hangs or the I²C bus fails: the converter keeps its last setting. An independent hardware shutdown is planned for A2. Until then the firmware is built with the output locked (`dc-output-unlocked` off). |
| P-07 | **RF output link watchdog.** The same rule as P-06 for the RF generator's output: a host frame at least every 250 ms, off after 1 000 ms without one. Nothing latches; the output stays off until it is asked for again. | An unattended transmitter must stop by itself. The host sends the keepalive for either output. | Same limit as P-06: firmware cannot act if the controller hangs, so the synthesiser's enable line should default to off in hardware (HW-30). |
| P-08 | **Tone watchdog.** The panel's tone stops after 1 000 ms without a valid host frame, and the host sends one at least every 250 ms while it sounds. | A program that crashes must not leave the deck beeping, and a stuck tone would report a contact that is no longer there. | Check B23. |
| P-09 | **FM transmitter.** The same rule as P-07: a host frame at least every 250 ms, off after 1 000 ms without one. Every start needs the person's confirmation that the transmitter is inside a closed shielded box. | Every level of the module can be above the 50 nW allowed without a licence (ERC/REC 70-03 Annex 13, EN 301 357), and the deck cannot know what its antenna radiates. |
| P-10 | **Dark screen.** The screen stays switched off only while the host sends a frame at least every 250 ms; after 3 000 ms without one it comes on again. | A dark screen looks like a dead deck, and a program that crashed must not leave one behind. | Bench check B38 |

## Change log

| Version | Date | Change |
| --- | --- | --- |
| draft 0.1, wire 1 | 21 Dec 2026 | First draft with reference codec, session rules, simulator and golden vectors. |
| draft 0.2, wire 1 | 21 Dec 2026 | Transport decisions P-01 to P-04 and the panel HID mapping. No change on the wire. |
| draft 0.3, wire 1 | 21 Dec 2026 | P-01 confirmed against the R76S wiki: UART6 on CON7 pins 4 and 6, `/dev/ttyS6`. Corrected the ESP32 direction to IO16 RX and IO17 TX, which matches the P03 nets. |
| draft 0.4, wire 1 | 21 Dec 2026 | Capability bits, the DEGRADED heartbeat flag and log levels. The codec moved to the shared `no_std` crate. No change on the wire. |
| draft 0.5, wire 1 | 21 Dec 2026 | Channel 3, shunt voltage in µV. A new channel number only: older receivers ignore it. |
| draft 0.6, wire 1 | 21 Dec 2026 | STATE message (0x12), SET and GET_STATE commands, DC supply and generator subsystems described by the device, capability bits 4 and 5, channels 4, 5, 8 and 9, unit 5, the error-handling table, FN as home (P-05). Additive: older receivers count STATE as an unknown type and ignore it. |
| draft 0.7, wire 1 | 21 Dec 2026 | Generator fields PHASE, AMPLITUDE and OFFSET (HW-07), PROTECTION bit 5 link lost, and the DC output link watchdog P-06 (HW-08). Additive. |
| draft 0.8, wire 1 | 22 Dec 2026 | RF generator (subsystem 3, capability bit 6, watchdog P-07) and multimeter (subsystem 4, bit 7, channel 10, units 6 to 8), and PROTECTION bit 6, safety cut-off. Additive. |
| draft 0.9, wire 1 | 22 Dec 2026 | Modules (subsystem 5, capability bit 8). Additive. |
| draft 0.10, wire 1 | 23 Dec 2026 | CAN message (0x13), CAN listener (subsystem 6, capability bit 9). Additive: older receivers count the message as an unknown type and ignore it. |
| draft 0.11, wire 1 | 23 Dec 2026 | Battery and power board (subsystem 7, capability bit 10, channels 6 and 7, module 18). Additive. |
| draft 0.12, wire 1 | 23 Dec 2026 | Multimeter STATUS and OPEN_READS (subsystem 4, fields 0x02 and 0x12). Additive. |
| draft 0.13, wire 1 | 23 Dec 2026 | Multimeter RANGE (subsystem 4, field 0x03), so that each range can have its own calibration. Additive. |
| draft 0.14, wire 1 | 23 Dec 2026 | PACKET and LEVELS messages (0x14, 0x15), LoRa, CC1101 and nRF24 receivers (subsystems 8 to 10, capability bit 11). Additive: older receivers count the messages as unknown types and ignore them. |
| draft 0.15, wire 1 | 23 Dec 2026 | TRANSMIT command (0x12), radio fields ARMED, SENT, AIR_LEFT, POWER, POWER_PERCENT and RULE, and PACKET flag bit 1, sent by this deck. Additive: a controller that cannot send leaves the fields out. |
| draft 0.16, wire 1 | 23 Dec 2026 | Panel speaker (subsystem 11, capability bit 12, watchdog P-08). Additive. |
| draft 0.17, wire 1 | 23 Dec 2026 | MOTION message (0x16) with all six axes of the motion sensor, capability bit 13. Additive: older receivers count the message as an unknown type and ignore it. |
| draft 0.18, wire 1 | 23 Dec 2026 | FM transmitter (subsystem 12, capability bit 14, watchdog P-09, module 19). Additive. |
| draft 0.19, wire 1 | 24 Dec 2026 | Clock (subsystem 13, capability bit 15). Additive. |
| draft 0.20, wire 1 | 24 Dec 2026 | INFRARED message (0x17), SEND_INFRARED command (0x13), infrared (subsystem 14, capability bit 16). Additive. |
| draft 0.21, wire 1 | 24 Dec 2026 | TAG and TAG_MEMORY messages (0x18, 0x19), NFC reader (subsystem 15, capability bit 17). Additive. |
| draft 0.22, wire 1 | 24 Dec 2026 | Sample channels 11 and 12: what the infrared thermometer sees, for a perfectly black surface, and its own temperature, both in m°C. Additive. |
| draft 0.23, wire 1 | 24 Dec 2026 | POWER_MAX (0x16) of the DC supply, and the refusal of settings that the battery cannot carry. Additive. |
| draft 0.24, wire 1 | 24 Dec 2026 | CHARGER (0x05) of the power subsystem: why the battery charges slowly or not at all. Additive. |
| draft 0.25, wire 1 | 24 Dec 2026 | New programs: commands 0x14 to 0x18, subsystem 16, capability bits 18 and 19. Additive. |
| draft 0.26, wire 1 | 24 Dec 2026 | SCREEN (0x06) of the power subsystem and P-10. Additive. |
| draft 0.27, wire 1 | 24 Dec 2026 | VIBRATE (0x19), subsystem 17 and capability bit 20 for the vibration motor. Additive. |
| draft 0.28, wire 1 | 24 Dec 2026 | Running lights: subsystem 18 and capability bit 21. Additive. |
