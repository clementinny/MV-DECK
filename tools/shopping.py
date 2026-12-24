"""Write the shopping list from the parts list, the owner's stock and the shop's data. `--check` compares instead.

Sources: hardware/bom.csv, sourcing.csv (shop codes read on CHECKED), extras.csv (what is on no board) and owned.csv.
"""
import csv
import io
import math
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HW, DOC = ROOT / "hardware", ROOT / "docs/hardware/shopping-list.md"
OUT = HW / "shopping-list.csv"
ORDER = HW / "lcsc-order.csv"
CHECKED = "2026-12-23"
START, END = "<!-- list:start -->\n", "<!-- list:end -->\n"
BUILD = ("MAIN", "PSU", "DMM", "PWR")  # MVZ-RF is not ordered for the first prototype
FIELDS = ["priority", "shop", "group", "part", "maker", "what", "package", "need", "buy", "state", "fitted_by", "used_on", "lcsc", "unit_usd", "search_1688", "note"]
STATES = {"have": "You have it", "ordered": "Ordered", "cart": "In the cart", "confirm": "Check yours first", "buy": "Buy"}


def read(name):
    with (HW / name).open(encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream))


def group(code, footprint):
    if re.match(r"JST|Pin|Terminal|USB_C|SMA_", footprint):
        return "connectors"
    if re.match(r"RT0603|ARG|REF30|WSL|OPA2333|TLV431", code):
        return "precision"
    if re.match(r"Fuse|D_SM|L_|VSON-8_3|Relay", footprint):
        return "power and protection"
    if re.match(r"RC|CL|GRM|CC0[68]0", code):
        return "common"
    return "chips and small parts"


def quantity(need, price, code, pack=1):
    """How many to buy by hand: small parts get lost, expensive ones are bought as needed. LCSC sells in packs."""
    if re.match(r"RC|RT|CL|GRM|CC0[68]0|ARG", code):
        n = max(20, math.ceil(need * 1.2 / 10) * 10)
    elif price < 1:
        n = need + max(1, round(need / 4))
    else:
        n = need + (price < 2.5)
    return math.ceil(n / pack) * pack


def rows():
    sourcing = {r["mpn"]: r for r in read("sourcing.csv")}
    bom = read("bom.csv")
    odd = sourcing.keys() ^ {r["MPN"] for r in bom}
    if odd:
        raise SystemExit(f"hardware/sourcing.csv and hardware/bom.csv differ: {sorted(odd)}")
    out = []
    for r in bom:
        s, need = sourcing[r["MPN"]], sum(int(r[b]) for b in BUILD)
        used = " ".join(f"{b}:{r[b]}" for b in BUILD if r[b] != "0")
        optional = not need
        price = float(s["price_usd"])
        buy = 0 if optional or s["state"] in ("have", "ordered") else 0 if s["fit"] == "factory" else 2 if s["state"] == "cart" else quantity(need, price, r["MPN"], int(s["min_qty"]))
        out.append(dict(zip(FIELDS, (
            "later" if optional else 1 if r["MAIN"] != "0" or r["PWR"] != "0" else 2, "factory" if s["fit"] == "factory" else "Superbuy" if s["state"] == "cart" else "LCSC", group(r["MPN"], r["Footprint"]), r["MPN"], r["Manufacturer"],
            s["what"], r["Footprint"], need, buy, "MVZ-RF only" if optional else STATES[s["state"]], s["fit"], used or "RF", s["lcsc"],
            s["price_usd"], s["search_1688"], s["note"]))))
    for r in (x for x in read("extras.csv") if int(x["buy"])):
        out.append(dict(zip(FIELDS, (int(r["priority"]), r["shop"], "cables and walls", r["item"], "", r["spec"], "", int(r["need"]), int(r["buy"]), "Buy", "hand", "case", r["lcsc"], "",
                                     r["search_1688"], r["note"]))))
    return out


def text(table):
    out = io.StringIO()
    w = csv.DictWriter(out, FIELDS, lineterminator="\n")
    w.writeheader(), w.writerows(table)
    return out.getvalue()


