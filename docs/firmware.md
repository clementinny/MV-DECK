# MV-DECK ZERO · Controller firmware

**Status: M3 skeletons. Both images build for the real targets in CI. Neither has run on hardware yet.** Nothing here claims a physical result until the bench checklist below records one.

Both controllers are written in Rust and link the same [wire-format crate](../protocol/) as the Linux tools, so the bytes on the wire come from one implementation. The format and the transport decisions are in [protocol.md](protocol.md).

| Controller | Folder | Toolchain | Image |
| --- | --- | --- | --- |
| U14 RP2040-Zero, panel | [`firmware/panel-rp2040`](../firmware/panel-rp2040/) | stable Rust, `thumbv6m-none-eabi`, [Embassy](https://embassy.dev) | about 44 KB, UF2 |
| U20 ESP32-WROOM-32UE, radio and sensors | [`firmware/sensor-esp32`](../firmware/sensor-esp32/) | esp-rs Xtensa Rust 1.100.0.0, Espressif GCC 16.2.0 linker, [esp-hal](https://github.com/esp-rs/esp-hal) 1.3 | `espflash save-image` produces a 189 KB application image |

The panel's input logic (debounce, quadrature, joystick curve, HID reports) is a separate dependency-free crate, [`firmware/panel-logic`](../firmware/panel-logic/), so it is unit-tested on a workstation.

## Panel controller (RP2040)

**What it does:**
- Enumerates as one composite USB device: HID keyboard, HID mouse and five serial ports. The mapping is in [protocol.md](protocol.md#scope).
- Polls the MCP23017 on GP2/GP3 every 5 ms and accepts a change after two agreeing samples.
- Decodes the EC11 on GP12/GP13 by interrupt. Four edges make one detent until the bench count says otherwise.
- Reads the joystick on GP26/GP27, calibrating its centre at boot (do not touch the stick while it starts), with a dead zone and a quadratic speed curve. The push on GP28 is the left mouse button.
- **Hears and sends infrared remote controls** (subsystem 14): the HX1838 on GP7 in steps of 10 µs, only while the computer asks for it, and the TSAL6200 on GP29. A state machine makes the carrier, lit for a third of each period, and counts its periods, so a busy or stopped processor cannot leave the LED on. No mark is longer than 30 ms.
- **Passes four lines through as USB serial ports:** RS232 (GP0/GP1), RS485 (GP4/GP5, driver on GP6), and the GPS and tag reader, which only talk (GP14, GP15, fixed at 9600 baud 8N1). RS232 and RS485 take 300 to 1 000 000 baud, 5 to 8 bits, no, odd or even parity. Other settings leave the port closed, and a LOG says so.
- On the first CDC port it sends HELLO (device 1, capabilities HID input and status), a HEARTBEAT every 500 ms and an ACK to PING and GET_HELLO.
- With the build feature `speaker`, it is a USB sound card as well: the MAX98357A amplifier (GP8, GP9, GP11) and the INMP441 microphone (GP10, same clocks), 48 kHz, 16 bit, mono. Linux and Windows know it without a driver; volume is set there. The second core does nothing but sound, and its clock follows the computer's. The multimeter's continuity tone, 2 kHz, is mixed in; the host switches it with SET on subsystem 11. The clocks run only while something plays or records. Nothing leaves louder than a tenth of full scale, about 30 mW, until the speaker's rating is known. The microphone has 24 dB of gain.

**Safety behaviour:**
- If the MCP23017 stops answering, every key and button is released immediately. A LOG frame says why, and HEARTBEAT carries the DEGRADED flag until the expander answers again.
- A watchdog restarts the controller if the input loop stalls for one second. USB then disappears, and Linux releases anything still held.
- A serial port works only while a program holds it open. Closed, the RS232 output rests at its idle level and the RS485 driver is off. The RS485 driver is on only while bytes go out.
- For 20 ms after a port opens, received data is dropped. Until a program has set the terminal mode, Linux would echo that data onto the line.
- Overruns, framing and parity errors and breaks are counted and reported in a LOG, at most every five seconds.
- The tone stops by itself after one second without a frame from the host.
- HID writes time out after 20 ms, so a host that is not reading cannot freeze the panel.

**Interfaces:** 0 keyboard, 1 mouse, 2 controller link, 4 RS232, 6 RS485, 8 GPS, 10 tag reader; with `speaker` also 12 to 14, the sound card. They are defined once, in the `panel_usb` module of [`protocol`](../protocol/src/lib.rs). The Debian package adds a udev rule that names them `/dev/mv-deck-rs232` and so on, and keeps ModemManager from writing to them.

**USB identity:** VID 0x1209, PID 0x0001, the pid.codes test pair. It must be replaced before any unit leaves the bench.

Every CI run publishes the image as the `mv-deck-panel-uf2` artifact, so building is optional. To build and flash it yourself:

```sh
rustup target add thumbv6m-none-eabi
cd firmware/panel-rp2040
cargo build --release
python3 ../../tools/uf2.py target/thumbv6m-none-eabi/release/mv-deck-panel mv-deck-panel.uf2
```

The feature `speaker` is off by default, and so it is in the published image: build with `--features speaker` for checks B23 and B28. Without it the panel is no sound card and does not report a speaker, and the computer's sound output plays the tone.

The first time, hold **BOOT** on the RP2040-Zero while plugging it in. It appears as a drive named `RPI-RP2`. Copy `mv-deck-panel.uf2` onto it; the board restarts by itself.

## Radio and sensor controller (ESP32)

**What it does:**
- Talks to the NanoPi on UART2: RX on IO16, TX on IO17, 115 200 baud 8N1, no flow control.
- Sends HELLO (device 2, capabilities status and samples) at boot and every 5 s, and a HEARTBEAT every 500 ms. It answers PING and GET_HELLO with an ACK.
- On the TCA9548A (IO21/IO22, 100 kHz), it selects exactly one channel per transaction and deselects afterwards.
- Identifies the INA226 on channel 1 by its manufacturer ID (0x5449) and die ID (0x2260). It then sends the bus voltage as SAMPLE channel 0 and the signed shunt voltage (2.5 µV per step) as SAMPLE channel 3, every 100 ms, both marked **uncalibrated**. The firmware does not know the shunt resistor; the desktop app turns channel 3 into current once the resistance is entered in Settings.
- Looks for MVZ-PWR on channel 1: the battery meter at 0x40 and a BQ25798 charger at 0x6B that names itself. While both answer it sends the battery's voltage and current (SAMPLE channels 6 and 7, 10 mΩ shunt) twice a second and the charger's state (subsystem 7). The charger is only read. On request, and only then, it raises PWR_OFF through the expander at 0x21 after the delay it was given, which switches the whole deck off.
- Initialises the VL53L0X on channel 7 after checking its model ID register (0xEE), which replaces the address-only check in `PresenceCheck`. It then ranges every 200 ms and sends SAMPLE channel 2 in µm. A range is marked valid only when the device reports range status 11 and is below 8190 mm; anything else is sent as out of range. Each single-shot range blocks the loop for about 33 ms.
- Finds an MPU6050 or MPU6500 (also an MPU9250 or 9255, without its compass) on channel 3 by its WHO_AM_I register, sets it to ±4 g and ±500 °/s with a 10 Hz filter, and sends all six axes as one MOTION message every 50 ms. A sensor that restarted reads zero everywhere; it is then set up again. An unknown part is only asked its name.
- Reads a DS3231 on channel 2 and sends its time as every second begins. A clock that had stopped is reported as lost until it is set. The clock keeps UTC.
- Reads NFC tags with a PN532 on channel 6, only while the host asks for it, four looks a second. The field is on only during a look. It sends the number of every ISO 14443 A tag, and the message on Type 2 tags (NTAG, Ultralight), which anyone may read. It has no keys, tries none and never writes. Without a host frame for 1 s it stops.
- Reads an MLX90614 on channel 7, beside the distance sensor, four times a second, with the check of every answer. It sends what the chip sees and the chip's own temperature (channels 11 and 12); the host corrects for the surface. The chip's memory is never written. If its emissivity is not the maker's, a LOG says so.
- Works out from the battery's meter, twice a second, how much the DC supply may give beside the rest of the deck (POWER_MAX). It refuses more, and switches the output off when the battery gives more than 2.23 A twice in a row. Without MVZ-PWR nothing is known and nothing is refused.
- Reads the charger's five status and two fault registers twice a second and reports the reasons as bits (CHARGER). Nothing is ever written to the charger.
- The driver is [`firmware/vl53l0x`](../firmware/vl53l0x/): a Rust port of the Pololu library (MIT), which is derived from ST's API (BSD-3-Clause), with both notices kept. It is tested on the host against a register-level model of the sensor.

**Cannot transmit unless built for it:** without the feature `radio-transmit` the three radios only receive. Every SPI command passes a [guard](../firmware/drivers/src/radio/guard.rs) that knows the commands listening needs and refuses all others, so no transmit command, transmit power or transmit buffer can reach a radio. TXEN (IO4), which would connect the antenna to the LoRa transmitter, is held low and no code can raise it. This build does not generate a waveform and does not change a DAC; the AD9833's select line rests high.

**On a fault:** if the mux stops answering, HEARTBEAT carries DEGRADED and a LOG says so. A panic restarts the chip, and the host sees a new boot id.

Build. These steps install the Xtensa toolchain without `espup`, which needs the GitHub API:

```sh
v=1.100.0.0
base=https://github.com/esp-rs/rust-build/releases/download/v$v
curl -sSfL $base/rust-$v-x86_64-unknown-linux-gnu.tar.xz | tar -xJ
curl -sSfL $base/rust-src-$v.tar.xz | tar -xJ
for d in rust-nightly-x86_64-unknown-linux-gnu rust-src-nightly; do
  bash $d/install.sh --destdir=$HOME/.rustup/toolchains/esp --prefix="" --without=rust-docs-json-preview,rust-docs
done
curl -sSfL https://github.com/espressif/crosstool-NG/releases/download/esp-16.2.0_20261109/xtensa-esp-elf-16.2.0_20261109-x86_64-linux-gnu.tar.xz | tar -xJ -C $HOME/.espressif
export PATH=$HOME/.espressif/xtensa-esp-elf/bin:$PATH
cd firmware/sensor-esp32
cargo build --release
```

On Windows, `espup install --targets esp32` does the same; it may need a `GITHUB_TOKEN` if the API rate limit is hit.

Flash through the development board's own USB serial port:

```sh
cargo install espflash --locked
espflash flash --monitor --chip esp32 --flash-size 4mb --partition-table partitions.csv target/xtensa-esp32-none-elf/release/mv-deck-sensor
```

### Build features (ESP32)

| Feature | What it adds | Default |
| --- | --- | --- |
| *(none)* | Status, INA226, VL53L0X and TH06 samples, the motion sensor, and the check of every I²C module (subsystem 5): one module every 50 ms at boot and on request, by reading only. The multimeter (subsystem 4), once MVZ-DMM answers at 0x22, 0x44 and 0x49: its relay stays open in the voltage, current and power functions, and closes in the others only after the terminal was found free of a foreign voltage. The CAN listener (subsystem 6): the controller runs in listen-only mode, its output is connected to no pin and the transceiver's Rs line is left at its pull-up, so it cannot send. At its start it returns the control-line expander at 0x21 to rest, because that part keeps its outputs when only the program restarts. The LoRa radio, the CC1101 and the nRF24L01+ (subsystems 8 to 10): found by their identity or by registers that keep what was written, off until asked, then listening or scanning, and checked every second while in use. No output can be switched on. | yes |
| `generator` | AD9833 on SPI: frequency, phase and waveform (subsystem 2). Amplitude and offset are fixed by the module and reported as nominal values. MCLK assumed 25 MHz until the module is read (HW-07). | no |
| `dc-supply` | TPS55289 at 0x75 on the main I²C bus: setpoints, status and protection (subsystem 1), and the output's own INA226 when one identifies itself at 0x41 on mux channel 1. The output stays off; OUTPUT = 1 is refused as unsafe. While it is on, two readings in a row above the setting by 5 % or 0.3 V, whichever is more, switch it off and latch over-voltage; it has 2 s to settle after a change. The meter's alert limit follows the setting (10 % or 0.5 V above) and trips the cut-off latch by itself. The watchdog of the cut-off gets a pulse every 100 ms through the expander, as long as the converter answers and does what was asked. | no |
| `radio-transmit` | Lets LoRa, CC1101 and nRF24L01+ send single packets, one radio at a time, only after it was armed. The person chooses frequency and power; outside the licence-free limits every new setting has to be confirmed first, and emergency frequencies are never sent ([rules](protocol.md)). The power after every start is one number, `TRANSMIT_POWER_PERCENT` in [`protocol/src/transmit.rs`](../protocol/src/transmit.rs): 1 to 100, in per cent of the most the radio can do. It is 1; the app changes it until the next start. Only after B20. | no |
| `fm-transmit` | Lets an Si4713 module on mux channel 2 (connector J133, beside the clock, address 0x63) send FM from 76 to 107.9 MHz. **Only inside a closed shielded box.** Off at boot; every start needs the confirmation SHIELDED; off without a host frame for 1 s. The sound comes over a cable from the computer's sound output, not from the ESP32. RST of the module needs 10 kΩ to 3.3 V and 100 nF to ground, because no control line is free |
| `dc-output-unlocked` | Lets OUTPUT = 1 through, with the 1 s link watchdog (P-06). OUTPUT = 1 also needs a working output meter and cut-off (MVZ-PSU A3); losing either while on switches off and latches a fault. Only after the board has passed its [tests](hardware/bring-up.md) and B13. | no |
| `rf-generator` | The ADF4351 on SPI, with its latch, enable and lock lines on the expander at 0x21 (subsystem 3): any frequency from 35 to 4400 MHz in steps of 1 kHz, reached within 3.1 kHz, and four nominal levels, the weakest first. The output stays off; OUTPUT = 1 is refused as unsafe. | no |
| `rf-output-unlocked` | Lets OUTPUT = 1 through, on cables only. The part is tuned with its RF stage off and the stage follows last, also at every change. The output goes off without a host frame for 1 s, without lock for 0.5 s, or when the enable line is found low. It is reported as on until that line was read low, and switching off is tried again every 100 ms until then. Only after the resting levels of B22 have been measured. | no |

Example: `cargo build --release --features generator,dc-supply`. The driver code and the output rules are in [`firmware/drivers`](../firmware/drivers/), tested on the host with `cargo test`.

### Two places for the program

[`partitions.csv`](../firmware/sensor-esp32/partitions.csv) divides the 4 MB of flash into two places of 1.9 MB. The first programming has to use it, as below. After that, new programs arrive over the link: **Modules → Programs** in the application, [protocol](protocol.md#new-programs-subsystem-16). CI does this with the real program in Espressif's emulator: [`esp32_update_test.py`](../tools/esp32_update_test.py) installs a program, confirms it, sends a damaged one, and checks that an unconfirmed one is given back. A program that stops, one that crashes and a power cut half way were tried there by hand. **None of it has run on a real board** (B37).

The published bootloader does not go back by itself, so the program does: its first work at every start is to see whether it was started before without being confirmed.

**Chip revision:** the board's ESP32-WROOM-32UE has a chip of revision 3, which `esp-hal` supports. The program also accepts revision 1, so that it runs on the older ESP32-WROOM-32U development board; `esp-hal` does not support that one. The emulator can only imitate revision 3.

## Watching a link on the bench

[`linkmon`](../rust/linkmon.rs) decodes any link and prints one line per frame, followed by a summary of the link counters. Typical lines:

```
--- new epoch: Radio and sensor controller (ESP32) boot 4be1a07c
     0.512 s  seq     3  LOG 1 INA226 identified on channel 1
     0.600 s  seq     6  SAMPLE ch0 5.0213 V Valid Uncalibrated
     0.710 s  seq     8  SAMPLE ch2 312.0 mm Valid Uncalibrated
```

The example lines show the format, not a measurement.

```sh
cd rust
cargo build --release
stty -F /dev/ttyS6 115200 raw -echo      # ESP32 on the R76S UART6
target/release/linkmon /dev/ttyS6
target/release/linkmon /dev/ttyACM0      # panel CDC; no stty needed
target/release/simstream 15 | target/release/linkmon -   # no hardware
```

## Bench checklist

Record the board revision, firmware commit and date with each result. None of these has been done yet. The desktop app's **Bench tests** application walks through the same list, keeps each verdict with the link counters of that moment, and saves a report to send back.

| # | Check | Pass when |
| --- | --- | --- |
| B1 | RP2040 enumerates on Linux | `lsusb` shows 1209:0001. Keyboard, mouse and `/dev/ttyACM*` appear. `linkmon` shows HELLO, then a HEARTBEAT every 0.5 s. |
| B2 | Every panel key | Each of the 11 contacts produces exactly one press and one release in `evtest`, 50 presses each, with no duplicates. |
| B3 | Expander unplugged while a key is held | The key is released within 10 ms. `linkmon` shows the LOG and DEGRADED. After reconnection, keys work without a reset. |
| B4 | EC11 detents | 100 detents each way give 100 wheel notches each way. If not, set `EDGES_PER_DETENT` to 2. |
| B5 | Joystick | No drift at rest; full deflection moves the pointer at full speed in all four directions. Flip `INVERT_Y` if needed. |
| B6 | R76S UART6 loopback | CON7 pins 4 and 6 joined: bytes written to `/dev/ttyS6` read back unchanged. |
| B7 | ESP32 link | `linkmon /dev/ttyS6` shows HELLO, a HEARTBEAT every 0.5 s, and zero CRC and framing errors over 10 minutes. Then repeat at 921 600 baud. |
| B8 | Sensor identity and calibration | LOG lines report the INA226 identified and the VL53L0X initialised. The channel 0 voltage agrees with a multimeter within the INA226 bus accuracy before any correction. With a known load and the shunt value entered in Settings, the current agrees with a meter in series; record both errors. Then apply the one-point supply correction and check a second voltage. |
| B9 | Reboot | Resetting either controller produces a new epoch in `linkmon` and no stuck keys. |
| B10 | Distance | Matte target at 100, 300, 500 and 1000 mm, 20 readings each, with and without the enclosure mask: record the valid count and the median error. |
| B11 | TH06 identity and readings | LOG reports the TH06 on channel 0 with its device-type byte: record it. After 10 minutes in still air, temperature and humidity agree with a reference within the TH06 data sheet accuracy. |
| B12 | AD9833 waveforms | Built with `--features generator`. On an oscilloscope at the BNC, with no load: 1 kHz sine, triangle and square at the set frequency; a phase step moves the trace against a second channel. Record the oscillator found on the module and the measured levels. |
| B13 | TPS55289 registers, output locked | Only after the MVZ-PSU-A1 design checks. Built with `--features dc-supply`: LOG reports the converter found and the output confirmed off, setpoints are accepted, OUTPUT = 1 is refused as unsafe, and the output terminals stay at 0 V. |
| B14 | DC supply output meter | Before the R010 module is joined to the converter, so nothing can feed back into it. Pass current from an external current-limited source through the module into a load. LOG reports the INA226 at 0x41 on channel 1. Its voltage and current agree with a trusted meter; record both errors and the measured resistance of the shunt. |
| B15 | RS232 port | Join TXD and RXD at the RS232 connector. In Terminal choose RS232 and send text at 9600 and at 115200 baud, with each parity. Every text comes back unchanged, once. A scope shows the line at rest while the port is closed. |
| B16 | RS485 port | Connect a USB RS485 adapter to the RS485 connector. Exchange text both ways at 9600 and 115200 baud, then query a Modbus device. Nothing is lost in either direction. The direction signal goes low within 0.2 ms of the last stop bit, and stays low with the port closed. |
| B17 | CAN listener | Join two USB CAN adapters to each other and to the CAN connector, with 120 Ω at both ends. Send counted frames at 125, 500 and 1000 kbit/s and use **Find the bit rate** each time. Every bit rate is found and no frame is lost at 500 frames a second; record where LOST begins to climb. A scope on the transmitter input of the transceiver shows no edge, and the adapters report no error. |
| B18 | Battery and shutdown | With a bench supply of 7.4 V and a current limit of 2 A in place of the pack, and nothing on the DC output, start the app on the deck. Compare the battery voltage with a multimeter. Lower the supply to 6.55 V and wait for the countdown; then connect the charger, remove it, and let the countdown end. Voltage within 1 %, and the current has the right sign. The charger ends the countdown within 3 s. At zero Linux shuts down and closes its logs, and MVZ-PWR switches off about 10 s after Linux has stopped. A restart does not switch anything off. |
| B19 | Multimeter | With MVZ-DMM connected and its terminals free, open the Multimeter and go through every function. Then resistance: leads shorted, and 100 Ω, 10 kΩ and 1 MΩ of 0.1 %. Continuity with 20 Ω and 40 Ω. Last, 12 V from a supply limited to 0.05 A in resistance mode, then in DC voltage. LOG reports MVZ-DMM found. Open leads read about 1.5 V with a note. Resistance within 1 % before calibration, 3 % at 1 MΩ. Contact at 20 Ω and not at 40 Ω, within 0.1 s. With 12 V the relay does not close and the app says why; DC voltage reads it within 2 %. |
| B20 | Radio reception | Fit an antenna on every module. In Radio, open LoRa, CC1101 and nRF24 in turn. Send counted packets from a second module of each kind, 1 m away: LoRa SF7 at 868.1 MHz, 2-GFSK 38.4 kBaud with sync word D391 in the band of the CC1101 module, and 32 bytes to address MVDZ1 at 2476 MHz. Then use Scan while the sender repeats. A second SDR watches all three frequencies during the whole check. Every radio is ready within 5 s of start. At least 99 of 100 packets arrive with the right bytes, and Scan shows the peak within one step of the sender. Pulling a module's plug shows NOT FOUND within 6 s and the other two go on. The SDR sees nothing from the deck, and TXEN stays at 0 V. |
| B21 | Radio sending | Firmware built with `radio-transmit`. Every radio has its antenna and a second receiver of its kind stands 1 m away. In Radio, open **Transmit**, leave the power at 1 % and send ten messages with each radio. Repeat at the strongest power that shows no warning. Then set LoRa to 915 MHz, with a cable and a 30 dB attenuator to the SDR instead of its antenna. Then stop the program while a transmitter is on. An SDR watches throughout. Nothing is sent before the second press, nor at 915 MHz before that is allowed. The other receiver gets every message with the right bytes. The SDR sees each radio only on its own frequency and only while it sends, and stronger at the higher power. After the program stops, the transmitter is off within 1.5 s. |
| B22 | RF generator on cable | Cables only, no antenna anywhere. With the board unpowered, measure PDR to 3V3. Then power it with the output off and measure CE and PDR. Join AOUT+ to the SDR through 30 dB and 20 dB, with 50 Ω on AOUT−. Firmware built with `rf-output-unlocked`. In RF bench state the cable and both attenuators, and switch on 100, 433.92, 868.3 and 1500 MHz, each with all four levels. Then stop the program with the output on. Last, with the output on, take the 5 V away from the board. CE and PDR stay below 0.4 V at rest and while the ESP32 restarts. Every frequency locks, and the SDR sees it within 0.01 % and stronger at each higher level. Nothing is seen before the output is switched on or while a new frequency is set. After the program stops, the signal is gone within 1.5 s. Without 5 V, LOG says within 1 s that the ADF4351 does not lock, and the output is off. |
| B23 | Tone on the deck's speaker | Panel firmware built with `speaker`, MVZ-DMM connected, the volume of any other sound off. First measure the amplifier's supply current with the tone off. In Multimeter choose **Continuity** and touch the probes together 20 times, then hold them for 10 s. Record probe voltage and speaker with a scope. Turn the encoder and press keys during the tone. Last, stop the program while it sounds. The tone follows every touch within 100 ms and is clean, without clicks or gaps. At the end of the fade BCLK stops. No key press or detent is lost. After the program stops, the tone ends within 1.2 s. |
| B24 | GPS under open sky | Antenna fitted, sky side up, outdoors. In GPS press Start and wait up to 5 min. Compare the position with a map and the time with a radio clock. Walk 200 m around a block, then save the track and open it in a map program. Take the antenna off for 1 min and put it back. Then switch on the RF generator on cable, the DC supply under load and the radios, one after another, and watch the signals. Sentences are readable at 9600 baud and none fails its checksum. The position is within 10 m and the time within 1 s. The track follows the street. Without the antenna no position is shown. No other part of the deck lowers the signals by more than 3 dB. |
| B25 | Motion sensor and tilt | Before the MPU is connected, read the marking on its chip and write it down. Open Modules, then Tilt. Lay the deck on a surface checked with a good spirit level and press Set level. Turn it by half a turn on the same spot. Lift the right side, then the far edge; use Turn the picture 90° if the bubble goes the wrong way. Then stand it on the edge of a set square at 30°, 45° and 90°. Last, start Turned at 0, turn the deck once around on the table and leave it for 1 min. LOG names the part: WHO_AM_I 0x68 for an MPU6050, 0x70 for an MPU6500. After half a turn the tilt is below 0.5°. The bubble goes to the side that is lifted. The angles are within 1°. Force is 0.95 to 1.05 g at rest in every position. One turn reads 360° ± 10°, and in 1 min at rest it moves by less than 5°. |
| B26 | FM transmitter in its box | Firmware built with fm-transmit. Module and antenna inside the closed shielded box, an FM radio inside with it and a second one outside. Before the first start look at 76 to 108 MHz with the SDR: nothing new may be there. In FM transmitter choose 91.0 MHz and 1 %, play a song and confirm. Go up to 100 % step by step and listen outside each time. Speak into the microphone. Change the frequency while it transmits. Then pull the USB cable of the deck's link, and last let a song end by itself. LOG reports the Si4713. Nothing is sent before the confirmation. The radio inside plays song and voice cleanly and at the right frequency. Outside the box nothing is heard at any power; if something is, use only the power below. Without the link and at the end of the song the transmitter is off within 2 s. The deck's GPS, sensors and touch keep working while it transmits. |
| B27 | Clock without a network | Fit the clock's battery first; with a CR2032 the module's charging resistor must be off. Deck on the network: open Clock and wait 2 min. Then take the network away, switch the deck off, disconnect its battery and charger, wait 10 min and start it again. Compare with a radio clock. Leave it for two weeks and compare again. Last, take the clock's battery out for 1 min with the deck off, and start. With the network the clock is set by itself and agrees. After the start without a network the deck shows the right time within 2 s, and journalctl -u mv-deck-clock says it was set. After two weeks it is within 5 s. Without its battery the clock is shown as TIME LOST and the deck does not take its time. |
| B28 | The deck's speaker and microphone | Panel firmware built with speaker, after check B23. aplay -l and arecord -l name the panel controller. Choose it as output and input in the sound settings. Play music for 10 min in FM radio while turning the encoder, pressing keys and sending text over RS232. Measure the amplifier's supply current at the loudest passage. Record your voice from 0.5 m with arecord -f S16_LE -r 48000 -c 1 and listen to it. Then play and record at once, and pull and replug the USB cable while music plays. Music has no gap, click or change of pitch, and keys and serial ports lose nothing meanwhile. The peak at the speaker stays below a tenth of the amplifier's range. The voice is clear and not overdriven, and silence is below 1 % of full scale. Both directions work together. After replugging, sound works again without a restart. With nothing playing or recording the clocks stand still. |
| B29 | Infrared remote control | First measure the current through the infrared LED while a key repeats, and look at GP29 with a scope: off at rest, also during a reset. Open Remote control, make a remote and learn five keys from a TV remote at 10 cm, then one of an air conditioner. Send each to the device from 1, 3 and 5 m. Compare a learned signal with the remote's own on a scope. Let the lamp of the workshop shine on the receiver while learning. Then pull the USB cable while a key repeats. The LED is dark at rest and never on for longer than 30 ms, with at most 0.1 A. All keys are learned at the first or second press, and known kinds are named. The device obeys from 3 m. Lengths differ by less than 10 % from the remote's own. Light alone is never taken for a key. After the cable is pulled the LED is dark within a second. |
| B30 | Tag readers | Set the two switches of the PN532 to I2C first. Measure its current with reading off and on. In Tags press Start reading. Lay on: an NTAG with a link written by a phone, an empty one, an access card, a phone with NFC on, and a 125 kHz fob whose number is printed on it. Take each away and lay it on again ten times, also moving. Watch the readings of the other sensors meanwhile. Then take the PN532's cable off and put it back, and last pull the USB cable while it reads. LOG reports the PN532. Every tag is named within a second, and its number is always the same; only the phone's may change. The link is exactly what the phone wrote. The number of the fob agrees with the printed one. The current is noted for both states and is lower with reading off. The other sensors miss no reading. The module is found again within 10 s, and without the link the field is off within 2 s. |
| B31 | Infrared thermometer | Fit the MLX90614 and the distance sensor side by side with the Y cable at J139. Let the deck stand for 15 min. In Thermometer look at: a matt wall, water with ice in a dark mug while you stir, and hot water in the same mug with a contact thermometer in it, each from 5 cm and at 0.95. Then look at a resistor of 10 mm that takes 1 W, from 1 cm and from 10 cm, and at a shiny metal pot of hot water with and without matt tape. Watch the distance readings meanwhile. LOG reports the MLX90614 without a warning. Ice water reads 0 °C and hot water agrees with the contact thermometer, both within 2 °C. The wall agrees with the room within 2 °C. The resistor is found from 1 cm and reads much too low from 10 cm, as the size of the spot says. The pot reads right only on the tape. Neither the distance nor the thermometer misses readings. |
| B32 | Limits for the battery | On the deck with MVZ-PWR and a charged pack, after B14 and the battery test. Open Battery and compare voltage and current with a meter. Note the current at rest and with all processor cores busy (stress-ng --cpu 8), above 7.7 V and again below 7.5 V. Discharge to 7.4 V and keep the cores busy for 5 min. Then set the DC supply to 5 V and 1 A on a load of 5 ohm, and raise it to 9 V. Last, load the deck until the battery gives more than 2.3 A with the output on. Voltage and current agree with the meter within 2 %. Below 7.5 V the processor's top speed falls within 5 s and the current stays below 2.23 A; above 7.7 V it is back within 2 min. 9 V at 1 A is refused with the reason. With more than 2.23 A the DC output goes off by itself within 2 s and the deck stays on. The estimated time covers the time that a discharge really takes. |
| B33 | Current against voltage | On the deck with MVZ-PSU, after B6 and B20 and with the output unlocked. In I–V curve measure a resistor of 100 ohm and 1 W from 1 to 8 V at 100 mA, and compare with an ohmmeter. Then a red LED with 100 ohm in series from 1 to 5 V at 20 mA, right and wrong way round. Then a 12 V lamp at 300 mA. Then nothing, and last a wire across the output at 50 mA. During one sweep leave the screen, and during another pull the USB cable of the ESP32. Watch the output with an oscilloscope. For each current limit also note what the oscilloscope shows across a 1 ohm resistor when the wire is connected. The resistor agrees within 2 %. The LED begins near 1.8 V, and takes nothing the wrong way round. The sweep ends at the limit and never passes it by more than a short peak, which you note. The wire is named as a short circuit. The output is off within 1 s after every end, and the settings from before are back. |
| B34 | Link test | On the deck with one radio and its antenna, after B21. Let a second device send “node 1”, “node 2” and so on once a second, with the same frequency and modulation. In Link test count 100 packets from 5 m away. Switch the sender off for 10 s without restarting its count, then restart it. Start the GPS outside, walk away until packets are lost, and come back. Save the CSV. Repeat for the other radios you have. At 5 m fewer than 2 % are lost. The count on the sender minus the lost ones equals Arrived. The pause appears as lost packets, and the restart does not. On the map the signal gets weaker with the distance, and the way agrees with the real one. |
| B35 | Wi-Fi networks | On the deck with the M.2 module and its antennas, with FriendlyELEC's image. Open Wi-Fi and wait for the list. Compare it with a phone's list in the same place, and the channel of your own router with its settings page. Follow your own network and walk to another room and back. Switch Wi-Fi off in Linux, then on. Watch a ping to the router for 2 min with this screen open and 2 min with it closed. Your own network is listed with the right channel and marked IN USE. The signal falls with the distance and rises again. Switched off, the screen says so, and it recovers by itself. Note how many pings are lost or slow while it searches. |
| B36 | Charging | Only after the battery test, with its sensor on J2 and somebody beside the deck. Discharge to about 7.4 V. Open Battery and plug in, one after the other: a USB PD charger with 15 V, one with 9 V and a plain 5 V one. Compare the current with a meter in the battery's red wire. With the 15 V charger, put the sensor into a bag of ice water for 5 min, then back; unplug the sensor, then plug it in again. Last, charge until it is full. Each charger is recognised within 5 s, and the current agrees within 3 %. With 5 V the screen says that the charger is too weak or at its limit. In ice water and without the sensor charging stops and the screen says why; it goes on by itself afterwards. At the end it says FULL at 8.35 to 8.45 V, and the estimated time covered the real one. The pack stays below 45 °C. |
| B37 | New programs without a cable | Everything switched off and the battery above half. Note both versions in Modules, Programs. Install a newer program on the ESP32 and time it, then the older one again. Start once more and pull the power at about half. Then install the test program that stops at its start, and one that nobody confirms, with the application closed after the restart. Last, install the panel's program, and once more with BOOT held while plugging in. | Each good program runs and is kept, and its version is shown. Sending takes less than a minute. After the power cut, the stopped program and the unconfirmed one, the old version runs again within 2 min, without a cable. The screen and the computer stay on all the time. The panel comes back within 30 s and every key works. No output switches on at any restart. |
