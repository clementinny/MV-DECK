"""MVZ-PWR, revision A2: battery, USB-C charging and the 5 V rails."""
from pathlib import Path

from parts import SAMSUNG, Kit, library, write_library, write_rpa, write_ryq
from schematic import NC, Project

ROOT = Path(__file__).resolve().parents[2]
OUT, LIB = ROOT / "hardware" / "pwr", ROOT / "hardware" / "lib" / "mvdeck.kicad_sym"
NOTES = ("Not ready for manufacture: independent review and bench checks are pending",
         "The battery's cell, protection board and connector are not identified yet")
TI = "Texas Instruments"
C0603, C1210 = "Capacitor_SMD:C_0603_1608Metric", "Capacitor_SMD:C_1210_3225Metric"
R2512 = "Resistor_SMD:R_2512_6332Metric"
VH2 = "Connector_JST:JST_VH_B2P-VH_1x02_P3.96mm_Vertical"


def build():
    p = Project("mvz-pwr", "MVZ-PWR", "A2", "2026-12-24", {"+3V3", "SYS", "VSW", "+5V_NP", "+5V_MAIN", "VAON", "VBAT", "REGN"}, [LIB], NOTES)
    charger(p), battery(p), rails(p)
    return p


def cap(s, ref, value, mpn, x, y, a, b="GND", fp=C0603, note="", rot=0):
    s.part("Device:C", ref, value, (x, y), {"1": a, "2": b}, rot, fp=fp, mpn=mpn, maker=SAMSUNG, note=note)


