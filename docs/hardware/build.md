# Building one prototype

> **Not approved for manufacture.** The files exist so that a factory can give a price and a reviewer can check them. Order only after the [independent review](review.md) and after the open [critical and important problems](problems.md) have an answer.

## Files

Everything is in [`hardware/fab`](../../hardware/fab). `python3 tools/kicad/fab.py` makes it again, and CI checks that it belongs to the current boards.

| File | Content |
| --- | --- |
| `<board>-gerber.zip` | Copper, mask, paste, print, outline and drill files |
| `<board>-bom.csv` | Only the parts that the factory fits, with LCSC codes |
| `<board>-cpl.csv` | Position and rotation of the same parts |
| `<board>-top.png`, `-bottom.png` | Pictures. Some parts have no 3D model and show only their pads |

Schematics and placement drawings: [MAIN](../../hardware/p04/mvz-main.pdf) and [board](../../hardware/p04/mvz-main-board.pdf), [PSU](../../hardware/psu/mvz-psu.pdf) and [board](../../hardware/psu/mvz-psu-board.pdf), [DMM](../../hardware/dmm/mvz-dmm.pdf) and [board](../../hardware/dmm/mvz-dmm-board.pdf), [PWR](../../hardware/pwr/mvz-pwr.pdf) and [board](../../hardware/pwr/mvz-pwr-board.pdf).

## Ordering

1. **Order MVZ-PWR and MVZ-MAIN first.** PSU and DMM follow when these two work. A mistake then costs one board and not four.
2. Settings: 4 layers, 1.6 mm, 1 oz copper outside, 0.5 oz inside, smallest hole 0.3 mm, smallest track 0.15 mm. Choose **ENIG** as the finish: it is flat, which the parts with 0.4 mm pitch need.
3. No controlled impedance is needed for these four boards.
4. **MVZ-MAIN needs no factory assembly.** For the other three, upload BOM and CPL and choose assembly on the top side. Factories usually assemble at least two pieces.
5. Ask that **no paste** is put on places without a part, so that they stay flat for hand soldering.
6. **Check pin 1 of every part in the factory's preview.** KiCad and the factory use different zero angles for some packages, so the rotations here may need a correction.
7. The boards carry the print "For review, not for manufacture". Remove it only when they are released.

| Board | Fitted by the factory | Why |
| --- | --- | --- |
| PWR | U1, U2, U3, U5, U6, U8, U9, Q1, J1 | Hidden pads or 0.4 to 0.5 mm pitch |
| PSU | U1, U4, U5, U7, Q1, Q2 | The same |
| DMM | U10, U11 | 0.5 mm pitch |
| MAIN | none | |

## Tools

Soldering iron with a fine and a wide tip, 0.5 mm solder, flux gel, wick, tweezers, a magnifier, a multimeter and a bench supply with an adjustable current limit. Hot air helps with the inductors, whose contacts are partly underneath. For the tests also an oscilloscope, borrowed if necessary.

## Soldering order

1. **Look** at the factory's parts under the magnifier: bridges, and pin 1.
2. **Measure before soldering:** no short between ground and each supply net.
3. Chips with 0.65 mm pitch: fix two corners, add plenty of flux, draw the tip along the pins, remove bridges with wick.
4. SOIC, SOT-23 and similar, then the 0603 parts. Do one value at a time, so that values are not mixed.
5. 1206, 1210, 2512, diodes, fuses, LEDs and inductors.
6. On MVZ-MAIN, the ESP32 module. Its large pad below may stay unsoldered, as this deck uses little power there.
7. Connectors last. Compare the notch with the print.
8. Clean with isopropyl alcohol. On MVZ-DMM clean very well around U7, D5, D6 and K1, because dirt there falsifies high resistances.

**Watch the direction** of D1 to D6, LEDs, U4 on MVZ-DMM (TLV431, not TL431) and every chip. Do not fit parts marked DNP: U4, J4 and the parts around them on MVZ-PWR, and C16 on MVZ-PSU.

## Cables

1. `hardware/cables.csv` has every wire. Cables between two of our boards run pin 1 to pin 1.
2. Pull at each crimped wire. Then check every cable from end to end, and for shorts between neighbours.
3. Put the 1.6 A and 630 mA fuses into their cables before the first test.
4. For a purchased module, write its own pin names on a label first.

Then go on with [first power-on and tests](bring-up.md).
