"""The check of pin voltages and regulator capacitors must catch the mistakes it was written for."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools" / "kicad"))
from ratings import farads, problems  # noqa: E402


def netlist(values, nets):
    comps = [["comp", ["ref", r], ["value", v]] for r, v in values.items()]
    lines = [["net", ["name", "/" + n]] + [["node", ["ref", r], ["pin", "1"], ["pinfunction", f]] for r, f in pins] for n, pins in nets.items()]
    return ["export", ["components", *comps], ["nets", *lines]]


class RatingTests(unittest.TestCase):
    def regulator(self, enable, out, **extra):
        nets = {"SYS": [("U7", "IN"), ("C1", "")], "VAON": [("U7", "OUT"), ("C2", "")], "GND": [("U7", "GND")]}
        nets.setdefault(enable, []).append(("U7", "EN"))
        return problems("pwr", netlist({"U7": "TPS70933DBVR", "C1": "1u 25V X7R", "C2": out, **extra}, nets))

    def test_the_corrected_regulator_passes(self):
        self.assertEqual(self.regulator("unconnected-(U7-EN-Pad3)", "4.7u 16V X5R"), [])

    def test_enable_on_the_battery_rail_is_refused(self):
        self.assertEqual(self.regulator("SYS", "4.7u 16V X5R"), ["U7 TPS70933DBVR pin EN takes 7 V at most, and SYS reaches 10 V"])

    def test_too_small_an_output_capacitor_is_refused(self):
        self.assertEqual(self.regulator("OPEN", "100n 50V X7R"), ["U7 TPS70933DBVR pin OUT has 0.1 uF, and needs 2.2 to 47"])

    def test_an_unknown_chip_on_a_high_rail_is_refused(self):
        found = problems("pwr", netlist({"U99": "NEW1234"}, {"SYS": [("U99", "VIN")]}))
        self.assertEqual(found, ["U99 NEW1234 pin VIN is on SYS, up to 10 V, and has no limit in ratings.py"])

    def test_capacitor_values_are_read_as_printed(self):
        for text, want in (("4.7u 16V X5R", 4.7), ("100n 50V X7R", .1), ("5n6 50V C0G 5%", .0056), ("22u 25V X7R", 22), ("330p 50V C0G", .00033)):
            self.assertAlmostEqual(farads(text), want)
        self.assertIsNone(farads("TBD"))


if __name__ == "__main__":
    unittest.main()
