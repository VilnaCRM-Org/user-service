#!/usr/bin/env python3
"""Self-test of platform-readiness.py and memory-budgets.py, run by `make helm-test`."""
import tempfile
import unittest

import yaml
from script_runner import run_script

BLOB = "Ag" + "A" * 700


def run(script, values, *arguments, option="--values"):
    with tempfile.NamedTemporaryFile("w", suffix=".yaml") as file:
        yaml.safe_dump(values, file)
        file.flush()
        where = [option, file.name] if option else [file.name]
        return run_script(script, *arguments, *where)


def values(blob=BLOB, endpoint="https://abc.r2.example"):
    config = {"AVATAR_S3_ENDPOINT": endpoint, "MAIL_SENDER": "noreply@vilna.example"}
    return {"config": config, "sealedSecrets": {"enabled": True, "secret": {"encryptedData": {"APP_SECRET": blob}}}}


class Readiness(unittest.TestCase):
    def check(self, *arguments, **keywords):
        return run("platform-readiness.py", values(*arguments, **keywords), "--env", "test")

    def test_complete_values_pass(self):
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_placeholder_blob_is_refused_by_its_name(self):
        result = self.check(blob="AgPlaceholderReplaceWithKubesealOutput")
        self.assertEqual(result.returncode, 1)
        self.assertIn("sealedSecrets.secret.encryptedData.APP_SECRET", result.stderr)

    def test_a_plaintext_value_is_refused_and_never_printed(self):
        self.assertEqual(self.check(blob="LS0t" + "A" * 700).returncode, 1)
        result = self.check(blob="a-plaintext-password")
        self.assertEqual(result.returncode, 1)
        self.assertNotIn("a-plaintext-password", result.stdout + result.stderr)

    def test_the_kafka_password_must_be_sealed_too(self):
        for blob, status in (("NotSealed" * 8, 1), ("Ag" + "A" * 700, 0)):
            with self.subTest(status):
                complete = {**values(), "vilna-service": {"kafka": {"sealedUsers": {"platform": {"user-service": blob}}}}}
                result = run("platform-readiness.py", complete, "--env", "test")
                self.assertEqual(result.returncode, status, result.stderr)
                self.assertNotIn(blob, result.stdout + result.stderr)

    def test_a_setting_with_a_placeholder_is_refused(self):
        self.assertEqual(self.check(endpoint="https://<account>.r2.example").returncode, 1)

    def test_the_avatar_bucket_needs_both_parts_of_its_token_or_neither(self):
        names = ("AVATAR_S3_ACCESS_KEY_ID", "AVATAR_S3_SECRET_ACCESS_KEY")
        for given, status in ((names, 0), (names[:1], 1), (names[1:], 1)):
            with self.subTest(given):
                changed = values()
                changed["sealedSecrets"]["secret"]["encryptedData"].update(dict.fromkeys(given, BLOB))
                result = run("platform-readiness.py", changed, "--env", "prod")
                self.assertEqual(result.returncode, status, result.stderr)

    def test_the_sender_of_the_mails_must_be_set(self):
        incomplete = values()
        del incomplete["config"]["MAIL_SENDER"]
        result = run("platform-readiness.py", incomplete, "--env", "prod")
        self.assertEqual(result.returncode, 1)
        self.assertIn("MAIL_SENDER", result.stderr)

    def test_the_public_address_of_the_avatars_must_be_set(self):
        for address, status in ((None, 1), ("https://<avatar-host>", 1), ("http://avatars.vilna.example", 1), ("https://avatars.vilna.example", 0)):
            with self.subTest(address=address):
                store = values()
                store["config"].update({"AVATAR_STORAGE_DRIVER": "s3"})
                store["config"].update({"AVATAR_PUBLIC_BASE_URL": address} if address else {})
                result = run("platform-readiness.py", store, "--env", "prod")
                self.assertEqual(result.returncode, status, result.stderr)
                self.assertEqual("AVATAR_PUBLIC_BASE_URL" in result.stderr, status == 1)

    def test_the_relay_needs_the_user_name_and_the_password_or_neither(self):
        for user, password, status in (("login", BLOB, 0), (0, BLOB, 0), ("", BLOB, 1), ("login", None, 1), (None, BLOB, 1), (None, None, 0)):
            with self.subTest(user=user, password=bool(password)):
                relay = values()
                relay["config"].update({} if user is None else {"SMTP_USERNAME": user})
                relay["sealedSecrets"]["secret"]["encryptedData"].update({"SMTP_PASSWORD": password} if password else {})
                result = run("platform-readiness.py", relay, "--env", "prod")
                self.assertEqual(result.returncode, status, result.stderr)

    def test_sealed_secrets_must_be_switched_on(self):
        incomplete = values()
        incomplete["sealedSecrets"]["enabled"] = False
        self.assertEqual(run("platform-readiness.py", incomplete, "--env", "prod").returncode, 1)

    def test_values_without_sealed_data_are_refused(self):
        self.assertEqual(run("platform-readiness.py", {"config": {}}, "--env", "test").returncode, 1)


class Budgets(unittest.TestCase):
    @staticmethod
    def chart(limit):
        size = {"resources": {"limits": {"memory": limit}}}
        return {**size, "workers": {"outbox": {**size, "mailResources": size["resources"]}, "events": size}}

    def test_a_budget_is_four_fifths_of_the_limit(self):
        result = run("memory-budgets.py", self.chart("100Mi"), option=None)
        self.assertEqual(result.stdout.split(), ["app=81920", "outbox-relay=81920", "mail-relay=81920", "consumer=81920"])

    def test_a_missing_or_strange_limit_fails(self):
        self.assertEqual(run("memory-budgets.py", self.chart("100M"), option=None).returncode, 1)
        self.assertEqual(run("memory-budgets.py", {}, option=None).returncode, 1)


if __name__ == "__main__":
    unittest.main()
