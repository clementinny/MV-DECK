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

Taken on 22 December 2026, in two rounds. They settle the direction. **Nothing below has been built or measured**, the schematics are not ready for manufacture, and no figure counts as validated until its bench check has run.

| ID | Decision | Still to settle |
| --- | --- | --- |
| HW-06 | U32 measures the deck's own supply: INA226 with **R010**, 0x40, channel 1 | |
| HW-11 | DC supply output: INA226 R010, 0x41, **after the physical disconnect**, on channel 1 beside U32 | |
| HW-12 | Watchdog **TPS3431**, pulse every 100 ms, nominal timeout 500 ms. Its WDO output, active low, sets a hardware latch that drives the disconnect: back-to-back MOSFETs. Over-voltage trips at 12.5 V. The latch holds until an explicit reset with every safety condition met | Power parts, the latch, its reset and status lines: schematic P04. See the timing below |
| HW-13 | MCP23017 at 0x21 for slow control lines | The multimeter's expander: see the clash below |
| HW-14 | Multimeter ranges: ±12 V DC; 6 V RMS AC, sine, 50/60 Hz; 500 mA DC; up to 1 MΩ; 100 nF to 1000 µF; diode test at 1 mA; continuity below 30 Ω. AC through the ADS1115 with RMS in software. Never 230 V | The analogue circuits, and where the buzzer connects |
| HW-15 | Isolated multimeter: ISO1640 and an isolated DC/DC supply. Side 1 on the multimeter, side 2 towards the TCA9548A, both at 3.3 V, 100 kHz at first | Which I²C segment, pull-ups, creepage and an insulation test |
| HW-18 | Battery: Great Power ICR18650, 2S2P, 7.4 V, 3600 mAh, 26.64 Wh, made on 20 July 2023 | Real capacity, resistance, BMS limits, charger, gauge |
| HW-19 | Wi-Fi 5 and Bluetooth 5.0 on the M.2 SDIO module "AC200". FriendlyELEC's wiki names one supported SDIO module, the **RTL8822CS** | Read the chip on the board |
| HW-20 | NanoPi R76S with 4 GB RAM and 64 GB eMMC | |
| HW-21 | The Core1262-HF needs RXEN and TXEN, so **GPIO26 is not free** | A pin for the watchdog pulse; see the proposal below |
| HW-24 | The camera moves to a later revision, so one USB port is free | |
| HW-30 | ADF4351: LE, CE and lock detect through the expander at 0x21, a pull-down on CE, SPI shared one transfer at a time | Expander contacts, reference oscillator, supply |
| HW-31 | 20 and 30 dB attenuators and a 50 Ω terminator are being bought. The amplifier stays, with a bypass. The −20 dBm limit applies to the estimated level at the SDR's input, after attenuation, and does not replace physical protection | The SDR's real limit |

### Problems found in these decisions

1. **An MCP23017 does not fit on side 1 of the ISO1640.** At 3.3 V it needs a low level below 0.2 × VDD = **0.66 V**. Side 1 gives up to **0.71 V**. It may work on the bench and fail with temperature. The ADS1115 and INA226 accept up to 0.3 × VDD = 0.99 V, so they are fine. *Proposal:* use a TCA9535 at 0x22 on that side, which also accepts 0.3 × VDD, or turn the isolator round if the deck side passes the same check. The deck's own MCP23017 would then be the part to check.
2. **All eight TCA9548A channels are taken.** "Side 2 towards the TCA9548A" can mean its upstream bus, which is what [`addresses.csv`](addresses.csv) assumes, or a channel shared with another device.
3. **12.5 V over-voltage protects a 12 V load only.** At a setting of 3.3 V, a fault can still put 12.5 V on the load. The converter's own tolerance and overshoot must also stay under it. *Proposal:* keep it as the last limit, and let the firmware compare the output with its setting.
4. **"The existing buzzer" is not in revision P03.** No signal, pin or part for it is drawn.
5. **Capacity of 1000 µF and 1 MΩ need very different test currents.** The front end needs switched ranges, and so control lines from the isolated expander.

### Watchdog timing

From the TPS3431 data sheet, calculated and not measured. With a capacitor on CWD the timeout is 77.4 ms per nF plus 55 ms.

| Item | Value |
| --- | --- |
| Capacitor for 500 ms | 5.75 nF; the standard 5.6 nF gives 488 ms |
| Spread of the part, then with a 5 % capacitor | 442 to 535 ms, then about 420 to 561 ms |
| Missed pulses before a trip, at 100 ms | at least 4 |
| WDO stays low | 170 to 230 ms only, so the latch is required |

- Only a **falling edge** counts. The firmware must make a full pulse every 100 ms; toggling once per 100 ms gives an edge every 200 ms.
- The pulse must come from the loop that supervises the supply, never from a timer or PWM that keeps running when the firmware hangs.
- One firmware wait lasted up to 500 ms, when the distance sensor stopped answering. It is now 80 ms, and the sensor is not started while the DC output is on.
- **Proposal for the pin:** drive the watchdog input from a contact of the MCP23017 at 0x21. No ESP32 pin is needed, and the pulse then proves that both the firmware and the I²C bus work. Losing the bus is exactly the case where the converter can no longer be switched off. A pulse takes about 0.6 ms of the bus.
- This is separate from the 1 s host link rule (P-06), which switches off through the converter and does not trip the latch.

### Remaining RF limits

- At worst, +5 dBm with the amplifier gives +25 dBm. Both attenuators in series, 50 dB, bring that to −25 dBm, inside the limit. Either one alone does not. The attenuator after the amplifier must be rated for at least 0.5 W.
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

