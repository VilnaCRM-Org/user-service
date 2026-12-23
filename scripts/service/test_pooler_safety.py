#!/usr/bin/env python3
"""Self-test of the exception of pooler-safety.py, run by `make pooler-safety`."""
import contextlib
import importlib.util
import io
import os
import pathlib
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "pooler_safety", pathlib.Path(__file__).resolve().parent / "pooler-safety.py"
)
CHECK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECK)
EXEMPT = "crates/service/src/command/migrate/lock.rs"


class DirectSession(unittest.TestCase):
    def status(self, path, statement):
        with tempfile.TemporaryDirectory() as directory:
            source = pathlib.Path(directory) / path
            source.parent.mkdir(parents=True)
            source.write_text(f'const S: &str = "{statement}";\n', encoding="utf-8")
            quiet = io.StringIO()
            before = os.getcwd()
            os.chdir(directory)
            try:
                with contextlib.redirect_stdout(quiet), contextlib.redirect_stderr(quiet):
                    return CHECK.main([])
            finally:
                os.chdir(before)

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
