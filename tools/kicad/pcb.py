"""Build a KiCad board from a project's netlist and a placement. Runs with KiCad's own Python (`pcbnew`).

A board script gives positions, copper areas and hand-drawn tracks. Freerouting then connects what is left, and
`finish()` fills the copper and places the reference texts.
"""
import json
import math
import os
import xml.etree.ElementTree as ET
from pathlib import Path

import pcbnew
from pcbnew import B_Cu, F_Cu, In1_Cu, In2_Cu, VECTOR2I, FromMM

FOOTPRINTS = Path(os.environ.get("KICAD_FOOTPRINTS", "/usr/share/kicad/footprints"))
ROOT = Path(__file__).resolve().parents[2]
LAYERS = {"F": F_Cu, "1": In1_Cu, "2": In2_Cu, "B": B_Cu}


ORIGIN = 60  # mm: where the board's corner sits on the drawing sheet


def xy(x, y):
    return VECTOR2I(FromMM(float(x) + ORIGIN), FromMM(float(y) + ORIGIN))


def rules(path, classes, patterns, clearance=0.125):
    """Write net classes and limits into the project file. `classes`: name -> (clearance, track, via, drill)."""
    path = Path(path)
    data = json.loads(path.read_text(encoding="utf-8"))
    data["board"] = {"design_settings": {"rules": {
        "min_clearance": clearance, "min_track_width": 0.15, "min_via_diameter": 0.5, "min_via_annular_width": 0.1,
        "min_through_hole_diameter": 0.2, "min_hole_to_hole": 0.25, "min_hole_clearance": 0.2,
        "min_copper_edge_clearance": 0.3, "min_silk_clearance": 0.0, "min_text_height": 0.7,
        "min_text_thickness": 0.1, "solder_mask_to_copper_clearance": 0.0},
        "defaults": {"zones": {"min_clearance": 0.2}}}}
    data["net_settings"] = {"meta": {"version": 4}, "classes": [
        {"name": n, "clearance": c, "track_width": t, "via_diameter": v, "via_drill": d, "priority": k if n != "Default" else 2147483647,
         "microvia_diameter": 0.3, "microvia_drill": 0.1, "diff_pair_width": 0.2, "diff_pair_gap": 0.25,
         "diff_pair_via_gap": 0.25, "bus_width": 12, "wire_width": 6, "line_style": 0,
         "pcb_color": "rgba(0, 0, 0, 0.000)", "schematic_color": "rgba(0, 0, 0, 0.000)"}
        for k, (n, (c, t, v, d)) in enumerate(classes.items())],
        "netclass_patterns": [{"netclass": c, "pattern": n} for c, nets in patterns.items() for n in nets]}
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")


