"""Write hardware/cables.csv: every wire of every connector, read from the board scripts. `--check` compares instead."""
import csv
import io
import re
import sys
from pathlib import Path

import dmm
import p04
import psu
import pwr
import rf
from boards import CABLES

OUT = Path(__file__).resolve().parents[2] / "hardware" / "cables.csv"
BOARDS = {"MAIN": p04, "PSU": psu, "DMM": dmm, "PWR": pwr, "RF": rf}
# Header family -> (housing, crimp contact, wire). The contact codes come from JST's numbering.
MATES = {"XH": ("XHP-{}", "SXH-001T-P0.6", "AWG 26"), "VH": ("VHR-{}N", "SVH-21T-P1.1", "AWG 18")}


def rows():
    names = {m: n for n, m in BOARDS.items()}
    other = {}
    for (a, ra), (b, rb) in CABLES:
        other[names[a], ra], other[names[b], rb] = f"{names[b]} {rb}", f"{names[a]} {ra}"
    for name, module in BOARDS.items():
        project = module.build()
        parts = {p["ref"]: p for p in project.refs.values()}
        pins = {}
        for net, members in project.netlist.items():
            for ref, pin in members:
                pins.setdefault(ref, {})[pin] = "not connected" if net.startswith("NC:") else net
        for ref in sorted((r for r in pins if re.fullmatch(r"J\d+", r)), key=lambda r: int(r[1:])):
            part = parts[ref]
            family = re.match(r"B(\d+)[BP]-(XH|VH)", part["mpn"])
            if not family:
                continue
            housing, contact, wire = MATES[family[2]]
            for pin in sorted(pins[ref], key=int):
                yield [name, ref, part["value"], other.get((name, ref), "module or panel"), pin, pins[ref][pin], housing.format(family[1]), contact, wire]


def text():
    out = io.StringIO()
    w = csv.writer(out, lineterminator="\n")
    w.writerow(["board", "connector", "name", "other_end", "pin", "net", "housing", "contact", "wire"])
    w.writerows(rows())
    return out.getvalue()


if __name__ == "__main__":
    new = text()
    if "--check" in sys.argv:
        if OUT.read_text(encoding="utf-8") != new:
            sys.exit("hardware/cables.csv is out of date: run tools/kicad/cables.py")
    else:
        OUT.write_text(new, encoding="utf-8")
    print(f"Cables OK | {new.count(chr(10)) - 1} wires")
