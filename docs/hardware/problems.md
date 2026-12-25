# Problems found in the review

Every schematic was read again against the makers' data sheets, on 22 December 2026. ERC and DRC had passed before, and did not show any of these. **Nothing has been built or measured**, so "fixed" means fixed in the drawing.

- **Critical:** could leave an output on, or start a fire, without a warning.
- **Important:** could damage a part or give wrong readings.
- **Minor:** costs time, money or accuracy.

## Critical

| ID | Board | Problem | State |
| --- | --- | --- | --- |
| C1 | PSU | **The latch was not certain to start tripped.** It relied on output `WDO` of the TPS3431 being low at power-up. The data sheet says so in one place and the opposite in another. With `WDO` high, the latch starts in an undefined state | Fixed in A3. A TPS3851 drives the latch with `RESET`, which is low from 0.8 V until 200 ms after 3.3 V is good. `WDO` is joined to it |
| C2 | DMM | **Mains on the V terminal would have met a surge clamp with no fuse before it.** D1 conducts above 37 V and is connected straight across V and COM. A wrong use at 230 V could burn the board | Fixed in A2. D1 is gone. In voltage mode only 10 MΩ connects V and COM. In resistance mode 2.2 kΩ does, good for 30 V. The meter is still not allowed on the mains |
| C3 | Battery | **The packs are more than three years old, and their current limit and inner protection are unknown.** The owner reports that both work well. Its capacity in a data sheet would not prove that it can give 3.5 A today | Open. The limit is 2.4 A until the [battery test](power.md) has passed. Stop using a pack that is swollen, dented or uneven |

## Important

| ID | Board | Problem | State |
| --- | --- | --- | --- |
| I1 | PSU | A reversed or too high outside source went through D2 without a fuse | Fixed. D2 sits behind F2, and a replaceable 1.6 A fuse is on the right wall |
| I2 | PSU | Between the setting and 12.4 V, only firmware reacted to an output that was too high | Fixed. The alert of the output meter trips the latch directly |
| I3 | PSU | The meter's voltage input was exposed to a reversed source | Fixed. R28 limits the current to about 5 mA at −12 V |
| I4 | DMM | At −500 mA the INA226 inputs went below its ground. The data sheet gives no accuracy there | Fixed. Its ground is now the −0.23 V rail |
| I5 | DMM | 100 Ω in front of the INA226. The data sheet asks for 10 Ω or less | Fixed |
| I6 | DMM | Blown input fuse meant soldering | Fixed. A replaceable 630 mA fuse is on the right wall, the soldered one is a backup |
| I7 | PWR | 3.5 A limit from an untested battery | Fixed. 2.4 A, and 3.5 A by changing R24 after the test |
| I8 | PWR | A battery connected the wrong way round while USB power is present is stopped only by the fuse F1 | Open. Use a connector that fits one way, and check the polarity with a meter before the first connection |
| I9 | PWR | After U5 opens at 6.2 V, the battery recovers and the deck may start again and again. The gap between off and on is 0.44 V | Open. Linux has to shut down at about 6.6 V, and the latch then stays off. The app and the ESP32 firmware now do this; not tried on a board (check B18) |
| I15 | PWR | If the pack disappears while USB power charges it, the charger's output may swing up and down, by its data sheet | Open. Bench test. Do not run the deck without a pack |
| I16 | PWR | With the 2.4 A limit, 12 W from the DC supply does not fit beside normal use, and the NanoPi at full load fits only above 7.5 V | Open until measured. [Numbers](power.md). The firmware limits the DC supply and the application slows the processor below 7.5 V; both wait for check B32 |
| I17 | PWR | **The 3.3 V regulator of the power latch, U7, had its enable pin on SYS.** The pin takes 7 V at most, and SYS reaches 8.4 V and more with every full battery. U7 could fail, and the deck would not start | Fixed on 2026-12-24. The pin stays open, which its data sheet gives as on |
| I18 | PWR | U7 had 0.1 µF at its output. Its data sheet asks for 2.2 µF or more, or it may oscillate | Fixed on 2026-12-24. C41 is 4.7 µF beside the output, C42 is 1 µF at the input |
| I19 | PWR | The USB-C controller U1 had 20 µF at its output. Its data sheet asks for 47 to 100 µF | Fixed on 2026-12-24. C43 and C44 add 22 µF each |
| I20 | MAIN | **The ESP32 program would not have started on most ESP32-WROOM-32U modules.** They carry the ESP32-D0WD, usually revision 1, and `esp-hal` asks for revision 3 unless told otherwise. Espressif's bootloader then refuses the program. Found in the emulator | Fixed on 2026-12-24. The board uses the ESP32-WROOM-32UE-N4 with the ESP32-D0WD-V3. Pins, land pattern and the U.FL antenna socket were compared with its data sheet; pins 17 to 22 are free there and were unused before. The program still accepts revision 1, for the development board on the bench, without support by `esp-hal` |
| I10 | MAIN | Lines of expander U26 keep their state when only the program of the ESP32 restarts, including the RF generator and the amplifier | Fixed in firmware: every build returns the expander to rest at its start. Not run on hardware. The DC supply is also covered by its watchdog |
| I11 | MAIN | MLX90614 and DRV2605L both answer at 0x5A | Fixed on paper. The MLX90614 goes on channel 7 with the VL53L0X, through a Y cable at J139 |
| I12 | MAIN | Channel 1 of the I²C multiplexer runs over cables to two boards. With 10 kΩ, about 120 pF is enough to miss the 1 µs rise time | Fixed. R61 and R71 are 4.7 kΩ, good for about 250 pF |
| I13 | RF | The SDR has no published input limit. Its guard is outside the receiver, so plugging a cable in the wrong place bypasses it | Open. Label the sockets. Keep the 20 dB attenuator screwed to the receiver whenever the generator is on the bench |
| I14 | PSU, PWR, DMM, RF | Five parts were out of stock: TPS3431, TPS16630 in QFN, UCC12050, HMC849 and the pin headers | Fixed, except HMC849: MVZ-RF is not ordered for the first prototype |

