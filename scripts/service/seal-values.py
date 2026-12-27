#!/usr/bin/env python3
"""Make and seal every secret value of one environment (docs/secrets.md, "Seal all values of an environment").

Usage: seal-values.py --env <test|prod> --cert <certificate of the cluster> [--asked-only]

--asked-only seals only the values that Cloudflare and Brevo show, to add them later without new keys and passwords.

The owner runs it on their own computer; it needs `kubeseal` and `openssl`. It first compares the certificate with the
SHA-256 that bootstrap-infrastructure names for the cluster, because `kubeseal` accepts any certificate. Then it asks for the
values that Cloudflare and Brevo show (an empty answer leaves that value out) and makes all others. The printed lines hold
sealed values only, which are no secret. No secret value is shown, stored in a file or put on a command line.

Exit status: 0 everything is sealed; 1 a value could not be made or sealed; 2 usage error, a missing tool or a wrong
certificate.
"""
import argparse
import base64
import getpass
import hashlib
import pathlib
import re
import secrets
import subprocess
import sys
import urllib.request

SETTINGS = "https://raw.githubusercontent.com/VilnaCRM-Org/bootstrap-infrastructure/main/pulumi/clusters/Pulumi.{}.yaml"
CLUSTERS = {
    "test": {
        "stack": "rehearsal",
        "namespace": "user-service-test",
        "kafka": "kafka-test",
        "valkey": "valkey-test",
        "cache": ("rediss", "valkey-0.valkey-test.svc.cluster.local", 6379, "0"),
        "asked": ("AVATAR_S3_ACCESS_KEY_ID", "AVATAR_S3_SECRET_ACCESS_KEY"),
    },
    "prod": {
        "stack": "main",
        "namespace": "user-service",
        "kafka": "kafka",
        "valkey": "valkey",
        "cache": ("rediss+sentinel", "valkey-sentinel.valkey.svc.cluster.local", 26379, "valkey"),
        "asked": ("AVATAR_S3_ACCESS_KEY_ID", "AVATAR_S3_SECRET_ACCESS_KEY", "SMTP_PASSWORD"),
    },
}
# Always the same: a client that is sealed again replaces the old one, whose secret then opens nothing.
SMOKE_CLIENT = "post-deploy-gate"
DATABASE_URL = "postgres://users:{}@pg-pooler.databases.svc:5432/users?sslmode=require"


class Refused(Exception):
    """Nothing may be sealed."""


def output_of(*command, given=b""):
    """The standard output of a command; a secret goes in through the standard input, never as an argument."""
    return subprocess.run(command, input=given, stdout=subprocess.PIPE, check=True).stdout


def named_sum(stack):
    with urllib.request.urlopen(SETTINGS.format(stack), timeout=30) as answer:
        found = re.search(r"sealingCertSha256:\s*([0-9a-f]{64})\s*$", answer.read().decode(), re.MULTILINE)
    if not found:
        raise Refused("bootstrap-infrastructure names no certificate for this cluster")
    return found.group(1)


def check_certificate(cert, wanted):
    try:
        # With a second block in the file, kubeseal could seal for another certificate than the one that is checked here.
        if pathlib.Path(cert).read_bytes().count(b"-----BEGIN ") != 1:
            raise Refused(f"{cert} must hold one certificate and nothing else")
    except OSError as error:
        raise Refused(f"{cert} cannot be read") from error
    try:
        given = hashlib.sha256(output_of("openssl", "x509", "-in", cert, "-outform", "DER")).hexdigest()
    except subprocess.CalledProcessError as error:
        raise Refused(f"{cert} is no certificate") from error
    if given != wanted:
        raise Refused(f"{cert} is not the certificate of this cluster ({given}, wanted {wanted})")


def key_pair():
    private = output_of("openssl", "genrsa", "2048")
    return private, output_of("openssl", "rsa", "-pubout", given=private)


def sealed(cert, namespace, secret, value):
    if not value:
        raise ValueError("the value is empty")
    blob = output_of(
        "kubeseal", "--raw", "--scope", "strict", "--cert", cert,
        "--namespace", namespace, "--name", secret, "--from-file=/dev/stdin", given=value,
    ).decode().strip()  # fmt: skip
    if not blob:
        raise ValueError("kubeseal printed nothing")
    return blob


