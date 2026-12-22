import csv
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import shopping


class ShoppingTests(unittest.TestCase):
    def setUp(self):
        self.rows = shopping.rows()

    def test_published_list_is_current(self):
        self.assertEqual(shopping.OUT.read_text(encoding="utf-8"), shopping.text(self.rows))

    def test_lcsc_order_is_current_and_complete(self):
        self.assertEqual(shopping.ORDER.read_text(encoding="utf-8"), shopping.order(self.rows))
        for r in self.rows:
            self.assertIn(r["shop"], {"LCSC", "Superbuy", "factory"}, r["part"])
            if r["shop"] == "LCSC" and r["buy"]:
                self.assertRegex(r["lcsc"], r"^C\d+$", r["part"])

    def test_every_needed_part_has_a_source(self):
        for r in self.rows:
            if r["need"] and r["group"] != "cables and walls":
                self.assertRegex(r["lcsc"], r"^C\d+$", r["part"])
                if r["fitted_by"] == "hand" and r["state"] in ("Buy", "In the cart"):
                    self.assertGreaterEqual(r["buy"], r["need"], r["part"])

    def test_nothing_is_bought_twice(self):
        for r in self.rows:
            if r["fitted_by"] == "factory" or r["state"] in ("You have it", "Ordered", "MVZ-RF only"):
                self.assertEqual(r["buy"], 0, r["part"])

    def test_owned_things_have_a_decision(self):
        with (ROOT / "hardware/owned.csv").open(encoding="utf-8", newline="") as stream:
            for r in csv.DictReader(stream):
                self.assertIn(r["use"], {"deck", "bench", "tool", "confirm", "later", "buy", "remove", "return"}, r["item"])
                if r["use"] == "return":
                    self.assertEqual(r["state"], "ordered", r["item"])
                self.assertIn(r["state"], {"have", "ordered", "cart", "found"}, r["item"])


if __name__ == "__main__":
    unittest.main()
