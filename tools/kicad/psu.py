"""MVZ-PSU, revision A3: 1 to 12 V, 1 A supply with an independent cut-off."""
from pathlib import Path

from parts import Kit, library, write_library, write_ryq
from schematic import NC, Project

ROOT = Path(__file__).resolve().parents[2]
OUT, LIB = ROOT / "hardware" / "psu", ROOT / "hardware" / "lib" / "mvdeck.kicad_sym"
NOTES = ("Not ready for manufacture: independent review and bench checks are pending",
         "1-12 V and 1 A are design targets. Not isolated: the output shares the deck's ground")
TI = "Texas Instruments"
R1206, R2512 = "Resistor_SMD:R_1206_3216Metric", "Resistor_SMD:R_2512_6332Metric"


def build():
    p = Project("mvz-psu", "MVZ-PSU", "A3", "2026-12-22", {"+3V3", "VBAT_F"}, [LIB], NOTES)
    converter(p), cutoff(p), logic(p)
    return p


def converter(p):
    s = p.sheet("converter", "Input and converter")
    k = Kit(s)
    s.box(15, 15, 385, 80, "BATTERY INPUT, 6 TO 8.4 V",
          "Largest input current: 12 W / 0.88 / 6 V = 2.3 A. A reversed input conducts through D1 and opens F1")
    s.part("Connector_Generic:Conn_01x02", "J1", "BATTERY IN", (45, 55), {"1": "VBAT", "2": "GND"},
           fp="Connector_JST:JST_VH_B2P-VH_1x02_P3.96mm_Vertical", mpn="B2P-VH(LF)(SN)", maker="JST")
    s.part("Device:Fuse", "F1", "4A slow", (90, 55), {"1": "VBAT", "2": "VBAT_F"}, 90,
           fp="Fuse:Fuse_Littelfuse-NANO2-451_453", mpn="0452004.MRL", maker="Littelfuse",
           note="Melting curve against the battery's short-circuit current still to check")
    s.part("Device:D_Zener", "D1", "SMBJ10A", (130, 60), {"1": "VBAT_F", "2": "GND"}, 270, fp="Diode_SMD:D_SMB", mpn="SMBJ10A",
           maker="Littelfuse", note="Clamps near 17 V, below the converter's 30 V")
    for i, x in enumerate((165, 190, 215)):
        s.part("Device:C", f"C{i + 1}", "22u 25V X7R", (x, 58), {"1": "VBAT_F", "2": "GND"},
               fp="Capacitor_SMD:C_1210_3225Metric", mpn="CL32B226KAJNNNE", maker="Samsung Electro-Mechanics")
    k.c("C4", "100n", 240, 58, "VBAT_F")
    s.flag("VBAT_F", (275, 50)), s.flag("GND", (300, 50)), s.flag("VBAT", (325, 50)), s.flag("AGND", (350, 50))

    s.box(15, 103, 385, 172, "BUCK-BOOST CONVERTER, I2C ADDRESS 0x75",
          "400 kHz. Undervoltage: on at 1.23 V x (1 + 100k / 25.5k) = 6.05 V, off 0.5 V lower. Current limit 50 mV / 50 mOhm = 1 A")
    s.part("mvdeck:TPS55289", "U1", "TPS55289RYQR", (120, 160), {
        "VIN": "VBAT_F", "EN/UVLO": "UVLO", "SCL": "SCL", "SDA": "SDA", "MODE": "AGND", "DITH/SYNC": "AGND", "FSW": "FSW",
        "EXTVCC": "VCC", "VCC": "VCC", "AGND": "AGND", "PGND": "GND", "BOOT1": "BOOT1", "SW1": "SW1", "SW2": "SW2",
        "BOOT2": "BOOT2", "VOUT": "VPOW", "ISP": "VPOW", "ISN": "VCONV", "FB/~{INT}": "BOARD_INT_N", "COMP": "COMP",
        "CDC": "CDC"}, fp="mvdeck:Texas_RYQ0021A", mpn="TPS55289RYQR", maker=TI,
        note="MODE low selects 0x75. AGND and GND meet only at NT1, beside C7")
    k.r("R1", "100k", 50, 220, "VBAT_F", "UVLO"), k.r("R2", "25k5", 50, 237, "UVLO", "AGND")
    k.r("R3", "49k9", 105, 220, "FSW", "AGND"), k.r("R4", "20k", 105, 237, "CDC", "AGND")
    k.r("R5", "24k9", 160, 220, "COMP", "COMP_Z")
    s.part("Device:C", "C5", "10n 50V X7R", (185, 240), {"1": "COMP_Z", "2": "AGND"}, fp="Capacitor_SMD:C_0603_1608Metric",
           mpn="CL10B103KB8NNNC", maker="Samsung Electro-Mechanics")
    s.part("Device:C", "C6", "100p 50V C0G", (145, 250), {"1": "COMP", "2": "AGND"}, fp="Capacitor_SMD:C_0603_1608Metric",
           mpn="CL10C101JB8NNNC", maker="Samsung Electro-Mechanics")
    k.c("C7", "10u", 60, 260, "VCC", note="More than 4.7 uF, close to pins 18 and 17")
    k.c("C8", "100n", 215, 145, "BOOT1", "SW1"), k.c("C9", "100n", 235, 145, "BOOT2", "SW2")
    s.part("Device:L", "L1", "4.7u 7A", (275, 145), {"1": "SW1", "2": "SW2"}, 90, fp="Inductor_SMD:L_Sunlord_MWSA0604S",
           mpn="MWSA0604S-4R7MT", maker="Sunlord", note="30 mOhm. Highest calculated peak 3.1 A")
    for i in range(4):
        s.part("Device:C", f"C{10 + i}", "22u 25V X7R", (215 + i * 25, 200), {"1": "VPOW", "2": "GND"},
               fp="Capacitor_SMD:C_1210_3225Metric", mpn="CL32B226KAJNNNE", maker="Samsung Electro-Mechanics")
    k.c("C14", "100n", 315, 200, "VPOW")
    s.part("Device:R", "R6", "50m 1W 1%", (290, 245), {"1": "VPOW", "2": "VCONV"}, 90, fp=R2512, mpn="WSL2512R0500FEA",
           maker="Vishay", note="Kelvin connection to pins 12 and 13")
    k.c("C15", "10u", 340, 245, "VCONV")
    s.part("Device:C", "C16", "TBD", (365, 200), {"1": "VPOW", "2": "VCONV"}, fp="Capacitor_SMD:C_0603_1608Metric", dnp=True,
           note="Current sense filter. TI shows it in the layout but gives no value: fit only after measuring")
    s.part("Device:NetTie_2", "NT1", "AGND", (60, 180), {"1": "AGND", "2": "GND"}, bom=False,
           fp="NetTie:NetTie-2_SMD_Pad0.5mm")