def charger(p):
    s = p.sheet("charger", "USB-C input and charger")
    k = Kit(s)
    s.box(15, 15, 385, 120, "USB-C INPUT", "U1 asks for up to 15 V at 3 A and works without firmware. An ordinary 5 V charger also works, with less power")
    s.part("Connector:USB_C_Receptacle_USB2.0_16P", "J1", "USB-C CHARGE", (45, 70), {
        "VBUS": "USB_VBUS", "GND": "GND", "SHIELD": "GND", "CC1": "CC1", "CC2": "CC2", "D+": "USB_DP", "D-": "USB_DM",
        "SBU1": NC, "SBU2": NC}, fp="mvdeck:USB_C_HRO_TYPE-C-31-M-12_Edge", mpn="TYPE-C-31-M-12", maker="HRO")
    s.part("Device:D_Zener", "D1", "SMBJ18A", (95, 95), {"1": "USB_VBUS", "2": "GND"}, 270, fp="Diode_SMD:D_SMB", mpn="SMBJ18A", maker="Littelfuse")
    k.c("C1", "10u", 120, 95, "USB_VBUS"), k.c("C2", "100n", 145, 95, "USB_VBUS")
    s.part("Interface_USB:TPS25730D", "U1", "TPS25730DREFR", (215, 65), {
        "VBUS_IN": "USB_VBUS", "VBUS": "USB_VBUS", "CC1": "CC1", "CC2": "CC2", "DRAIN": "PD_DRAIN", "VIN_3V3": "GND",
        "LDO_3V3": "PD_3V3", "LDO_1V5": "PD_1V5", "ADCIN1": "GND", "ADCIN2": "PD_1V5", "ADCIN3": "GND", "ADCIN4": "PD_1V5",
        "GND": "GND", "PPHV": "VIN", "CAP_MIS": NC, "~{SINK_EN}": NC, "PLUG_EVENT": NC, "DBG_ACC": NC, "PLUG_FLIP": NC,
        "~{FAULT_IN}": "PD_3V3", "I2Ct_SCL": "PD_SCL", "I2Ct_SDA": "PD_SDA", "RESERVED": "GND"}, mpn="TPS25730DREFR", maker=TI,
        note="Straps: 5 V minimum, 15 V maximum, 0.5 A needed, 3 A at most")
    cap(s, "C3", "330p 50V C0G", "CL10C331JB8NNNC", 290, 50, "CC1"), cap(s, "C4", "330p 50V C0G", "CL10C331JB8NNNC", 315, 50, "CC2")
    k.r("R8", "10k", 290, 115, "PD_3V3", "PD_SCL"), k.r("R9", "10k", 340, 115, "PD_3V3", "PD_SDA")
    k.c("C5", "10u", 290, 90, "PD_3V3"), k.c("C6", "10u", 315, 90, "PD_1V5")
    k.c("C7", "10u", 345, 90, "VIN"), k.c("C8", "10u", 370, 90, "VIN"), k.c("C9", "100n", 345, 50, "VIN")
    for i in range(2):  # the PD controller wants 47 to 100 uF at its output
        cap(s, f"C{43 + i}", "22u 25V X7R", "CL32B226KAJNNNE", 364 + i * 20, 50, "VIN", fp=C1210)

    s.box(15, 143, 385, 132, "CHARGER, BQ25798 AT 0x6B",
          "Starts by itself: two cells, 8.4 V, 1 A = 0.28 C. No charging without the battery's temperature sensor")
    s.part("Battery_Management:BQ25798", "U2", "BQ25798RQMR", (150, 205), {
        "VBUS": "VIN", "VAC1": "VIN", "VAC2": "VIN", "ACDRV1": "GND", "ACDRV2": "GND", "D+": "USB_DP", "D-": "USB_DM",
        "SCL": "SC1", "SDA": "SD1", "~{INT}": "BOARD_INT_N", "~{CE}": "CHG_OFF", "~{QON}": NC, "ILIM_HIZ": "ILIM", "PROG": "PROG",
        "TS": "TS", "GND": "GND", "PMID": "PMID", "BTST1": "BT1", "SW1": "SW1", "SW2": "SW2", "BTST2": "BT2", "STAT": "STAT",
        "REGN": "REGN", "SYS": "SYS", "BAT": "VBAT", "SDRV": "SDRV", "BATP": "BATP"}, mpn="BQ25798RQMR", maker=TI)
    s.part("Device:L", "L1", "1.0u", (215, 170), {"1": "SW1", "2": "SW2"}, 90, fp="Inductor_SMD:L_Sunlord_MWSA0603S",
           mpn="FXL0630-1R0-M", maker="cjiang", note="For 1.5 MHz, as set by R3")
    cap(s, "C10", "47n 50V X7R", "CL10B473KB8NNNC", 215, 190, "BT1", "SW1", rot=90), cap(s, "C11", "47n 50V X7R", "CL10B473KB8NNNC", 215, 207, "BT2", "SW2", rot=90)
    for i in range(3):
        k.c(f"C{12 + i}", "10u", 260 + i * 18, 170, "PMID")
    k.c("C15", "100n", 314, 170, "PMID")
    for i in range(5):
        k.c(f"C{16 + i}", "10u", 260 + i * 18, 205, "SYS")
    k.c("C21", "100n", 350, 205, "SYS"), k.c("C22", "10u", 340, 170, "VBAT"), k.c("C23", "10u", 360, 170, "VBAT")
    cap(s, "C24", "4.7u 16V X5R", "CL10A475KO8NNNC", 380, 170, "REGN"), cap(s, "C25", "1n 50V C0G", "CL10C102JB8NNNC", 380, 205, "SDRV")
    k.r("R1", "127k", 40, 170, "REGN", "ILIM"), k.r("R2", "100k", 40, 187, "ILIM", "GND", note="1.5 A from USB at most")
    k.r("R3", "6k04", 40, 204, "PROG", "GND", note="Two cells, 1.5 MHz")
    k.r("R4", "5k23", 40, 221, "REGN", "TS"), k.r("R5", "30k1", 40, 238, "TS", "GND"), k.r("R6", "100R", 40, 255, "VBAT", "BATP")
    k.r("R7", "2k2", 260, 245, "REGN", "LED_A")
    s.part("Device:LED", "D2", "CHARGING", (310, 245), {"1": "STAT", "2": "LED_A"}, 180, fp="LED_SMD:LED_0603_1608Metric",
           mpn="LTST-C191KGKT", maker="Lite-On")
    k.xh("J2", "NTC 10k", (365, 245), ["TS", "GND"], note="103AT-2 on the cells")
    s.flag("GND", (110, 262)), s.flag("USB_VBUS", (70, 118)), s.flag("VIN", (380, 118))


