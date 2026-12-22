"""Write KiCad 9 schematics from Python tables.

Every pin is given a net by number or by name, or is marked unconnected with NC.
Anything left out raises an error, so a forgotten pin cannot pass silently.
The result is an ordinary KiCad project that can be edited by hand afterwards.
"""
import copy
import os
import uuid
from collections import defaultdict
from pathlib import Path

from sexp import Q, dump, find, find_all, parse

GROUNDS = ("GND", "GNDA")
SYMBOLS = Path(os.environ.get("KICAD_SYMBOLS", "/usr/share/kicad/symbols"))
SPACE = uuid.UUID("6f3f1c52-52a1-4e0b-9a39-6d3d6b0b5a01")
G = 1.27
NC = None


def uid(*parts):
    return Q(str(uuid.uuid5(SPACE, "/".join(map(str, parts)))))


class Library:
    def __init__(self, extra=()):
        self.paths = {p.stem: p for p in SYMBOLS.glob("*.kicad_sym")}
        self.paths.update({Path(p).stem: Path(p) for p in extra})
        self.files, self.cache = {}, {}

    def raw(self, lib, name):
        if lib not in self.files:
            tree = parse(self.paths[lib].read_text(encoding="utf-8"))
            self.files[lib] = {s[1]: s for s in find_all(tree, "symbol")}
        return self.files[lib][name]

    def get(self, lib_id):
        """Return the symbol with inheritance resolved, renamed for embedding."""
        if lib_id in self.cache:
            return self.cache[lib_id]
        lib, name = lib_id.split(":")
        node = copy.deepcopy(self.raw(lib, name))
        base = find(node, "extends")
        if base:
            parent = copy.deepcopy(self.raw(lib, base[1]))
            while find(parent, "extends"):
                grand = copy.deepcopy(self.raw(lib, find(parent, "extends")[1]))
                parent = self.merge(grand, parent)
            node = self.merge(parent, node)
        old = node[1]
        for unit in find_all(node, "symbol"):
            unit[1] = Q(name + unit[1][len(unit[1].rsplit("_", 2)[0]):])
        node[1] = Q(lib_id)
        del old
        self.cache[lib_id] = node
        return node

    @staticmethod
    def merge(parent, child):
        out = [parent[0], child[1]]
        own = {p[1]: p for p in find_all(child, "property")}
        for item in parent[2:]:
            if isinstance(item, list) and item[0] == "property":
                mine = own.pop(item[1], item)
                # KiCad keeps the parent's text where the derived symbol leaves it empty.
                out.append(mine if mine[2] else [mine[0], mine[1], item[2], *mine[3:]])
            else:
                out.append(item)
        at = next(i for i, x in enumerate(out) if isinstance(x, list) and x[0] == "symbol")
        return out[:at] + list(own.values()) + out[at:]

    def pins(self, lib_id, unit):
        """List (number, name, type, x, y, angle) for one unit."""
        out = []
        for part in find_all(self.get(lib_id), "symbol"):
            u, style = part[1].rsplit("_", 2)[1:]
            if int(u) not in (0, unit) or int(style) not in (0, 1):
                continue
            for pin in find_all(part, "pin"):
                at = find(pin, "at")
                out.append((find(pin, "number")[1], find(pin, "name")[1], pin[1],
                            float(at[1]), float(at[2]), int(float(at[3])) if len(at) > 3 else 0))
        return out

    def field(self, lib_id, name):
        for p in find_all(self.get(lib_id), "property"):
            if p[1] == name:
                return p[2]
        return ""


