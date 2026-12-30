"""Schemathesis hooks of `make schemathesis-validate` (loaded through SCHEMATHESIS_HOOKS).

The callback of a social sign-in consumes a state that the service issued, single-use and bound to a
flow cookie. The state of the OpenAPI example (`state-123`) is rightly refused with 422 `invalid_state`,
so before each call of the callback operation the hook starts a real flow (`GET /api/auth/social/{provider}`)
and puts the state of the redirect and the flow cookie into the generated request. The `code` and every other
generated value stay as they are; a provider the service does not know (an unsupported value) gets no state
and keeps the answer that the snapshot documents for it.

The deletion of an account removes it for the rest of the run. The seeded target is the account that the
`DELETE /api/users/{id}` cases act as, so after its first successful deletion (a status below 300 for `TARGET_ID`)
the hook remembers it and sends the later deletions with the token of the actor, aimed at the target: an account may
act on itself only, so the service answers 403 or 404 (both documented), and the session of the actor is not ended.
A sign-in that fails for an account that was not deleted still raises, so that the run fails loudly.

`POST /api/2fa/recovery-codes` needs an account with two-factor authentication and a sign-in of the last 5 minutes, so it
acts as a third seeded account (`TWO_FACTOR_EMAIL`, with the well-known TOTP secret `TWO_FACTOR_SECRET`) and no other
operation uses it. Its sign-in has two steps (`POST /api/signin`, then `POST /api/signin/2fa` with a code computed here with
the standard library, RFC 6238: HMAC-SHA1, 30 s steps, six digits). The service spends the time step of an accepted code
(replay protection): a later code must belong to a strictly later step, and it accepts the current step and the previous
one. So the hook remembers the last step it spent and picks the oldest acceptable step after it (the previous step first,
then the current one, which gives two sign-ins in the same 30 s without waiting); when both are spent it waits for the
next step. A refused code (the step moved on while the request was in flight) is retried with a fresh choice.

Two more hooks keep schema-valid requests acceptable without any test code in the service: a token request
without client credentials gets the seeded OAuth client, and the e-mail address of a registration (REST single
and batch) gets a unique prefix, because the example address can be registered once. A version of the privacy text that
fits the schema becomes the one that the stack accepts: which versions exist is configuration, so the schema cannot tell,
and the unit and end-to-end tests cover the refusal of an unknown one. Values that are not
valid-looking addresses are left alone, so the negative cases still test the validation.
"""

import base64
import hashlib
import hmac
import os
import re
import struct
import time
import uuid
import zlib
from urllib.parse import parse_qs, urlparse

import requests
import schemathesis