def battery(p):
    s = p.sheet("battery", "Battery, meter and main switch")
    k = Kit(s)
    s.box(15, 15, 385, 100, "BATTERY", "2S2P, 6 to 8.4 V, 3600 mAh. The pack keeps its own protection board")
    s.part("Connector_Generic:Conn_01x02", "J3", "BATTERY", (45, 60), {"1": "VPACK", "2": "GND"}, fp=VH2, mpn="B2P-VH(LF)(SN)", maker="JST",
           note="The pack's own plug is unknown. Make an adapter cable")
    s.part("Device:Fuse", "F1", "5A slow", (85, 45), {"1": "VPACK", "2": "VPACK_F"}, 90, fp="Fuse:Fuse_Littelfuse-NANO2-451_453",
           mpn="0452005.MRL", maker="Littelfuse")
    s.part("mvdeck:CSD25402Q3A", "Q1", "CSD25402Q3A", (130, 60), {"D": "VPACK_F", "S": "VPROT", "G": "G_REV"}, mpn="CSD25402Q3A", maker=TI,
           note="Blocks a reversed battery, conducts both ways otherwise")
    k.r("R10", "100k", 130, 85, "G_REV", "GND")
    s.part("Device:D_Zener", "D3", "SMBJ10A", (180, 75), {"1": "VPROT", "2": "GND"}, 270, fp="Diode_SMD:D_SMB", mpn="SMBJ10A", maker="Littelfuse")
    s.part("Device:R", "R11", "10m 1W 1%", (220, 45), {"1": "VPROT", "2": "VBAT"}, 90, fp=R2512, mpn="WSL2512R0100FEA", maker="Vishay",
           note="Current out of the battery is positive")
    k.r("R12", "10R", 220, 70, "VPROT", "INP"), k.r("R13", "10R", 220, 87, "VBAT", "INN"), k.c("C30", "100n", 255, 80, "INP", "INN")
    s.part("Sensor_Energy:INA226", "U3", "INA226AIDGSR", (310, 65), {
        "Vbus": "VBAT", "Vin+": "INP", "Vin-": "INN", "VS": "+3V3", "GND": "GND", "A1": "GND", "A0": "GND", "SDA": "SD1", "SCL": "SC1",
        "~{Alert}": "BOARD_INT_N"}, mpn="INA226AIDGSR", maker=TI, note="0x40 on channel 1. Replaces U32 of P03")
    k.c("C31", "100n", 370, 65, "+3V3")

    s.box(15, 123, 150, 152, "SECOND CELL MONITOR, OPTIONAL", "Fit only if the pack brings out its middle tap. Stops charging above 4.30 V per cell")
    kw = {"dnp": True}
    s.part("mvdeck:BQ29209", "U4", "BQ29209DRBR", (80, 165), {
        "VC2": "MON2", "VC1": "MON1", "VC1_CB": "MONCB", "CD": "MONCD", "~{CB_EN}": "GND", "VDD": "MONV", "OUT": "CELL_OV", "GND": "GND",
        "PAD": "GND"}, mpn="BQ29209DRBR", maker=TI, **kw)
    k.r("R14", "160R", 45, 200, "VBAT", "MON2", **kw), k.r("R15", "261R", 45, 215, "TAP", "MON1", **kw)
    k.r("R16", "100R", 45, 230, "TAP", "MONCB", **kw), k.r("R17", "100R", 45, 245, "VBAT", "MONV", **kw)
    for ref, x, y, a, b in (("C32", 90, 205, "MON2", "MON1"), ("C33", 112, 205, "MON1", "GND"), ("C34", 134, 205, "MONV", "GND")):
        s.part("Device:C", ref, "100n 50V X7R", (x, y), {"1": a, "2": b}, fp=C0603, mpn="CC0603KRX7R9BB104", maker="Yageo", **kw)
    s.part("Device:C", "C35", "330n 25V X7R", (72, 215), {"1": "MONCD", "2": "GND"}, fp=C0603, mpn="CL10B334KA8NNNC", maker=SAMSUNG, **kw)
    s.flag("MONV", (25, 160))
    k.r("R18", "33k", 125, 232, "CELL_OV", "CHG_OFF", **kw)
    k.r("R19", "47k", 125, 249, "CHG_OFF", "GND", note="Charging allowed when U4 is not fitted")
    s.part(
        "Connector_Generic:Conn_01x02", "J4", "MIDDLE TAP", (140, 165), {"1": "TAP", "2": "GND"},
        fp="Connector_JST:JST_XH_B2B-XH-A_1x02_P2.50mm_Vertical", mpn="B2B-XH-A(LF)(SN)", maker="JST", dnp=True)

    s.box(173, 123, 227, 152, "MAIN SWITCH", "U5 limits all loads together to 2.4 A, 0.67 C, and disconnects below 6.2 V. R24 = 5k1 gives 3.5 A, only after the battery has been tested")
    s.part("mvdeck:TPS16630", "U5", "TPS16630PWPR", (235, 175), {
        "IN": "SYS", "P_IN": "SYS", "UVLO": "UV", "OVP": "OV", "~{SHDN}": "RUN", "MODE": "GND", "dVdT": "DVDT", "GND": "GND", "PAD": "GND",
        "OUT": "VSW", "~{FLT}": "BOARD_INT_N", "PGOOD": NC, "IMON": NC, "ILIM": "ILIMF", "NC": NC}, mpn="TPS16630PWPR", maker=TI,
        note="MODE to GND: tries again after a fault")
    k.r("R20", "45k3", 200, 225, "SYS", "UV"), k.r("R21", "10k", 200, 240, "UV", "GND")
    k.r("R22", "73k2", 240, 225, "SYS", "OV"), k.r("R23", "10k", 240, 240, "OV", "GND"), k.r("R24", "7k5", 200, 258, "ILIMF", "GND")
    cap(s, "C36", "22n 50V X7R", "CL10B223KB8NNNC", 240, 260, "DVDT"), k.c("C37", "1u", 283, 190, "SYS")
    s.part("74xGxx:74LVC2G74", "U6", "SN74LVC2G74DCUR", (335, 165), {
        "~{PRE}": "ON_N", "D": "GND", "C": "GND", "~{CLR}": "OFF_N", "VCC": "VAON", "GND": "GND", "Q": "RUN", "~{Q}": NC},
        fp="Package_SO:VSSOP-8_2.3x2mm_P0.5mm", mpn="SN74LVC2G74DCUR", maker=TI, note="Starts off: C39 holds CLR low when power arrives")
    k.r("R25", "10k", 300, 215, "VAON", "ON_N"), k.c("C38", "100n", 300, 235, "ON_N"), k.r("R26", "100k", 300, 258, "VAON", "OFF_N")
    k.c("C39", "1u", 325, 235, "OFF_N"), k.c("C40", "100n", 383, 165, "VAON")
    s.part("Transistor_FET:2N7002", "Q2", "2N7002", (350, 215), {"G": "PWR_OFF", "D": "OFF_N", "S": "GND"}, mpn="2N7002-7-F", maker="Diodes Incorporated")
    k.r("R27", "100k", 350, 240, "PWR_OFF", "GND")
    k.xh("J5", "POWER BUTTONS", (380, 215), ["ON_N", "GND", "OFF_N"], note="On to GND, and a recessed force-off to GND")
    s.part("mvdeck:TPS70933", "U7", "TPS70933DBVR", (356, 262), {"IN": "SYS", "EN": NC, "GND": "GND", "OUT": "VAON", "NC": NC},
           mpn="TPS70933DBVR", maker=TI, note="EN stays open, which means on: it takes 7 V at most, and SYS reaches 9 V")
    k.c("C42", "1u", 327, 261, "SYS"), cap(s, "C41", "4.7u 16V X5R", "CL10A475KO8NNNC", 385, 261, "VAON")


