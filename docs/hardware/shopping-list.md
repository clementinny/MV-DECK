# Shopping list

For **one** MV-DECK ZERO: MVZ-MAIN, MVZ-PSU, MVZ-DMM and MVZ-PWR. MVZ-RF is left out for now, see [Decisions](#decisions). The [table with every part](../../hardware/shopping-list.csv) also shows what you have, what is ordered and what the factory fits. [Your stock](../../hardware/owned.csv) lists the use of each thing you own.

> **Two carts.** Superbuy: order whenever you like, nothing there depends on the boards. LCSC: order after the independent review, because a correction can change a part.

- LCSC codes, stock and prices were read on 22 December 2026 and change daily. Search by code there, and compare the maker's number.
- On 1688, compare the full code with the photo. For chips prefer LCSC: copies are common elsewhere.
- *Priority 1* is for MVZ-PWR and MVZ-MAIN, which come first. *2* is for the DC supply and the multimeter. *3* waits for the measured case.
- *Buy* includes spares. Shops often sell small parts in packs of 50 or 100.

<!-- list:start -->
## Superbuy

### Take out of the cart

| Item | Quantity | Why or where |
| --- | --- | --- |
| ADS1115 module | 1 | MVZ-DMM needs the bare chip ADS1115IDGSR |
| Hi-Link B0505S-1WR3 | 2 | Not regulated. UCC12040DVER does this job |
| INA226 modules, thought to be R010 | 2 | The boards carry the chips and their own shunts |
| Panel sockets, 4 mm, insulated | 1 | Not this listing. Buy the shrouded sockets and the binding posts in the list below |
| ISO1640BDR | 1 | Narrow package. ISO1640DWR is the one that fits |

### Return, if the shop still takes it

| Item | Quantity | Why or where |
| --- | --- | --- |
| MP1584EN, 3.3 V | 1 | MVZ-MAIN has its own 3.3 V converter |
| MP1584EN, adjustable | 1 | MVZ-PWR has its own 5 V converters |
| MAX3485 module | 1 | MVZ-MAIN has the chip |
| SN65HVD230 module | 1 | MVZ-MAIN has the chip |
| MAX3232 module | 1 | MVZ-MAIN has the chip |
| Level converters, 4 channels | 2 | Every line of MVZ-MAIN is already 3.3 V |
| INA226 module R100 | 1 | MVZ-DMM has the chip and the shunt |
| MCP23017 module | 1 | MVZ-MAIN has two chips |

### Keep in the cart, and buy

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
| Banana plugs, 4 mm | 1 | DC supply |

### Add to the Superbuy cart

| Part | Exact kind | Need | Buy | 1688 search | Note |
| --- | --- | --- | --- | --- | --- |
| EC11 encoder with switch | 20 detents and 20 pulses, D shaft 6 mm, 15 or 20 mm long, M7 thread and nut | 1 | 2 | EC11 编码器 20定位 20脉冲 带开关 D轴 20mm 带螺母 | Not 30 detents with 15 pulses: the firmware expects 4 edges for each detent |
| Flux and solder wick | No-clean gel, 2 mm wick | 1 | 1 | 免洗助焊膏 吸锡带 2mm | For the parts with 0.65 mm pitch |
| Fuse 4 A slow | 5 x 20 mm glass, T4A 250 V | 2 | 10 | 力特 Littelfuse 5x20 保险丝 T4A 250V 慢断 | One in the plus wire of each battery pack |
| Fuse holder in a wire | 5 x 20 mm, with AWG 18 wire or thicker | 2 | 3 | 5x20 保险丝盒 带线 18AWG | One for each battery pack, close to the pack |
| Knob for EC11 | 6 mm D hole, aluminium, 20 to 25 mm wide | 1 | 1 | EC11 旋钮帽 铝合金 6mm D型孔 | Graphite or black |
| Momentary push button | Panel, normally open, 12 mm | 2 | 3 | 12mm 自复位 按钮开关 常开 无锁 面板 | On and forced off. Springs back. One green or black, one red. A switch that stays on does not work here |
| Silicone wire AWG 18 | Red and black, 2 m each | 1 | 1 | 18AWG 硅胶线 红黑 | Battery and 5 V |
| Silicone wire AWG 26 | Six colours, 5 m each | 1 | 1 | 26AWG 硅胶线 六色 | Signals |
| Tactile switch with cap | 12 x 12 x 7.3 mm, square stem, with caps | 4 | 10 | 轻触开关 12x12x7.3 带帽 方头 | Left, right, FN and ESC. They go on a piece of prototype board |
| Temperature sensor 103AT-2 | NTC 10 kohm at 25 C, B 3435, 1 % | 1 | 2 | 103AT-2 NTC 10K B3435 1% 热敏电阻 | Without it the battery does not charge. Not in stock at LCSC on the check date |
| USB-C plug with wires | Two wires, 5 V 5 A, 20 AWG or thicker, 15 cm | 1 | 2 | Type-C 公头 两线 5A 供电线 20AWG | NanoPi supply. Measure 5 V and its polarity first |
| 4 mm socket, shrouded | Panel, insulated, 1000 V CAT III marking, 10 A | 3 | 4 | 4mm 香蕉插座 面板 全绝缘 护套式 | V red, COM black, mA another colour |
| Binding post, 4 mm | Panel, insulated, 10 A | 2 | 2 | 4mm 接线柱 面板 红黑 10A | DC supply plus and minus. Another shape than the multimeter sockets |
| Fuse 1.6 A fast | 5 x 20 mm glass, 250 V | 1 | 10 | 力特 Littelfuse 5x20 保险丝 F1.6A 250V 快断 | DC supply output. Littelfuse 021701.6MXP |
| Fuse 630 mA fast | 5 x 20 mm glass, 250 V | 1 | 10 | 力特 Littelfuse 5x20 保险丝 F630mA 250V 快断 | Multimeter mA socket. Littelfuse 0217.630MXP |
| Fuse holder for a panel | 5 x 20 mm, screw cap, 250 V 10 A | 2 | 3 | 5x20 保险丝座 面板安装 螺旋 | Screw cap at the front, so that a fuse can be changed from outside |
| BNC socket with cable | Panel, 50 ohm, 15 cm | 1 | 1 | BNC 母座 面板 带线 | AD9833 output |
| HDMI cable, right angle | Flat, 20 to 30 cm | 1 | 1 | HDMI 弯头 软排线 30cm | Choose the direction after measuring |
| IPEX to SMA cable, 15 cm | SMA socket for a panel | 4 | 5 | IPEX 转 SMA 母 面板 15cm | LoRa, CC1101, nRF24 and GPS. Check the socket on each module first |
| Screws M3, nylon and steel | 6 and 8 mm | 40 | 60 | M3 尼龙螺丝 套装 | Nylon only on H2 and H4 of MVZ-DMM |

## LCSC

Everything below goes into one order there. [`lcsc-order.csv`](../../hardware/lcsc-order.csv) can be loaded into its BOM tool. **Order after the independent review.**

### Power and protection: buy exactly these

| Priority | Part | What | Need | Buy | LCSC | 1688 search | Note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 0452005.MRL | Fuse 5 A slow, 125 V | 1 | 2 | C66503 | 0452005.MRL 贴片保险丝 5A 慢断 |  |
| 1 | BLM21SP601SN1D | Ferrite bead 600 ohm | 1 | 2 | C3716677 | BLM21SP601SN1D 磁珠 0805 600R |  |
| 1 | MWSA0603S-1R0MT | Inductor 1.0 uH, 12 A | 1 | 2 | C112125 | MWSA0603S-1R0MT 一体成型电感 1uH 0603 |  |
| 1 | MWSA0603S-3R3MT | Inductor 3.3 uH, 8.5 A | 2 | 3 | C408446 | MWSA0603S-3R3MT 一体成型电感 3.3uH |  |
| 1 | SMBJ10A | Surge clamp 10 V, one way | 2 | 3 | C353406 | SMBJ10A TVS 二极管 单向 | A, not CA |
| 1 | SMBJ18A | Surge clamp 18 V, one way | 1 | 2 | C353379 | SMBJ18A TVS 二极管 单向 | A, not CA |
| 1 | SRN6045TA-2R2Y | Inductor 2.2 uH | 1 | 2 | C1332316 | SRN6045TA-2R2Y 功率电感 2.2uH 6x6mm |  |
| 2 | 0451003.MRL | Fuse 3 A fast, 125 V | 1 | 2 | C13982 | 0451003.MRL 贴片保险丝 3A 快断 |  |
| 2 | 0451005.MRL | Fuse 5 A fast, 125 V | 1 | 2 | C48467 | 0451005.MRL 贴片保险丝 5A 快断 |  |
| 2 | 0452004.MRL | Fuse 4 A slow, 125 V | 1 | 2 | C99551 | 0452004.MRL 贴片保险丝 4A 慢断 |  |
| 2 | G6K-2F-Y DC5 | Signal relay 5 V | 1 | 2 | C326376 | G6K-2F-Y DC5 信号继电器 5V 贴片 |  |
| 2 | MWSA0604S-4R7MT | Inductor 4.7 uH, 7 A | 1 | 2 | C408457 | MWSA0604S-4R7MT 一体成型电感 4.7uH |  |
| 2 | S3BB-13-F | Diode 3 A 100 V | 2 | 3 | C110514 | S3BB-13-F S3B 二极管 SMB |  |
| 2 | SMBJ12A | Surge clamp 12 V, one way | 1 | 2 | C353398 | SMBJ12A TVS 二极管 单向 | A, not CA |

### Precision: buy exactly these

| Priority | Part | What | Need | Buy | LCSC | 1688 search | Note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | WSL2512R0100FEA | Shunt 10m, 1 %, 1 W | 2 | 3 | C844901 | 合金电阻 2512 10mR 1% 1W | Cheap ones drift. Buy this maker |
| 2 | OPA2333AIDGKR | Precision amplifier | 2 | 2 | C19608 | OPA2333AIDGKR 零漂移运放 |  |
| 2 | REF3030AIDBZR | 3.0 V reference | 1 | 2 | C38423 | REF3030AIDBZR 3.0V 基准电压芯片 |  |
| 2 | RT0603BRD07100KL | Resistor 100k, 0.1 %, 0.1 W | 1 | 20 | C122538 | 贴片电阻 0603 100k 0.1% 25ppm |  |
| 2 | RT0603BRD0710KL | Resistor 10k, 0.1 %, 0.1 W | 2 | 20 | C95204 | 贴片电阻 0603 10k 0.1% 25ppm |  |
| 2 | RT0603BRD071ML | Resistor 1M, 0.1 %, 0.1 W | 2 | 20 | C326730 | 贴片电阻 0603 1M 0.1% 25ppm |  |
| 2 | RT0603BRD07309KL | Resistor 309k, 0.1 %, 0.1 W | 1 | 20 | C861311 | 贴片电阻 0603 309k 0.1% 25ppm |  |
| 2 | RT0603BRD07499RL | Resistor 499R, 0.1 %, 0.1 W | 1 | 20 | C861432 | 贴片电阻 0603 499R 0.1% 25ppm |  |
| 2 | TLV431ACDBZR | Shunt regulator | 1 | 2 | C165142 | TLV431ACDBZR 并联稳压 1.24V SOT-23 | Another pin order than TL431 |
| 2 | WSL2512R0500FEA | Shunt 50m, 1 %, 1 W | 1 | 2 | C413486 | 合金电阻 2512 50mR 1% 1W | Cheap ones drift. Buy this maker |
| 2 | WSL2512R1000FEA | Shunt 100m, 1 %, 1 W | 1 | 2 | C844904 | 合金电阻 2512 100mR 1% 1W | Cheap ones drift. Buy this maker |

### Chips and small parts to solder by hand

| Priority | Part | What | Need | Buy | LCSC | 1688 search | Note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 150060VS75000 | LED green | 4 | 5 | C6848499 | 150060VS75000 贴片 LED 0603 绿色 | Any green 0603 LED will do |
| 1 | 2N7002-7-F | N-channel MOSFET, small | 2 | 3 | C85049 | 2N7002-7-F N 沟道 MOS 管 SOT-23 |  |
| 1 | AO3400A | N-channel MOSFET, 30 V | 1 | 2 | C20917 | AO3400A N 沟道 MOS 管 SOT-23 |  |
| 1 | ESP32-WROOM-32U-N4 | Controller module | 1 | 1 | C328062 | ESP32-WROOM-32U-N4 ESP32-WROOM-32U 模块 | The bare metal module. Yours is a development board and stays on the bench |
| 1 | MAX3232ECPWR | RS232 transceiver, bare chip | 1 | 2 | C11317 | MAX3232ECPWR RS232 芯片 | The ordered module can go back |
| 1 | MAX3485ESA+ | RS485 transceiver, bare chip | 1 | 2 | C18148 | MAX3485ESA+ RS485 芯片 | The ordered module can go back |
| 1 | MCP23017-E/SO | I/O expander, bare chip, wide SOIC-28 | 2 | 3 | C47023 | MCP23017-E/SO IO 扩展芯片 SOP-28 | The ordered module can go back |
| 1 | NUP2105LT1G | CAN surge protection | 1 | 2 | C14486 | NUP2105LT1G CAN 总线 ESD 保护 |  |
| 1 | SM712-02HTG | RS485 surge protection | 1 | 2 | C5449363 | SM712-02HTG RS485 TVS 保护 |  |
| 1 | SN65HVD230DR | CAN transceiver, bare chip | 1 | 2 | C12084 | SN65HVD230DR CAN 收发器芯片 | The ordered module can go back |
| 1 | SN74LVC1G17DBVR | Schmitt buffer | 2 | 3 | C19829662 | SN74LVC1G17DBVR 施密特缓冲器 SOT-23-5 |  |
| 1 | TCA9548APWR | I2C multiplexer, bare chip | 1 | 2 | C130026 | TCA9548APWR I2C 多路复用芯片 | The ordered module stays for the bench |
| 1 | TPS2051CDBVR | Power switch 0.5 A | 1 | 2 | C129581 | TPS2051CDBVR USB 限流开关 0.5A |  |
| 1 | TPS2069CDBVR | Power switch 1.5 A | 2 | 3 | C181752 | TPS2069CDBVR USB 限流开关 1.5A | Low stock |
| 1 | TPS563201DDCR | 3.3 V converter | 1 | 2 | C116592 | TPS563201DDCR 3A 降压芯片 SOT-23-6 |  |
| 1 | TPS70933DBVR | 3.3 V regulator, 30 V input | 1 | 2 | C89347 | TPS70933DBVR 30V 输入 3.3V LDO |  |
| 2 | 1N4148W-7-F | Small diode | 1 | 2 | C83528 | 1N4148W-7-F 贴片二极管 1N4148W |  |
| 2 | BAV199,215 | Low leakage double diode | 2 | 3 | C40919 | BAV199 低漏电二极管 SOT-23 | Not BAV99: it leaks more |
| 2 | ISO1640DWR | Isolator for I2C, wide package | 1 | 1 | C5216237 | ISO1640DWR I2C 数字隔离器 SOIC-16 | Not ISO1640BDR: that one is the narrow 8-pin package |
| 2 | LM5050MK-1/NOPB | Ideal diode controller | 1 | 2 | C129323 | LM5050MK-1/NOPB 理想二极管控制器 |  |
| 2 | LM7705MM/NOPB | -0.23 V supply | 1 | 2 | C129980 | LM7705MM/NOPB 负压发生器芯片 |  |
| 2 | SN74LVC1G04DBVR | Inverter | 1 | 2 | C7827 | SN74LVC1G04DBVR 反相器 SOT-23-5 |  |
| 2 | TLV75533PDBVR | 3.3 V regulator | 1 | 2 | C404027 | TLV75533PDBVR 3.3V LDO SOT-23-5 |  |
| 2 | TMUX1108PWR | 8-way analogue switch | 1 | 1 | C1021800 | TMUX1108PWR 模拟开关芯片 |  |
| 2 | TPS3700DDCR | Window comparator | 1 | 2 | C33002 | TPS3700DDCR 窗口比较器 |  |
| 2 | TPSI3050DWZR | Isolated gate driver | 1 | 1 | C17227641 | TPSI3050DWZR 隔离栅极驱动芯片 |  |
| 2 | UCC12040DVER | Isolated 5 V supply | 1 | 1 | C5216535 | UCC12040DVER 隔离电源芯片 | Replaces the Hi-Link modules |

### Connectors

| Priority | Part | What | Need | Buy | LCSC | 1688 search | Note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 1725669 | Screw terminal, 3 ways, 2.54 mm | 3 | 4 | C5288763 | 1725669 2.54mm 接线端子 3P |  |
| 1 | B12B-XH-A(LF)(SN) | Header JST XH 2.50 mm, 12 ways | 3 | 4 | C158027 | JST XH 直针座 12P | Such kits usually stop at 5 ways. Check yours first |
| 1 | B2P-VH(LF)(SN) | Header JST VH 3.96 mm, 2 ways | 7 | 9 | C160315 | JST VH 直针座 2P |  |
| 1 | B4P-VH(LF)(SN) | Header JST VH 3.96 mm, 4 ways | 2 | 3 | C160317 | JST VH 直针座 4P |  |
| 1 | B6B-XH-A(LF)(SN) | Header JST XH 2.50 mm, 6 ways | 8 | 10 | C144397 | JST XH 直针座 6P | Such kits usually stop at 5 ways. Check yours first |
| 1 | B8B-XH-A(LF)(SN) | Header JST XH 2.50 mm, 8 ways | 3 | 4 | C157972 | JST XH 直针座 8P | Such kits usually stop at 5 ways. Check yours first |
| 2 | B3P-VH(LF)(SN) | Header JST VH 3.96 mm, 3 ways | 1 | 2 | C160316 | JST VH 直针座 3P |  |

### Common resistors and capacitors

| Priority | Part | What | Need | Buy | LCSC | 1688 search | Note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | CL10A475KO8NNNC | Capacitor 4.7uF, 16V, X5R, 10 % | 2 | 20 | C19666 | 贴片电容 0603 4.7uF 16V X5R |  |
| 1 | CL10B104KB8NNNC | Capacitor 100nF, 50V, X7R, 10 % | 65 | 80 | C1591 | 贴片电容 0603 100nF 50V X7R |  |
| 1 | CL10B105KA8NNNC | Capacitor 1uF, 25V, X7R, 10 % | 8 | 20 | C29936 | 贴片电容 0603 1uF 25V X7R |  |
| 1 | CL10B223KB8NNNC | Capacitor 22nF, 50V, X7R, 10 % | 1 | 20 | C21122 | 贴片电容 0603 22nF 50V X7R |  |
| 1 | CL10B473KB8NNNC | Capacitor 47nF, 50V, X7R, 10 % | 2 | 20 | C1622 | 贴片电容 0603 47nF 50V X7R |  |
| 1 | CL10C102JB8NNNC | Capacitor 1nF, 50V, C0G, 5 % | 2 | 20 | C163508 | 贴片电容 0603 1nF 50V C0G |  |
| 1 | CL10C151JB8NNNC | Capacitor 150pF, 50V, C0G, 5 % | 2 | 20 | C37298 | 贴片电容 0603 150pF 50V C0G |  |
| 1 | CL10C331JB8NNNC | Capacitor 330pF, 50V, C0G, 5 % | 2 | 20 | C1664 | 贴片电容 0603 330pF 50V C0G |  |
| 1 | CL21A106KAYNNNE | Capacitor 10uF, 25V, X5R, 10 % | 27 | 40 | C15850 | 贴片电容 0805 10uF 25V X5R |  |
| 1 | CL21A226MAQNNNE | Capacitor 22uF, 25V, X5R, 20 % | 14 | 20 | C45783 | 贴片电容 0805 22uF 25V X5R |  |
| 1 | CL32B226KAJNNNE | Capacitor 22uF, 25V, X7R, 10 % | 17 | 30 | C309062 | 贴片电容 1210 22uF 25V X7R |  |
| 1 | RC0603FR-07100KL | Resistor 100k, 1 %, 0.1 W | 14 | 20 | C14675 | 贴片电阻 0603 100k 1% |  |
| 1 | RC0603FR-07100RL | Resistor 100R, 1 %, 0.1 W | 2 | 20 | C105588 | 贴片电阻 0603 100R 1% |  |
| 1 | RC0603FR-0710KL | Resistor 10k, 1 %, 0.1 W | 63 | 80 | C98220 | 贴片电阻 0603 10k 1% |  |
| 1 | RC0603FR-0710RL | Resistor 10R, 1 %, 0.1 W | 7 | 20 | C109318 | 贴片电阻 0603 10R 1% |  |
| 1 | RC0603FR-07127KL | Resistor 127k, 1 %, 0.1 W | 1 | 20 | C245905 | 贴片电阻 0603 127k 1% |  |
| 1 | RC0603FR-071KL | Resistor 1k, 1 %, 0.1 W | 11 | 20 | C22548 | 贴片电阻 0603 1k 1% |  |
| 1 | RC0603FR-0720KL | Resistor 20k, 1 %, 0.1 W | 3 | 20 | C105575 | 贴片电阻 0603 20k 1% |  |
| 1 | RC0603FR-072K2L | Resistor 2k2, 1 %, 0.1 W | 6 | 20 | C114662 | 贴片电阻 0603 2k2 1% |  |
| 1 | RC0603FR-0730K1L | Resistor 30k1, 1 %, 0.1 W | 1 | 20 | C137745 | 贴片电阻 0603 30k1 1% |  |
| 1 | RC0603FR-0733K2L | Resistor 33k2, 1 %, 0.1 W | 1 | 20 | C185338 | 贴片电阻 0603 33k2 1% |  |
| 1 | RC0603FR-0733RL | Resistor 33R, 1 %, 0.1 W | 2 | 20 | C108661 | 贴片电阻 0603 33R 1% |  |
| 1 | RC0603FR-0745K3L | Resistor 45k3, 1 %, 0.1 W | 1 | 20 | C245971 | 贴片电阻 0603 45k3 1% |  |
| 1 | RC0603FR-0747KL | Resistor 47k, 1 %, 0.1 W | 1 | 20 | C105579 | 贴片电阻 0603 47k 1% |  |
| 1 | RC0603FR-074K7L | Resistor 4k7, 1 %, 0.1 W | 4 | 20 | C99782 | 贴片电阻 0603 4k7 1% |  |
| 1 | RC0603FR-075K23L | Resistor 5k23, 1 %, 0.1 W | 1 | 20 | C23068 | 贴片电阻 0603 5k23 1% | Yageo's is nearly sold out. 0603WAF5231T5E from UNI-ROYAL is the same value |
| 1 | RC0603FR-076K04L | Resistor 6k04, 1 %, 0.1 W | 1 | 20 | C141680 | 贴片电阻 0603 6k04 1% |  |
| 1 | RC0603FR-0773K2L | Resistor 73k2, 1 %, 0.1 W | 1 | 20 | C163420 | 贴片电阻 0603 73k2 1% |  |
| 1 | RC0603FR-0775KL | Resistor 75k, 1 %, 0.1 W | 2 | 20 | C114636 | 贴片电阻 0603 75k 1% |  |
| 1 | RC0603FR-077K5L | Resistor 7k5, 1 %, 0.1 W | 1 | 20 | C114634 | 贴片电阻 0603 7k5 1% |  |
| 1 | RC1206FR-07120RL | Resistor 120R, 1 %, 0.25 W | 2 | 20 | C114928 | 贴片电阻 1206 120R 1% |  |
| 1 | RC1206FR-0782RL | Resistor 82R, 1 %, 0.25 W | 2 | 20 | C488989 | 贴片电阻 1206 82R 1% |  |
| 2 | CL10B103KB8NNNC | Capacitor 10nF, 50V, X7R, 10 % | 5 | 20 | C1589 | 贴片电容 0603 10nF 50V X7R |  |
| 2 | CL10B224KB8NNNC | Capacitor 220nF, 50V, X7R, 10 % | 2 | 20 | C64705 | 贴片电容 0603 220nF 50V X7R |  |
| 2 | CL10C101JB8NNNC | Capacitor 100pF, 50V, C0G, 5 % | 3 | 20 | C14858 | 贴片电容 0603 100pF 50V C0G |  |
| 2 | CL21A475KAQNNNE | Capacitor 4.7uF, 25V, X5R, 10 % | 1 | 20 | C1779 | 贴片电容 0805 4.7uF 25V X5R |  |
| 2 | GRM1885C1H562JA01D | Capacitor 5.6nF, 50V, C0G, 5 % | 1 | 20 | C440183 | 贴片电容 0603 5.6nF 50V C0G |  |
| 2 | RC0603FR-0718KL | Resistor 18k, 1 %, 0.1 W | 1 | 20 | C114610 | 贴片电阻 0603 18k 1% |  |
| 2 | RC0603FR-0724K9L | Resistor 24k9, 1 %, 0.1 W | 1 | 20 | C137761 | 贴片电阻 0603 24k9 1% |  |
| 2 | RC0603FR-0725K5L | Resistor 25k5, 1 %, 0.1 W | 1 | 20 | C273793 | 贴片电阻 0603 25k5 1% |  |
| 2 | RC0603FR-073K3L | Resistor 3k3, 1 %, 0.1 W | 2 | 20 | C108078 | 贴片电阻 0603 3k3 1% |  |
| 2 | RC0603FR-07499RL | Resistor 499R, 1 %, 0.1 W | 1 | 20 | C137714 | 贴片电阻 0603 499R 1% |  |
| 2 | RC0603FR-0749K9L | Resistor 49k9, 1 %, 0.1 W | 1 | 20 | C114624 | 贴片电阻 0603 49k9 1% |  |
| 2 | RC0603FR-077K32L | Resistor 7k32, 1 %, 0.1 W | 1 | 20 | C23101 | 贴片电阻 0603 7k32 1% | Yageo's is nearly sold out. 0603WAF7321T5E from UNI-ROYAL is the same value |
| 2 | RC1206FR-071K1L | Resistor 1k1, 1 %, 0.25 W | 2 | 20 | C137377 | 贴片电阻 1206 1k1 1% |  |
| 2 | RC1206FR-073M01L | Resistor 3M01, 1 %, 0.25 W | 3 | 20 | C488770 | 贴片电阻 1206 3M01 1% |  |

### Housings and contacts for the cables

| Priority | Part | What | Need | Buy | LCSC | 1688 search | Note |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Contacts SVH-21T-P1.1 | JST VH, AWG 18 to 22 | 25 | 40 | C160349 | VH3.96 端子 |  |
| 1 | Contacts SXH-001T-P0.6 | JST XH, AWG 22 to 28 | 173 | 250 | C140573 | XH2.54 端子 | Less what the kit holds |
| 1 | Housing VHR-2N | JST VH 3.96 mm, 2 ways | 7 | 10 | C595405 | VH3.96 胶壳 2P | VHR-2N-BK is the black version |
| 1 | Housing VHR-4N | JST VH 3.96 mm, 4 ways | 2 | 3 | C157898 | VH3.96 胶壳 4P |  |
| 1 | Housing XHP-12 | JST XH 2.50 mm, 12 ways | 3 | 4 | C157888 | XH2.54 胶壳 12P |  |
| 1 | Housing XHP-6 | JST XH 2.50 mm, 6 ways | 7 | 10 | C144405 | XH2.54 胶壳 6P |  |
| 1 | Housing XHP-8 | JST XH 2.50 mm, 8 ways | 3 | 4 | C144407 | XH2.54 胶壳 8P |  |
| 2 | Housing VHR-3N | JST VH 3.96 mm, 3 ways | 1 | 2 | C157899 | VH3.96 胶壳 3P |  |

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

At the shop's prices of 2026-12-22, the electronic parts to buy cost about **92 US dollars**, and the factory's parts about **30 dollars for each set**. Boards, assembly fees, delivery, taxes, cables and wall parts are not included.
<!-- list:end -->

## Decisions

**The camera stays.** It needs a USB port and no pins, and the hub has one port left. No board changes.

**Known kinds instead of unknown ones.** The owner's encoder, buttons and fuses are not at hand and their kinds are unknown, so the list buys the exact kinds. The TH06 and the motion sensor are not bought again.

**UCC12040 instead of Hi-Link B0505S-1WR3.** The multimeter's 3.3 V regulator accepts 5.5 V at most.

| | UCC12040 | B0505S-1WR3 |
| --- | --- | --- |
| Output | Regulated 5.0 V | Not regulated. It rises when little current flows, which is the case here |
| Least load | None | Needs one to stay near 5 V |
| Safe with the 5.5 V regulator | Yes | Not without another part |

So the Hi-Link modules are not needed. The first design used the UCC12050, which has the same pins and is sold out.

**Modules or chips.** The boards carry bare chips for the I²C multiplexer, both expanders, CAN, RS232, RS485 and all current meters. They cost little, need no cables and have known pull-ups. The modules bought for these functions can go back. Compare the refund with what the return costs, because some are worth less than their postage. The exception is the TCA9548A module: together with the ESP32 development board it lets the firmware read the TH06 and the VL53L0X before MVZ-MAIN exists.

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