CALLBACK = "/api/auth/social/{provider}/callback"
COOKIE = "__Host-oauth_flow_binding"
TOKEN = "/api/oauth/token"
REGISTRATIONS = ("/api/users", "/api/users/batch")
# `PRIVACY_POLICY_VERSIONS` of docker-compose.load_test.override.yml, and the `maxLength` of the field.
PRIVACY_VERSION = "v2026-12"
PRIVACY_VERSION_MAX_LENGTH = 64
# The client that `seed-oauth-client` of docker-compose.load_test.override.yml stores (see tests/Load/config.json.dist).
CLIENT_ID = "ID123"
CLIENT_SECRET = "Secret1"
# The accounts of `service seed-schemathesis` (crates/service/src/command/seed_schemathesis.rs) and the service token that
# scripts/service/schemathesis-seed.sh mints for the run.
ACTOR_ID = "0190f3a0-0000-7000-8000-000000000001"
ACTOR_EMAIL = "schemathesis.actor@example.com"
TARGET_ID = "0190f3a0-0000-7000-8000-000000000002"
TARGET_EMAIL = "schemathesis.target@example.com"
PASSWORD = "Schemathesis1Pass"
# The confirmed account with two-factor authentication (same command): its TOTP secret is encrypted with the key of the stack
# (TWO_FACTOR_ENCRYPTION_KEY of docker-compose.schemathesis.yml) and stored as `v1:<base64>`; base32, SHA-1, 6 digits, 30 s.
TWO_FACTOR_ID = "0190f3a0-0000-7000-8000-000000000003"
TWO_FACTOR_EMAIL = "schemathesis.twofactor@example.com"
TWO_FACTOR_SECRET = "SCHEMATHESISTWOFACTORSECRET23456"
TOTP_PERIOD = 30
TOTP_DIGITS = 6
TWO_FACTOR_PATH = "/api/2fa/recovery-codes"
# The attempts of the second step of a sign-in: a code can be refused when the step moves on while it is sent.
TWO_FACTOR_ATTEMPTS = 3
SERVICE_TOKEN = os.environ.get("SCHEMATHESIS_SERVICE_TOKEN")
AUTH_COOKIE = "__Host-auth_token"
# The operations that answer 401 to a caller without a token (the access list of crates/service/src/http/auth.rs).
USER_PATHS = (
    "/api/users/{id}",
    "/api/users/{id}/avatar",
    "/api/users/{id}/resend-confirmation-email",
    "/api/2fa/confirm",
    "/api/2fa/disable",
    "/api/2fa/recovery-codes",
    "/api/2fa/setup",
    "/api/passkeys",
    "/api/passkeys/{id}",
    "/api/passkeys/register/complete",
    "/api/passkeys/register/options",
    "/api/signout",
    "/api/signout/all",
    "/api/social-identities/{provider}/link",
    "/api/oauth/authorize",
)
SERVICE_PATHS = ("/api/users/batch",)
# Calls that end the session of the caller: the next authenticated call signs in again.
SESSION_ENDING = (("POST", "/api/signout"), ("POST", "/api/signout/all"), ("DELETE", "/api/users/{id}"))
UUID = re.compile(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$")
ADDRESS = re.compile(r"^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$")


@schemathesis.hook
def before_call(context, case, **kwargs):
    path = case.operation.path
    if path == TOKEN:
        fill_client(case)
    elif path in REGISTRATIONS:
        case.body = known_privacy_version(unique_emails(case.body))
    elif path == CALLBACK:
        start_flow(case)
    authenticate(case, path)


@schemathesis.hook
def after_call(context, case, response):
    if (case.method, case.operation.path) not in SESSION_ENDING or response.status_code >= 300:
        return
    if is_deletion(case) and (case.path_parameters or {}).get("id") == TARGET_ID:
        # The target account is gone: its token is of no use, and the actor keeps its session.
        STATE["target_deleted"] = True
        TOKENS.pop(TARGET_EMAIL, None)
    else:
        TOKENS.clear()


def is_deletion(case):
    return case.method == "DELETE" and case.operation.path == "/api/users/{id}"


def fill_client(case):
    """A token request that names no client gets the seeded one (the spec lets it come from the Basic header)."""
    body = case.body
    headers = case.headers or {}
    if not isinstance(body, dict):
        return
    if any(name.lower() == "authorization" for name in headers):
        return
    case.body = {"client_id": CLIENT_ID, "client_secret": CLIENT_SECRET, **body}


def unique_emails(value):
    """A fixed example address is registered once; every valid-looking `email` gets a unique local part."""
    if isinstance(value, list):
        return [unique_emails(item) for item in value]
    if isinstance(value, dict):
        return {
            key: (
                f"{uuid.uuid4().hex[:12]}{item}"
                if key == "email" and isinstance(item, str) and ADDRESS.match(item)
                else unique_emails(item)
            )
            for key, item in value.items()
        }
    return value


def known_privacy_version(body):
    """Every version that fits the schema becomes the accepted one; null, other types and longer texts stay."""
    version = body.get("acceptedPrivacyVersion") if isinstance(body, dict) else None
    if isinstance(version, str) and len(version) <= PRIVACY_VERSION_MAX_LENGTH:
        return {**body, "acceptedPrivacyVersion": PRIVACY_VERSION}
    return body


def start_flow(case):
    provider = (case.path_parameters or {}).get("provider")
    if not isinstance(provider, str):
        return
    base = case.operation.schema.get_base_url()
    try:
        started = requests.get(
            f"{base}/api/auth/social/{provider}", allow_redirects=False, timeout=10
        )
    except requests.RequestException:
        return
    location = started.headers.get("Location")
    cookie = started.cookies.get(COOKIE)
    if started.status_code != 302 or not location or not cookie:
        return
    state = parse_qs(urlparse(location).query).get("state")
    if not state:
        return
    query = {**(case.query or {}), "state": state[0]}
    # The snapshot lets `code` and `error` be sent alone or together, and answers 400 to the refusal of the consent
    # screen and to a request with neither: the callback that reaches the provider carries the code only.
    query.pop("error", None)
    query.setdefault("code", "provider-code-123")
    case.query = query
    case.cookies = {**(case.cookies or {}), COOKIE: cookie}


TOKENS = {}
# A token older than this signs in again: the step-up operations (recovery codes, 2FA setup, passkey registration and
# removal, account deletion) need a sign-in of the last 5 minutes, and a run takes longer than that.
TOKEN_REFRESH_SECONDS = 240
# What the run has changed in the service: the seeded target account is deleted by its first successful deletion.
STATE = {"target_deleted": False}


def authenticate(case, path):
    """Send a valid token where the operation needs one, and the seeded account where it names an `{id}`.

    A user operation acts as the seeded actor on its own account (an account may act on itself only), and the
    deletion acts as the seeded target, so that it does not end the session of the actor. Once the target is deleted,
    a deletion acts as the actor against the target (a 403 or 404 that the snapshot documents). A generated `{id}`
    that is not a UUID stays as it is: it tests the validation.
    """
    token = None
    if path in SERVICE_PATHS:
        if not SERVICE_TOKEN:
            raise RuntimeError("SCHEMATHESIS_SERVICE_TOKEN is not set: the service operations cannot be tested")
        token = SERVICE_TOKEN
    elif path in USER_PATHS:
        deleting = case.method == "DELETE" and path == "/api/users/{id}"
        subject = TARGET_EMAIL if deleting and not STATE["target_deleted"] else ACTOR_EMAIL
        if path == TWO_FACTOR_PATH:
            subject = TWO_FACTOR_EMAIL
        token = user_token(subject, case.operation.schema.get_base_url())
        parameters = case.path_parameters or {}
        if isinstance(parameters.get("id"), str) and UUID.match(parameters["id"]):
            seeded = TARGET_ID if deleting else ACTOR_ID
            seeded = TWO_FACTOR_ID if subject == TWO_FACTOR_EMAIL else seeded
            case.path_parameters = {**parameters, "id": seeded}
    if path == "/api/users/{id}" and case.method in ("PUT", "PATCH"):
        case.body = known_passwords(unique_emails(case.body))
    if path == "/api/users/{id}/avatar":
        case.body = valid_avatar(case.body)
    if token and not any(name.lower() == "authorization" for name in (case.headers or {})):
        case.headers = {**(case.headers or {}), "Authorization": f"Bearer {token}"}


def user_token(email, base):
    """The access token of a seeded account: its sign-in sets it in a cookie; kept until a call ends the session.

    Raises when the account cannot sign in, so that the run fails loudly."""
    cached = TOKENS.get(email)
    if cached and time.monotonic() - cached[1] < TOKEN_REFRESH_SECONDS:
        return cached[0]
    response = post_json(f"{base}/api/signin", {"email": email, "password": PASSWORD}, email)
    if email == TWO_FACTOR_EMAIL:
        response = complete_two_factor(base, response, email)
    match = re.search(rf"{re.escape(AUTH_COOKIE)}=([^;]+)", response.headers.get("set-cookie", ""))
    if response.status_code != 200 or not match:
        # Without a token the authenticated operations would pass as untested 401s: fail the run instead.
        raise RuntimeError(f"sign-in of the seeded account {email} answered {response.status_code} without a token")
    TOKENS[email] = (match.group(1), time.monotonic())
    return match.group(1)


def post_json(url, body, email):
    try:
        return requests.post(url, json=body, timeout=30)
    except requests.RequestException as error:
        raise RuntimeError(f"sign-in of the seeded account {email} failed: {error}") from error


def complete_two_factor(base, first, email):
    """The second step of the sign-in of the two-factor account: the pending session and a code that is not spent."""
    pending = first.json().get("pending_session_id") if first.status_code == 200 else None
    if not pending:
        raise RuntimeError(f"sign-in of the seeded account {email} answered {first.status_code} without a pending session")
    response = first
    for _ in range(TWO_FACTOR_ATTEMPTS):
        code = next_totp_code(time.time())
        response = post_json(
            f"{base}/api/signin/2fa", {"pendingSessionId": pending, "twoFactorCode": code}, email
        )
        if response.status_code != 401:
            return response
    return response


def totp_code(secret, step):
    """The code of `step` (RFC 6238 over RFC 4226): HMAC-SHA1 of the 8-byte counter, dynamic truncation, six digits."""
    key = base64.b32decode(secret)
    digest = hmac.new(key, struct.pack(">Q", step), hashlib.sha1).digest()
    offset = digest[-1] & 0x0F
    value = struct.unpack(">I", digest[offset : offset + 4])[0] & 0x7FFFFFFF
    return str(value % 10**TOTP_DIGITS).zfill(TOTP_DIGITS)


# The last time step whose code the hook sent: the service spends it, so the next code must be of a later step.
SPENT = {"step": -1}


def next_totp_code(now):
    """A code of a step that is neither spent nor out of the window of the service (the current and the previous step).

    The previous step is used first when it is unspent, then the current one; with both spent it waits for the next step,
    so that no code is ever sent twice in its step."""
    step = int(now // TOTP_PERIOD)
    chosen = next((candidate for candidate in (step - 1, step) if candidate > SPENT["step"]), None)
    if chosen is None:
        time.sleep((step + 1) * TOTP_PERIOD - now + 0.5)
        chosen = step + 1
    SPENT["step"] = chosen
    return totp_code(TWO_FACTOR_SECRET, chosen)


OLD_PASSWORD = re.compile(r"^[^\x00]*\S[^\x00]*$")
NEW_PASSWORD = re.compile(r"^(?=[^\x00]*[0-9])(?=[^\x00]*[A-Z])[^\x00]{8,64}$")


def known_passwords(body):
    """A password that the schema accepts is the seeded one: a current password of the wrong value is a 400 that the
    contract cannot state, and the new one stays the seeded one so that the actor signs in again. A value that the
    schema rejects stays as it is, because it tests the validation. A change of the password or of the address that
    names no current password gets the seeded one."""
    if not isinstance(body, dict):
        return body
    changed = dict(body)
    old, new = changed.get("oldPassword"), changed.get("newPassword")
    if isinstance(old, str) and len(old) <= 255 and OLD_PASSWORD.match(old):
        changed["oldPassword"] = PASSWORD
    if isinstance(new, str) and NEW_PASSWORD.match(new):
        changed["newPassword"] = PASSWORD
        # A change of the password names the current one: the schema cannot say that one member needs the other.
        changed.setdefault("oldPassword", PASSWORD)
    if isinstance(changed.get("email"), str):
        # A change of the address of an account with a password and without 2FA names the current password too
        # (SEC-31); the schema cannot say that either.
        changed.setdefault("oldPassword", PASSWORD)
    return changed


def valid_avatar(body):
    """The avatar of the example is a 1x1 image, which the service refuses (at least 32x32): send a 64x64 one."""
    if isinstance(body, dict) and isinstance(body.get("avatar"), (bytes, bytearray)) and body["avatar"][:4] == b"\x89PNG":
        return {**body, "avatar": png(64)}
    return body


def png(size):
    """A grey square PNG of `size` pixels."""

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    rows = b"".join(b"\x00" + b"\x80" * size for _ in range(size))
    header = struct.pack(">IIBBBBB", size, size, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
