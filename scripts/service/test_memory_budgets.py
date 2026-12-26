#!/usr/bin/env python3
"""Self-test of memory-budgets.py, run by `make soak-check-selftest`."""
import importlib.util
import pathlib
import unittest

import yaml

REPO = pathlib.Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("memory_budgets", REPO / "scripts/service/memory-budgets.py")
MEMORY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MEMORY)


class Budgets(unittest.TestCase):
    def test_the_smaller_limit_of_the_environments_decides_for_each_process(self):
        one = {"app": 100, "outbox-relay": 300, "mail-relay": 5, "consumer": 7}
        two = {"app": 200, "outbox-relay": 30, "mail-relay": 5, "consumer": 8}
        self.assertEqual(MEMORY.smallest([one, two]), {"app": 100, "outbox-relay": 30, "mail-relay": 5, "consumer": 7})

    def test_the_budgets_fit_every_environment_of_the_chart(self):
        limits = [MEMORY.budgets(yaml.safe_load(path.read_text(encoding="utf-8"))) for path in MEMORY.VALUES]
        self.assertEqual([path.name for path in MEMORY.VALUES], ["values-test.yaml", "values-prod.yaml"])
        for name, budget in MEMORY.smallest(limits).items():
            self.assertTrue(all(budget <= found[name] for found in limits))

    def test_a_limit_without_a_unit_is_refused(self):
        with self.assertRaises(ValueError):
            MEMORY.kibibytes("256")


if __name__ == "__main__":
    unittest.main()
