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
| USB hub | rear | 85 × 36 × 18 | 175, 110, 4 | estimate | Model not chosen. |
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
| Right | DC supply output, two shrouded 4 mm sockets | PSU J2 |
| Right | Multimeter: V, COM and mA, shrouded 4 mm sockets | DMM J2 |
| Right | CAN, RS485 and RS232 screw terminals | MAIN J140, J142, J141 |
| Left | USB-C, charging only | PWR J1 |
| Left | Power button, and a recessed button for a forced switch-off | PWR J5 |
| Top | Antennas: LoRa, CC1101, nRF24, SDR, GPS | short coaxial cables |
| Top | RF generator output, guard input, guard output | RF J5, J6, J7 |
| Top | AD9833 output, BNC | its module |
| Bottom | Two 2.5 Gbit network ports | NanoPi |
| Bottom | Three free USB ports | second hub, [why](shopping-list.md#decisions) |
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

## Fuses, battery and repair

- **Second battery pack:** the owner wants two. The place of the RF box, 86 × 134 × 24 mm, is free in the first prototype and takes one pack of 70 × 80 × 22 mm. This is an estimate until a pack is measured. MVZ-RF then needs another place later.
- The two replaceable 5 × 20 mm fuses sit in panel holders on the right wall, next to their own sockets: 1.6 A for the DC supply, 630 mA for the multimeter's mA socket. They are part of the cables, so no board changes. Label them with the value and "fast".
- Give the battery its own cover with screws, so that it can be unplugged without opening the deck. **Unplug it before any other work.**
- Leave an opening, or a part of the same cover, over F1 of MVZ-PWR. It is soldered, so a blown F1 means that the cause has to be found first.
- The front with screen, keys and speaker should hinge or lift off on cables of about 200 mm. MVZ-MAIN on the middle plate comes out next, then the rear level.
- Use brass inserts for screws that are opened often. No glue on boards or on the battery.
- The DC supply and the multimeter use the same kind of shrouded 4 mm socket, so one set of leads fits both. Keep the two groups at least 40 mm apart, with a frame and a large name around each: DC OUT and METER.

## Space for cables

| Cable | Allow |
| --- | --- |
| RG316, 2.5 mm thick | 15 mm bend radius, and 25 mm in front of an SMA socket |
| Thin IPEX cable | 10 mm bend radius. Do not pull on its plug: it is made for few insertions |
| HDMI, USB-A and USB-C with straight plugs | 40 to 50 mm in front of the socket. Right-angle plugs need about 20 mm |
| Bundles on JST XH and VH | 15 mm above the header, then a bend. This is what makes the levels 20 to 24 mm deep |

These are planning values. Try the real cables before the case is drawn.

**The tightest place is in front of the NanoPi:** 30.5 mm to MVZ-PWR above it, where USB-C, HDMI or USB may leave. Check which edge each socket is on, and use right-angle plugs.

## Radio and noise

| Source or victim | Rule |
| --- | --- |
| MVZ-PWR and MVZ-PSU, converters at about 500 kHz | At least 50 mm from the GPS antenna and the SDR. The multimeter lies only 3 mm beside MVZ-PSU: put a thin metal wall between them, connected to the deck's ground and insulated on both sides |
| Screen and HDMI cable | The usual cause of noise in an SDR. Short cable with a ferrite core, away from antennas |
| ADF4351 | In a closed metal box, or outside the deck. Never near the GPS or the SDR while it runs |
| GPS | Antenna on the top wall, sky side up |
| LoRa, CC1101 and nRF24L01+ | Sockets at least 60 mm apart. Only one sends at a time |
| PN532, 125 kHz coil | No metal and no battery within 20 mm behind them |

## Cooling the NanoPi

FriendlyElec also offers a metal housing for this board. If yours came with it, keep it as a heat sink, and open the wall above and below. If not, use a thermal pad to an aluminium plate of at least 60 × 80 mm on the rear wall. Below 70 °C for the processor after 30 minutes at full load is our target.

## Hands

Joystick on the left and dial on the right are within reach of the thumbs, with the centres 215 mm apart. **268 mm is wide, and the deck may weigh over 1 kg.** Print the front and the grips first, put 1 kg inside and hold them for ten minutes. Then decide on the size.

## A smaller first version

MVZ-RF is not built for the first prototype. Without its box, the middle level can move left. MVZ-MAIN and the battery then decide the width, and the screen with both hand controls needs about 250 mm. **No size is final until the parts have been measured.**

## Still unknown

| Item | Effect |
| --- | --- |
| Screen, hub, SDR, battery, ADF4351 board, amplifier and radio modules: size and mounting holes | The whole case. Everything marked "estimate" |
| Height of boards with their plugs | The depth of 74 mm. It was estimated at 20 to 24 mm for each level |
| The second, small USB hub: its size | It has no place in the layout yet. Its free ports go to the bottom wall |
| Which side of a wall each plug needs | HDMI and USB-C on the NanoPi need right-angle plugs or 30 mm of free space |
| 4 mm sockets, BNC, buttons | Chosen with the front and side walls |
| Real temperatures | Thermal test in the finished case |
