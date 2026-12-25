# Case and cables

[Drawing](../../hardware/mechanics/layout.svg) · [positions](../../hardware/mechanics/layout.csv) · [cables](../../hardware/cables.csv) · [purchased modules](../../hardware/modules.csv) · [parts of all boards](../../hardware/bom.csv)

This is a proposal for the inside of the case, not a finished case. Every purchased module has a place, and all sizes but five are estimates. **Measure those parts before drawing the case.**

![Arrangement in three levels](../../hardware/mechanics/layout.svg)

`tools/enclosure.py` checks that every item fits, that no two are closer than 1.5 mm, and that the board sizes agree with the KiCad files. It does not check cables or plugs.

<!-- layout:start -->
| Item | Level | Size, mm | Place x, y, z | Basis | Note |
| --- | --- | --- | --- | --- | --- |
| MVZ-PWR | rear | 108 × 58 × 20 | 0, 0, 4 | drawn | USB-C at the left wall. Depth with plugs is an estimate |
| MVZ-PSU | rear | 92 × 50 × 20 | 170, 2, 4 | drawn | Output at the right wall. Depth with plugs is an estimate |
| MVZ-DMM | rear | 100 × 50 × 20 | 162, 55, 4 | drawn | Sockets at the right wall. Depth with plugs is an estimate |
| Battery cassette | rear | 72.2 × 83 × 51.6 | 0.8, 64.4, 1.9 | estimate | Both packs, one behind the other, their two fuses and the thermistor between them, on one plug. The label says 2ICR19/66-2: four cells in a row, at most 19 mm thick and 66 mm long, so a pack is about 70 x 77 x 20.5 mm |
| NanoPi R76S | rear | 58 × 60.5 × 20 | 101, 89.5, 4 | drawing | Network sockets at the bottom wall. Outline from FriendlyElec's DXF, depth is an estimate |
| USB hub | rear | 85 × 36 × 18 | 160.7, 110, 4 | estimate | Model not chosen |
| RF box | middle | 89.2 × 57.8 × 26 | 0.4, 2.4, 27.4 | estimate | ADF4351 board, about 58 x 45 mm and 82 mm with its sockets, and above it the amplifier, 30 x 39 mm and 65 mm with its sockets. Sizes read from photos. Right-angle SMA plugs. Lined with metal |
| MVZ-MAIN | middle | 170 × 110 × 24 | 92, 39, 29 | drawn | Screw terminals at the right wall. Depth with plugs is an estimate |
| Radio modules | middle | 90 × 34 × 20 | 92, 2, 29 | estimate | LoRa, CC1101 and nRF24L01+ with sockets in the top wall, and the GPS receiver, whose antenna lies under the top wall |
| RTL-SDR | middle | 75 × 28 × 16 | 185, 4, 29 | estimate | Measure the receiver |
| Screen | front | 166 × 100 × 11 | 48, 26, 56 | estimate | 7 inch, 1024 x 600. Measure the module before drawing the front |
| Joystick and mouse keys | front | 42 × 72 × 12 | 3.5, 43, 55 | estimate | Left hand |
| Dial, 5-way and function keys | front | 42 × 75 × 12 | 216.5, 40, 55 | estimate | Right hand |
| Speaker | front | 42 × 28 × 10 | 216.5, 118, 55 | estimate | Behind a grille |
| PN532 | rear | 43 × 41 × 9 | 112, 2, 1 | estimate | Reads tags at the back, between the top wall and the heat sink. 19 mm of air before MVZ-MAIN, as its antenna needs |
| Camera | rear | 57 × 28 × 20 | 84.5, 59.5, 1 | estimate | ESP32-S3-CAM. Its lens looks out of the back between the battery cover and the heat sink. Measure the board and where its lens sits |
| Second USB hub | rear | 25 × 58 × 20 | 74.5, 89, 4 | estimate | Choose one of at most 58 x 25 mm. Its free ports reach the bottom wall over short extensions: two beside the camera and the sound card |
| 125 kHz coil | front | 42 × 34 × 4 | 3.5, 7.5, 62 | estimate | Of the RDM6300, against the front's top left corner. Metal lies about 9 mm behind it, which shortens its range: try it with a ferrite sheet |
| AD9833 | front | 19 × 16 × 12 | 48.5, 3.5, 55 | estimate | Short cable to the BNC in the top wall |
| INMP441 | front | 15 × 15 × 8 | 69, 3.5, 59.5 | estimate | Hole of 1.5 mm in the front |
| Infrared | rear | 10 × 20 × 12 | 157, 21, 1 | estimate | HX1838 and TSAL6200 for remote controls, behind the infrared window in the back: they have to face the television, not the person |
| VL53L0X | rear | 26 × 12 × 8 | 128.5, 45, 1 | estimate | Distance, in the same direction as the thermometer. Open hole, or a window made for it |
| MLX90614 | rear | 17 × 12 × 12 | 110, 45, 1 | estimate | Thermometer without contact, looks out of the back beside the camera, so the camera shows what it measures. Open hole of about 9 mm: plastic or glass would blind it. It has no laser |
| MCP4725 | front | 17 × 16 × 12 | 155, 3.5, 55 | estimate | Nothing to see from outside |
| Vibration motor | front | 11 × 11 × 4 | 241, 3.5, 63.9 | estimate | Glued to the front, near the right thumb |
| DS3231 | front | 38 × 22 × 12 | 3.5, 118, 55 | estimate | Clock. Reach its coin cell with the front open |
| RDM6300 | front | 39 × 19 × 12 | 48.5, 127.5, 55 | estimate | Board of the 125 kHz reader |
| ADS1115 | front | 28 × 18 × 12 | 89, 127.5, 55 | estimate | Nothing to see from outside |
| DRV2605L | front | 18 × 18 × 12 | 134, 127.5, 55 | estimate | Drives the vibration motor |
| MPU6500 | front | 21 × 16 × 8 | 153.5, 127.5, 55 | estimate | Screwed flat, not glued: it measures the tilt of the case |
| TH06 | front | 15 × 14 × 8 | 177, 127.5, 55 | estimate | Slots in the bottom wall, and a rib against the heat of the deck |
| MAX98357A | front | 19 × 18 × 8 | 194.5, 127.5, 55 | estimate | Beside the speaker |
| Lights, top | front | 262 × 2 × 10 | 0, 0, 55.5 | estimate | WS2812B strip, 15 lights |
| Lights, bottom | front | 262 × 2 × 10 | 0, 148, 55.5 | estimate | WS2812B strip, 15 lights |
| Lights, left | front | 2 × 143 × 10 | 0, 3.5, 55.5 | estimate | WS2812B strip, 9 lights |
| Lights, right | front | 2 × 143 × 10 | 260, 3.5, 55.5 | estimate | WS2812B strip, 9 lights |
| BMS 2S | middle | 16 × 60 × 10 | 74.5, 64, 29 | estimate | Place kept for the owner's protection board, in case the packs have none inside |
| USB sound card | front | 41 × 20 × 12 | 85.6, 3.5, 55 | estimate | For the FM transmitter, without its case. In the second hub. At the right wall the METER sockets need the room: they reach 18 mm into the case |
| Si4713 | front | 28 × 20 × 10 | 174, 4, 55 | estimate | FM transmitter. Its short wire stays inside the case. Only for use in a shielded box |
| ESC and FN keys | front | 37 × 22.5 × 12 | 221.5, 16, 55 | estimate | Two tactile switches on prototype board |
| Wi-Fi antennas | middle | 72 × 2 × 14 | 186, 0, 30 | estimate | Two flexible antennas on the inside of the top wall, one on each side of the nRF24L01+ socket. The case must not be metal there |
| Battery plug | middle | 14 × 16 × 8 | 75.4, 126, 43 | estimate | The cassette's one plug, on a lead long enough to follow it out |

