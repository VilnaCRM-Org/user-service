"""Support library of the QA harness: HTTP client, fixtures, mail access, TOTP, JWT forging, contract validation."""

import base64
import hashlib
import hmac
import json
import os
import re
import struct
import subprocess
import threading
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from urllib.parse import parse_qs, quote, urlparse

import jwt
import requests
import yaml
from jsonschema import Draft202012Validator

BASE = os.environ.get("QA_BASE", "http://127.0.0.1:18081")
RL_BASE = os.environ.get("QA_RL_BASE", "http://127.0.0.1:18082")
MAILPIT = os.environ.get("QA_MAILPIT", "http://127.0.0.1:18025")
PROJECT = os.environ.get("QA_PROJECT", "user-service-qa")
ROOT = Path(__file__).resolve().parents[2]
RUN = os.environ.get("QA_RUN") or uuid.uuid4().hex[:8]
PASSWORD = "Passw0rdQA"
ORIGIN = "https://qa.example.test"

_counter = 0
_counter_lock = threading.Lock()
_session = requests.Session()
_session.trust_env = False


class Skip(Exception):
    """The case cannot run in this environment (blocked, not failed)."""


def n():
    global _counter
    with _counter_lock:
        _counter += 1
        return _counter


def email(tag="u"):
    return f"qa-{RUN}-{tag}-{n()}@example.test"


class Resp:
    def __init__(self, r, elapsed):
        self.r = r
        self.status = r.status_code
        self.headers = r.headers
        self.text = r.text
        self.content = r.content
        self.elapsed = elapsed
        self.set_cookies = r.raw.headers.getlist("Set-Cookie") if hasattr(r.raw.headers, "getlist") else []
        try:
            self.json = r.json()
        except Exception:
            self.json = None

    def h(self, name):
        return self.headers.get(name)

    def cookie(self, name):
        for c in self.set_cookies:
            if c.startswith(name + "="):
                return c
        return None

    def __repr__(self):
        return f"<{self.status} {self.h('content-type')} {self.text[:300]!r}>"


# ---------------------------------------------------------------- contract validation
_spec = yaml.safe_load((ROOT / ".github/openapi-spec/spec.yaml").read_text())
_route_res = []
for _p, _item in _spec["paths"].items():
    _route_res.append((re.compile("^" + re.sub(r"\{[^/]+\}", "[^/]+", re.escape(_p).replace(r"\{", "{").replace(r"\}", "}")) + "$"), _p))
CONTRACT_FINDINGS = []
OBSERVED = set()  # (method, path template, status) of every response seen, for the coverage of the documented statuses
_cf_lock = threading.Lock()


def _resolve(node):
    if isinstance(node, dict):
        if "$ref" in node:
            ref = node["$ref"].split("/")
            tgt = _spec
            for part in ref[1:]:
                tgt = tgt[part]
            return _resolve(tgt)
        return {k: _resolve(v) for k, v in node.items()}
    if isinstance(node, list):
        return [_resolve(v) for v in node]
    return node


_resolved_cache = {}


def _schema_for(path, method, status, ctype):
    key = (path, method, status, ctype)
    if key in _resolved_cache:
        return _resolved_cache[key]
    op = _spec["paths"][path].get(method.lower())
    out = None
    if op:
        resp = op["responses"].get(str(status)) or op["responses"].get("default")
        if resp is None:
            out = ("undocumented-status", None)
        else:
            content = resp.get("content", {})
            media = None
            for k in content:
                if k.split(";")[0] == ctype:
                    media = content[k]
            if media is None and content and ctype:
                out = ("undocumented-content-type", list(content))
            elif media is None and content:
                out = ("ok-empty", None)
            elif media is None:
                out = ("ok-empty", None)
            else:
                out = ("schema", _resolve(media.get("schema", {})))
    _resolved_cache[key] = out
    return out


