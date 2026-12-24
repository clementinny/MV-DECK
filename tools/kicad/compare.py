"""Check that KiCad reads the same connections that the script meant to draw, and that they keep to the data sheets' limits."""
import importlib
import sys
from collections import defaultdict

from ratings import problems
from sexp import find, find_all, parse

meant = importlib.import_module(sys.argv[1]).build().netlist
tree = parse(open(sys.argv[2], encoding="utf-8").read())
read = defaultdict(set)
for net in find_all(find(tree, "nets"), "net"):
    pins = {(find(n, "ref")[1], find(n, "pin")[1]) for n in find_all(net, "node")}
    read[find(net, "name")[1].lstrip("/")] |= pins
meant = {n: p for n, p in meant.items() if not n.startswith("NC:")}
real = {n: p for n, p in read.items() if not n.startswith("unconnected-")}
bad = [f"{n}: meant {sorted(meant.get(n, []))}, KiCad reads {sorted(real.get(n, []))}"
       for n in sorted(set(meant) | set(real)) if meant.get(n) != real.get(n)]
print("\n".join(bad) or f"Netlist OK | {len(meant)} nets | {sum(map(len, meant.values()))} connected pins")
over = problems(sys.argv[1], tree)
print("\n".join(over) or "Pin voltages and regulator capacitors OK")
sys.exit(bool(bad or over))