Revision P03 shows none of the new parts. Also open: battery monitoring and the GPS, whose receive line is not connected. The MVZ-PSU and MVZ-DMM schematics will be published when their design is finished; until then those functions stay in the simulator.

## What can be done before the parts arrive

| Work | State |
| --- | --- |
| RF bench: generator, sweep, component tester, with a simulated receiver and parts | done |
| Multimeter application on simulated readings | done |
| Drivers for ADF4351, INA226 at any address, MCP23017 and ADS1115, tested off the board | done |
| Reading the DC supply's output meter when one is found at 0x41 on channel 1 | done |
| Multimeter ranges reported by the controller; RMS calculation for 50 and 60 Hz, tested off the board | done |
| Safety cut-off: message, latch rule, simulator and display | done; the firmware reads it once the lines exist |
| Bluetooth through BlueZ, and checks for the RTL8822CS and its driver | done; tried only with a stand-in BlueZ |
| Fixed gain on the RTL-SDR, needed to compare two sweeps | written; never run with a receiver |
| Device Manager, which will also confirm every I²C address (M14) | can start |
| Serial terminal, Modbus and NMEA decoders (M15) | can start |
| Field timeline, triggers and File Manager (M16) | can start |
| Multimeter driver; RF generator and watchdog pulse in the ESP32 firmware | waits for the circuits and contact numbers |

## Milestones

M1 to M13 are done; [software-status.md](software-status.md) has the evidence. When the boards arrive, bring-up (checks B1 to B14) goes ahead of everything below.

| Milestone | Result | Hardware decisions first |
| --- | --- | --- |
| **M14** | **Device Manager**: every module is reported as found, missing or failing, with a check at start-up. Pad navigation inside every application | none |
| **M15** | **Wired interfaces**: serial terminal, RS232, RS485, CAN listening, Modbus and NMEA decoders | none for the software; HW-22 for the bench |
| **M16** | **Field timeline**: power, radio, serial messages and position on one time axis, triggers, fault history, File Manager, jobs | none |
| **M17** | **Multimeter**: message format, simulator and application are done; the driver follows the board | HW-14 circuits, HW-16 for the driver |
| **M18** | **DC supply, revision A2**: measured output (written, B14 pending), independent cut-off, I–V sweep | HW-12 schematic, HW-13 |
| **M19** | **Field sensors**: motion, clock, GPS, audio, haptics | HW-26, HW-27 |
| **M20** | **Radio**: transmit guard, then LoRa, CC1101 and nRF24 reception and link tests, signal map | HW-21 |
| **M21** | **Tags and infrared**: NFC, 125 kHz, infrared | none |
| **M22** | **Wireless diagnostics**: Bluetooth is done on the software side; Wi-Fi networks and channels follow | the module on the board |
| **M23** | **Battery and power**: battery state, remaining time, power saving, safe shutdown | HW-18, HW-23 |
| **M24** | **RF bench**: generator, sweep and component tester are done on the simulator; the firmware follows the wiring | HW-30, HW-31 |

M14 to M16 need no decision and can start now.

## Decisions still needed from Codex

HW-01 to HW-10 are in [software-status.md](software-status.md#for-codex).

| ID | Decision | Blocks | Proposal |
| --- | --- | --- | --- |
| HW-16 | Connectors for measurement leads, with maximum voltage and current, fuse and input protection | M17 | External leads go only to the isolated multimeter |
| HW-17 | What the MCP4725 drives | generator level | Leave it unused until the analogue stage is drawn |
| HW-21 | Core1262 oscillator type, antennas per radio, permitted bands, and the new pin allocation | M18, M20 | Watchdog pulse from the expander |
| HW-22 | External connectors, protection and termination for RS232, RS485 and CAN | M15 bench | Switchable 120 Ω on RS485 and CAN |
| HW-23 | Screen brightness control and power button | M23 | |
| HW-25 | Lines that let the NanoPi reprogram the ESP32 and RP2040 | reflashing | |
| HW-26 | Whether the NanoPi or a controller must send settings to the GPS | M19 | Not needed for the first version |
| HW-27 | Haptic actuator type for the DRV2605L | M19 | |
| HW-28 | Enclosure revision with every connector above, and whether it has a status light | enclosure | |
| HW-29 | Publish the missing files: MVZ-PSU, MVZ-DMM, power tree, parts list and `docs/hardware-status.md` | review of every driver | |
| HW-32 | A directional bridge, for return loss and antenna matching | RF reflections | Optional; not for the first version |

**The most urgent:**

1. **HW-13, HW-15**: the expander behind the isolator, and the segment the isolator joins.
2. **HW-12**: whether the watchdog pulse may come from the expander, and which contacts carry pulse, latch status, cause and reset.
3. **HW-14**: the analogue circuits and the buzzer's connection.
4. **HW-30**: expander contacts for LE, CE and lock detect, the marking on the reference oscillator (25 MHz is assumed), and the board's supply.

## Considered and left out

- **Frequency response plots with the generator.** The ADS1115 takes at most 860 samples a second, too slow for anything beyond a few hundred hertz.
- **Mains measurement.** The multimeter's isolation protects the deck, not the person, and is not rated for it.
- **Full network analysis.** Generator and receiver share no reference, so there is no phase. The component tester gives loss against frequency only.
- **Transmitting with the RF generator.** It has no filter, no licence and no reason to.
- **Writing 125 kHz tags.** The RDM6300 only reads.
