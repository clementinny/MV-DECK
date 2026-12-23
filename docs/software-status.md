# MV-DECK ZERO · Software status

Maintained on the software branch. Hardware status is Codex's to publish (HW-29); it is not in this repository yet. Last updated 22 December 2026: M1 complete, M2 protocol and simulator, M3 firmware for both controllers, M4 serial source, session logs and VL53L0X ranging, M5 Debian packages for the NanoPi, M6 compare, report export and session replay, M7 paging through long files, M8 settings and calibration, M9 bring-up kit, M10 launcher, hardware abstraction layer and device applications (requested as "M2: launcher and apps"), M11 several links, sent-request logs and recorded playback, an RTL-SDR backend and a Romanian interface, M12 a guided bench checklist with reports, M13 real drivers for the AD9833, TPS55289 and TH06 with the DC output locked by default, and an interface redesign. Nothing has run on the target hardware yet.

The plan for the whole device, with open hardware decisions, is in [architecture.md](architecture.md). The status of every feature is in [inventory.md](inventory.md). This page keeps the evidence.

## Applications: what is real today

No application has been validated on real hardware yet. *Simulated* means that the simulator can feed it. *Firmware* means that code for the real parts exists and compiles.

| Application | Simulated | Firmware or Linux code for real parts | Hardware validated | Missing |
| --- | --- | --- | --- | --- |
| Device Manager | yes | yes, 18 modules, by reading only | no | Bench test with the modules |
| DC supply | yes | yes, output locked in the default build | no | MVZ-PSU, then its test |
| Multimeter | yes | yes | no | MVZ-DMM, then check B19 and calibration on the bench |
| Generator (AD9833) | yes | yes, `generator` build | no | Module test, clock of the module |
| RF bench (ADF4351) | yes | driver only, not wired into any firmware | no | Markings of the board. Generator and amplifier stay off |
| Spectrum (SDR) | yes, synthetic | yes, through librtlsdr | no | A receiver |
| Sensors | yes | distance, climate, supply voltage | no | Motion, clock, infrared thermometer |
| GPS | decoder reads recorded text | yes, through the panel firmware at 9600 baud | no | Speed of the real module |
| NFC, 125 kHz tags | no | presence check for the PN532 only | no | Firmware |
| LoRa, CC1101, nRF24L01+, listening | yes | yes | no | MVZ-MAIN, then check B20 |
| LoRa, CC1101, nRF24L01+, sending single packets | yes | build feature `radio-transmit` | no | B20, then check B21 |
| Serial terminal, Modbus, NMEA | yes | yes, for ports of the computer and the deck's RS232 and RS485 | no | MVZ-MAIN, then checks B15 and B16 |
| CAN, listening only | yes | yes | no | MVZ-MAIN, then check B17 |
| Battery and safe shutdown | yes | yes | no | MVZ-PWR, a tested pack, then check B18 |
| Audio, haptics, infrared | no | no | no | Firmware |
| Bluetooth | no | yes, through BlueZ | no | The wireless module and its driver |

## Working now

