#!/usr/bin/env python3
"""Self-test of platform-readiness.py and memory-budgets.py, run by `make helm-test`."""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import yaml

HERE = Path(__file__).parent
BLOB = "Ag" + "A" * 700


def run(script, values, *arguments, option="--values"):
    with tempfile.NamedTemporaryFile("w", suffix=".yaml") as file:
        yaml.safe_dump(values, file)
        file.flush()
        where = [option, file.name] if option else [file.name]
        return subprocess.run([sys.executable, str(HERE / script), *arguments, *where],
                              capture_output=True, text=True, check=False)


def values(blob=BLOB, endpoint="https://abc.r2.example"):
    return {"config": {"AVATAR_S3_ENDPOINT": endpoint}, "sealedSecrets": {"secret": {"encryptedData": {"APP_SECRET": blob}}}}


class Readiness(unittest.TestCase):
    def check(self, *arguments, **keywords):
        return run("platform-readiness.py", values(*arguments, **keywords), "--env", "test")

    def test_complete_values_pass(self):
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_placeholder_blob_is_refused_by_its_name(self):
        result = self.check(blob="AgPlaceholderReplaceWithKubesealOutput")
        self.assertEqual(result.returncode, 1)
        self.assertIn("sealedSecrets.secret.encryptedData.APP_SECRET", result.stderr)

    def test_a_plaintext_value_is_refused_and_never_printed(self):
        result = self.check(blob="a-plaintext-password")
        self.assertEqual(result.returncode, 1)
        self.assertNotIn("a-plaintext-password", result.stdout + result.stderr)

    def test_a_setting_with_a_placeholder_is_refused(self):
        self.assertEqual(self.check(endpoint="https://<account>.r2.example").returncode, 1)

    def test_values_without_sealed_data_are_refused(self):
        self.assertEqual(run("platform-readiness.py", {"config": {}}, "--env", "test").returncode, 1)


class Budgets(unittest.TestCase):
    @staticmethod
    def chart(limit):
        size = {"resources": {"limits": {"memory": limit}}}
        return {**size, "workers": {"outbox": {**size, "mailResources": size["resources"]}, "events": size}}

    def test_a_budget_is_four_fifths_of_the_limit(self):
        result = run("memory-budgets.py", self.chart("100Mi"), option=None)
        self.assertEqual(result.stdout.split(), ["app=81920", "outbox-relay=81920", "mail-relay=81920", "consumer=81920"])

    def test_a_missing_or_strange_limit_fails(self):
        self.assertEqual(run("memory-budgets.py", self.chart("100M"), option=None).returncode, 1)
        self.assertEqual(run("memory-budgets.py", {}, option=None).returncode, 1)


if __name__ == "__main__":
    unittest.main()
