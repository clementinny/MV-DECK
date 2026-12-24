"""MVZ-MAIN, revision P04: controllers, buses, expanders, module connectors and field interfaces."""
import csv
from pathlib import Path

from parts import Kit, library, write_library, write_zero
from schematic import NC, Project

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "hardware" / "p04"
LIB = ROOT / "hardware" / "lib" / "mvdeck.kicad_sym"
NOTES = ("Not ready for manufacture: independent review and bench checks are pending",
         "Module connectors use our own wire order. Match each cable to the marking on the module")


def build():
    p = Project("mvz-main", "MVZ-MAIN", "P04", "2026-12-24", {"+5V", "+3V3", "+3V3_RF", "V3V3"}, [LIB], NOTES)
    supply(p), esp32(p), i2c(p), radios(p), panel(p), field(p), usb(p), lights(p)
    return p


def supply(p):
    s = p.sheet("supply", "5 V input and 3.3 V rail")
    k = Kit(s)
    s.box(15, 15, 185, 75, "5 V INPUT", "From MVZ-PWR. Budget for this board: 6 A, see docs/hardware/power.md")
    s.part("Connector_Generic:Conn_01x04", "J10", "5V IN", (40, 50), {"1": "+5V", "2": "+5V", "3": "GND", "4": "GND"},
           fp="Connector_JST:JST_VH_B4P-VH_1x04_P3.96mm_Vertical", mpn="B4P-VH(LF)(SN)", maker="JST")
    k.c("C10", "22u", 75, 50, "+5V"), k.c("C11", "22u", 95, 50, "+5V"), k.c("C12", "100n", 115, 50, "+5V")
    s.flag("+5V", (145, 45)), s.flag("GND", (170, 45))

    s.box(15, 100, 385, 100, "3.3 V, 3 A BUCK",
          "Vout = 0.768 V x (1 + 33.2k / 10k) = 3.318 V. Values from the TPS563201 data sheet, table 7-2")
    s.part("Regulator_Switching:TPS563201", "U27", "TPS563201DDCR", (90, 145),
           {"VIN": "+5V", "EN": "+5V", "GND": "GND", "SW": "SW3V3", "VBST": "BST3V3", "VFB": "FB3V3"},
           fp="Package_TO_SOT_SMD:SOT-23-6", mpn="TPS563201DDCR", maker="Texas Instruments",
           note="EN joined to VIN, inside its 17 V rating")
    k.c("C13", "10u", 25, 130, "+5V"), k.c("C14", "10u", 50, 130, "+5V"), k.c("C15", "100n", 25, 155, "+5V")
    k.c("C16", "100n", 150, 145, "BST3V3", "SW3V3")
    s.part("Device:L", "L27", "2.2u 4.8A", (190, 140), {"1": "SW3V3", "2": "+3V3"}, 90,
           fp="Inductor_SMD:L_Bourns_SRN6045TA", mpn="SRN6045TA-2R2Y", maker="Bourns",
           note="Saturation current to confirm against the Bourns data sheet")
    k.r("R27", "33k2", 235, 130, "+3V3", "FB3V3"), k.r("R28", "10k", 235, 150, "FB3V3", "GND")
    k.c("C17", "22u", 275, 145, "+3V3"), k.c("C18", "22u", 295, 145, "+3V3"), k.c("C19", "100n", 315, 145, "+3V3")
    s.flag("+3V3", (345, 140))

    s.box(15, 210, 385, 65, "FILTERED RAIL FOR RADIOS", "Keeps converter ripple out of the receivers")
    s.part("Device:FerriteBead", "FB1", "600R 3A", (60, 245), {"1": "+3V3", "2": "+3V3_RF"}, 90,
           fp="Inductor_SMD:L_0805_2012Metric", mpn="BLM21SP601SN1D", maker="Murata",
           note="Current rating to confirm against the Murata data sheet")
    k.c("C20", "22u", 100, 245, "+3V3_RF"), k.c("C21", "22u", 120, 245, "+3V3_RF"), k.c("C22", "100n", 140, 245, "+3V3_RF")
    s.flag("+3V3_RF", (170, 240))


