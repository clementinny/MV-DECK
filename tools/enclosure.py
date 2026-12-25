"""Check the proposed arrangement inside the case and draw it.

    python3 tools/enclosure.py          check, and write the drawing and the table in docs/hardware/mechanics.md
    python3 tools/enclosure.py --check  only check, and compare the written files

x runs right and y down, seen from the front. z runs from the back wall to the front. All in millimetres, inside the case.
"""
import csv
import re
import sys
from itertools import combinations
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LAYOUT, SVG, DOC = (ROOT / p for p in ("hardware/mechanics/layout.csv", "hardware/mechanics/layout.svg", "docs/hardware/mechanics.md"))
INSIDE, WALL, GAP = (262, 150, 68), 3, 1.5   # clear size, wall thickness, smallest distance between two items
BOARDS = {"MVZ-PWR": "pwr/mvz-pwr", "MVZ-PSU": "psu/mvz-psu", "MVZ-DMM": "dmm/mvz-dmm", "MVZ-MAIN": "p04/mvz-main"}
START, END = "<!-- layout:start -->\n", "<!-- layout:end -->\n"
FILLS = {"drawn": "#9FC4B4", "drawing": "#9FC4B4", "estimate": "#DFE1DB"}


def items(path=LAYOUT):
    with path.open(encoding="utf-8", newline="") as stream:
        rows = list(csv.DictReader(stream))
    for r in rows:
        r["at"] = tuple(float(r[k]) for k in "xyz")
        r["size"] = tuple(float(r[k]) for k in ("width", "height", "depth"))
    return rows


def outline(name):
    """Width and height of a board, read from its KiCad file."""
    text = (ROOT / f"hardware/{BOARDS[name]}.kicad_pcb").read_text(encoding="utf-8")
    points = []
    for shape in re.split(r"\n\t\(", text):
        if shape.startswith("gr_line") and "Edge.Cuts" in shape:
            points += [tuple(map(float, p)) for p in re.findall(r"\((?:start|end) ([-\d.]+) ([-\d.]+)\)", shape)]
    xs, ys = zip(*points)
    return max(xs) - min(xs), max(ys) - min(ys)


def problems(rows):
    out = []
    for r in rows:
        if any(a < 0 or a + s > limit for a, s, limit in zip(r["at"], r["size"], INSIDE)):
            out.append(f"{r['name']} does not fit in the case")
        if r["name"] in BOARDS and any(abs(a - b) > 0.01 for a, b in zip(outline(r["name"]), r["size"])):
            out.append(f"{r['name']} differs from its KiCad outline {outline(r['name'])}")
    for a, b in combinations(rows, 2):
        if all(a["at"][k] < b["at"][k] + b["size"][k] + GAP and b["at"][k] < a["at"][k] + a["size"][k] + GAP for k in range(3)):
            out.append(f"{a['name']} and {b['name']} are closer than {GAP} mm")
    return out


def forgotten(rows, modules=None, cables=None):
    """Every part of modules.csv needs a place, and every connector of the boards a part. So nothing can be left out unnoticed."""
    def read(name):
        with (ROOT / "hardware" / name).open(encoding="utf-8", newline="") as stream:
            return list(csv.DictReader(stream))
    modules, cables = modules or read("modules.csv"), cables or read("cables.csv")
    names, used, out = {r["name"] for r in rows}, set(), []
    for m in modules:
        kind, _, why = m["place"].partition(": ")
        if m["place"] in names:
            used.add(m["place"])
        elif kind == "wall" and why not in ("left", "right", "top", "bottom", "back", "front") or kind == "outside" and not why or kind not in ("wall", "outside"):
            out.append(f"{m['item']} has no place: {m['place']!r}")
    lone = {n for n in names - used if n not in BOARDS and not n.startswith("Lights")}
    out += [f"{n} is in the case but not in modules.csv" for n in sorted(lone)]
    said = " ".join(m["connects"] for m in modules)
    for c in cables:
        own = c["other_end"].split()[0] in ("MAIN", "PWR", "PSU", "DMM", "RF")
        if not own and c["board"] != "RF" and not re.search(rf"\b{c['connector']}\b", said):
            out.append(f"{c['board']} {c['connector']} ({c['name']}) has no part")
    return sorted(set(out))


def surface():
    w, h, d = (v + 2 * WALL for v in INSIDE)
    return 2 * (w * h + w * d + h * d) / 1e6


