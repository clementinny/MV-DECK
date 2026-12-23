# MVZ-PSU, revision A3

[Schematic](../../hardware/psu/mvz-psu.pdf) · [board](../../hardware/psu/mvz-psu-board.pdf) · [parts list](../../hardware/psu/bom.csv) · KiCad project in `hardware/psu` · calculations in `tools/psu_design.py`

A 1 to 12 V, 1 A supply with a cut-off that does not depend on the firmware, the I²C bus or the converter. 71 parts to fit, on a 92 × 50 mm board. **Nothing has been built or measured**, and the ranges are design targets.

## How the output is protected

```mermaid
flowchart LR
    bat["Battery 6 to 8.4 V"] --> f1["Fuse 4 A"] --> conv["TPS55289"] --> q1["Q1 · ideal diode"] --> q2["Q2 · disconnect"] --> ina["INA226 R010"] --> d2["Clamp D2"] --> f2["Fuse 5 A, backup"] --> f3["Fuse 1.6 A, right wall"] --> out["Output"]
    wd["Watchdog and 3.3 V supervisor TPS3851"] --> latch["Latch"]
    ov["Over-voltage TPS3700"] --> latch
    lim["INA226 alert, limit follows the setting"] --> latch
    latch --> q2
    latch --> q1
```

| Fault | What acts | Needs firmware? |
| --- | --- | --- |
| Firmware hangs, ESP32 resets or the I²C bus locks | No falling edge on WDI: the watchdog trips the latch in 422 to 559 ms | no |
| Converter runs above its setting | The comparator trips the latch between 12.61 and 12.91 V | no |
| Current flows back from the load | LM5050-1 opens Q1 | no |
| The 3.3 V supply or the cable to MVZ-MAIN is lost | The gate driver loses its supply and Q2 opens | no |
| Overload | Converter's current limit, 1 A through 50 mΩ, and its short-circuit protection | sets the limit |
| Output higher than set but below 12.6 V | The INA226's alert trips the latch within about 2 ms, without the ESP32 | writes the limit with each new setting |
| The 3.3 V supply drops below 3.07 V | The supervisor trips the latch | no |
| Outside source, reversed or above 13.3 V | D2 conducts and the replaceable fuse opens | no |
| Reversed battery | D1 conducts and F1 opens | no |

**The latch.** It starts tripped: `RESET` of U5 is low from 0.8 V of supply until 200 ms after 3.3 V is good. Revision A2 relied on the output `WDO` of the TPS3431 instead, whose data sheet contradicts itself about its state at power-up. A rising edge on `LATCH_RST` arms it, but only when no cause is present, because the clear input overrides the clock. `LATCH_STAT` is high when tripped and `LATCH_CAUSE` is high while a cause is present. MVZ-MAIN pulls both high, so an unplugged cable also reads as tripped.

**Why two different MOSFET drivers.** At an output of 1 V, no ordinary high-side driver has enough voltage for a gate. The TPSI3050 makes its own 10 V, relative to Q2's source, at any output voltage. The LM5050-1 takes its supply from the battery and works from 1 V at its input.

## The board

92 × 50 mm with 3 mm corners, four copper layers, all parts on top. M3 holes at 4 mm from each edge, on an 84 × 42 mm rectangle.

| Layer | Use |
| --- | --- |
| Top | Parts, power paths, most signals |
| Inner 1 | Ground, without cuts |
| Inner 2 | 3.3 V, with an island of analogue ground under the converter |
| Bottom | Ground, battery and converter copper, some signals |

The converter follows the layout example in TI's data sheet:

- The input and output capacitors sit straight below pins 7, 9 and 11, with ground vias between them.
- The switching nodes stay on the top layer, between the inductor and the pins.
- Analogue ground meets power ground at one point, NT1, beside the VCC capacitor.
- Both shunts are measured from the inner edges of their pads. The track from U1 pin 12 stays apart from the output copper until it reaches R6.

