#!/usr/bin/env python3
"""Negative self-test of dlq-retention.py, run by `make dlq-retention-selftest`.

Each case copies the topic list and the topic creation script into a scratch tree, plants one defect and runs the
script on it, as a subprocess, because the exit status (1 for a violation, 2 for a usage error) is what is asserted.
"""
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
SCRIPT = REPO / "scripts/service/dlq-retention.py"
DAYS_30 = "2592000000"


class DlqRetention(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.tree = pathlib.Path(scratch.name)
        (self.tree / "deploy/kafka").mkdir(parents=True)
        (self.tree / "scripts/compose").mkdir(parents=True)
        self.topics = self.tree / "deploy/kafka/topics.yaml"
        self.init = self.tree / "scripts/compose/kafka-init.sh"
        shutil.copy(REPO / "deploy/kafka/topics.yaml", self.topics)
        shutil.copy(REPO / "scripts/compose/kafka-init.sh", self.init)

    def run_check(self):
        return subprocess.run(
            [sys.executable, str(SCRIPT), "--root", str(self.tree)], capture_output=True, text=True, check=False
        )

    def edit_topics(self, pattern, replacement):
        text = self.topics.read_text()
        edited, count = re.subn(pattern, replacement, text)
        self.assertGreater(count, 0, f"the fixture has no match for {pattern}")
        self.topics.write_text(edited)

    def test_the_repository_passes(self):
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("every dead-letter topic keeps its messages 14 days or more", result.stdout)

    def test_13_days_fails(self):
        self.edit_topics(f"retention.ms: {DAYS_30}.*", "retention.ms: 1123200000")
        result = self.run_check()
        self.assertEqual(result.returncode, 1)
        self.assertIn(
            "the dead-letter topic user.events.v1.dlq keeps its messages 13 days, less than 14 days", result.stdout
        )

    def test_exactly_14_days_passes(self):
        self.edit_topics(f"retention.ms: {DAYS_30}.*", "retention.ms: 1209600000")
        self.assertEqual(self.run_check().returncode, 0)

    def test_infinite_retention_passes(self):
        self.edit_topics(f"retention.ms: {DAYS_30}.*", "retention.ms: -1")
        self.assertEqual(self.run_check().returncode, 0)

    def test_missing_retention_fails(self):
        self.edit_topics(rf"\n\s*retention.ms: {DAYS_30}[^\n]*", "")
        result = self.run_check()
        self.assertEqual(result.returncode, 1)
        self.assertIn("the dead-letter topic user.events.v1.dlq has no retention.ms", result.stdout)

    def test_non_number_fails(self):
        self.edit_topics(f"retention.ms: {DAYS_30}.*", "retention.ms: 30d")
        result = self.run_check()
        self.assertEqual(result.returncode, 1)
        self.assertIn("which is not a number", result.stdout)

    def test_a_topic_that_is_no_dead_letter_topic_may_keep_less(self):
        self.assertEqual(self.topics.read_text().count("retention.ms: 604800000"), 1)
        self.assertEqual(self.run_check().returncode, 0)

    def test_no_dead_letter_topic_fails(self):
        self.edit_topics(r"user\.events\.v1\.dlq", "user.events.v1.rejected")
        result = self.run_check()
        self.assertEqual(result.returncode, 1)
        self.assertIn("no dead-letter topic is declared", result.stdout)

    def test_creation_script_override_below_14_days_fails(self):
        with self.init.open("a") as handle:
            handle.write("# kafka-topics.sh --config retention.ms=86400000\n")
        result = self.run_check()
        self.assertEqual(result.returncode, 1)
        self.assertRegex(result.stdout, r"scripts/compose/kafka-init\.sh:\d+: retention\.ms 86400000 is less than 14 days")

    def test_creation_script_override_of_14_days_passes(self):
        with self.init.open("a") as handle:
            handle.write("# kafka-topics.sh --config retention.ms=1209600000\n")
        self.assertEqual(self.run_check().returncode, 0)

    def test_missing_topic_list_is_a_usage_error(self):
        self.topics.unlink()
        self.assertEqual(self.run_check().returncode, 2)


if __name__ == "__main__":
    unittest.main(verbosity=2)
