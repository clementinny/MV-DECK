"""Write the manufacturing files of the four prototype boards into hardware/fab.

python3 tools/kicad/fab.py             make them again; needs KiCad 9, and its 3D models for complete pictures
python3 tools/kicad/fab.py --check     only compare with the boards they were made from
The files are for quotations and review. They do not approve a board for manufacture.
"""
import csv
import hashlib
import io
import re
import shutil
import subprocess
import sys
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FAB = ROOT / "hardware/fab"
MANIFEST = FAB / "manifest.csv"
BOARDS = {"mvz-main": "p04", "mvz-psu": "psu", "mvz-dmm": "dmm", "mvz-pwr": "pwr"}
LAYERS = "F.Cu,In1.Cu,In2.Cu,B.Cu,F.Paste,F.Silkscreen,B.Silkscreen,F.Mask,B.Mask,Edge.Cuts"


def kicad(*args):
    r = subprocess.run([ROOT / "tools/kicad/kicad.sh", "kicad-cli", *map(str, args)], cwd=ROOT, capture_output=True, text=True)
    if r.returncode:
        raise SystemExit(f"kicad-cli {' '.join(map(str, args[:3]))}: {r.stdout}{r.stderr}")


def pcb(name):
    return ROOT / f"hardware/{BOARDS[name]}/{name}.kicad_pcb"


def parts(name):
    """Fitted parts of a board: reference, value, MPN."""
    out = []
    for f in re.split(r"\n\t\(footprint ", pcb(name).read_text(encoding="utf-8"))[1:]:
        p = dict(re.findall(r'\(property "([^"]+)" "([^"]*)"', f))
        flags = re.search(r"\(attr ([^)]*)\)", f)
        if p.get("MPN") and not (flags and {"dnp", "exclude_from_bom"} & set(flags[1].split())):
            out.append((p["Reference"], p["Value"], p["MPN"], re.match(r'"([^"]+)"', f)[1].split(":")[-1]))
    return out


def sourcing():
    with (ROOT / "hardware/sourcing.csv").open(encoding="utf-8", newline="") as stream:
        return {r["mpn"]: r for r in csv.DictReader(stream)}


def factory(name):
    shop = sourcing()
    return [p for p in parts(name) if shop[p[2]]["fit"] == "factory"]


def table(rows):
    out = io.StringIO()
    csv.writer(out, lineterminator="\n").writerows(rows)
    return out.getvalue()


def bom(name):
    shop, groups = sourcing(), {}
    for ref, value, mpn, footprint in factory(name):
        groups.setdefault((value, footprint, mpn), []).append(ref)
    return table([["Comment", "Designator", "Footprint", "JLCPCB Part #", "MPN"]] +
                 [[v, ",".join(refs), f, shop[m]["lcsc"], m] for (v, f, m), refs in sorted(groups.items())])


def make(name):
    work, base = ROOT / f"hardware/{BOARDS[name]}/fab-tmp", pcb(name).relative_to(ROOT)
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir()
    rel = work.relative_to(ROOT)
    kicad("pcb", "export", "gerbers", "--subtract-soldermask", "-l", LAYERS, "-o", f"{rel}/", base)
    kicad("pcb", "export", "drill", "--excellon-separate-th", "-o", f"{rel}/", base)
    kicad("pcb", "export", "pos", "--format", "csv", "--units", "mm", "--exclude-dnp", "-o", f"{rel}/pos.csv", base)
    with (work / "pos.csv").open(encoding="utf-8", newline="") as stream:
        pos = {r["Ref"]: r for r in csv.DictReader(stream)}
    (work / "pos.csv").unlink()
    with zipfile.ZipFile(FAB / f"{name}-gerber.zip", "w", zipfile.ZIP_DEFLATED) as z:
        for f in sorted(work.iterdir()):
            z.writestr(zipfile.ZipInfo(f.name, (2026, 1, 1, 0, 0, 0)), f.read_bytes(), zipfile.ZIP_DEFLATED)
    if refs := sorted(p[0] for p in factory(name)):
        (FAB / f"{name}-bom.csv").write_text(bom(name), encoding="utf-8")
        (FAB / f"{name}-cpl.csv").write_text(table([["Designator", "Mid X", "Mid Y", "Layer", "Rotation"]] + [
            [r, pos[r]["PosX"] + "mm", pos[r]["PosY"] + "mm", pos[r]["Side"].capitalize(), pos[r]["Rot"]] for r in refs]), encoding="utf-8")
    for side in ("top", "bottom"):
        kicad("pcb", "render", "--side", side, "--background", "opaque", "-w", 1400, "-h", 900, "-o", f"{rel}/{side}.png", base)
        shutil.move(work / f"{side}.png", FAB / f"{name}-{side}.png")
    shutil.rmtree(work)


def manifest():
    return table([["board", "sha256_of_kicad_pcb"]] + [[n, hashlib.sha256(pcb(n).read_bytes()).hexdigest()] for n in BOARDS])


if __name__ == "__main__":
    if "--check" in sys.argv:
        stale = [n for n in BOARDS if factory(n) and (FAB / f"{n}-bom.csv").read_text(encoding="utf-8") != bom(n)]
        if stale or MANIFEST.read_text(encoding="utf-8") != manifest():
            sys.exit(f"hardware/fab does not belong to the boards {stale or ''}: run python3 tools/kicad/fab.py")
    else:
        FAB.mkdir(exist_ok=True)
        kicad("version")
        with ThreadPoolExecutor(4) as pool:
            list(pool.map(make, BOARDS))
        MANIFEST.write_text(manifest(), encoding="utf-8")
    print(f"Manufacturing files OK | {len(BOARDS)} boards | {sum(len(factory(n)) for n in BOARDS)} parts for the factory. Not approved for manufacture")
