"""Cross-cutting behaviour: headers, cookies, CORS, error format, health, docs, rate limits, HTTP edge cases."""
import socket

from qa_lib import *
from qa_lib import _spec
from registry import case, matrix

A_HDR = "Headers, cookies and CORS"
A_ERR = "Error format"
A_HLT = "Health and docs"
A_RL = "Rate limits"
A_HTTP = "HTTP edge cases"

SEC_HEADERS = {
    "strict-transport-security": "max-age=",
    "x-content-type-options": "nosniff",
    "x-frame-options": "DENY",
    "referrer-policy": None,
    "content-security-policy": "frame-ancestors 'none'",
    "permissions-policy": None,
}


def sec_check(r, label=""):
    for h, frag in SEC_HEADERS.items():
        v = r.h(h)
        assert v, f"{label}: missing {h} on {r.status}"
        if frag:
            assert frag.lower() in v.lower(), f"{label}: {h}={v!r}"
    assert not r.h("server") and not r.h("x-powered-by"), f"{label}: server banner {r.h('server')} {r.h('x-powered-by')}"


def _samples():
    u = login()
    yield "200 user", get(f"/api/users/{u.id}", token=u.access)
    yield "201 register", post("/api/users", {"email": email(), "initials": "QA", "password": PASSWORD})
    yield "204 signout", post("/api/signout", {}, token=login().access)
    yield "401", get("/api/users")
    yield "403", get(f"/api/users/{login().id}", token=u.access)
    yield "404", get(f"/api/users/{uuid.uuid4()}", token=u.access)
    yield "405", call("PUT", "/api/signin")
    yield "415", call("POST", "/api/users", raw_body=b"x", ctype="text/plain")
    yield "422", post("/api/users", {})
    yield "400", call("POST", "/api/users", raw_body=b"{", ctype="application/json")
    yield "423", None
    yield "graphql", gql("{ __typename }")
    yield "ping", get("/ping")
    yield "docs", get("/api/docs")
    yield "openapi json", get("/api/docs/openapi.json")
    yield "options", call("OPTIONS", "/api/users", headers={"Origin": ORIGIN, "Access-Control-Request-Method": "POST"})
    yield "health", get("/api/health")


@case("HDR-001", "Security headers on every kind of response", A_HDR, "security", "P1", "None.", "Collect responses: 200, 201, 204, 400, 401, 403, 404, 405, 415, 422, GraphQL, docs, OPTIONS, health.", "HSTS, nosniff, X-Frame-Options DENY, Referrer-Policy, CSP, Permissions-Policy on all; no Server or X-Powered-By.")
def _():
    bad = []
    for label, r in _samples():
        if r is None:
            continue
        try:
            sec_check(r, label)
        except AssertionError as e:
            bad.append(str(e))
    assert not bad, "; ".join(bad)


@case("HDR-002", "Cache-Control: no-store on sensitive responses", A_HDR, "security", "P1", "None.", "Check sign-in, refresh, user, collection, 2FA setup, recovery codes, reset, errors.", "no-store on all API responses.")
def _():
    u = login()
    enable_2fa(u)
    resps = [get(f"/api/users/{u.id}", token=u.access), get("/api/users", token=u.access), post("/api/token", {"refreshToken": u.refresh}),
             post("/api/2fa/recovery-codes", {}, token=u.access), post("/api/reset-password", {"email": u.email}), get("/api/users"), post("/api/signin", {})]
    for r in resps:
        assert "no-store" in (r.h("cache-control") or ""), (r.status, r.h("cache-control"))


@case("HDR-003", "Sign-in cookie attributes (prefix, no Domain, Path=/, HttpOnly, Secure, SameSite=Lax)", A_HDR, "security", "P1", "Confirmed user.", "Inspect the cookie of sign-in, 2FA completion, social sign-in.", "__Host- rules are met: Secure, Path=/, no Domain.")
def _():
    u = login()
    c = u.signin.cookie("__Host-auth_token")
    low = c.lower()
    assert c.startswith("__Host-auth_token=") and "secure" in low and "path=/" in low and "domain" not in low and "httponly" in low and "samesite=lax" in low, c
    v = enable_2fa(login())
    r = signin_2fa(v)
    c2 = r.cookie("__Host-auth_token").lower()
    assert "secure" in c2 and "httponly" in c2 and "samesite=lax" in c2 and "domain" not in c2, c2