def cutoff(p):
    s = p.sheet("cutoff", "Disconnect, reverse current and measurement")
    k = Kit(s)
    s.box(15, 15, 385, 120, "TWO MOSFETS, BACK TO BACK",
          "Q1 is an ideal diode: it opens when current flows back. Q2 is the disconnect: off without a gate supply")
    q = "Transistor_FET:CSD17301Q5A"
    fet = dict(fp="Package_SON:VSON-8_3.3x3.3mm_P0.65mm_NexFET", mpn="CSD17578Q3A", maker=TI,
               note="30 V, 9.4 mOhm at 4.5 V. Body diodes face away from each other")
    s.part(q, "Q1", "CSD17578Q3A", (60, 60), {"G": "G_REV", "D": "VMID", "S": "VCONV"}, **fet)
    s.part(q, "Q2", "CSD17578Q3A", (60, 105), {"G": "G_DIS", "D": "VMID", "S": "VSW"}, **fet)
    s.part("Power_Management:LM5050-1", "U2", "LM5050MK-1/NOPB", (150, 65), {
        "IN": "VCONV", "OUT": "VMID", "GATE": "G_REV", "OFF": "TRIPPED", "GND": "GND", "VS": "VBAT_F"},
        fp="Package_TO_SOT_SMD:TSOT-23-6", mpn="LM5050MK-1/NOPB", maker=TI,
        note="VS from the battery, so it works from 1 V at IN. Gate drive at least 4 V")
    k.c("C20", "100n", 200, 65, "VBAT_F"), k.c("C21", "100n", 225, 65, "VMID")
    s.part("mvdeck:TPSI3050", "U3", "TPSI3050DWZR", (300, 65), {
        "VDDP": "+3V3", "EN": "ARMED", "PXFR": "PXFR", "VSSP": "GND", "VDRV": "GDRV", "VDDH": "VDDH", "VDDM": "VDDM",
        "VSSS": "VSW"}, mpn="TPSI3050DWZR", maker=TI, note="Makes 10 V for the gate relative to Q2's source, at any output voltage")
    k.r("R20", "7k32", 285, 105, "PXFR", "GND"), k.r("R21", "10R", 285, 120, "GDRV", "G_DIS")
    k.r("R22", "100k", 200, 105, "G_DIS", "VSW")
    s.part("Device:C", "C22", "220n 50V X7R", (345, 105), {"1": "VDDH", "2": "VDDM"}, fp="Capacitor_SMD:C_0603_1608Metric",
           mpn="CL10B224KB8NNNC", maker="Samsung Electro-Mechanics")
    s.part("Device:C", "C23", "220n 50V X7R", (375, 105), {"1": "VDDM", "2": "VSW"}, fp="Capacitor_SMD:C_0603_1608Metric",
           mpn="CL10B224KB8NNNC", maker="Samsung Electro-Mechanics")
    k.c("C24", "1u", 250, 65, "+3V3")

    s.box(15, 145, 385, 130, "OUTPUT METER AND TERMINAL, INA226 AT 0x41",
          "After the disconnect, so it reads what the load gets. 0.25 mA per step")
    s.part("Device:R", "R23", "10m 1W 1%", (55, 185), {"1": "VSW", "2": "VSH"}, 90, fp=R2512, mpn="WSL2512R0100FEA",
           maker="Vishay", note="Kelvin connection to R24 and R25")
    s.part("Device:Fuse", "F2", "5A fast", (110, 185), {"1": "VSH", "2": "VOUT"}, 90,
           fp="Fuse:Fuse_Littelfuse-NANO2-451_453", mpn="0451005.MRL", maker="Littelfuse",
           note="Backup only. The replaceable 1.6 A fuse sits in the output cable, on the right wall")
    k.r("R24", "10R", 55, 215, "VSW", "INP"), k.r("R25", "10R", 55, 232, "VSH", "INN"), k.c("C25", "100n", 95, 225, "INP", "INN")
    s.part("Sensor_Energy:INA226", "U4", "INA226AIDGSR", (160, 225), {
        "Vbus": "VSNS", "Vin+": "INP", "Vin-": "INN", "VS": "+3V3", "GND": "GND", "A1": "GND", "A0": "+3V3",
        "SDA": "SD1", "SCL": "SC1", "~{Alert}": "TRIP_N"}, mpn="INA226AIDGSR", maker=TI, note="A0 to VS gives 0x41. Its alert trips the latch when the output rises above the limit set by firmware")
    k.c("C26", "100n", 210, 225, "+3V3"), k.r("R28", "2k2", 210, 262, "VOUT", "VSNS", note="Limits the current into U4 with a reversed source. Reads 0.27 % low")
    s.part("Device:D_Zener", "D2", "SMBJ12A", (250, 190), {"1": "VSH", "2": "GND"}, 270, fp="Diode_SMD:D_SMB", mpn="SMBJ12A", maker="Littelfuse",
           note="Behind F2, so that a reversed or too high outside source opens the fuse")
    k.c("C27", "1u", 280, 188, "VOUT"), k.r("R26", "10k", 265, 225, "VOUT", "GND", note="Discharges an open output")
    s.part("Connector_Generic:Conn_01x02", "J2", "OUTPUT", (350, 190), {"1": "VOUT", "2": "GND"},
           fp="Connector_JST:JST_VH_B2P-VH_1x02_P3.96mm_Vertical", mpn="B2P-VH(LF)(SN)", maker="JST",
           note="To two 4 mm sockets on the enclosure")
    s.part("Device:LED", "D3", "OUTPUT LIVE", (350, 240), {"1": "GND", "2": "LED_A"}, 180, fp="LED_SMD:LED_0603_1608Metric",
           mpn="150060VS75000", maker="Würth Elektronik")
    k.r("R27", "1k", 350, 225, "ARMED", "LED_A")


