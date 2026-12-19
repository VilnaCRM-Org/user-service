"""Schemathesis hooks of `make schemathesis-validate` (loaded through SCHEMATHESIS_HOOKS).

The callback of a social sign-in consumes a state that the service issued, single-use and bound to a
flow cookie. The state of the OpenAPI example (`state-123`) is rightly refused with 422 `invalid_state`,
so before each call of the callback operation the hook starts a real flow (`GET /api/auth/social/{provider}`)
and puts the state of the redirect and the flow cookie into the generated request. The `code` and every other
generated value stay as they are; a provider the service does not know (an unsupported value) gets no state
and keeps the answer that the snapshot documents for it.

Two more hooks keep schema-valid requests acceptable without any test code in the service: a token request
without client credentials gets the seeded OAuth client, and the e-mail address of a registration (REST single
and batch) gets a unique prefix, because the example address can be registered once. Values that are not
valid-looking addresses are left alone, so the negative cases still test the validation.
"""

import re
import uuid
from urllib.parse import parse_qs, urlparse

import requests
import schemathesis

CALLBACK = "/api/auth/social/{provider}/callback"
COOKIE = "oauth_flow_binding"
TOKEN = "/api/oauth/token"
REGISTRATIONS = ("/api/users", "/api/users/batch")
# The client that `seed-oauth-client` of docker-compose.load_test.override.yml stores (see tests/Load/config.json.dist).
CLIENT_ID = "ID123"
CLIENT_SECRET = "Secret1"
ADDRESS = re.compile(r"^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$")


@schemathesis.hook
def before_call(context, case, **kwargs):
    path = case.operation.path
    if path == TOKEN:
        fill_client(case)
    elif path in REGISTRATIONS:
        case.body = unique_emails(case.body)
    elif path == CALLBACK:
        start_flow(case)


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
