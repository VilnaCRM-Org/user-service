#!/usr/bin/env python3
"""Self-test of chart-schemas.sh with stand-ins for docker and curl: nothing reads the network.

Usage: python3 scripts/service/test_chart_schemas.py        (part of `make helm-test`)
"""

import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SERVICE = Path(__file__).resolve().parent
RENDER = """\
---
apiVersion: v1
kind: Service
---
apiVersion: monitoring.example.org/v1
kind: Probe
"""
DOCKER = """\
#!/usr/bin/env bash
[[ -f "${STUB}/render" ]] && cat "${STUB}/render"
"""
# Answers with the file named like the last part of the URL, or with 404; STUB/refused gives 429 for every request.
CURL = """\
#!/usr/bin/env bash
while [[ $# -gt 1 ]]; do [[ "$1" != --output ]] || output="$2"; shift; done
if [[ -f "${STUB}/refused" ]]; then printf 429
elif [[ -f "${STUB}/${1##*/}" ]]; then cp "${STUB}/${1##*/}" "${output}"; printf 200
else printf 404; fi
"""


class ChartSchemas(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.root)
        self.stub = self.root / "stub"
        service = self.root / "scripts/service"
        for directory in (self.stub, service, self.root / "deploy/chart"):
            directory.mkdir(parents=True)
        for name in ("chart-schemas.sh", "helm-test.sh"):
            shutil.copy(SERVICE / name, service)
        (self.root / "deploy/chart/Chart.yaml").touch()
        for name, text in (("docker", DOCKER), ("curl", CURL)):
            (self.stub / name).write_text(text)
            (self.stub / name).chmod(0o755)
        self.source("service-v1.json", {"properties": {"description": {"type": "string", "description": "text"}}})
        self.source("probe_v1.json", {"type": "object", "description": "text"})
        (self.stub / "render").write_text(RENDER)
        self.schemas = service / "chart-schemas"
        self.assertEqual(self.refresh("1.0.0").returncode, 0)

    def source(self, name, schema):
        (self.stub / name).write_text(json.dumps(schema))

    def refresh(self, version):
        env = {**os.environ, "STUB": str(self.stub), "PATH": f"{self.stub}:{os.environ['PATH']}"}
        env |= {"KUBERNETES_SCHEMA_VERSION": version, "DOCKER": "docker"}
        script = self.root / "scripts/service/chart-schemas.sh"
        return subprocess.run([script], env=env, capture_output=True, text=True, check=False)

    def files(self):
        return {str(p.relative_to(self.schemas)): p.read_text() for p in self.schemas.rglob("*") if p.is_file()}

    def refused(self, version, message):
        before = self.files()
        result = self.refresh(version)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(message, result.stderr)
        self.assertEqual(self.files(), before)

    def test_writes_each_kind_without_its_descriptions(self):
        files = self.files()
        self.assertEqual(files["v1.0.0/service-v1.schema"], '{"properties":{"description":{"type":"string"}}}\n')
        self.assertEqual(files["v1.0.0/probe-monitoring-v1.schema"], '{"type":"object"}\n')
        self.assertEqual(len(files["v1.0.0/SHA256SUMS"].splitlines()), 2)

    def test_a_second_run_changes_nothing(self):
        before = self.files()
        self.assertEqual(self.refresh("1.0.0").returncode, 0)
        self.assertEqual(self.files(), before)

    def test_a_changed_source_is_refused(self):
        self.source("service-v1.json", {})
        self.refused("1.0.0", "the source of service-v1.schema has changed")

    def test_another_kubernetes_version_renews_its_own_kinds_only(self):
        self.source("service-v1.json", {})
        self.assertEqual(self.refresh("1.1.0").returncode, 0)
        self.assertEqual(self.files()["v1.1.0/service-v1.schema"], "{}\n")
        self.source("probe_v1.json", {})
        self.refused("1.2.0", "the source of probe-monitoring-v1.schema has changed")

    def test_a_refused_download_replaces_nothing(self):
        (self.stub / "refused").touch()
        self.refused("1.0.0", "could not be downloaded (429)")

    def test_a_kind_without_a_source_is_refused(self):
        (self.stub / "probe_v1.json").unlink()
        self.refused("1.0.0", "neither source has a schema of monitoring.example.org/v1 probe")

    def test_two_groups_with_one_name_are_refused(self):
        with (self.stub / "render").open("a") as render:
            render.write("---\napiVersion: monitoring.example.net/v1\nkind: Probe\n")
        self.refused("1.0.0", "share the name probe-monitoring-v1.schema")

    def test_a_failed_render_replaces_nothing(self):
        (self.stub / "render").unlink()
        self.refused("1.0.0", "")


if __name__ == "__main__":
    unittest.main()
