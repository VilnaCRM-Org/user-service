#!/usr/bin/env python3
"""Check the way of a browser through the API gateway to user-service with real requests.

It creates one account on the reserved domain example.test, confirms it with the mail of the mail catcher, signs in,
reads the account, signs out and in again, and deletes the account. Around that it checks what the gateway or the service
must refuse: a path without a route, a call without a token, an injection, a page of another site, and the website on every
route but GraphQL.

For a disposable or the test environment only, because it needs a mail catcher. No token, password or address is printed.

Usage: gateway-check.py --gateway URL --mail-catcher URL [--host NAME] [--app ORIGIN] [--website ORIGIN]
  --gateway   the address to call: the public address, or inside the cluster the edge or the Service of the gateway
  --host      the Host header, when the address is not the public name
Exit status: 0 every check holds, 1 a check failed, 2 usage error.
"""
import argparse
import base64
import http.client
import json
import re
import secrets
import sys
import time
import urllib.parse

FOREIGN = "https://foreign.example"
MAIL_SECONDS = 60
SIGN_OUT = "/api/signout"
SOMEBODY = "/api/users/00000000-0000-4000-8000-000000000000"
# The gateway opens these; the service itself asks for the token.
OPEN_ROUTES = (("POST", SIGN_OUT), ("POST", f"{SOMEBODY}/avatar"), ("DELETE", f"{SOMEBODY}/avatar"))


def exchange(base, method, path, data=None, headers=None):
    """Send one request to an http or https address and return the status, the headers and the body."""
    address = urllib.parse.urlsplit(base)
    kind = {"http": http.client.HTTPConnection, "https": http.client.HTTPSConnection}[address.scheme]
    connection = kind(address.netloc, timeout=30)
    try:
        connection.request(method, address.path.rstrip("/") + path, body=data, headers=headers or {})
        answer = connection.getresponse()
        return answer.status, answer.headers, answer.read()
    finally:
        connection.close()


class Browser:
    """Sends requests to the gateway and counts what fails."""

    def __init__(self, gateway, host):
        self.gateway, self.host, self.failed = gateway, host, 0

    def send(self, method, path, body=None, **headers):
        """Return the status, the headers and the body; keywords become headers, `_` for `-`."""
        headers = {name.replace("_", "-"): value for name, value in headers.items() if value}
        if self.host:
            headers["Host"] = self.host
        data = None
        if body is not None:
            data = json.dumps(body).encode()
            headers.setdefault("Content-Type", "application/json")
        try:
            answer = exchange(self.gateway, method, path, data, headers)
            if answer[0] == 429:
                # A second run within the minute meets the rate limits of the first one.
                time.sleep(min(int(answer[1].get("Retry-After") or 60), 60))
                answer = exchange(self.gateway, method, path, data, headers)
            return answer
        except (OSError, http.client.HTTPException) as error:
            return 0, {}, str(error).encode()

    def graphql(self, query, variables=None, **headers):
        """Return the status, the headers and the data of a GraphQL call, None when it has errors."""
        status, answer, body = self.send("POST", "/api/graphql", {"query": query, "variables": variables or {}}, **headers)
        try:
            document = json.loads(body)
        except ValueError:
            return status, answer, None
        return status, answer, None if document.get("errors") else document.get("data")

    def preflight(self, path, origin, method="POST"):
        """Ask as a browser does before a call with JSON."""
        return self.send("OPTIONS", path, Origin=origin, Access_Control_Request_Method=method,
                         Access_Control_Request_Headers="content-type")[:2]

    def check(self, what, holds, seen):
        """Print one line; `seen` must hold no personal data."""
        self.failed += not holds
        print(f"{'ok  ' if holds else 'FAIL'} {what} ({seen})", flush=True)
        return holds


def allowed(headers):
    """The two CORS headers that decide what a page may read."""
    return headers.get("Access-Control-Allow-Origin"), headers.get("Access-Control-Allow-Credentials")