def esp32(p):
    s = p.sheet("esp32", "ESP32 and its links")
    k = Kit(s)
    s.part("RF_Module:ESP32-WROOM-32UE", "U20", "ESP32-WROOM-32UE-N4", (110, 105), {
        "EN": "ESP_EN", "SENSOR_VP": "BUSY", "SENSOR_VN": "CAN_RX", "VDD": "+3V3", "GND": "GND",
        "17": NC, "18": NC, "19": NC, "20": NC, "21": NC, "22": NC,
        "IO0": "ESP_IO0", "TXD0/IO1": "ESP_TX0", "IO2": "ESP_IO2", "RXD0/IO3": "ESP_RX0", "IO4": "RF_TXEN",
        "IO5": "FSYNC", "IO12": "ESP_IO12", "IO13": "NRF_CS", "IO14": "CC_CS", "IO15": "MUX_RST_N",
        "IO16": "PI_TX", "IO17": "ESP_TX", "IO18": "ESP_SCK", "IO19": "MISO", "IO21": "SDA", "IO22": "SCL",
        "IO23": "ESP_MOSI", "IO25": "CAN_TX", "IO26": "RF_RXEN", "IO27": "LORA_CS", "IO32": "CE",
        "IO33": "LORA_RST", "IO34": "GDO0", "IO35": "DIO1"},
        fp="RF_Module:ESP32-WROOM-32UE", mpn="ESP32-WROOM-32UE-N4", maker="Espressif",
        note="Chip of revision 3, which esp-hal asks for. Pins 17 to 22 are not connected")
    k.c("C23", "22u", 30, 60, "+3V3"), k.c("C24", "100n", 60, 60, "+3V3")
    s.box(200, 15, 200, 80, "RESET, BOOT AND PROGRAMMING", "Six-wire header for a 3.3 V USB serial adapter (HW-25)")
    k.r("R20", "10k", 230, 45, "+3V3", "ESP_EN"), k.c("C25", "1u", 270, 47, "ESP_EN")
    k.r("R21", "10k", 230, 60, "+3V3", "ESP_IO0")
    s.part("Connector_Generic:Conn_01x06", "J120", "PROG", (345, 50),
           {"1": "GND", "2": "+3V3", "3": "ESP_EN", "4": "ESP_IO0", "5": "ESP_TX0", "6": "ESP_RX0"},
           fp="Connector_PinHeader_2.54mm:PinHeader_1x06_P2.54mm_Vertical", mpn="PZ254V-11-06P", maker="XFCN")
    k.tp("TP20", "ESP_IO2", (285, 80)), k.tp("TP21", "ESP_IO12", (315, 80))
    s.box(200, 105, 200, 55, "HOST LINK, UART6 OF THE NANOPI",
          "CON7: pin 4 is the host's TX, pin 6 its RX, pin 8 GND. 1k limits current while one side is off")
    s.part("Connector_Generic:Conn_01x03", "J110", "HOST UART", (345, 140), {"1": "GND", "2": "PI_TX_J", "3": "PI_RX"},
           fp="Connector_JST:JST_XH_B3B-XH-A_1x03_P2.50mm_Vertical", mpn="B3B-XH-A(LF)(SN)", maker="JST")
    k.r("R22", "1k", 240, 130, "PI_TX_J", "PI_TX"), k.r("R23", "1k", 240, 145, "ESP_TX", "PI_RX")
    s.box(200, 170, 200, 100, "LEVELS DURING RESET",
          "Every chip select high, every enable low, until the firmware runs. IO5 and IO15 also need this level to boot")
    ups = [("R30", "LORA_CS"), ("R31", "CC_CS"), ("R32", "NRF_CS"), ("R33", "FSYNC"), ("R34", "MUX_RST_N"),
           ("R35", "LORA_RST")]
    downs = [("R36", "CE", "10k"), ("R37", "RF_RXEN", "10k"), ("R38", "RF_TXEN", "10k"), ("R39", "BUSY", "100k"),
             ("R40", "DIO1", "100k"), ("R41", "GDO0", "100k")]
    for i, (ref, net) in enumerate(ups):
        k.r(ref, "10k", 235, 192 + i * 13, "+3V3", net)
    for i, (ref, net, val) in enumerate(downs):
        k.r(ref, val, 335, 192 + i * 13, net, "GND")
    s.box(15, 200, 175, 70, "SPI SOURCE RESISTORS", "Damp the shared clock and data lines at the ESP32")
    k.r("R42", "33R", 90, 225, "ESP_SCK", "SCK"), k.r("R43", "33R", 90, 245, "ESP_MOSI", "MOSI")


