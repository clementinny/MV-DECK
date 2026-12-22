"""Add up the loads in hardware/loads.csv and write the tables in docs/hardware/power.md."""
import csv
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOADS, DOC = ROOT / "hardware/loads.csv", ROOT / "docs/hardware/power.md"
START, END = "<!-- budget:start -->\n", "<!-- budget:end -->\n"
# Conversion efficiencies assumed until measured: 5 V converter, 3.3 V converter, DC supply.
EFF_5V, EFF_3V3, EFF_PSU = 0.92, 0.90, 0.88
CAPACITY_AH, ENERGY_WH = 3.6, 26.64
PACK_V = {"full, 8.4 V": 8.4, "nominal, 7.4 V": 7.4, "nearly empty, 6.4 V": 6.4}


def read(path=LOADS):
    with path.open(encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream))


def totals(rows, column):
    """Return (3.3 V amperes, 5 V amperes, watts drawn by the DC supply, battery watts, heat in the case)."""
    def total(rail):
        return sum(float(r[column]) for r in rows if r["rail"] == rail)
    a33 = total("3V3")
    a5 = total("5V") + a33 * 3.318 / EFF_3V3 / 5
    out = total("BATT")
    supply = out / EFF_PSU
    battery = a5 * 5 / EFF_5V + supply
    return a33, a5, supply, battery, battery - out


def render(rows):
    typ, top = totals(rows, "typical_a"), totals(rows, "max_a")
    out = ["| Load | Rail | Typical | Largest | Basis |", "| --- | --- | ---: | ---: | --- |"]
    for r in rows:
        unit = "W" if r["rail"] == "BATT" else "A"
        out.append(f"| {r['load']} | {r['rail']} | {r['typical_a']} {unit} | {r['max_a']} {unit} | "
                   f"{r['basis']}: {r['source']} |")
    out += ["", "| Result | Typical | Everything at its largest |", "| --- | ---: | ---: |"]
    for name, i, unit in (("3.3 V rail", 0, "A"), ("5 V rail, all of it", 1, "A"), ("Into the DC supply", 2, "W"),
                          ("From the battery", 3, "W"), ("Heat inside the case", 4, "W")):
        out.append(f"| {name} | {typ[i]:.1f} {unit} | {top[i]:.1f} {unit} |")
    out += ["", "| Battery | Typical | Largest | Largest, as a multiple of capacity |", "| --- | ---: | ---: | ---: |"]
    for name, v in PACK_V.items():
        out.append(f"| {name} | {typ[3] / v:.1f} A | {top[3] / v:.1f} A | {top[3] / v / CAPACITY_AH:.1f} C |")
    out += ["", f"At the typical load, 85 % of {ENERGY_WH} Wh lasts about {ENERGY_WH * .85 / typ[3]:.1f} hours.", ""]
    return "\n".join(out)


def fill(text, table):
    head, rest = text.split(START)
    return head + START + table + END + rest.split(END)[1]


if __name__ == "__main__":
    before = DOC.read_text(encoding="utf-8")
    after = fill(before, render(read()))
    if "--check" in sys.argv:
        if before != after:
            sys.exit("docs/hardware/power.md is out of date: run python3 tools/hw_budget.py")
        print("Power budget OK")
    else:
        DOC.write_text(after, encoding="utf-8")
        print(render(read()))
