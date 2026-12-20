"""Regression cases for the public design exports and energy model."""
import shutil
import tempfile
import unittest
from pathlib import Path

from tools.check_design import ROOT, verify
from tools.power import hours


class WiringTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name) / "hardware"
        shutil.copytree(ROOT, self.root)

    def change(self, file, before, after):
        path = self.root / file
        data = path.read_text(encoding="utf-8")
        self.assertIn(before, data)
        path.write_text(data.replace(before, after, 1), encoding="utf-8")

    def test_baseline(self):
        self.assertEqual(verify(self.root), (51, 27))

    def test_old_encoder_assignment(self):
        self.change("harness.csv", "ENC_A,GP11,GP12", "ENC_A,GP11,GP11")
        with self.assertRaisesRegex(ValueError, "Wrong endpoint"):
            verify(self.root)

    def test_pin_collision(self):
        self.change("pinmap.csv", ",GP1,RX232,", ",GP0,RX232,")
        with self.assertRaisesRegex(ValueError, "Duplicate assignment"):
            verify(self.root)

    def test_missing_peer(self):
        self.change("pinmap.csv", " + U24 SCLK", "")
        with self.assertRaisesRegex(ValueError, "Wrong peers"):
            verify(self.root)

    def test_duplicate_wire(self):
        self.change("harness.csv", "J2,Left,2,UP", "J2,Left,1,UP")
        with self.assertRaisesRegex(ValueError, "Duplicate wire"):
            verify(self.root)


class EnergyTests(unittest.TestCase):
    def test_ideal_conversion(self):
        self.assertEqual(hours(20, 10, 1, 1), 2)

    def test_nonideal_conversion(self):
        self.assertAlmostEqual(hours(26.64, 12, 0.9, 0.85), 1.6983)

    def test_invalid_inputs(self):
        for args in [(10, 0, 1, 1), (-1, 5, 1, 1), (10, 5, 1.1, 1),
                     (10, 5, 1, 90), (float("nan"), 1, 1, 1)]:
            with self.subTest(values=args), self.assertRaises(ValueError):
                hours(*args)
