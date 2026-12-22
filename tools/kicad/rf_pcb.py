"""MVZ-RF A1 board: 80 x 58 mm, four layers (parts and 50 ohm lines, three ground layers).

Every RF line is drawn by hand, 0.36 mm over the ground layer 0.21 mm below, which `tools/rf_design.py` puts near 50 ohm.
Both switches have the same pin order, so the amplifier's sockets sit on opposite edges: otherwise two lines would cross.
"""
import sys

from pcb import Board, rules

DIR, NAME, SIZE = "hardware/rf", "mvz-rf", (80, 58)
LINE = .36
CLASSES = {"Default": (.15, .25, .5, .3), "RF": (.2, LINE, .5, .3), "Power": (.2, .8, .6, .3)}
PATTERNS = {"RF": ["GEN_IN", "GEN", "AMPI", "AMP_IN", "AMP_OUT", "AMPO", "PAD1", "AMPP", "AMPR", "BYP_A", "BYP_B", "OUTC", "RF_OUT",
                   "G_IN", "G1", "PAD2", "G2", "PAD3", "G3", "G_OUT"], "Power": ["+5V_AMP"]}
SMA = {"J2": (2.1, 22, 180), "J3": (2.1, 35, 180), "J4": (77.9, 9), "J5": (77.9, 22), "J6": (2.1, 49, 180), "J7": (77.9, 49)}
PLACE = {
    **SMA, "U1": (22, 21.67), "U2": (58, 22.33, 180),
    "C1": (12, 22), "C2": (14, 35, 180), "C5": (40, 22), "C6": (68, 22), "C3": (73, 9, 180), "C4": (57.6, 9, 180), "C7": (12, 49), "C8": (68, 49),
    "J1": (10, 5), "J8": (30, 5), "R1": (17, 13), "R2": (21, 13), "C9": (18, 17.6, 180), "C10": (62.5, 26, 0), "C11": (26, 13),
    "H1": (5, 12.5), "H2": (75, 35), "H3": (40, 36), "H4": (40, 14),
}


def pad(n, y, xs, turn):
    """Six resistors around a line at height y: two to ground at each end, two in the line."""
    a, m1, m2, b = xs
    return {f"R{n}1": (a, y - 1.5, 90), f"R{n}2": (a, y + 1.5, 270), f"R{n}3": (b, y - 1.5, 90), f"R{n}4": (b, y + 1.5, 270),
            f"R{n}5": (m1, y, turn), f"R{n}6": (m2, y, turn)}


PADS = {1: (9, (70, 67.6, 64.4, 62), 180), 2: (49, (22, 24.4, 27.6, 30), 0), 3: (49, (50, 52.4, 55.6, 58), 0)}
for number, at in PADS.items():
    PLACE.update(pad(number, *at))


def build():
    w, h = SIZE
    b = Board(DIR, NAME, "MVZ-RF", "A1", "2026-12-22", SIZE,
              ("Not ready for manufacture: independent review and bench checks are pending", "Bench use on cables only. This board has no filter and is not for antennas"))
    b.outline()
    b.place(PLACE)
    b.plane("GND", "12")
    line = lambda net, *points: b.track(net, LINE, *points)
    line("GEN_IN", (2.1, 22), (11.52, 22)), line("GEN", (12.48, 22), (20.11, 22))
    line("AMPI", (23.89, 22.64), (25, 22.64), (26.5, 24.14), (26.5, 33), (24.5, 35), (14.48, 35)), line("AMP_IN", (13.52, 35), (2.1, 35))
    line("BYP_A", (23.89, 20.7), (35.5, 20.7), (36.8, 22), (39.52, 22)), line("BYP_B", (40.48, 22), (43.2, 22), (44.5, 23.3), (56.11, 23.3))
    line("OUTC", (59.89, 22), (67.52, 22)), line("RF_OUT", (68.48, 22), (77.9, 22))
    line("AMP_OUT", (77.9, 9), (73.48, 9)), line("AMPR", (57.12, 9), (55.5, 9), (53.5, 11), (53.5, 19.86), (55, 21.36), (56.11, 21.36))
    line("G_IN", (2.1, 49), (11.52, 49)), line("G_OUT", (68.48, 49), (77.9, 49))
    for n, start, end, first, last in ((1, "AMPO", "AMPP", 72.52, 58.08), (2, "G1", "G2", 12.48, 40), (3, "G2", "G3", 40, 67.52)):
        y, (a, m1, m2, z), turn = PADS[n]
        s = -1 if turn else 1
        line(start, (first, y), (m1 - s * .825, y)), line(f"PAD{n}", (m1 + s * .825, y), (m2 - s * .825, y)), line(end, (m2 + s * .825, y), (last, y))
        for x, net in ((a, start), (z, end)):
            line(net, (x, y - .675), (x, y + .675))
    for x, y in ((22, 21.67), (58, 22.33)):
        b.via("GND", (x, y), *((x + i, y + j) for i in (-.8, .8) for j in (-.8, .8)), size=.5)
    for ref, (x, y, *_) in SMA.items():
        # The socket's pin pad is wider than the line, so the nearest ground is removed below it.
        b.cutout([(x - 1.7, y - .8), (x + 1.7, y - .8), (x + 1.7, y + .8), (x - 1.7, y + .8)], "1")
        inner = x + (1 if x < 40 else -1) * 1.1
        b.via("GND", *((inner + i, y + j) for i in ((.9, 1.7) if x < 40 else (-.9, -1.7)) for j in (-1.7, 1.7)), size=.5)
    b.text("MVZ-RF A1", 40, 28, 1.8), b.text("For review, not for manufacture", 40, 31, .9)
    b.text("CABLES ONLY, NO ANTENNA", 40, 54.5, 1)
    for text, x, y in (("GEN IN", 8, 19.5), ("TO AMP", 8, 32.5), ("FROM AMP", 74, 13.5), ("OUT", 74, 19.5), ("GUARD IN +25 dBm MAX", 13, 53.5), ("TO SDR", 72, 53.5)):
        b.text(text, x, y, .9)
    b.fanout({"GND": "1"})
    b.stitch("GND", 2.5)
    return b


if __name__ == "__main__":
    rules(f"{DIR}/{NAME}.kicad_pro", CLASSES, PATTERNS)
    board = build()
    board.export(sys.argv[1])
    board.plane("GND", "B"), board.plane("GND", "F", clearance=.4)  # further away, so that it hardly changes the lines
    board.save()
