#!/usr/bin/env python3
"""Self-test of soak-check.py, run by `make soak-check-selftest`: the memory gate of publish.yml fails closed."""
import contextlib
import datetime
import importlib.util
import io
import json
import pathlib
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("soak_check", REPO / "scripts/service/soak-check.py")
SOAK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SOAK)

NOW = datetime.datetime(2027, 1, 20, tzinfo=datetime.timezone.utc)
ALL = sorted(SOAK.scenarios())


def soak(number, day, jobs=None, conclusion="success", **other):
    """A run of the given January day; `jobs` maps the scenarios to their conclusions."""
    row = {
        "id": number,
        "event": "schedule",
        "head_branch": "main",
        "head_sha": "0" * 40,
        "html_url": f"run/{number}",
        "created_at": f"2027-01-{day:02}T00:00:00Z",
        "status": "completed",
        "run_attempt": 1,
        "conclusion": conclusion,
        **other,
    }
    return row, dict.fromkeys(ALL, "success") if jobs is None else jobs


def verdict(*runs):
    def api(*command):
        path = command[2]
        if "/workflows/" in path:
            if "status=" in path:
                raise AssertionError("a run that is repeated would be left out")
            return json.dumps({"workflow_runs": [row for row, _ in runs]})
        if path.endswith("/git/ref/heads/main"):
            return json.dumps({"object": {"sha": "a" * 40}})
        if "/compare/" in path:
            if f"/compare/{'a' * 40}..." not in path:
                raise AssertionError("a tag may be called main too")
            return json.dumps({"status": "diverged" if "f" * 40 in path else "behind"})
        jobs = next(jobs for row, jobs in runs if f"/runs/{row['id']}/" in path)
        named = [{"name": f"Soak {name}", "conclusion": result} for name, result in jobs.items()]
        return json.dumps({"jobs": [{"name": "Plan the soak", "conclusion": "success"}, *named]})

    with contextlib.redirect_stdout(io.StringIO()):
        return SOAK.main(["--repo", "o/r"], run=api, now=NOW)


class Gate(unittest.TestCase):
    def test_a_recent_green_soak_of_every_scenario_passes(self):
        self.assertEqual(verdict(soak(1, 10)), 0)

    def test_no_run_stops_the_publish(self):
        self.assertEqual(verdict(), 1)

    def test_an_old_run_stops_the_publish(self):
        self.assertEqual(verdict(soak(1, 5)), 1)

    def test_a_scenario_above_its_budget_stops_the_publish(self):
        self.assertEqual(verdict(soak(1, 10, {**dict.fromkeys(ALL, "success"), ALL[0]: "failure"}, "failure")), 1)

    def test_a_newer_red_run_counts_more_than_an_older_green_one(self):
        self.assertEqual(verdict(soak(1, 10), soak(2, 12, {ALL[0]: "failure"}, "failure")), 1)

    def test_a_newer_green_run_ends_the_stop(self):
        self.assertEqual(verdict(soak(1, 10, None, "failure"), soak(2, 12)), 0)

    def test_a_cancelled_run_stops_the_publish(self):
        self.assertEqual(verdict(soak(1, 10, {}, "cancelled")), 1)

    def test_a_part_of_the_scenarios_is_no_proof(self):
        part = soak(2, 12, {ALL[0]: "success"})
        self.assertEqual(verdict(part), 1)
        self.assertEqual(verdict(part, soak(1, 10)), 0)

    def test_a_run_of_another_event_or_branch_does_not_count(self):
        self.assertEqual(verdict(soak(1, 10, event="pull_request")), 1)
        self.assertEqual(verdict(soak(1, 10, head_branch="topic")), 1)

    def test_a_red_run_still_counts_while_it_is_repeated(self):
        repeated = soak(2, 12, {}, None, status="in_progress", run_attempt=2)
        self.assertEqual(verdict(soak(1, 10), repeated), 1)

    def test_a_first_attempt_that_still_runs_leaves_the_decision_to_the_run_before(self):
        running = soak(2, 12, {}, None, status="in_progress")
        self.assertEqual(verdict(running), 1)
        self.assertEqual(verdict(soak(1, 10), running), 0)

    def test_a_failed_scenario_counts_while_the_others_still_run(self):
        running = soak(2, 12, {**dict.fromkeys(ALL), ALL[0]: "failure"}, None, status="in_progress")
        self.assertEqual(verdict(soak(1, 10), running), 1)

    def test_a_commit_that_is_not_on_main_does_not_count(self):
        self.assertEqual(verdict(soak(1, 10, head_sha="f" * 40)), 1)

    def test_an_answer_that_cannot_be_read_stops_the_publish(self):
        def refused(*command):
            raise SOAK.CallFailed(1, command, stderr="HTTP 403")

        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(SOAK.main(["--repo", "o/r"], run=refused, now=NOW), 2)
            self.assertEqual(SOAK.main(["--repo", "o/r"], run=lambda *_: "{}", now=NOW), 2)

    def test_the_jobs_of_the_workflow_have_the_names_that_the_check_reads(self):
        workflow = (REPO / ".github/workflows/soak.yml").read_text(encoding="utf-8")
        self.assertIn("name: Soak ${{ matrix.scenario }}", workflow)
        self.assertIn("! -name restartUnderLoad.js", workflow)


if __name__ == "__main__":
    unittest.main()
