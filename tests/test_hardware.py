"""Revision P04 must keep every pin that the firmware already uses, and its documents must match its tables."""
import csv
import unittest
from pathlib import Path

from tools import bom, enclosure, pwr_design, rf_design
from tools.dmm_design import SHUNT, capacitor, divider, diode_current, ohms, shunt_rail, source_fault, voltage_limits
from tools.hw_budget import CASES, DOC, fill, read, render, render_cases, spare, totals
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

    def test_scenarios_are_current_and_stay_below_the_limits(self):
        cases = read(CASES)
        self.assertIn(render_cases(cases), DOC.read_text(encoding="utf-8"))
        watts = [totals(cases, k)[3] for k in ("idle", "normal", "sdr", "supply", "all")]
        self.assertEqual(watts, sorted(watts))
        self.assertLess(watts[-1], totals(read(), "max_a")[3])

    def test_dc_supply_gets_less_from_an_empty_battery(self):
        cases = read(CASES)
        self.assertGreater(spare(cases, 8.4), spare(cases, 6.6))
        self.assertLess(spare(cases, 8.4), 12)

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
        self.assertGreater(low, 12 * 1.015 + .4)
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


class MeterTests(unittest.TestCase):
    def test_agreed_ranges_fit_the_converter(self):
        low, high = voltage_limits()
        self.assertLess(low, -12 * 1.1)
        self.assertGreater(high, 12 * 1.1)
        self.assertTrue(0 < divider(-12) < divider(12) < 3.3)
        self.assertLess(0.5 * SHUNT, 0.0819)  # INA226 full scale

    def test_resistance_uses_a_good_part_of_the_scale(self):
        for rx, k in ((1e3, 0), (10e3, 1), (100e3, 2), (1e6, 3)):
            _, volts, step = ohms(rx, k)
            self.assertGreater(volts, 0.7)
            self.assertLess(step, 1e-3)

    def test_diode_and_capacitor(self):
        self.assertAlmostEqual(diode_current(0.3) * 1e3, 1.0, delta=0.05)
        for farads, k in ((100e-9, 3), (1e-3, 0)):
            self.assertGreater(capacitor(farads, k)[1], 50)

    def test_input_protection(self):
        for volts in (12, -12, 30, -30):
            milliamps, watts = source_fault(volts)
            self.assertLess(milliamps, 20)
            self.assertLess(watts, 0.25)  # 1206 rating
        self.assertTrue(3.3 * 1.02 < shunt_rail() < 3.6)


class CaseTests(unittest.TestCase):
    def test_everything_fits_and_matches_the_boards(self):
        self.assertEqual(enclosure.problems(enclosure.items()), [])

    def test_overlap_is_found(self):
        rows = enclosure.items()
        rows[1]["at"] = rows[0]["at"]
        self.assertTrue(any("closer" in p for p in enclosure.problems(rows)))

    def test_written_files_are_current(self):
        rows = enclosure.items()
        self.assertEqual(enclosure.SVG.read_text(encoding="utf-8"), enclosure.draw(rows))
        self.assertIn(enclosure.table(rows), enclosure.DOC.read_text(encoding="utf-8"))
        self.assertEqual(bom.OUT.read_text(encoding="utf-8"), bom.text())


class RadioTests(unittest.TestCase):
    def test_pad(self):
        loss, ohm = rf_design.pad()
        self.assertAlmostEqual(loss, 10, delta=0.1)
        self.assertAlmostEqual(ohm, 50, delta=0.5)
        self.assertLess(rf_design.heat(25), 0.1)  # 0603 rating

    def test_line_is_near_50_ohm(self):
        self.assertAlmostEqual(rf_design.impedance(), 50, delta=1)

    def test_receiver_levels(self):
        for level in rf_design.levels():
            self.assertLess(level, rf_design.DAMAGE - 10)  # the guard alone keeps clear of damage
        for level in rf_design.levels(30):
            self.assertLess(level, rf_design.LIMIT)        # the 30 dB attenuator is needed for the software's limit


class PowerTests(unittest.TestCase):
    def test_untested_battery_stays_below_one_c(self):
        low, _, high = pwr_design.load_limit()
        self.assertLess(high / pwr_design.CELL_AH, .75)
        self.assertGreater(low * 6.4 * .9, 11.6)  # the typical load of the budget still fits

    def test_switch_opens_before_the_converters_lose_regulation(self):
        on, off, over = pwr_design.window()
        self.assertGreater(off, pwr_design.dropout())
        self.assertTrue(off < on < 7.4)
        self.assertGreater(over, 8.4 * 1.05)

    def test_five_volts_within_usb_limits(self):
        self.assertTrue(4.9 < pwr_design.output_voltage() < 5.25)

    def test_usb_covers_the_typical_load_and_charging(self):
        self.assertGreater(pwr_design.usb_limit() * 15 * .9, 11.6 + 8.4 * pwr_design.CHARGE)
