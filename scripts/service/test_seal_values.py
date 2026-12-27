#!/usr/bin/env python3
"""Self-test of seal-values.py, run by `make helm-test`: what is sealed for whom, and when nothing is."""
import base64
import contextlib
import hashlib
import importlib.util
import io
import json
import os
import pathlib
import subprocess
import tempfile
import unittest

import yaml

REPO = pathlib.Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("seal_values", REPO / "scripts/service/seal-values.py")
SEAL = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SEAL)

# Stands in for kubeseal: the "blob" is the arguments and the value, so a test can read both.
KUBESEAL = """#!/usr/bin/env python3
import base64, json, os, sys
if "--version" in sys.argv:
    sys.exit(0)
if os.environ.get("REFUSED", "-") in sys.argv:
    sys.exit(1)
print(base64.b64encode(json.dumps([sys.argv[1:], sys.stdin.read()]).encode()).decode())
"""


class Sealing(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.base = pathlib.Path(folder.name)
        tool = self.base / "kubeseal"
        tool.write_text(KUBESEAL, encoding="utf-8")
        tool.chmod(0o755)
        path = os.environ["PATH"]
        self.addCleanup(os.environ.__setitem__, "PATH", path)
        os.environ["PATH"] = f"{self.base}:{path}"
        self.cert = str(self.base / "cluster.pem")
        subject = ("-subj", "/CN=test", "-days", "1", "-keyout", str(self.base / "key.pem"), "-out", self.cert)
        subprocess.run(("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", *subject), check=True, capture_output=True)
        der = subprocess.run(("openssl", "x509", "-in", self.cert, "-outform", "DER"), check=True, capture_output=True)
        self.sum = hashlib.sha256(der.stdout).hexdigest()

    def seal(self, environment, *more, answer="given", wanted=None):
        """The exit status and, for each printed name, the namespace, the Secret and the value."""
        out, err = io.StringIO(), io.StringIO()
        give = answer if callable(answer) else lambda prompt: answer
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            arguments = ("--env", environment, "--cert", self.cert, *more)
            status = SEAL.main(arguments, ask=give, wanted=lambda stack: wanted or self.sum)
        found = {}
        for line in out.getvalue().splitlines():
            if line.startswith("#"):
                continue
            name, blob = line.rsplit(": ", 1)
            arguments, value = json.loads(base64.b64decode(blob))
            self.assertNotIn(value, " ".join(arguments))
            option = dict(zip(arguments, arguments[1:]))
            self.assertEqual((option["--scope"], option["--cert"]), ("strict", self.cert))
            found[name] = (option["--namespace"], option["--name"], value)
        return status, found, out.getvalue(), err.getvalue()

    def check_shared(self, found, namespace, kafka, valkey):
        data = "sealedSecrets.secret.encryptedData."
        password = found["databases.users.encryptedPassword"][2]
        self.assertEqual(found["databases.users.encryptedPassword"][:2], ("databases", "users-login"))
        self.assertEqual(found["databases.users.copy.encryptedPassword"], (namespace, "pg-role-users", password))
        self.assertIn(f"//users:{password}@", found[data + "DATABASE_URL"][2])
        password = found[data + "KAFKA_SASL_PASSWORD"][2]
        there = found["vilna-service.kafka.sealedUsers.platform.user-service"]
        self.assertEqual(there, (kafka, "kafka-user-user-service", password))
        self.assertRegex(password, r"^[0-9a-f]{64}$")
        password = found[data + "VALKEY_URL"][2].split("//user-service:")[1].split("@")[0]
        scheme, store = ("rediss", "6379/0") if valkey == "valkey-test" else ("rediss+sentinel", "26379/valkey")
        address = found[data + "VALKEY_URL"][2]
        self.assertTrue(address.startswith(f"{scheme}://") and address.endswith(f"cluster.local:{store}"), address)
        there = found["valkey, sealed.acl.user-service"]
        self.assertEqual(there, (valkey, "valkey-acl", hashlib.sha256(password.encode()).hexdigest()))

    def test_every_value_is_sealed_for_its_place(self):
        for environment, names in (("test", ("user-service-test", "kafka-test", "valkey-test")), ("prod", ("user-service", "kafka", "valkey"))):
            with self.subTest(environment):
                status, found, _, _ = self.seal(environment)
                self.assertEqual(status, 0)
                self.check_shared(found, *names)
                values = [value for _, _, value in found.values()]
                self.assertTrue(all(values))
                for pair in ("jwt", "oauth"):
                    path = f"sealedSecrets.keys.{pair}.encryptedData."
                    private, public = found[path + "private.pem"], found[path + "public.pem"]
                    self.assertEqual(private[:2], (names[0], f"user-service-{pair}-keys"))
                    given = subprocess.run(("openssl", "rsa", "-pubout"), input=private[2].encode(), check=True, capture_output=True)
                    self.assertEqual(given.stdout.decode(), public[2])

    def test_the_values_file_and_the_script_name_the_same_values(self):
        for environment in ("test", "prod"):
            with self.subTest(environment):
                text = (REPO / f"deploy/chart/values-{environment}.yaml").read_text(encoding="utf-8")
                values = yaml.safe_load(text)
                wanted = set()
                nodes = [("sealedSecrets", values["sealedSecrets"])]
                while nodes:
                    path, node = nodes.pop()
                    for key, value in node.items():
                        if isinstance(value, dict):
                            nodes.append((f"{path}.{key}", value))
                        elif "encryptedData" in path:
                            wanted.add(f"{path}.{key}")
                _, found, _, _ = self.seal(environment)
                made = {name for name in found if name.startswith("sealedSecrets.")}
                # Both may start without the values that are asked for (docs/platform.md, "What a dark service may start
                # without"); platform-readiness.py checks that no half of a pair is left.
                asked = ("AVATAR_S3_ACCESS_KEY_ID", "AVATAR_S3_SECRET_ACCESS_KEY", "SMTP_PASSWORD")
                optional = {"sealedSecrets.secret.encryptedData." + name for name in asked}
                self.assertEqual(made - optional, wanted - optional)
                self.assertLessEqual(wanted, made)

    def test_the_smoke_client_is_for_test_only(self):
        _, found, out, _ = self.seal("test")
        identifier = found["sealedSecrets.smokeClient.encryptedData.client-id"][2]
        secret = found["sealedSecrets.smokeClient.encryptedData.client-secret"][2]
        self.assertEqual(identifier, "post-deploy-gate")
        again = self.seal("test")[1]
        self.assertEqual(again["sealedSecrets.smokeClient.encryptedData.client-id"][2], identifier)
        self.assertNotEqual(again["sealedSecrets.smokeClient.encryptedData.client-secret"][2], secret)
        self.assertNotIn(secret, out)
        self.assertNotIn("smoke", self.seal("prod")[2])

    def test_a_file_with_a_second_certificate_seals_nothing(self):
        path = pathlib.Path(self.cert)
        path.write_text(path.read_text(encoding="utf-8") * 2, encoding="utf-8")
        status, _, out, err = self.seal("prod")
        self.assertNotEqual(status, 0)
        self.assertEqual(out, "")
        self.assertIn("one certificate and nothing else", err)

    def test_a_certificate_of_another_cluster_seals_nothing(self):
        status, found, _, err = self.seal("test", wanted="0" * 64)
        self.assertEqual((status, found), (2, {}))
        self.assertIn("not the certificate of this cluster", err)

    def test_one_failed_value_prints_nothing(self):
        os.environ["REFUSED"] = "valkey-acl"
        self.addCleanup(os.environ.pop, "REFUSED")
        self.assertEqual(self.seal("test")[:2], (1, {}))

    def test_an_empty_answer_leaves_the_value_out(self):
        status, found, _, err = self.seal("prod", answer="")
        self.assertEqual(status, 0)
        self.assertFalse([name for name in found if "AVATAR" in name or "SMTP" in name])
        self.assertIn("SMTP_PASSWORD: left out", err)
        half = self.seal("prod", answer=lambda prompt: "given" if "KEY_ID" in prompt else "")
        self.assertEqual(half[:2], (1, {}))

    def test_values_can_follow_later_without_new_keys(self):
        status, found, _, _ = self.seal("prod", "--asked-only")
        self.assertEqual(status, 0)
        names = {name.rsplit(".", 1)[1] for name in found}
        self.assertEqual(names, {"AVATAR_S3_ACCESS_KEY_ID", "AVATAR_S3_SECRET_ACCESS_KEY", "SMTP_PASSWORD"})


if __name__ == "__main__":
    unittest.main()