def confirmation_token(mail_catcher, email):
    """The token of the confirmation mail, or None when no mail came."""
    query = urllib.parse.quote(f"to:{email}")
    for _ in range(MAIL_SECONDS):
        messages = json.loads(exchange(mail_catcher, "GET", f"/api/v1/search?query={query}")[2])["messages"] or []
        for message in messages:
            mail = exchange(mail_catcher, "GET", f"/api/v1/message/{message['ID']}")[2]
            found = re.search(rb"confirm-email\?token=([A-Za-z0-9_-]+)", mail)
            if found:
                return found.group(1).decode()
        time.sleep(1)
    return None


def cors(browser, app, website):
    """Which page may call what."""
    for path, origin, expected in (
        ("/api/signin", app, (app, "true")),
        ("/api/graphql", app, (app, None)),
        ("/api/graphql", website, (website, None)),
    ):
        status, headers = browser.preflight(path, origin)
        browser.check(f"preflight POST {path} from {origin}", status in (200, 204) and allowed(headers) == expected,
                      f"{status}, {allowed(headers)}")
    for path, origin in (("/api/graphql", FOREIGN), ("/api/signin", FOREIGN), ("/api/signin", website), ("/api/users", website)):
        status, headers = browser.preflight(path, origin)
        browser.check(f"no preflight POST {path} from {origin}", status == 403 and allowed(headers) == (None, None),
                      f"{status}, {allowed(headers)}")
    status, headers, _ = browser.graphql("{ __typename }", Origin=FOREIGN)
    browser.check("no answer that a foreign page can read", status == 200 and allowed(headers) == (None, None),
                  f"{status}, {allowed(headers)}")


def refusals(browser):
    """What must not reach the service."""
    for method, path in (("GET", "/api/unknown"), ("GET", "/metrics"), ("GET", "/api/users/../../metrics"), ("DELETE", "/api/health")):
        status = browser.send(method, path)[0]
        browser.check(f"{method} {path} has no route", status in (400, 404, 405), status)
    for query in ("page=1%27%20OR%20%271%27=%271", "page=1;DROP%20TABLE%20users"):
        status, _, body = browser.send("GET", f"/api/users?{query}")
        browser.check("an injection in the query of GET /api/users", status in (400, 401) and b"sql" not in body.lower(), status)
    status, _, body = browser.send("POST", "/api/signin", {"email": "' OR '1'='1' --", "password": "' OR '1'='1' --"})
    browser.check("an injection as the credentials", status in (400, 401, 422) and b"access_token" not in body
                  and b"sql" not in body.lower(), status)
    for method, path in OPEN_ROUTES:
        for what, token in (("without a token", None), ("with a wrong token", "Bearer not-a-token")):
            status = browser.send(method, path, Authorization=token)[0]
            browser.check(f"{method} {path} {what}", status == 401, status)
    status = browser.send("GET", "/api/users")[0]
    browser.check("GET /api/users without a token", status == 401, status)
    status = browser.send("GET", "/api/users", Authorization="Bearer not-a-token")[0]
    browser.check("GET /api/users with a wrong token", status == 401, status)


def register(browser, app, website, mail_catcher, person):
    """Create the account on the website and confirm it in the CRM; False when that is not possible."""
    status, headers, data = browser.graphql(
        "mutation($input: createUserInput!) { createUser(input: $input) { user { id confirmed } } }",
        {"input": {"initials": "Gateway Check", **person}}, Origin=website)
    created = bool(data and data["createUser"]["user"])
    if not browser.check("the website registers an account", created and allowed(headers) == (website, None), status):
        return False
    token = confirmation_token(mail_catcher, person["email"])
    if not browser.check("the confirmation mail arrives", token is not None, "token found" if token else "no mail"):
        return False
    status, _, data = browser.graphql("mutation($input: confirmUserInput!) { confirmUser(input: $input) { user { confirmed } } }",
                                      {"input": {"token": token}}, Origin=app)
    return browser.check("the CRM confirms it", bool(data and data["confirmUser"]["user"]["confirmed"]), status)


def sign_in(browser, app, person):
    """Return the Authorization header and the path of the account, or None twice."""
    status, headers, body = browser.send("POST", "/api/signin", person, Origin=app)
    if not browser.check("the CRM signs in", status == 200 and allowed(headers) == (app, "true"), status):
        return None, None
    token = json.loads(body)["access_token"]
    claims = token.split(".")[1]
    subject = json.loads(base64.urlsafe_b64decode(claims + "=" * (-len(claims) % 4)))["sub"]
    return f"Bearer {token}", f"/api/users/{subject}"