def turn(x, y, rot):
    for _ in range(rot // 90 % 4):
        x, y = -y, x
    return x, y


def font(size=1.27, justify=None, hide=False, bold=False):
    f = ["font", ["size", float(size), float(size)]]
    if bold:
        f.append(["bold", "yes"])
    out = ["effects", f]
    if justify:
        out.append(["justify", *justify.split()])
    if hide:
        out.append(["hide", "yes"])
    return out


class Sheet:
    def __init__(self, project, name, title, paper=("User", 420.0, 325.0)):
        self.p, self.name, self.title, self.paper = project, name, title, paper
        self.items, self.labels, self.used, self.lines = [], [], set(), []
        self.uuid = uid(project.name, name)
        self.count = defaultdict(int)

    def next(self, kind):
        self.count[kind] += 1
        return uid(self.p.name, self.name, kind, self.count[kind])

    def text(self, x, y, value, size=1.27, bold=False):
        self.items.append(["text", Q(value), ["exclude_from_sim", "no"], ["at", float(x), float(y), 0],
                           font(size, "left top", bold=bold), ["uuid", self.next("text")]])

    def box(self, x, y, w, h, title, note=""):
        self.items.append(["rectangle", ["start", float(x), float(y)], ["end", float(x + w), float(y + h)],
                           ["stroke", ["width", 0.15], ["type", "dash"]], ["fill", ["type", "none"]],
                           ["uuid", self.next("box")]])
        self.text(x + 2, y + 2, title, 2.0, True)
        if note:
            self.text(x + 2, y + 6.5, note, 1.27)

    def segment(self, net, a, b, what):
        """Refuse a wire that touches one of another net: KiCad would join them silently."""
        (ax, bx), (ay, by) = sorted((a[0], b[0])), sorted((a[1], b[1]))
        for other, cx, dx, cy, dy, who in self.lines:
            if other != net and ax <= dx + .01 and cx <= bx + .01 and ay <= dy + .01 and cy <= by + .01:
                raise ValueError(f"{self.name}: {what} ({net}) touches {who} ({other}) near {a}")
        self.lines.append((net, ax, bx, ay, by, what))

    def wire(self, a, b):
        self.items.append(["wire", ["pts", ["xy", float(a[0]), float(a[1])], ["xy", float(b[0]), float(b[1])]],
                           ["stroke", ["width", 0.0], ["type", "default"]], ["uuid", self.next("wire")]])

    def part(self, lib_id, ref, value, at, nets, rot=0, unit=1, fp="", mpn="", maker="", note="",
             stub=2.54, dnp=False, bom=True, label_at=None):
        p, lib = self.p, self.p.lib
        x0, y0 = round(at[0] / G) * G, round(at[1] / G) * G
        pins = lib.pins(lib_id, unit)
        by_name = defaultdict(list)
        for num, name, *_ in pins:
            by_name[name].append(num)
        want = {}
        for key, net in nets.items():
            hits = [key] if any(key == q[0] for q in pins) else by_name.get(key, [])
            if not hits:
                raise ValueError(f"{ref}: no pin {key}; has {[(q[0], q[1]) for q in pins]}")
            for num in hits:
                want[num] = net
        spots = {}
        xs, ys = [x0], [y0]
        for num, name, kind, px, py, ang in pins:
            if num not in want:
                if kind == "no_connect":
                    want[num] = NC
                else:
                    raise ValueError(f"{ref}: pin {num} {name} has no net")
            dx, dy = turn(px, py, rot)
            x, y = round(x0 + dx, 4), round(y0 - dy, 4)
            xs.append(x), ys.append(y)
            out = (ang + rot + 180) % 360
            net = want[num]
            p.netlist[net if net is not NC else f"NC:{ref}.{num}"].add((ref, num))
            if (x, y) in spots:
                if spots[x, y] != net:
                    raise ValueError(f"{ref}: stacked pins at {x},{y} on different nets")
                continue
            spots[x, y] = net
            if (x, y) in self.used:
                raise ValueError(f"{self.name}: {ref} pin {num} overlaps another part at {x},{y}")
            self.used.add((x, y))
            if net is NC:
                self.items.append(["no_connect", ["at", x, y], ["uuid", self.next("nc")]])
                continue
            ux, uy = {0: (1, 0), 90: (0, -1), 180: (-1, 0), 270: (0, 1)}[out]
            end = round(x + ux * stub, 4), round(y + uy * stub, 4)
            if stub:
                self.wire((x, y), end)
            self.segment(net, (x, y), end, f"{ref} pin {num}")
            if net in GROUNDS or (net in p.power and out in (90, 270)):
                self.power(net, end, out)
            else:
                self.labels.append((net, end, out))
        inst = ["symbol", ["lib_id", Q(lib_id)], ["at", x0, y0, rot % 360], ["unit", unit],
                ["exclude_from_sim", "no"], ["in_bom", "yes" if bom else "no"],
                ["on_board", "yes"], ["dnp", "yes" if dnp else "no"], ["uuid", uid(p.name, ref, unit)]]
        small = len(pins) <= 2
        if label_at:
            rx, ry, just = label_at
            rx, ry = x0 + rx, y0 + ry
        elif small and rot % 180:
            rx, ry, just = x0, y0 - 5.4, None
        elif small:
            rx, ry, just = x0 + 2.2, y0 - 1.3, "left"
        else:
            rx, ry, just = min(xs) + 1.0, min(ys) - 6.4, "left"
        vy = ry + (2.0 if not (small and rot % 180) else 2.0)
        fields = [("Reference", ref, rx, ry, False), ("Value", value, rx, vy, False),
                  ("Footprint", fp or lib.field(lib_id, "Footprint"), x0, y0, True),
                  ("Datasheet", lib.field(lib_id, "Datasheet") or "~", x0, y0, True),
                  ("Description", lib.field(lib_id, "Description"), x0, y0, True)]
        extra = [("MPN", mpn), ("Manufacturer", maker), ("Note", note)]
        fields += [(k, v, x0, y0, True) for k, v in extra if v]
        for key, val, fx, fy, hide in fields:
            # A rotated symbol rotates its fields too, so turn them back.
            inst.append(["property", Q(key), Q(val), ["at", round(fx, 2), round(fy, 2), 90 if rot % 180 else 0],
                         font(1.27, None if hide else just, hide)])
        for num, *_ in pins:
            inst.append(["pin", Q(num), ["uuid", uid(p.name, ref, unit, num)]])
        inst.append(["instances", ["project", Q(p.name),
                     ["path", Q(f"/{p.root_uuid}/{uid(p.name, 'sheet', self.name)}"),
                      ["reference", Q(ref)], ["unit", unit]]]])
        self.items.append(inst)
        p.use(lib_id)
        key = (ref, unit)
        if key in p.refs:
            raise ValueError(f"Reference {ref} unit {unit} used twice")
        p.refs[key] = dict(ref=ref, value=value, fp=fields[2][1], mpn=mpn, maker=maker, note=note,
                           dnp=dnp, bom=bom, sheet=self.name)

    def power(self, net, at, out, flag=False):
        p = self.p
        lib_id = "power:PWR_FLAG" if flag else (f"power:{net}" if net in GROUNDS else "power:+3V3")
        # GND points down and rails point up in the library; turn them to follow the pin.
        rot = ({270: 0, 0: 90, 90: 180, 180: 270} if net in GROUNDS else {90: 0, 180: 90, 270: 180, 0: 270})[out]
        p.power_count += 1
        ref = f"#{'FLG' if flag else 'PWR'}{p.power_count:03d}"
        ux, uy = {0: (1, 0), 90: (0, -1), 180: (-1, 0), 270: (0, 1)}[out]
        reach = 3.6
        tx, ty = at[0] + ux * reach, at[1] + uy * reach
        just = {0: "left", 180: "right"}.get(out)
        inst = ["symbol", ["lib_id", Q(lib_id)], ["at", at[0], at[1], rot], ["unit", 1],
                ["exclude_from_sim", "no"], ["in_bom", "yes"], ["on_board", "yes"], ["dnp", "no"],
                ["uuid", uid(p.name, ref)]]
        show = not flag and net != "GND"
        # KiCad mirrors the justification of text on a symbol turned by 180 degrees.
        if rot == 180 and just:
            just = {"left": "right", "right": "left"}[just]
        for key, val, hide in (("Reference", ref, True), ("Value", net if not flag else "PWR_FLAG", not show),
                               ("Footprint", "", True), ("Datasheet", "", True), ("Description", "", True)):
            inst.append(["property", Q(key), Q(val), ["at", round(tx, 2), round(ty, 2), 90 if rot % 180 else 0],
                         font(1.0, just if key == "Value" else None, hide)])
        inst.append(["pin", Q("1"), ["uuid", uid(p.name, ref, "1")]])
        inst.append(["instances", ["project", Q(p.name),
                     ["path", Q(f"/{p.root_uuid}/{uid(p.name, 'sheet', self.name)}"),
                      ["reference", Q(ref)], ["unit", 1]]]])
        self.items.append(inst)
        p.use(lib_id)

    def flag(self, net, at):
        """Tell ERC that a net is driven from outside the sheet, such as by a connector."""
        x, y = round(at[0] / G) * G, round(at[1] / G) * G
        self.power(net, (x, y), 90, flag=True)
        self.wire((x, y), (x, y + 2.54))
        self.segment(net, (x, y), (x, y + 2.54), f"flag on {net}")
        if net in GROUNDS or net in self.p.power:
            self.power(net, (x, round(y + 2.54, 4)), 270)
        else:
            self.labels.append((net, (x, round(y + 2.54, 4)), 270))

    def finish(self):
        out = []
        for net, (x, y), side in self.labels:
            just = {0: "left", 90: "left", 180: "right", 270: "right"}[side]
            item = ["global_label", Q(net), ["shape", "bidirectional"]]
            item += [["at", x, y, side], ["fields_autoplaced", "yes"], font(1.27, just), ["uuid", self.next("label")]]
            out.append(item)
        head = ["kicad_sch", ["version", 20250114], ["generator", Q("mvdeck_tools")],
                ["generator_version", Q("9.0")], ["uuid", self.uuid], ["paper", Q(self.paper[0]), *self.paper[1:]],
                self.p.block(self.title), self.p.embedded(self)]
        return head + self.items + out + [["embedded_fonts", "no"]]


class Project:
    def __init__(self, name, title, rev, date, power=(), extra_libs=(), notes=()):
        self.name, self.title, self.rev, self.date, self.notes = name, title, rev, date, notes
        self.power, self.lib = set(power), Library(extra_libs)
        self.root_uuid = uid(name, "root")
        self.sheets, self.netlist, self.refs = [], defaultdict(set), {}
        self.power_count, self.symbols = 0, {}
        self.current = None

    def sheet(self, name, title, paper=("User", 420.0, 325.0)):
        self.sheets.append(Sheet(self, name, title, paper))
        self.current = self.sheets[-1]
        return self.current

    def use(self, lib_id):
        self.symbols.setdefault(self.current.name, set()).add(lib_id)

    def block(self, title):
        return ["title_block", ["title", Q(f"{self.title} · {title}")], ["date", Q(self.date)],
                ["rev", Q(self.rev)], ["company", Q("MV-DECK ZERO")],
                *[["comment", i + 1, Q(n)] for i, n in enumerate(self.notes)]]

    def embedded(self, sheet):
        return ["lib_symbols", *[self.lib.get(i) for i in sorted(self.symbols.get(sheet.name, ()))]]

    def write(self, folder):
        folder = Path(folder)
        folder.mkdir(parents=True, exist_ok=True)
        for net, pins in self.netlist.items():
            if not net.startswith("NC:") and len(pins) < 2:
                raise ValueError(f"Net {net} has one pin only: {pins}")
        for s in self.sheets:
            (folder / f"{s.name}.kicad_sch").write_text(dump(s.finish()) + "\n", encoding="utf-8")
        root = ["kicad_sch", ["version", 20250114], ["generator", Q("mvdeck_tools")],
                ["generator_version", Q("9.0")], ["uuid", self.root_uuid], ["paper", Q("A4")],
                self.block("Index"), ["lib_symbols"]]
        root.append(["text", Q(f"{self.title}\nRevision {self.rev}, {self.date}\n" + "\n".join(self.notes)),
                     ["exclude_from_sim", "no"], ["at", 20.0, 20.0, 0], font(2.0, "left top"),
                     ["uuid", uid(self.name, "root", "text")]])
        for i, s in enumerate(self.sheets):
            x, y = 20.32 + (i % 3) * 88.9, 60.96 + (i // 3) * 38.1
            root.append(["sheet", ["at", x, y], ["size", 76.2, 20.32], ["exclude_from_sim", "no"],
                         ["in_bom", "yes"], ["on_board", "yes"], ["dnp", "no"],
                         ["stroke", ["width", 0.15], ["type", "solid"]], ["fill", ["color", 0, 0, 0, 0.0]],
                         ["uuid", uid(self.name, "sheet", s.name)],
                         ["property", Q("Sheetname"), Q(s.title), ["at", x, y - 0.8, 0], font(1.5, "left bottom")],
                         ["property", Q("Sheetfile"), Q(f"{s.name}.kicad_sch"), ["at", x, y + 21.2, 0],
                          font(1.27, "left top")],
                         ["instances", ["project", Q(self.name), ["path", Q(f"/{self.root_uuid}"),
                                                                    ["page", Q(str(i + 2))]]]]])
        root += [["sheet_instances", ["path", Q("/"), ["page", Q("1")]]], ["embedded_fonts", "no"]]
        (folder / f"{self.name}.kicad_sch").write_text(dump(root) + "\n", encoding="utf-8")
