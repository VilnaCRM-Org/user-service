#!/usr/bin/env python3
"""Self-test of check-toolchain-copies.py, run by `make toolchain-copies`."""
import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent / "check-toolchain-copies.py"


class Copies(unittest.TestCase):
    def status(self, qlty):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.2.3"\n', encoding="utf-8")
            (root / ".qlty").mkdir()
            (root / ".qlty/qlty.toml").write_text(qlty, encoding="utf-8")
            return subprocess.run([sys.executable, str(SCRIPT), directory], capture_output=True, check=False).returncode

    def test_only_the_pinned_version_passes(self):
        self.assertEqual(self.status('[runtimes.enabled]\nrust = "1.2.3"\n'), 0)
        self.assertEqual(self.status('[runtimes.enabled]\nrust = "1.2.4"\n'), 1)
        self.assertEqual(self.status('config_version = "0"\n'), 1)


if __name__ == "__main__":
    unittest.main()
