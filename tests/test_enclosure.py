import copy
import csv
import unittest

from tools import enclosure


class PlaceTests(unittest.TestCase):
    def setUp(self):
        self.rows = enclosure.items()
        with (enclosure.ROOT / "hardware/modules.csv").open(encoding="utf-8", newline="") as stream:
            self.modules = list(csv.DictReader(stream))

    def test_everything_fits_and_nothing_is_forgotten(self):
        self.assertEqual(enclosure.problems(self.rows), [])
        self.assertEqual(enclosure.forgotten(self.rows), [])

    def test_a_part_without_a_place_is_named(self):
        for place in ("", "somewhere", "wall: middle", "outside: "):
            modules = copy.deepcopy(self.modules)
            next(m for m in modules if m["item"] == "Infrared thermometer")["place"] = place
            found = enclosure.forgotten(self.rows, modules)
            self.assertTrue(any(f.startswith("Infrared thermometer has no place") for f in found), found)

    def test_a_block_or_a_connector_without_a_part_is_named(self):
        modules = [m for m in self.modules if m["item"] not in ("Climate sensor", "Joystick")]
        found = enclosure.forgotten(self.rows, modules)
        self.assertIn("TH06 is in the case but not in modules.csv", found)
        self.assertIn("MAIN J1 (Joystick XY) has no part", found)

    def test_two_parts_in_one_place_are_named(self):
        self.rows[1]["at"] = self.rows[0]["at"]
        self.assertTrue(enclosure.problems(self.rows))


if __name__ == "__main__":
    unittest.main()