Outside, with 3 mm walls: **268 × 156 × 74 mm**, 0.146 m².

| Heat in a closed case | Power | Warmer inside |
| --- | ---: | ---: |
| Typical load | 12.4 W | 8 to 11 °C |
| Everything at its largest | 47.8 W | 33 to 41 °C |
<!-- layout:end -->

**Add vents anyway.** The rows above are averages for the whole case, by a rule of thumb. The converters and the NanoPi get much warmer than the average. Everything at its largest is not a continuous mode.

## Why this arrangement

1. The battery lies below MVZ-PWR, so its thick wires are short. That board also gets warm, only 6 mm away. Put a 2 mm wall and a vent between them, and the temperature sensor on the cells.
2. MVZ-MAIN is in the middle, because every other board and module connects to it.
3. The generator, the amplifier and MVZ-RF share one closed metal box. The multimeter is on the other side of the case.
4. Instruments and terminals are on the right, charging on the left, antennas on top, network at the bottom.

The first prototype carries the ADF4351 board and the amplifier in the RF box, without MVZ-RF. That board, 80 × 58 mm, does not fit above them: the case would have to grow by about 14 mm in depth.

## What looks where

The camera, the thermometer and the distance sensor look out of the back, in the same direction and close together. The person points the deck at a part and sees it on the screen, with its temperature. The infrared LED and receiver look the same way, towards the television. Only the microphone faces the person.

## Nothing may be forgotten

