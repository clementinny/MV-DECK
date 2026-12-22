# MVZ-PSU, revision A2

[Drawings](../../hardware/psu/mvz-psu.pdf) · KiCad project in `hardware/psu` · calculations in `tools/psu_design.py`

A 1 to 12 V, 1 A supply with a cut-off that does not depend on the firmware, the I²C bus or the converter. 74 parts on three sheets. **Schematic only. Nothing has been built or measured**, and the ranges are design targets.

## How the output is protected

```mermaid
flowchart LR
    bat["Battery 6 to 8.4 V"] --> f1["Fuse 4 A"] --> conv["TPS55289"] --> q1["Q1 · ideal diode"] --> q2["Q2 · disconnect"] --> ina["INA226 R010"] --> f2["Fuse 2 A"] --> out["Output"]
    wd["Watchdog TPS3431"] --> latch["Latch"]
    ov["Over-voltage TPS3700"] --> latch
    latch --> q2
    latch --> q1
```

| Fault | What acts | Needs firmware? |
| --- | --- | --- |
| Firmware hangs, ESP32 resets or the I²C bus locks | No falling edge on WDI: the watchdog trips the latch in 422 to 559 ms | no |
| Converter runs above its setting | The comparator trips the latch between 12.29 and 12.59 V | no |
| Current flows back from the load | LM5050-1 opens Q1 | no |
| The 3.3 V supply or the cable to MVZ-MAIN is lost | The gate driver loses its supply and Q2 opens | no |
| Overload | Converter's current limit, 1 A through 50 mΩ, and its short-circuit protection | sets the limit |
| Output higher than set but below 12 V | The firmware compares the INA226 with the setting | **yes** |
| Reversed battery | D1 conducts and F1 opens | no |

**The latch.** It starts tripped: the watchdog holds its output low for about 200 ms after power-up. A rising edge on `LATCH_RST` arms it, but only when neither cause is present, because the clear input overrides the clock. `LATCH_STAT` is high when tripped and `LATCH_CAUSE` is high while a cause is present. MVZ-MAIN pulls both high, so an unplugged cable also reads as tripped.

**Why two different MOSFET drivers.** At an output of 1 V, no ordinary high-side driver has enough voltage for a gate. The TPSI3050 makes its own 10 V, relative to Q2's source, at any output voltage. The LM5050-1 takes its supply from the battery and works from 1 V at its input.

## Calculated values

Run `python3 tools/psu_design.py`. The formulas come from the data sheets.

| Item | Value |
| --- | --- |
| Switching frequency, inductor | 400 kHz, 4.7 µH |
| Inductor peak at 6 V in, 12 V and 1 A out | 3.1 A. The inductor is rated above 10 A |
| Loop, five operating points, 30 and 60 µF effective | Crossover 6 to 24 kHz, phase margin 71 to 102° |
| Watchdog | 422 / 488 / 559 ms |
| Over-voltage trip | 12.29 / 12.44 / 12.59 V |
| Input switches on and off | 6.05 / 5.55 V |
| Loss in the two shunts at 1 A | 60 mW |

## Checks

| Check | Result |
| --- | --- |
| Connections read by KiCad against the intended ones | equal: 44 nets, 214 pins |
| ERC, KiCad 9.0.8, all severities | 0 errors, 0 warnings |
| Cable from MVZ-MAIN J150 to J3 | the same 12 signals in the same order (`tools/kicad/boards.py`) |

The project library holds four symbols that KiCad lacks, drawn from TI's pin tables, and the TPS55289 footprint from TI drawing 4226658/A. **Compare these with the data sheets first in a review.**

## Compatibility with the software

- The converter stays at 0x75 on the main bus and the INA226 at 0x41 on channel 1.
- The latch does not switch off the converter itself. It stays visible on I²C, so the firmware can still read its state after a trip.
- The present firmware does not send watchdog pulses. **With this board, the output stays off until it does.** That is intended.

## Still unknown, or needing attention in the review

1. **Margin at 12 V.** The converter can reach 12.18 V within its 1.5 % tolerance, and the earliest trip is 12.29 V. Overshoot after a load step may trip the latch. Measure it, then either limit the setting to about 11.8 V or raise the threshold.
2. **LM5050-1 with its supply below its input.** Here VS is 6 to 8.4 V while IN can be 12 V. The data sheet allows a separate supply but shows no gate voltage for this case. Measure Q1's gate voltage at 12 V out.
3. **Fuses.** The melting curves were not compared with the battery's short-circuit current, which is unknown.
4. **Capacitance.** The effective value under DC bias is assumed to be 30 to 60 µF.
5. **An outside source on the output** above about 13 V makes D2 conduct. F2 sits between the source and the board, but not between the source and D2. A strong source would destroy D2.
6. **Not isolated.** The output's negative terminal is the deck's ground.
7. The codes of Coilcraft, Littelfuse, Vishay, Samsung, Murata, Yageo and Würth parts were not checked against their makers' documents.
8. The PCB has not been drawn. The switching loop, the Kelvin connections of both shunts and the ground joint under U1 decide whether this circuit works as calculated.
