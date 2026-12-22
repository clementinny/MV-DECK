"""Revision P04 must keep every pin that the firmware already uses, and its documents must match its tables."""
import csv
import unittest
from pathlib import Path

from tools.hw_budget import DOC, fill, read, render, totals
from tools.psu_design import inductor_peak, loop, over_voltage, undervoltage, watchdog

HW = Path(__file__).resolve().parents[1] / "hardware"
# Nets that P04 splits with a series resistor: the pin side has its own name.
SPLIT = {"PI_RX": "ESP_TX", "SCK": "ESP_SCK", "MOSI": "ESP_MOSI"}
# ESP32 inputs marked by position in P04's symbol instead of by GPIO number.
NAMES = {"IO36": "SENSOR_VP", "IO39": "SENSOR_VN"}


def rows(path):
    with (HW / path).open(encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream))


class PinTests(unittest.TestCase):
    def setUp(self):
        self.p04 = {(r["ref"], r["name"]): r["net"] for r in rows("p04/pinmap.csv")}

    def test_every_p03_pin_is_unchanged(self):
        for r in rows("pinmap.csv"):
            net = SPLIT.get(r["net"], r["net"]) if r["ref"] == "U20" else r["net"]
            self.assertEqual(self.p04[r["ref"], NAMES.get(r["pin"], r["pin"])], net, r)

    def test_new_esp32_pins_are_the_expected_ones(self):
        old = {NAMES.get(r["pin"], r["pin"]) for r in rows("pinmap.csv") if r["ref"] == "U20"}
        new = {n for ref, n in self.p04 if ref == "U20"} - old - {"EN", "VDD", "GND"}
        self.assertEqual(new, {"IO0", "TXD0/IO1", "IO2", "RXD0/IO3", "IO12", "IO15"})

    def test_expander_lines_match_the_published_contacts(self):
        want = {"GPA0": "WDI", "GPA1": "LATCH_RST", "GPA2": "LATCH_STAT", "GPA3": "LATCH_CAUSE", "GPA4": "ADF_LE",
                "GPA5": "ADF_CE", "GPA6": "ADF_LD", "GPB0": "AMP_INSERT"}
        self.assertEqual({k: self.p04["U26", k] for k in want}, want)


class BudgetTests(unittest.TestCase):
    def test_document_is_current(self):
        text = DOC.read_text(encoding="utf-8")
        self.assertEqual(text, fill(text, render(read())))

    def test_known_sum(self):
        load = [{"rail": "5V", "max_a": "1"}, {"rail": "BATT", "max_a": "8.8"}]
        _, amps, supply, battery, heat = totals(load, "max_a")
        self.assertEqual(amps, 1)
        self.assertAlmostEqual(supply, 10)
        self.assertAlmostEqual(battery, 5 / .92 + 10)
        self.assertAlmostEqual(heat, battery - 8.8)


class SupplyTests(unittest.TestCase):
    def test_watchdog_allows_missed_pulses(self):
        low, _, high = watchdog()
        self.assertGreater(low, 4 * 100)
        self.assertLess(high, 600)

    def test_over_voltage_is_above_the_converter_and_below_its_parts(self):
        low, _, high = over_voltage()
        self.assertGreater(low, 12 * 1.015)
        self.assertLess(high, 13.3)  # where the output's surge protection starts to conduct

    def test_input_window_suits_two_cells(self):
        on, off = undervoltage()
        self.assertLess(on, 6.4)
        self.assertGreater(off, 5.4)

    def test_loop_and_inductor(self):
        for vin, vout in ((6, 12), (8.4, 12), (8.4, 5), (8.4, 1)):
            for cout in (30e-6, 60e-6):
                crossover, margin = loop(vin, vout, 1, cout)
                self.assertGreater(margin, 45)
                self.assertLess(crossover, 40e3)
        self.assertLess(inductor_peak(6, 12, 1), 8)
