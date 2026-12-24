"""Limits from the makers' data sheets that a rule check cannot know: pin voltages, and capacitors a regulator needs.

Every chip pin on a rail in RAILS must have a limit in PINS, so a new chip on a higher rail cannot be forgotten.
"""
import re
from collections import defaultdict

from sexp import find, find_all

# The highest voltage each rail can reach, in volts. USB-C asks for 15 V at most. SYS: the main switch opens at 10 V.
RAILS = {
    "pwr": {"USB_VBUS": 16, "VIN": 16, "PMID": 16, "SYS": 10, "VSW": 10, "VBAT": 9, "BATP": 9, "VPROT": 9, "VPACK": 9, "VPACK_F": 9,
            "INP": 9, "INN": 9, "MONV": 9, "MON2": 9},
    "psu": {"VBAT_F": 10, "VPOW": 13, "VCONV": 13, "VMID": 13, "VSW": 13, "VSH": 13, "VOUT": 13, "VSNS": 13, "INP": 13, "INN": 13},
}
# Absolute maximum per pin, in volts to ground. For transistors: drain to source.
PINS = {
    "BQ25798": {"VBUS": 30, "VAC1": 30, "VAC2": 30, "PMID": 30, "SYS": 23, "BAT": 20, "BATP": 20},
    "BQ29209": {"VDD": 16, "VC2": 16},
    "CSD17578Q3A": {"D": 30, "S": 30},
    "CSD25402Q3A": {"D": 20, "S": 20},
    "INA226": {"Vbus": 40, "Vin+": 40, "Vin-": 40},
    "LM5050": {"IN": 100, "OUT": 100, "VS": 100, "OFF": 7},
    "TPS16630": {"IN": 67, "P_IN": 67, "OUT": 67, "UVLO": 67, "~{SHDN}": 5.5},
    "TPS25730": {"VBUS_IN": 28, "VBUS": 28, "PPHV": 28, "VIN_3V3": 4},
    "TPS55289": {"VIN": 35, "VOUT": 25, "ISP": 25, "ISN": 25, "EN/UVLO": 20},
    "TPS56637": {"VIN": 32, "EN": 6, "MODE": 6, "PG": 6},
    "TPS70933": {"IN": 32, "EN": 7},
    "TPSI3050": {"VSSS": 5000},  # isolated side, rated to the primary side in its insulation table
}
# Capacitors in microfarads, by their printed value: chip, pin, least, most.
CAPS = [
    ("BQ25798", "REGN", 4.7, None), ("BQ25798", "PMID", 30, None), ("BQ25798", "SYS", 50, None), ("BQ25798", "BAT", 20, None),
    ("LM7705", "CRES", 22, None), ("LM7705", "VOUT", 22, None), ("REF3030", "OUT", 1, 10), ("TLV75533", "IN", 1, None), ("TLV75533", "OUT", 1, 200),
    ("TPS25730", "LDO_3V3", 5.5, 25), ("TPS25730", "LDO_1V5", 5, 12), ("TPS25730", "PPHV", 47, 100), ("TPS25730", "VBUS", 1, 11),
    ("TPS55289", "VCC", 4.7, None), ("TPS55289", "VIN", 22, None), ("TPS55289", "VOUT", 40, 1000),
    ("TPS70933", "IN", .1, None), ("TPS70933", "OUT", 2.2, 47), ("TPSI3050", "VDDP", .22, None), ("UCC12040", "VINP", 10, None), ("UCC12040", "VISO", 10, None),
]
UNIT = {"u": 1, "n": 1e-3, "p": 1e-6}


def farads(value):
    """Printed capacitor value in microfarads: 4.7u, 5n6. None when it is still open."""
    m = re.match(r"(\d+)([unp.])(\d*)([unp]?)", value)
    if not m:
        return None
    whole, mark, part, unit = m.groups()
    return float(f"{whole}.{part or 0}") * UNIT[unit if mark == "." else mark]


def problems(board, tree):
    """Compare a KiCad netlist with the tables. Returns one line for each problem."""
    value = {find(c, "ref")[1]: find(c, "value")[1] for c in find_all(find(tree, "components"), "comp")}
    pins, caps, bad = [], defaultdict(float), []
    for net in find_all(find(tree, "nets"), "net"):
        name = find(net, "name")[1].lstrip("/")
        for n in find_all(net, "node"):
            ref, function = find(n, "ref")[1], (find(n, "pinfunction") or ["", ""])[1]
            if re.fullmatch(r"[UQ]\d+", ref):
                pins.append((ref, re.sub(r"_\d+$", "", function), name))
            elif re.fullmatch(r"C\d+", ref):
                caps[name] += farads(value[ref]) or 0
    known = lambda ref: next((p for p in PINS if value[ref].startswith(p)), None)
    for ref, pin, net in pins:
        volts = RAILS.get(board, {}).get(net)
        if volts is None:
            continue
        limit = PINS.get(known(ref), {}).get(pin)
        if limit is None:
            bad.append(f"{ref} {value[ref]} pin {pin} is on {net}, up to {volts} V, and has no limit in ratings.py")
        elif limit < volts:
            bad.append(f"{ref} {value[ref]} pin {pin} takes {limit} V at most, and {net} reaches {volts} V")
    for part, pin, least, most in CAPS:
        for ref, net in sorted({(r, n) for r, p, n in pins if p == pin and value[r].startswith(part)}):
            total = round(caps[net], 6)
            if total < least or most and total > most:
                bad.append(f"{ref} {value[ref]} pin {pin} has {total:g} uF, and needs {least:g}{f' to {most:g}' if most else ' or more'}")
    return bad
