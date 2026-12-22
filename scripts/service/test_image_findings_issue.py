#!/usr/bin/env python3
"""Self-test of image-findings-issue.py against a stub `gh`, run by `make service-checks`."""
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent / "image-findings-issue.py"
FINDING = "debian (debian 13)\nTotal: 2 (HIGH: 1, CRITICAL: 1)\n````\n"
MARKER = "<!-- image-scan-findings -->"
STUB = """#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
payload = json.load(sys.stdin) if "--input" in args else None
with open(os.environ["GH_CALLS"], "a") as calls:
    calls.write(json.dumps({"args": args, "payload": payload}) + "\\n")
if "--paginate" in args:
    print(os.environ["GH_ISSUES"])
"""


class ImageFindingsIssue(unittest.TestCase):
    def run_script(self, log, issues=()):
        with tempfile.TemporaryDirectory() as scratch:
            root = pathlib.Path(scratch)
            (root / "gh").write_text(STUB)
            (root / "gh").chmod(0o755)
            (root / "scan.log").write_text(log)
            env = dict(
                os.environ,
                PATH=f"{scratch}{os.pathsep}{os.environ['PATH']}",
                GH_CALLS=str(root / "calls"),
                GH_ISSUES=json.dumps([[], list(issues)]),
                GITHUB_REPOSITORY="owner/name",
                RUN_URL="https://example.test/run/1",
            )
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(root / "scan.log")], env=env, capture_output=True, check=False
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            calls = root / "calls"
            return [json.loads(line) for line in calls.read_text().splitlines()] if calls.exists() else []

    def writes(self, calls):
        return [call for call in calls if "--method" in call["args"]]

    def test_a_log_without_findings_calls_nothing(self):
        for log in ("", "image-scan: could not save image x\n", "Total: 0 (HIGH: 0, CRITICAL: 0)\n"):
            with self.subTest(log=log):
                self.assertEqual(self.run_script(log), [])

    def test_findings_without_an_open_issue_open_one(self):
        others = [{"number": 3, "body": None}, {"number": 4, "body": MARKER, "pull_request": {}}]
        (write,) = self.writes(self.run_script(FINDING, others))
        self.assertEqual(write["args"][2:4], ["POST", "repos/owner/name/issues"])
        body = write["payload"]["body"]
        self.assertTrue(body.startswith(MARKER))
        self.assertIn("https://example.test/run/1", body)
        self.assertIn("`````text\n" + FINDING, body)

    def test_findings_update_the_open_issue_instead_of_a_second_one(self):
        (write,) = self.writes(self.run_script(FINDING, [{"number": 7, "body": MARKER + "\nold"}]))
        self.assertEqual(write["args"][2:4], ["PATCH", "repos/owner/name/issues/7"])

    def test_a_long_log_is_cut_to_the_body_limit(self):
        (write,) = self.writes(self.run_script(FINDING + "x" * 100000))
        self.assertLess(len(write["payload"]["body"]), 65536)
        self.assertIn("truncated", write["payload"]["body"])


if __name__ == "__main__":
    unittest.main()
