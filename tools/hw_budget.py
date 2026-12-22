"""Add up the loads in hardware/loads.csv and write the tables in docs/hardware/power.md."""
import csv
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import pwr_design

LOADS, DOC = ROOT / "hardware/loads.csv", ROOT / "docs/hardware/power.md"
CASES = ROOT / "hardware/scenarios.csv"
START, END = "<!-- budget:start -->\n", "<!-- budget:end -->\n"
# Conversion efficiencies assumed until measured: 5 V converter, 3.3 V converter, DC supply.
EFF_5V, EFF_3V3, EFF_PSU = 0.92, 0.90, 0.88
CAPACITY_AH, ENERGY_WH = 3.6, 26.64
# Between the pack and the loads: shunt, reverse protection and electronic fuse, 53 mohm at 2.4 A.
EFF_PATH, EFF_CHARGER = 0.98, 0.90
# Share of the printed energy that an aged pack may still give before the deck shuts down.
AGED = (0.55, 0.80)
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


SCENARIOS = {"idle": "Idle, screen dimmed", "normal": "Normal use", "computer": "NanoPi at full load", "supply": "DC supply at 12 W",
             "sdr": "SDR running", "all": "All subsystems working"}


def spare(rows, volts, limit=None):
    """Watts that the DC supply can give beside normal use, at one pack voltage and the lowest limit of U5."""
    limit = pwr_design.load_limit()[0] if limit is None else limit
    return max(0.0, min(12.0, (limit * volts - totals(rows, "normal")[3]) * EFF_PSU))


def render_cases(rows):
    limit = pwr_design.load_limit()[0]
    out = ["| Scenario | From the battery | At 7.4 V | At 6.6 V | Within 2.23 A | Runtime, one pack | Two packs | Heat in the case |", "| --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |"]
    for key, name in SCENARIOS.items():
        *_, watts, heat = totals(rows, key)
        watts, heat = watts / EFF_PATH, heat + watts * (1 / EFF_PATH - 1)
        fits = "yes" if watts / 6.6 <= limit else "only above %.1f V" % (watts / limit) if watts / 8.4 <= limit else "**no**"
        run = ["not possible" if fits == "**no**" else "%.1f to %.1f h" % tuple(n * ENERGY_WH * a / watts for a in AGED) for n in (1, 2)]
        out.append(f"| {name} | {watts:.1f} W | {watts / 7.4:.1f} A | {watts / 6.6:.1f} A | {fits} | {run[0]} | {run[1]} | {heat:.1f} W |")
    after = pwr_design.load_limit(5.1)[0]
    out += ["", "| Pack voltage | DC supply beside normal use, now | With the 3.5 A limit, after a passed battery test |", "| ---: | ---: | ---: |"]
    for v in (8.4, 7.8, 7.4, 7.0, 6.6):
        out.append(f"| {v} V | {spare(rows, v):.1f} W | {spare(rows, v, after):.1f} W |")
    out += ["", "| USB charger | Into the deck | Left for charging in normal use | With the DC supply at 12 W |", "| --- | ---: | ---: | ---: |"]
    for v in (5, 9, 15):
        got = pwr_design.usb_limit() * v * EFF_CHARGER
        left = [got - totals(rows, c)[3] / EFF_PATH for c in ("normal", "supply")]
        out.append(f"| {v} V | {got:.1f} W | " + " | ".join(f"{w:.1f} W" if w > 0 else f"none, the battery adds {-w:.1f} W" for w in left) + " |")
    return "\n".join(out) + "\n"


def fill(text, table):
    head, rest = text.split(START)
    return head + START + table + END + rest.split(END)[1]


if __name__ == "__main__":
    before = DOC.read_text(encoding="utf-8")
    after = fill(before, render(read()))
    a, b = "<!-- cases:start -->\n", "<!-- cases:end -->\n"
    after = after.split(a)[0] + a + render_cases(read(CASES)) + b + after.split(b)[1]
    if "--check" in sys.argv:
        if before != after:
            sys.exit("docs/hardware/power.md is out of date: run python3 tools/hw_budget.py")
        print("Power budget OK")
    else:
        DOC.write_text(after, encoding="utf-8")
        print(render_cases(read(CASES)))
