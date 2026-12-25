#!/usr/bin/env python3
"""Self-test of deployed-suite.sh with a stand-in for docker: the refused addresses, and what a suite may send to production."""
import os
import pathlib
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name("deployed-suite.sh")


def suite(*arguments, **environment):
    """The exit status, and the arguments that docker would get."""
    with tempfile.TemporaryDirectory() as folder:
        docker = pathlib.Path(folder) / "docker"
        docker.write_text('#!/bin/sh\nprintf "%s\\n" "$@"\n', encoding="utf-8")
        docker.chmod(0o755)
        path = f"{folder}{os.pathsep}{os.environ['PATH']}"
        images = {"K6_IMAGE": "k6-image", "SCHEMATHESIS_IMAGE": "schemathesis-image"}
        done = subprocess.run(
            [str(SCRIPT), *arguments], env={"PATH": path, **images, **environment}, capture_output=True, text=True, check=False
        )
    return done.returncode, done.stdout.splitlines()


class Suite(unittest.TestCase):
    def test_an_address_that_is_no_plain_https_address_starts_nothing(self):
        for site in (
            "",
            "http://api.example",
            "https://api.example/path",
            "https://user:pass@api.example",
            "https://api.example;id",
            "https://x' in *) echo INJECTED;; esac; case '",
            "https://api.example\nhttps://other.example",
        ):
            with self.subTest(site=site):
                self.assertEqual(suite("smoke", SITE_URL=site), (2, []))

    def test_http_needs_the_switch(self):
        code, arguments = suite("smoke", SITE_URL="http://localhost:8080", ALLOW_HTTP="1")
        self.assertEqual(code, 0)
        self.assertIn("BASE_URL=http://localhost:8080", arguments)

    def test_the_smoke_only_reads_in_production(self):
        self.assertIn("READ_ONLY=1", suite("smoke", "--prod-safe", SITE_URL="https://api.example/")[1])
        self.assertIn("READ_ONLY=", suite("smoke", SITE_URL="https://api.example/")[1])

    def test_schemathesis_starts_no_sign_in_in_production(self):
        excluded = "--exclude-path-regex=^/api/(auth/social|oauth/authorize)"
        safe = suite("schemathesis", "--prod-safe", SITE_URL="https://api.example")[1]
        full = suite("schemathesis", SITE_URL="https://api.example")[1]
        self.assertIn(excluded, safe)
        self.assertNotIn(excluded, full)
        for arguments in (safe, full):
            self.assertIn("--include-method=GET", arguments)

    def test_an_unknown_suite_or_option_is_a_usage_error(self):
        self.assertEqual(suite("other", SITE_URL="https://api.example")[0], 2)
        self.assertEqual(suite("smoke", "--other", SITE_URL="https://api.example")[0], 2)


if __name__ == "__main__":
    unittest.main()