## Minor

| ID | Board | Problem | State |
| --- | --- | --- | --- |
| M1 | PSU | The over-voltage trip was 0.11 V above the highest setting | Fixed. Now 0.43 V |
| M2 | PSU | The software can raise the converter's current limit to 1.27 A. The hardware does not stop exactly at 1 A | Accepted. The firmware refuses more than 1 A |
| M3 | PSU | The LM5050-1 data sheet gives no gate voltage for a supply pin below the input pin | Bench test |
| M4 | DMM | AC reads 0.55 % low at 50 Hz and 0.80 % low at 60 Hz, because the converter averages | Corrected in the meter's firmware, tested off the board |
| M5 | DMM | 1 MΩ range: 5 nA of leakage is up to 0.3 %, and the relay contact carries only 1.6 µA | Bench test. The range may have to end at 100 kΩ |
| M6 | DMM | The continuity tone passes through I²C, the ESP32, the computer and the RP2040 | Measure the delay in B23. Below 100 ms is the aim. By design: a reading of 20 ms, up to 20 ms until the application sees it, up to 21 ms in the RP2040, and the serial links. On a computer's own sound output, from the request to the sound: 36 to 60 ms with pacat, 72 to 94 ms with aplay, measured on a virtual sound card |
| M7 | PWR, PSU | Coilcraft inductors cost 7 to 22 dollars each | Replaced by parts of the common 7.0 × 6.6 mm size, 0.17 dollars each |
| M8 | PWR | The DRC warns about one narrow sliver on the top, and gives no position | Found on 2026-12-25, harmless. It is a gap and not copper: two GND traces leave pad 2 of C1 (80.5, 73.55 mm) 15° apart and meet again in the same net |
| M9 | All | LCSC does not sell four of the parts it lists for assembly, and four had run out | Replaced on 2026-12-23: inductors by cjiang FXL0630 (sheet read, same land pattern), green LED, two capacitors, one resistor and the CAN chip. Stock and pack sizes now come from LCSC's own pages |
| M10 | PWR | C6 at the 1.5 V output of U1 was 4.7 µF, with 4.5 µF as the least allowed after tolerance | Fixed on 2026-12-24. Now 10 µF |

## Checked and left as it was

| Point | Result |
| --- | --- |
| Lines of the ESP32 and of expander U26 at rest | Every enable, chip select, reset and latch line has a resistor to its safe level |
| Expander U26 and the ESP32 | Share one reset line, so the reset button also returns the outputs to inputs |
| Pins that affect booting | IO5 and IO15 pulled up, IO2 and IO12 not used |
| BQ25798 defaults for two cells | 8.4 V and 1 A without firmware |
| DC supply and multimeter | Two separate systems. The supply shares the deck's ground, the multimeter floats |
| Sockets | Three for the multimeter: V, COM and mA. Two for the DC supply |
| Pins of the chips on the five boards | Compared with the makers' data sheets on 2026-12-24. No wrong pin found. Seven parts were compared without their sheet, which could not be opened: MAX3485, SM712, NUP2105L, AO3400A, 2N7002, BAV199 and the ESP32 module |
| Pin voltages and regulator capacitors | `tools/kicad/ratings.py` holds the makers' limits. CI checks every board against them |
| UCC12040 | Same pins as the UCC12050 and 5.0 V with the same strap. Rated for less isolation, 3 kV |

## Before a board is ordered

1. An independent person checks this list, the symbols and the footprints.
2. The owner's [open questions](review.md) are answered.
3. The battery test has passed, or the first tests use a bench supply only.