class Board:
    def __init__(self, folder, name, title, rev, date, size, comments=()):
        self.path = str(Path(folder) / f"{name}.kicad_pcb")
        self.size = size
        Path(self.path).unlink(missing_ok=True)
        pcbnew.NewBoard(self.path).Save(self.path)
        self.b = b = pcbnew.LoadBoard(self.path)
        b.SetCopperLayerCount(4)
        for layer in (In1_Cu, In2_Cu):
            b.SetLayerType(layer, pcbnew.LT_POWER)
        tb = b.GetTitleBlock()
        tb.SetTitle(title), tb.SetRevision(rev), tb.SetDate(date), tb.SetCompany("MV-DECK ZERO")
        for i, c in enumerate(comments):
            tb.SetComment(i, c)
        self.nets, self.parts = {}, {}
        self._read(str(Path(folder) / f"{name}.xml"))

    def _read(self, path):
        root = ET.parse(path).getroot()
        pads = {}
        for n in root.iter("net"):
            net = pcbnew.NETINFO_ITEM(self.b, n.get("name").replace("/", "{slash}") if "-Pad" in n.get("name") else n.get("name"))
            self.b.Add(net)
            self.nets[n.get("name")] = net
            for node in n.iter("node"):
                pads[node.get("ref"), node.get("pin")] = net
        for c in root.iter("comp"):
            ref, (lib, fpname) = c.get("ref"), c.findtext("footprint").split(":")
            folder = ROOT / "hardware" / "lib" if lib == "mvdeck" else FOOTPRINTS
            fp = pcbnew.FootprintLoad(str(folder / f"{lib}.pretty"), fpname)
            if fp is None:
                raise SystemExit(f"{ref}: no footprint {lib}:{fpname}")
            fp.SetFPID(pcbnew.LIB_ID(lib, fpname))
            fp.SetReference(ref), fp.SetValue(c.findtext("value"))
            fp.SetPath(pcbnew.KIID_PATH(c.find("sheetpath").get("tstamps") + c.findtext("tstamps").split()[0]))
            for f in c.iter("field"):
                if f.get("name") not in ("Reference", "Value", "Footprint"):
                    fp.SetField(f.get("name"), f.text or "")
                    fp.GetFieldByName(f.get("name")).SetVisible(False)
            flags = {p.get("name") for p in c.iter("property")}
            fp.SetDNP("dnp" in flags), fp.SetExcludedFromBOM("exclude_from_bom" in flags)
            for p in fp.Pads():
                if p.GetNumber() and (ref, p.GetNumber()) in pads:
                    p.SetNet(pads[ref, p.GetNumber()])
            fp.Value().SetVisible(False)
            self.b.Add(fp)
            self.parts[ref] = fp

    def place(self, table):
        """`table`: reference -> (x, y, rotation in degrees, optional "B" for the back)."""
        missing = set(self.parts) ^ set(table)
        if missing:
            raise SystemExit(f"Placement and netlist differ: {sorted(missing)}")
        for ref, (x, y, *rest) in table.items():
            fp = self.parts[ref]
            fp.SetPosition(xy(x, y))
            fp.SetOrientationDegrees(rest[0] if rest else 0)
            if len(rest) > 1:
                fp.Flip(fp.GetPosition(), pcbnew.FLIP_DIRECTION_LEFT_RIGHT)

    def outline(self, radius=3):
        w, h = self.size
        r = radius
        d = r * (1 - 2 ** -.5)
        for a, b in (((r, 0), (w - r, 0)), ((w, r), (w, h - r)), ((w - r, h), (r, h)), ((0, h - r), (0, r))):
            s = pcbnew.PCB_SHAPE(self.b, pcbnew.SHAPE_T_SEGMENT)
            s.SetStart(xy(*a)), s.SetEnd(xy(*b)), self._edge(s)
        for a, m, b in (((0, r), (d, d), (r, 0)), ((w - r, 0), (w - d, d), (w, r)),
                        ((w, h - r), (w - d, h - d), (w - r, h)), ((r, h), (d, h - d), (0, h - r))):
            s = pcbnew.PCB_SHAPE(self.b, pcbnew.SHAPE_T_ARC)
            s.SetArcGeometry(xy(*a), xy(*m), xy(*b)), self._edge(s)

    def _edge(self, s):
        s.SetLayer(pcbnew.Edge_Cuts), s.SetWidth(FromMM(.1)), self.b.Add(s)

    def track(self, net, width, *points, layer="F"):
        for a, b in zip(points, points[1:]):
            t = pcbnew.PCB_TRACK(self.b)
            t.SetStart(xy(*a)), t.SetEnd(xy(*b)), t.SetWidth(FromMM(width)), t.SetLayer(LAYERS[layer])
            t.SetNet(self.nets[net]), t.SetLocked(True), self.b.Add(t)

    def via(self, net, *points, size=.6, drill=.3):
        for p in points:
            v = pcbnew.PCB_VIA(self.b)
            v.SetPosition(xy(*p)), v.SetWidth(FromMM(size)), v.SetDrill(FromMM(drill))
            v.SetNet(self.nets[net]), v.SetLocked(True), self.b.Add(v)

    def zone(self, net, layers, points, priority=0, clearance=.2, solid=True, name=""):
        for layer in layers:
            z = pcbnew.ZONE(self.b)
            z.SetLayer(LAYERS[layer]), z.SetNet(self.nets[net])
            z.Outline().NewOutline()
            for p in points:
                z.Outline().Append(xy(*p))
            z.SetAssignedPriority(priority), z.SetLocalClearance(FromMM(clearance)), z.SetMinThickness(FromMM(.2))
            z.SetPadConnection(pcbnew.ZONE_CONNECTION_FULL if solid else pcbnew.ZONE_CONNECTION_THERMAL)
            z.SetThermalReliefGap(FromMM(.25)), z.SetThermalReliefSpokeWidth(FromMM(.4))
            z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS), z.SetZoneName(name or f"{net}_{layer}")
            self.b.Add(z)

    def keepout(self, points):
        """An area without any copper, on all layers. The router respects it too."""
        z = pcbnew.ZONE(self.b)
        z.SetIsRuleArea(True), z.SetLayerSet(pcbnew.LSET.AllCuMask(4))
        z.SetDoNotAllowTracks(True), z.SetDoNotAllowVias(True), z.SetDoNotAllowCopperPour(True)
        z.SetDoNotAllowPads(False), z.SetDoNotAllowFootprints(False)
        z.Outline().NewOutline()
        for p in points:
            z.Outline().Append(xy(*p))
        self.b.Add(z)

    def plane(self, net, layers, inset=.4, clearance=.2):
        w, h, i = *self.size, inset
        self.zone(net, layers, [(i, i), (w - i, i), (w - i, h - i), (i, h - i)], clearance=clearance, solid=False)

    def _clearance_check(self, clearance):
        """A function that tells whether a disc of copper fits between everything placed so far, and its list of tracks to extend."""
        solid = []  # (net, x1, y1, x2, y2, through) in mm
        for f in self.b.GetFootprints():
            for p in f.Pads():
                c = p.GetBoundingBox()
                solid.append((p.GetNetname(), *(v / 1e6 for v in (c.GetLeft(), c.GetTop(), c.GetRight(), c.GetBottom()))))
        lines = [(t.GetNetname(), t.GetStart().x / 1e6, t.GetStart().y / 1e6, t.GetEnd().x / 1e6, t.GetEnd().y / 1e6,
                  t.GetWidth(F_Cu) / 2e6 if t.Type() == pcbnew.PCB_VIA_T else t.GetWidth() / 2e6,
                  t.Type() == pcbnew.PCB_VIA_T) for t in self.b.GetTracks()]

        def clear(net, x, y, r, via):
            for n, x1, y1, x2, y2 in solid:
                gap = math.hypot(max(x1 - x, 0, x - x2), max(y1 - y, 0, y - y2)) - r
                if (n != net and gap < clearance) or (via and n == net and gap < .11):
                    return False
            for n, x1, y1, x2, y2, half, is_via in lines:
                length = math.hypot(x2 - x1, y2 - y1) or 1e-9
                k = min(1, max(0, ((x - x1) * (x2 - x1) + (y - y1) * (y2 - y1)) / length ** 2))
                gap = math.hypot(x1 + k * (x2 - x1) - x, y1 + k * (y2 - y1) - y) - half - r
                if (n != net and gap < clearance) or (via and is_via and gap < .15):
                    return False
            return True

        return clear, lines

    def spokes(self, width, *refs):
        """Wider thermal spokes for connectors that carry the supply current."""
        for ref in refs:
            for p in self.parts[ref].Pads():
                p.SetLocalThermalSpokeWidthOverride(FromMM(width))

    def cutout(self, points, layers):
        """No poured copper here on these layers. Tracks and vias stay allowed."""
        for layer in layers:
            z = pcbnew.ZONE(self.b)
            z.SetIsRuleArea(True), z.SetLayer(LAYERS[layer])
            z.SetDoNotAllowTracks(False), z.SetDoNotAllowVias(False), z.SetDoNotAllowCopperPour(True)
            z.SetDoNotAllowPads(False), z.SetDoNotAllowFootprints(False)
            z.Outline().NewOutline()
            for p in points:
                z.Outline().Append(xy(*p))
            self.b.Add(z)

    def stitch(self, net, step, clearance=.35, margin=1.0):
        """Vias on a regular grid wherever they fit, to tie the ground areas of all layers together."""
        (clear, _), (w, h) = self._clearance_check(clearance), self.size
        spots = [(margin + i * step, margin + j * step) for i in range(int((w - 2 * margin) / step) + 1) for j in range(int((h - 2 * margin) / step) + 1)]
        spots = [(x, y) for x, y in spots if min(x, w - x) + min(y, h - y) > 3.5]  # clear of the rounded corners
        self.via(net, *[(x, y) for x, y in spots if clear(net, x + ORIGIN, y + ORIGIN, .3, True)])

    def fanout(self, planes, clearance=.135, reach=1.9):
        """Join surface pads to inner planes with a short track and a via. `planes`: net -> inner layer.

        The router does not do this. Pads inside a copper area of their own net on the top layer are skipped, and
        larger pads get two or three vias.
        """
        areas = [(z.GetNetname(), z.GetLayer(), z) for z in self.b.Zones() if not z.GetIsRuleArea()]
        clear, lines = self._clearance_check(clearance)

        def inside(z, x, y):
            return z.Outline().Contains(VECTOR2I(FromMM(x), FromMM(y)))

        failed = []
        for f in sorted(self.b.GetFootprints(), key=lambda f: f.GetReference()):
            for p in f.Pads():
                net = p.GetNetname()
                if net not in planes or not p.GetNumber() or p.GetAttribute() != pcbnew.PAD_ATTRIB_SMD:
                    continue
                px, py = p.GetPosition().x / 1e6, p.GetPosition().y / 1e6
                if any(n == net and la == F_Cu and inside(z, px, py) for n, la, z in areas):
                    continue
                if any(q.GetNumber() == p.GetNumber() and q.GetAttribute() == pcbnew.PAD_ATTRIB_PTH for q in f.Pads()):
                    continue
                w, h = p.GetBoundingBox().GetWidth() / 1e6, p.GetBoundingBox().GetHeight() / 1e6
                want, spots = 3 if w * h > 3 else 2 if w * h > 1.2 else 1, []
                for d in [k * .1 for k in range(3, int(reach * 10) + 1)]:
                    for a in range(0, 360, 15):
                        cx, cy = math.cos(math.radians(a)), math.sin(math.radians(a))
                        edge = min(w / 2 / abs(cx) if abs(cx) > 1e-6 else 9, h / 2 / abs(cy) if abs(cy) > 1e-6 else 9)
                        spots.append((d + (a % 90 > 0) * .15, px + cx * (edge + d), py + cy * (edge + d)))
                width = .3 if min(w, h) > .4 else .2
                for _, x, y in sorted(spots):
                    if not want:
                        break
                    if not all(ORIGIN + .8 < v < ORIGIN + s - .8 for v, s in zip((x, y), self.size)):
                        continue
                    home = [n for n, la, z in sorted(areas, key=lambda t: -t[2].GetAssignedPriority())
                            if la == LAYERS[planes[net]] and inside(z, x, y)]
                    if not home or home[0] != net or any(n != net and la == F_Cu and inside(z, x, y) for n, la, z in areas):
                        continue
                    if clear(net, x, y, .25, True) and all(
                            clear(net, px + (x - px) * k / 12, py + (y - py) * k / 12, width / 2, False) for k in range(13)):
                        self.track(net, width, (px - ORIGIN, py - ORIGIN), (x - ORIGIN, y - ORIGIN))
                        self.via(net, (x - ORIGIN, y - ORIGIN), size=.5)
                        lines.append((net, px, py, x, y, width / 2, False)), lines.append((net, x, y, x, y, .25, True))
                        want -= 1
                if want:
                    failed.append(f"{f.GetReference()}.{p.GetNumber()} {net}")
        if failed:
            print("No place for a plane via:", ", ".join(failed))

    def text(self, value, x, y, size=1.0, layer=pcbnew.F_SilkS, angle=0):
        t = pcbnew.PCB_TEXT(self.b)
        t.SetText(value), t.SetPosition(xy(x, y)), t.SetTextSize(VECTOR2I(FromMM(size), FromMM(size)))
        t.SetTextThickness(FromMM(size * .15)), t.SetLayer(layer), t.SetTextAngleDegrees(angle)
        t.SetMirrored(layer == pcbnew.B_SilkS), self.b.Add(t)
        return t

    def fill(self):
        self.b.BuildConnectivity()
        pcbnew.ZONE_FILLER(self.b).Fill(self.b.Zones())

    def save(self):
        pcbnew.SaveBoard(self.path, self.b)

    def _collisions(self):
        """Hand-drawn copper that touches another net. KiCad would silently rename it instead of reporting a short."""
        for t in self.b.GetTracks():
            for f in self.b.GetFootprints():
                for p in f.Pads():
                    if p.GetNetname() != t.GetNetname() and any(p.IsOnLayer(la) and t.IsOnLayer(la) and p.GetEffectiveShape(la).Collide(
                            t.GetEffectiveShape(la), FromMM(.12)) for la in (F_Cu, B_Cu)):
                        at = t.GetStart()
                        yield f"{t.GetNetname()} at {at.x / 1e6 - ORIGIN:.2f}, {at.y / 1e6 - ORIGIN:.2f} touches {f.GetReference()}.{p.GetNumber()} {p.GetNetname()}"

    def export(self, dsn):
        wrong = sorted(set(self._collisions()))
        if wrong:
            raise SystemExit("\n".join(wrong))
        self.save()
        if not pcbnew.ExportSpecctraDSN(self.b, str(dsn)):
            raise SystemExit("DSN export failed")


