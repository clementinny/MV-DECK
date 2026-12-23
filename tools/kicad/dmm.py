"""MVZ-DMM, revision A2: isolated low-voltage multimeter."""
from pathlib import Path

from parts import SAMSUNG, Kit, library, write_library
from schematic import NC, Project

ROOT = Path(__file__).resolve().parents[2]
OUT, LIB = ROOT / "hardware" / "dmm", ROOT / "hardware" / "lib" / "mvdeck.kicad_sym"
NOTES = ("Not ready for manufacture: independent review and bench checks are pending",
         "LOW VOLTAGE ONLY: +-12 V DC, 6 V AC, 500 mA. Never connect to the mains")
TI = "Texas Instruments"
R0603, R1206 = "Resistor_SMD:R_0603_1608Metric", "Resistor_SMD:R_1206_3216Metric"
C0603 = "Capacitor_SMD:C_0603_1608Metric"


def build():
    p = Project("mvz-dmm", "MVZ-DMM", "A2", "2026-12-22", {"+5V", "+3V3", "GNDA", "VISO", "AVDD"}, [LIB], NOTES)
    isolation(p), inputs(p), measure(p)
    return p


def isolation(p):
    s = p.sheet("isolation", "Isolation and supplies")
    k = Kit(s)
    s.box(15, 15, 385, 125, "ISOLATION BARRIER",
          "Everything right of U1 and U2 floats with the COM terminal. Isolation is for measuring, not for safety at mains voltage")
    k.xh("J1", "MVZ-MAIN", (45, 65), ["GND", "+5V", "+3V3", "SDA", "SCL", "GND"], note="Same wire order as J151 on the main board")
    s.part("mvdeck:UCC12040", "U1", "UCC12040DVER", (190, 55), {
        "VINP": "+5V", "EN": "+5V", "SYNC": "GND", "SYNC_OK": NC, "GNDP": "GND", "VISO": "VISO", "SEL": "VISO",
        "GNDS": "GNDA", "NC/GNDP": "GND", "NC/GNDS": "GNDA"}, mpn="UCC12040DVER", maker=TI, note="SEL to VISO gives 5.0 V, up to 0.5 W")
    k.c("C1", "10u", 95, 50, "+5V"), k.c("C2", "100n", 120, 50, "+5V")
    k.c("C3", "10u", 270, 50, "VISO", "GNDA"), k.c("C4", "100n", 295, 50, "VISO", "GNDA")
    s.part("mvdeck:ISO1640DW", "U2", "ISO1640DWR", (190, 105), {
        "VCC1": "AVDD", "SDA1": "SDA_I", "SCL1": "SCL_I", "GND1": "GNDA", "VCC2": "+3V3", "SDA2": "SDA", "SCL2": "SCL",
        "GND2": "GND", "NC": NC}, mpn="ISO1640DWR", maker=TI,
        note="Side 1 faces the isolated circuit: it holds a low level at up to 0.71 V, below the 0.99 V that its parts need")
    k.c("C5", "100n", 120, 100, "+3V3"), k.c("C6", "100n", 270, 100, "AVDD", "GNDA")
    k.r("R1", "3k3", 310, 95, "AVDD", "SDA_I"), k.r("R2", "3k3", 310, 112, "AVDD", "SCL_I")

    s.box(15, 148, 385, 125, "ISOLATED SUPPLIES", "3.3 V for the measuring circuit, -0.23 V so that the amplifiers reach zero, 3.0 V reference")
    s.part("Regulator_Linear:TLV75533PDBV", "U3", "TLV75533PDBVR", (70, 190), {
        "IN": "VISO", "EN": "VISO", "GND": "GNDA", "NC": NC, "OUT": "AVDD"}, mpn="TLV75533PDBVR", maker=TI)
    k.c("C7", "1u", 35, 195, "VISO", "GNDA"), k.c("C8", "10u", 110, 195, "AVDD", "GNDA")
    s.part("mvdeck:TLV431DBZ", "U4", "TLV431ACDBZR", (160, 195), {"K": "AVDD", "A": "GNDA", "REF": "SHUNT_REF"},
           mpn="TLV431ACDBZR", maker=TI, note="Takes current from the input clamps above 3.47 V. Pin order differs from TL431")
    k.r("R3", "18k", 160, 220, "AVDD", "SHUNT_REF"), k.r("R4", "10k", 160, 237, "SHUNT_REF", "GNDA")
    s.part("Regulator_SwitchedCapacitor:LM7705", "U5", "LM7705MM/NOPB", (240, 195), {
        "VDD": "AVDD", "SD": "GNDA", "GND": "GNDA", "VOUT": "VNEG", "CF+": "CFP", "CF-": "CFN", "CRES": "CRES"},
        mpn="LM7705MM/NOPB", maker=TI)
    s.part("Device:C", "C9", "4.7u 25V X5R", (210, 240), {"1": "CFP", "2": "CFN"}, fp="Capacitor_SMD:C_0805_2012Metric",
           mpn="CC0805KKX5R8BB475", maker="Yageo")
    k.c("C10", "22u", 240, 240, "CRES", "GNDA"), k.c("C11", "22u", 265, 240, "VNEG", "GNDA"), k.c("C12", "100n", 290, 240, "AVDD", "GNDA")
    s.part("Reference_Voltage:REF3030", "U6", "REF3030AIDBZR", (330, 190), {"IN": "AVDD", "OUT": "VREF", "GND": "GNDA"},
           mpn="REF3030AIDBZR", maker=TI, note="3.0 V, 0.2 %. Source for resistance and capacitance")
    k.c("C13", "1u", 370, 195, "VREF", "GNDA"), k.c("C14", "100n", 330, 240, "AVDD", "GNDA")
    s.flag("+5V", (30, 125)), s.flag("+3V3", (55, 125)), s.flag("GND", (80, 125)), s.flag("GNDA", (380, 100))


