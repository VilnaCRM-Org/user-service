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
# Every word of this log that must never be published.
SECRETS = ("CVE-2099-0001", "libexample", "debian 13", "Total:", "HIGH: 41", "CRITICAL: 43", "9.9.9-leak")
FINDING = (
    "scan (debian 13)\nTotal: 84 (HIGH: 41, CRITICAL: 43)\n"
    "| libexample | CVE-2099-0001 | CRITICAL | 9.9.9-leak |\n"
)
MARKER = "<!-- image-scan-findings -->"
RUN_URL = "https://example.test/run/1"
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
    def script(self, args, env=None):
        result = subprocess.run(
            [sys.executable, str(SCRIPT), *args], env=env, capture_output=True, text=True, check=False
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def detect(self, log):
        with tempfile.TemporaryDirectory() as scratch:
            path = pathlib.Path(scratch) / "scan.log"
            path.write_text(log)
            return self.script(["detect", str(path)])

    def report(self, issues=()):
        """The writes of `report` against a repository with these open issues."""
        with tempfile.TemporaryDirectory() as scratch:
            root = pathlib.Path(scratch)
            (root / "gh").write_text(STUB)
            (root / "gh").chmod(0o755)
            env = dict(
                os.environ,
                PATH=f"{scratch}{os.pathsep}{os.environ['PATH']}",
                GH_CALLS=str(root / "calls"),
                GH_ISSUES=json.dumps([[], list(issues)]),
                GITHUB_REPOSITORY="owner/name",
                RUN_URL=RUN_URL,
            )
            self.script(["report"], env)
            calls = [json.loads(line) for line in (root / "calls").read_text().splitlines()]
            return [call for call in calls if "--method" in call["args"]]

    def test_the_output_of_detect_is_one_boolean(self):
        self.assertEqual(self.detect(FINDING), "findings=true\n")
        for log in ("", "image-scan: could not save image x\n", "Total: 0 (HIGH: 0, CRITICAL: 0)\n"):
            with self.subTest(log=log):
                self.assertEqual(self.detect(log), "findings=false\n")

    def test_nothing_of_the_log_reaches_the_title_or_the_body(self):
        for issues in ((), ({"number": 7, "body": MARKER + "\n" + FINDING},)):
            with self.subTest(issues=issues):
                (write,) = self.report(issues)
                published = write["payload"]["title"] + write["payload"]["body"]
                for secret in SECRETS:
                    self.assertNotIn(secret, published)
                self.assertIn(RUN_URL, published)
                self.assertEqual(set(write["payload"]), {"title", "body"})

    def test_report_takes_no_log(self):
        result = subprocess.run([sys.executable, str(SCRIPT), "report", "scan.log"], capture_output=True, check=False)
        self.assertEqual(result.returncode, 2)

    def test_without_an_open_issue_one_is_opened(self):
        others = [{"number": 3, "body": None}, {"number": 4, "body": MARKER, "pull_request": {}}]
        (write,) = self.report(others)
        self.assertEqual(write["args"][2:4], ["POST", "repos/owner/name/issues"])
        self.assertTrue(write["payload"]["body"].startswith(MARKER))

    def test_the_open_issue_is_updated_instead_of_a_second_one(self):
        (write,) = self.report([{"number": 7, "body": MARKER + "\nold"}])
        self.assertEqual(write["args"][2:4], ["PATCH", "repos/owner/name/issues/7"])


if __name__ == "__main__":
    unittest.main()
