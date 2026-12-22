"""MVZ-DMM A2 board: 100 x 50 mm, four layers (parts, ground, 3.3 V, signals and ground).

The main board's side is on the left. A 7.2 mm strip without copper, crossed only by U1 and U2, separates it from the
measuring circuit. `mvz-dmm.kicad_dru` makes the rule check enforce at least 7 mm between the two sides.
"""
import sys

from pcb import Board, rules

DIR, NAME, SIZE = "hardware/dmm", "mvz-dmm", (100, 50)
CLASSES = {"Default": (.15, .2, .5, .3), "Primary": (.15, .3, .5, .3), "Rail": (.15, .3, .5, .3), "Current": (.2, 1.5, .6, .3)}
PATTERNS = {"Primary": ["GND", "+5V", "+3V3", "SDA", "SCL", "unconnected-(U1-SYNC_OK-Pad5)",
                        *(f"unconnected-(U2-NC-Pad{n})" for n in (10, 13, 15))],
            "Rail": ["GNDA", "AVDD", "VISO", "VNEG", "VREF"], "Current": ["T_MA", "SHP"]}
BARRIER = (18.4, 25.6)
PLACE = {
    # Main board side and barrier
    "J1": (6, 34, 90), "U1": (22, 16), "C1": (13, 14.1, 180), "C2": (13, 11.8, 180), "U2": (22, 36, 180), "C5": (13, 37.9, 180),
    # Isolated supplies
    "C3": (31, 14.1), "C4": (31, 11.8), "C6": (31, 37.9), "R1": (31, 34.1, 180), "R2": (31, 32.4, 180),
    "U3": (36.5, 19.5), "C7": (32, 19, 180), "C8": (41.3, 19), "U4": (36.5, 25), "R3": (41, 24.2, 180), "R4": (41, 25.8),
    "U5": (60, 37), "C9": (60, 33.6), "C10": (54.5, 38.2), "C11": (65.5, 38.2), "C12": (60, 40.3),
    "U6": (51.5, 22.8), "C13": (51.5, 25.6), "C14": (47.8, 22.8, 90),
    # Divider and buffers
    "R10": (80, 6, 180), "R11": (74.5, 6, 180), "R12": (69, 6, 180), "R13": (63.4, 6, 180), "C20": (63.4, 8.4, 180),
    "U8": (57, 11), "C30": (57, 8.3, 180), "U9": (57, 16.5), "C31": (57, 13.75, 180), "C33": (62.4, 11.3), "C34": (62.4, 12.85),
    "R30": (62.4, 14.5, 180), "R31": (62.4, 16.1), "C32": (62.4, 17.7),
    "R32": (50, 8, 180), "R33": (50, 10, 180), "R34": (50, 12, 180), "R35": (50, 14, 180),
    "C35": (46.5, 8, 180), "C36": (46.5, 10, 180), "C37": (46.5, 12, 180), "C38": (46.5, 14, 180),
    "U10": (40, 11), "C39": (40, 8.2), "R36": (40, 14),
    # Resistance source and switch
    "U7": (65, 23), "C22": (70.85, 23.2, 90), "R21": (57.3, 19.5), "R22": (57.3, 21.2), "R23": (57.3, 22.8), "R24": (57.3, 24.4),
    "R25": (57.3, 26), "R26": (65.5, 27.4), "R18": (70.2, 12.6), "R19": (76, 12.6), "D5": (67.2, 16.6), "R20": (76.9, 15.6, 180),
    "C21": (73.4, 15.6, 180), "D6": (73.6, 18.4), "K1": (84.5, 21.5), "Q1": (82.8, 29.6), "D4": (87.2, 29.4), "R17": (83, 32.1, 180),
    # Terminals and current
    "J2": (95, 21, 270), "F1": (87, 35, 180), "R14": (78, 35, 180), "D2": (78, 39.6), "D3": (78, 44.4, 180),
    "R15": (79, 31.2, 180), "R16": (75.4, 31.2), "C40": (77.2, 29, 180), "U11": (77, 24.5, 270), "C41": (73.4, 27.6, 180), "C43": (73.2, 29.1, 180),
    "R37": (73.12, 21.4, 180),
    # Control
    "U12": (42, 34), "C42": (42, 28.6), "TP1": (38, 45), "TP2": (45, 45), "TP3": (52, 45), "TP4": (59, 45),
    "H1": (4, 4), "H2": (96, 4), "H3": (4, 46), "H4": (96, 46),
}