def logic(p):
    s = p.sheet("logic", "Watchdog, over-voltage and latch")
    k = Kit(s)
    s.box(15, 15, 385, 85, "WATCHDOG",
          "5.6 nF: 488 ms nominal, 422 to 559 ms. A falling edge on WDI every 100 ms keeps the output allowed")
    s.part("mvdeck:TPS3851", "U5", "TPS3851H33EDRBR", (90, 60), {
        "VDD": "+3V3", "~{MR}": "+3V3", "SET1": "+3V3", "WDI": "WDI", "CWD": "CWD", "~{WDO}": "TRIP_N", "~{RESET}": "TRIP_N",
        "GND": "GND", "PAD": "GND"}, fp="Package_DFN_QFN:Texas_DRB0008A", mpn="TPS3851H33EDRBR", maker=TI,
        note="RESET is low from 0.8 V until 200 ms after 3.3 V is good, and below 3.07 V. This starts the latch tripped")
    s.part("Device:C", "C30", "5n6 50V C0G 5%", (175, 60), {"1": "CWD", "2": "GND"}, fp="Capacitor_SMD:C_0603_1608Metric",
           mpn="GRM1885C1H562JA01D", maker="Murata")
    k.c("C31", "100n", 205, 60, "+3V3"), k.r("R30", "10k", 260, 45, "+3V3", "TRIP_N"), k.r("R31", "100k", 260, 65, "WDI", "GND")

    s.box(15, 108, 385, 75, "OVER-VOLTAGE, INDEPENDENT OF THE CONVERTER",
          "Trips at 0.4 V x (1 + 309k / 10k) = 12.76 V, 12.61 to 12.91 V with the tolerances. Measures before the disconnect")
    s.part("mvdeck:TPS3700", "U6", "TPS3700DDCR", (90, 150), {
        "VDD": "+3V3", "INA+": "GND", "INB-": "OV_S", "OUTA": NC, "OUTB": "TRIP_N", "GND": "GND"}, mpn="TPS3700DDCR", maker=TI)
    for ref, val, code, y, a, b in (("R32", "309k 0.1%", "RT0603BRD07309KL", 140, "VCONV", "OV_S"),
                                    ("R33", "10k 0.1%", "RT0603BRD0710KL", 157, "OV_S", "GND")):
        s.part("Device:R", ref, val, (180, y), {"1": a, "2": b}, 90, fp="Resistor_SMD:R_0603_1608Metric", mpn=code, maker="Yageo")
    s.part("Device:C", "C32", "1n 50V C0G", (230, 150), {"1": "OV_S", "2": "GND"}, fp="Capacitor_SMD:C_0603_1608Metric",
           mpn="CL10C102JB8NNNC", maker="Samsung Electro-Mechanics", note="10 us filter")
    k.c("C33", "100n", 260, 150, "+3V3")

    s.box(15, 190, 260, 85, "LATCH", "A rising edge on LATCH_RST arms it, but only while TRIP_N is high: CLR wins over the clock")
    s.part("74xGxx:74LVC2G74", "U7", "SN74LVC2G74DCUR", (65, 235), {
        "~{PRE}": "+3V3", "D": "+3V3", "C": "LATCH_RST", "~{CLR}": "TRIP_N", "VCC": "+3V3", "GND": "GND", "Q": "ARMED",
        "~{Q}": "TRIPPED"}, fp="Package_SO:VSSOP-8_2.3x2mm_P0.5mm", mpn="SN74LVC2G74DCUR", maker=TI)
    k.c("C34", "100n", 110, 235, "+3V3"), k.r("R34", "100k", 140, 215, "LATCH_RST", "GND")
    k.r("R35", "100k", 140, 230, "ARMED", "GND"), k.r("R36", "1k", 140, 245, "TRIPPED", "LATCH_STAT")
    s.part("74xGxx:74LVC1G04", "U8", "SN74LVC1G04DBVR", (195, 235), {"2": "TRIP_N", "4": "CAUSE", "VCC": "+3V3", "GND": "GND"},
           fp="Package_TO_SOT_SMD:SOT-23-5", mpn="SN74LVC1G04DBVR", maker=TI, label_at=(6, -8, "left"))
    k.c("C35", "100n", 235, 232, "+3V3"), k.r("R37", "1k", 235, 258, "CAUSE", "LATCH_CAUSE")
    s.box(283, 190, 117, 85, "TO MVZ-MAIN, J150", "Same wire order as on the main board")
    k.xh("J3", "MVZ-MAIN", (340, 230), ["GND", "+3V3", "SDA", "SCL", "SD1", "SC1", "WDI", "LATCH_RST", "LATCH_STAT",
                                         "LATCH_CAUSE", "BOARD_INT_N", "GND"])
    s.flag("+3V3", (375, 215))
    for i in range(4):
        s.part("Mechanical:MountingHole_Pad", f"H{i + 1}", "M3", (300 + i * 22, 85), {"1": "GND"}, bom=False,
               fp="MountingHole:MountingHole_3.2mm_M3_Pad_Via")


if __name__ == "__main__":
    write_library(LIB, library())
    write_ryq(LIB.with_name("mvdeck.pretty"))
    project = build()
    project.write(OUT)
    print(f"{len(project.refs)} parts, {sum(not n.startswith('NC:') for n in project.netlist)} nets")