def read_account(browser, app, email, bearer, own):
    """Only the signed-in user reads the own account."""
    query = "query($id: ID!) { user(id: $id) { email } }"
    status, _, data = browser.graphql(query, {"id": own}, Origin=app, Authorization=bearer)
    browser.check("the signed-in user reads the own account", bool(data and data["user"] and data["user"]["email"] == email), status)
    status, _, data = browser.graphql(query, {"id": own}, Origin=app)
    browser.check("nobody else reads it", status == 200 and not (data and data["user"]), status)
    status, _, data = browser.graphql(query, {"id": "/api/users/' OR '1'='1"}, Origin=app, Authorization=bearer)
    browser.check("an injection in the identifier finds nobody", 0 < status < 500 and not (data and data["user"]), status)


def sign_out(browser, app, website, bearer, own):
    """The routes that the gateway opens work for the signed-in user, and end with the session."""
    status = browser.send("DELETE", f"{own}/avatar", Origin=app, Authorization=bearer)[0]
    browser.check("the signed-in user removes the own picture", status == 204, status)
    status = browser.send("DELETE", f"{SOMEBODY}/avatar", Origin=app, Authorization=bearer)[0]
    browser.check("the picture of nobody is not found", status in (403, 404), status)
    for page in (website, FOREIGN):
        status = browser.send("POST", SIGN_OUT, Origin=page, Cookie=bearer.replace("Bearer ", "__Host-auth_token="))[0]
        browser.check(f"{page} cannot use the cookie of the CRM to sign out", status == 403, status)
    status, headers, _ = browser.send("POST", SIGN_OUT, Origin=app, Authorization=bearer)
    browser.check("the CRM signs out", status == 204 and allowed(headers) == (app, "true"), status)
    for method, path in (("POST", SIGN_OUT), ("DELETE", f"{own}/avatar")):
        status = browser.send(method, path, Origin=app, Authorization=bearer)[0]
        browser.check(f"{method} with the token of the ended session", status == 401, status)


def delete_account(browser, app, person):
    """Sign in again, because the session has ended, and delete the account."""
    bearer, own = sign_in(browser, app, person)
    if not bearer:
        return
    status, _, data = browser.graphql("mutation($input: deleteUserInput!) { deleteUser(input: $input) { user { id } } }",
                                      {"input": {"id": own}}, Origin=app, Authorization=bearer)
    browser.check("the account is deleted", data is not None, status)


def account(browser, app, website, mail_catcher):
    """Register on the website; confirm, sign in and work in the CRM; leave nothing behind."""
    person = {"email": f"gateway-check-{secrets.token_hex(8)}@example.test", "password": f"Aa1{secrets.token_urlsafe(18)}"}
    if not register(browser, app, website, mail_catcher, person):
        return
    try:
        bearer, own = sign_in(browser, app, person)
        if bearer:
            read_account(browser, app, person["email"], bearer, own)
            sign_out(browser, app, website, bearer, own)
    finally:
        delete_account(browser, app, person)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--gateway", required=True)
    parser.add_argument("--mail-catcher", required=True)
    parser.add_argument("--host", default="")
    parser.add_argument("--app", default="https://app.vilnacrmtest.com")
    parser.add_argument("--website", default="https://vilnacrmtest.com")
    arguments = parser.parse_args()
    browser = Browser(arguments.gateway, arguments.host)
    for path, expected in (("/api/health", 204), ("/version.json", 200)):
        status = browser.send("GET", path)[0]
        browser.check(f"GET {path} without a token", status == expected, status)
    refusals(browser)
    cors(browser, arguments.app, arguments.website)
    account(browser, arguments.app, arguments.website, arguments.mail_catcher)
    print(f"gateway-check: {browser.failed} checks failed" if browser.failed else "gateway-check: every check holds")
    return 1 if browser.failed else 0


if __name__ == "__main__":
    sys.exit(main())