def check_contract(method, url_path, resp):
    path = urlparse(url_path).path
    tmpl = next((t for rx, t in _route_res if rx.match(path)), None)
    if tmpl is None:
        return
    ctype = (resp.h("content-type") or "").split(";")[0].strip()
    found = _schema_for(tmpl, method, resp.status, ctype if resp.content else "")
    if not found:
        return
    kind, data = found
    problem = None
    if kind == "undocumented-status":
        problem = f"status {resp.status} not documented"
    elif kind == "undocumented-content-type":
        problem = f"status {resp.status} content-type {ctype!r} not in {data}"
    elif kind == "schema" and resp.content:
        if resp.json is None:
            problem = f"status {resp.status} body is not JSON"
        else:
            errs = sorted(Draft202012Validator(data).iter_errors(resp.json), key=lambda e: list(e.path))
            if errs:
                e = errs[0]
                problem = f"status {resp.status} body violates schema at {list(e.path)}: {e.message[:120]}"
    if problem:
        with _cf_lock:
            CONTRACT_FINDINGS.append({"op": f"{method} {tmpl}", "problem": problem, "body": resp.text[:200], "case": getattr(_ctx, "case", "?")})


_ctx = threading.local()


# ---------------------------------------------------------------- HTTP
def call(method, path, *, json_body=None, data=None, headers=None, token=None, cookies=None, base=None, ctype="application/json",
         timeout=30, raw_body=None, accept=None, contract=True, params=None):
    h = {}
    if accept:
        h["Accept"] = accept
    if token:
        h["Authorization"] = f"Bearer {token}"
    if cookies:
        h["Cookie"] = "; ".join(f"{k}={v}" for k, v in cookies.items())
    body = None
    if raw_body is not None:
        body = raw_body
        h["Content-Type"] = ctype
    elif json_body is not None:
        body = json.dumps(json_body, ensure_ascii=False).encode()
        h["Content-Type"] = ctype
    elif data is not None:
        body = data
    if headers:
        h.update({k: v for k, v in headers.items() if v is not None})
        for k, v in headers.items():
            if v is None:
                h.pop(k, None)
    t0 = time.perf_counter()
    r = _session.request(method, (base or BASE) + path, data=body, headers=h, allow_redirects=False, timeout=timeout, params=params, stream=False)
    resp = Resp(r, time.perf_counter() - t0)
    try:
        tmpl = next((t for rx, t in _route_res if rx.match(urlparse(path).path)), None)
        if tmpl:
            OBSERVED.add((method.upper(), tmpl, resp.status))
        if contract:
            check_contract(method, path, resp)
    except Exception:
        pass
    return resp


def get(path, **kw):
    return call("GET", path, **kw)


def post(path, body=None, **kw):
    return call("POST", path, json_body=body, **kw)


# ---------------------------------------------------------------- mail
def mail_search(to=None, limit=50):
    q = f"to:{to}" if to else ""
    r = requests.get(f"{MAILPIT}/api/v1/search", params={"query": q, "limit": limit}, timeout=15)
    return r.json().get("messages", [])


def mail_body(mid):
    r = requests.get(f"{MAILPIT}/api/v1/message/{mid}", timeout=15)
    return r.json()


def wait_mails(to, count=1, timeout=30, subject=None):
    end = time.time() + timeout
    while time.time() < end:
        ms = mail_search(to)
        if subject:
            ms = [m for m in ms if subject.lower() in m["Subject"].lower()]
        if len(ms) >= count:
            return ms
        time.sleep(0.4)
    return mail_search(to)


def mail_text(m):
    full = mail_body(m["ID"])
    return (full.get("Text") or "") + "\n" + (full.get("HTML") or "")