def labels(b, size, texts=()):
    """Move each reference beside its part, clear of pads, holes and other texts."""
    parts = sorted(b.GetFootprints(), key=lambda f: f.GetReference())
    taken = [p.GetBoundingBox() for f in parts for p in f.Pads()] + [t.GetBoundingBox() for t in texts]
    taken += [v.GetBoundingBox() for v in b.GetTracks() if v.Type() == pcbnew.PCB_VIA_T]
    for f in parts:
        for g in f.GraphicalItems():
            if g.GetLayer() == pcbnew.F_SilkS and g.Type() == pcbnew.PCB_SHAPE_T:
                c = g.GetBoundingBox()
                if g.GetShape() != pcbnew.SHAPE_T_RECT:
                    taken.append(c)
                    continue
                for x, y, dx, dy in ((c.GetX(), c.GetY(), c.GetWidth(), 1), (c.GetX(), c.GetBottom(), c.GetWidth(), 1),
                                     (c.GetX(), c.GetY(), 1, c.GetHeight()), (c.GetRight(), c.GetY(), 1, c.GetHeight())):
                    taken.append(pcbnew.BOX2I(VECTOR2I(x, y), VECTOR2I(dx, dy)))
    lo, (w, h) = FromMM(ORIGIN + .5), (FromMM(ORIGIN + v - .5) for v in size)
    hard = len(taken)
    lost = []
    for f in parts:
        t = f.Reference()
        t.SetTextSize(VECTOR2I(FromMM(.7), FromMM(.7))), t.SetTextThickness(FromMM(.11))
        c = f.GetCourtyard(pcbnew.F_CrtYd).BBox() if f.GetCourtyard(pcbnew.F_CrtYd).OutlineCount() else f.GetBoundingBox(False)
        best = None
        for angle in (0, 90):
            t.SetTextAngleDegrees(angle)
            t.SetKeepUpright(True)
            box = t.GetBoundingBox()
            hw, hh = box.GetWidth() // 2, box.GetHeight() // 2
            cx, cy = c.GetCenter().x, c.GetCenter().y
            for g in (0, FromMM(.35), FromMM(.8)):
                spots = [(cx, cy)] if g == 0 else []
                for k in (0, .5, -.5, 1, -1):
                    dx, dy = int(k * c.GetWidth() / 2), int(k * c.GetHeight() / 2)
                    spots += [(cx + dx, c.GetTop() - hh - g), (cx + dx, c.GetBottom() + hh + g),
                              (c.GetLeft() - hw - g, cy + dy), (c.GetRight() + hw + g, cy + dy)]
                for x, y in spots:
                    t.SetPosition(VECTOR2I(int(x), int(y)))
                    bb = t.GetBoundingBox()
                    if min(bb.GetLeft(), bb.GetTop()) < lo or bb.GetRight() > w or bb.GetBottom() > h:
                        continue
                    hits = sum(bb.Intersects(o) * (5 if k < hard else 9) for k, o in enumerate(taken))
                    cost = hits * 100 + g / 1e6 + angle / 200
                    if best is None or cost < best[0]:
                        best = (cost, x, y, angle)
        cost, x, y, angle = best
        t.SetTextAngleDegrees(angle), t.SetPosition(VECTOR2I(int(x), int(y)))
        if cost >= 100:  # no free place: keep it on the assembly drawing only
            t.SetLayer(pcbnew.F_Fab), lost.append(f.GetReference())
        else:
            taken.append(t.GetBoundingBox())
    return lost
