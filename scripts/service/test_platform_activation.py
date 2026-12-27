#!/usr/bin/env python3
"""Self-test of platform-activation.py, run by `make platform-activation`."""
import contextlib
import importlib.util
import io
import pathlib
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("activation", REPO / "scripts/service/platform-activation.py")
ACTIVATION = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ACTIVATION)

VALUES = "deploy/chart/values.yaml"
TOPICS = "deploy/kafka/topics.yaml"


class Activation(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = pathlib.Path(scratch.name)
        for name in (VALUES, TOPICS, *ACTIVATION.ENVIRONMENTS):
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text((REPO / name).read_text(encoding="utf-8"), encoding="utf-8")

    def status(self):
        with contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()):
            return ACTIVATION.main(["--root", str(self.root)])

    def replace(self, name, old, new):
        text = (self.root / name).read_text(encoding="utf-8")
        self.assertIn(old, text)
        (self.root / name).write_text(text.replace(old, new, 1), encoding="utf-8")

    def test_the_files_of_the_repository_fit(self):
        self.assertEqual(self.status(), 0)

    def test_another_retention_or_number_of_partitions_is_found(self):
        for old, new in (("'2592000000'", "'1209600000'"), ("partitions: 3", "partitions: 6")):
            with self.subTest(old):
                before = (self.root / VALUES).read_text(encoding="utf-8")
                self.replace(VALUES, old, new)
                self.assertEqual(self.status(), 1)
                (self.root / VALUES).write_text(before, encoding="utf-8")

    def test_a_topic_on_one_side_only_is_found(self):
        self.replace(TOPICS, "name: notifications", "name: letters")
        self.assertEqual(self.status(), 1)

    def test_an_environment_only_switches_the_declaration_on(self):
        for text, status in (("{enabled: true, sealedUsers: {platform: {user-service: blob}}}", 0), ("{topics: []}", 1)):
            with self.subTest(text):
                (self.root / ACTIVATION.ENVIRONMENTS[0]).write_text(f"vilna-service: {{kafka: {text}}}\n", encoding="utf-8")
                self.assertEqual(self.status(), status)

    def test_an_unreadable_file_is_no_pass(self):
        (self.root / TOPICS).write_text("topics:\n", encoding="utf-8")
        self.assertEqual(self.status(), 2)


if __name__ == "__main__":
    unittest.main()
