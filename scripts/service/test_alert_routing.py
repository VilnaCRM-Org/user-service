#!/usr/bin/env python3
"""Self-test of alert-routing.py, run by `make observability-lint`."""
import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent / "alert-routing.py"


def rules(labels):
    return f"groups:\n  - name: g\n    rules:\n      - record: r\n        expr: up\n      - alert: A\n        expr: up\n{labels}"


class AlertRouting(unittest.TestCase):
    def status(self, text):
        with tempfile.TemporaryDirectory() as scratch:
            path = pathlib.Path(scratch) / "rules.yaml"
            path.write_text(text)
            return subprocess.run([sys.executable, str(SCRIPT), str(path)], capture_output=True, check=False).returncode

    def test_the_routed_severities_pass(self):
        for severity in ("critical", "warning"):
            with self.subTest(severity=severity):
                self.assertEqual(self.status(rules(f"        labels: {{severity: {severity}}}\n")), 0)

    def test_an_alert_no_route_matches_fails(self):
        for labels in ("", "        labels: {}\n", "        labels: {severity: info}\n"):
            with self.subTest(labels=labels):
                self.assertEqual(self.status(rules(labels)), 1)

    def test_rules_without_an_alert_fail(self):
        self.assertEqual(self.status("groups: []\n"), 2)

    def test_no_argument_is_a_usage_error(self):
        self.assertEqual(subprocess.run([sys.executable, str(SCRIPT)], capture_output=True, check=False).returncode, 2)


if __name__ == "__main__":
    unittest.main()
