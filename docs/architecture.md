# MV-DECK ZERO · Architecture and plan

The central page for the whole device. Start here, then follow the links.

- **What exists and what does not:** [feature inventory](inventory.md), generated from [`inventory.csv`](inventory.csv), checked in CI and read by the app.
- **Hardware as drawn:** [design.md](design.md), [pinmap.csv](../hardware/pinmap.csv) for revision P03. **The next revision is drawn in KiCad:** [hardware/README.md](hardware/README.md), with the [main board P04](hardware/p04.md) first. The software side designs it, and Codex reviews it independently.
- **Links and messages:** [protocol.md](protocol.md). **Firmware and bench checks:** [firmware.md](firmware.md). **Evidence for each software feature:** [software-status.md](software-status.md).

**State on 22 December 2026.** The Linux software and both controller firmwares are built and tested off the board. **Nothing is hardware validated yet**: no board has been powered with this software.

## How the parts divide the work

| Part | Job | Talks to |
| --- | --- | --- |
| NanoPi R76S, Linux | Screen, applications, recording, spectrum processing, Wi-Fi | everything below |
| ESP32-WROOM-32UE (U20) | I²C sensors through the TCA9548A, DC supply converter, generator, SPI radios, CAN | NanoPi over UART6 |
| RP2040-Zero (U14) | Keys, dial, joystick, RS232, RS485, GPS, RFID, infrared, audio | NanoPi over USB |
| USB hub (U11) | Touchscreen, RP2040, RTL-SDR, and a second small hub: camera and three free ports | NanoPi's USB-A port |
| Multimeter board, isolated | INA226 R100, ADS1115 and its own control lines, behind an ISO1640 and an isolated supply | ESP32 over I²C |
| RF bench, external boards | ADF4351 generator, optional amplifier, attenuators, RTL-SDR as the receiver | ESP32 for control, USB for the receiver |

Rules every feature follows:

1. **One path for data.** A module is read by its controller, sent as a versioned message, and reaches applications through the hardware abstraction layer. Applications never touch a device directly. The RTL-SDR, the USB camera and Linux's own Wi-Fi are the exceptions, because their data does not fit the serial link.
2. **The controller describes itself.** Limits, steps and supported controls come from the device. The app offers nothing that was not reported.
3. **Simulator first, same interface.** A feature gets its message format, simulator and application before its driver.
4. **Outputs are off by default** and need a deliberate action: the DC supply, the generator and every transmitter.
5. **No invented values.** Missing data is shown as missing.
6. **Order of work:** hardware decision, message format, simulator and application, driver tested off the board, bench check, and only then *hardware validated*.

## Hardware decisions for the next revision

Taken on 22 December 2026, in two rounds. They settle the direction. **Nothing below has been built or measured**, the schematics are not ready for manufacture, and no figure counts as validated until its bench check has run.

