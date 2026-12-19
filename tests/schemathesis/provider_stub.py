"""A stand-in for the four social providers, for the load-test and Schemathesis stack only.

The service reaches it through OAUTH_PROVIDER_BASE_URL (refused in prod) and calls
/<provider>/token, /<provider>/userinfo and, for GitHub, /github/emails. Every code is accepted and
every account has a verified e-mail address, so a callback with a valid state signs the user in.
"""

import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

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


def answer(path):
    """The JSON document for a path, or None."""
    parts = path.split("?", 1)[0].strip("/").split("/")
    if len(parts) != 2 or parts[0] not in ACCOUNTS:
        return None
    provider, endpoint = parts
    if endpoint == "token":
        return {"access_token": "stub-access-token", "token_type": "bearer", "expires_in": 3600}
    if endpoint == "userinfo":
        return ACCOUNTS[provider]
    if endpoint == "emails" and provider == "github":
        return GITHUB_EMAILS
    return None


class Handler(BaseHTTPRequestHandler):
    def respond(self):
        length = int(self.headers.get("Content-Length") or 0)
        if length:
            self.rfile.read(length)
        document = answer(self.path)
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
