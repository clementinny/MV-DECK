# MVZ-DMM, revision A2

[Schematic](../../hardware/dmm/mvz-dmm.pdf) · [board](../../hardware/dmm/mvz-dmm-board.pdf) · [parts list](../../hardware/dmm/bom.csv) · KiCad project in `hardware/dmm` · calculations in `tools/dmm_design.py`

An isolated multimeter for low voltage, on a 100 × 50 mm board with 82 parts to fit. **Nothing has been built or measured**, and the ranges are design targets.

> **Low voltage only: ±12 V DC, 6 V AC, 500 mA.** The isolation lets the meter float. It is not protection against the mains, and the inputs have no mains rating.

## Functions

| Function | Design range | How it is measured |
| --- | --- | --- |
| DC voltage | ±12 V | 10 MΩ divider to a 1.5 V bias. AIN0 minus AIN3 |
| AC voltage | 6 V RMS sine, 50 and 60 Hz | The same input at 860 samples per second. Firmware calculates the RMS value |
| Direct current | ±500 mA | 100 mΩ shunt and INA226 on its own terminal, behind a replaceable 630 mA fuse on the right wall |
| Resistance | to 1 MΩ | 3.0 V through 499 Ω, 10 kΩ, 100 kΩ or 1 MΩ. Compares AIN1 with AIN2 |
| Continuity | 30 Ω threshold | Resistance with 499 Ω, about 1.1 mA. The tone comes from the panel's speaker, or from the computer's sound output |
| Diode | 1.0 mA at 0.3 V, 0.85 mA at 0.7 V | The same source. The current falls as the diode's voltage rises: 0.44 mA at 1.8 V |
| Capacitance | 100 nF to 1000 µF | Charging curve through one of the four resistors |
| Power | from voltage and current | Calculated. The two are not sampled at the same moment |

**K1 separates the resistance circuit from the V terminal.** It is a signal relay with two contacts: one feeds the current, the other senses the voltage at the terminal, so the protection resistors do not add to the reading. It is open without power and after a reset, because the expander's pins start as inputs.

## Protection

| Event | What acts |
| --- | --- |
| 12 V on the V terminal in resistance mode | R18 and R19 limit the current to 3.6 mA, or 5.1 mA with reversed polarity |
| 30 V on the V terminal in resistance mode | 11.8 mA, 0.15 W in each resistor. D5 and D6 clamp it, and U4 takes it from the supply above 3.47 V |
| Static discharge | 9 MΩ in three 1206 resistors, and the open contacts of K1. With K1 closed, 2.2 kΩ and the clamps D5 and D6 |
| Overload on the mA terminal | The 630 mA fuse, with F1 (3 A) as backup. D2 and D3 carry the current until one opens |
| Loss of the main board's supply | K1 opens |

## The barrier

U1 (UCC12040, power) and U2 (ISO1640 in the wide package, I²C) are the only parts that cross it. A 7.2 mm strip has no copper on any layer. The file `mvz-dmm.kicad_dru` makes the DRC require 7 mm between the two sides.

Side 1 of the ISO1640 faces the measuring circuit. It pulls low only to 0.71 V at most. The parts there accept a low level up to 0.3 × 3.3 V = 0.99 V.

**Mounting.** H2 and H4 are on the floating side. Use nylon spacers and screws there, or the chassis bridges the barrier.

## For the firmware

| Address | Part | Use |
| --- | --- | --- |
| 0x49 | ADS1115 | AIN0 divider, AIN1 sense, AIN2 source, AIN3 bias |
| 0x44 | INA226 | Current. Its bus input reads the isolated 5 V |
| 0x22 | TCA9535 | See below |

| Expander pin | Net | Meaning |
| --- | --- | --- |
| P00 to P02 | MA0 to MA2 | Switch: 0 is 499 Ω, 1 is 10 kΩ, 2 is 100 kΩ, 3 is 1 MΩ, 4 to 7 discharge through 499 Ω |
| P03 | MEN | High enables the switch |
| P04 | K_EN | High closes K1 |
| P05, P06 | ADC_RDY, INA_ALERT | Inputs |
| P07 | SP7 | Spare, on TP1 |
| P10 to P17 | none | Set as outputs, low |

The driver is written: `firmware/drivers/src/dmm.rs`, tested against a model of this circuit, not on a board.

- **Open leads read about +1.5 V, not zero.** The divider ends at the bias. Terminal voltage = bias + (AIN0 − AIN3) × 10.03. The application says so beside the reading.
- In resistance mode the divider stays connected. The firmware takes its 10 MΩ and 1.5 V into account, which matters above about 10 kΩ.
- K1 closes only when the V terminal is between −0.3 and 3.3 V, and opens when the sense or source input leaves −0.05 V to the reference + 0.05 V. It stays open in the voltage, current and power functions.
- A capacitor is discharged before and after each measurement. 1000 µF needs about 12 s to fall to 1 %.
- At 860 samples per second there are 17 samples per cycle at 50 Hz. Distorted waveforms are outside the design range.

## The board

Four layers: parts and signals, ground, 3.3 V, signals and ground. M3 holes sit 4 mm from each edge, on a 92 × 42 mm rectangle. J1 to the main board is on the left. The terminals leave from J2 on the right, to three 4 mm sockets on the enclosure.

## Checks

| Check | Result |
| --- | --- |
| Connections read by KiCad against the intended ones | equal: 52 nets, 266 pins |
| ERC, KiCad 9.0.8, all severities | 0 errors, 0 warnings |
| DRC with the comparison against the schematic | 0 errors, 0 warnings, 0 open connections |
| The barrier rule itself | finds a track that was put 5.95 mm from the other side on purpose |
| Cable from MVZ-MAIN J151 to J1 | the same 6 signals in the same order |

ERC missed one mistake that a comparison with the data sheet found: the TLV431 has a different pin order from the TL431 in the same package. The project now has its own symbol.

## Still unknown, or needing attention in the review

1. **Accuracy is not stated.** The four range resistors are 0.1 %, the divider's top resistors 1 %. The meter needs calibration against a known instrument.
2. **K1 at very small currents.** [Omron's sheet](https://omronfs.omron.com/en_US/ecb/products/pdf/en-g6k.pdf) gives 10 µA at 10 mV as the reference for its failure rate. In the 1 MΩ range the current is 1.6 µA. Check that range for unstable readings, or accept a lower limit.
3. **K1's pins** were compared with Omron's drawing and match: coil + on 1 and − on 8, common 3 and 6, closing contacts 4 and 5.
4. **Leakage** of D5 and D6 disturbs the 1 MΩ range. Nexperia gives at most 5 nA at 25 °C, which is up to 0.3 % of the 1.6 µA there.
5. **INA226 with negative current.** Its ground now sits at −0.23 V, so both inputs stay about 0.18 V above it at −500 mA. The low level it accepts on I²C is then about 0.83 V, only 0.12 V above the highest low level of the ISO1640. Check the bus with an oscilloscope.
6. **Voltage drop.** The 630 mA fuse adds roughly 0.2 Ω to the 0.1 Ω shunt. Measure the total.
7. **Noise** from U1 and U5 on the readings is not estimated. Measure it with shorted leads.
8. **AC reading.** The converter averages over each sample. That lowers the result by about 0.55 % at 50 Hz and 0.80 % at 60 Hz. The firmware corrects it.
9. No safety standard has been assessed.