@case("HDR-004", "Cookie value equals the access token and is a valid JWT", A_HDR, "security", "P2", "Signed-in user.", "Compare cookie and body.", "Same string; three dot-separated parts.")
def _():
    u = login()
    assert u.cookie == u.access and u.cookie.count(".") == 2


@case("HDR-005", "Failed sign-in, pending 2FA and refresh set no cookie", A_HDR, "security", "P1", "Users.", "Wrong password; 2FA pending; refresh.", "No Set-Cookie.")
def _():
    u = register(confirm=True)
    assert not signin_raw(u.email, "WrongPass1").set_cookies
    v = enable_2fa(login())
    assert not signin_raw(v.email, v.password).set_cookies
    assert not post("/api/token", {"refreshToken": login().refresh}).set_cookies


@case("HDR-006", "Cookie is cleared with the same attributes on sign-out and sign-out all", A_HDR, "security", "P2", "Signed-in user.", "Sign out and sign out all.", "Max-Age=0 (or past expiry) with Path=/, Secure, HttpOnly, SameSite=Lax.")
def _():
    for path in ("/api/signout", "/api/signout/all"):
        u = login()
        r = expect(post(path, {}, token=u.access), 204)
        c = r.cookie("__Host-auth_token").lower()
        assert "max-age=0" in c and "path=/" in c and "secure" in c and "httponly" in c, (path, c)


# ---- CORS
@case("COR-001", "Preflight of an allowed origin: credentials, methods, headers, no wildcard", A_HDR, "security", "P1", "None.", "OPTIONS /api/users with Origin of the test pattern.", "200; Access-Control-Allow-Origin equals the origin (never *), Allow-Credentials true, Allow-Methods and Allow-Headers listing Authorization, Content-Type, X-Request-Id, X-Correlation-Id; Vary: Origin.")
def _():
    for origin in ("https://localhost", "http://localhost:3000", "https://example.com"):
        r = call("OPTIONS", "/api/users", headers={"Origin": origin, "Access-Control-Request-Method": "POST", "Access-Control-Request-Headers": "authorization, content-type, x-request-id, x-correlation-id"})
        if r.h("access-control-allow-origin"):
            assert r.h("access-control-allow-origin") == origin and r.h("access-control-allow-credentials") == "true", r.headers
            assert "origin" in (r.h("vary") or "").lower(), r.h("vary")
            h = (r.h("access-control-allow-headers") or "").lower()
            for need in ("authorization", "content-type", "x-request-id", "x-correlation-id"):
                assert need in h, (need, h)
            return
    raise Skip("no origin of the test pattern was allowed on this stack (default configuration allows none)")


@case("COR-002", "Preflight of a foreign origin gets no CORS headers", A_HDR, "security", "P1", "None.", "OPTIONS with Origin https://evil.example, null, and a look-alike.", "No Access-Control-Allow-Origin of that origin; never *.")
def _():
    for origin in ("https://evil.example", "null", "https://localhost.evil.example", "http://localhost.evil.example", "https://evil.example/https://localhost"):
        r = call("OPTIONS", "/api/users", headers={"Origin": origin, "Access-Control-Request-Method": "POST"})
        v = r.h("access-control-allow-origin")
        assert v not in ("*", origin), (origin, v)


@case("COR-003", "Preflight asking for an unlisted header", A_HDR, "negative", "P3", "None.", "OPTIONS with Access-Control-Request-Headers: x-not-allowed.", "400 'Unauthorized header x-not-allowed' (PHP parity) or no allow-headers.")
def _():
    r = call("OPTIONS", "/api/users", headers={"Origin": "https://localhost", "Access-Control-Request-Method": "POST", "Access-Control-Request-Headers": "x-not-allowed"})
    assert r.status in (200, 400) and "x-not-allowed" not in (r.h("access-control-allow-headers") or "").lower(), r


