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
| USB hub (U11) | Touchscreen, RP2040, RTL-SDR, one free port | NanoPi's USB-A port |
| Multimeter board, isolated | INA226 R100, ADS1115 and its own control lines, behind an ISO1640 and an isolated supply | ESP32 over I²C |
| RF bench, external boards | ADF4351 generator, optional amplifier, attenuators, RTL-SDR as the receiver | ESP32 for control, USB for the receiver |

Rules every feature follows:

1. **One path for data.** A module is read by its controller, sent as a versioned message, and reaches applications through the hardware abstraction layer. Applications never touch a device directly. The RTL-SDR and Linux's own Wi-Fi are the exceptions, because their data does not fit the serial link.
2. **The controller describes itself.** Limits, steps and supported controls come from the device. The app offers nothing that was not reported.
3. **Simulator first, same interface.** A feature gets its message format, simulator and application before its driver.
4. **Outputs are off by default** and need a deliberate action: the DC supply, the generator and every transmitter.
5. **No invented values.** Missing data is shown as missing.
6. **Order of work:** hardware decision, message format, simulator and application, driver tested off the board, bench check, and only then *hardware validated*.

## Hardware decisions for the next revision

Taken on 22 December 2026. They settle the direction. **None of the figures below has been measured**, and none counts as validated until its bench check has run.

| ID | Decision | Still to settle |
| --- | --- | --- |
| HW-06 | U32 measures the deck's own supply, at 0x40 | Its shunt value; see below |
| HW-11 | DC supply output: INA226 R010 at 0x41 | Bus, and before or after the disconnect |
| HW-12 | Independent hardware watchdog, physical disconnect, reverse-current and over-voltage protection, off by default | Parts, thresholds, and how a trip is reported and cleared |
| HW-13 | MCP23017 at 0x21 for slow control lines, a second one at 0x22 on the multimeter's side. GPIO26 is a candidate for the watchdog pulse | GPIO26 is drawn as the LoRa module's RXEN; free only once HW-21 shows it is not needed |
| HW-14 | Multimeter functions: DC and AC voltage, DC current, resistance, capacitance, diode, continuity, power. Its own ADS1115 at 0x49 and INA226 R100 at 0x44 | Ranges, input circuits, AC method, buzzer |
| HW-15 | The multimeter is galvanically isolated: ISO1640 and an isolated DC/DC supply. Low-voltage, low-energy circuits only, never 230 V | Creepage, clearance and an insulation test |
| HW-18 | Battery: Great Power ICR18650, 2S2P, 7.4 V, 3600 mAh, 26.64 Wh, made on 20 July 2023 | Cell and BMS ratings, charger, gauge |
| HW-24 | The camera moves to a later revision, so one USB port is free | |
| HW-30 | RF generator: ADF4351 EVAL Board V1.5, 35 to 4400 MHz | Wiring; see below |
| HW-31 | RF amplifier, 5 to 6000 MHz, nominal 20 dB, 5 V: optional, with a bypass and protection for the receiver | Attenuators, bypass, and the receiver's real limit |

### Risks these decisions leave open

1. **U32 may have the wrong shunt.** With R100, the usual one, it stops at 0.82 A. The loads assumed in [power.md](power.md), 8 to 16 W, are 1.1 to 2.2 A from a 7.4 V pack. It needs R010 or similar.
2. **The RF generator needs lines the ESP32 does not have.** It shares SPI clock and data, but needs a latch line and an enable line of its own. Both are slow enough for the expander at 0x21. The enable line needs a resistor that keeps the generator off without firmware.
3. **The amplifier can destroy the receiver.** The generator's highest nominal level, +5 dBm, becomes +25 dBm. The app refuses to switch on above **−20 dBm** at the receiver. That is a cautious choice for this project, not the receiver's rating, and it relies on the attenuation the person enters.
4. **The generator is not a clean sine.** Below 2200 MHz its output comes from a divider and has strong harmonics. Into an antenna it would transmit on several bands at once. It is for cables only.
5. **The multimeter reads less than 0.82 A** with R100. A 1 A range needs another shunt.
6. **The battery is over three years old.** Its capacity and internal resistance have to be measured before any runtime is quoted. At 6 V, 12 W from the DC supply alone draws more than 2 A from the pack.
7. **I²C through the isolator.** One side of an ISO1640 does not pull fully to ground. Check its low level against the ESP32 and the TCA9548A, and keep the bus short.

### I²C addresses

The map is [`addresses.csv`](addresses.csv). CI checks that no two devices can answer at one address at the same time: the main bus and the isolated segment are always visible, together with one multiplexer channel. The chosen addresses pass. They still have to be read on the assembled modules, because several arrive set to 0x40.

### What the two shunts give

Calculated from the INA226's 2.5 µV step and ±81.92 mV range. These are resolutions, not accuracies.

| Shunt | Step | Range | Used for |
| --- | ---: | ---: | --- |
| R010, 10 mΩ | 0.25 mA | ±8.19 A | DC supply output |
| R100, 100 mΩ | 0.025 mA | ±0.819 A | Multimeter |

The INA226 reads its bus voltage in 1.25 mV steps and only above ground. Negative and AC voltages need the ADS1115 and an analogue front end.

### Remaining differences from the drawings

