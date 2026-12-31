"""python3 -m unittest discover scripts"""

import json
import tempfile
import unittest
from pathlib import Path

import store_submission as s

LOG = """# Change Log

## 1.1.0 (1 May)

### New
- **Quiet Roads:** tick it, under `Settings`,
  to keep off [main roads](https://example.com).
- Two.

### Fixed
- Three.

## 1.1 (1 April)

- Old.
"""


class Words(unittest.TestCase):
    def test_news_is_one_version_as_plain_text(self):
        self.assertEqual(
            s.whats_new(LOG, "1.1.0"),
            "New\n- Quiet Roads: tick it, under Settings, to keep off main roads.\n- Two.\n\nFixed\n- Three.",
        )
        self.assertEqual(s.whats_new(LOG, "1.1"), "- Old.")
        with self.assertRaises(SystemExit):
            s.whats_new(LOG, "1.1.1")

    def test_long_news_loses_whole_points_and_bare_headings(self):
        long = "## 2.0.0\n\n### New\n- " + "a" * 1400 + "\n\n### Fixed\n- " + "b" * 200 + "\n"
        self.assertEqual(s.whats_new(long, "2.0.0"), "New\n- " + "a" * 1400)

    def test_the_real_files_fit(self):
        version = json.loads((s.ROOT / "src-tauri/tauri.conf.json").read_text("utf-8"))["version"]
        self.assertTrue(s.whats_new((s.ROOT / "CHANGELOG.md").read_text("utf-8"), version))
        notes = s.certification_notes((s.ROOT / "store/listing.md").read_text("utf-8"))
        self.assertTrue(notes.startswith("No trainer"))

    def test_an_open_submission_stops_it(self):
        with tempfile.TemporaryDirectory() as d:
            app = Path(d) / "app.json"
            for pending in (None, {}, {"Id": None}):
                app.write_text(json.dumps({"PendingApplicationSubmission": pending}), "utf-8")
                s.main(["pending", str(app)])
            app.write_text('\ufeff{"PendingApplicationSubmission": {"Id": "1"}}', "utf-8")
            with self.assertRaises(SystemExit):
                s.main(["pending", str(app)])

    def test_only_the_two_texts_change(self):
        before = {"Id": "1", "Listings": {"en-gb": {"BaseListing": {"Title": "©", "ReleaseNotes": "x"}}}}
        s.fill(before, "news", "notes")
        self.assertEqual(before, {
            "Id": "1", "NotesForCertification": "notes",
            "Listings": {"en-gb": {"BaseListing": {"Title": "©", "ReleaseNotes": "news"}}},
        })


if __name__ == "__main__":
    unittest.main()