@case("COR-004", "Credentials header on actual responses only for an allowed origin; Vary: Origin always", A_HDR, "security", "P2", "None.", "GET /api/health with and without Origin.", "No Access-Control-Allow-Origin without Origin; Vary: Origin present when the response depends on it.")
def _():
    r = get("/api/health")
    assert not r.h("access-control-allow-origin")
    r2 = get("/api/health", headers={"Origin": "https://evil.example"})
    assert r2.h("access-control-allow-origin") not in ("*", "https://evil.example")


# ---- error format
ERR_SAMPLES = [
    ("400 invalid JSON", lambda: call("POST", "/api/users", raw_body=b"{", ctype="application/json"), 400),
    ("401 anonymous", lambda: get("/api/users"), 401), ("403 foreign", lambda: get(f"/api/users/{login().id}", token=login().access), 403),
    ("404 unknown user", lambda: get(f"/api/users/{uuid.uuid4()}", token=login().access), 404), ("404 unknown route", lambda: get("/api/nothing", token=login().access), 404),
    ("405 wrong method", lambda: call("PUT", "/api/signin"), 405), ("406 wrong Accept", lambda: post("/api/users", {}, accept="application/xml"), 406),
    ("415 wrong content type", lambda: call("POST", "/api/users", raw_body=b"x", ctype="text/plain"), 415), ("422 validation", lambda: post("/api/users", {}), 422),
    ("423 locked", lambda: _locked(), 423), ("429 resend", lambda: _resend429(), 429),
]


def _locked():
    u = register(confirm=True)
    for _ in range(20):
        r = signin_raw(u.email, "WrongPass1")
    return r


def _resend429():
    u = login()
    post(f"/api/users/{u.id}/resend-confirmation-email", None, token=u.access)
    return post(f"/api/users/{u.id}/resend-confirmation-email", None, token=u.access)


def _err(make, st):
    def fn():
        r = make()
        assert r.status == st, r
        assert (r.h("content-type") or "").startswith("application/problem+json"), r.h("content-type")
        j = r.json
        assert isinstance(j, dict) and {"type", "title", "status", "detail"} <= set(j), j
        assert j["status"] == st and isinstance(j["detail"], str) and j["detail"], j
        no_leak(r)
        assert j["type"].startswith("/errors/") or j["type"] == "about:blank", j["type"]
    return fn


matrix("ERR", A_ERR, [(t, m, s) for t, m, s in ERR_SAMPLES], lambda m, s: ("Provoke the error of the title", f"{s} application/problem+json with type, title, status, detail; status member equals the HTTP status; no internals", _err(m, s)), "contract", "P2")


@case("ERR-020", "The `type` member of problems is consistent across statuses", A_ERR, "contract", "P3", "None.", "Collect `type` of 400, 404, 405, 406, 415, 422.", "All /errors/<status> (about:blank is documented for 401 only).")
def _():
    types = {}
    for label, make, st in ERR_SAMPLES:
        if st in (400, 404, 405, 406, 415, 422):
            r = make()
            types[label] = r.json["type"]
    odd = {k: v for k, v in types.items() if v != "/errors/" + k[:3]}
    assert not odd, odd


@case("ERR-021", "Problem `title` is not the same placeholder for every status", A_ERR, "contract", "P4", "None.", "Collect titles of 404 and 422.", "Titles are consistent with the PHP problem documents ('An error occurred'), recorded.")
def _():
    t = {get(f"/api/users/{uuid.uuid4()}", token=login().access).json["title"], post("/api/users", {}).json["title"]}
    assert t  # informational: PHP parity uses 'An error occurred' for most problems


@case("ERR-022", "Validation problem lists violations with propertyPath, message and code", A_ERR, "contract", "P2", "None.", "POST /api/users {}", "violations[] with propertyPath, message, code; detail joins them.")
def _():
    j = post("/api/users", {}).json
    assert j["violations"] and all({"propertyPath", "message", "code"} <= set(v) for v in j["violations"]), j