def i2c(p):
    s = p.sheet("i2c", "I2C multiplexer and control lines")
    k = Kit(s)
    mux = {"SCL": "SCL", "SDA": "SDA", "~{RESET}": "MUX_RST_N", "A0": "GND", "A1": "GND", "A2": "GND",
           "VCC": "+3V3", "GND": "GND"}
    mux.update({f"{a}{n}": f"{a}{n}" for n in range(8) for a in ("SD", "SC")})
    s.part("Interface_Expansion:TCA9548APWR", "U30", "TCA9548APWR", (70, 75), mux, mpn="TCA9548APWR",
           maker="Texas Instruments", note="Address 0x70")
    k.c("C30", "100n", 25, 55, "+3V3")
    k.r("R50", "2k2", 40, 130, "+3V3", "SDA"), k.r("R51", "2k2", 40, 143, "+3V3", "SCL")
    s.box(130, 15, 275, 150, "SENSOR MODULES, ONE PER CHANNEL", "Order on every cable: GND, 3V3, SDA, SCL")
    mods = [("J131", "TH06 (U31)", 0), ("J133", "DS3231 (U33)", 2), ("J134", "MPU6500 (U34)", 3),
            ("J135", "ADS1115 (U35)", 4), ("J136", "MCP4725 (U36)", 4), ("J137", "DRV2605L (U37)", 5),
            ("J138", "PN532 (U38)", 6), ("J139", "VL53L0X (U39)", 7)]
    for i, (ref, name, ch) in enumerate(mods):
        k.xh(ref, name, (165 + (i % 4) * 63, 55 + (i // 4) * 30), ["GND", "+3V3", f"SD{ch}", f"SC{ch}"])
    for i in range(8):
        pull = "4k7" if i == 1 else "10k"  # channel 1 runs over cables to two boards
        k.r(f"R{60 + i}", pull, 160 + (i % 4) * 63, 108 + (i // 4) * 26, "+3V3", f"SD{i}")
        k.r(f"R{70 + i}", pull, 160 + (i % 4) * 63, 120 + (i // 4) * 26, "+3V3", f"SC{i}")
    s.part("Interface_Expansion:MCP23017_SO", "U26", "MCP23017-E/SO", (70, 215), {
        "SDA": "SDA", "SCK": "SCL", "INTA": NC, "INTB": NC, "~{RESET}": "ESP_EN", "A0": "+3V3", "A1": "GND", "A2": "GND",
        "VDD": "+3V3", "VSS": "GND", "GPA0": "WDI", "GPA1": "LATCH_RST", "GPA2": "LATCH_STAT", "GPA3": "LATCH_CAUSE",
        "GPA4": "ADF_LE", "GPA5": "ADF_CE", "GPA6": "ADF_LD", "GPA7": "SPARE_A7", "GPB0": "AMP_INSERT",
        "GPB1": "AMP_EN", "GPB2": "CAN_RS", "GPB3": "SW_FLT_N", "GPB4": "LCD_EN", "GPB5": "HUB_EN",
        "GPB6": "BOARD_INT_N", "GPB7": "PWR_OFF"}, mpn="MCP23017-E/SO", maker="Microchip",
        note="Address 0x21. Reset together with the ESP32, so its outputs return to the resting levels")
    k.c("C31", "100n", 25, 195, "+3V3")
    k.tp("TP26", "SPARE_A7", (25, 235))
    s.box(130, 175, 275, 100, "RESTING LEVEL OF EVERY CONTROL LINE",
          "Low: supply tripped, RF generator off, amplifier bypassed and unpowered. High: CAN listens only, screen and hub on")
    downs = [("R80", "WDI"), ("R81", "LATCH_RST"), ("R82", "ADF_LE"), ("R83", "ADF_CE"), ("R84", "AMP_INSERT"),
             ("R85", "AMP_EN"), ("R86", "PWR_OFF"), ("R92", "ADF_LD")]
    ups = [("R87", "CAN_RS"), ("R88", "SW_FLT_N"), ("R89", "LCD_EN"), ("R90", "HUB_EN"), ("R91", "BOARD_INT_N"),
           ("R93", "LATCH_STAT"), ("R94", "LATCH_CAUSE")]
    for i, (ref, net) in enumerate(downs):
        k.r(ref, "10k", 170 + (i // 4) * 62, 200 + (i % 4) * 17, net, "GND")
    for i, (ref, net) in enumerate(ups):
        k.r(ref, "10k", 300 + (i // 4) * 62, 200 + (i % 4) * 17, "+3V3", net)


def radios(p):
    s = p.sheet("radios", "Radios, generators and board connectors")
    k = Kit(s)
    s.box(15, 15, 385, 90, "SPI MODULES", "One 3.3 V bus, one transfer at a time")
    k.xh("J121", "Core1262-HF (U21)", (50, 62), ["GND", "+3V3_RF", "SCK", "MOSI", "MISO", "LORA_CS", "LORA_RST", "BUSY",
                                                 "DIO1", "RF_RXEN", "RF_TXEN", "GND"])
    k.xh("J122", "CC1101 (U22)", (125, 57), ["GND", "+3V3_RF", "SCK", "MOSI", "MISO", "CC_CS", "GDO0", "GND"])
    k.xh("J123", "nRF24L01+ (U23)", (200, 57), ["GND", "+3V3_RF", "SCK", "MOSI", "MISO", "NRF_CS", "CE", "GND"])
    k.xh("J124", "AD9833 (U24)", (275, 57), ["GND", "+3V3_RF", "SCK", "MOSI", "FSYNC", "GND"])
    k.c("C40", "10u", 330, 60, "+3V3_RF"), k.c("C41", "10u", 350, 60, "+3V3_RF"), k.c("C42", "100n", 370, 60, "+3V3_RF")
    s.box(15, 115, 385, 75, "RF BENCH", "ADF4351 off and amplifier unpowered at rest. Attenuators stay outside, on coaxial cable")
    k.xh("J125", "ADF4351 board (U28)", (50, 160), ["GND", "+5V", "SCK", "MOSI", "ADF_LE", "ADF_CE", "ADF_LD", "GND"],
         note="Check this board's supply input and 3.3 V logic before connecting")
    s.part("Power_Management:TPS2051CDBV", "U53", "TPS2051CDBVR", (150, 155),
           {"IN": "+5V", "EN": "AMP_EN", "GND": "GND", "OUT": "+5V_AMP", "~{FLT}": "SW_FLT_N"},
           mpn="TPS2051CDBVR", maker="Texas Instruments", note="Limits the amplifier to 0.5 A")
    k.c("C43", "10u", 200, 160, "+5V_AMP"), k.c("C44", "100n", 110, 160, "+5V")
    k.xh("J126", "MVZ-RF", (260, 157), ["GND", "+5V_AMP", "+3V3", "AMP_INSERT", "GND"])
    s.box(15, 200, 385, 75, "OTHER BOARDS", "Supply 1-12 V, isolated multimeter, battery and power")
    k.xh("J150", "MVZ-PSU", (50, 240), ["GND", "+3V3", "SDA", "SCL", "SD1", "SC1", "WDI", "LATCH_RST", "LATCH_STAT",
                                        "LATCH_CAUSE", "BOARD_INT_N", "GND"])
    k.xh("J151", "MVZ-DMM", (150, 240), ["GND", "+5V", "+3V3", "SDA", "SCL", "GND"])
    k.xh("J152", "MVZ-PWR", (250, 240), ["GND", "+3V3", "SD1", "SC1", "BOARD_INT_N", "PWR_OFF"])


def panel(p):
    s = p.sheet("panel", "Front panel, audio, GPS and tags")
    k = Kit(s)
    s.part("mvdeck:RP2040-Zero", "U14", "RP2040-Zero", (75, 65), {
        "GP0": "TX232", "GP1": "RX232", "GP2": "HMI_SDA", "GP3": "HMI_SCL", "GP4": "TX485", "GP5": "RX485",
        "GP6": "DIR485", "GP7": "IR_RX", "GP8": "BCLK", "GP9": "WS", "GP10": "MIC_DATA", "GP11": "AMP_DATA",
        "GP12": "ENC_A", "GP13": "ENC_B", "GP14": "GPS_TX", "GP15": "RFID_TX", "GP26": "MOUSE_X", "GP27": "MOUSE_Y",
        "GP28": "SW_OR_INT", "GP29": "IR_PWM", "3V3": "V3V3", "GND": "GND", "5V": NC}, fp="mvdeck:Waveshare_RP2040-Zero", mpn="RP2040-Zero",
        maker="Waveshare", note="5V is the USB supply of this module. It stays open here so the board cannot feed the hub")
    s.text(100, 95, "Powered over its own USB cable.\nV3V3 is its regulator output, for this sheet only.")
    s.part("Interface_Expansion:MCP23017_SO", "U25", "MCP23017-E/SO", (75, 170), {
        "SDA": "HMI_SDA", "SCK": "HMI_SCL", "INTA": NC, "INTB": NC, "~{RESET}": "V3V3", "A0": "GND", "A1": "GND",
        "A2": "GND", "VDD": "V3V3", "VSS": "GND", "GPA0": "NAV_UP", "GPA1": "NAV_DOWN", "GPA2": "NAV_LEFT",
        "GPA3": "NAV_RIGHT", "GPA4": "NAV_OK", "GPA5": "KEY_FN", "GPA6": "KEY_ESC", "GPA7": "TP_RST",
        "GPB0": "CLICK_L", "GPB1": "CLICK_R", "GPB2": "ENC_SW", "GPB3": "LED_EN", "GPB4": NC, "GPB5": NC, "GPB6": NC,
        "GPB7": NC}, mpn="MCP23017-E/SO", maker="Microchip", note="Address 0x20, internal pull-ups on the keys")
    k.c("C50", "100n", 22, 140, "V3V3"), k.c("C51", "10u", 22, 115, "V3V3")
    k.r("R100", "4k7", 45, 220, "V3V3", "HMI_SDA"), k.r("R101", "4k7", 45, 233, "V3V3", "HMI_SCL")
    s.box(135, 15, 265, 120, "PANEL CONNECTORS", "Same wire order as the P03 harness (hardware/harness.csv)")
    k.xh("J1", "Joystick XY", (160, 55), ["GND", "V3V3", "JOY_X", "JOY_Y", "SW_OR_INT"])
    k.xh("J2", "5-way", (225, 55), ["GND", "NAV_UP", "NAV_DOWN", "NAV_LEFT", "NAV_RIGHT", "NAV_OK"])
    k.xh("J3", "EC11", (290, 55), ["GND", "ENC_A", "ENC_B", "ENC_SW"])
    k.xh("J4", "L / R", (355, 55), ["GND", "CLICK_L", "CLICK_R"])
    k.xh("J5", "FN / ESC", (355, 85), ["GND", "KEY_FN", "KEY_ESC"])
    k.xh("J6", "Touchpad, fit J1 or J6", (290, 85), ["GND", "V3V3", "TP_RST", "HMI_SDA", "HMI_SCL", "SW_OR_INT"])
    k.r("R102", "1k", 165, 95, "JOY_X", "MOUSE_X"), k.r("R103", "1k", 165, 115, "JOY_Y", "MOUSE_Y")
    k.c("C52", "100n", 205, 97, "MOUSE_X"), k.c("C53", "100n", 225, 97, "MOUSE_Y")
    k.r("R104", "10k", 240, 120, "V3V3", "ENC_A"), k.r("R105", "10k", 300, 120, "V3V3", "ENC_B")
    k.r("R106", "10k", 360, 120, "V3V3", "SW_OR_INT")
    s.box(135, 145, 265, 55, "AUDIO", "I2S shared by the microphone and the amplifier, which also gives the continuity tone")
    k.xh("J143", "INMP441 (U43)", (175, 180), ["GND", "V3V3", "BCLK", "WS", "MIC_DATA", "GND"])
    k.xh("J144", "MAX98357A (U44)", (255, 180), ["GND", "+5V", "BCLK", "WS", "AMP_DATA"])
    k.c("C54", "22u", 320, 178, "+5V"), k.c("C55", "100n", 345, 178, "+5V")
    s.box(135, 208, 265, 72, "GPS, 125 KHZ TAGS AND INFRARED",
          "The buffers accept 5 V and stay high-impedance without supply. Infrared peak: (5 - 1.35) / 41 = 89 mA")
    k.xh("J115", "GPS MAX-M10S (U15)", (150, 235), ["GND", "+3V3", "GPS_RAW"])
    k.xh("J147", "RDM6300 (U47)", (150, 258), ["GND", "+5V", "RDM_RAW"])
    for ref, y, a, b in (("U49", 236, "GPS_RAW", "GPS_TX"), ("U48", 266, "RDM_RAW", "RFID_TX")):
        s.part("74xGxx:74LVC1G17", ref, "SN74LVC1G17DBVR", (215, y), {"2": a, "4": b, "VCC": "V3V3", "GND": "GND"},
               fp="Package_TO_SOT_SMD:SOT-23-5", mpn="SN74LVC1G17DBVR", maker="Texas Instruments",
               label_at=(6, -7, "left"))
    k.c("C56", "100n", 247, 235, "V3V3"), k.c("C57", "100n", 247, 262, "V3V3")
    k.xh("J145", "HX1838 (U45)", (293, 235), ["GND", "V3V3", "IR_RX"])
    s.part("Transistor_FET:AO3400A", "Q46", "AO3400A", (335, 255), {"G": "IR_G", "D": "IR_K", "S": "GND"},
           mpn="AO3400A", maker="Alpha & Omega")
    k.r("R107", "100R", 335, 228, "IR_PWM", "IR_G"), k.r("R108", "10k", 295, 265, "IR_G", "GND")
    for ref, x in (("R109", 362), ("R110", 385)):
        s.part("Device:R", ref, "82R 0.25W", (x, 258), {"1": "+5V", "2": "IR_A"},
               fp="Resistor_SMD:R_1206_3216Metric", mpn="RC1206FR-0782RL", maker="Yageo")
    s.part("Connector_Generic:Conn_01x02", "J146", "TSAL6200", (385, 230), {"1": "IR_A", "2": "IR_K"},
           fp="Connector_JST:JST_XH_B2B-XH-A_1x02_P2.50mm_Vertical", mpn="B2B-XH-A(LF)(SN)", maker="JST")


def field(p):
    s = p.sheet("field", "RS232, RS485 and CAN")
    k = Kit(s)

    def terminal(ref, name, at, nets):
        s.part(f"Connector_Generic:Conn_01x{len(nets):02d}", ref, name, at, {str(i + 1): n for i, n in enumerate(nets)},
               fp=f"TerminalBlock_Phoenix:TerminalBlock_Phoenix_MPT-0,5-{len(nets)}-2.54_1x{len(nets):02d}_P2.54mm_Horizontal",
               mpn={3: "1725669"}[len(nets)], maker="Phoenix Contact")

    def end(ref, jp, x, y, a, b, mid):
        s.part("Device:R", ref, "120R 0.25W", (x, y), {"1": a, "2": mid}, 90, fp="Resistor_SMD:R_1206_3216Metric",
               mpn="RC1206FR-07120RL", maker="Yageo")
        s.part("Jumper:Jumper_2_Open", jp, "TERM", (x + 45, y), {"1": mid, "2": b},
               fp="Connector_PinHeader_2.54mm:PinHeader_1x02_P2.54mm_Vertical", mpn="PZ254V-11-02P", maker="XFCN",
               note="Fit the jumper only at the end of a cable")

    s.box(15, 15, 385, 85, "RS232", "3.3 V transceiver, second channel unused")
    s.part("Interface_UART:MAX3232", "U41", "MAX3232ECPWR", (90, 62), {
        "C1+": "C232_1P", "C1-": "C232_1N", "C2+": "C232_2P", "C2-": "C232_2N", "VS+": "V232P", "VS-": "V232N",
        "T1IN": "TX232", "R1OUT": "RX232", "T1OUT": "RS232_TX", "R1IN": "RS232_RX", "T2IN": "GND", "T2OUT": NC,
        "R2IN": NC, "R2OUT": NC, "VCC": "V3V3", "GND": "GND"}, fp="Package_SO:TSSOP-16_4.4x5mm_P0.65mm",
        mpn="MAX3232ECPWR", maker="Texas Instruments", note="E version, with 15 kV ESD protection on the line pins")
    k.c("C60", "100n", 170, 55, "C232_1P", "C232_1N"), k.c("C61", "100n", 200, 55, "C232_2P", "C232_2N")
    k.c("C62", "100n", 230, 55, "V232P"), k.c("C63", "100n", 260, 55, "GND", "V232N"), k.c("C64", "100n", 290, 55, "V3V3")
    terminal("J141", "RS232", (350, 55), ["GND", "RS232_TX", "RS232_RX"])

    s.box(15, 108, 385, 80, "RS485", "DE and RE joined, low at rest, so the port only listens until the firmware sends")
    s.part("Interface_UART:MAX3485", "U42", "MAX3485ESA+", (80, 148),
           {"RO": "RX485", "~{RE}": "DIR485", "DE": "DIR485", "DI": "TX485", "VCC": "V3V3", "GND": "GND",
            "A": "RS485_A", "B": "RS485_B"}, fp="Package_SO:SOIC-8_3.9x4.9mm_P1.27mm", mpn="MAX3485ESA+",
           maker="Analog Devices")
    k.c("C65", "100n", 35, 145, "V3V3")
    k.r("R120", "10k", 160, 130, "V3V3", "RX485"), k.r("R121", "10k", 160, 145, "DIR485", "GND")
    s.part("Diode:SM712_SOT23", "D42", "SM712", (225, 145), {"A1": "RS485_A", "A2": "RS485_B", "common": "GND"},
           mpn="SM712-02HTG", maker="Littelfuse")
    end("R122", "JP42", 170, 170, "RS485_A", "RS485_B", "TERM485")
    terminal("J142", "RS485", (350, 145), ["GND", "RS485_A", "RS485_B"])

    s.box(15, 196, 385, 80, "CAN", "Rs high at rest: the transceiver's listen-only mode, set in hardware. Low allows transmission")
    s.part("Interface_CAN_LIN:SN65HVD230", "U40", "SN65HVD230QDR", (80, 236),
           {"D": "CAN_TX", "R": "CAN_RX", "Vref": NC, "Rs": "CAN_RS", "VCC": "+3V3", "GND": "GND", "CANH": "CAN_H",
            "CANL": "CAN_L"}, mpn="SN65HVD230QDR", maker="Texas Instruments")
    k.c("C66", "100n", 35, 235, "+3V3")
    k.r("R123", "10k", 160, 225, "+3V3", "CAN_TX")
    s.part("Power_Protection:NUP2105L", "D40", "NUP2105L", (225, 232), {"1": "CAN_H", "2": "CAN_L", "3": "GND"},
           mpn="NUP2105LT1G", maker="onsemi")
    end("R124", "JP40", 170, 260, "CAN_H", "CAN_L", "TERMCAN")
    terminal("J140", "CAN", (350, 235), ["GND", "CAN_H", "CAN_L"])


def usb(p):
    s = p.sheet("usb", "Power for the USB hub and the screen")
    k = Kit(s)
    s.box(15, 15, 385, 95, "USB HUB (U11)", "The hub takes its 5 V here. The VBUS wire of its upstream cable must be cut (HW-02)")
    s.box(15, 120, 385, 95, "SCREEN (U12)", "Switched, so the backlight can be turned off (HW-23)")
    for y, ref, en, net, jack, name, c in ((60, "U51", "HUB_EN", "+5V_HUB", "J111", "USB hub", 70),
                                           (165, "U52", "LCD_EN", "+5V_LCD", "J112", "7 in screen", 75)):
        s.part("Power_Management:TPS2069CDBV", ref, "TPS2069CDBVR", (110, y),
               {"IN": "+5V", "EN": en, "GND": "GND", "OUT": net, "~{FLT}": "SW_FLT_N"}, mpn="TPS2069CDBVR",
               maker="Texas Instruments", note="1.5 A continuous, short circuit protected")
        k.c(f"C{c}", "10u", 45, y, "+5V"), k.c(f"C{c + 1}", "100n", 65, y, "+5V")
        k.c(f"C{c + 2}", "22u", 180, y, net), k.c(f"C{c + 3}", "22u", 205, y, net)
        s.part("Connector_Generic:Conn_01x02", jack, name, (270, y), {"1": net, "2": "GND"},
               fp="Connector_JST:JST_VH_B2P-VH_1x02_P3.96mm_Vertical", mpn="B2P-VH(LF)(SN)", maker="JST")
    s.box(15, 225, 385, 50, "MOUNTING")
    for i in range(4):
        s.part("Mechanical:MountingHole_Pad", f"H{i + 1}", "M3", (40 + i * 30, 255), {"1": "GND"}, bom=False,
               fp="MountingHole:MountingHole_3.2mm_M3_Pad_Via")


def lights(p):
    s = p.sheet("lights", "Running lights round the edge")
    k = Kit(s)
    s.box(15, 15, 385, 95, "SUPPLY", "Off at rest. The switch limits the strip to 0.5 A, the panel's firmware keeps it below 0.4 A")
    s.part("Power_Management:TPS2051CDBV", "U54", "TPS2051CDBVR", (110, 60),
           {"IN": "+5V", "EN": "LED_EN", "GND": "GND", "OUT": "+5V_LED", "~{FLT}": NC},
           mpn="TPS2051CDBVR", maker="Texas Instruments", note="LED_EN comes from the panel's expander U25")
    k.c("C80", "100n", 50, 60, "+5V"), k.r("R125", "10k", 75, 85, "LED_EN", "GND")
    k.c("C81", "22u", 180, 60, "+5V_LED"), k.c("C82", "22u", 205, 60, "+5V_LED")
    s.box(15, 120, 385, 95, "DATA", "WS2812B wants 3.5 V for a high level at 5 V. The AHCT gate takes 2 V and gives 5 V")
    s.part("Connector_Generic:Conn_01x02", "J154", "LED DATA", (50, 165), {"1": "LED_IN", "2": "GND"},
           fp="Connector_PinHeader_2.54mm:PinHeader_1x02_P2.54mm_Vertical", mpn="PZ254V-11-02P", maker="XFCN",
           note="A wire from the solder point GP17 on the back of the RP2040-Zero: every pin at its edge is taken")
    k.r("R126", "100k", 85, 185, "LED_IN", "GND")
    s.part("74xGxx:74AHCT1G125", "U55", "SN74AHCT1G125DBVR", (140, 165),
           {"1": "GND", "2": "LED_IN", "3": "GND", "4": "LED_Y", "5": "+5V_LED"},
           fp="Package_TO_SOT_SMD:SOT-23-5", mpn="SN74AHCT1G125DBVR", maker="Texas Instruments",
           note="Its input may be driven while it has no supply", label_at=(8, -9, "left"))
    k.c("C83", "100n", 185, 180, "+5V_LED"), k.r("R127", "100R", 215, 165, "LED_Y", "LED_DATA")
    k.xh("J155", "WS2812B strip, 48 lights", (290, 165), ["GND", "LED_DATA", "+5V_LED"])


def write_tables(p):
    rows = []
    for net, pins in p.netlist.items():
        if net.startswith("NC:"):
            continue
        for ref, num in pins:
            rows.append((ref, num, net))
    names = {(ref, n): name for ref, lib in (("U20", "RF_Module:ESP32-WROOM-32UE"), ("U14", "mvdeck:RP2040-Zero"),
             ("U25", "Interface_Expansion:MCP23017_SO"), ("U26", "Interface_Expansion:MCP23017_SO"))
             for n, name, *_ in p.lib.pins(lib, 1)}
    with (OUT / "pinmap.csv").open("w", newline="", encoding="utf-8") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["ref", "pin", "name", "net", "connects_to"])
        for ref, num, net in sorted(rows, key=lambda r: (r[0], int(r[1]))):
            if ref in ("U20", "U14", "U25", "U26"):
                peers = sorted(f"{a}.{b}" for a, b in p.netlist[net] if a != ref) if net not in p.power | {"GND"} else []
                w.writerow([ref, num, names[ref, num], net, " ".join(peers)])


if __name__ == "__main__":
    write_library(LIB, library())
    write_zero(LIB.with_name("mvdeck.pretty"))
    project = build()
    project.write(OUT)
    write_tables(project)
    print(f"{len(project.refs)} parts, {sum(not n.startswith('NC:') for n in project.netlist)} nets")