def values_here(cluster, answers):
    """The values of this repository: path in the values file, Secret and value."""
    data = "sealedSecrets.secret.encryptedData."
    for name in ("APP_SECRET", "OAUTH_ENCRYPTION_KEY", "MAIL_PAYLOAD_ENCRYPTION_KEY"):
        yield data + name, "user-service", base64.b64encode(secrets.token_bytes(48))
    yield data + "TWO_FACTOR_ENCRYPTION_KEY", "user-service", base64.b64encode(secrets.token_bytes(32))
    for name, value in answers.items():
        yield data + name, "user-service", value
    yield data + "DATABASE_URL", "user-service", DATABASE_URL.format(cluster["passwords"]["database"]).encode()
    scheme, host, port, store = cluster["cache"]
    address = f"{scheme}://user-service:{cluster['passwords']['valkey']}@{host}:{port}/{store}"
    yield data + "VALKEY_URL", "user-service", address.encode()
    yield data + "KAFKA_SASL_PASSWORD", "user-service", cluster["passwords"]["kafka"].encode()
    for pair in ("jwt", "oauth"):
        private, public = key_pair()
        for name, value in (("private.pem", private), ("public.pem", public)):
            yield f"sealedSecrets.keys.{pair}.encryptedData.{name}", f"user-service-{pair}-keys", value


def asked_lines(environment, cert, answers):
    yield f"# user-service, deploy/chart/values-{environment}.yaml"
    for name, value in answers.items():
        blob = sealed(cert, CLUSTERS[environment]["namespace"], "user-service", value)
        yield f"sealedSecrets.secret.encryptedData.{name}: {blob}"


def lines(environment, cert, answers):
    """Every printed line; a password that two places need is made once and sealed for both."""
    cluster = CLUSTERS[environment]
    names = ("database", "kafka", "valkey")
    cluster = {**cluster, "passwords": {name: secrets.token_hex(32) for name in names}}
    passwords, namespace = cluster["passwords"], cluster["namespace"]
    yield f"# user-service, deploy/chart/values-{environment}.yaml"
    for path, secret, value in values_here(cluster, answers):
        yield f"{path}: {sealed(cert, namespace, secret, value)}"
    blob = sealed(cert, cluster["kafka"], "kafka-user-user-service", passwords["kafka"].encode())
    yield f"vilna-service.kafka.sealedUsers.platform.user-service: {blob}"
    if environment == "test":
        client, secret = SMOKE_CLIENT, secrets.token_hex(32)
        for name, value in (("client-id", client), ("client-secret", secret)):
            blob = sealed(cert, namespace, "user-service-smoke-oauth-client", value.encode())
            yield f"sealedSecrets.smokeClient.encryptedData.{name}: {blob}"
    yield f"# bootstrap-infrastructure, the values of the add-ons for {environment}"
    password = passwords["database"].encode()
    yield f"databases.users.encryptedPassword: {sealed(cert, 'databases', 'users-login', password)}"
    yield f"databases.users.copy.encryptedPassword: {sealed(cert, namespace, 'pg-role-users', password)}"
    # Valkey knows only the hash of the password.
    digest = hashlib.sha256(passwords["valkey"].encode()).hexdigest().encode()
    yield f"valkey, sealed.acl.user-service: {sealed(cert, cluster['valkey'], 'valkey-acl', digest)}"


def asked(names, ask):
    answers = {}
    for name in names:
        value = ask(f"{name} (not shown; empty leaves it out): ").strip()
        if value:
            answers[name] = value.encode()
        else:
            print(f"{name}: left out, so remove its placeholder from the values file", file=sys.stderr)
    if ("AVATAR_S3_ACCESS_KEY_ID" in answers) != ("AVATAR_S3_SECRET_ACCESS_KEY" in answers):
        raise ValueError("the service does not start with one half of the avatar token")
    return answers


def main(argv, ask=getpass.getpass, wanted=named_sum):
    parser = argparse.ArgumentParser(description="Make and seal every secret value of one environment.")
    parser.add_argument("--env", choices=tuple(CLUSTERS), required=True)
    parser.add_argument("--cert", required=True)
    parser.add_argument("--asked-only", action="store_true")
    options = parser.parse_args(argv)
    cluster = CLUSTERS[options.env]
    try:
        check_certificate(options.cert, wanted(cluster["stack"]))
        output_of("kubeseal", "--version")
    except (Refused, OSError) as error:
        print(f"seal-values: {error}", file=sys.stderr)
        return 2
    try:
        # All or nothing: half a set would leave the two copies of a password apart.
        made = asked_lines if options.asked_only else lines
        print("\n".join(list(made(options.env, options.cert, asked(cluster["asked"], ask)))))
    except (subprocess.CalledProcessError, ValueError, OSError) as error:
        # The message of a failed command names its arguments, which hold no secret.
        print(f"seal-values: nothing is printed, because a value could not be sealed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
