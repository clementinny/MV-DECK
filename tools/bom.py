"""Join the parts lists of the five boards in hardware/bom.csv. `--check` compares instead of writing."""
import csv
import io
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "hardware/bom.csv"
BOARDS = {"MAIN": "p04", "PSU": "psu", "DMM": "dmm", "PWR": "pwr", "RF": "rf"}


def merged():
    parts = {}
    for board, folder in BOARDS.items():
        with (ROOT / f"hardware/{folder}/bom.csv").open(encoding="utf-8", newline="") as stream:
            for r in csv.DictReader(stream):
                if not r["MPN"]:
                    raise SystemExit(f"{board} {r['Refs']}: no part code")
                p = parts.setdefault(r["MPN"], {"Manufacturer": r["Manufacturer"], "Footprint": r["Footprint"], "Values": [], "Refs": [], **dict.fromkeys(BOARDS, 0)})
                if (p["Manufacturer"], p["Footprint"]) != (r["Manufacturer"], r["Footprint"]):
                    raise SystemExit(f"{r['MPN']} has two makers or two footprints")
                p[board] += int(r["Qty"])
                p["Refs"].append(f"{board}: {r['Refs']}")
                if r["Value"] not in p["Values"]:
                    p["Values"].append(r["Value"])
    return parts


def text():
    out = io.StringIO()
    w = csv.writer(out, lineterminator="\n")
    w.writerow(["MPN", "Manufacturer", "Description", "Footprint", *BOARDS, "Total", "References"])
    # Connectors carry the name of their cable as value; the table names their type instead.
    for code, p in sorted(merged().items(), key=lambda t: (t[1]["Footprint"].split(":")[0], t[0])):
        what = "Connector" if re.match("Connector|TerminalBlock", p["Footprint"]) else " / ".join(p["Values"])
        counts = [p[b] for b in BOARDS]
        w.writerow([code, p["Manufacturer"], what, p["Footprint"].split(":")[-1], *counts, sum(counts), "; ".join(p["Refs"])])
    return out.getvalue()


if __name__ == "__main__":
    new = text()
    if "--check" in sys.argv:
        if OUT.read_text(encoding="utf-8") != new:
            sys.exit("hardware/bom.csv is out of date: run python3 tools/bom.py")
    else:
        OUT.write_text(new, encoding="utf-8")
    print(f"Parts OK | {new.count(chr(10)) - 1} codes on {len(BOARDS)} boards")