Revision P03 shows none of the parts above. Also still open: the exact Wi-Fi module (drawn as "AC200", to be confirmed with FriendlyElec), battery monitoring, a buzzer, and the GPS, whose receive line is not connected. The MVZ-PSU and MVZ-DMM files are not in this repository, so their schematics cannot be checked against the firmware.

## What can be done before the parts arrive

| Work | State |
| --- | --- |
| RF bench: generator, sweep, component tester, with a simulated receiver and parts | done |
| Multimeter application on simulated readings | done |
| Drivers for ADF4351, INA226 at any address, MCP23017 and ADS1115, tested off the board | done |
| Reading the DC supply's output meter when one is found at 0x41 | done |
| Fixed gain on the RTL-SDR, needed to compare two sweeps | written; never run with a receiver |
| Device Manager, which will also confirm every I²C address (M14) | can start |
| Serial terminal, Modbus and NMEA decoders (M15) | can start |
| Field timeline, triggers and File Manager (M16) | can start |
| Multimeter driver; RF generator in the ESP32 firmware | waits for HW-14 and HW-30 |

## Milestones

M1 to M13 are done; [software-status.md](software-status.md) has the evidence. When the boards arrive, bring-up (checks B1 to B14) goes ahead of everything below.

| Milestone | Result | Hardware decisions first |
| --- | --- | --- |
| **M14** | **Device Manager**: every module is reported as found, missing or failing, with a check at start-up. Pad navigation inside every application | none |
| **M15** | **Wired interfaces**: serial terminal, RS232, RS485, CAN listening, Modbus and NMEA decoders | none for the software; HW-22 for the bench |
| **M16** | **Field timeline**: power, radio, serial messages and position on one time axis, triggers, fault history, File Manager, jobs | none |
| **M17** | **Multimeter**: message format, simulator and application are done; the driver follows the board | HW-14, HW-16 for the driver |
| **M18** | **DC supply, revision A2**: measured output (written, B14 pending), independent cut-off, I–V sweep | HW-11, HW-12, HW-13 |
| **M19** | **Field sensors**: motion, clock, GPS, audio, haptics | HW-26, HW-27 |
| **M20** | **Radio**: transmit guard, then LoRa, CC1101 and nRF24 reception and link tests, signal map | HW-21 |
| **M21** | **Tags and infrared**: NFC, 125 kHz, infrared | none |
| **M22** | **Wireless diagnostics**: Wi-Fi and Bluetooth on Linux | HW-19 |
| **M23** | **Battery and power**: battery state, remaining time, power saving, safe shutdown | HW-18, HW-23 |
| **M24** | **RF bench**: generator, sweep and component tester are done on the simulator; the firmware follows the wiring | HW-30, HW-31 |

M14 to M16 need no decision and can start now.

## Decisions still needed from Codex

HW-01 to HW-10 are in [software-status.md](software-status.md#for-codex).

| ID | Decision | Blocks | Proposal |
| --- | --- | --- | --- |
| HW-16 | Connectors for measurement leads, with maximum voltage and current, fuse and input protection | M17 | External leads go only to the isolated multimeter |
| HW-17 | What the MCP4725 drives | generator level | Leave it unused until the analogue stage is drawn |
| HW-19 | Exact M.2 Wi-Fi module, its Linux driver, and whether it has Bluetooth. Being asked at FriendlyElec | M22 | |
| HW-20 | NanoPi variant actually bought: memory and eMMC. The specification says 4 GB and 64 GB | installation guide | Vasi confirms from the order |
| HW-21 | Core1262 wiring: are RXEN and TXEN needed, oscillator type, antennas per radio, permitted bands. Decides whether GPIO26 is free | M18, M20 | |
| HW-22 | External connectors, protection and termination for RS232, RS485 and CAN | M15 bench | Switchable 120 Ω on RS485 and CAN |
| HW-23 | Screen brightness control and power button | M23 | |
| HW-25 | Lines that let the NanoPi reprogram the ESP32 and RP2040 | reflashing | |
| HW-26 | Whether the NanoPi or a controller must send settings to the GPS | M19 | Not needed for the first version |
| HW-27 | Haptic actuator type for the DRV2605L | M19 | |
| HW-28 | Enclosure revision with every connector above, and whether it has a status light | enclosure | |
| HW-29 | Publish the missing files: MVZ-PSU, MVZ-DMM, power tree, parts list and `docs/hardware-status.md` | review of every driver | |
| HW-32 | A directional bridge, for return loss and antenna matching | RF reflections | Optional; not for the first version |

For **HW-30**, please give: which expander contacts drive the latch and enable lines, the resistor that keeps the generator off, the reference oscillator's marking (25 MHz is assumed), the supply, and whether lock detect is read. For **HW-31**: the attenuators to buy (at least 20 and 30 dB, rated to 4.4 GHz), how the amplifier is bypassed, and the receiver's highest safe input.

**The most urgent are HW-12, HW-14 and HW-21**: the cut-off is a safety part, and the other two hold back both new boards.

## Considered and left out

- **Frequency response plots with the generator.** The ADS1115 takes at most 860 samples a second, too slow for anything beyond a few hundred hertz.
- **Mains measurement.** The multimeter's isolation protects the deck, not the person, and is not rated for it.
- **Full network analysis.** Generator and receiver share no reference, so there is no phase. The component tester gives loss against frequency only.
- **Transmitting with the RF generator.** It has no filter, no licence and no reason to.
- **Writing 125 kHz tags.** The RDM6300 only reads.
