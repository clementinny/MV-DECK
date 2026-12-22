"""MVZ-RF, revision A1: bypass for the RF amplifier and a passive guard for the SDR's input."""
from pathlib import Path

from parts import SAMSUNG, Kit, library, write_library
from schematic import Project

ROOT = Path(__file__).resolve().parents[2]
OUT, LIB = ROOT / "hardware" / "rf", ROOT / "hardware" / "lib" / "mvdeck.kicad_sym"
NOTES = ("Not ready for manufacture: independent review and bench checks are pending", "Bench use on cables only. This board has no filter and is not for antennas")


def build():
    p = Project("mvz-rf", "MVZ-RF", "A1", "2026-12-22", {"+3V3", "+5V_AMP"}, [LIB], NOTES)
    s = p.sheet("rf", "Amplifier bypass and SDR guard")
    k = Kit(s)

    def sma(ref, name, at, net):
        s.part("Connector:Conn_Coaxial", ref, name, at, {"1": net, "2": "GND"}, fp="Connector_Coaxial:SMA_Samtec_SMA-J-P-H-ST-EM1_EdgeMount",
               mpn="SMA-J-P-H-ST-EM1", maker="Samtec")

    def block(ref, x, y, a, b):
        s.part("Device:C", ref, "1n 50V C0G", (x, y), {"1": a, "2": b}, 90, fp="Capacitor_SMD:C_0402_1005Metric", mpn="GRM1555C1H102JA01D", maker="Murata")

    def pad(n, x, y, a, b):
        """10 dB in a pi of six resistors, so that each stays below its rating."""
        m = f"PAD{n}"
        for i, (net, dx) in enumerate(((a, 0), (a, 13), (b, 71), (b, 84))):
            k.r(f"R{n}{i + 1}", "191R", x + dx, y + 18, net, "GND", rot=0)
        k.r(f"R{n}5", "35R7", x + 28, y, a, m), k.r(f"R{n}6", "35R7", x + 57, y, m, b)

    s.box(15, 15, 385, 145, "AMPLIFIER BYPASS", "Without power or with AMP_INSERT low the generator goes straight to the output")
    for ref, x, com, r1, r2 in (("U1", 90, "GEN", "AMPI", "BYP_A"), ("U2", 330, "OUTC", "AMPR", "BYP_B")):
        s.part("RF_Switch:HMC849A", ref, "HMC849ALP4CE", (x, 60), {"VDD": "+3V3", "VCTL": "INSERT", "EN": "GND", "RFC": com, "RF1": r1, "RF2": r2, "GND": "GND"},
               mpn="HMC849ALP4CE", maker="Analog Devices", note="Control low: RFC to RF2. High: RFC to RF1")
    sma("J2", "GENERATOR IN", (35, 60), "GEN_IN"), sma("J3", "TO AMPLIFIER", (150, 40), "AMP_IN")
    sma("J4", "FROM AMPLIFIER", (185, 40), "AMP_OUT"), sma("J5", "OUTPUT", (385, 60), "RF_OUT")
    block("C1", 60, 45, "GEN_IN", "GEN"), block("C2", 125, 40, "AMPI", "AMP_IN"), block("C3", 215, 40, "AMP_OUT", "AMPO")
    block("C4", 290, 40, "AMPP", "AMPR"), block("C5", 210, 75, "BYP_A", "BYP_B"), block("C6", 360, 45, "OUTC", "RF_OUT")
    pad(1, 185, 100, "AMPO", "AMPP")
    k.xh("J1", "MVZ-MAIN", (40, 125), ["GND", "+5V_AMP", "+3V3", "AMP_INSERT", "GND"], note="Same order as J126 on the main board")
    s.part("Connector_Generic:Conn_01x02", "J8", "AMPLIFIER 5V", (100, 125), {"1": "+5V_AMP", "2": "GND"},
           fp="Connector_JST:JST_XH_B2B-XH-A_1x02_P2.50mm_Vertical", mpn="B2B-XH-A(LF)(SN)", maker="JST")
    k.r("R1", "1k", 145, 115, "AMP_INSERT", "INSERT"), k.r("R2", "10k", 145, 130, "INSERT", "GND")
    k.c("C9", "100n", 75, 90, "+3V3"), k.c("C10", "100n", 95, 90, "+3V3"), k.c("C11", "10u", 120, 90, "+3V3")
    s.flag("+3V3", (30, 100)), s.flag("+5V_AMP", (70, 145)), s.flag("GND", (150, 150))

    s.box(15, 170, 385, 105, "SDR GUARD, 20 dB", "Passive and without any connection to the rest. Between the test cable and the receiver")
    sma("J6", "GUARD IN", (35, 200), "G_IN"), sma("J7", "TO SDR", (385, 200), "G_OUT")
    block("C7", 65, 200, "G_IN", "G1"), block("C8", 350, 200, "G3", "G_OUT")
    pad(2, 100, 225, "G1", "G2"), pad(3, 235, 225, "G2", "G3")
    for i in range(4):
        s.part("Mechanical:MountingHole_Pad", f"H{i + 1}", "M3", (60 + i * 25, 262), {"1": "GND"}, bom=False, fp="MountingHole:MountingHole_3.2mm_M3_Pad")
    return p


if __name__ == "__main__":
    write_library(LIB, library())
    project = build()
    project.write(OUT)
    print(f"{len(project.refs)} parts, {sum(not n.startswith('NC:') for n in project.netlist)} nets")
