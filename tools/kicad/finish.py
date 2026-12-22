"""Take the routed tracks back into the board, fill the copper and place the texts."""
import os
import sys

import pcbnew

from pcb import labels

base = sys.argv[1]
b = pcbnew.LoadBoard(f"{base}.kicad_pcb")
if os.path.exists(f"{base}.ses") and not pcbnew.ImportSpecctraSES(b, f"{base}.ses"):
    raise SystemExit("SES import failed")
b.BuildConnectivity()
pcbnew.ZONE_FILLER(b).Fill(b.Zones())
box = b.GetBoardEdgesBoundingBox()
size = (box.GetWidth() / 1e6 - .1, box.GetHeight() / 1e6 - .1)
lost = labels(b, size, [t for t in b.GetDrawings() if t.Type() == pcbnew.PCB_TEXT_T])
pcbnew.SaveBoard(f"{base}.kicad_pcb", b)
b.BuildConnectivity()
print(f"{len(b.GetTracks())} tracks and vias | {b.GetConnectivity().GetUnconnectedCount(False)} open connections"
      + (f" | references only on the assembly layer: {' '.join(lost)}" if lost else ""))