Every part has its place in the column `place` of [`modules.csv`](../../hardware/modules.csv). `tools/enclosure.py` refuses a part without a place, a block in the case that is no part, and a connector on our boards that nothing is plugged into.

**Outside the deck:** attenuators, coaxial cables, probes and clips are accessories. The modules that chips on our boards replace (INA226, MCP23017, TCA9548A, MAX3485, SN65HVD230, MAX3232, MP1584EN, level converters), the ESP32 development board and the CH343P stay as tools and for tests on the bench.

## Connectors in the walls

| Wall | Connectors | Goes to |
| --- | --- | --- |
| Right | DC supply output, two shrouded 4 mm sockets | PSU J2 |
| Right | Multimeter: V, COM and mA, shrouded 4 mm sockets | DMM J2 |
| Right | CAN, RS485 and RS232 screw terminals | MAIN J140, J142, J141 |
| Left | USB-C, charging only | PWR J1 |
| Left | Power button, and a recessed button for a forced switch-off | PWR J5 |
| Top | Antennas: LoRa, CC1101, nRF24, SDR, GPS | short coaxial cables |
| Top | GEN, AMP IN and AMP OUT: the RF generator's output, and the amplifier's input and output. Mark all three: no antenna | ADF4351 board, amplifier |
| Top | AD9833 output, BNC | its module |
| Bottom | Two 2.5 Gbit network ports | NanoPi |
| Bottom | Three USB ports. Two are free; the third works only while the FM transmitter's sound card is not plugged into the second hub | second hub, [why](shopping-list.md#decisions) |
| Front | Screen, keys, dial, joystick, speaker | |
| Front, above the screen | Hole for the microphone | |
| Front, top left | Mark for 125 kHz tags | RDM6300's coil |
| Back | Camera, and beside it open holes for the thermometer MLX90614 and the distance sensor. Window for infrared, and a mark for NFC tags | second hub, MAIN J139, J145, J146, J138 |
| Bottom, right | Slots for the climate sensor TH06 | |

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

- **Both battery packs** sit one behind the other in one cassette with one plug, and come out together through the cover in the back. Two packs in parallel must never be plugged in one by one, see [Two packs](power.md#two-packs). Switch the deck off first. Their two fuses and the thermistor travel in the cassette.
- **Multimeter leads:** about 1 m of cable each does not fit inside. A holder for the probes and the wound cables slides onto the outside of the left wall, and comes off when the deck is held in the hands.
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

The [3D model](#a-model-of-the-outside) shows a finned plate of 128 × 58 mm on the back, whose foot reaches the processor through the wall. **It needs the processor on the side that faces the back**: read that off the real board first. The plate gets warm beside the right hand.

FriendlyElec also offers a metal housing for this board. If yours came with it, keep it as a heat sink, and open the wall above and below. If not, use a thermal pad to an aluminium plate of at least 60 × 80 mm on the rear wall. Below 70 °C for the processor after 30 minutes at full load is our target.

## A model of the outside

A 3D prototype of the look exists outside this repository, made from the same table. It shows the wall sockets, the sensors in the back, the battery cassette and the holder for the meter's leads. It has not been checked for strength, heat or printing. Before it is printed:

- The cassette has only 0.3 mm of air on each side. Measure the packs, then widen the opening.
- The left grip is part of the battery cover, so its three thumb screws carry part of the deck's weight. Tighten them before lifting, and test them with 1.5 times the weight.
- The holder for the leads stays on by its own weight. Take it off before carrying the deck.

## Hands

Joystick on the left and dial on the right are within reach of the thumbs, with the centres 215 mm apart. **268 mm is wide, and the deck may weigh over 1 kg.** Print the front and the grips first, put 1 kg inside and hold them for ten minutes. Then decide on the size.

## A smaller first version

MVZ-RF is not built for the first prototype. Without its box, the middle level can move left. MVZ-MAIN and the battery then decide the width, and the screen with both hand controls needs about 250 mm. **No size is final until the parts have been measured.**

## Still unknown

| Item | Effect |
| --- | --- |
| Screen, hub, SDR, battery, ADF4351 board, amplifier and radio modules: size and mounting holes | The whole case. Everything marked "estimate" |
| Height of boards with their plugs | The depth of 74 mm. It was estimated at 20 to 24 mm for each level |
| The second, small USB hub | Choose one of at most 58 × 25 × 20 mm |
| Size of every small module, and where the lens sits on the camera board | Its place in the table |
| Which side of a wall each plug needs | HDMI and USB-C on the NanoPi need right-angle plugs or 30 mm of free space |
| 4 mm sockets, BNC, buttons | Chosen with the front and side walls |
| Real temperatures | Thermal test in the finished case |