def order(table):
    """What goes into the LCSC cart, in the form its BOM tool reads."""
    out = io.StringIO()
    w = csv.writer(out, lineterminator="\n")
    w.writerow(["LCSC Part Number", "Quantity", "Description"])
    w.writerows([r["lcsc"], r["buy"], r["part"]] for r in table if r["shop"] == "LCSC" and r["buy"])
    return out.getvalue()


def lines(table, head, cells):
    return [f"| {' | '.join(head)} |", "|" + " --- |" * len(head), *(f"| {' | '.join(str(c) for c in cells(r))} |" for r in table), ""]


def render(table):
    out = ["## Superbuy", ""]
    for title, use in (("Take out of the cart", "remove"), ("Ordered on 23 December 2026", "buy")):
        items = [r for r in read("owned.csv") if r["use"] == use]
        if items:
            out += [f"### {title}", "", *lines(items, ("Item", "Quantity", "Why or where"),
                                           lambda r: (r["item"], r["quantity"], ". ".join(filter(None, (r["where"], r["note"])))))]
    wall = sorted((r for r in table if r["shop"] == "Superbuy" and r["group"] == "cables and walls"), key=lambda r: (r["priority"], r["part"]))
    out += ["### Still to add to the Superbuy cart", "", *lines(wall, ("Part", "Exact kind", "Need", "Buy", "1688 search", "Note"),
                                                       lambda r: tuple(r[k] for k in ("part", "what", "need", "buy", "search_1688", "note")))]
    out += ["## LCSC", "", "Everything below goes into one order there. [`lcsc-order.csv`](../../hardware/lcsc-order.csv) can be loaded into its BOM tool. **Order after the independent review.**", ""]
    buy = [r for r in table if r["buy"] and r["shop"] == "LCSC"]
    titles = {"power and protection": "Power and protection: buy exactly these", "precision": "Precision: buy exactly these",
             "chips and small parts": "Chips and small parts to solder by hand", "connectors": "Connectors",
             "common": "Common resistors and capacitors", "cables and walls": "Fuses, housings and contacts for the cables"}
    for key, title in titles.items():
        part = sorted((r for r in buy if r["group"] == key), key=lambda r: (r["priority"], r["part"]))
        out += [f"### {title}", "", *lines(part, ("Priority", "Part", "What", "Need", "Buy", "LCSC", "Note"),
                                           lambda r: tuple(r[k] or "" for k in ("priority", "part", "what", "need", "buy", "lcsc", "note")))]
    factory = [r for r in table if r["fitted_by"] == "factory" and r["need"]]
    out += ["### Fitted by the board factory", "", "The factory takes these from its own stock. **Do not buy them yourself.**", "",
            *lines(factory, ("Part", "What", "On each set", "LCSC", "Note"), lambda r: (r["part"], r["what"], r["need"], r["lcsc"], r["note"]))]
    hand = sum(float(r["unit_usd"]) * r["buy"] for r in buy if r["unit_usd"])
    fab = sum(float(r["unit_usd"]) * r["need"] for r in factory)
    out += [f"At the shop's prices of {CHECKED}, the electronic parts to buy cost about **{hand:.0f} US dollars**, and the factory's parts about **{fab:.0f} dollars for each set**. "
            "Boards, assembly fees, delivery, taxes, cables and wall parts are not included.", ""]
    return "\n".join(out)


if __name__ == "__main__":
    table = rows()
    new, before = text(table), DOC.read_text(encoding="utf-8")
    head, rest = before.split(START)
    after = head + START + render(table) + END + rest.split(END)[1]
    if "--check" in sys.argv:
        if before != after or OUT.read_text(encoding="utf-8") != new or ORDER.read_text(encoding="utf-8") != order(table):
            sys.exit("The shopping list is out of date: run python3 tools/shopping.py")
    else:
        OUT.write_text(new, encoding="utf-8"), ORDER.write_text(order(table), encoding="utf-8"), DOC.write_text(after, encoding="utf-8")
    print(f"Shopping list OK | {len(table)} lines, {sum(1 for r in table if r['buy'])} to buy")