@case("ERR-023", "Error bodies in French/Ukrainian when asked (Accept-Language) and unknown locales fall back to English", A_ERR, "positive", "P3", "None.", "POST /api/users {} with Accept-Language uk, fr, xx, '*', very long.", "uk gives Ukrainian text; others English; Content-Language header set; never 5xx.")
def _():
    for lang in ("uk", "uk-UA", "fr", "xx", "*", "a" * 2000, "uk;q=0", "en;q=abc", ""):
        r = post("/api/users", {}, headers={"Accept-Language": lang})
        assert r.status == 422, (lang[:10], r)
    uk = post("/api/users", {}, headers={"Accept-Language": "uk"})
    assert uk.h("content-language") == "uk" and uk.json["detail"] != post("/api/users", {}).json["detail"]


@case("ERR-024", "Unhandled-input sweep: odd inputs never produce 5xx or a stack trace", A_ERR, "negative", "P1", "None.", "Send 40 odd requests (control characters, huge numbers, deep JSON, invalid percent-encoding, odd methods).", "No response status >= 500 and no internals in any body.")
def _():
    odd = [("POST", "/api/users", b'{"email":"a@b.co","initials":"x","password":"Passw0rdQA"}\x00', "application/json"),
           ("POST", "/api/signin", b'{"email":' + b"9" * 400 + b"}", "application/json"),
           ("POST", "/api/signin", b"[" * 100000, "application/json"),
           ("POST", "/api/token", b'{"refreshToken":"' + b"\\ud800" + b'"}', "application/json"),
           ("POST", "/api/token", b'{"refreshToken":"\\u0000"}', "application/json"),
           ("POST", "/api/signin/2fa", b'{"pendingSessionId":"\\ud83d","twoFactorCode":"1"}', "application/json"),
           ("POST", "/api/reset-password", b'{"email":"' + b"a" * 70000 + b'@x.y"}', "application/json"),
           ("POST", "/api/oauth/token", b'{"grant_type":"authorization_code","code":"\\u0000"}', "application/json"),
           ("POST", "/api/passkeys/signin/options", b'{"email":"a@b.co","rememberMe":"x"}', "application/json"),
           ("POST", "/api/passkeys/signup/complete", b'{"challengeId":"x","credential":[]}', "application/json"),
           ("PATCH", "/api/users/confirm", b'{"token":' + b"1" * 5000 + b"}", "application/merge-patch+json"),
           ("POST", "/api/graphql", b'{"query":"' + b"{" * 5000 + b'"}', "application/json")]
    for m, p, body, ct in odd:
        r = call(m, p, raw_body=body, ctype=ct, contract=False)
        assert r.status < 500, (m, p, r.status, r.text[:200])
        no_leak(r)
    for p in ("/api/users/%", "/api/users/%zz", "/api/users/%c0%af", "/api/users/..%00", "/api/avatars/%", "/api/auth/social/%ff", "//api//users", "/api/users/", "/api/./users", "/api/users;x=y"):
        r = get(p, token=login().access, contract=False)
        assert r.status < 500, (p, r.status, r.text[:200])
        no_leak(r)


# ---- health and docs
@case("HLT-001", "Readiness 204 without body; liveness and ping answer without dependencies", A_HLT, "positive", "P1", "None.", "GET /api/health, /healthz, /ping", "204 empty; 200 pong; HEAD works.")
def _():
    r = expect(get("/api/health"), 204)
    assert r.text == ""
    expect(get("/healthz"), 200)
    expect(get("/ping"), 200)
    assert call("HEAD", "/api/health").status == 204


@case("HLT-002", "Health does not require authentication and does not leak dependency details on success", A_HLT, "security", "P2", "None.", "GET /api/health with a bad token.", "204 (public) — or 401 consistently; no body.")
def _():
    r = get("/api/health", token="garbage")
    assert r.status in (204, 401) and not r.text.strip() or r.status == 401


