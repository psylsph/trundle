"""The words of a Microsoft Store submission, for .github/workflows/store.yml.

  store_submission.py pending app.json            stops if a submission is already open
  store_submission.py fill submission.json 1.2.0  puts in What's New and the certification notes

Both files are what the Store's own tool prints (`msstore apps get`, `msstore
submission get`). Never print submission.json: it holds a private upload address.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# The most the Store takes.
NEWS_MAX = 1500
NOTES_MAX = 2000


def section(text, heading):
    """What is under a `## ` heading that begins like this."""
    found = re.search(rf"^## {re.escape(heading)}(?![\w.]).*\n((?:(?!## ).*\n?)*)", text, re.M)
    if not found or not found[1].strip():
        raise SystemExit(f"nothing under '## {heading}'")
    return found[1].strip()


def whats_new(changelog, version):
    """A version's part of the change log as plain text, whole points only."""
    text = section(changelog, version)
    text = re.sub(r"\[([^]]+)\]\([^)]+\)", r"\1", text).replace("**", "").replace("`", "")
    # Points are wrapped in the file; the Store wraps them itself.
    text = re.sub(r"\n[ \t]+(?=\S)", " ", text)
    text = re.sub(r"^### ", "", text, flags=re.M)
    lines = text.split("\n")
    while len("\n".join(lines)) > NEWS_MAX:
        lines.pop()
    # No heading left with nothing under it.
    while lines and not lines[-1].startswith("- ") and len(lines) > 1:
        lines.pop()
    return "\n".join(lines)


def certification_notes(listing):
    text = section(listing, "Notes for Certification")
    # The first paragraph says where the rest goes.
    text = text.split("\n\n", 1)[1]
    if len(text) > NOTES_MAX:
        raise SystemExit(f"certification notes are {len(text)} characters; the Store takes {NOTES_MAX}")
    return text


def fill(submission, news, notes):
    listings = submission.get("Listings")
    if not listings:
        raise SystemExit("the submission has no listings")
    for listing in listings.values():
        listing["BaseListing"]["ReleaseNotes"] = news
    submission["NotesForCertification"] = notes


def main(args):
    if len(args) == 2 and args[0] == "pending":
        app = json.loads(Path(args[1]).read_text("utf-8-sig"))
        if (app.get("PendingApplicationSubmission") or {}).get("Id"):
            raise SystemExit(
                "A submission is already open in Partner Center: a draft, or one Microsoft is "
                "still checking. Going on would delete a draft. Finish or delete it, or run this "
                "again with 'Replace an open draft'."
            )
        print("No submission is open.")
    elif len(args) == 3 and args[0] == "fill":
        path = Path(args[1])
        submission = json.loads(path.read_text("utf-8-sig"))
        news = whats_new((ROOT / "CHANGELOG.md").read_text("utf-8"), args[2].removeprefix("v"))
        notes = certification_notes((ROOT / "store/listing.md").read_text("utf-8"))
        fill(submission, news, notes)
        path.write_text(json.dumps(submission, ensure_ascii=False), "utf-8")
        print(news)
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    # Windows would otherwise print in an old character set, and stop at some letters.
    sys.stdout.reconfigure(encoding="utf-8")
    main(sys.argv[1:])