| ID | Decision | Still to settle |
| --- | --- | --- |
| HW-06 | U32 measures the deck's own supply: INA226 with **R010**, 0x40, channel 1 | |
| HW-11 | DC supply output: INA226 R010, 0x41, **after the physical disconnect**, on channel 1 beside U32 | |
| HW-12 | Watchdog **TPS3851H33**, which replaced the TPS3431 in the review and also supervises 3.3 V. Pulse every 100 ms, nominal timeout 500 ms. Its two outputs, active low, set a hardware latch that drives the disconnect: back-to-back MOSFETs. Over-voltage trips at 12.76 V. The latch holds until an explicit reset with every safety condition met | Power parts, the latch, its reset and status lines: schematic P04. See the timing below |
| HW-13 | MCP23017 at 0x21 for slow control lines; a **TCA9535** at 0x22 behind the isolator | Contacts: proposed below |
| HW-14 | Multimeter ranges: ±12 V DC; 6 V RMS AC, sine, 50/60 Hz; 500 mA DC; up to 1 MΩ; 100 nF to 1000 µF; diode test at 1 mA; continuity below 30 Ω. AC through the ADS1115 with RMS in software. Never 230 V | The analogue circuits |
| HW-15 | Isolated multimeter: ISO1640 and an isolated DC/DC supply. Side 1 on the multimeter, side 2 towards the TCA9548A, both at 3.3 V, 100 kHz at first | Pull-ups, creepage and an insulation test |
| HW-18 | Battery: two packs side by side, [how](hardware/power.md#two-packs). Each is a Great Power ICR18650, 2S2P, 7.4 V, 3600 mAh, 26.64 Wh, made on 20 July 2023 | Real capacity, resistance, BMS limits, charger, gauge |
| HW-19 | Wi-Fi 5 and Bluetooth 5.0 on the M.2 SDIO module "AC200". FriendlyELEC's wiki names one supported SDIO module, the **RTL8822CS** | Read the chip on the board |
| HW-20 | NanoPi R76S with 4 GB RAM and 64 GB eMMC | |
| HW-21 | The Core1262-HF needs RXEN and TXEN, so **GPIO26 is not free**. The module's switch takes one line high to receive and the other to transmit, its TCXO runs at 1.8 V, and DIO2 goes to a module pin only | |
| HW-24 | The camera stays: the ESP32-S3-CAM takes no pins. It hangs on a second small hub in the main hub's fourth port, beside three free ports. The Camera application is written and takes any USB camera (B40). The module's own program is written and recognises its image sensor by itself, out of three (B42) | Nothing |
| HW-30 | ADF4351: LE, CE and lock detect through the expander at 0x21, a pull-down on CE, SPI shared one transfer at a time | Contacts: below; the `rf-generator` firmware uses them. The board has a 25 MHz oscillator and a 5 V input, read from photos; [wiring](hardware/rf.md#the-adf4351-board) |
| HW-31 | 20 and 30 dB attenuators and a 50 Ω terminator are being bought. The amplifier stays, with a bypass. The −20 dBm limit applies to the estimated level at the SDR's input, after attenuation, and does not replace physical protection | |

### Problems found, and how each is settled

The software side settled these from data sheets and published working examples. Each stands unless Codex finds a reason against it.

1. **An MCP23017 does not fit on side 1 of the ISO1640.** At 3.3 V it needs a low level below 0.2 × VDD = **0.66 V**, and side 1 gives up to **0.71 V**. It may work on the bench and fail with temperature. *Settled:* a TCA9535 there, which accepts 0.3 × VCC = 0.99 V, as the ADS1115 and INA226 do. It sits at the same address, and the driver supports both parts.
2. **All eight TCA9548A channels are taken.** *Settled:* side 2 of the isolator joins the main bus, before the multiplexer. The addresses pass the check.
3. **12.5 V over-voltage protects a 12 V load only.** At a setting of 3.3 V, a fault can still put 12.5 V on the load. *Settled:* a fixed limit stays as the last, independent one, now 12.76 V. From PSU revision A3 on, the output meter's alert also trips the latch at a limit that follows the setting. The firmware also compares the output's own meter with the setting: two readings in a row above it by 5 % or 0.3 V, whichever is more, switch the output off. It allows 2 s to settle after a change. The margin is provisional until the converter is measured.
4. **"The existing buzzer" is not in revision P03.** *Settled:* no buzzer is needed. The panel's MAX98357A amplifier is drawn, and the panel's firmware plays the continuity tone on it when built with `speaker` (check B23).
5. **1000 µF and 1 MΩ need very different test currents.** The front end needs switched ranges, with control lines from the isolated expander. This one is for the circuit.
6. **No published input limit for the RTL-SDR V4.** Third parties give +10 dBm as the level that damages this family. The application's limit of −20 dBm leaves 30 dB below that.

### Proposed contacts of the expander at 0x21

Drawn in [revision P04](hardware/p04.md), which adds the remaining contacts. The `dc-supply` firmware uses GPA0 to GPA3 and the `rf-generator` firmware GPA4 to GPA6, both untested on hardware. GPB7 switches the deck off. Contacts GPA7 and GPB7 are left out as inputs, because the current MCP23017 data sheet allows them only as outputs.

| Contact | Direction | Line | At rest |
| --- | --- | --- | --- |
| GPA0 | output | Watchdog pulse, to WDI of the TPS3851 | pull-down |
| GPA1 | output | Latch reset | pull-down |
| GPA2 | input | Latch status, high when tripped | |
| GPA3 | input | Cause still present | |
| GPA4 | output | ADF4351 LE | pull-down |
| GPA5 | output | ADF4351 CE | pull-down, so the generator starts off |
| GPA6 | input | ADF4351 lock detect | |
| GPB0 | output | RF amplifier bypass | pull to the bypassed state |

### Watchdog timing

From the TPS3851 data sheet, calculated and not measured. With a capacitor on CWD the timeout is 77.4 ms per nF plus 55 ms.

| Item | Value |
| --- | --- |
| Capacitor for 500 ms | 5.75 nF; the standard 5.6 nF gives 488 ms |
| Spread of the part, then with a 5 % capacitor | 442 to 535 ms, then about 422 to 559 ms |
| Missed pulses before a trip, at 100 ms | at least 4 |
| WDO stays low | 170 to 230 ms only, so the latch is required |

- Only a **falling edge** counts. The firmware must make a full pulse every 100 ms; toggling once per 100 ms gives an edge every 200 ms.
- The pulse must come from the loop that supervises the supply, never from a timer or PWM that keeps running when the firmware hangs.
- One firmware wait lasted up to 500 ms, when the distance sensor stopped answering. It is now 80 ms, and the sensor is not started while the DC output is on.
- **The pin:** drive the watchdog input from a contact of the MCP23017 at 0x21. No ESP32 pin is needed, and the pulse then proves that both the firmware and the I²C bus work. Losing the bus is exactly the case where the converter can no longer be switched off. A pulse takes about 0.6 ms of the bus.
- This is separate from the 1 s host link rule (P-06), which switches off through the converter and does not trip the latch.

### Remaining RF limits

- At worst, +5 dBm with the amplifier gives +25 dBm. Both attenuators in series, 50 dB, bring that to −25 dBm, inside the limit. Either one alone does not. The attenuator after the amplifier must be rated for at least 0.5 W. [MVZ-RF](hardware/rf.md) now has 10 dB behind the amplifier and a 20 dB guard for the receiver.
- Below 2200 MHz the generator's output comes from a divider and has strong harmonics. It is for cables only.

### I²C addresses

The map is [`addresses.csv`](addresses.csv). CI checks that no two devices can answer at one address at the same time: the main bus and the isolated segment are always visible, together with one multiplexer channel. The chosen addresses pass. They still have to be read on the assembled modules, because several arrive set to 0x40.

### What the shunts give

Calculated from the INA226's 2.5 µV step and ±81.92 mV range. These are resolutions, not accuracies.

| Shunt | Step | Range | Used for |
| --- | ---: | ---: | --- |
| R010, 10 mΩ | 0.25 mA | ±8.19 A | Deck supply and DC supply output |
| R100, 100 mΩ | 0.025 mA | ±0.819 A | Multimeter, 500 mA nominal |

The INA226 reads its bus voltage in 1.25 mV steps and only above ground. Negative and AC voltages need the ADS1115 and an analogue front end.

### Remaining differences from the drawings

Revision P03 shows none of the new parts. [P04](hardware/p04.md) draws the main board with them, [MVZ-PSU A3](hardware/psu.md) the supply and [MVZ-DMM A2](hardware/dmm.md) the multimeter. [MVZ-PWR A2](hardware/pwr.md) draws the battery, the charger and the 5 V rails. All of them wait for review, and their functions stay in the simulator.

## What can be done before the parts arrive

| Work | State |
| --- | --- |
| RF bench: generator, sweep, component tester, with a simulated receiver and parts | done |
| Multimeter application on simulated readings | done |
| Drivers for ADF4351, INA226 at any address, MCP23017, TCA9535 and ADS1115, tested off the board | done |
| Reading the DC supply's output meter when one is found at 0x41 on channel 1 | done |
| Multimeter ranges reported by the controller; RMS calculation for 50 and 60 Hz, tested off the board | done |
| Safety cut-off: message, latch rule, simulator and display | done; the firmware reads it through the expander at 0x21, not run on hardware |
| Bluetooth through BlueZ, and checks for the RTL8822CS and its driver | done; tried only with a stand-in BlueZ |
| Fixed gain on the RTL-SDR, needed to compare two sweeps | written; never run with a receiver |
| Device Manager: every module found, missing or a different chip, checked at start-up (M14) | done; no real module checked yet |
| Output compared with its setting, tested off the board | done |
| Serial terminal with NMEA and Modbus decoders, for the computer's own ports (M15) | done; no real adapter tried yet |
| The deck's RS232 and RS485 through the panel controller (M15) | written; needs the board |
| CAN listening through the ESP32 (M15) | written; check B17 waits for the board |
| Battery in the header, and a safe shutdown when it is low (M23) | written; check B18 waits for the board |
| Field timeline over every link and the terminal (M16) | done; tried with simulated sources only |
| Explanations on every control, in English and Romanian | done |
| The seconds around an event saved by themselves (M16) | done; tried with simulated sources only |
| File Manager with memory sticks (M16) | done; no stick tried on the board yet |
| Jobs (M16) | done; tried with simulated instruments only |
| Multimeter driver, against a model of MVZ-DMM A2 | written, with calibration in the application; check B19 and the points themselves wait for the board |
| LoRa, CC1101 and nRF24 reception behind a transmit guard, and sending of single packets as a build feature (M20) | written; checks B20 and B21 wait for the board |
| GPS application: position, time, satellites and a saved track (M19) | written; check B24 waits for the board |
| Tilt application: spirit level, angles and turns from the motion sensor (M19) | written; check B25 waits for the board |
| Clock: the DS3231 gives the time at every start without a network, and is set by itself with one (M19) | written; check B27 waits for the board |
| Thermometer: surfaces without contact, with the size of the spot (M19) | written; check B31 waits for the board |
| Battery: time left, and the DC supply and processor held within what it can carry (M23) | written; check B32 waits for MVZ-PWR and the battery test |
| I–V curve: the current of a part at every voltage of the DC supply (M18) | written; check B33 waits for MVZ-PSU |
| Link test: numbered packets counted on the way, with a map of the signal (M20) | written; check B34 waits for the radios and a second device |
| Wi-Fi: networks nearby, channels and strength (M22) | written; check B35 waits for the module on the board |
| The deck's speaker and microphone as a USB sound card (M19) | written, off in the published firmware; checks B23 and B28 wait for the board |
| Infrared remote controls: learning, sending, files (M21) | written; check B29 waits for the board |
| Tags: NFC and 125 kHz, by reading only (M21) | written; check B30 waits for the board |
| FM radio through the RTL-SDR, with search and sound (M20) | written; never run with a receiver |
| FM transmitter for a shielded box, with an Si4713 module (M20) | written and locked; the module is not bought; check B26 |
| RF generator in the ESP32 firmware, output locked unless built otherwise (M24) | written; check B22 waits for the board |

## Milestones

M1 to M14 are done; [software-status.md](software-status.md) has the evidence. When the boards arrive, bring-up (checks B1 to B36) goes ahead of everything below.

| Milestone | Result | Hardware decisions first |
| --- | --- | --- |
| **M15** | **Wired interfaces**: the terminal and its decoders are done; RS232, RS485 and CAN listening are written | none for the software; HW-22 for the bench |
| **M16** | **Field timeline**: power, radio, serial messages and position on one time axis, files of the seconds around a fault, the File Manager and jobs are done | none |
| **M17** | **Multimeter**: message format, simulator, application, driver, calibration and its history are written; the board remains | MVZ-DMM, check B19 |
| **M18** | **DC supply, revision A3**: measured output (written, B14 pending), independent cut-off; the I–V sweep is written (B33) | HW-12 schematic, HW-13 |
| **M19** | **Field sensors**: motion, clock, GPS, audio, haptics. The GPS (B24), Tilt (B25), Clock (B27) and Thermometer (B31) applications are written, and so is the sound card (B28). So is the continuity tone, on the computer's sound output and in the panel's firmware (B23). A press on the screen or a key is felt through the vibration motor (B39) | HW-27 for haptics |
| **M20** | **Radio**: the transmit guard and LoRa, CC1101 and nRF24 reception are written, and so are the sending of single packets, the FM radio and the FM transmitter for a shielded box (B26). So are the counted link test and the signal map (B34) | the CC1101 module's band |
| **M21** | **Tags and infrared**: infrared (B29) and reading NFC and 125 kHz tags (B30) are written | none |
| **M22** | **Wireless diagnostics**: Bluetooth and the list of Wi-Fi networks (B35) are done on the software side | the module on the board |
| **M23** | **Battery and power**: battery voltage and current, the safe shutdown, the time left, the limits for the battery (B32) and the state of charging (B36) are written, and so are letting unused parts rest and the screen's brightness and rest (B38) | HW-18, HW-23 |
| **M24** | **RF bench**: generator, sweep and component tester are done on the simulator; the firmware is written, check B22 remains | HW-30, HW-31 |

M16 needs no decision and can start now.

## Hardware items still open

The schematics settle these stage by stage: [stages and state](hardware/README.md). HW-22, HW-23 and HW-25 have an answer in [P04](hardware/p04.md), waiting for the independent review.

HW-01 to HW-10 are in [software-status.md](software-status.md#for-codex). Where a default is given, software goes ahead with it and only an objection is needed.

| ID | Decision | Blocks | Default |
| --- | --- | --- | --- |
| HW-12 | Schematic P04: latch, disconnect and power parts | cut-off in the firmware | The contacts proposed above |
| HW-14 | The multimeter's analogue circuits: divider, bias, test currents and range switching | multimeter driver | |
| HW-16 | Connectors for measurement leads, with maximum voltage and current, fuse and input protection | M17 | External leads go only to the isolated multimeter |
| HW-17 | What the MCP4725 drives | generator level | It stays unused |
| HW-22 | External connectors, protection and termination for RS232, RS485 and CAN | M15 bench | Switchable 120 Ω on RS485 and CAN |
| HW-23 | The screen's model: does it take its brightness over HDMI (DDC/CI), and does its USB cable keep it lit without LCD_EN? | brightness of the light itself | The picture is made darker, and the ESP32 switches the screen's power |
| HW-25 | EN and IO0 of the ESP32 within the NanoPi's reach, for reprogramming | nothing | Not needed: new programs arrive over the link. The header J120 stays for the first programming and for a program that crashes at its start |
| HW-27 | Haptic actuator type for the DRV2605L | M19 | Taken as a coin with a turning weight (ERM), 3 V, because a "1020" vibration motor is ordered. B39 measures it before it is connected |
| HW-28 | Enclosure revision with every connector above | enclosure | |
| HW-29 | Publish the missing files: MVZ-PSU, MVZ-DMM, power tree and parts list | review of every driver | |

Closed without a hardware change: **HW-21**, by the pin proposal and the module facts above; **HW-26**, because the MAX-M10S sends NMEA by itself and needs no settings; **HW-32**, the directional bridge, left out of the first version.

**To read on the parts when they arrive:** the chip on the M.2 module, and the addresses, which the Device Manager shows.

### Sources

- Core1262-HF: a [working Pico example](https://github.com/fruit-bat/pico-radiolib-core1262-hf) for the Waveshare module, with its switch, TCXO and DIO2 notes.
- ADF4351 boards: the [North Texas Microwave Society's controller](https://www.ntms.org/files/Apr2017/Arduino_Controlled_ADF4351.pdf), which uses the common 25 MHz board from 5 V.
- TCA9535: [TI data sheet](https://www.ti.com/lit/gpn/tca9535) and the register map in the [Linux driver](https://github.com/torvalds/linux/blob/master/drivers/gpio/gpio-pca953x.c).
- RTL-SDR input level: [OneSDR](https://www.onesdr.com/2020/01/29/how-not-to-break-your-software-defined-radio-hardware), a third party.

## Considered and left out

- **Frequency response plots with the generator.** The ADS1115 takes at most 860 samples a second, too slow for anything beyond a few hundred hertz.
- **Mains measurement.** The multimeter's isolation protects the deck, not the person, and is not rated for it.
- **Full network analysis.** Generator and receiver share no reference, so there is no phase. The component tester gives loss against frequency only.
- **Transmitting with the RF generator.** It has no filter, no licence and no reason to.
- **Writing 125 kHz tags.** The RDM6300 only reads.