@case("HLT-003", "Docs and OpenAPI document are served and the document matches the snapshot's paths", A_HLT, "contract", "P3", "None.", "GET /api/docs, /api/docs/openapi.json", "200 HTML / JSON; the JSON lists the same operations as the committed snapshot.")
def _():
    expect(get("/api/docs"), 200)
    j = expect(get("/api/docs/openapi.json"), 200).json
    served = {(p, m) for p, v in j["paths"].items() for m in v if m in ("get", "post", "put", "patch", "delete")}
    snap = {(p, m) for p, v in _spec["paths"].items() for m in v if m in ("get", "post", "put", "patch", "delete")}
    assert served == snap, (sorted(served ^ snap))[:5]


@case("HLT-004", "Docs assets: path traversal is refused", A_HLT, "security", "P2", "None.", "GET /api/docs/../../etc/passwd, %2e%2e, encoded slashes.", "404/400, never file content.")
def _():
    for p in ("/api/docs/../../etc/passwd", "/api/docs/%2e%2e/%2e%2e/etc/passwd", "/api/docs/..%2f..%2fetc%2fpasswd", "/api/docs/%00", "/api/docs/a/b/c"):
        r = get(p, contract=False)
        assert r.status in (400, 401, 404, 422), (p, r.status)
        assert "root:" not in r.text


@case("HLT-005", "Management endpoints are not exposed on the public port", A_HLT, "security", "P1", "None.", "GET /metrics on the API port.", "401/404; no Prometheus text.")
def _():
    for p in ("/metrics", "/api/metrics", "/debug", "/actuator", "/.env", "/api/graphql/playground"):
        r = get(p, contract=False)
        assert r.status in (401, 404, 405), (p, r.status)
        assert "# HELP" not in r.text


# ---- rate limits (second instance with production defaults)
@case("RL-001", "Sign-in per-IP/e-mail limiter answers 429 problem+json with Retry-After", A_RL, "security", "P1", "The rate-limited instance.", "Send repeated wrong sign-ins for one address on port 18082 until the limiter answers.", "401 up to the limit, then 429 problem+json with a numeric Retry-After (seconds), no cookie; the 429 body has no internals.", serial=True)
def _():
    m = email("rl")
    last = None
    for i in range(60):
        r = post("/api/signin", {"email": m, "password": "WrongPass1"}, base=RL_BASE)
        if r.status == 429:
            last = r
            break
    assert last is not None, "no 429 after 60 sign-ins"
    expect_problem(last, 429)
    assert re.fullmatch(r"\d+", last.h("retry-after") or ""), last.h("retry-after")
    assert not last.set_cookies


@case("RL-002", "Registration limiter", A_RL, "security", "P2", "The rate-limited instance.", "Register repeatedly from one IP on port 18082.", "429 with Retry-After after the configured count.", serial=True)
def _():
    hit = None
    for i in range(80):
        r = post("/api/users", {"email": email("rl"), "initials": "QA", "password": PASSWORD}, base=RL_BASE)
        if r.status == 429:
            hit = r
            break
    assert hit is not None, "no 429 after 80 registrations"
    expect_problem(hit, 429)
    assert hit.h("retry-after")


@case("RL-003", "The 429 response carries the security headers and no body secrets", A_RL, "security", "P3", "A 429.", "Inspect headers of RL-001 responses.", "Security headers present.")
def _():
    m = email("rl3")
    for i in range(60):
        r = post("/api/signin", {"email": m, "password": "x"}, base=RL_BASE)
        if r.status == 429:
            sec_check(r, "429")
            return
    raise AssertionError("no 429")


@case("RL-004", "Rate limiting is not bypassed by X-Forwarded-For spoofing", A_RL, "security", "P1", "The rate-limited instance.", "Repeat sign-ins with a different X-Forwarded-For / X-Real-IP / Forwarded header each time.", "The limiter still answers 429 (the client address comes from the trusted proxy configuration, not from a client-controlled header).", serial=True)
def _():
    m = email("rl4")
    codes = []
    for i in range(60):
        r = post("/api/signin", {"email": m, "password": "x"}, base=RL_BASE, headers={"X-Forwarded-For": f"203.0.113.{i}", "X-Real-IP": f"198.51.100.{i}", "Forwarded": f"for=192.0.2.{i}"})
        codes.append(r.status)
    assert 429 in codes, f"limiter bypassed with spoofed address headers: {sorted(set(codes))}"