def warmer(watts, factor):
    """Degrees above the surroundings for a closed case that loses `factor` W per square metre and degree."""
    return watts / surface() / factor


def draw(rows):
    s, w, h, d = 2, *INSIDE
    views = [("Rear level, against the back wall", "rear"), ("Middle level", "middle"), ("Front", "front")]
    high = len(views) * (h + 24) + d + 40
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {(w + 30) * s:g} {high * s:g}" font-family="sans-serif" font-size="8">',
           '<rect width="100%" height="100%" fill="#131718"/>']

    def box(x, y, bw, bh, label, fill, stroke="#131718"):
        out.append(f'<rect x="{x * s:g}" y="{y * s:g}" width="{bw * s:g}" height="{bh * s:g}" fill="{fill}" stroke="{stroke}"/>')
        small = min(8, bw * s / max(map(len, label), default=1) * 1.45)
        if small < 4 or bh < 6:  # a thin strip carries no text
            return
        out.extend(f'<text x="{(x + bw / 2) * s:g}" y="{(y + bh / 2) * s + (small + 1) * (i - (len(label) - 1) / 2) + small * .37:g}" font-size="{small:.3g}" text-anchor="middle" fill="#131718">{t}</text>'
                   for i, t in enumerate(label))

    def title(text, y):
        out.append(f'<text x="30" y="{y * s:g}" font-size="12" fill="#DFE1DB">{text}</text>')

    top = 18
    for text, level in views:
        title(text, top - 4)
        box(15, top, w, h, [], "none", "#DFE1DB")
        for r in rows:
            if r["level"] == level:
                (x, y, _), (bw, bh, _) = r["at"], r["size"]
                name = r["name"].split(" and ") if len(r["name"]) > 22 else [r["name"]]
                size = [f"{bw:g} × {bh:g}"] if bh > 14 else []
                box(15 + x, top + y, bw, bh, [*name, *size], FILLS[r["basis"]])
        top += h + 24
    title("From below: the back wall is at the bottom", top - 4)
    box(15, top, w, d, [], "none", "#DFE1DB")
    for r in sorted((r for r in rows if not r["name"].startswith("Lights")), key=lambda r: r["at"][1]):
        (x, _, z), (bw, _, bd) = r["at"], r["size"]
        box(15 + x, top + d - z - bd, bw, bd, [re.split(",| and ", r["name"])[0]], FILLS[r["basis"]])
    out.append(f'<text x="30" y="{(top + d + 12) * s:g}" fill="#DFE1DB">Green: size from a drawing. Light: estimate, measure the part first. Millimetres.</text></svg>')
    return "\n".join(out) + "\n"


def table(rows):
    out = ["| Item | Level | Size, mm | Place x, y, z | Basis | Note |", "| --- | --- | --- | --- | --- | --- |"]
    for r in rows:
        out.append(f"| {r['name']} | {r['level']} | {' × '.join(f'{v:g}' for v in r['size'])} | {', '.join(f'{v:g}' for v in r['at'])} | {r['basis']} | {r['note']} |")
    full = [v + 2 * WALL for v in INSIDE]
    from tools.hw_budget import read, totals
    out += ["", f"Outside, with {WALL} mm walls: **{full[0]} × {full[1]} × {full[2]} mm**, {surface():.3f} m².", "",
            "| Heat in a closed case | Power | Warmer inside |", "| --- | ---: | ---: |"]
    for name, column in (("Typical load", "typical_a"), ("Everything at its largest", "max_a")):
        heat = totals(read(), column)[4]
        out.append(f"| {name} | {heat:.1f} W | {warmer(heat, 10):.0f} to {warmer(heat, 8):.0f} °C |")
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    sys.path.insert(0, str(ROOT))
    rows = items()
    if found := problems(rows) + forgotten(rows):
        sys.exit("\n".join(found))
    text = DOC.read_text(encoding="utf-8")
    head, rest = text.split(START)
    new = {DOC: head + START + table(rows) + END + rest.split(END)[1], SVG: draw(rows)}
    if "--check" in sys.argv:
        if stale := [p.name for p, t in new.items() if not p.exists() or p.read_text(encoding="utf-8") != t]:
            sys.exit(f"Out of date: {', '.join(stale)}. Run python3 tools/enclosure.py")
    else:
        for p, t in new.items():
            p.write_text(t, encoding="utf-8")
    print(f"Case OK | {len(rows)} items | {' x '.join(str(v + 2 * WALL) for v in INSIDE)} mm outside")
