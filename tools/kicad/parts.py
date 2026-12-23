"""Common parts with exact manufacturer codes, and the project's own symbols."""
from pathlib import Path

from schematic import font
from sexp import Q, dump

R0603, C0603 = "Resistor_SMD:R_0603_1608Metric", "Capacitor_SMD:C_0603_1608Metric"
C0805, C1206 = "Capacitor_SMD:C_0805_2012Metric", "Capacitor_SMD:C_1206_3216Metric"
SAMSUNG = "Samsung Electro-Mechanics"
CAPS = {
    "100n": ("100n 50V X7R", C0603, "CC0603KRX7R9BB104"),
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
        self.s.part("Device:C", ref, value, (x, y), {"1": a, "2": b}, rot, fp=fp, mpn=mpn, maker="Yageo" if mpn.startswith("CC") else SAMSUNG, note=note)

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


def ti(slug):
    return f"https://www.ti.com/lit/ds/symlink/{slug}.pdf"


def library():
    """Every symbol that KiCad's own libraries lack, with pins from the maker's data sheet."""
    i, o, p, c, g = "input", "output", "power_in", "passive", "power_in"
    od, io = "open_collector", "bidirectional"
    return [
        rp2040_zero(),
        box_symbol("TPS55289", "U",
                   [(7, "VIN", p), (1, "EN/UVLO", i), None, (3, "SCL", i), (4, "SDA", io), (2, "MODE", i), None,
                    (5, "DITH/SYNC", i), (6, "FSW", c), (21, "EXTVCC", i), (18, "VCC", "power_out"), (17, "AGND", g)],
                   [(20, "BOOT1", c), (8, "SW1", o), (10, "SW2", o), (19, "BOOT2", c), None, (11, "VOUT", "power_out"),
                    (12, "ISP", i), (13, "ISN", i), (14, "FB/~{INT}", od), (15, "COMP", c), (16, "CDC", c),
                    (9, "PGND", g)], 33.02, "mvdeck:Texas_RYQ0021A", ti("tps55289"),
                   "Buck-boost converter, 3 to 30 V in, 0.8 to 22 V out, I2C"),
        box_symbol("TPS3851", "U", [(1, "VDD", p), (3, "~{MR}", i), (5, "SET1", i), (6, "WDI", i), (2, "CWD", c)],
                   [(7, "~{WDO}", od), (8, "~{RESET}", od), None, (4, "GND", g), (9, "PAD", c)], 25.4,
                   "Package_DFN_QFN:Texas_DRB0008A", ti("tps3851"), "Supply supervisor and watchdog, time set by a capacitor"),
        box_symbol("TPS3700", "U", [(5, "VDD", p), (3, "INA+", i), (4, "INB-", i)],
                   [(1, "OUTA", od), (6, "OUTB", od), (2, "GND", g)], 22.86, "Package_TO_SOT_SMD:SOT-23-6",
                   ti("tps3700"), "Window comparator with 400 mV reference, 1 %"),
        box_symbol("TPSI3050", "U", [(3, "VDDP", p), (1, "EN", i), (2, "PXFR", c), (4, "VSSP", g)],
                   [(8, "VDRV", o), (7, "VDDH", c), (6, "VDDM", c), (5, "VSSS", c)], 25.4,
                   "Package_SO:SOIC-8_7.5x5.85mm_P1.27mm", ti("tpsi3050"),
                   "Isolated switch driver with its own 10 V gate supply"),
        box_symbol("TLV431DBZ", "U", [(1, "REF", i), None, (3, "A", g)], [(2, "K", c)], 15.24,
                   "Package_TO_SOT_SMD:SOT-23", ti("tlv431"), "1.24 V shunt regulator. Pin order differs from TL431"),
        box_symbol("TPS56637", "U", [(8, "VIN", p), (1, "EN", i), (10, "MODE", i), (4, "PG", od), (5, "NC", "no_connect"), (3, "AGND", g)],
                   [(7, "BOOT", c), (6, "SW", o), (2, "FB", i), None, None, (9, "PGND", g)], 25.4,
                   "mvdeck:Texas_RPA0010A", ti("tps56637"), "Step-down converter, 6 A, 500 kHz"),
        box_symbol("TPS16630", "U", [(1, "IN", p), (2, "IN", c), (3, "IN", c), (6, "P_IN", p), (7, "UVLO", i), (8, "OVP", i), (13, "~{SHDN}", i),
                                     (12, "MODE", i), (10, "dVdT", c), (9, "GND", g), (21, "PAD", c)],
                   [(18, "OUT", "power_out"), (19, "OUT", c), (20, "OUT", c), None, (15, "~{FLT}", od), (16, "PGOOD", od), (14, "IMON", o),
                    (11, "ILIM", c), *((n, "NC", "no_connect") for n in (4, 5, 17))], 27.94,
                   "Package_SO:HTSSOP-20-1EP_4.4x6.5mm_P0.65mm_EP3.4x6.5mm_Mask2.96x2.96mm_ThermalVias", ti("tps1663"),
                   "Electronic fuse, 60 V, 6 A, adjustable limit"),
        box_symbol("BQ29209", "U", [(1, "VC2", i), (2, "VC1", i), (3, "VC1_CB", c), (4, "CD", c), (6, "~{CB_EN}", i)],
                   [(7, "VDD", p), (8, "OUT", o), None, (5, "GND", g), (9, "PAD", c)], 25.4, "Package_DFN_QFN:Texas_DRB0008A",
                   ti("bq29209"), "Two-cell over-voltage monitor with balancing, 4.30 V"),
        box_symbol("TPS70933", "U", [(1, "IN", p), (3, "EN", i), (2, "GND", g)], [(5, "OUT", "power_out"), (4, "NC", "no_connect")],
                   20.32, "Package_TO_SOT_SMD:SOT-23-5", ti("tps709"), "3.3 V regulator, 30 V input, 1 uA"),
        box_symbol("CSD25402Q3A", "Q", [(4, "G", i)], [(5, "S", c), (1, "D", c), (2, "D", c), (3, "D", c)], 15.24,
                   "Package_SON:VSON-8_3.3x3.3mm_P0.65mm_NexFET", ti("csd25402q3a"),
                   "P-channel MOSFET, 20 V, 7.7 mohm. Drain and source are opposite to TI's N-channel parts"),
        box_symbol("UCC12040", "U", [(3, "VINP", p), (1, "EN", i), (4, "SYNC", i), (5, "SYNC_OK", od), (2, "GNDP", g),
                                     (6, "NC/GNDP", c), (7, "NC/GNDP", c), (8, "NC/GNDP", c)],
                   [(14, "VISO", "power_out"), (13, "SEL", i), (12, "NC/GNDS", c), (11, "NC/GNDS", c),
                    (10, "NC/GNDS", c), (15, "GNDS", g), (16, "GNDS", c), (9, "GNDS", c)], 27.94,
                   "Package_SO:SOIC-16W_7.5x10.3mm_P1.27mm", ti("ucc12040"), "Isolated 5 V converter, 0.5 W"),
        box_symbol("ISO1640DW", "U", [(3, "VCC1", p), (5, "SDA1", io), (6, "SCL1", io), (1, "GND1", g), (7, "GND1", c),
                                      (2, "NC", "no_connect"), (4, "NC", "no_connect"), (8, "NC", "no_connect")],
                   [(14, "VCC2", p), (12, "SDA2", io), (11, "SCL2", io), (9, "GND2", g), (16, "GND2", c),
                    (10, "NC", "no_connect"), (13, "NC", "no_connect"), (15, "NC", "no_connect")], 27.94,
                   "Package_SO:SOIC-16W_7.5x10.3mm_P1.27mm", ti("iso1640"), "Isolated I2C, both lines both ways"),
    ]


def write_ryq(folder):
    """TPS55289 land pattern, TI drawing 4226658/A."""
    pads = [(n, -2.4, -0.75 + (n - 1) * .5, .6, .25) for n in range(1, 5)]
    pads += [(n, 2.4, 0.75 - (n - 14) * .5, .6, .25) for n in range(14, 18)]
    pads += [(n, x, y, .25, .65) for n, x, y in ((5, -2.04, 1.375), (13, 2.04, 1.375), (18, 2.04, -1.375),
                                                 (21, -2.04, -1.375))]
    pads += [(n, x, y, .25, .6) for n, x, y in ((6, -1.54, 1.4), (12, 1.54, 1.4), (19, 1.54, -1.4), (20, -1.54, -1.4))]
    pads += [(n, x, 0, .25, 3.4) for n, x in ((7, -1.04), (8, -.54), (9, 0), (10, .54), (11, 1.04))]
    pads += [(9, 0, 0, .33, 2.35)]
    write_footprint(folder, "Texas_RYQ0021A", "VQFN-HR 21, 3x5 mm, TI drawing 4226658/A, " + ti("tps55289"), 2.5, 1.5, pads)


def write_rpa(folder):
    """TPS56637 land pattern, TI drawing 4224047/A."""
    pads = [(n, -1.4, -.75 + (n - 1) * .5, .6, .25) for n in range(1, 5)]
    pads += [(5, -.93, 1.4, .25, .6), (7, .87, 1.4, .25, .6), (10, -.93, -1.4, .25, .6), (6, .37, .85, .25, 1.7),
             (9, -.21, -.65, .4, 2.1), (8, .95, -.65, .4, 2.1), *((8, 1.42, y, .56, .25) for y in (-.75, -.25, .25))]
    write_footprint(folder, "Texas_RPA0010A", "VQFN-HR 10, 3x3 mm, TI drawing 4224047/A, " + ti("tps56637"), 1.5, 1.5, pads)


def write_zero(folder):
    """RP2040-Zero as a plug-in module on pin headers, USB connector at the top. All positions follow Waveshare's dimension drawing on its product page."""
    side, first, low = 7.62, -10.16, 10.16
    spots = [(-side, first + 2.54 * i) for i in range(9)] + [(-5.08 + 2.54 * i, low) for i in range(5)]
    spots += [(side, first + 2.54 * (8 - i)) for i in range(9)]      # anticlockwise from the USB connector: 5V, GND, 3V3, GP29 ...
    order = [23, 22, 21, 20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1]
    write_footprint(folder, "Waveshare_RP2040-Zero", "RP2040-Zero on pin headers, from Waveshare's dimension drawing", 9, 11.75,
                    [(n, x, y, 1.7, 1.7, 1.0) for n, (x, y) in zip(order, spots)])


def write_footprint(folder, name, description, hw, hh, pads):
    def line(layer, width, pts):
        return [["fp_line", ["start", *map(float, a)], ["end", *map(float, b)],
                 ["stroke", ["width", width], ["type", "solid"]], ["layer", Q(layer)]] for a, b in zip(pts, pts[1:])]

    def box(layer, width, w, h):
        return line(layer, width, [(-w, -h), (w, -h), (w, h), (-w, h), (-w, -h)])

    tree = ["footprint", Q(name), ["version", 20241229], ["generator", Q("mvdeck_tools")],
            ["layer", Q("F.Cu")], ["descr", Q(description)],
            ["property", Q("Reference"), Q("REF**"), ["at", 0, -hh - 1.7, 0], ["layer", Q("F.SilkS")],
             ["effects", ["font", ["size", 1, 1], ["thickness", .15]]]],
            ["property", Q("Value"), Q(name), ["at", 0, hh + 1.7, 0], ["layer", Q("F.Fab")],
             ["effects", ["font", ["size", 1, 1], ["thickness", .15]]]],
            ["attr", "through_hole" if len(pads[0]) > 5 else "smd"], *box("F.CrtYd", .05, round(hw + .45, 3), round(hh + .45, 3)),
            *line("F.Fab", .1, [(-hw, .5 - hh), (.5 - hw, -hh), (hw, -hh), (hw, hh), (-hw, hh), (-hw, .5 - hh)]),
            *line("F.SilkS", .12, [(-hw - .4, .2 - hh), (-hw - .4, -hh - .35), (.15 - hw, -hh - .35)]),
            *[["pad", Q(str(n)), "thru_hole", "circle", ["at", float(x), float(y)], ["size", float(w), float(h)], ["drill", *map(float, d)],
               ["layers", Q("*.Cu"), Q("*.Mask")]] for n, x, y, w, h, *d in pads if d],
            *[["pad", Q(str(n)), "smd", "roundrect", ["at", float(x), float(y)], ["size", float(w), float(h)],
               ["layers", Q("F.Cu"), Q("F.Mask"), Q("F.Paste")], ["roundrect_rratio", .2]] for n, x, y, w, h, *d in pads if not d],
            ["embedded_fonts", "no"]]
    Path(folder).mkdir(parents=True, exist_ok=True)
    (Path(folder) / f"{name}.kicad_mod").write_text(dump(tree) + "\n", encoding="utf-8")
