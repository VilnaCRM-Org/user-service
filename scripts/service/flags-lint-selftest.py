#!/usr/bin/env python3
"""Self-test of the feature-flag linter (FR-30): the negative cases of flags-lint.py on generated trees.

This script mirrors tests/CLI/bats/flags_lint.bats, case for case, so that FR-30 stays covered in pull-request
CI after the Bats suite has left it: `make flags-lint` (a part of `make service-checks`) runs it after the lint
of the repository. Each case copies deploy/flags/{test,prod}.yaml into a temporary tree, mutates it, runs
flags-lint.py with --root on that tree and asserts the exit status and the output that the Bats case asserts.

Usage: flags-lint-selftest.py
Output: one `ok <name>` or `FAIL <name>: <reason>` line per case and a summary.
Exit status: 0 when every case passes, 1 otherwise.
"""
import pathlib
import shutil
import subprocess
import sys
import tempfile

import yaml

ROOT = pathlib.Path(__file__).resolve().parents[2]
LINT = ROOT / "scripts" / "service" / "flags-lint.py"
FLAG = "user-service.k8s-exposure"
FLAG_FILES = ["test.yaml", "prod.yaml"]


class Tree:
    """A temporary tree with copies of the repository flag files, as the setup() of the Bats file makes it."""

    def __init__(self, base):
        self.path = pathlib.Path(base)
        (self.path / "deploy" / "flags").mkdir(parents=True)
        (self.path / "crates" / "x" / "src").mkdir(parents=True)
        for name in FLAG_FILES:
            shutil.copy(ROOT / "deploy" / "flags" / name, self.flags(name))

    def flags(self, name):
        return self.path / "deploy" / "flags" / name

    def edit(self, name, mutate):
        """Parses a flag file, lets `mutate` change the document and writes it back."""
        target = self.flags(name)
        with open(target, encoding="utf-8") as handle:
            document = yaml.safe_load(handle)
        mutate(document)
        with open(target, "w", encoding="utf-8") as handle:
            yaml.safe_dump(document, handle)

    def add_step(self, percent):
        """Appends a rollout step of `percent` per cent to the exposure flag of the test file."""
        step = {"date": "2027-01-01T00:00:00Z", "defaultRule": {"percentage": {"enabled": percent, "disabled": 100 - percent}}}
        self.edit("test.yaml", lambda d: d[FLAG].__setitem__("scheduledRollout", [step]))

    def write(self, relative, text):
        (self.path / relative).write_text(text, encoding="utf-8")

    def sign_record(self):
        self.write("deploy/flags/availability-record.yaml", "signed: true\nsigned_by: owner\nsigned_at: 2027-01-01\n")


def lint(*arguments):
    result = subprocess.run([sys.executable, str(LINT), *arguments], capture_output=True, text=True, check=False)
    return result.returncode, result.stdout + result.stderr


def expect(code, output, status, partial=None, exact=None):
    """Returns the reason of a failure, or None when the status and the output are as asserted."""
    if code != status:
        return f"expected exit status {status}, got {code}; output: {output.strip()!r}"
    if partial is not None and partial not in output:
        return f"output lacks {partial!r}; output: {output.strip()!r}"
    if exact is not None and output != exact:
        return f"expected output {exact!r}, got {output!r}"
    return None


def run_tree(tree, status, partial=None):
    code, output = lint("--root", str(tree.path))
    return expect(code, output, status, partial)


def case_repository_passes(tree):
    code, output = lint("--root", str(ROOT))
    return expect(code, output, 0, exact="")


def case_record_of_the_repository_names_both_targets(_tree):
    """flags-lint accepts a signed record without the keys, so the record of the repository must keep them."""
    with open(ROOT / "deploy" / "flags" / "availability-record.yaml", encoding="utf-8") as handle:
        missing = {"recovery_time", "data_loss"} - set(yaml.safe_load(handle))
    return f"the availability record lacks {sorted(missing)}" if missing else None


def case_off_by_default_with_ladder(tree):
    with open(ROOT / "deploy" / "flags" / "prod.yaml", encoding="utf-8") as handle:
        flag = yaml.safe_load(handle)[FLAG]
    got = flag["defaultRule"]["variation"] + " " + ",".join(str(x) for x in flag["metadata"]["exposureLadder"])
    return None if got == "disabled qa,1,5,25,50,100" else f"expected 'disabled qa,1,5,25,50,100', got {got!r}"


def case_default_serves_on(tree):
    tree.edit("test.yaml", lambda d: d[FLAG]["defaultRule"].__setitem__("variation", "enabled"))
    return run_tree(tree, 1, "the default rule does not serve the off variation")


def case_no_default_rule(tree):
    tree.edit("test.yaml", lambda d: d[FLAG].pop("defaultRule"))
    return run_tree(tree, 1, "the default rule does not serve the off variation")


def case_no_exposure_flag(tree):
    def mutate(d):
        del d[FLAG]
        d["other"] = {"variations": {"on": True, "off": False}, "defaultRule": {"variation": "off"}}

    tree.edit("prod.yaml", mutate)
    return run_tree(tree, 1, f"{FLAG} is not defined")


