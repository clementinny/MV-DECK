# MV-DECK ZERO · Architecture and plan

The central page for the whole device. Start here, then follow the links.

- **What exists and what does not:** [feature inventory](inventory.md), generated from [`inventory.csv`](inventory.csv), checked in CI and read by the app.
- **Hardware as drawn:** [design.md](design.md), [pinmap.csv](../hardware/pinmap.csv). Codex owns it.
- **Links and messages:** [protocol.md](protocol.md). **Firmware and bench checks:** [firmware.md](firmware.md). **Evidence for each software feature:** [software-status.md](software-status.md).

**State on 22 December 2026.** The Linux software and both controller firmwares are built and tested off the board. **Nothing is hardware validated yet**: no board has been powered with this software.

## How the parts divide the work

| Part | Job | Talks to |
| --- | --- | --- |
| NanoPi R76S, Linux | Screen, applications, recording, spectrum processing, Wi-Fi | everything below |
| ESP32-WROOM-32U (U20) | I²C sensors through the TCA9548A, DC supply converter, generator, SPI radios, CAN | NanoPi over UART6 |
| RP2040-Zero (U14) | Keys, dial, joystick, RS232, RS485, GPS, RFID, infrared, audio | NanoPi over USB |
| USB hub (U11) | Touchscreen, RP2040, RTL-SDR, camera | NanoPi's USB-A port |

Rules every feature follows:

1. **One path for data.** A module is read by its controller, sent as a versioned message, and reaches applications through the hardware abstraction layer. Applications never touch a device directly. The RTL-SDR and Linux's own Wi-Fi are the exceptions, because their data does not fit the serial link.
2. **The controller describes itself.** Limits, steps and supported controls come from the device. The app offers nothing that was not reported.
3. **Simulator first, same interface.** A feature gets its message format, simulator and application before its driver.
4. **Outputs are off by default** and need a deliberate action: the DC supply, the generator and every transmitter.
5. **No invented values.** Missing data is shown as missing.
6. **Order of work:** hardware decision, message format, simulator and application, driver tested off the board, bench check, and only then *hardware validated*.

## Where the specification and the drawings disagree

Found by comparing the project specification with revision P03. Each one needs a decision before a driver is written.

| Subject | Specification | Drawings today | Consequence |
| --- | --- | --- | --- |
| Current measurement | One INA226 for the supply output, one for the multimeter | A single INA226 (U32) on channel 1 | Up to three are needed, counting the deck's own supply. All use 0x40 by default |
| Free ESP32 pins | Watchdog, disconnect, multimeter ranges, buzzer | 20 of 26 pins assigned. The other six are IO0, IO2, IO12, IO15 (sampled at boot) and IO1, IO3 (programming port) | **No safe free pin.** An I/O expander, or IO4 and IO26 if the LoRa module does not need them |
| Multimeter ground | Measures external circuits | INA226 and ADS1115 share the deck's ground, and so does the DC supply | Connecting the probes could short a circuit through the deck, its charger or USB. A safety decision |
| ADS1115 | Used by the multimeter | U35 already sits on channel 4 with the MCP4725 | Same part or a second one |
| Buzzer | Continuity and alerts | Not drawn. The speaker is on the RP2040, the multimeter would be on the ESP32 | A beep would cross both controllers and Linux |
| Battery | Monitoring, BMS, charging | Not drawn | No data exists to show |
| Wi-Fi module | M.2 Wi-Fi | "AC200" (U13) | Exact module and Bluetooth support unknown |
| GPS | Position and speed | Only the GPS transmit line is connected | Works with the receiver's defaults; it cannot be configured |
| USB ports | Memory stick, serial adapters | All four hub ports are taken | Nowhere to plug one in while the camera is fitted |
| DC supply and multimeter boards | MVZ-PSU-A1, MVZ-DMM-A1 | Not in this repository | Their schematics cannot be checked against the firmware |

### I²C addresses

The TPS55289 sits on the main bus, so it is visible together with whichever channel is selected. A device added to the main bus must not repeat any address below. Addresses are the parts' usual defaults; the strapping of each module still has to be read.

| Bus | Devices |
| --- | --- |
| ESP32 main | TCA9548A 0x70, TPS55289 0x75 |
| Channel 0 / 1 | TH06 0x40 / INA226 0x40 |
| Channel 2 / 3 | DS3231 0x68 / MPU6500 0x68 |
| Channel 4 | ADS1115 0x48, MCP4725 (0x60 to 0x67, depends on the variant) |
| Channel 5 / 6 / 7 | DRV2605L 0x5A / PN532 0x24 / VL53L0X 0x29 |
| RP2040 | MCP23017, five free contacts: GPB3 to GPB7 |

**Proposal:** the DC supply's INA226 at **0x41** and the multimeter's at **0x44**. Neither address is used on any channel. An INA226 can take 16 addresses, 0x40 to 0x4F; avoid 0x48 to 0x4B because of the ADS1115.

### What the two shunts give

Calculated from the INA226's 2.5 µV step and ±81.92 mV range. These are resolutions, not accuracies.

| Shunt | Step | Range | Fits |
| --- | ---: | ---: | --- |
| R010, 10 mΩ | 0.25 mA | ±8.19 A | DC supply output up to 1 A |
| R100, 100 mΩ | 0.025 mA | ±0.819 A | Multimeter prototype; **less than 1 A** |

