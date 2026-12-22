"""Common parts with exact manufacturer codes, and the project's own symbols."""
from pathlib import Path

from schematic import font
from sexp import Q, dump

R0603, C0603 = "Resistor_SMD:R_0603_1608Metric", "Capacitor_SMD:C_0603_1608Metric"
C0805, C1206 = "Capacitor_SMD:C_0805_2012Metric", "Capacitor_SMD:C_1206_3216Metric"
SAMSUNG = "Samsung Electro-Mechanics"
CAPS = {
    "100n": ("100n 50V X7R", C0603, "CL10B104KB8NNNC"),
    "1u": ("1u 25V X7R", C0603, "CL10B105KA8NNNC"),
    "10u": ("10u 25V X5R", C0805, "CL21A106KAYNNNE"),
    "22u": ("22u 25V X5R", C0805, "CL21A226MAQNNNE"),
}


def yageo(text):
    """Turn 10k, 4k7, 33R2 into Yageo's RC0603FR code, 1 %, 0.1 W."""
    code = text.upper()
    if not any(u in code for u in "RKM"):
        code += "R"
    return f"RC0603FR-07{code}L"


class Kit:
    """Shortcuts for a sheet: two-pin parts with their nets on both ends."""

    def __init__(self, sheet):
        self.s = sheet

    def r(self, ref, value, x, y, a, b, rot=90, dnp=False, note=""):
        self.s.part("Device:R", ref, value, (x, y), {"1": a, "2": b}, rot, fp=R0603, mpn=yageo(value),
                    maker="Yageo", dnp=dnp, note=note)

    def c(self, ref, kind, x, y, a, b="GND", rot=0, note=""):
        value, fp, mpn = CAPS[kind]
        self.s.part("Device:C", ref, value, (x, y), {"1": a, "2": b}, rot, fp=fp, mpn=mpn, maker=SAMSUNG, note=note)

    def xh(self, ref, title, at, nets, note=""):
        """JST XH wire-to-board header. The wire order is ours, so it does not depend on a module's pinout."""
        n = len(nets)
        self.s.part(f"Connector_Generic:Conn_01x{n:02d}", ref, title, at,
                    {str(i + 1): net for i, net in enumerate(nets)}, rot=0,
                    fp=f"Connector_JST:JST_XH_B{n}B-XH-A_1x{n:02d}_P2.50mm_Vertical",
                    mpn=f"B{n}B-XH-A(LF)(SN)", maker="JST", note=note)

    def tp(self, ref, net, at):
        self.s.part("Connector:TestPoint", ref, net or ref, at, {"1": net}, rot=0, bom=False,
                    fp="TestPoint:TestPoint_Pad_D1.5mm")


def box_symbol(name, ref, left, right, width=30.48, fp="", datasheet="", description=""):
    """Rectangular symbol. Pins are (number, name, type); None leaves a gap."""
    rows = max(len(left), len(right))
    top = (rows - 1) * 2.54 / 2
    top = round(top / 1.27) * 1.27
    half = width / 2
    pins = []
    for side, x, angle in ((left, -half - 2.54, 0), (right, half + 2.54, 180)):
        for i, pin in enumerate(side):
            if pin:
                num, label, kind = pin
                pins.append(["pin", kind, "line", ["at", x, round(top - i * 2.54, 4), angle], ["length", 2.54],
                             ["name", Q(label), font()], ["number", Q(str(num)), font()]])
    y0, y1 = round(top + 2.54, 4), round(top - (rows - 1) * 2.54 - 2.54, 4)
    fields = [("Reference", ref, y0 + 3.2, False), ("Value", name, y0 + 1.2, False), ("Footprint", fp, 0, True),
              ("Datasheet", datasheet, 0, True), ("Description", description, 0, True)]
    return ["symbol", Q(name), ["pin_names", ["offset", 1.016]], ["exclude_from_sim", "no"], ["in_bom", "yes"],
            ["on_board", "yes"],
            *[["property", Q(k), Q(v), ["at", 0, y, 0], font(hide=h)] for k, v, y, h in fields],
            ["symbol", Q(f"{name}_0_1"), ["rectangle", ["start", -half, y0], ["end", half, y1],
             ["stroke", ["width", 0.254], ["type", "default"]], ["fill", ["type", "background"]]]],
            ["symbol", Q(f"{name}_1_1"), *pins], ["embedded_fonts", "no"]]


def write_library(path, symbols):
    tree = ["kicad_symbol_lib", ["version", 20241209], ["generator", Q("mvdeck_tools")],
            ["generator_version", Q("9.0")], *symbols]
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    Path(path).write_text(dump(tree) + "\n", encoding="utf-8")


def rp2040_zero():
    io = "bidirectional"
    left = [(i + 1, f"GP{i}", io) for i in range(16)]
    right = [(17, "GP26", io), (18, "GP27", io), (19, "GP28", io), (20, "GP29", io), None, None,
             (21, "3V3", "power_out"), (22, "GND", "power_in"), (23, "5V", "passive")]
    return box_symbol("RP2040-Zero", "U", left, right,
                      datasheet="https://files.waveshare.com/upload/4/4c/RP2040_Zero.pdf",
                      description="Waveshare RP2040-Zero, 23 edge contacts, numbered as header P1 of its schematic")
