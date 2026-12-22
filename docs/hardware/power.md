# Power and heat budget

The loads are in [`hardware/loads.csv`](../../hardware/loads.csv). `python3 tools/hw_budget.py` adds them up. **Nothing here has been measured.** A *limit* comes from a switch on the board or a stated rating, and an *estimate* has to be replaced by a measurement.

<!-- budget:start -->
| Load | Rail | Typical | Largest | Basis |
| --- | --- | ---: | ---: | --- |
| NanoPi R76S without its USB port | 5V | 0.8 A | 2.5 A | limit: Schematic: 5 V at 4 A input less the 1.5 A USB port. Typical is an estimate |
| 7 inch screen | 5V | 0.6 A | 1.5 A | limit: Switch U52 limits it to 1.5 A. Typical is an estimate |
| USB hub with SDR and RP2040 and touch | 5V | 0.5 A | 1.5 A | limit: Switch U51 limits it to 1.5 A. Typical is an estimate |
| Speaker amplifier | 5V | 0.05 A | 0.7 A | estimate: About 3.2 W into 4 ohm |
| ADF4351 board | 5V | 0 A | 0.2 A | estimate: Board not measured |
| RF amplifier | 5V | 0 A | 0.5 A | limit: Switch U53 limits it to 0.5 A |
| Isolated multimeter | 5V | 0 A | 0.25 A | estimate: Budget given to the MVZ-DMM design |
| 125 kHz tag reader | 5V | 0.03 A | 0.05 A | estimate: Module not measured |
| Infrared LED | 5V | 0 A | 0.09 A | calculated: (5 - 1.35) V / 41 ohm while sending |
| ESP32 | 3V3 | 0.1 A | 0.5 A | estimate: Allowance for Wi-Fi peaks. This firmware does not use Wi-Fi |
| LoRa transmitter | 3V3 | 0.01 A | 0.12 A | estimate: One radio sends at a time |
| CC1101 and nRF24L01+ listening | 3V3 | 0.03 A | 0.05 A | estimate: Modules not measured |
| PN532 tag reader | 3V3 | 0 A | 0.15 A | estimate: Module not measured |
| Sensors and GPS | 3V3 | 0.05 A | 0.1 A | estimate: Modules not measured |
| CAN transceiver and logic | 3V3 | 0.02 A | 0.07 A | estimate: Sending into 60 ohm |
| DC supply output 12 V at 1 A | BATT | 0 W | 12 W | target: Watts and not amperes. The design target of MVZ-PSU |

| Result | Typical | Everything at its largest |
| --- | ---: | ---: |
| 3.3 V rail | 0.2 A | 1.0 A |
| 5 V rail, all of it | 2.1 A | 8.0 A |
| Into the DC supply | 0.0 W | 13.6 W |
| From the battery | 11.6 W | 57.2 W |
| Heat inside the case | 11.6 W | 45.2 W |

| Battery | Typical | Largest | Largest, as a multiple of capacity |
| --- | ---: | ---: | ---: |
| full, 8.4 V | 1.4 A | 6.8 A | 1.9 C |
| nominal, 7.4 V | 1.6 A | 7.7 A | 2.1 C |
| nearly empty, 6.4 V | 1.8 A | 8.9 A | 2.5 C |

At the typical load, 85 % of 26.64 Wh lasts about 2.0 hours.
<!-- budget:end -->

Assumed efficiency: 92 % for the 5 V converter, 90 % for the 3.3 V converter and 88 % for the DC supply. The 12 W of the DC supply's load leaves the case and is not counted as heat.

## What this means

1. **The battery cannot be assumed to carry everything at once.** With every load at its largest, it would have to give 1.9 to 2.5 times its capacity per hour. No data sheet was found for the Great Power 1800 mAh cell, and the limit of its protection board is unknown.
2. **Rule until the cell is identified:** at most **3.6 A** from the battery, which is 1 C. That is 23 W when nearly empty. The typical load fits. The DC supply at 12 W fits only with the screen dimmed or the RF amplifier off. The protection board, the fuse and the software limit will follow this number.
3. **The NanoPi needs its own 5 V path.** Its schematic is drawn for 5 V at 4 A on USB-C. It does not take 12 V. MVZ-PWR therefore gets two 5 V converters: one for the NanoPi and one for MVZ-MAIN.
4. **MVZ-MAIN takes up to 5.5 A.** Its connector has two contacts for 5 V and two for ground.

## Heat

A closed plastic case loses heat at roughly 8 to 10 W per square metre and degree. This is a rule of thumb.

| Case | Outside area | Typical load | Everything at its largest |
| --- | ---: | ---: | ---: |
| 190 × 120 × 40 mm, an example size | 0.070 m² | 17 to 21 °C warmer inside | 64 to 80 °C warmer inside |

So the case needs vents, or metal plates against the NanoPi and the converters. Running everything at its largest is not a continuous mode. The board temperature should limit the load. [Case and cables](mechanics.md) has the numbers for the proposed case.