The INA226 reads its bus voltage in 1.25 mV steps and only above ground, so it cannot measure negative or AC voltage. Those need the ADS1115 and an analogue front end.

## Milestones

M1 to M13 are done; [software-status.md](software-status.md) has the evidence. When the boards arrive, bring-up (checks B1 to B13) goes ahead of everything below.

| Milestone | Result | Hardware decisions first |
| --- | --- | --- |
| **M14** | **Device Manager**: every module is reported as found, missing or failing, with a check at start-up. Pad navigation inside every application | none |
| **M15** | **Wired interfaces**: serial terminal, RS232, RS485, CAN listening, Modbus and NMEA decoders | none for the software; HW-22 for the bench |
| **M16** | **Field timeline**: power, radio, serial messages and position on one time axis, triggers, fault history, File Manager, jobs | none |
| **M17** | **Multimeter**: message format, simulator and application first, then the driver | HW-14, HW-15, HW-16 for the driver |
| **M18** | **DC supply, revision A2**: measured output, independent cut-off, I–V sweep | HW-11, HW-12, HW-13 |
| **M19** | **Field sensors**: motion, clock, GPS, audio, haptics | HW-26, HW-27 |
| **M20** | **Radio**: transmit guard, then LoRa, CC1101 and nRF24 reception and link tests, signal map | HW-21 |
| **M21** | **Tags and infrared**: NFC, 125 kHz, infrared | none |
| **M22** | **Wireless diagnostics**: Wi-Fi and Bluetooth on Linux | HW-19 |
| **M23** | **Battery and power**: battery state, remaining time, power saving, safe shutdown | HW-18, HW-23 |

M14 to M16 need no decision and can start now. M17 can start with its application.

## Decisions needed from Codex

HW-01 to HW-10 and their answers are in [software-status.md](software-status.md#for-codex).

| ID | Decision | Blocks | Proposal |
| --- | --- | --- | --- |
| HW-11 | INA226 R010 on the DC supply output: address, bus, and whether it sits before or after the disconnect | M18 | 0x41 on the ESP32 main bus, after the disconnect so it shows what reaches the terminals |
| HW-12 | Independent cut-off: watchdog part, what it switches, the state at power-up, how a trip is reported and cleared | M18 | Off without power; a missed pulse opens the disconnect with no firmware involved |
| HW-13 | ESP32 pins for cut-off pulse, fault, alert, multimeter ranges and status light | M17, M18 | An I/O expander for slow lines. Keep IO4 or IO26 for the watchdog pulse if HW-21 frees one |
| HW-14 | MVZ-DMM-A1 front end: ranges, input impedance, how ranges are switched, which ADS1115, AC method, buzzer | M17 | Publish the range table with the schematic; put the buzzer on the multimeter board |
| HW-15 | Multimeter isolation from the deck, the DC supply, USB and the charger | M17 | Isolated supply and isolated I²C. If not isolated, the limits must be printed on the case and shown in the app. **No mains voltage in either case** |
| HW-16 | Connectors for measurement leads, with maximum voltage and current, fuse and input protection. What U32 measures (completes HW-06) | M17 | U32 stays on the deck's own supply; external leads go only to the multimeter |
| HW-17 | What the MCP4725 drives | generator level | Leave it unused until the analogue stage is drawn |
| HW-18 | Battery: cells, BMS, charger, fuel gauge and its bus, temperature sensor, shutdown line | M23 | A gauge readable over I²C |
| HW-19 | Exact M.2 Wi-Fi module, its Linux driver, and whether it has Bluetooth | M22 | |
| HW-20 | NanoPi variant actually bought: memory and eMMC. The specification says 4 GB and 64 GB | installation guide | Vasi confirms from the order |
| HW-21 | Core1262 wiring: are RXEN and TXEN needed, oscillator type, antennas per radio, permitted bands | M20 | |
| HW-22 | External connectors, protection and termination for RS232, RS485 and CAN | M15 bench | Switchable 120 Ω on RS485 and CAN |
| HW-23 | Screen brightness control and power button | M23 | |
| HW-24 | A spare USB port, or the camera's port shared | memory stick, adapters | Leave the camera out of the first build |
| HW-25 | Lines that let the NanoPi reprogram the ESP32 and RP2040 | reflashing | |
| HW-26 | Whether the NanoPi or a controller must send settings to the GPS | M19 | Not needed for the first version |
| HW-27 | Haptic actuator type for the DRV2605L | M19 | |
| HW-28 | Enclosure revision with every connector above, and whether it has a status light | enclosure | |
| HW-29 | Publish the missing files: MVZ-PSU-A1, MVZ-DMM-A1, power tree, parts list and `docs/hardware-status.md` | review of every driver | |

**The most urgent are HW-15, HW-12 and HW-13.** Isolation and the cut-off are safety decisions, and the pin shortage affects both boards. They should be settled before either board is ordered.

## Considered and left out

- **Frequency response plots with the generator.** The ADS1115 takes at most 860 samples a second, too slow for anything beyond a few hundred hertz.
- **Mains measurement.** The design has no isolation or protection for it.
- **Writing 125 kHz tags.** The RDM6300 only reads.
