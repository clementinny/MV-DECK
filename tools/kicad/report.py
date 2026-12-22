"""Summarise an ERC or DRC report from kicad-cli and fail on any error."""
import json
import sys

data = json.load(open(sys.argv[1], encoding="utf-8"))
found = [(v, s["path"]) for s in data.get("sheets", []) for v in s["violations"]]
found += [(v, k) for k in ("violations", "unconnected_items", "schematic_parity") for v in data.get(k, [])]
errors = 0
for v, where in found:
    errors += v["severity"] == "error"
    print(f"{v['severity']}: {v['type']} in {where}: {v['description']}")
    for item in v["items"]:
        print(f"    {item['description']}")
print(f"{errors} errors, {len(found) - errors} warnings")
sys.exit(bool(errors))