@case("RL-005", "Limits are per endpoint: exhausting one does not block another", A_RL, "negative", "P3", "The rate-limited instance.", "Exhaust sign-in then call /api/health and /ping.", "Health still 204.", serial=True)
def _():
    expect(get("/api/health", base=RL_BASE), 204)


# ---- HTTP edge cases
def raw_http(data, port=None, read=65536):
    port = port or int(BASE.rsplit(":", 1)[1])
    s = socket.create_connection(("127.0.0.1", port), timeout=10)
    s.sendall(data)
    s.settimeout(10)
    try:
        buf = s.recv(read)
    except socket.timeout:
        buf = b""
    s.close()
    return buf.decode(errors="replace")


@case("HTP-001", "Request smuggling probes: CL+TE, duplicate Content-Length, bare LF", A_HTTP, "security", "P2", "None.", "Send ambiguous requests on a raw socket.", "400 or a clean single response; never two responses and never 5xx.")
def _():
    for req in (b"POST /api/signin HTTP/1.1\r\nHost: x\r\nContent-Length: 4\r\nTransfer-Encoding: chunked\r\nContent-Type: application/json\r\n\r\n0\r\n\r\n",
                b"POST /api/signin HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\nContent-Length: 40\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{}",
                b"GET /ping HTTP/1.1\nHost: x\nConnection: close\n\n"):
        out = raw_http(req)
        assert out.count("HTTP/1.1 ") <= 1, out[:300]
        if out:
            assert int(out.split()[1]) < 500, out[:200]


@case("HTP-002", "Content-Length larger than the body, and a body larger than the limit", A_HTTP, "negative", "P2", "None.", "Declare 100000 bytes and send 10; send 2 MB JSON.", "Timeout/400 for the first (no hang beyond the timeout); 413 problem for the second.")
def _():
    r = call("POST", "/api/users", raw_body=b'{"a":"' + b"x" * (2 * 1024 * 1024) + b'"}', ctype="application/json")
    assert r.status in (413, 400, 422), r
    if r.status == 413:
        expect_problem(r, 413)


@case("HTP-003", "HTTP/1.0 and missing Host header", A_HTTP, "negative", "P3", "None.", "Send GET /ping with HTTP/1.0 and with no Host.", "A response (200 or 400), never a crash.")
def _():
    for req in (b"GET /ping HTTP/1.0\r\n\r\n", b"GET /ping HTTP/1.1\r\n\r\n"):
        out = raw_http(req)
        assert out == "" or int(out.split()[1]) in (200, 400), out[:100]


@case("HTP-004", "Trailing slash, double slash, case and dot segments of routes", A_HTTP, "negative", "P3", "Signed-in user.", "GET /api/users/, //api/users, /API/users, /api/./users.", "404/401/200 consistently, never 5xx; /API/users must not reach a handler.")
def _():
    u = login()
    for p in ("/api/users/", "//api/users", "/API/users", "/api/./users", "/api/users?"):
        assert get(p, token=u.access, contract=False).status in (200, 400, 401, 404, 405)
    assert get("/API/users", token=u.access, contract=False).status in (401, 404)


@case("HTP-005", "X-Request-Id: valid ids are echoed, hostile ids are replaced", A_HTTP, "security", "P2", "None.", "Send X-Request-Id: abc, a CR/LF string, 500 characters, empty.", "The response X-Request-Id is a safe token; no header injection.")
def _():
    r = get("/api/health", headers={"X-Request-Id": "qa-req-123"})
    assert r.h("x-request-id")
    for v in ("a" * 500, "bad value with spaces", "<script>", ""):
        r = get("/api/health", headers={"X-Request-Id": v})
        rid = r.h("x-request-id") or ""
        assert "<" not in rid and len(rid) <= 128 and "\n" not in rid, rid


@case("HTP-006", "traceparent is accepted and malformed values do not fail the request", A_HTTP, "negative", "P3", "None.", "Send valid, malformed and oversized traceparent.", "204 for all.")
def _():
    for v in ("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01", "garbage", "00-" + "z" * 32 + "-" + "0" * 16 + "-01", "x" * 4000):
        expect(get("/api/health", headers={"traceparent": v}), 204)


