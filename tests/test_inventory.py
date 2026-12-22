"""The feature inventory must stay honest and in step with the documents."""
import unittest

from tools.inventory import ROOT, read, render, verify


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
        self.row("DMM-DCV")["status"] = "IMPLEMENTED"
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


if __name__ == "__main__":
    unittest.main()
