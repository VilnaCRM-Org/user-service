#!/usr/bin/env python3
"""Self-test of the exception of pooler-safety.py, run by `make pooler-safety`."""
import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent / "pooler-safety.py"
EXEMPT = "crates/service/src/command/migrate/lock.rs"


class Exception_(unittest.TestCase):
    def status(self, path, statement):
        with tempfile.TemporaryDirectory() as directory:
            source = pathlib.Path(directory) / path
            source.parent.mkdir(parents=True)
            source.write_text(f'const S: &str = "{statement}";\n', encoding="utf-8")
            return subprocess.run([sys.executable, str(SCRIPT)], cwd=directory, capture_output=True, check=False).returncode

    def test_the_lock_wait_of_the_migrator_passes_in_its_file_only(self):
        for statement in ("SET lock_timeout = 500", "SET lock_timeout = 0", "RESET lock_timeout"):
            with self.subTest(statement=statement):
                self.assertEqual(self.status(EXEMPT, statement), 0)
                self.assertEqual(self.status("crates/service/src/command/other.rs", statement), 1)

    def test_any_other_session_statement_of_that_file_fails(self):
        for statement in ("SET statement_timeout = 0", "SET lock_timeout = 0; SET role = owner", "LISTEN events"):
            with self.subTest(statement=statement):
                self.assertEqual(self.status(EXEMPT, statement), 1)


if __name__ == "__main__":
    unittest.main()