def inputs(p):
    s = p.sheet("inputs", "Terminals, protection and range switching")
    k = Kit(s)
    s.box(15, 15, 385, 100, "TERMINALS",
          "COM is the isolated ground. V and mA have separate terminals, so the shunt is never across a voltage by accident of mode")
    s.part("Connector_Generic:Conn_01x03", "J2", "V  COM  mA", (45, 60), {"1": "T_V", "2": "GNDA", "3": "T_MA"},
           fp="Connector_JST:JST_VH_B3P-VH_1x03_P3.96mm_Vertical", mpn="B3P-VH(LF)(SN)", maker="JST",
           note="To three 4 mm sockets on the enclosure")
    for i, (y, a, b) in enumerate(((40, "T_V", "DIV1"), (57, "DIV1", "DIV2"), (74, "DIV2", "DIV"))):
        s.part("Device:R", f"R{10 + i}", "3M01 1%", (150, y), {"1": a, "2": b}, 90, fp=R1206, mpn="RC1206FR-073M01L", maker="Yageo")
    s.part("Device:R", "R13", "1M 0.1%", (205, 57), {"1": "DIV", "2": "VBIAS"}, 90, fp=R0603, mpn="ARG03BTC1004", maker="Viking Tech")
    s.part("Device:C", "C20", "100p 50V C0G", (240, 60), {"1": "DIV", "2": "GNDA"}, fp=C0603, mpn="CL10C101JB8NNNC",
           maker=SAMSUNG, note="With the divider: 1.8 kHz. Passes 50 and 60 Hz with less than 0.1 % loss")
    s.part("Device:Fuse", "F1", "3A fast", (280, 45), {"1": "T_MA", "2": "SHP"}, 90, fp="Fuse:Fuse_Littelfuse-NANO2-451_453",
           mpn="0451003.MRL", maker="Littelfuse", note="Backup only. The replaceable 630 mA fuse sits in the cable of the mA socket")
    s.part("Device:R", "R14", "100m 1W 1%", (320, 45), {"1": "SHP", "2": "GNDA"}, 90, fp="Resistor_SMD:R_2512_6332Metric",
           mpn="WSL2512R1000FEA", maker="Vishay", note="Kelvin connection to R15 and R16")
    for ref, x, a, c in (("D2", 300, "SHP", "GNDA"), ("D3", 330, "GNDA", "SHP")):
        s.part("Device:D", ref, "S3B", (x, 80), {"A": a, "K": c}, 90, fp="Diode_SMD:D_SMB", mpn="S3BB-13-F",
               maker="Diodes Incorporated", note="Carries the fault current until F1 opens")
    k.r("R15", "10R", 370, 60, "SHP", "INP"), k.r("R16", "10R", 370, 77, "GNDA", "INN")

    s.box(15, 123, 385, 152, "RESISTANCE, DIODE, CONTINUITY AND CAPACITANCE",
          "K1 connects this circuit only when needed, and is open without power. One contact drives, the other senses at the terminal")
    s.part("Relay:G6K-2", "K1", "G6K-2F-Y DC5", (70, 170), {
        "1": "VISO", "8": "COIL", "3": "SRC_P", "4": "T_V", "2": NC, "6": "SENSE", "5": "T_V", "7": NC},
        fp="Relay_SMD:Relay_DPDT_Omron_G6K-2F-Y", mpn="G6K-2F-Y DC5", maker="Omron",
        note="Pole pins from KiCad's symbol: 3 and 6 are common, 4 and 5 close. Check against Omron's drawing")
    s.part("Transistor_FET:2N7002", "Q1", "2N7002", (70, 220), {"G": "K_EN", "D": "COIL", "S": "GNDA"},
           mpn="2N7002-7-F", maker="Diodes Incorporated")
    s.part("Diode:1N4148W", "D4", "1N4148W", (110, 200), {"K": "VISO", "A": "COIL"}, 90, mpn="1N4148W-7-F", maker="Diodes Incorporated")
    k.r("R17", "100k", 40, 245, "K_EN", "GNDA")
    for ref, y, a, b in (("R18", 145, "SRC", "SRC_M"), ("R19", 162, "SRC_M", "SRC_P")):
        s.part("Device:R", ref, "1k1 1%", (165, y), {"1": a, "2": b}, 90, fp=R1206, mpn="RC1206FR-071K1L", maker="Yageo",
               note="Limit the fault current: 3.6 mA at 12 V, 12 mA at 30 V" if ref == "R18" else "")
    k.r("R20", "10k", 165, 185, "SENSE", "VX")
    s.part("Device:C", "C21", "100p 50V C0G", (200, 190), {"1": "VX", "2": "GNDA"}, fp=C0603, mpn="CL10C101JB8NNNC", maker=SAMSUNG)
    for ref, y, net in (("D5", 220, "SRC"), ("D6", 245, "VX")):
        s.part("Device:D_Dual_Series_AKC", ref, "BAV199", (165, y), {"A": "GNDA", "K": "AVDD", "common": net},
               fp="Package_TO_SOT_SMD:SOT-23", mpn="BAV199,215", maker="Nexperia", note="Low leakage clamps to both rails")
    s.part("Analog_Switch:TMUX1108PW", "U7", "TMUX1108PWR", (275, 185), {
        "A0": "MA0", "A1": "MA1", "A2": "MA2", "EN": "MEN", "S1": "RS1", "S2": "RS2", "S3": "RS3", "S4": "RS4", "S5": "RS5",
        "S6": "RS5", "S7": "RS5", "S8": "RS5", "D": "SRC", "VDD": "AVDD", "VSS": "GNDA", "GND": "GNDA"},
        mpn="TMUX1108PWR", maker=TI)
    k.r("R21", "100k", 230, 245, "MEN", "GNDA"), k.c("C22", "100n", 320, 235, "AVDD", "GNDA")
    for ref, val, code, y, net, top in (("R22", "499R 0.1%", "RT0603BRD07499RL", 145, "RS1", "VREF"),
                                        ("R23", "10k 0.1%", "RT0603BRD0710KL", 162, "RS2", "VREF"),
                                        ("R24", "100k 0.1%", "RT0603BRD07100KL", 179, "RS3", "VREF"),
                                        ("R25", "1M 0.1%", "ARG03BTC1004", 196, "RS4", "VREF"),
                                        ("R26", "499R 1%", "RC0603FR-07499RL", 213, "RS5", "GNDA")):
        s.part("Device:R", ref, val, (355, y), {"1": top, "2": net}, 90, fp=R0603, mpn=code,
               maker="Viking Tech" if code.startswith("ARG") else "Yageo", note="Discharges the capacitor under test" if ref == "R26" else "")


