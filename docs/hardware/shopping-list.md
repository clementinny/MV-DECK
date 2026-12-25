# Shopping list

For **one** MV-DECK ZERO: MVZ-MAIN, MVZ-PSU, MVZ-DMM and MVZ-PWR. MVZ-RF is left out for now, see [Decisions](#decisions). The [table with every part](../../hardware/shopping-list.csv) also shows what you have, what is ordered and what the factory fits. [Your stock](../../hardware/owned.csv) lists the use of each thing you own.

> **Two carts.** Superbuy: the first cart is ordered; what is still missing stands below, and nothing there depends on the boards. LCSC: order after the independent review, because a correction can change a part.

- LCSC codes, stock and prices were read on 22 December 2026 and change daily. Search by code there, and compare the maker's number.
- On 1688, compare the full code with the photo. For chips prefer LCSC: copies are common elsewhere.
- *Priority 1* is for MVZ-PWR and MVZ-MAIN, which come first. *2* is for the DC supply and the multimeter. *3* waits for the measured case.
- *Buy* includes spares. Shops often sell small parts in packs of 50 or 100.

<!-- list:start -->
## Superbuy

### Ordered on 23 December 2026

| Item | Quantity | Why or where |
| --- | --- | --- |
| TCA9535PWR | 2 | DMM U12. One is needed and one is a spare |
| SMA terminator, 50 ohm, 2 W | 1 | RF bench |
| SMA attenuator, 20 dB, 2 W | 1 | RF bench. Stays on the SDR |
| SMA attenuator, 30 dB, 2 W | 1 | RF bench |
| SMA cables RG316, 15 cm | 2 | RF bench |
| SMA cable RG316, 30 cm | 1 | RF bench |
| Crocodile clip leads | 1 | DC supply |
| Multimeter probes | 1 | multimeter. With shrouded 4 mm plugs, to match the sockets |
| Panel sockets, 4 mm, shrouded | 5 | DMM J2 and PSU J2. 3 red and 2 black: V, mA and COM of the multimeter, plus and minus of the DC supply. No spare. Marked 32 A. Try a probe and a crocodile lead in them on arrival |
| Fuse holders R3-11, panel, 5 x 20 mm | 3 | right wall. 10 A 250 V. Two are needed |
| Fuse holders in a wire, 5 x 20 mm, AWG 18 | 3 | battery packs. One for each pack, close to it. One is a spare |
| Push buttons, 12 mm, springs back, high head | 2 | on. Check on arrival that the contact is open until pressed |
| Push buttons, 12 mm, springs back, flat head | 2 | forced off. Check on arrival that the contact is open until pressed |
| EC11 encoders, D shaft, 20 mm | 2 | MAIN J3. With switch. Count detents and pulses on arrival: with 15 pulses for 30 detents the firmware needs another value |
| Knobs for EC11, 15 x 17 mm, black | 2 | MAIN J3. The hole is not confirmed. It must be D-shaped |
| Tactile switches, 12 x 12 x 7.3 mm, square stem, pins | 10 | MAIN J4 and J5. Left, right, FN and ESC. They go on a piece of prototype board |
| Caps for the tactile switches | 15 | MAIN J4 and J5. 10 black and 5 red |

### Still to add to the Superbuy cart

| Part | Exact kind | Need | Buy | 1688 search | Note |
| --- | --- | --- | --- | --- | --- |
| Flux and solder wick | No-clean gel, 2 mm wick | 1 | 1 | 免洗助焊膏 吸锡带 2mm | For the parts with 0.65 mm pitch |
| USB-C plug with wires | Two wires, 5 V 5 A, 20 AWG or thicker, 15 cm | 1 | 2 | Type-C 公头 两线 5A 供电线 20AWG | Only if the owner's plug has thin wires. NanoPi supply. Measure 5 V and its polarity first |
| Antenna 2.4 GHz, SMA | Rod, SMA plug with a pin | 1 | 1 | 2.4G 胶棒天线 SMA 公头 内针 | For the nRF24L01+. If its module has its own antenna, nothing is needed |
| Antenna 868 MHz, SMA | Rod, SMA plug with a pin, 5 to 10 cm | 1 | 1 | 868MHz 胶棒天线 SMA 公头 内针 | For LoRa, on the top wall. Read the CC1101's band before buying the one for it |
| Antenna for Wi-Fi and Bluetooth | Flexible, 2.4 and 5 GHz, 10 to 15 cm of cable | 2 | 2 | 2.4G 5.8G 双频 FPC 软天线 IPEX | For the NanoPi's M.2 module, inside the case. Look first which plug it has: IPEX 1 or the smaller IPEX 4 |
| BNC socket with cable | Panel, 50 ohm, 15 cm | 1 | 1 | BNC 母座 面板 带线 | AD9833 output |
| Brass inserts M3 | For melting into plastic, for holes of 4.0 mm | 30 | 50 | M3 热熔铜螺母 孔径4.0 | Case screws. Try one in a test print |
| Cable 3.5 mm to 3.5 mm, 20 cm | Stereo plugs on both ends | 1 | 1 | 3.5mm 公对公 音频线 20cm | Only for the FM transmitter. From the sound card to the module |
| Copper foil tape | 20 mm wide, conductive glue | 1 | 1 | 双导铜箔胶带 20mm | Lines the RF box |
| FM transmitter module Si4713 | 76 to 108 MHz, 3.3 V, I2C, 3.5 mm audio input | 1 | 1 | Si4713 FM 发射模块 调频 I2C | Only for the FM transmitter, inside a closed shielded box. The chip must be an Si4713 (Si4712, Si4711 and Si4710 work too); a KT0803 or QN8027 does not. RST needs 10 kohm to 3.3 V and 100 nF to ground |
| HDMI cable, right angle | Flat, 20 to 30 cm | 1 | 1 | HDMI 弯头 软排线 30cm | Choose the direction after measuring |
| Heat sink with thermal pad | Finned aluminium, about 120 x 58 mm, pad of 1 to 2 mm | 1 | 1 | 铝散热片 120*60 导热垫 | Only after the temperature test, and after looking on which side the NanoPi's processor sits |
| IPEX to SMA cable, 15 cm | SMA socket for a panel | 4 | 5 | IPEX 转 SMA 母 面板 15cm | LoRa, CC1101, nRF24 and GPS. Check the socket on each module first |
| LED strip WS2812B, 1 m | 5 V, 60 lights a metre, not waterproof (IP30), black board | 1 | 1 | WS2812B 灯带 5V 60灯/米 黑板 裸板 1米 | The running lights: 48 of its 60 are used, cut into 15, 9, 15 and 9. It must say 5 V and WS2812B, not 12 V and not WS2811 |
| RF cable, right angle | RG316, SMA plug at a right angle to a panel SMA socket, 15 cm | 3 | 3 | SMA 公弯头 转 SMA 母 穿墙 RG316 15cm | GEN, AMP IN and AMP OUT in the top wall |
| Round plug with wires | 5.5 x 2.1 mm, 5 V | 1 | 1 | DC 5.5*2.1 公头 带线 | Supply of the ADF4351 board. Try it in the socket first: 2.1 and 2.5 mm look alike |
| SMA adapter at a right angle | Plug to socket, 50 ohm | 1 | 1 | SMA 弯头 公转母 转接头 90度 | In the RF box, between AOUT- and its terminator: straight, it does not fit |
| SMA terminator, second | 50 ohm, 2 W, plug | 1 | 1 | SMA 负载 50欧 2W 公头 | For AMP OUT while nothing is connected. The ordered one stays on the generator's unused output |
| Screws M3, nylon and steel | 6 and 8 mm | 40 | 60 | M3 尼龙螺丝 套装 | Nylon only on H2 and H4 of MVZ-DMM |
| Thumb screws M3 | Captive, 3 pieces | 3 | 5 | M3 手拧螺丝 松不脱螺丝 | Battery cover |
| USB cable, USB-C at a right angle | USB-A to USB-C with data lines, 20 to 30 cm | 2 | 2 | USB 转 Type-C 弯头 数据线 25cm | RP2040-Zero and camera |
| USB extension for the wall | USB 2.0, panel socket with two screw holes, 20 cm | 3 | 3 | USB2.0 延长线 带螺丝孔 面板安装 20cm | The ports in the bottom wall. The third is free only without the sound card |
| USB extension, short | USB 2.0, plug to socket, 15 cm | 1 | 1 | USB2.0 延长线 公对母 15cm | For the RTL-SDR |
| USB hub, small, 4 ports | USB 2.0, at most 58 x 25 x 20 mm, short cable, no supply socket needed | 1 | 1 | USB2.0 分线器 4口 迷你 HUB 短线 | In the fourth port of the main hub: the camera, the FM transmitter's sound card, and two free ports for a memory stick, keyboard or mouse. Without the sound card three are free. Not for a hard disk or for charging a phone |
| USB sound card | Separate 3.5 mm sockets for microphone and headphones, no driver needed | 1 | 1 | USB 声卡 免驱 麦克风 耳机 双孔 | Only for the FM transmitter. Its headphone output goes to the module; takes one port of the small hub. The deck's own microphone can be used instead of one on this card |

## LCSC

Everything below goes into one order there. [`lcsc-order.csv`](../../hardware/lcsc-order.csv) can be loaded into its BOM tool. **Order after the independent review.**

### Power and protection: buy exactly these

| Priority | Part | What | Need | Buy | LCSC | Note |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 0452005.MRL | Fuse 5 A slow, 125 V | 1 | 5 | C66503 |  |
| 1 | BLM21SP601SN1D | Ferrite bead 600 ohm | 1 | 5 | C3716677 |  |
| 1 | FXL0630-1R0-M | Inductor 1.0 uH, 12 A | 1 | 5 | C167216 |  |
| 1 | FXL0630-3R3-M | Inductor 3.3 uH, 8.5 A | 2 | 5 | C167219 |  |
| 1 | SMBJ10A | Surge clamp 10 V, one way | 2 | 10 | C353406 | A, not CA |
| 1 | SMBJ18A | Surge clamp 18 V, one way | 1 | 10 | C353379 | A, not CA |
| 1 | SRN6045TA-2R2Y | Inductor 2.2 uH | 1 | 5 | C1332316 |  |
| 2 | 0451003.MRL | Fuse 3 A fast, 125 V | 1 | 5 | C13982 |  |
| 2 | 0451005.MRL | Fuse 5 A fast, 125 V | 1 | 5 | C48467 |  |
| 2 | 0452004.MRL | Fuse 4 A slow, 125 V | 1 | 5 | C99551 |  |
| 2 | FXL0630-4R7-M | Inductor 4.7 uH, 6 A | 1 | 5 | C167220 |  |
| 2 | G6K-2F-Y DC5 | Signal relay 5 V | 1 | 2 | C326376 |  |
| 2 | S3BB-13-F | Diode 3 A 100 V | 2 | 5 | C110514 |  |
| 2 | SMBJ12A | Surge clamp 12 V, one way | 1 | 10 | C353398 | A, not CA |

### Precision: buy exactly these

| Priority | Part | What | Need | Buy | LCSC | Note |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | WSL2512R0100FEA | Shunt 10m, 1 %, 1 W | 2 | 5 | C844901 | Cheap ones drift. Buy this maker |
| 2 | ARG03BTC1004 | Resistor 1M, 0.1 %, 0.1 W | 2 | 20 | C335092 |  |
| 2 | OPA2333AIDGKR | Precision amplifier | 2 | 2 | C19608 |  |
| 2 | REF3030AIDBZR | 3.0 V reference | 1 | 2 | C38423 |  |
| 2 | RT0603BRD07100KL | Resistor 100k, 0.1 %, 0.1 W | 1 | 20 | C122538 |  |
| 2 | RT0603BRD0710KL | Resistor 10k, 0.1 %, 0.1 W | 2 | 20 | C95204 |  |
| 2 | RT0603BRD07309KL | Resistor 309k, 0.1 %, 0.1 W | 1 | 20 | C861311 |  |
| 2 | RT0603BRD07499RL | Resistor 499R, 0.1 %, 0.1 W | 1 | 20 | C861432 |  |
| 2 | TLV431ACDBZR | Shunt regulator | 1 | 2 | C165142 | Another pin order than TL431 |
| 2 | WSL2512R0500FEA | Shunt 50m, 1 %, 1 W | 1 | 5 | C413486 | Cheap ones drift. Buy this maker |
| 2 | WSL2512R1000FEA | Shunt 100m, 1 %, 1 W | 1 | 2 | C844904 | Cheap ones drift. Buy this maker |

### Chips and small parts to solder by hand

| Priority | Part | What | Need | Buy | LCSC | Note |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 2N7002-7-F | N-channel MOSFET, small | 2 | 10 | C85049 |  |
| 1 | AO3400A | N-channel MOSFET, 30 V | 1 | 5 | C20917 |  |
| 1 | ESP32-WROOM-32UE-N4 | Controller module | 1 | 1 | C701344 | Not the 32U without E: its older chip is not supported by the firmware's library. The bare metal module. Yours is a development board and stays on the bench |
| 1 | LTST-C191KGKT | LED yellow-green | 4 | 50 | C125098 | Any yellow-green 0603 LED for about 2 V will do |
| 1 | MAX3232ECPWR | RS232 transceiver, bare chip | 1 | 2 | C11317 | The ordered module stays as a spare |
| 1 | MAX3485ESA+ | RS485 transceiver, bare chip | 1 | 2 | C18148 | The ordered module stays as a spare |
| 1 | MCP23017-E/SO | I/O expander, bare chip, wide SOIC-28 | 2 | 3 | C47023 | The ordered module stays as a spare |
| 1 | NUP2105LT1G | CAN surge protection | 1 | 10 | C14486 |  |
| 1 | SM712-02HTG | RS485 surge protection | 1 | 10 | C5449363 |  |
| 1 | SN65HVD230QDR | CAN transceiver, bare chip | 1 | 1 | C16468 | The ordered module stays as a spare |
| 1 | SN74AHCT1G125DBVR | Buffer, 3.3 V to 5 V | 1 | 5 | C7484 | AHCT, not AHC: only this one takes 3.3 V as a high level at 5 V |
| 1 | SN74LVC1G17DBVR | Schmitt buffer | 2 | 10 | C19829662 |  |
| 1 | TCA9548APWR | I2C multiplexer, bare chip | 1 | 2 | C130026 | The ordered module stays for the bench |
| 1 | TPS2051CDBVR | Power switch 0.5 A | 2 | 5 | C129581 |  |
| 1 | TPS2069CDBVR | Power switch 1.5 A | 2 | 5 | C181752 | Low stock |
| 1 | TPS563201DDCR | 3.3 V converter | 1 | 10 | C116592 |  |
| 1 | TPS70933DBVR | 3.3 V regulator, 30 V input | 1 | 5 | C89347 |  |
| 2 | 1N4148W-7-F | Small diode | 1 | 20 | C83528 |  |
| 2 | BAV199,215 | Low leakage double diode | 2 | 20 | C40919 | Not BAV99: it leaks more |
| 2 | ISO1640DWR | Isolator for I2C, wide package | 1 | 1 | C5216237 | Not ISO1640BDR: that one is the narrow 8-pin package |
| 2 | LM5050MK-1/NOPB | Ideal diode controller | 1 | 2 | C129323 |  |
| 2 | LM7705MM/NOPB | -0.23 V supply | 1 | 2 | C129980 |  |
| 2 | SN74LVC1G04DBVR | Inverter | 1 | 10 | C7827 |  |
| 2 | TLV75533PDBVR | 3.3 V regulator | 1 | 5 | C404027 |  |
| 2 | TMUX1108PWR | 8-way analogue switch | 1 | 1 | C1021800 |  |
| 2 | TPS3700DDCR | Window comparator | 1 | 2 | C33002 |  |
| 2 | TPSI3050DWZR | Isolated gate driver | 1 | 1 | C17227641 |  |
| 2 | UCC12040DVER | Isolated 5 V supply | 1 | 1 | C5216535 | Replaces the Hi-Link modules |

### Connectors

| Priority | Part | What | Need | Buy | LCSC | Note |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 1725669 | Screw terminal, 3 ways, 2.54 mm | 3 | 4 | C5288763 |  |
| 1 | B12B-XH-A(LF)(SN) | Header JST XH 2.50 mm, 12 ways | 3 | 5 | C158027 | Such kits usually stop at 5 ways. Check yours first |
| 1 | B2P-VH(LF)(SN) | Header JST VH 3.96 mm, 2 ways | 7 | 10 | C160315 |  |
| 1 | B4P-VH(LF)(SN) | Header JST VH 3.96 mm, 4 ways | 2 | 5 | C160317 |  |
| 1 | B6B-XH-A(LF)(SN) | Header JST XH 2.50 mm, 6 ways | 8 | 10 | C144397 | Such kits usually stop at 5 ways. Check yours first |
| 1 | B8B-XH-A(LF)(SN) | Header JST XH 2.50 mm, 8 ways | 3 | 5 | C157972 | Such kits usually stop at 5 ways. Check yours first |
| 2 | B3P-VH(LF)(SN) | Header JST VH 3.96 mm, 3 ways | 1 | 5 | C160316 |  |

### Common resistors and capacitors

| Priority | Part | What | Need | Buy | LCSC | Note |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | CC0603KRX7R9BB104 | Capacitor 100nF, 50V, X7R, 10 % | 67 | 100 | C14663 |  |
| 1 | CL10A475KO8NNNC | Capacitor 4.7uF, 16V, X5R, 10 % | 2 | 20 | C19666 |  |
| 1 | CL10B105KA8NNNC | Capacitor 1uF, 25V, X7R, 10 % | 9 | 20 | C29936 |  |
| 1 | CL10B223KB8NNNC | Capacitor 22nF, 50V, X7R, 10 % | 1 | 50 | C21122 |  |
| 1 | CL10B473KB8NNNC | Capacitor 47nF, 50V, X7R, 10 % | 2 | 100 | C1622 |  |
| 1 | CL10C102JB8NNNC | Capacitor 1nF, 50V, C0G, 5 % | 2 | 100 | C163508 |  |
| 1 | CL10C151JB8NNNC | Capacitor 150pF, 50V, C0G, 5 % | 2 | 20 | C37298 |  |
| 1 | CL10C331JB8NNNC | Capacitor 330pF, 50V, C0G, 5 % | 2 | 50 | C1664 |  |
| 1 | CL21A106KAYNNNE | Capacitor 10uF, 25V, X5R, 10 % | 28 | 40 | C15850 |  |
| 1 | CL21A226MAQNNNE | Capacitor 22uF, 25V, X5R, 20 % | 16 | 20 | C45783 |  |
| 1 | CL32B226KAJNNNE | Capacitor 22uF, 25V, X7R, 10 % | 19 | 30 | C309062 |  |
| 1 | RC0603FR-07100KL | Resistor 100k, 1 %, 0.1 W | 15 | 100 | C14675 |  |
| 1 | RC0603FR-07100RL | Resistor 100R, 1 %, 0.1 W | 3 | 100 | C105588 |  |
| 1 | RC0603FR-0710KL | Resistor 10k, 1 %, 0.1 W | 64 | 100 | C98220 |  |
| 1 | RC0603FR-0710RL | Resistor 10R, 1 %, 0.1 W | 7 | 100 | C109318 |  |
| 1 | RC0603FR-07127KL | Resistor 127k, 1 %, 0.1 W | 1 | 100 | C245905 |  |
| 1 | RC0603FR-071KL | Resistor 1k, 1 %, 0.1 W | 11 | 100 | C22548 |  |
| 1 | RC0603FR-0720KL | Resistor 20k, 1 %, 0.1 W | 3 | 100 | C105575 |  |
| 1 | RC0603FR-072K2L | Resistor 2k2, 1 %, 0.1 W | 6 | 100 | C114662 |  |
| 1 | RC0603FR-0730K1L | Resistor 30k1, 1 %, 0.1 W | 1 | 100 | C137745 |  |
| 1 | RC0603FR-0733K2L | Resistor 33k2, 1 %, 0.1 W | 1 | 100 | C185338 |  |
| 1 | RC0603FR-0733RL | Resistor 33R, 1 %, 0.1 W | 2 | 100 | C108661 |  |
| 1 | RC0603FR-0745K3L | Resistor 45k3, 1 %, 0.1 W | 1 | 100 | C227910 | Sold out on 2026-12-24. AC0603FR-0745K3L is the same value and size from the same maker |
| 1 | RC0603FR-0747KL | Resistor 47k, 1 %, 0.1 W | 1 | 100 | C105579 |  |
| 1 | RC0603FR-074K7L | Resistor 4k7, 1 %, 0.1 W | 4 | 100 | C99782 |  |
| 1 | RC0603FR-075K23L | Resistor 5k23, 1 %, 0.1 W | 1 | 100 | C23068 | Yageo's is nearly sold out. 0603WAF5231T5E from UNI-ROYAL is the same value |
| 1 | RC0603FR-076K04L | Resistor 6k04, 1 %, 0.1 W | 1 | 100 | C141680 |  |
| 1 | RC0603FR-0773K2L | Resistor 73k2, 1 %, 0.1 W | 1 | 100 | C163420 |  |
| 1 | RC0603FR-0775KL | Resistor 75k, 1 %, 0.1 W | 2 | 100 | C114636 |  |
| 1 | RC0603FR-077K5L | Resistor 7k5, 1 %, 0.1 W | 1 | 100 | C114634 |  |
| 1 | RC1206FR-07120RL | Resistor 120R, 1 %, 0.25 W | 2 | 100 | C114928 |  |
| 1 | RC1206FR-0782RL | Resistor 82R, 1 %, 0.25 W | 2 | 100 | C488989 |  |
| 2 | CC0805KKX5R8BB475 | Capacitor 4.7uF, 25V, X5R, 10 % | 1 | 20 | C132173 |  |
| 2 | CL10B103KB8NNNC | Capacitor 10nF, 50V, X7R, 10 % | 5 | 50 | C1589 |  |
| 2 | CL10B224KB8NNNC | Capacitor 220nF, 50V, X7R, 10 % | 2 | 20 | C64705 |  |
| 2 | CL10C101JB8NNNC | Capacitor 100pF, 50V, C0G, 5 % | 3 | 100 | C14858 |  |
| 2 | GRM1885C1H562JA01D | Capacitor 5.6nF, 50V, C0G, 5 % | 1 | 50 | C440183 |  |
| 2 | RC0603FR-0718KL | Resistor 18k, 1 %, 0.1 W | 1 | 100 | C114610 |  |
| 2 | RC0603FR-0724K9L | Resistor 24k9, 1 %, 0.1 W | 1 | 100 | C137761 |  |
| 2 | RC0603FR-0725K5L | Resistor 25k5, 1 %, 0.1 W | 1 | 100 | C273793 |  |
| 2 | RC0603FR-073K3L | Resistor 3k3, 1 %, 0.1 W | 2 | 100 | C108078 |  |
| 2 | RC0603FR-07499RL | Resistor 499R, 1 %, 0.1 W | 1 | 100 | C137714 |  |
| 2 | RC0603FR-0749K9L | Resistor 49k9, 1 %, 0.1 W | 1 | 100 | C114624 |  |
| 2 | RC0603FR-077K32L | Resistor 7k32, 1 %, 0.1 W | 1 | 100 | C23101 | Yageo's is nearly sold out. 0603WAF7321T5E from UNI-ROYAL is the same value |
| 2 | RC1206FR-071K1L | Resistor 1k1, 1 %, 0.25 W | 2 | 100 | C137377 |  |
| 2 | RC1206FR-073M01L | Resistor 3M01, 1 %, 0.25 W | 3 | 50 | C488770 |  |

### Fuses, housings and contacts for the cables

| Priority | Part | What | Need | Buy | LCSC | Note |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Contacts SVH-21T-P1.1 | JST VH, AWG 18 to 22 | 25 | 100 | C160349 |  |
| 1 | Contacts SXH-001T-P0.6 | JST XH, AWG 22 to 28 | 173 | 300 | C140573 | Less what the kit holds |
| 1 | Fuse 4 A slow | 5 x 20 mm glass, T4A 250 V | 2 | 5 | C142750 | One in the plus wire of each battery pack. Littelfuse 0218004.MXP |
| 1 | Housing VHR-2N | JST VH 3.96 mm, 2 ways | 7 | 10 | C595405 | VHR-2N-BK is the black version |
| 1 | Housing VHR-4N | JST VH 3.96 mm, 4 ways | 2 | 10 | C157898 |  |
| 1 | Housing XHP-12 | JST XH 2.50 mm, 12 ways | 3 | 10 | C157888 |  |
| 1 | Housing XHP-6 | JST XH 2.50 mm, 6 ways | 7 | 20 | C144405 |  |
| 1 | Housing XHP-8 | JST XH 2.50 mm, 8 ways | 3 | 20 | C144407 |  |
| 2 | Fuse 1.6 A fast | 5 x 20 mm glass, 250 V | 1 | 10 | C142725 | DC supply output. Littelfuse 021701.6MXP |
| 2 | Fuse 630 mA fast | 5 x 20 mm glass, 250 V | 1 | 10 | C142814 | Multimeter mA socket. Littelfuse 0217.630MXP |
| 2 | Housing VHR-3N | JST VH 3.96 mm, 3 ways | 1 | 10 | C157899 |  |

### Fitted by the board factory

The factory takes these from its own stock. **Do not buy them yourself.**

| Part | What | On each set | LCSC | Note |
| --- | --- | --- | --- | --- |
| BQ25798RQMR | Battery charger | 1 | C2876593 |  |
| TPS25730DREFR | USB PD controller | 1 | C22438973 |  |
| TPS3851H33EDRBR | Watchdog and 3.3 V supervisor | 1 | C717624 | H33E in the code matters |
| ADS1115IDGSR | 16-bit converter, bare chip | 1 | C37593 | The ADS1115 modules do not fit this board |
| INA226AIDGSR | Voltage and current monitor, bare chip | 3 | C49851 | The INA226 modules do not fit these boards |
| SN74LVC2G74DCUR | Flip-flop for the latches | 2 | C7851 |  |
| TPS16630PWPR | Electronic fuse and main switch | 1 | C1849461 | PWPR, not RGER |
| CSD17578Q3A | N-channel MOSFET 30 V | 2 | C205986 |  |
| CSD25402Q3A | P-channel MOSFET 20 V | 1 | C111356 |  |
| TPS55289RYQR | Converter of the DC supply | 1 | C5942077 |  |
| TPS56637RPAR | 5 V converter 6 A | 2 | C841386 |  |
| TYPE-C-31-M-12 | USB-C socket, 16 pins | 1 | C165948 |  |

At the shop's prices of 2026-12-23, the electronic parts to buy cost about **124 US dollars**, and the factory's parts about **30 dollars for each set**. Boards, assembly fees, delivery, taxes, cables and wall parts are not included.
<!-- list:end -->

## Decisions

**The camera stays.** It needs a USB port and no pins. No board changes.

**A second, small USB hub.** The main hub's four ports go to the touchscreen, the RP2040, the RTL-SDR and this second hub. The second one takes the camera and the FM transmitter's sound card and leaves two free ports, three without the sound card. The SDR stays on the main hub, because it sends the most data. Both hubs and everything on them share the 1.5 A of switch U51. That covers a stick, a keyboard and a mouse, not a hard disk or a phone being charged. The small hub also passes on only what one port of the main hub gives, which is not known until that hub is measured.

**Known kinds instead of unknown ones.** The owner's encoder, buttons and fuses are not at hand and their kinds are unknown, so the list buys the exact kinds. The three glass fuses come from LCSC, where the exact Littelfuse codes are sold in small numbers. The TH06 and the motion sensor are not bought again.

**UCC12040 instead of Hi-Link B0505S-1WR3.** The multimeter's 3.3 V regulator accepts 5.5 V at most.

| | UCC12040 | B0505S-1WR3 |
| --- | --- | --- |
| Output | Regulated 5.0 V | Not regulated. It rises when little current flows, which is the case here |
| Least load | None | Needs one to stay near 5 V |
| Safe with the 5.5 V regulator | Yes | Not without another part |

So the Hi-Link modules are not needed. The first design used the UCC12050, which has the same pins and is sold out.

**Modules or chips.** The boards carry bare chips for the I²C multiplexer, both expanders, CAN, RS232, RS485 and all current meters. They cost little, need no cables and have known pull-ups. The modules bought for these functions stay as spares and for the bench, because sending them back costs more than they are worth. Together with the ESP32 development board, the TCA9548A module lets the firmware read the TH06 and the VL53L0X before MVZ-MAIN exists.

**A bare ESP32 module.** The owner's ESP32 is a development board with its own USB chip and regulator. MVZ-MAIN has a place for the bare module, which costs about 4 dollars. Changing the finished board to save that is not worth it.

**MVZ-RF later.** Its switch HMC849 is sold out and costs 12 dollars. The two attenuators, the terminator and the coaxial cables do the same work by hand.

## Kits

| Kit | Advice |
| --- | --- |
| Resistors, SMD 0603 | **Not needed.** 12 of the 26 values are outside the common E24 series that most kits follow, and the boards use 63 pieces of 10 kΩ. Buying each value costs a few cents |
| Capacitors, SMD 0603 | **Not needed.** Kits rarely state the voltage. The values above 1 µF have to be bought by code anyway |
| Resistors and capacitors, THT | **Not needed.** The boards use none. Your Arduino kit is enough for the bench |
| XH connectors | You have one. Shops call this family "XH2.54", but the real pitch is 2.50 mm. It decides whether you still need 6, 8 and 12 ways |

Never replace these by something similar from a drawer: fuses, surge clamps, shunts, 0.1 % resistors, inductors, and the 22 µF 25 V capacitors in size 1210.
