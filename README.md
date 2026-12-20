# MV-DECK

**A handheld Linux instrument for exploring radio signals and debugging embedded devices.**
Hardware design · P03 · Pre-assembly

![MV-DECK concept with a seven-inch touchscreen, navigation pad and rotary encoder](docs/concept.png)

*Enclosure concept render. The spectrum trace is illustrative. Hardware measurements are pending.*

[System schematic](docs/system.pdf) · [Control panel schematic](docs/panel.pdf) · [Pin map](hardware/pinmap.csv) · [Engineering notes](docs/design.md)

## Why build it?

When debugging a sensor node, I want to compare what arrives over a serial link with what I can see on a radio receiver. MV-DECK explores how to put both workflows in a handheld enclosure with a 7-inch touchscreen and physical controls that leave the display visible.

The design splits work between Linux and two microcontrollers. The NanoPi hosts the interface. An RP2040 handles the controls and serial interfaces. An ESP32 manages the sensor and radio buses.

## One constraint that changed the design

The first harness assigned ten switch contacts directly to the RP2040. That left too few pins for the planned serial ports and digital audio. P03 moves those contacts to an MCP23017 on a two-wire I²C bus. The two encoder channels stay on GPIO so the firmware can sample rotation independently of button polling.

The change frees **eight GPIOs net**. It also introduces a new failure mode. If the expander stops responding, the firmware must release any held keys. The [harness comparison](hardware/harness.csv) shows exactly which connections changed.

## What you can inspect today

| Area | Evidence | Still to verify |
| --- | --- | --- |
| Electrical design | Two KiCad signal views and [51 pin assignments](hardware/pinmap.csv) | Physical pinouts, logic levels, protection and PCB routing |
| Controls | [27 connector positions](hardware/harness.csv) and a consistency checker | Encoder response, key release and USB HID behavior |
| Mechanical design | Enclosure concept and replaceable sensor window | Fit, cable clearances and sensor reflections |
| Firmware | [ESP32 I²C presence probe](firmware/PresenceCheck/PresenceCheck.ino) | Target build, sensor identification and distance readings |
| Power | [Runtime sensitivity model](docs/power.md) | Load profiles, pack condition and conversion losses |

## Run the design checks

Use Python 3.10 or later from the repository root. No hardware or third-party Python packages are needed.

```sh
python tools/check_design.py
python -m unittest discover -s tests -v
```

The checker compares the controller pin map and harness with the exported [system](hardware/system/signals.csv) and [panel](hardware/panel/signals.csv) connections. The regression tests deliberately introduce faults, including a stale encoder assignment and a missing SPI connection.

## Next milestone

Bring up the display, USB controls and one distance sensor on a bench supply. Record the results against the [validation plan](docs/design.md#validation-plan) before committing to a carrier PCB or enclosure dimensions.

**Project scope** — This repository contains selected design exports and development tools. The schematics describe logical signals. Power circuitry, full application firmware and fabrication files are outside this revision.