| Feature | Where | Evidence |
| --- | --- | --- |
| Desktop app at 1024 × 600, windowed or full screen, no hardware needed | [`desktop/`](../desktop/) | [Screenshots](../desktop/screenshots/), 130 tests |
| **Launcher** as the home screen: fourteen application entries, each with an honest status (SIMULATED, DEMO, NO CONTROLLER, SYNTHETIC…) and a live value only when one is streaming. Touch, five-way pad (arrows and OK), dial, Esc back, panel FN (F13) home from anywhere | `desktop/src/ui/home.rs`, `desktop/src/model.rs` | Model test for pad and dial; UI test opens apps by touch, pad, digits and FN |
| **Hardware abstraction layer**: `Transport` trait with `SimTransport` and `SerialTransport` driven by one worker loop; `Devices` service with reported STATE, sensor series, logs, requests with outcome and 1 s timeout, host-side checks against reported limits; `SpectrumSource` trait | [`rust/hal.rs`](../rust/hal.rs), `desktop/src/live.rs`, [hal.md](hal.md) | 6 HAL tests drive the simulator through deframer, session and `Devices`; the earlier pseudo-terminal tests now run through `SerialTransport` |
| **Protocol draft 0.8**: STATE message, SET and GET_STATE, DC supply and generator subsystems described by the device, channels 4, 5, 8, 9, error-handling rules | [protocol.md](protocol.md), [`protocol/`](../protocol/) | Golden STATE vector computed independently in Python; checked in the `no_std` crate and the host |
| **Simulated controller** answering SET and GET_STATE: synthetic DC supply (constant voltage and constant current into a load that switches between 10 Ω and 4 Ω), generator, distance, temperature and humidity, and an over-current trip | [`rust/sim.rs`](../rust/sim.rs) | HAL and UI end-to-end tests |
| **DC supply** application: measured voltage, current and power with their calibration label; output, regulation mode and protection as reported; setpoints in multiples of the reported step, only inside reported limits; output on only after arm and confirm; clear protection; 60 s trend | `desktop/src/ui/supply.rs` | UI test: 5 V and 1 A set, two-press switch-on, trip, clear, no refusals; a controller without a DC supply shows no controls |
| **Generator** application (AD9833), separate from the DC supply: waveforms the controller lists, frequency with step selection and the dial, output switch, a calculated shape preview labelled as such | `desktop/src/ui/generator.rs` | UI test: square, 4 kHz via buttons and dial, output on |
| **Sensors** application: every sample channel except those with their own app, with calibration, quality, age and a 60 s sparkline; unknown channels shown raw | `desktop/src/ui/sensors.rs` | UI test with synthetic distance, temperature, humidity |
| **Spectrum** application: synthetic sweeps with peak hold, peak readout and waterfall, three presets, pause; marked SYNTHETIC on the badge, plot and footer | `desktop/src/ui/spectrum.rs`, `SyntheticSpectrum` | Spectrum tests: bounded values, carrier at its frequency, presets only; UI test retunes and pauses |
| **Several controller links at once**: a main link plus up to three more (**Add** beside each port in Sources, or `--serial` given again). The DC supply and generator use whichever link reports them; Sensors and Diagnostics show every link | `desktop/src/ui/mod.rs`, `desktop/src/ui/sources.rs` | UI test: a pseudo-terminal controller without a supply as the main link and the simulator as an extra link; the supply app sets 1 V on the extra link and sends nothing to the main one |
| **Sent requests logged** beside the received bytes, as `tx-NNNN.bin` and `.idx` in the session folder; `linkmon --frames` decodes them | `rust/rawlog.rs`, `desktop/src/live.rs`, `rust/linkmon.rs` | UI test finds the exact SET bytes on disk |
| **Recorded sessions played back in every application** with their original timing: **Sources → Recorded session → Play…** or `--play DIR`. Labelled RECORDED, read-only: nothing is requested, automatically or by hand, and supply and generator show "settings as recorded" instead of controls | `RecordingTransport` in [`rust/hal.rs`](../rust/hal.rs) | HAL test plays a session back in time and refuses writes; UI test plays a logged supply session with no requests sent |
| **RTL-SDR spectrum** through librtlsdr loaded at run time, so the app builds and runs without it and says what is missing. 512-bin Hann-windowed FFT averaged over 16 blocks at 2.048 MS/s, automatic gain, levels uncalibrated dBFS. The tuner accepts or refuses a frequency; nothing about its range is assumed | [`sdr/`](../sdr/) (all `unsafe` FFI in one file), [`rust/dsp.rs`](../rust/dsp.rs), `desktop/src/sdr.rs` | FFT and estimator tests (a tone lands in its bin at the right level); worker test with a test tone and a refused tune; the real librtlsdr 2.0.1 loads here and reports no receiver; UI test falls back to synthetic and says why |
| **Doctor checks for the RTL-SDR**: librtlsdr present, and the DVB-T driver that would claim the receiver | [`rust/hostcheck.rs`](../rust/hostcheck.rs) | Test with a fake tree |
| **Romanian interface**: Settings → Language. English stays the default; about 480 strings translated, buttons shrink their font rather than overflow | `desktop/src/i18n.rs`, `desktop/src/i18n_ro.rs` | Every template keeps its placeholders; UI test renders every view in Romanian with every button on screen, and reads the language back after a restart |
| **Interface redesign** at Vasi's request, replacing the earlier neon look: a slanted application list with a stage showing the selected application's real data, a near-monochrome graphite and bone palette where colour only marks data and alarms, light condensed type, a start-up plate, shutter transitions, a beam of light from the selected entry into the stage, and a header tear on new link errors. Values are never animated. Motion can be turned off (`motion = off`) | `desktop/src/ui/plate.rs`, `home.rs`, `stage.rs`, `desktop/src/theme.rs` | 94 desktop tests, including: the stage shows no figure without a source, traces scale correctly, names decode to the exact text. Frame rate on the NanoPi and legibility on the 7" panel are not measured yet |
| **RF bench** (M24): generator control, stepped sweep and a component tester that compares a part with a reference cable. A sweep first measures the receiver's floor, switches the output off when it ends for any reason, and refuses a comparison when any setting changed. The path guard keeps the nominal level at the receiver at or below −20 dBm. With hardware it uses the RTL-SDR at a fixed gain | [`rust/rf.rs`](../rust/rf.rs), `desktop/src/rfbench.rs`, `desktop/src/ui/rf.rs`, [`adf4351.rs`](../firmware/drivers/src/adf4351.rs) | Engine tests: a 20 MHz filter is measured within 1.5 MHz and 0.3 dB, a silent generator ends the sweep, loss into the floor is reported. UI test: the output stays locked until cable and attenuation are stated, leaving the bench switches it off, a full cable-and-part measurement. Driver: every 7.9 MHz-step frequency within 3.1 kHz. **Simulator only; no firmware drives the ADF4351 yet, and the RTL-SDR path has never run.** |
| **Multimeter** application (M17): eight functions as the controller offers them, statistics that ignore open and overloaded readings, hold, trend, CSV | [`rust/meter.rs`](../rust/meter.rs), `desktop/src/ui/meter.rs` | Unit tests; UI test measures, holds, exports and changes function. **Simulator only.** |
| **DC supply output meter**: the `dc-supply` firmware reads an INA226 at 0x41 when one identifies itself, and sends channels 8 and 9 marked uncalibrated. One INA226 driver now serves every address | [`ina226.rs`](../firmware/drivers/src/ina226.rs), `firmware/sensor-esp32` | Host tests; built for the ESP32. **Not run on hardware** (B14) |
| **Guard of the DC output** for MVZ-PSU A3: watchdog pulses, latch reset and status through the expander at 0x21, and an alert limit in the output meter that follows the setting. The output is refused without both | [`cutoff.rs`](../firmware/drivers/src/cutoff.rs), [`outputs.rs`](../firmware/drivers/src/outputs.rs), `firmware/sensor-esp32` | Host tests; all four builds compile. **Not run on hardware** |
| **Multimeter firmware** (M17): all eight functions on MVZ-DMM A2, with automatic ranges, the reference measured through the same converter, and the divider's load taken out. The relay refuses to close on a foreign voltage and opens when one appears | `firmware/drivers/src/dmm.rs`, `firmware/sensor-esp32` | Host tests against a model of the board and of the converter's timing: DC voltage within 0.2 % + 6 mV under 50 Hz hum, AC within 1 % at 50 Hz and 1.4 % at 60 Hz, resistance within 0.5 % to 1 MΩ, capacitance within 2 % from 100 nF to 1000 µF. These are the errors of the method with ideal parts, **not the accuracy of the meter**. Nothing has run on a board; readings are marked uncalibrated |
| **Multimeter calibration** (M17): a zero and up to six points per range against a trusted instrument, each with its date and the error left at it. Factors beyond ±10 % and zeros that are not zero are refused | [`rust/meter_cal.rs`](../rust/meter_cal.rs), `desktop/src/ui/meter_cal.rs` | Unit tests, and a UI test that takes a zero and a point, restarts and finds the correction again. Simulated readings are never corrected. **No real meter has been calibrated** |
| **Bluetooth** (M22): adapter, power, search and device list through BlueZ; `mv-deck-doctor` recognises the RTL8822CS, a missing driver, missing BlueZ and a blocked radio | `desktop/src/bluetooth.rs`, `desktop/src/ui/bluetooth.rs`, [`rust/hostcheck.rs`](../rust/hostcheck.rs) | Tests on busctl's own output; tried by hand with `busctl` and `bluetoothctl` against a stand-in BlueZ on a private bus. **No real adapter yet.** |
| **Safety cut-off and multimeter ranges**: PROTECTION bit 6 latches and cannot be cleared while its cause lasts; each multimeter function reports its range | `protocol/`, [`rust/sim.rs`](../rust/sim.rs), `firmware/drivers/src/outputs.rs` | Driver, simulator and UI tests. **Simulator only.** |
| **RMS calculation** for the multimeter's AC range: 200 ms by the clock, bias removed | `firmware/drivers/src/ads1115.rs` | Within 1 % at 50 and 60 Hz with the converter's rate 10 % off either way. Host test only; `dmm.rs` uses it |
| **Less drawing**: received data no longer redraws the screen by itself. Pages with moving charts run at 20 frames a second, CAN and Spectrum at 10, the others at 4 beside a link; a waiting request or a switched-on output keeps the pace at 20. The launcher's dust rests after 20 s without a touch or key. Sources reads the inventory once instead of in every frame | [`ui/mod.rs`](../desktop/src/ui/mod.rs), [`live.rs`](../desktop/src/live.rs) | On an x86-64 computer drawing in software, simulator running: 21–29 % of one core before and 4–6 % after on pages without charts, 31–38 % before and 22–27 % after on pages with 20 Hz charts, and 30 % before and 0 % after on a launcher left alone. Receive queues tested with a quarter second of 921 600 baud in 16-byte pieces. **Not measured on the board**, where the GPU draws |
| **Battery and safe shutdown** (M23): the ESP32 recognises MVZ-PWR and sends the battery's voltage and current. The app shows the voltage in the header, warns below 6.9 V, and after 10 s below 6.6 V switches the DC and RF outputs off and shuts Linux down 30 s later unless the charger is connected or the person asks for 2 more minutes. Below 6.35 V only 5 s remain. When Linux has stopped, a script asks the ESP32 to clear the power latch. A missing reading never counts as an empty battery, and a simulated battery or a deck on another computer's cable never switches a computer off | [`rust/battery.rs`](../rust/battery.rs), [`desktop/src/power.rs`](../desktop/src/power.rs), [`power.rs`](../firmware/drivers/src/power.rs), [`bq25798.rs`](../firmware/drivers/src/bq25798.rs), [`mv-deck-poweroff`](../desktop/packaging/mv-deck-poweroff) | Decision, delay, script and panel are tested on the computer; builds for the ESP32. **Never run on a board**: check B18. The voltages are provisional until the packs are tested. It works only while the app runs |
| **Radio reception** (M20): the ESP32 listens with the LoRa radio, the CC1101 and the nRF24L01+, or scans their bands, and by default cannot transmit: a guard refuses every command that listening does not need. The app lists the packets with strength, text or hexadecimal, draws the scan, listens where a peak is touched and exports CSV | [`firmware/drivers/src/radio/`](../firmware/drivers/src/radio/), [`radios.rs`](../firmware/sensor-esp32/src/radios.rs), [`rust/radio.rs`](../rust/radio.rs), [`ui/radio.rs`](../desktop/src/ui/radio.rs) | Builds for the ESP32. The drivers run on the computer against models of the three chips written from their data sheets, including one that vanishes and one that reads zeros; the page is tested on made-up nodes. **Never heard a real signal**: check B20 |
| **Radio sending** (M20): one packet at a time, after two presses, in the bands and with the power and time on the air that need no licence. Starts at 1 % of the permitted power; the app sets 1 to 100 % and shows the nominal dBm and mW. The RF bench takes any typed frequency from 35 to 4400 MHz and shows its levels in dBm and mW | [`transmit.rs`](../protocol/src/transmit.rs), [`send.rs`](../firmware/drivers/src/radio/send.rs), [`ui/radio.rs`](../desktop/src/ui/radio.rs), [`ui/rf.rs`](../desktop/src/ui/rf.rs) | Builds for the ESP32 with `radio-transmit`. Tested on models of the chips and in the simulator. **Never sent a real signal; power not measured**: check B21 |
| **CAN listener** (M15): the ESP32 listens on IO39 without a transmitter, sends up to 9 frames in a message and counts what it loses; the app shows one row per identifier with its interval and the bytes that changed, finds the bit rate by listening and exports CSV | [`canbus.rs`](../firmware/sensor-esp32/src/canbus.rs), [`firmware/drivers/src/can.rs`](../firmware/drivers/src/can.rs), [`rust/can.rs`](../rust/can.rs), [`ui/can.rs`](../desktop/src/ui/can.rs) | Builds for the ESP32. Records, bit timing, the search at every rate and the page are tested on the computer against a simulated bus. **Never heard a real bus**: check B17 |
| **RS232, RS485, GPS and tag reader on the deck** (M15): the panel controller passes them through as USB serial ports, and Terminal shows them by name. RS485 direction, line settings and line errors are handled in the firmware | [`ports.rs`](../firmware/panel-rp2040/src/ports.rs), [`serial.rs`](../firmware/panel-logic/src/serial.rs), [`live.rs`](../desktop/src/live.rs) | Builds for the RP2040. Line rules, transfer buffers, error notes and port names are tested on the computer. **Never run on a board**: checks B15 and B16 |
| **Serial terminal** (M15): text, hexadecimal, NMEA and Modbus RTU from a serial port of this computer; speed search; sending only on request; CSV record. The launcher list now scrolls, so entries keep their touch size | [`terminal.rs`](../rust/terminal.rs), [`nmea.rs`](../rust/nmea.rs), [`modbus.rs`](../rust/modbus.rs), [`desktop/src/terminal.rs`](../desktop/src/terminal.rs) | Published example sentences and CRCs, random bytes, a pseudo-terminal in both directions, UI test on the simulated line. **No real adapter or device yet**; the speed search was tried only on the simulated line |
| **Device Manager** (M14): the ESP32 firmware checks 18 I²C modules at boot and on request, one every 50 ms, by reading only; the app shows found, missing, another chip or not fitted, beside the controllers and this computer's devices | [`modules.rs`](../firmware/drivers/src/modules.rs), [`modules.rs`](../desktop/src/ui/modules.rs), [`addresses.csv`](addresses.csv) | Driver tests on a register-level fake, a test that keeps the list equal to the address map, UI test on the simulator. **No real module checked yet.** |
| **Pad in every application** (M14): the first press enters the controls, arrows move, Enter presses, one Escape leaves | [`desktop/src/ui/mod.rs`](../desktop/src/ui/mod.rs) | UI test that reaches and presses a control without touch |
| **Output compared with its setting**: the `dc-supply` firmware switches off and latches over-voltage after two high readings | `firmware/drivers/src/outputs.rs` | Host test only |
| **Controller drivers** (M13, from Codex's HW-07 to HW-10 answers): AD9833 (frequency, phase, waveform; MCLK 25 MHz provisional), TPS55289 at 0x75 (setpoints, current limit, status, output enable with read-back), TH06 on mux channel 0, TCA9548A with one channel per transaction. Output rules: DC output off at boot, refused unless the build is `dc-output-unlocked`, switched off and latched as LINK LOST after 1 s without a host frame, FAULT when an off cannot be confirmed (P-06) | [`firmware/drivers`](../firmware/drivers/), `firmware/sensor-esp32` features `generator`, `dc-supply`, `dc-output-unlocked` | 15 host tests against register-level fakes (data sheet vectors for the AD9833 frequency word and TH06 CRC); every feature set built and linted for the ESP32. **Not run on hardware.** |
| **Host keepalive and link safety in the app**: a PING every 250 ms while a DC output is on, untracked in the request list; OUTPUT STATE UNKNOWN while the link is not live and the last report said on; LINK LOST shown; generator phase steps and the nominal amplitude and offset the controller reports. The simulator follows the same 1 s rule | `rust/hal.rs`, `rust/sim.rs`, `desktop/src/ui/supply.rs`, `desktop/src/ui/generator.rs` | HAL test: keepalives hold the output for 3 s, silence drops it and latches LINK LOST; UI test for the unknown state |
| **Bench tests** application (M12): the B1–B10 checklist from firmware.md with steps, pass criteria and person-set verdicts; evidence only from links on a real serial port, kept with each verdict; simulated and recorded links left out and counted; verdicts kept in `bench.conf`; Markdown report with the doctor checks. Replaces Compare on the launcher; Compare stays a Replay tab | [`desktop/src/bench.rs`](../desktop/src/bench.rs), `desktop/src/ui/bench.rs` | 5 unit tests (titles match firmware.md, verdicts survive a restart, report contents, simulator never evidence, UTC dates); UI test by touch and pad saves a report. **Not used with real boards yet.** |
| **Diagnostics** application: this computer (the `mv-deck-doctor` checks, now a library module), controller identity and capabilities, link counters, request outcomes, controller log, app memory and frame interval | `desktop/src/ui/diagnostics.rs`, [`rust/hostcheck.rs`](../rust/hostcheck.rs) | UI test runs the checks; doctor tests moved with the module |
| Bundled synthetic demo, always labelled DEMO | `desktop/src/model.rs` | Opens on the first miss at 1400 ms |
| Replay application (Dashboard, Replay and Compare tabs), Power monitor, Sources and Settings, with honest capability status | `desktop/src/ui/` | The capability list in Sources reads its status from [inventory.csv](inventory.csv); only Replay is available without hardware |
| Play, pause, step, dial scrub, coarse dial, seek by chart or timeline, next/previous miss, speed 0.25×–10× | `desktop/src/model.rs` | Model and UI tests |
| CSV loading on a worker thread with progress, cancellation and line-numbered errors | `desktop/src/loader.rs` | A failed load keeps the previous capture |
| Bounded memory: latest 256 records plus constant-size whole-file statistics | `rust/capture.rs` | 1,000,000-row file adds a few MiB |
| Paging through long files: a seekable index of 256-record pages (byte offset, line, first record, miss count); Earlier/Later, a clickable file map and next/previous miss across pages; each page is re-read and re-validated on demand | `rust/pages.rs`, `desktop/src/ui/replay.rs` | 1,000,000 rows give 3,907 pages, about 160 KB of index; a file changed after opening is reported, not shown |
| Shared dependency-free core: streaming reader, window, summary, miss runs, dips, gaps | `rust/lib.rs` | CLI SVG still byte-identical |
| Controller protocol draft 0.1, wire version 1: COBS, CRC-16, typed messages, golden vectors | [`docs/protocol.md`](protocol.md), `rust/protocol.rs` | Golden vectors and COBS reference vectors in tests |
| Link session: epochs per boot, sequence-gap loss, tick wrap versus clock reset, time alignment with spread, stale detection | `rust/link.rs` | Unit tests |
| Synthetic controller over the real wire format with corruption, drops, reboot | `rust/sim.rs` | Every injected corruption is rejected (200 seeds) |
| Live view: rolling supply and load, energy over valid samples only, link counters, fault buttons, Save and replay | `desktop/src/live.rs`, `desktop/src/ui/live_view.rs` | End-to-end UI test |
| Shared `no_std` wire crate used by firmware and Linux | [`protocol/`](../protocol/) | Golden vectors checked in the crate and in the host tests; builds for thumbv6m |
| RP2040 panel firmware: HID keyboard and mouse, CDC status, expander-loss release, watchdog | [`firmware/panel-rp2040`](../firmware/panel-rp2040/), [`firmware/panel-logic`](../firmware/panel-logic/) | Builds to a 24 KB UF2; 8 logic tests. **Not run on hardware.** |
| ESP32 sensor firmware: UART link, HELLO/HEARTBEAT, INA226 bus and shunt voltage, VL53L0X identity | [`firmware/sensor-esp32`](../firmware/sensor-esp32/) | Builds; `espflash save-image` accepts it. **Not run on hardware.** |
| Serial source in the desktop app: port list, baud toggle, `--serial`, reconnect, honest NO PORT state | `desktop/src/live.rs` | End-to-end test through a real pseudo-terminal (`tools/ptyfeed.py`) |
| Raw session log on disk with rotation and drop counters | `rust/rawlog.rs` | Round trip, rotation limits and corrupt-index tests |
| VL53L0X ranging on the ESP32 (SAMPLE channel 2, µm, device validity) | [`firmware/vl53l0x`](../firmware/vl53l0x/) | 4 tests against a register-level sensor model. **Not run on hardware.** |
| Debian packages (arm64 and amd64) with menu entry, icon, optional full-screen autostart and the bench tools | `desktop/packaging/`, [install.md](install.md) | The amd64 package installs and runs `mv-deck --version`, `linkmon` and `mv-deck-doctor` in CI; arm64 is built as an artifact |
| Distance in the Live view (lower plot and latest reading) when a controller sends it | `desktop/src/ui/live_view.rs` | Recorder test for channel and unit matching |
| Compare view: two captures, nine measures with changes, overlaid traces, careful verdict | `desktop/src/ui/compare.rs`, `rust/analysis.rs` | Metrics and verdict tests; end-to-end UI test |
| Shareable SVG report from the app, same renderer as the CLI, no file names | `rust/plot.rs` (now in the library) | CLI SVG still byte-identical; UI test checks the file |
| Open a raw session log (`link-NNNN.bin`) in Replay | `rust/rawlog.rs`, `desktop/src/loader.rs` | Session-to-capture test; UI test opens a logged session as RECORDED |
| Bench link monitor and simulated byte stream | `rust/linkmon.rs`, `rust/simstream.rs` | `simstream 13 \| linkmon -` decodes with zero errors in CI |
| Settings view (gear button or key 6), saved at once to `settings.conf` in the user's config folder: serial speed, captures folder, start view, full-screen autostart at login | `desktop/src/settings.rs`, `desktop/src/ui/settings.rs` | Round-trip and bad-line tests; UI test saves, restarts and reads back; text fields do not trigger shortcuts |
| Calibration: one-point supply correction against a multimeter (limited to ±10 %), shunt resistance turning channel 3 shunt voltage into current; synthetic values are never corrected | `rust/record.rs`, [protocol.md](protocol.md) channel 3 | Recorder tests; end-to-end test through a pseudo-terminal with an uncalibrated controller |
| Bring-up checks: `mv-deck-doctor` reports system, display, GPU, memory, temperature, `dialout`, `/dev/ttyS6`, USB controllers, touch and folders, with a hint per problem and no user or host names | [`rust/doctor.rs`](../rust/doctor.rs), [install.md](install.md) | 4 tests against fake `/proc`, `/sys`, `/dev` trees, including touch detection by capability bits; installed and run in CI |
| Ready-to-flash firmware from CI: `mv-deck-panel-uf2` and `mv-deck-sensor-esp32` (merged image for address 0x0, plus the ELF) | `.github/workflows/design.yml` | CI checks the bootloader, partition table and application magic bytes in the merged image |
| First-start guide in order, from blank board to calibrated readings, with what to send back at each step | [install.md](install.md) | Written from the wiki; not yet followed on a board |
| Receive path robustness: 40,000 random frames with valid CRCs and noise through deframer, session and recorder with corrections on | `rust/record.rs` | No panic, bounded history |
| Calibration label beside every live value: UNCAL, FACTORY, USER or SYNTHETIC | `desktop/src/ui/live_view.rs` | Checked in the pseudo-terminal test |

## Launch

```sh
cd desktop
cargo run --release                       # demo
cargo run --release -- capture.csv        # your file
cargo run --release -- --fullscreen       # instrument view
cargo run --release -- --simulate         # simulated live stream
cargo run --release -- --simulate --view supply   # DC supply on the simulator
```

Runtime needs an X11 or Wayland session, `libxkbcommon` (plus `libxkbcommon-x11` on X11) and an OpenGL ES 2.0 or OpenGL 3 driver.

## Tests run for this milestone

Environment: x86-64 Linux container, rustc 1.97.0, Python 3.13.18, Xvfb with Mesa llvmpipe for screenshots. All commands from the repository root unless noted.

| Command | Result |
| --- | --- |
| `python3 tools/check_design.py` | `P03 OK \| 51 assigned pins \| 27 harness positions` |
| `python3 -m unittest discover -s tests -v` | 19 passed, including the UF2 converter, the feature inventory and the I²C address map |
| `cd rust && cargo fmt --check` | clean |
| `cd rust && cargo clippy --locked --offline --all-targets -- -D warnings` | clean |
| `cd rust && cargo test --locked --offline` | 105 passed (93 library, 2 fixture, 1 linkmon, 6 replay, 3 runtime) |
| `cd sdr && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked` | clean; 2 passed, one against the installed librtlsdr 2.0.1 |
| `cd protocol && cargo test --locked` and `cargo build --target thumbv6m-none-eabi` | 6 passed; builds without std |
| `cd firmware/panel-logic && cargo test --locked` | 8 passed |
| `cd firmware/drivers && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked` | clean; 35 passed |
| `cd firmware/sensor-esp32 && cargo clippy --release --features F -- -D warnings` and `cargo build --release --features F` for F in none, `generator`, `dc-supply`, `generator,dc-output-unlocked` | clean, all four build |
| `cd firmware/panel-rp2040 && cargo build --locked --release`, then `tools/uf2.py` | 36 KB, 142 UF2 blocks |
| `cd firmware/sensor-esp32 && cargo build --locked --release` (esp toolchain 1.100.0.0) | builds; `espflash save-image --chip esp32` writes a 96.5 KB image |
| `cd rust && cargo build --release --locked --offline` | built |
| `target/release/replay \| diff -u replay.svg -` | identical |
| `target/release/fixture 1000000 \| target/release/replay - > report.svg` and grep | `256 of 1000000 samples shown` found |
| `cd desktop && cargo fmt --check` | clean |
| `cd desktop && cargo clippy --locked --all-targets -- -D warnings` | clean |
| `cd desktop && cargo test --locked` | 115 passed, headless, including the pseudo-terminal, two-link, recorded-playback, Romanian and bench checklist tests |
| `cd desktop && cargo build --release --locked` | built, 9.1 MB |
| `cargo build --release --locked --target aarch64-unknown-linux-gnu` with `aarch64-linux-gnu-gcc` | built, 7.9 MB, still needs only libc, libm, libgcc_s: librtlsdr is opened at run time. Not run on the target. |
| `cargo check --release --locked --target x86_64-pc-windows-msvc` | type-checks. Vasi ran an M1 build on Windows and it opened correctly. |
| `firmware/panel-rp2040` and `firmware/sensor-esp32`: clippy and release builds against protocol draft 0.6 | clean; both answer SET and GET_STATE with ACK unsupported |

CLI peak memory on this host, five runs via `wait4`, against a baseline build of P03 commit `7339502` on the same host:

| Rows | This branch, median | P03 baseline, median |
| ---: | ---: | ---: |
| 1,000 | 2,256 KiB | 2,176 KiB |
| 1,000,000 | 2,268 KiB | 2,176 KiB |

The README's 1,184/1,192 KiB figures came from a different host and toolchain. Input size still does not change memory.

Desktop peak memory, one run each, Xvfb and llvmpipe: 113 MiB with the demo, 117 MiB with a 1,000,000-row file, 114 MiB after 20 s of the simulated live stream. Mostly the software renderer. The Live view used about 37 % of one core with software rendering at roughly 20 redraws per second.

With the launcher and device applications, 20 s of the simulated stream, Xvfb and llvmpipe: 117 MiB peak and 41 % of one core on the launcher, 118 MiB and 63 % in the power monitor, 126 MiB and 63 % in the DC supply. The CPU figures are `ps` averages since start-up, with software rendering. Rolling charts redraw at 20 Hz; other screens at 4 Hz while a source streams, and not at all when idle. The NanoPi's GPU will change these figures; they still need measuring there.

## Limitations

- Paging works for files on disk only. Captures held in memory (demo, the live stream before it is saved) show their latest 256 records.
- A page is re-read from the file when shown. If the file changes after it was opened, the page is refused with a message; reopen the file.
- The serial path is tested through a pseudo-terminal, not a real board. The Live view shows distance only when there is no load current, in the lower plot.
- Both firmware images are untested on hardware. Constants that need the bench are named in [firmware.md](firmware.md): the MCP23017 address, encoder edges per detent and joystick direction.
- Live history keeps about five minutes per series in memory; the raw session log on disk keeps everything.
- Corrections apply to new samples. Points already on screen keep the values they arrived with, and the raw log always keeps the controller's own values. A CSV saved from Live holds the corrected supply.
- The supply correction is a gain from one point. An offset or a second point needs a bench comparison first (B8).
- The host sends requests only for SET and GET_STATE. It does not retry on its own. Clock drift is not corrected within an epoch.
- No hardware controller reports a DC supply or a generator yet. Both applications have been tested only against the simulator, whose limits are illustrative and labelled as the simulator's.
- The RTL-SDR backend has run only against a test signal and against librtlsdr with no receiver plugged in. Gain is automatic and the dB scale is uncalibrated.
- Recorded playback reads the whole session into memory; sessions are bounded to 256 MiB by the log rotation. Only what the controller sent is played; the sent-request log is for reading with `linkmon --frames`.
- In Romanian, the `mv-deck-doctor` findings, controller names reported by the library and Compare's verdict sentence stay in English.
- The DC supply's encoder dial does nothing on purpose, so a bump cannot change a voltage; setpoints change only by buttons and Apply.
- The dip rule is a fixed median minus 150 mV over the loaded window. It is not configurable in the UI yet.
- Not run on the NanoPi R76S. The wiki says the GPU and official desktop images should support the app, but the display mode, touch device and DPI are unverified on the board.
- Screenshots come from software rendering under Xvfb, not the target panel.
- Root `README.md` uses the name MV-DECK ZERO and links to the desktop app, at Vasi's request.

## Next step

Follow [install.md](install.md) on the board, step by step, and send back the `mv-deck-doctor` report first. Then the bench checklist B1–B18 in [firmware.md](firmware.md#bench-checklist), starting with B1 (RP2040 enumerates) and B6 (R76S UART6 loopback), recorded in the app's **Bench tests** application; send the saved report.

## For Codex

Codex was not available, so the software session reviewed the transport questions itself. The decisions and their basis are in [protocol.md](protocol.md#transport-decisions). Codex can overturn any of them.

| ID | Question | Software impact | State |
| --- | --- | --- | --- |
| HW-01 | NanoPi R76S OS image, GPU driver, and whether the session is X11, Wayland or bare KMS | Decides whether the glow/OpenGL backend runs as is, and whether a full desktop with a browser is available | **answered on paper** from the [wiki](https://wiki.friendlyelec.com/wiki/index.php/NanoPi_R76S). Mali-G52 MC3 with OpenGL ES up to 3.2. Official images with hardware acceleration include Ubuntu 24.04 LXQt (X11), Debian 13 GNOME (Wayland) and Debian 11 Xfce with Chromium. Proposal: start with Ubuntu 24.04 LXQt. Still to run on the board. |
| HW-02 | U12 touch controller: USB HID multitouch or single-touch, and its reported resolution | Touch mapping and DPI at 1024 × 600 | open · waiting for bench |
| HW-03 | J3 EC11: detents per revolution and pulses per detent | One detent must fire exactly one scrub action | decided in software: firmware divides edges by 4 or 2 per detent, set by counting 100 detents (P-04) |
| HW-04 | Which interface carries each panel action | Prevents a detent or click arriving twice | decided: all input over HID, CDC for status only, mapping in [protocol.md](protocol.md#scope) |
| HW-05 | UART6 path, logic levels and console conflicts for U20 ↔ U10 | Transport for the ESP32 protocol | **answered on paper** from the [wiki](https://wiki.friendlyelec.com/wiki/index.php/NanoPi_R76S): `/dev/ttyS6` on the CON7 0.5 mm FPC, pin 4 TX and pin 6 RX, 3.3 V. The console is on a separate header. Needs an FPC breakout and a loopback test (P-01). |
| HW-06 | Supply monitor for real captures: INA226 on CH1 or the DC board | Source of the `mv` column in live sessions | **answered**: U32 on channel 1, INA226 with R010. HW-11 to HW-32 are in [architecture.md](architecture.md#hardware-decisions-for-the-next-revision) |
| HW-07 | AD9833 generator: master clock frequency, the output stage (amplitude, offset, load), whether the MCP4725 sets amplitude or something else, and which controller drives it | Frequency limits and resolution, and whether amplitude and offset controls exist | **answered by Codex**: ESP32, SPI on GPIO18/23 with FSYNC on GPIO5, MCLK 25 MHz provisional, 0–12.5 MHz theoretical, sine/triangle about 0.612 Vpp with 0.344 V offset, no amplitude or offset control yet, BNC. Implemented: frequency, phase, waveform; levels reported as nominal. The module's oscillator is read at arrival (B12). |
| HW-08 | Programmable DC supply PCB: which controller runs it (ESP32, RP2040 or its own MCU) and over which link; voltage and current range and resolution; which protections exist (over-voltage, over-current, over-temperature, input low) and whether they latch and can be cleared; what happens to the output on link loss | The DC supply application shows only what the controller reports, so the answers go into that controller's firmware, not into the app | **answered by Codex**: MVZ-PSU-A1, TPS55289 at 0x75 on the ESP32's main I²C bus, 6–8.4 V in, 1–12 V and 1 A design targets (not measured), 50 mΩ shunt so 10 mA limit steps, integrated current limit, over-voltage, over-temperature and hiccup short-circuit protection, no galvanic isolation, off by default; link watchdog 250 ms / 1 s (P-06). Implemented with the output locked. A1 cannot switch off if the ESP32 hangs; independent shutdown planned for A2. Powering the prototype stays forbidden until its checks are done. |
| HW-09 | TH06 temperature and humidity sensor: mux channel and address (it may share 0x40 with the INA226), placement relative to heat sources | Sensor channels 4 and 5 | **answered by Codex**: TH06 on TCA9548A channel 0, INA226 on channel 1, both at 0x40; one channel at a time, deselect after. Implemented; the TH06 device-type byte is logged for B11. |
| HW-10 | RTL-SDR: receiver model and tuner, antenna, and whether it fits the R76S's single USB-A port alongside the RP2040 | Which receiver to test the backend with; the backend itself assumes no tuning range | **answered by Codex**: RTL-SDR V4 compatible clone (RTL2832U with R828D for a genuine V4), via a separately powered 4-port USB hub shared with the touchscreen, RP2040 and camera. The backend opens whatever librtlsdr finds and reports the tuner; the clone's chipset is identified at first plug. Running SDR and camera together is a bench test. |
| P-01…P-05 | Baud rate and flow control, RP2040 resource budget, tick source, no input on CDC, FN as home | Firmware design and navigation | proposed in [protocol.md](protocol.md#transport-decisions); bench checks listed there |

The product name is **MV-DECK ZERO** from 21 December 2026. Software shows it in the window title, top bar, `--version` and documentation. Technical identifiers stay `mv-deck` (binary, Cargo packages, app id) so scripts and CI keep working. The root README uses the new name too. Hardware documents and published PDFs are left for you.

Nothing under `hardware/`, KiCad files, published PDFs or enclosure assets was touched, and no pin assignment changed. Desktop CI is a separate `desktop` job in `.github/workflows/design.yml`; the existing hardware and Rust jobs are unchanged.
