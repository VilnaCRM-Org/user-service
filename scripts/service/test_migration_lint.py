#!/usr/bin/env python3
"""Self-test of migration-lint.py, run by `make migration-lint`.

Each case writes migrations into a scratch directory and runs the script on it as a subprocess, because the exit
status (1 for a violation) and the `file:line: reason` message are what is asserted.
"""
import pathlib
import subprocess
import sys
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
SCRIPT = REPO / "scripts/service/migration-lint.py"
PLAIN = "builds an index on an existing table without CONCURRENTLY"
CREATE_USERS = "CREATE TABLE users (id UUID PRIMARY KEY, email TEXT NOT NULL);\n"


class MigrationLint(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.dir = pathlib.Path(scratch.name)

    def write(self, name, sql):
        (self.dir / f"{name}.up.sql").write_text(sql)

    def run_lint(self, *paths):
        args = [str(p) for p in paths] or [str(self.dir)]
        return subprocess.run([sys.executable, str(SCRIPT), *args], capture_output=True, text=True, check=False)

    def test_the_repository_passes_or_names_only_the_index_rule(self):
        result = subprocess.run([sys.executable, str(SCRIPT)], capture_output=True, text=True, check=False, cwd=REPO)
        self.assertIn(result.returncode, (0, 1), result.stderr)
        for line in result.stdout.splitlines():
            if ".up.sql:" in line:
                self.assertIn(PLAIN, line)

    def test_a_plain_index_on_a_table_of_an_earlier_migration_fails(self):
        self.write("20270101000000_create_users", CREATE_USERS)
        self.write("20270102000000_index_users", "CREATE INDEX users_email_idx ON users (email);\n")
        result = self.run_lint()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("20270102000000_index_users.up.sql:1: " + PLAIN, result.stdout)

    def test_a_unique_and_an_unnamed_plain_index_fail(self):
        self.write("20270101000000_create_users", CREATE_USERS)
        self.write("20270102000000_index_users", "CREATE UNIQUE INDEX IF NOT EXISTS u ON ONLY public.users (email);\n\nCREATE INDEX ON users (id);\n")
        result = self.run_lint()
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn("index_users.up.sql:1: " + PLAIN, result.stdout)
        self.assertIn("index_users.up.sql:3: " + PLAIN, result.stdout)

    def test_the_table_name_is_matched_whatever_its_quoting_and_case(self):
        self.write("20270101000000_create_users", 'CREATE TABLE IF NOT EXISTS "Users" (id UUID);\n')
        self.write("20270102000000_index_users", "CREATE INDEX users_id_idx ON USERS (id);\n")
        self.assertEqual(self.run_lint().returncode, 1)

    def test_a_concurrent_index_passes(self):
        self.write("20270101000000_create_users", CREATE_USERS)
        self.write(
            "20270102000000_index_users",
            "-- no-transaction\nCREATE INDEX CONCURRENTLY IF NOT EXISTS users_email_idx ON users (email);\n",
        )
        result = self.run_lint()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_a_plain_index_on_a_table_that_the_same_migration_creates_passes(self):
        self.write("20270101000000_create_users", CREATE_USERS + "CREATE INDEX users_email_idx ON users (email);\n")
        self.assertEqual(self.run_lint().returncode, 0)

    def test_a_table_that_a_later_migration_creates_does_not_count(self):
        self.write("20270101000000_index_users", "CREATE INDEX users_email_idx ON users (email);\n")
        self.write("20270102000000_create_users", CREATE_USERS)
        self.assertEqual(self.run_lint().returncode, 0)

    def test_an_index_in_a_comment_is_ignored(self):
        self.write("20270101000000_create_users", CREATE_USERS)
        self.write("20270102000000_note", "-- CREATE INDEX users_email_idx ON users (email);\nALTER TABLE users ADD COLUMN age INT;\n")
        self.assertEqual(self.run_lint().returncode, 0)

    def test_a_single_file_is_read_against_its_siblings(self):
        self.write("20270101000000_create_users", CREATE_USERS)
        self.write("20270102000000_index_users", "CREATE INDEX users_email_idx ON users (email);\n")
        result = self.run_lint(self.dir / "20270102000000_index_users.up.sql")
        self.assertEqual(result.returncode, 1, result.stdout)

    def test_the_older_rules_still_fail(self):
        self.write("20270101000000_create_users", CREATE_USERS)
        self.write("20270102000000_drop", "ALTER TABLE users DROP COLUMN email;\n")
        self.write("20270103000000_not_null", "ALTER TABLE users ADD COLUMN age INT NOT NULL;\n")
        result = self.run_lint()
        self.assertEqual(result.returncode, 1)
        self.assertIn("drops an object", result.stdout)
        self.assertIn("adds a NOT NULL column without a default", result.stdout)


if __name__ == "__main__":
    unittest.main()
