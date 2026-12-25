#!/usr/bin/env python3
"""Self-test of release-ci-check.py, run by `make release-ci-check-selftest`.

It proves that the publish precondition of release-image.yml fails closed (a missing, pending, failed, cancelled or
skipped check, a check of another app, an unreadable answer), that the release commit is verified on its parent and
only then, and that the required set is the one of docs/repository-settings.md.
"""
import contextlib
import importlib.util
import io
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


MAIN_SUITE = 11


def run_of(name, status="completed", conclusion="success", app="github-actions", suite=MAIN_SUITE):
    return {
        "name": name,
        "status": status,
        "conclusion": conclusion,
        "app": {"slug": app},
        "check_suite": {"id": suite},
    }


def version_files(version, extra_manifest="", serde="1.0.0"):
    """Cargo.toml and Cargo.lock of a workspace at `version`."""
    return {
        "Cargo.toml": f'[workspace.package]\nversion = "{version}"\n\n[workspace.dependencies]\n'
        f'serde = "1"\n{extra_manifest}',
        "Cargo.lock": f'[[package]]\nname = "serde"\nversion = "{serde}"\nsource = "registry"\n\n'
        f'[[package]]\nname = "service"\nversion = "{version}"\n',
    }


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
            key = "workflow_runs" if "/actions/runs" in command[-1] else "check_runs"
            row = {"check_suite_id": page} if key == "workflow_runs" else run_of("x")
            return json.dumps({key: [row] * size})

        self.assertEqual(len(CHECK.pages("o/r", "commits/abc/check-runs?a=b", "check_runs", run=answer)), 103)

    def test_only_the_checks_of_push_runs_on_main_count(self):
        asked = []

        def answer(*command):
            asked.append(command[-1])
            if "/actions/runs" in command[-1]:
                return json.dumps({"workflow_runs": [{"check_suite_id": MAIN_SUITE}]})
            return json.dumps({"check_runs": [run_of("a"), run_of("b", suite=12)]})

        self.assertEqual([r["name"] for r in CHECK.check_runs("o/r", "abc", run=answer)], ["a"])
        self.assertTrue(any("actions/runs?head_sha=abc&branch=main&event=push&" in url for url in asked), asked)


class CommitToVerify(unittest.TestCase):
    def git(self, subject, changed, parents="parent", after=None):
        files = {"parent": version_files("1.2.2"), "tagged": after or version_files("1.2.3")}

        def run(*command):
            if command[1] == "show":
                commit, path = command[-1].split(":", 1)
                return files[commit][path]
            answers = {
                "rev-parse": "tagged\n",
                "rev-list": f"tagged {parents}\n",
                "log": f"{subject}\n",
                "diff": "".join(f"{path}\0" for path in changed) if "-z" in command else " ".join(changed),
            }
            return answers[command[1]]

        return CHECK.commit_to_verify("v1.2.3", run=run)

    ALL = ["CHANGELOG.md", "Cargo.toml", "Cargo.lock"]
    SUBJECT = "chore(release): v1.2.3 [skip ci]"

    def test_the_release_commit_is_verified_on_its_parent(self):
        self.assertEqual(self.git(self.SUBJECT, self.ALL), ("tagged", "parent"))

    def test_every_other_commit_is_verified_itself(self):
        cases = [
            ("fix(#1): x", ["CHANGELOG.md"], "parent"),
            ("chore(release): v9.9.9 [skip ci]", ["CHANGELOG.md"], "parent"),
            ("chore(release): v1.2.3 [skip ci]", ["CHANGELOG.md", "crates/service/src/main.rs"], "parent"),
            ("chore(release): v1.2.3 [skip ci]", ["CHANGELOG.md"], "parent other"),
            # One file whose name reads as two release files when names are split on spaces.
            ("chore(release): v1.2.3 [skip ci]", ["CHANGELOG.md Cargo.lock"], "parent"),
        ]
        for subject, changed, parents in cases:
            with self.subTest(subject=subject, changed=changed, parents=parents):
                self.assertEqual(self.git(subject, changed, parents), ("tagged", "tagged"))

    def test_a_manifest_or_lock_that_changes_more_than_the_version_is_verified_itself(self):
        cases = {
            "a new dependency": version_files("1.2.3", extra_manifest='rand = "1"\n'),
            "another locked version": version_files("1.2.3", serde="1.0.1"),
            "a locked dependency at the release version": version_files("1.2.3", serde="1.2.3"),
            "another version than the tag": version_files("1.2.4"),
        }
        for case, after in cases.items():
            with self.subTest(case=case):
                self.assertEqual(self.git(self.SUBJECT, self.ALL, after=after), ("tagged", "tagged"))