`tools/kicad/psu_pcb.py` holds the placement, copper areas and critical tracks. Freerouting 1.9 connected the rest.

## Calculated values

Run `python3 tools/psu_design.py`. The formulas come from the data sheets.

| Item | Value |
| --- | --- |
| Switching frequency, inductor | 400 kHz, 4.7 µH |
| Inductor peak at 6 V in, 12 V and 1 A out | 3.1 A. The maker's sheet for the inductor gives at least 5.5 A for heating and 7.5 A for saturation |
| Loop, five operating points, 30 and 60 µF effective | Crossover 6 to 24 kHz, phase margin 71 to 102° |
| Watchdog | 422 / 488 / 559 ms |
| Over-voltage trip | 12.61 / 12.76 / 12.91 V |
| Input switches on and off | 6.05 / 5.55 V |
| Loss in the two shunts at 1 A | 60 mW |
| U1 temperature rise at 12 W out | about 45 to 70 °C. This assumes 88 % efficiency, all of the 1.6 W loss in U1, and TI's 27.5 to 43.4 °C/W. The inductor takes a share, so the real value should be lower |

## Checks

| Check | Result |
| --- | --- |
| Connections read by KiCad against the intended ones | equal: 46 nets, 221 pins |
| ERC, KiCad 9.0.8, all severities | 0 errors, 0 warnings |
| DRC, KiCad 9.0.8, all severities, with the comparison against the schematic | 0 errors, 0 warnings, 0 open connections. Minimum clearance 0.125 mm |
| The DRC itself | finds a short and a missing track that were put in on purpose |
| Cable from MVZ-MAIN J150 to J3 | the same 12 signals in the same order (`tools/kicad/boards.py`) |

The project library holds four symbols that KiCad lacks, drawn from TI's pin tables, and the TPS55289 footprint from TI drawing 4226658/A. **Compare these with the data sheets first in a review.**

## Compatibility with the software

- The converter stays at 0x75 on the main bus and the INA226 at 0x41 on channel 1.
- The latch does not switch off the converter itself. It stays visible on I²C, so the firmware can still read its state after a trip.
- With each new voltage setting, the firmware writes the INA226's bus over-voltage limit first. Alert register 0x07, mask register 0x06, not latched.
- R28 makes the output meter read 0.27 % low. The calibration removes it.
- The `dc-supply` firmware pulses the watchdog every 100 ms while the converter answers and does what was asked. It refuses the output without a working meter and cut-off. The default firmware has none of this, so the output stays off.

## Still unknown, or needing attention in the review

1. **Overshoot at 12 V.** The converter can reach 12.18 V within its 1.5 % tolerance, and the earliest trip is 12.61 V. That leaves 0.43 V for overshoot after a load step. Measure it.
2. **LM5050-1 with its supply below its input.** Here VS is 6 to 8.4 V while IN can be 12 V. The data sheet allows a separate supply but shows no gate voltage for this case. Measure Q1's gate voltage at 12 V out.
3. **Fuses.** The melting curves were not compared with the battery's short-circuit current, which is unknown.
4. **Capacitance.** The effective value under DC bias is assumed to be 30 to 60 µF.
5. **An outside source on the output.** The 1.6 A fuse on the right wall should open before F2. Their published melting values are close enough that a very strong source may open both. Test with a current-limited supply only.
6. **Not isolated.** The output's negative terminal is the deck's ground.
7. **Codes.** Every code exists in the LCSC catalogue with the expected value and package. The makers' data sheets of the passive parts were not all read. The one for the inductor was: its land pattern equals the footprint.
8. **C16 is a place without a part.** TI shows a filter capacitor on the current measurement but gives no value.
9. **Copper at pin 7.** About 2.3 A reaches it through a short 0.25 mm neck on top and three 0.3 mm vias from below. Measure its temperature at full load.
10. No simulation of the layout was run, and EMI is not estimated.
