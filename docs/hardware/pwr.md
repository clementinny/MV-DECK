# MVZ-PWR, revision A2

[Schematic](../../hardware/pwr/mvz-pwr.pdf) · [board](../../hardware/pwr/mvz-pwr-board.pdf) · [parts list](../../hardware/pwr/bom.csv) · KiCad project in `hardware/pwr` · calculations in `tools/pwr_design.py`

Charges the battery over USB-C, switches the deck on and off, and makes its two 5 V rails. The board is 108 × 58 mm. **Nothing has been built or measured.**

> **Do not connect the real battery yet.** Its cells, its protection board and its connector are not identified. The first tests need a bench supply with a current limit in place of the battery.

## How the power flows

USB-C → U1 (USB PD) → U2 (charger) → U5 (main switch) → 5 V for the NanoPi, 5 V for MVZ-MAIN, and battery voltage for MVZ-PSU.

The battery joins at U2, through F1, Q1 and the shunt of U3. The deck runs from USB while the battery charges.

| Part | Work | Main values |
| --- | --- | --- |
| U1 TPS25730D | Asks a USB-C charger for up to 15 V. Works without firmware | Accepts 5 to 15 V, 3 A at most |
| U2 BQ25798 | Charges two cells in series | 8.4 V, 1 A (0.28 C), 1.5 A from USB at most |
| F1, Q1, D3 | Fuse, protection against a reversed battery, surge clamp | 5 A slow |
| U3 INA226 | Battery voltage and current. Replaces U32 of P03 | 10 mΩ, address 0x40. Discharging reads positive |
| U5 TPS16630 | Main switch and limit for all loads together | 2.40 A nominal, 2.23 to 2.57 A, for the first tests. On above 6.64 V, off below 6.20 V |
| U6, U7 | Power latch and its 3.3 V supply, always on | Starts off. The enable pin of U7 stays open: it takes 7 V at most, less than the battery gives |
| U8, U9 TPS56637 | One 5 V converter each for the NanoPi and MVZ-MAIN | 5.1 V, up to 6 A each, but U5 limits the sum |
| U4 BQ29209 | Second check of each cell, **not fitted** | Needs the pack's middle tap |

**The 2.4 A limit is deliberate.** Nobody knows yet what this battery and its protection board can give. The loads then get about 16 W at 7.4 V, and 14 W when nearly empty. After a passed battery test, R24 = 5.1 kΩ raises the limit to 3.5 A. The largest load in the [budget](power.md) is 57 W, so not everything can run at once. If the loads ask for more, U5 limits the current, and the deck may restart.

| USB charger | Power into the deck |
| --- | ---: |
| 5 V | 7.5 W |
| 9 V | 13.5 W |
| 15 V | 22.5 W |

With the typical load of 11.6 W, a 5 V charger is too weak to charge: the battery empties more slowly. Use a USB PD charger with 15 V.

## Switching on and off

- **On:** the button on J5 between pins 1 and 2.
- **Off by software:** the main board raises `PWR_OFF` after Linux has shut down.
- **Off by force:** a second, recessed button between pins 3 and 2. Linux does not shut down properly then.
- **Low battery:** U5 opens at 6.2 V. The software should shut down well before that.
- With the deck off, the dividers and the latch take about 0.35 mA from the battery (calculated). That is about 14 months for a full battery, without its self-discharge.

## Connectors

| Ref | Use | Pins |
| --- | --- | --- |
| J1 | USB-C, charging only | |
| J2 | Temperature sensor on the cells, 10 kΩ 103AT-2 | TS, GND |
| J3 | Battery, JST VH | +, − |
| J4 | Middle tap, not fitted | tap, GND |
| J5 | Buttons | on, GND, force off |
| J6 | NanoPi, JST VH, to a USB-C plug | 5 V, GND |
| J7 | MVZ-MAIN J10, JST VH | 5 V, 5 V, GND, GND |
| J8 | MVZ-PSU J1, JST VH | battery voltage, GND |
| J9 | MVZ-MAIN J152 | GND, 3.3 V, SDA, SCL, interrupt, PWR_OFF |

**Without the sensor on J2 the battery does not charge.** This is on purpose.

## For the firmware

Both parts are on channel 1 of the multiplexer.

| Address | Part | Notes |
| --- | --- | --- |
| 0x40 | INA226 | Shunt 10 mΩ |
| 0x6B | BQ25798 | Works with its power-on settings. Do not raise the charging current or voltage until the cell is identified |

U2, U3 and U5 share the interrupt line. An interrupt with nothing to report from U2 and U3 means that U5 has reported a fault.

## Checks

| Check | Result |
| --- | --- |
| Connections against the script | the same |
| ERC | 0 errors, 1 warning: a power flag on U1's output, whose pin type is bidirectional |
| DRC with the schematic | 0 errors, 0 open connections, 1 warning: a narrow point in a copper area on the top |
| Cables to the other boards | J7, J8 and J9 match |

## Open points

| Unknown | Effect | How to settle it |
| --- | --- | --- |
| Cell data, protection board limit, connector | Charging current, R24, J3 | Photos of the pack's label and board, then a capacity and resistance test |
| Middle tap | Whether U4 can be fitted | Same photos |
| Cell balance | Two groups in series can drift apart. The pack's board may not balance them | Measure both groups after a full charge |
| Heat of U2, U8 and U9 | Largest continuous power | Thermal test in the case |
| Behaviour of U5 at its limit | Whether the NanoPi restarts | Load test |
| Changing between USB and battery under load | A dip on 5 V could restart the NanoPi | Oscilloscope |
| 5.1 V at the NanoPi after the cable | Undervoltage at 4 A | Measure at the board. Use wires of at least 0.75 mm² |
| Footprint of U8 and U9 | Drawn from TI's drawing 4224047 | Compare on paper with a real part |