def rails(p):
    s = p.sheet("rails", "5 V rails and connectors")
    k = Kit(s)
    for n, (y, net, title, sub) in enumerate((
            (15, "+5V_NP", "5 V FOR THE NANOPI", "5.1 V, 4 A for the board on its USB-C input"),
            (105, "+5V_MAIN", "5 V FOR MVZ-MAIN", "5.1 V, 6 A at most. All loads together stay within U5's limit"))):
        s.box(15, y, 385, 85, title, sub)
        b, c, r = 50 + n * 10, 50 + n * 10, 30 + n * 5
        fb, sw, bt, ff = (f"{a}{n + 1}" for a in ("FB", "SWN", "BST", "FFW"))
        s.part("mvdeck:TPS56637", f"U{8 + n}", "TPS56637RPAR", (125, y + 38), {
            "VIN": "VSW", "EN": NC, "MODE": "GND", "PG": NC, "NC": NC, "AGND": "GND", "BOOT": bt, "SW": sw, "FB": fb, "PGND": "GND"},
            mpn="TPS56637RPAR", maker=TI, note="EN open: on whenever U5 is on")
        for i in range(2):
            cap(s, f"C{b + i}", "22u 25V X7R", "CL32B226KAJNNNE", 35 + i * 22, y + 40, "VSW", fp=C1210)
        k.c(f"C{b + 2}", "100n", 79, y + 40, "VSW")
        k.c(f"C{b + 3}", "100n", 175, y + 30, bt, sw, rot=90)
        s.part("Device:L", f"L{2 + n}", "3.3u", (215, y + 30), {"1": sw, "2": net}, 90, fp="Inductor_SMD:L_Sunlord_MWSA0603S",
               mpn="FXL0630-3R3-M", maker="cjiang")
        for i in range(3):
            cap(s, f"C{b + 4 + i}", "22u 25V X7R", "CL32B226KAJNNNE", 250 + i * 22, y + 40, net, fp=C1210)
        k.r(f"R{r}", "75k", 175, y + 50, net, fb), k.r(f"R{r + 1}", "10k", 175, y + 67, fb, "GND"), k.r(f"R{r + 2}", "20k", 215, y + 50, net, ff)
        cap(s, f"C{b + 7}", "150p 50V C0G", "CL10C151JB8NNNC", 225, y + 67, ff, fb, rot=90)
        k.r(f"R{r + 3}", "2k2", 325, y + 60, net, f"LED{n + 1}")
        s.part("Device:LED", f"D{4 + n}", "5V", (365, y + 60), {"1": "GND", "2": f"LED{n + 1}"}, 180, fp="LED_SMD:LED_0603_1608Metric",
               mpn="LTST-C191KGKT", maker="Lite-On")
    s.part("Connector_Generic:Conn_01x02", "J6", "NANOPI 5V", (355, 45), {"1": "+5V_NP", "2": "GND"}, fp=VH2, mpn="B2P-VH(LF)(SN)", maker="JST",
           note="Cable to a USB-C plug, wires of at least 0.75 mm2")
    s.part("Connector_Generic:Conn_01x04", "J7", "MVZ-MAIN 5V", (355, 135), {"1": "+5V_MAIN", "2": "+5V_MAIN", "3": "GND", "4": "GND"},
           fp="Connector_JST:JST_VH_B4P-VH_1x04_P3.96mm_Vertical", mpn="B4P-VH(LF)(SN)", maker="JST", note="Same order as J10 on the main board")
    s.box(15, 195, 385, 80, "TO THE OTHER BOARDS")
    s.part("Connector_Generic:Conn_01x02", "J8", "MVZ-PSU", (60, 235), {"1": "VSW", "2": "GND"}, fp=VH2, mpn="B2P-VH(LF)(SN)", maker="JST",
           note="Battery voltage, inside U5's limit")
    k.xh("J9", "MVZ-MAIN", (150, 235), ["GND", "+3V3", "SD1", "SC1", "BOARD_INT_N", "PWR_OFF"], note="Same order as J152 on the main board")
    s.flag("+3V3", (190, 235)), s.flag("+5V_NP", (340, 80)), s.flag("+5V_MAIN", (340, 172)), k.tp("TP1", "VSW", (220, 240)), k.tp("TP2", "VAON", (235, 240)), k.tp("TP3", "GND", (250, 240))
    for i in range(4):
        s.part("Mechanical:MountingHole_Pad", f"H{i + 1}", "M3", (290 + i * 22, 240), {"1": "GND"}, bom=False,
               fp="MountingHole:MountingHole_3.2mm_M3_Pad")


if __name__ == "__main__":
    write_library(LIB, library())
    write_ryq(LIB.with_name("mvdeck.pretty")), write_rpa(LIB.with_name("mvdeck.pretty"))
    project = build()
    project.write(OUT)
    print(f"{len(project.refs)} parts, {sum(not n.startswith('NC:') for n in project.netlist)} nets")