def case_flag_of_another_service(tree):
    tree.edit("test.yaml", lambda d: d.__setitem__("website.banner", {"variations": {"on": True, "off": False}, "defaultRule": {"variation": "off"}}))
    return run_tree(tree, 1, "website.banner: the name of a flag of this service starts with `user-service.`")


def case_wrong_ladder(tree):
    tree.edit("test.yaml", lambda d: d[FLAG]["metadata"].__setitem__("exposureLadder", ["qa", 1, 10]))
    return run_tree(tree, 1, "must declare metadata.exposureLadder")


def case_code_reads_undefined_flag(tree):
    tree.write("crates/x/src/lib.rs", 'const K: Flag = Flag::off("user-service.removed");\n')
    return run_tree(tree, 1, "flag user-service.removed is read by the code but defined in no deploy flag file")


def case_code_reads_defined_flag(tree):
    tree.write("crates/x/src/lib.rs", f'const K: Flag = Flag::off("{FLAG}");\n')
    return run_tree(tree, 0)


def case_code_reads_flag_of_one_environment(tree):
    tree.write("crates/x/src/lib.rs", 'const K: Flag = Flag::off("user-service.half");\n')
    tree.edit("test.yaml", lambda d: d.__setitem__("user-service.half", {"variations": {"on": True, "off": False}, "defaultRule": {"variation": "off"}}))
    return run_tree(tree, 1, "flag user-service.half is read by the code but not defined in " + str(tree.flags("prod.yaml")))


def case_step_5_without_record(tree):
    tree.add_step(5)
    return run_tree(tree, 0)


def case_step_25_without_record(tree):
    tree.add_step(25)
    return run_tree(tree, 1, "a step above 5 % needs a signed availability record")


def case_step_25_unsigned_record(tree):
    tree.add_step(25)
    tree.write("deploy/flags/availability-record.yaml", "signed: false\n")
    return run_tree(tree, 1)


def case_step_25_signed_record_with_an_empty_target(tree):
    tree.add_step(25)
    tree.sign_record()
    record = tree.path / "deploy/flags/availability-record.yaml"
    record.write_text(record.read_text(encoding="utf-8") + "recovery_time: 1 hour\ndata_loss: ''\n", encoding="utf-8")
    return run_tree(tree, 1, "a step above 5 % needs a signed availability record")


def case_step_25_signed_record(tree):
    tree.add_step(25)
    tree.sign_record()
    return run_tree(tree, 0)


def case_every_step_of_the_ladder(tree):
    """The steps of docs/exposure-ladder.md: 1 and 5 % without a record, the others with a signed one."""
    for percent in (1, 5, 25, 50, 100):
        if percent == 25:
            tree.sign_record()
        tree.add_step(percent)
        reason = run_tree(tree, 0)
        if reason:
            return f"{percent} %: {reason}"
    return None


def case_back_to_zero(tree):
    tree.edit("test.yaml", lambda d: d[FLAG]["targeting"][0].__setitem__("variation", "disabled"))
    return run_tree(tree, 0)


def case_missing_file(tree):
    code, output = lint("--root", str(tree.path), str(tree.flags("missing.yaml")))
    return expect(code, output, 2)


CASES = [
    ("the files of the repository pass", case_repository_passes),
    ("the availability record of the repository names both targets", case_record_of_the_repository_names_both_targets),
    ("the exposure flag is off by default and declares the ladder", case_off_by_default_with_ladder),
    ("a flag whose default rule serves the on variation fails", case_default_serves_on),
    ("a flag without a default rule fails", case_no_default_rule),
    ("a file without the exposure flag fails", case_no_exposure_flag),
    ("a flag with the name of another service fails", case_flag_of_another_service),
    ("a wrong ladder fails", case_wrong_ladder),
    ("a flag that the code reads and no file defines fails", case_code_reads_undefined_flag),
    ("a flag that the code reads and a file defines passes", case_code_reads_defined_flag),
    ("a flag that the code reads and only one environment defines fails", case_code_reads_flag_of_one_environment),
    ("a step of 5 per cent passes without a record", case_step_5_without_record),
    ("a step above 5 per cent fails without a signed record", case_step_25_without_record),
    ("a step above 5 per cent fails with an unsigned record", case_step_25_unsigned_record),
    ("a signed record with an empty target counts as unsigned", case_step_25_signed_record_with_an_empty_target),
    ("a step above 5 per cent passes with a signed record", case_step_25_signed_record),
    ("every step of the exposure ladder passes", case_every_step_of_the_ladder),
    ("the way back to zero passes", case_back_to_zero),
    ("a missing file is a usage error", case_missing_file),
]


def main():
    failed = 0
    for name, case in CASES:
        with tempfile.TemporaryDirectory() as base:
            try:
                reason = case(Tree(pathlib.Path(base) / "tree"))
            except Exception as error:  # pylint: disable=broad-except  # a crashed case is a failed case
                reason = f"{type(error).__name__}: {error}"
        if reason is None:
            print(f"ok {name}")
        else:
            failed += 1
            print(f"FAIL {name}: {reason}")
    print(f"flags-lint-selftest: {len(CASES) - failed} of {len(CASES)} cases passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
