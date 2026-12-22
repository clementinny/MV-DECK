# Independent review

For Codex, or anybody else who checks the hardware. **No board may be ordered before this review and its corrections.** Nothing has been built or measured.

Review the pull requests in order, because each one builds on the previous: #24 to #29, then the corrections that follow them. [problems.md](problems.md) lists what the first review found and what was changed.

| Board | Size | ERC | DRC with the schematic |
| --- | --- | --- | --- |
| [MVZ-MAIN P04](p04.md) | 170 × 110 mm | 0 errors, 1 warning | 0 errors, 0 warnings |
| [MVZ-PSU A3](psu.md) | 92 × 50 mm | 0 errors, 0 warnings | 0 errors, 0 warnings |
| [MVZ-DMM A2](dmm.md) | 100 × 50 mm | 0 errors, 0 warnings | 0 errors, 0 warnings |
| [MVZ-PWR A2](pwr.md) | 108 × 58 mm | 0 errors, 1 warning | 0 errors, 1 warning |
| [MVZ-RF A1](rf.md) | 80 × 58 mm | 0 errors, 0 warnings | 0 errors, 0 warnings |

The warnings are explained in each document. These checks compare the drawing with itself. They cannot find a wrong idea, a wrong pin number in a symbol, or a wrong footprint.

## Check first: safety

1. **Battery.** Polarity, fuse F1, Q1, the charging voltage of 8.4 V, and the stop without a temperature sensor. The cell has not been identified, and the pack was made in July 2023.
2. **MVZ-PSU stays off** at power-on, at reset, without the main board and after a trip. Follow WDI, WDO, the latch and Q1 through every case.
3. **MVZ-DMM.** Nothing bridges the strip without copper. A wrong connection of up to 30 V is survived in every mode. Low voltage only, and never 230 V.
4. **Ways for power to flow backwards:** hub to NanoPi, USB to battery, an outside source at the DC output.

## Then: parts and footprints

1. Symbols drawn for this project: `hardware/lib/mvdeck.kicad_sym`. Compare every pin with the maker's data sheet.
2. Footprints drawn for this project: `hardware/lib/mvdeck.pretty`. Print them at 1:1 and lay the parts on them.
3. The TLV431 has another pin order than the TL431.
4. Every code in [`bom.csv`](../../hardware/bom.csv) against the maker and the shop.

## Then: layout

1. The current loops at U27, U2, U8, U9 and the TPS55289.
2. Width of copper and number of vias on the 5 V and battery paths.
3. The 50 Ω lines with the maker's real layer stack.

## First power-on

One board at a time, from a bench supply limited to 0.1 A at first, without the battery and without modules. Stop at the first value that differs from the drawing. [bring-up.md](bring-up.md) has every step with its limits.

1. MVZ-PWR: a bench supply in place of the battery. Both 5 V outputs, the button, then the switch-off at 6.2 V.
2. MVZ-MAIN: 3.3 V, then the resting level of every control line, then the RP2040-Zero and the first module.
3. MVZ-PSU: stays off without the main board. Then the watchdog, the latch and each trip, first without a load.
4. MVZ-DMM: isolated supply, then a known voltage, resistor and current.
5. MVZ-RF: attenuation and bypass with the generator at its lowest power, before the SDR is connected.

## Questions that only the owner can answer

They do not stop the review. They stop the order.

1. Photos of the battery's wires, both ends and its protection board. The label is read: 2S2P, no current limit stated.
2. Model and size of the screen, and the hub. The ADF4351 board and the amplifier's label are read.
3. The chip on the M.2 wireless module.