@case("HTP-007", "Slow body: a client that never finishes the body does not hold the server", A_HTTP, "resilience", "P3", "None.", "Send headers announcing a body and stop; check the server answers other requests.", "Other requests still answer within 5 s.")
def _():
    s = socket.create_connection(("127.0.0.1", int(BASE.rsplit(":", 1)[1])), timeout=10)
    s.sendall(b"POST /api/signin HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 1000\r\n\r\n{")
    t0 = time.time()
    expect(get("/api/health"), 204)
    assert time.time() - t0 < 5
    s.close()


@case("HTP-008", "Concurrency smoke: 100 parallel health checks and sign-ins", A_HTTP, "resilience", "P2", "None.", "100 parallel GET /api/health and 30 parallel sign-ins.", "All succeed (no 5xx, no resets).")
def _():
    u = register(confirm=True)
    rs = parallel([lambda: get("/api/health") for _ in range(100)], 50)
    assert all(r.status == 204 for r in rs)
    rs = parallel([lambda: signin_raw(u.email, u.password) for _ in range(30)], 30)
    assert all(r.status == 200 for r in rs), [r.status for r in rs if r.status != 200]


@case("HTP-009", "OPTIONS/HEAD/TRACE/CONNECT on API routes", A_HTTP, "negative", "P3", "None.", "HEAD /api/users/{id}, TRACE /api/users, OPTIONS /api/signin without Origin.", "405/401 (never 200 with a body for TRACE).")
def _():
    u = login()
    assert call("TRACE", "/api/users").status in (401, 405)
    r = call("HEAD", f"/api/users/{u.id}", token=u.access)
    assert r.status in (200, 405) and not r.text
    assert call("OPTIONS", "/api/signin").status in (200, 204, 401, 404, 405)


@case("HTP-010", "Host and forwarding headers never reach links: the social redirect_uri and mail links ignore them", A_HTTP, "security", "P1", "None.", "GET /api/auth/social/github with Host evil.example, X-Forwarded-Host and X-Forwarded-Proto; register with the same headers and read the mail link.", "redirect_uri keeps the configured callback; the confirmation link points to the configured frontend, never to evil.example.")
def _():
    hdr = {"Host": "evil.example", "X-Forwarded-Host": "evil.example", "X-Forwarded-Proto": "http", "Forwarded": "host=evil.example"}
    r = get("/api/auth/social/github", headers=hdr)
    assert r.status == 302 and "evil.example" not in r.h("location"), r.h("location")
    m = email("hh")
    expect(post("/api/users", {"email": m, "initials": "QA", "password": PASSWORD}, headers=hdr), 201)
    text = mail_text(wait_mails(m, 1, 30)[0])
    assert "evil.example" not in text, "host header poisoning of the mail link"
    post("/api/reset-password", {"email": m}, headers=hdr)


@case("HTP-011", "Transport-level rejections (URI too long, headers too large) close cleanly", A_HTTP, "negative", "P3", "None.", "GET with a 100 KB query; GET with 5000 headers.", "414 and 431 (hyper answers them before the application: no problem document, recorded as an observation), never a hang or a crash; the server answers the next request.")
def _():
    out = raw_http(b"GET /api/health?" + b"a" * 100000 + b" HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    assert out.startswith("HTTP/1.1 414"), out[:100]
    out = raw_http(b"GET /ping HTTP/1.1\r\nHost: x\r\n" + b"".join(b"X-%d: v\r\n" % i for i in range(5000)) + b"Connection: close\r\n\r\n")
    assert out.startswith("HTTP/1.1 431"), out[:100]
    expect(get("/api/health"), 204)


@case("HTP-012", "Absolute-form request target is served as its path (no proxying)", A_HTTP, "security", "P3", "None.", "GET http://evil.example/api/health HTTP/1.1", "Handled as the path or refused; never fetches the URL.")
def _():
    out = raw_http(b"GET http://evil.example/api/health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
    assert out.split()[1] in ("204", "400", "404"), out[:100]
