# MVZ-RF, revision A1

[Drawing](../../hardware/rf/mvz-rf.pdf) · [board](../../hardware/rf/mvz-rf-board.pdf) · KiCad project in `hardware/rf` · calculations in `tools/rf_design.py`

A small passive and switching board between the ADF4351 module, the 20 dB amplifier and the RTL-SDR. 80 × 58 mm, four layers, 45 parts.

**Cables only.** The generator has strong harmonics below 2200 MHz and this board has no filter. Do not connect an antenna to any of its sockets.

## What it does

| Part | Function |
| --- | --- |
| U1, U2, HMC849ALP4CE | Take the amplifier into the path or bypass it. One line, `AMP_INSERT`, moves both |
| R11 to R16 | 10 dB behind the amplifier: 5 dBm + 20 dB − 10 dB is +15 dBm at the output, and the amplifier sees a good load |
| R21 to R36 | SDR guard: a separate 20 dB path with its own two sockets. Nothing can switch it off |
| J8 | 5 V for the amplifier, from the main board's switch U53 |

`AMP_INSERT` has a pull-down, so the amplifier is bypassed at rest. The main board also keeps its 5 V off until the firmware asks for it. **Without 3.3 V the data sheet does not specify the switches.** Turn the generator off first.

A relay was the other choice. The switch was preferred because its data sheet gives its limits over the whole range, DC to 6 GHz: about 1 dB of loss up to 4 GHz, and +31 dBm through at 3 V, 6 dB above the highest level here. Its unused input is terminated, up to +26.5 dBm.

## Levels

The generator module gives at most +5 dBm. The 20 dB of the amplifier is its nominal gain. Losses of switches and cables are not counted, so real levels are lower.

| Between generator and receiver | Amplifier bypassed | Amplifier in the path |
| --- | --- | --- |
| Nothing | +5 dBm | +15 dBm |
| Guard, 20 dB | −15 dBm | −5 dBm |
| Guard and the 30 dB attenuator | −45 dBm | −35 dBm |

- The guard alone keeps the receiver at least 15 dB below +10 dBm, the level that a third party gives as damaging. It is not enough for the application's limit of −20 dBm. **Add the 30 dB attenuator for measurements.**
- The guard takes +25 dBm, which is the amplifier connected directly to it. The hardest-working resistor then dissipates 83 mW of its 100 mW.
- An attenuator placed directly at the amplifier's output, before J4, needs a rating of at least 0.5 W.

## Checks

| Check | Result |
| --- | --- |
| Connections read by KiCad against the intended ones | equal: 25 nets, 119 pins |
| ERC, KiCad 9.0.8, all severities | 0 errors, 0 warnings |
| DRC with the board compared to the schematic | 0 errors, 0 warnings, nothing unconnected |
| One attenuator | 10.04 dB, 49.8 Ω |
| Line of 0.36 mm, 0.21 mm above ground, εr 4.4 | 50 to 54 Ω by two formulas |

## Shielding

- Ground on all four layers, joined by vias every 2.5 mm. The guard has its own strip along the lower edge.
- The generator, the amplifier and this board go together into one closed metal box with SMA feedthroughs. The receiver stays outside it.
- The four mounting holes connect the board's ground to that box.
- Leakage has not been calculated. Measure it with the receiver's input terminated in 50 Ω.

## Still unknown

| Item | Effect |
| --- | --- |
| The maker's real layer stack | The width of the lines. Order with 50 Ω impedance control, or send the stack back for a new width |
| Behaviour of 0603 resistors above about 1 GHz | The attenuation drifts. Sweep the board and store a correction |
| Amplifier: real gain, compression, supply current, and stability with this load | The levels above, and U53's limit |
| Supply and logic level of the ADF4351 board V1.5 | Do not connect J125 before reading its marking |
| Input limit of the RTL-SDR | No figure from its maker |
| Lower frequency end: 1 nF blocks add 4.5 Ω each at 35 MHz | Small ripple, corrected by the same sweep |

## To review independently

1. The truth table: control high joins RFC with RF1, control low with RF2. EN stays low.
2. The switches have the same pin order, so the amplifier's sockets are on opposite edges and no RF lines cross.
3. The footprint of the SMA edge sockets against Samtec's drawing, and a board thickness of 1.6 mm.
4. The ground opening below each socket's centre pad. It was chosen by rule, not simulated.

Source: [HMC849ALP4CE data sheet, LCSC copy](https://datasheet.lcsc.com/datasheet/pdf/e4cdd9c5ac280bfee953e765b08a9b8d.pdf).
