import csv
import sys
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/kicad"))
import fab


class ManufacturingTests(unittest.TestCase):
    def test_files_belong_to_the_boards(self):
        self.assertEqual(fab.MANIFEST.read_text(encoding="utf-8"), fab.manifest())

    def test_every_archive_has_all_layers_and_drills(self):
        for name in fab.BOARDS:
            with zipfile.ZipFile(fab.FAB / f"{name}-gerber.zip") as z:
                names = " ".join(z.namelist())
                for layer in [*fab.LAYERS.replace(".", "_").split(","), "PTH", "NPTH"]:
                    self.assertIn(f"{name}-{layer}.", names)

    def test_factory_parts_have_a_code_and_a_position(self):
        for name in fab.BOARDS:
            refs = {p[0] for p in fab.factory(name)}
            if not refs:
                continue
            with (fab.FAB / f"{name}-bom.csv").open(encoding="utf-8", newline="") as stream:
                bom = list(csv.DictReader(stream))
            with (fab.FAB / f"{name}-cpl.csv").open(encoding="utf-8", newline="") as stream:
                placed = {r["Designator"] for r in csv.DictReader(stream)}
            self.assertEqual({r for b in bom for r in b["Designator"].split(",")}, refs)
            self.assertEqual(placed, refs)
            self.assertTrue(all(b["JLCPCB Part #"].startswith("C") for b in bom))

    def test_boards_still_say_that_they_are_not_released(self):
        for name in fab.BOARDS:
            self.assertIn("not for manufacture", fab.pcb(name).read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