def measure(p):
    s = p.sheet("measure", "Amplifiers, converters and control")
    k = Kit(s)
    s.box(15, 15, 385, 118, "BUFFERS", "Unity gain. The negative rail lets them follow a signal down to 0 V")
    amp = "Amplifier_Operational:OPA2333xxDGK"
    fp = "Package_SO:VSSOP-8_3x3mm_P0.65mm"
    for ref, unit, x, y, src, out in (("U8", 1, 70, 45, "DIV", "B0"), ("U8", 2, 70, 80, "VX", "B1"),
                                      ("U9", 1, 190, 45, "SRC", "B2"), ("U9", 2, 190, 80, "HALF", "VBIAS")):
        s.part(amp, ref, "OPA2333AIDGKR", (x, y), {"+": src, "-": out, "~": out}, unit=unit, fp=fp, mpn="OPA2333AIDGKR", maker=TI)
    for ref, x in (("U8", 290), ("U9", 320)):
        s.part(amp, ref, "OPA2333AIDGKR", (x, 60), {"V+": "AVDD", "V-": "VNEG"}, unit=3, fp=fp, mpn="OPA2333AIDGKR", maker=TI)
    k.c("C30", "100n", 350, 60, "AVDD", "GNDA"), k.c("C31", "100n", 375, 60, "AVDD", "GNDA")
    k.r("R30", "10k", 250, 105, "VREF", "HALF"), k.r("R31", "10k", 250, 120, "HALF", "GNDA"), k.c("C32", "1u", 285, 112, "HALF", "GNDA")
    k.c("C33", "100n", 320, 108, "VNEG", "GNDA"), k.c("C34", "100n", 350, 108, "VNEG", "GNDA")
    for i, src in enumerate(("B0", "B1", "B2", "VBIAS")):
        x = 40 + i * 50
        k.r(f"R{32 + i}", "1k", x, 105, src, f"AIN{i}")
        s.part("Device:C", f"C{35 + i}", "10n 50V X7R", (x + 14, 120), {"1": f"AIN{i}", "2": "GNDA"}, fp=C0603, mpn="CL10B103KB8NNNC",
               maker=SAMSUNG)

    s.box(15, 140, 225, 135, "CONVERTERS",
          "ADS1115 0x49: voltage = AIN0 - AIN3, resistance = AIN1 and AIN2. INA226 0x44: current")
    s.part("Analog_ADC:ADS1115IDGS", "U10", "ADS1115IDGSR", (70, 190), {
        "AIN0": "AIN0", "AIN1": "AIN1", "AIN2": "AIN2", "AIN3": "AIN3", "VDD": "AVDD", "GND": "GNDA", "ADDR": "AVDD",
        "SDA": "SDA_I", "SCL": "SCL_I", "ALERT/RDY": "ADC_RDY"}, mpn="ADS1115IDGSR", maker=TI, note="ADDR to VDD gives 0x49")
    k.c("C39", "100n", 110, 230, "AVDD", "GNDA"), k.r("R36", "10k", 70, 245, "AVDD", "ADC_RDY")
    s.part("Sensor_Energy:INA226", "U11", "INA226AIDGSR", (180, 190), {
        "Vbus": "VISO", "Vin+": "INP", "Vin-": "INN", "VS": "AVDD", "GND": "VNEG", "A1": "AVDD", "A0": "VNEG", "SDA": "SDA_I",
        "SCL": "SCL_I", "~{Alert}": "INA_ALERT"}, mpn="INA226AIDGSR", maker=TI, note="A1 to VS gives 0x44. Ground at -0.23 V keeps both inputs positive at -500 mA. Bus input: isolated 5 V")
    k.c("C40", "100n", 140, 230, "INP", "INN"), k.c("C41", "100n", 165, 230, "AVDD", "GNDA"), k.r("R37", "10k", 180, 250, "AVDD", "INA_ALERT")
    k.c("C43", "100n", 205, 230, "AVDD", "VNEG")

    s.box(248, 140, 152, 135, "CONTROL, TCA9535 AT 0x22", "All pins are inputs after power-up: K1 open, switch off")
    nets = {f"P0{i}": n for i, n in enumerate(("MA0", "MA1", "MA2", "MEN", "K_EN", "ADC_RDY", "INA_ALERT", "SP7"))}
    s.part("Interface_Expansion:TCA9535PWR", "U12", "TCA9535PWR", (320, 200), {
        **nets, **{f"P1{i}": NC for i in range(8)}, "SDA": "SDA_I", "SCL": "SCL_I", "~{INT}": NC, "A0": "GNDA", "A1": "AVDD",
        "A2": "GNDA", "VCC": "AVDD", "GND": "GNDA"}, mpn="TCA9535PWR", maker=TI,
        note="Port 1 is unused: firmware sets it to outputs, low")
    k.c("C42", "100n", 375, 195, "AVDD", "GNDA"), k.tp("TP1", "SP7", (265, 258)), k.tp("TP2", "VREF", (280, 258))
    k.tp("TP3", "VBIAS", (295, 258)), k.tp("TP4", "VNEG", (310, 258))
    for i in range(4):
        s.part("Mechanical:MountingHole", f"H{i + 1}", "M3", (340 + i * 14, 258), {}, bom=False, fp="MountingHole:MountingHole_3.2mm_M3")


if __name__ == "__main__":
    write_library(LIB, library())
    project = build()
    project.write(OUT)
    print(f"{len(project.refs)} parts, {sum(not n.startswith('NC:') for n in project.netlist)} nets")
