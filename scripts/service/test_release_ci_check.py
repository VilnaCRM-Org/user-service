#!/usr/bin/env python3
"""Self-test of release-ci-check.py, run by `make release-ci-check-selftest`.

It proves that the publish precondition of release-image.yml fails closed (a missing, pending, failed, cancelled or
skipped check, a check of another app, an unreadable answer), that the release commit is verified on its parent and
only then, and that the required set is the one of docs/repository-settings.md.
"""
import importlib.util
import json
import pathlib
import re
import subprocess
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("release_ci_check", REPO / "scripts/service/release-ci-check.py")
CHECK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECK)

PULL_REQUEST_ONLY = {"Pull-request title", "Dependency review"}


def run_of(name, status="completed", conclusion="success", app="github-actions"):
    return {"name": name, "status": status, "conclusion": conclusion, "app": {"slug": app}}


def all_green():
    return [run_of(name) for name in CHECK.REQUIRED]


def replaced(name, *runs):
    return [r for r in all_green() if r["name"] != name] + list(runs)


class Clock:
    def __init__(self):
        self.now = 0

    def __call__(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


def waited(answers, timeout=120):
    clock = Clock()
    queue = list(answers)

    def fetch():
        return queue.pop(0) if len(queue) > 1 else queue[0]

    return CHECK.wait_for_checks(fetch, timeout, 60, clock=clock, sleep=clock.sleep)


class RequiredSet(unittest.TestCase):
    def test_it_is_the_required_column_of_the_document(self):
        text = (REPO / "docs/repository-settings.md").read_text()
        rows = re.findall(r"^\| `[a-z0-9-]+` \| ([^|]+?) \| [^|]+ \| yes\b", text, re.MULTILINE)
        self.assertEqual(sorted(CHECK.REQUIRED), sorted(set(rows) - PULL_REQUEST_ONLY))

    def test_the_publications_are_not_required(self):
        self.assertFalse([name for name in CHECK.REQUIRED if "CodeQL" in name or "Qlty" in name])


class Verdict(unittest.TestCase):
    def test_every_required_check_succeeded(self):
        self.assertTrue(waited([all_green() + [run_of("CodeQL (rust)", conclusion="failure")]]))

    def test_no_check_at_all(self):
        self.assertFalse(waited([[]]))

    def test_one_missing(self):
        self.assertFalse(waited([replaced("Service checks")]))

    def test_one_still_pending(self):
        self.assertFalse(waited([replaced("Service checks", run_of("Service checks", "in_progress", None))]))

    def test_a_pending_one_that_succeeds_in_time(self):
        pending = replaced("Service checks", run_of("Service checks", "queued", None))
        self.assertTrue(waited([pending, all_green()]))

    def test_a_result_that_is_not_success(self):
        for conclusion in ("failure", "cancelled", "skipped", "neutral", "timed_out", "action_required", "stale"):
            with self.subTest(conclusion=conclusion):
                self.assertFalse(waited([replaced("Schemathesis", run_of("Schemathesis", conclusion=conclusion))]))

    def test_one_failed_run_beside_a_successful_one(self):
        self.assertFalse(waited([all_green() + [run_of("Advisory audit", conclusion="failure")]]))

    def test_a_check_of_another_app_does_not_count(self):
        self.assertFalse(waited([replaced("Secrets scan", run_of("Secrets scan", app="someone-else"))]))


class Pages(unittest.TestCase):
    def test_every_page_is_read(self):
        def answer(*command):
            page = int(command[-1].rsplit("=", 1)[1])
            size = CHECK.PAGE_SIZE if page == 1 else 3
            return json.dumps({"check_runs": [run_of("x")] * size})

        self.assertEqual(len(CHECK.check_runs("o/r", "abc", run=answer)), CHECK.PAGE_SIZE + 3)


class CommitToVerify(unittest.TestCase):
    def git(self, subject, changed, parents="parent"):
        def run(*command):
            answers = {
                "rev-parse": "tagged\n",
                "rev-list": f"tagged {parents}\n",
                "log": f"{subject}\n",
                "diff": "".join(f"{path}\n" for path in changed),
            }
            return answers[command[1]]

        return CHECK.commit_to_verify("v1.2.3", run=run)

    def test_the_release_commit_is_verified_on_its_parent(self):
        self.assertEqual(
            self.git("chore(release): v1.2.3 [skip ci]", ["CHANGELOG.md", "Cargo.toml", "Cargo.lock"]),
            ("tagged", "parent"),
        )

    def test_every_other_commit_is_verified_itself(self):
        cases = [
            ("fix(#1): x", ["CHANGELOG.md"], "parent"),
            ("chore(release): v9.9.9 [skip ci]", ["CHANGELOG.md"], "parent"),
            ("chore(release): v1.2.3 [skip ci]", ["CHANGELOG.md", "crates/service/src/main.rs"], "parent"),
            ("chore(release): v1.2.3 [skip ci]", ["CHANGELOG.md"], "parent other"),
        ]
        for subject, changed, parents in cases:
            with self.subTest(subject=subject, changed=changed, parents=parents):
                self.assertEqual(self.git(subject, changed, parents), ("tagged", "tagged"))


class Arguments(unittest.TestCase):
    def test_a_tag_that_is_no_release(self):
        self.assertEqual(CHECK.main(["--repo", "o/r", "--tag", "main"]), 2)

    def test_a_call_that_cannot_run(self):
        def refuse(tag):
            raise subprocess.CalledProcessError(128, "git", stderr="unknown revision")

        original = CHECK.commit_to_verify
        CHECK.commit_to_verify = refuse
        self.addCleanup(setattr, CHECK, "commit_to_verify", original)
        self.assertEqual(CHECK.main(["--repo", "o/r", "--tag", "v1.2.3"]), 2)


if __name__ == "__main__":
    unittest.main()
