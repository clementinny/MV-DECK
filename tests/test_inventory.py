"""The feature inventory must stay honest and in step with the documents."""
import csv
import unittest

from tools.inventory import ROOT, addresses, read, render, verify


class InventoryTests(unittest.TestCase):
    def setUp(self):
        self.rows = read(ROOT / "docs/inventory.csv")

    def row(self, name):
        return next(r for r in self.rows if r["id"] == name)

    def test_published_page_is_current(self):
        self.assertEqual(verify(self.rows), len(self.rows))
        page = (ROOT / "docs/inventory.md").read_text(encoding="utf-8")
        self.assertEqual(page, render(self.rows))

    def test_validated_needs_a_bench_report(self):
        self.row("SEN-TOF")["status"] = "HARDWARE VALIDATED"
        with self.assertRaisesRegex(ValueError, "needs a report"):
            verify(self.rows)

    def test_built_features_need_evidence(self):
        self.row("PLT-BACKLIGHT")["status"] = "IMPLEMENTED"
        with self.assertRaisesRegex(ValueError, "needs evidence"):
            verify(self.rows)

    def test_unknown_references_are_refused(self):
        for field, value, message in [
            ("status", "DONE", "unknown status"),
            ("evidence", "rust/missing.rs", "does not exist"),
            ("needs", "HW-99", "not described"),
            ("bench", "B99", "not in firmware.md"),
            ("milestone", "M99", "not in architecture.md"),
        ]:
            with self.subTest(field=field):
                rows = read(ROOT / "docs/inventory.csv")
                next(r for r in rows if r["status"] == "PLANNED")[field] = value
                with self.assertRaisesRegex(ValueError, message):
                    verify(rows)

    def test_repeated_id(self):
        self.rows.append(dict(self.rows[0]))
        with self.assertRaisesRegex(ValueError, "Repeated id"):
            verify(self.rows)


class AddressTests(unittest.TestCase):
    def setUp(self):
        with (ROOT / "docs/addresses.csv").open(encoding="utf-8", newline="") as stream:
            self.rows = list(csv.DictReader(stream))

    def test_published_map_has_no_clash(self):
        self.assertEqual(addresses(self.rows), len(self.rows))

    def test_main_bus_may_not_repeat_a_channel(self):
        # The INA226's factory address, on the bus every channel sees.
        next(r for r in self.rows if r["ref"] == "MVZ-PSU")["address"] = "0x40"
        with self.assertRaisesRegex(ValueError, "share 0x40"):
            addresses(self.rows)

    def test_two_devices_on_one_channel(self):
        first = next(r for r in self.rows if r["address"] == "0x48")
        self.rows.append(dict(first, device="second converter"))
        with self.assertRaisesRegex(ValueError, "share 0x48"):
            addresses(self.rows)

    def test_firmware_uses_the_published_addresses(self):
        source = "".join(p.read_text(encoding="utf-8")
                         for p in (ROOT / "firmware/drivers/src").glob("*.rs"))
        for constant, device in [
            ("DECK_ADDRESS: u8 = ", "INA226 deck supply"),
            ("SUPPLY_OUTPUT_ADDRESS: u8 = ", "INA226 R010 on the DC supply output"),
            ("MULTIMETER_ADDRESS: u8 = ", "ADS1115 multimeter"),
        ]:
            address = next(r["address"] for r in self.rows if r["device"] == device)
            self.assertIn(constant + address, source)


if __name__ == "__main__":
    unittest.main()