def mail_token(to, subject=None, nth=-1, timeout=30, count=1):
    """Return the token (query parameter `token`) of the nth newest mail (optionally with `subject`) addressed to `to`."""
    ms = wait_mails(to, count, timeout, subject)
    if subject:
        ms = [m for m in ms if subject.lower() in m["Subject"].lower()]
    if not ms:
        raise AssertionError(f"no mail for {to} subject={subject}")
    ms = sorted(ms, key=lambda m: m["Created"])
    text = mail_text(ms[nth])
    m = re.search(r"[?&]token=([A-Za-z0-9_\-%.~]+)", text)
    if not m:
        raise AssertionError(f"no token in mail: {text[:300]!r}")
    return m.group(1)


def mail_subjects(to):
    return sorted(m["Subject"] for m in mail_search(to))


# ---------------------------------------------------------------- database access (state inspection)
def psql(sql):
    out = subprocess.run(
        ["docker", "compose", "-p", PROJECT, "exec", "-T", "database", "psql", "-U", "app", "-d", "app", "-At", "-F", "|", "-c", sql],
        cwd=ROOT, capture_output=True, text=True, timeout=60)
    if out.returncode != 0:
        raise RuntimeError(out.stderr)
    return [r for r in out.stdout.splitlines() if r]


# ---------------------------------------------------------------- crypto helpers
def totp(secret_b32, offset=0, step=30):
    key = base64.b32decode(secret_b32.upper() + "=" * (-len(secret_b32) % 8))
    counter = int(time.time() // step) + offset
    digest = hmac.new(key, struct.pack(">Q", counter), hashlib.sha1).digest()
    o = digest[-1] & 0x0F
    code = (struct.unpack(">I", digest[o:o + 4])[0] & 0x7FFFFFFF) % 1_000_000
    return f"{code:06d}"


_private_key = None


def private_key():
    global _private_key
    if _private_key is None:
        out = subprocess.run(
            ["docker", "run", "--rm", "-v", f"{PROJECT}_load_test_keys:/s:ro", "--entrypoint", "cat",
             "mirror.gcr.io/alpine/openssl:3.5.10@sha256:5a8034c63380257ea9aa9b7e3f34a0c3a454103cadc1ac5f401a11ead041736c",
             "/s/jwt/private.pem"], capture_output=True, text=True, timeout=120)
        if out.returncode != 0 or "PRIVATE" not in out.stdout:
            raise Skip("cannot read the signing key: " + out.stderr[:200])
        _private_key = out.stdout
    return _private_key


def forge(claims=None, key=None, alg="RS256", headers=None, drop=()):
    now = int(time.time())
    c = {"sub": "qa-service", "iss": "vilnacrm-user-service", "aud": "vilnacrm-api", "exp": now + 900, "iat": now, "nbf": now,
         "jti": uuid.uuid4().hex, "sid": uuid.uuid4().hex, "roles": ["ROLE_SERVICE"], "scopes": ["users:create"]}
    c.update(claims or {})
    for d in drop:
        c.pop(d, None)
    return jwt.encode(c, key or private_key(), algorithm=alg, headers=headers)


_service_token = None


def service_token():
    global _service_token
    if _service_token is None or time.time() % 1 < 0:
        _service_token = forge()
    return _service_token


def b64u(b):
    return base64.urlsafe_b64encode(b).rstrip(b"=").decode()


def alg_none(claims):
    now = int(time.time())
    c = {"sub": "qa-service", "iss": "vilnacrm-user-service", "aud": "vilnacrm-api", "exp": now + 900, "iat": now, "nbf": now,
         "jti": uuid.uuid4().hex, "sid": uuid.uuid4().hex, "roles": ["ROLE_SERVICE"]}
    c.update(claims or {})
    return b64u(json.dumps({"alg": "none", "typ": "JWT"}).encode()) + "." + b64u(json.dumps(c).encode()) + "."


def decode_unverified(tok):
    return jwt.decode(tok, options={"verify_signature": False})


# ---------------------------------------------------------------- fixtures
class User:
    def __init__(self, mail, password, uid=None):
        self.email, self.password, self.id = mail, password, uid
        self.access = self.refresh = self.cookie = None
        self.secret = None
        self.codes = []

    @property
    def bearer(self):
        return self.access

    def __repr__(self):
        return f"User({self.email})"


def register(mail=None, password=PASSWORD, initials="QA", confirm=False, **extra):
    mail = mail or email()
    body = {"email": mail, "initials": initials, "password": password}
    body.update(extra)
    r = post("/api/users", body)
    assert r.status == 201, f"register failed: {r}"
    u = User(mail, password, r.json.get("id"))
    if confirm:
        confirm_user(u)
    return u


def confirm_user(u):
    tok = mail_token(u.email)
    r = call("PATCH", "/api/users/confirm", json_body={"token": tok}, ctype="application/merge-patch+json")
    assert r.status == 200, f"confirm failed: {r}"
    return r


def signin_raw(mail, password, remember=False, **kw):
    body = {"email": mail, "password": password}
    if remember:
        body["rememberMe"] = True
    return post("/api/signin", body, **kw)


def login(u=None, confirm=True, remember=False):
    """Register (if needed), confirm and sign in; returns a User with tokens."""
    u = u or register(confirm=confirm)
    r = signin_raw(u.email, u.password, remember)
    assert r.status == 200, f"signin failed: {r}"
    u.access, u.refresh = r.json["access_token"], r.json["refresh_token"]
    u.pending = r.json.get("pending_session_id")
    c = r.cookie("__Host-auth_token")
    u.cookie = c.split(";")[0].split("=", 1)[1] if c else None
    u.signin = r
    return u


def enable_2fa(u):
    r = post("/api/2fa/setup", {}, token=u.access)
    assert r.status == 200, f"2fa setup failed: {r}"
    u.secret = r.json["secret"]
    # the code of the previous window, so that the current window's code is still unspent for the first sign-in
    r2 = post("/api/2fa/confirm", {"twoFactorCode": totp(u.secret, -1)}, token=u.access)
    assert r2.status == 200, f"2fa confirm failed: {r2}"
    u.codes = r2.json.get("recovery_codes", [])
    return u


def signin_2fa(u, code=None):
    r = signin_raw(u.email, u.password)
    assert r.status == 200 and r.json.get("2fa_enabled") and r.json.get("pending_session_id"), f"expected pending 2FA: {r}"
    r2 = post("/api/signin/2fa", {"pendingSessionId": r.json["pending_session_id"], "twoFactorCode": code or totp(u.secret)})
    return r2


def parallel(fns, workers=16):
    with ThreadPoolExecutor(max_workers=workers) as ex:
        futs = [ex.submit(f) for f in fns]
        return [f.result() for f in futs]


def gql(query, variables=None, token=None, **kw):
    body = {"query": query}
    if variables is not None:
        body["variables"] = variables
    return call("POST", "/api/graphql", json_body=body, token=token, contract=False, **kw)


# ---------------------------------------------------------------- assertions
def expect(r, status, msg=""):
    assert r.status == status, f"expected {status}, got {r.status}: {r.text[:300]!r} {msg}"
    return r


def expect_in(r, statuses, msg=""):
    assert r.status in statuses, f"expected one of {statuses}, got {r.status}: {r.text[:300]!r} {msg}"
    return r


def expect_problem(r, status, detail=None):
    expect(r, status)
    ct = r.h("content-type") or ""
    assert "application/problem+json" in ct, f"content-type {ct!r} is not problem+json, body {r.text[:200]!r}"
    j = r.json
    assert isinstance(j, dict) and "status" in j or "detail" in j, f"not a problem document: {r.text[:200]!r}"
    if detail is not None:
        assert detail in str(j.get("detail", "")), f"detail {j.get('detail')!r} lacks {detail!r}"
    return r


def no_leak(r):
    low = r.text.lower()
    for bad in ("stack backtrace", "panicked at", "sqlx", "postgres", "rust_backtrace", "/home/", ".rs:", "thread '", "src/"):
        assert bad not in low, f"internal detail {bad!r} in body: {r.text[:300]!r}"
    return r
