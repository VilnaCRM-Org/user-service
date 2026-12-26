#!/usr/bin/env python3
"""Self-test of metric-names.py, run by `make observability-lint`."""
import importlib.util
import pathlib
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("metric_names", REPO / "scripts/service/metric-names.py")
NAMES = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(NAMES)

CATALOGUE = """
impl Counter {
    Self::A => "user_service_requests_total",
}

impl Histogram {
    Self::B => "user_service_duration_seconds",
}
"""


class Exported(unittest.TestCase):
    def test_a_counter_is_known_by_its_name(self):
        self.assertEqual(NAMES.unknown(CATALOGUE, "rate(user_service_requests_total[5m])"), [])

    def test_a_histogram_is_known_by_its_three_series(self):
        text = "user_service_duration_seconds_bucket user_service_duration_seconds_sum user_service_duration_seconds_count"
        self.assertEqual(NAMES.unknown(CATALOGUE, text), [])

    def test_the_bare_name_of_a_histogram_is_no_series(self):
        self.assertEqual(NAMES.unknown(CATALOGUE, "user_service_duration_seconds{}"), ["user_service_duration_seconds"])

    def test_a_counter_has_no_buckets(self):
        self.assertEqual(NAMES.unknown(CATALOGUE, "user_service_requests_total_bucket"), ["user_service_requests_total_bucket"])

    def test_an_unknown_metric_is_reported(self):
        self.assertEqual(NAMES.unknown(CATALOGUE, "user_service_gone_total"), ["user_service_gone_total"])

    def test_the_catalogue_of_the_code_has_the_histogram_of_the_requests(self):
        catalogue = (REPO / "crates/shared/domain/src/metrics.rs").read_text(encoding="utf-8")
        found = NAMES.exported(catalogue)
        self.assertIn("user_service_http_request_duration_seconds_bucket", found)
        self.assertIn("user_service_endpoint_operations_total", found)
        self.assertNotIn("user_service_http_request_duration_seconds", found)


if __name__ == "__main__":
    unittest.main()