def build():
    w, h = SIZE
    b = Board(DIR, NAME, "MVZ-DMM", "A2", "2026-12-22", SIZE,
              ("Not ready for manufacture: independent review and bench checks are pending", "LOW VOLTAGE ONLY. Never connect to the mains"))
    b.outline()
    b.place(PLACE)
    left, right = BARRIER
    b.keepout([(left, 0), (right, 0), (right, h), (left, h)])
    b.main = [(.4, .4), (left, .4), (left, h - .4), (.4, h - .4)]
    b.isolated = [(right, .4), (w - .4, .4), (w - .4, h - .4), (right, h - .4)]
    b.zone("GND", "1", b.main, solid=False), b.zone("+3V3", "2", b.main, solid=False)
    b.zone("GNDA", "1", b.isolated, solid=False), b.zone("AVDD", "2", b.isolated, solid=False)

    # Current: terminal, fuse, shunt, COM. The meter's wires leave from the inner edges of the shunt.
    b.track("T_MA", 2, (95, 28.92), (92, 32), (89.46, 35)), b.track("SHP", 2, (84.54, 35), (80.96, 35))
    b.zone("SHP", "F", [(79.9, 33.2), (85.6, 33.2), (85.6, 36.8), (81.7, 36.8), (81.7, 45.8), (79, 45.8), (79, 38.3), (79.9, 37.6)], 4)
    b.track("SHP", 2, (80.96, 35), (80.6, 39.6), (80.15, 44.4))
    b.zone("GNDA", "F", [(73.9, 30.6), (75.0, 30.6), (75.0, 33.2), (76.1, 33.2), (76.1, 37.6), (77, 38.3), (77, 45.8), (71.6, 45.8), (71.6, 33.2), (73.9, 33.2)], 4)
    b.via("GNDA", *((x, y) for x in (72.2, 73.1) for y in (34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44)))
    b.via("GNDA", (74.4, 32.4), size=.5)
    b.track("SHP", .2, (80.5, 34), (80.5, 32), (79.78, 31.2))
    b.track("INP", .2, (78.21, 31.2), (78, 30.6), (78, 26.65)), b.track("INN", .2, (76.19, 31.2), (76.425, 30.6), (76.425, 29), (77.5, 27.8), (77.5, 26.65))

    b.text("MVZ-DMM A2", 38, 3.4, 1.8), b.text("MV-DECK ZERO", 53.5, 3.4), b.text("For review, not for manufacture", 40, 48.2, .8)
    b.text("LOW VOLTAGE ONLY: 12 V DC, 6 V AC, 500 mA", 77, 48.2, .9), b.text("ISOLATION", 22, 26, .9, angle=90)
    b.text("V", 98.6, 18.2, 1.4), b.text("COM", 88.2, 41.5, 1.2), b.text("mA", 93, 41.5, 1.2)
    b.fanout({"GND": "1", "+3V3": "2", "GNDA": "1", "AVDD": "2"})
    return b


if __name__ == "__main__":
    rules(f"{DIR}/{NAME}.kicad_pro", CLASSES, PATTERNS)
    board = build()
    board.export(sys.argv[1])
    board.zone("GND", "B", board.main, solid=False), board.zone("GNDA", "B", board.isolated, solid=False)  # after the export
    board.save()