class ApiErrors(unittest.TestCase):
    def fetches(self, *answers):
        queue = list(answers)

        def fetch():
            answer = queue.pop(0) if len(queue) > 1 else queue[0]
            if answer is None:
                raise subprocess.CalledProcessError(1, "gh", stderr="HTTP 502")
            return answer

        clock = Clock()
        return CHECK.wait_for_checks(fetch, 120, 60, clock=clock, sleep=clock.sleep)

    def test_an_error_is_asked_again(self):
        self.assertIs(self.fetches(None, all_green()), True)

    def test_errors_until_the_time_runs_out_verify_nothing(self):
        self.assertIsNone(self.fetches(None))

    def test_pending_is_undecided_and_failed_is_not(self):
        self.assertIsNone(self.fetches(replaced("Service checks")))
        self.assertIs(self.fetches(replaced("Schemathesis", run_of("Schemathesis", conclusion="failure"))), False)


class Deferral(unittest.TestCase):
    def status(self, outcome, *extra):
        originals = CHECK.commit_to_verify, CHECK.wait_for_checks
        CHECK.commit_to_verify = lambda tag: ("tagged", "parent")
        CHECK.wait_for_checks = lambda *args: outcome
        try:
            return CHECK.main(["--repo", "o/r", "--tag", "v1.2.3", *extra])
        finally:
            CHECK.commit_to_verify, CHECK.wait_for_checks = originals

    def test_only_an_undecided_result_is_left_to_the_next_job(self):
        self.assertEqual(self.status(None, "--defer"), 0)
        self.assertEqual(self.status(None), 1)
        self.assertEqual(self.status(False, "--defer"), 1)


class Arguments(unittest.TestCase):
    def test_a_tag_that_is_no_release(self):
        self.assertEqual(CHECK.main(["--repo", "o/r", "--tag", "main"]), 2)

    def test_a_commit_that_is_no_full_sha(self):
        for commit in ("main", "abc1234", "A" * 40, ""):
            self.assertEqual(CHECK.main(["--repo", "o/r", "--commit", commit]), 2)

    def test_the_checks_of_exactly_the_named_commit_count(self):
        seen = []
        originals = CHECK.check_runs, CHECK.wait_for_checks
        CHECK.check_runs = lambda repo, sha, *_: seen.append((repo, sha))
        CHECK.wait_for_checks = lambda fetch, *_: fetch() or True
        try:
            self.assertEqual(CHECK.main(["--repo", "o/r", "--commit", "a" * 40]), 0)
        finally:
            CHECK.check_runs, CHECK.wait_for_checks = originals
        self.assertEqual(seen, [("o/r", "a" * 40)])

    def test_a_tag_or_a_commit_but_not_both(self):
        for extra in ([], ["--tag", "v1.2.3", "--commit", "a" * 40]):
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                CHECK.main(["--repo", "o/r", *extra])

    def test_a_call_that_cannot_run(self):
        def refuse(tag):
            raise subprocess.CalledProcessError(128, "git", stderr="unknown revision")

        original = CHECK.commit_to_verify
        CHECK.commit_to_verify = refuse
        self.addCleanup(setattr, CHECK, "commit_to_verify", original)
        self.assertEqual(CHECK.main(["--repo", "o/r", "--tag", "v1.2.3"]), 2)


if __name__ == "__main__":
    unittest.main()
