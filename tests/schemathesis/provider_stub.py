"""A stand-in for the four social providers, for the load-test and Schemathesis stack only.

The service reaches it through OAUTH_PROVIDER_BASE_URL (refused in prod) and calls
/<provider>/token, /<provider>/userinfo and, for GitHub, /github/emails. Every code is accepted and
every account has a verified e-mail address, so a callback with a valid state signs the user in.

A code of the form `soak.<base64url of an e-mail address>` names its own GitHub account with that
address (tests/Load/soak/socialLink.js and setPassword.js need one account per user); every other
code answers the fixed account of the provider.
"""

import base64
import binascii
import hashlib
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

ACCOUNTS = {
    "github": {"id": 1001, "login": "stub-github", "name": "Stub GitHub"},
    "google": {
        "sub": "stub-google-1",
        "email": "stub-google@example.com",
        "email_verified": True,
        "name": "Stub Google",
    },
    "facebook": {"id": "stub-facebook-1", "email": "stub-facebook@example.com", "name": "Stub Facebook"},
    "twitter": {
        "data": {
            "id": "stub-twitter-1",
            "name": "Stub Twitter",
            "username": "stub_twitter",
            "confirmed_email": "stub-twitter@example.com",
        }
    },
}
GITHUB_EMAILS = [{"email": "stub-github@example.com", "primary": True, "verified": True}]
CODE_PREFIX = "soak."
TOKEN_PREFIX = "stub-account."


def named_email(value, prefix):
    """The address that a `<prefix><base64url>` value carries, or None."""
    if not value.startswith(prefix):
        return None
    encoded = value[len(prefix) :]
    try:
        return base64.urlsafe_b64decode(encoded + "=" * (-len(encoded) % 4)).decode()
    except (binascii.Error, UnicodeDecodeError):
        return None


def named_github(email, endpoint):
    """The GitHub documents of the account that belongs to `email`."""
    if endpoint == "userinfo":
        number = int(hashlib.sha256(email.encode()).hexdigest()[:12], 16)
        return {"id": number, "login": f"stub-{number}", "name": "Stub Soak"}
    if endpoint == "emails":
        return [{"email": email, "primary": True, "verified": True}]
    return None


def answer(path, code="", bearer=""):
    """The JSON document for a path, or None; `code` and `bearer` come from the request."""
    parts = path.split("?", 1)[0].strip("/").split("/")
    if len(parts) != 2 or parts[0] not in ACCOUNTS:
        return None
    provider, endpoint = parts
    if endpoint == "token":
        if provider == "github" and named_email(code, CODE_PREFIX) is not None:
            token = TOKEN_PREFIX + code[len(CODE_PREFIX) :]
            return {"access_token": token, "token_type": "bearer", "expires_in": 3600}
        return {"access_token": "stub-access-token", "token_type": "bearer", "expires_in": 3600}
    email = named_email(bearer, TOKEN_PREFIX) if provider == "github" else None
    if email is not None:
        return named_github(email, endpoint)
    if endpoint == "userinfo":
        return ACCOUNTS[provider]
    if endpoint == "emails" and provider == "github":
        return GITHUB_EMAILS
    return None


class Handler(BaseHTTPRequestHandler):
    def respond(self):
        length = int(self.headers.get("Content-Length") or 0)
        form = parse_qs(self.rfile.read(length).decode(errors="replace")) if length else {}
        bearer = (self.headers.get("Authorization") or "").split(" ", 1)[-1]
        document = answer(self.path, form.get("code", [""])[0], bearer)
        body = json.dumps(document if document is not None else {"error": "not_found"}).encode()
        self.send_response(200 if document is not None else 404)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    do_GET = do_POST = respond

    def log_message(self, *_):
        return


if __name__ == "__main__":
    ThreadingHTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
