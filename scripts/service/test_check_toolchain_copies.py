#!/usr/bin/env python3
"""Self-test of check-toolchain-copies.py, run by `make toolchain-copies`."""
import contextlib
import importlib.util
import io
import pathlib
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "check_toolchain_copies", pathlib.Path(__file__).resolve().parent / "check-toolchain-copies.py"
)
CHECK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECK)


class Copies(unittest.TestCase):
    def status(self, qlty):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.2.3"\n', encoding="utf-8")
            (root / ".qlty").mkdir()
            (root / ".qlty/qlty.toml").write_text(qlty, encoding="utf-8")
            quiet = io.StringIO()
            with contextlib.redirect_stdout(quiet), contextlib.redirect_stderr(quiet):
                return CHECK.main([directory])

    def test_only_the_pinned_version_passes(self):
        self.assertEqual(self.status('[runtimes.enabled]\nrust = "1.2.3"\n'), 0)
        self.assertEqual(self.status('[runtimes.enabled]\nrust = "1.2.4"\n'), 1)
        self.assertEqual(self.status('config_version = "0"\n'), 1)


if __name__ == "__main__":
    unittest.main()
