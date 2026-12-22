# Case and cables

[Drawing](../../hardware/mechanics/layout.svg) · [positions](../../hardware/mechanics/layout.csv) · [cables](../../hardware/cables.csv) · [purchased modules](../../hardware/modules.csv) · [parts of all boards](../../hardware/bom.csv)

This is a proposal for the inside of the case, not a finished case. Nine of the fourteen sizes are estimates. **Measure those parts before drawing the case.**

![Arrangement in three levels](../../hardware/mechanics/layout.svg)

`tools/enclosure.py` checks that every item fits, that no two are closer than 1.5 mm, and that the board sizes agree with the KiCad files. It does not check cables or plugs.

<!-- layout:start -->
| Item | Level | Size, mm | Place x, y, z | Basis | Note |
| --- | --- | --- | --- | --- | --- |
| MVZ-PWR | rear | 108 × 58 × 20 | 0, 2, 4 | drawn | USB-C at the left wall. Depth with plugs is an estimate |
| MVZ-PSU | rear | 92 × 50 × 20 | 170, 2, 4 | drawn | Output at the right wall. Depth with plugs is an estimate |
| MVZ-DMM | rear | 100 × 50 × 20 | 162, 55, 4 | drawn | Sockets at the right wall. Depth with plugs is an estimate |
| Battery 2S2P | rear | 70 × 80 × 22 | 2, 66, 2 | estimate | Four 18650 cells side by side with their protection board. Measure the pack |
| NanoPi R76S | rear | 58 × 60.5 × 20 | 101, 89.5, 4 | drawing | Network sockets at the bottom wall. Outline from FriendlyElec's DXF, depth is an estimate |
| USB hub | rear | 85 × 36 × 18 | 175, 110, 4 | estimate | Model not chosen |
| RF box | middle | 86 × 134 × 24 | 2, 14, 29 | estimate | Closed metal box: ADF4351 board, amplifier and MVZ-RF |
| MVZ-MAIN | middle | 170 × 110 × 24 | 92, 39, 29 | drawn | Screw terminals at the right wall. Depth with plugs is an estimate |
| Radio modules | middle | 90 × 34 × 20 | 92, 2, 29 | estimate | LoRa, CC1101 and nRF24L01+ with sockets in the top wall |
| RTL-SDR | middle | 75 × 28 × 16 | 185, 4, 29 | estimate | Measure the receiver |
| Screen | front | 166 × 100 × 11 | 48, 26, 56 | estimate | 7 inch, 1024 x 600. Measure the module before drawing the front |
| Joystick and mouse keys | front | 42 × 75 × 12 | 3, 40, 55 | estimate | Left hand |
| Dial, 5-way and function keys | front | 42 × 75 × 12 | 217, 40, 55 | estimate | Right hand |
| Speaker | front | 42 × 28 × 10 | 217, 118, 55 | estimate | Behind a grille |

Outside, with 3 mm walls: **268 × 156 × 74 mm**, 0.146 m².

| Heat in a closed case | Power | Warmer inside |
| --- | ---: | ---: |
| Typical load | 11.6 W | 8 to 10 °C |
| Everything at its largest | 45.2 W | 31 to 39 °C |
<!-- layout:end -->

**Add vents anyway.** The rows above are averages for the whole case, by a rule of thumb. The converters and the NanoPi get much warmer than the average. Everything at its largest is not a continuous mode.

## Why this arrangement

1. The battery lies below MVZ-PWR, so its thick wires are short. That board also gets warm, only 6 mm away. Put a 2 mm wall and a vent between them, and the temperature sensor on the cells.
2. MVZ-MAIN is in the middle, because every other board and module connects to it.
3. The generator, the amplifier and MVZ-RF share one closed metal box. The multimeter is on the other side of the case.
4. Instruments and terminals are on the right, charging on the left, antennas on top, network at the bottom.

A smaller deck is possible: without the RF box the middle level has 86 mm free on the left. The RF bench could then be a separate box on a cable.

## Connectors in the walls

| Wall | Connectors | Goes to |
| --- | --- | --- |
| Right | DC supply output, two binding posts | PSU J2 |
| Right | Multimeter: V, COM and mA, shrouded 4 mm sockets | DMM J2 |
| Right | CAN, RS485 and RS232 screw terminals | MAIN J140, J142, J141 |
| Left | USB-C, charging only | PWR J1 |
| Left | Power button, and a recessed button for a forced switch-off | PWR J5 |
| Top | Antennas: LoRa, CC1101, nRF24, SDR, GPS | short coaxial cables |
| Top | RF generator output, guard input, guard output | RF J5, J6, J7 |
| Top | AD9833 output, BNC | its module |
| Bottom | Two 2.5 Gbit network ports | NanoPi |
| Bottom | Free USB port | hub |
| Front | Screen, keys, dial, joystick, speaker, microphone, infrared, distance sensor | |

Label the SDR's antenna socket and the guard's output clearly. **Never connect the generator to an antenna.**

## Mounting

| Board | M3 holes, from its top left corner in mm |
| --- | --- |
| MVZ-MAIN | (4, 4), (166, 4), (4, 106), (166, 106) |
| MVZ-PSU | (4, 4), (88, 4), (4, 46), (88, 46) |
| MVZ-DMM | (4, 4), (96, 4), (4, 46), (96, 46) |
| MVZ-PWR | (4, 4), (104, 4), (4, 54), (104, 54) |
| MVZ-RF | (5, 12.5), (75, 35), (40, 36), (40, 14) |

- **MVZ-DMM:** nylon spacers and screws at (96, 4) and (96, 46). Those holes belong to the floating side. An insulating sheet separates this board from MVZ-PSU, which is 3 mm away.
- **NanoPi:** three mounting points at (0, 0), (54, 0) and (0, 48) from the first one, by FriendlyElec's DXF. Read the hole diameter from the board.
- **Climate sensor:** near the bottom wall with its own opening, and a rib between it and the rest. Otherwise it measures the heat of the deck.
- **Vents:** along the bottom and the top behind the NanoPi, MVZ-PWR and MVZ-PSU, so that air rises through the case. No opening directly over the battery.

## Cables

`hardware/cables.csv` lists all 218 wires with housings and crimp contacts. Cables between two of our boards are straight, pin 1 to pin 1.

- Wires for 5 V and battery: AWG 18. For 4 A to the NanoPi keep them under 200 mm.
- Signals: AWG 26. Keep SPI and I²C under 200 mm, with the ground wire in the same bundle.
- Cables to purchased modules follow our order on one end and **the marking on the module** on the other.
- The hub's upstream USB cable has its 5 V wire cut, so that the hub cannot feed the NanoPi.
- The contact codes come from JST's numbering. Compare them with the housing when ordering.

## Still unknown

| Item | Effect |
| --- | --- |
| Screen, hub, SDR, battery, ADF4351 board, amplifier and radio modules: size and mounting holes | The whole case. Everything marked "estimate" |
| Height of boards with their plugs | The depth of 74 mm. It was estimated at 20 to 24 mm for each level |
| Which side of a wall each plug needs | HDMI and USB-C on the NanoPi need right-angle plugs or 30 mm of free space |
| Binding posts, 4 mm sockets, BNC, buttons | Chosen with the front and side walls |
| Real temperatures | Thermal test in the finished case |
