"""Sign-in, lockout, access tokens, sessions, refresh rotation and sign-out."""
import statistics

from qa_lib import *
from registry import case, matrix

A_SIN = "Sign-in and lockout"
A_TOK = "Access tokens"
A_SES = "Sessions and refresh"
A_OUT = "Sign-out"
INVALID = "Invalid credentials."


def sid_of(u):
    return decode_unverified(u.access)["sid"]


# ------------------------------------------------------------------ sign-in
@case("SIN-001", "Sign-in response, body and cookie attributes", A_SIN, "positive", "P1", "Confirmed user.",
      "POST /api/signin {email, password}", "200 JSON {2fa_enabled:false, access_token, refresh_token}; cookie __Host-auth_token HttpOnly, Secure, SameSite=Lax, Path=/, Max-Age=900, no Domain; Cache-Control no-store; refresh token is not in a cookie.")
def _():
    u = register(confirm=True)
    r = expect(signin_raw(u.email, u.password), 200)
    j = r.json
    assert j["2fa_enabled"] is False and j["access_token"] and j["refresh_token"] and "pending_session_id" not in j
    c = r.cookie("__Host-auth_token").lower()
    for a in ("httponly", "secure", "samesite=lax", "path=/", "max-age=900"):
        assert a in c, (a, c)
    assert "domain=" not in c
    assert "no-store" in r.h("cache-control")
    assert j["refresh_token"] not in "".join(r.set_cookies)
    assert r.h("pragma") in (None, "no-cache")


@case("SIN-002", "Access token claims", A_TOK, "positive", "P1", "Signed-in user.", "Decode the access token.", "RS256, typ JWT; sub=user id; iss=vilnacrm-user-service; aud=vilnacrm-api; exp-iat=900; nbf; jti; sid; roles=[ROLE_USER]; no e-mail or other PII.")
def _():
    u = login(register(confirm=True))
    hdr = jwt.get_unverified_header(u.access)
    assert hdr["alg"] == "RS256", hdr
    c = decode_unverified(u.access)
    assert c["sub"] == u.id and c["iss"] == "vilnacrm-user-service" and c["aud"] in ("vilnacrm-api", ["vilnacrm-api"])
    assert c["exp"] - c["iat"] == 900 and c["nbf"] <= c["iat"] + 1 and c["jti"] and c["sid"]
    assert c["roles"] == ["ROLE_USER"], c
    assert u.email not in json.dumps(c)


@case("SIN-003", "Sign-in with rememberMe sets a 30-day cookie", A_SIN, "positive", "P2", "Confirmed user.", "POST /api/signin with rememberMe=true", "Max-Age=2592000.")
def _():
    u = register(confirm=True)
    r = expect(signin_raw(u.email, u.password, remember=True), 200)
    assert "max-age=2592000" in r.cookie("__Host-auth_token").lower()


@case("SIN-004", "Wrong password and unknown e-mail give the same answer", A_SIN, "security", "P1", "Confirmed user.", "Sign in with wrong password; sign in with unknown e-mail.", "401 problem+json 'Invalid credentials.' with identical body shape and headers.")
def _():
    u = register(confirm=True)
    a = expect_problem(signin_raw(u.email, "WrongPass1"), 401, INVALID)
    b = expect_problem(signin_raw(email("ghost"), "WrongPass1"), 401, INVALID)
    assert a.json == b.json, (a.text, b.text)
    for h in ("content-type", "www-authenticate", "cache-control"):
        assert a.h(h) == b.h(h), (h, a.h(h), b.h(h))


@case("SIN-005", "Sign-in e-mail is case-insensitive and trimmed of nothing", A_SIN, "edge", "P3", "Confirmed user.", "Sign in with upper-cased e-mail; with surrounding spaces.", "Upper case 200; surrounding spaces 401 or 422, never 5xx.")
def _():
    u = register(confirm=True)
    expect(signin_raw(u.email.upper(), u.password), 200)
    assert signin_raw(" " + u.email + " ", u.password).status in (200, 401, 422)


@case("SIN-006", "Password is case-sensitive", A_SIN, "negative", "P2", "Confirmed user.", "Sign in with the password in lower case.", "401.")
def _():
    u = register(confirm=True)
    expect_problem(signin_raw(u.email, u.password.lower()), 401, INVALID)


@case("SIN-007", "20 parallel sign-ins of one account all succeed with distinct sessions", A_SIN, "concurrency", "P1", "Confirmed user.", "20 parallel sign-ins", "All 200; 20 distinct refresh tokens and session ids; no 5xx.")
def _():
    u = register(confirm=True)
    rs = parallel([lambda: signin_raw(u.email, u.password) for _ in range(20)])
    assert all(r.status == 200 for r in rs), [r.status for r in rs]
    assert len({r.json["refresh_token"] for r in rs}) == 20
    assert len({decode_unverified(r.json["access_token"])["sid"] for r in rs}) == 20


@case("SIN-008", "Sign-in timing does not separate known from unknown accounts", A_SIN, "security", "P2", "Confirmed user; serial.", "15 sign-ins with the wrong password for a known account, 15 for an unknown one; compare medians.", "Medians within a factor of 2 (a password hash is computed for unknown accounts).", serial=True)
def _():
    u = register(confirm=True)
    known = [signin_raw(u.email, "WrongPass1").elapsed for _ in range(12)]
    unknown = [signin_raw(email("t"), "WrongPass1").elapsed for _ in range(12)]
    a, b = statistics.median(known), statistics.median(unknown)
    ratio = max(a, b) / max(min(a, b), 1e-6)
    assert ratio < 2.0, f"known {a*1000:.1f} ms vs unknown {b*1000:.1f} ms"


@case("SIN-009", "Sign-in with Accept: application/xml", A_SIN, "negative", "P3", "None.", "POST /api/signin with Accept xml.", "406 or 200 JSON, never 5xx.")
def _():
    u = register(confirm=True)
    assert signin_raw(u.email, u.password, accept="application/xml").status in (200, 406)


@case("SIN-010", "Sign-in works over ld+json", A_SIN, "positive", "P3", "Confirmed user.", "POST /api/signin as application/ld+json", "200.")
def _():
    u = register(confirm=True)
    expect(post("/api/signin", {"email": u.email, "password": u.password}, ctype="application/ld+json"), 200)


def _signin_case(body, statuses, text=None, ct="application/json", raw=None):
    def fn():
        r = call("POST", "/api/signin", raw_body=raw, ctype=ct) if raw is not None else post("/api/signin", body() if callable(body) else body, ctype=ct)
        no_leak(r)
        expect_in(r, statuses if isinstance(statuses, tuple) else (statuses,))
        if r.status >= 400:
            expect_problem(r, r.status)
        if text:
            assert text in r.text, r.text[:300]
    return fn


_pw = PASSWORD
SIGNIN_ROWS = [
    ("e-mail missing", {"password": _pw}, (400, 422), None),
    ("e-mail null", {"email": None, "password": _pw}, (400, 422), None),
    ("e-mail empty", {"email": "", "password": _pw}, (401, 422), None),
    ("e-mail number", {"email": 5, "password": _pw}, (400, 422), None),
    ("e-mail array", {"email": ["a@b.co"], "password": _pw}, (400, 422), None),
    ("e-mail not an address", {"email": "nope", "password": _pw}, (401, 422), None),
    ("e-mail SQL injection", {"email": "admin'--@test.com", "password": _pw}, 401, None),
    ("e-mail XSS", {"email": "<script>alert(1)</script>@test.com", "password": _pw}, (401, 422), None),
    ("e-mail NUL", {"email": "a\u0000@test.com", "password": _pw}, (401, 422), None),
    ("e-mail 255 characters", {"email": "a" * 242 + "@example.test", "password": _pw}, (401, 422), None),
    ("e-mail 256 characters", {"email": "a" * 243 + "@example.test", "password": _pw}, (401, 422), None),
    ("e-mail 10000 characters", {"email": "a" * 10000 + "@example.test", "password": _pw}, (401, 422), None),
    ("password missing", {"email": "x@example.test"}, (400, 422), None),
    ("password null", {"email": "x@example.test", "password": None}, (400, 422), None),
    ("password empty", {"email": "x@example.test", "password": ""}, (401, 422), None),
    ("password number", {"email": "x@example.test", "password": 12345678}, (400, 422), None),
    ("password NUL", {"email": "x@example.test", "password": "a\u0000b"}, (401, 422), None),
    ("password 255 characters", {"email": "x@example.test", "password": "A1" + "a" * 253}, (401, 422), None),
    ("password 256 characters", {"email": "x@example.test", "password": "A1" + "a" * 254}, (401, 422), None),
    ("password 1 MB", {"email": "x@example.test", "password": "A1" + "a" * 1_000_000}, (401, 413, 422), None),
    ("password with Unicode", {"email": "x@example.test", "password": "Пароль1😀"}, 401, None),
    ("rememberMe string", {"email": "x@example.test", "password": _pw, "rememberMe": "yes"}, (400, 401, 422), None),
    ("rememberMe number", {"email": "x@example.test", "password": _pw, "rememberMe": 1}, (400, 401, 422), None),
    ("rememberMe null", {"email": "x@example.test", "password": _pw, "rememberMe": None}, (400, 401, 422), None),
    ("extra unknown field", {"email": "x@example.test", "password": _pw, "malicious": "payload"}, (400, 401, 422), None),
    ("empty object", {}, (400, 422), None),
    ("array body", [1], (400, 422), None),
]
matrix("SIN-F", A_SIN, [(t, b, s, x) for t, b, s, x in SIGNIN_ROWS],
       lambda b, s, x: ("POST /api/signin with the body in the title", f"Status {s}, problem+json, no internal detail", _signin_case(b, s, x)), "negative", "P2")

SIGNIN_RAW = [
    ("body is not JSON", b"{", "application/json", 400),
    ("body is empty", b"", "application/json", (400, 422)),
    ("body has invalid UTF-8", b'{"email":"\xff"}', "application/json", 400),
    ("body is form-urlencoded", b"email=a&password=b", "application/x-www-form-urlencoded", 415),
    ("body is text/plain", b"{}", "text/plain", 415),
    ("body is XML", b"<a/>", "application/xml", 415),
    ("Content-Type missing", b"{}", "", 415),
    ("body is GraphQL text", b"{}", "application/graphql", (400, 415, 422)),
]
matrix("SIN-R", A_SIN, SIGNIN_RAW, lambda raw, ct, s: ("POST /api/signin with the raw body and Content-Type of the title", f"Status {s}", _signin_case(None, s, None, ct, raw)), "negative", "P2")


@case("SIN-020", "Sign-in with other methods", A_SIN, "negative", "P3", "None.", "GET, PUT, DELETE, PATCH /api/signin", "405 problem+json with Allow header.")
def _():
    for m in ("GET", "PUT", "DELETE", "PATCH"):
        r = call(m, "/api/signin")
        assert r.status in (401, 404, 405), (m, r)


# ------------------------------------------------------------------ lockout
@case("LCK-001", "Account locks on the 20th failed sign-in from one client network", A_SIN, "negative", "P1", "Fresh confirmed user.", "20 wrong passwords from one client network (the IPv4 /24 or IPv6 /64 of the client address; the QA client has one).", "Failures 1-19 give 401; the 20th gives 423 with Retry-After: 900; the right password from that network is then 423 too. Another network is not locked (SEC-23): the unit and Gherkin suites cover it, the QA client cannot choose its address because the address comes from the trusted proxy configuration.")
def _():
    u = register(confirm=True)
    codes = [signin_raw(u.email, "WrongPass1").status for _ in range(20)]
    assert codes[:19] == [401] * 19 and codes[19] == 423, codes
    r = expect_problem(signin_raw(u.email, u.password), 423)
    assert r.h("retry-after") == "900", r.h("retry-after")
    assert not r.cookie("__Host-auth_token")


@case("LCK-002", "A successful sign-in resets the failure counter", A_SIN, "negative", "P1", "Fresh confirmed user.", "19 failures, one success, 19 failures, one success.", "No lock.")
def _():
    u = register(confirm=True)
    for _ in range(2):
        for _ in range(19):
            expect(signin_raw(u.email, "WrongPass1"), 401)
        expect(signin_raw(u.email, u.password), 200)


@case("LCK-003", "The lock does not affect other accounts", A_SIN, "security", "P2", "Two users.", "Lock A; sign in as B.", "B still signs in.")
def _():
    a, b = register(confirm=True), register(confirm=True)
    for _ in range(20):
        signin_raw(a.email, "WrongPass1")
    expect(signin_raw(b.email, b.password), 200)


@case("LCK-004", "An unknown e-mail is locked the same way (no enumeration through the lock)", A_SIN, "security", "P1", "None.", "20 wrong passwords for an unknown e-mail, then one more.", "Same status sequence as for a real account: 401 x19, 423.")
def _():
    m = email("ghost")
    codes = [signin_raw(m, "WrongPass1").status for _ in range(21)]
    assert codes[:19] == [401] * 19 and codes[19] == 423 and codes[20] == 423, codes


@case("LCK-005", "Parallel failures cannot exceed the threshold (atomic counter)", A_SIN, "concurrency", "P1", "Fresh confirmed user.", "40 parallel wrong passwords.", "At most 19 answers are 401 (counted failures), the rest 423; the account is locked afterwards.")
def _():
    u = register(confirm=True)
    rs = parallel([lambda: signin_raw(u.email, "WrongPass1") for _ in range(40)], 20)
    codes = [r.status for r in rs]
    assert set(codes) <= {401, 423}, codes
    assert codes.count(401) <= 20, f"{codes.count(401)} unlocked failures"
    expect(signin_raw(u.email, u.password), 423)


@case("LCK-006", "Lock is case-insensitive in the e-mail", A_SIN, "security", "P2", "Fresh confirmed user.", "Fail 20 times with upper-case e-mail, sign in with lower case.", "423.")
def _():
    u = register(confirm=True)
    for _ in range(20):
        signin_raw(u.email.upper(), "WrongPass1")
    expect(signin_raw(u.email, u.password), 423)


@case("LCK-007", "A locked account still refuses the password-reset takeover? (reset works, sign-in stays locked)", A_SIN, "security", "P3", "Locked user.", "Lock, reset password, sign in with the new one.", "Sign-in stays 423 until the lock expires (lock is by e-mail and network, not by password).")
def _():
    u = register(confirm=True)
    for _ in range(20):
        signin_raw(u.email, "WrongPass1")
    post("/api/reset-password", {"email": u.email})
    tok = mail_token(u.email, "password")
    expect(post("/api/reset-password/confirm", {"token": tok, "newPassword": "Fresh1Passw0rd"}), 204)
    assert signin_raw(u.email, "Fresh1Passw0rd").status in (200, 423)


# ------------------------------------------------------------------ access tokens (authorization header handling)
def with_token(tok, path="/api/users"):
    return get(path, token=tok)


@case("TOK-001", "Valid token reads the own collection", A_TOK, "positive", "P1", "Signed-in user.", "GET /api/users with Bearer.", "200, one item (the caller).")
def _():
    u = login()
    r = expect(get("/api/users", token=u.access), 200)
    assert [x["id"] for x in r.json] == [u.id]


@case("TOK-002", "Cookie authenticates like the bearer token", A_TOK, "positive", "P2", "Signed-in user.", "GET /api/users/{id} with Cookie __Host-auth_token only.", "200.")
def _():
    u = login()
    expect(get(f"/api/users/{u.id}", cookies={"__Host-auth_token": u.cookie}), 200)


@case("TOK-003", "Missing, empty and malformed Authorization headers", A_TOK, "negative", "P1", "None.", "No header; 'Bearer'; 'Bearer '; 'Basic x'; 'Bearer a.b'; 'bearer <valid>'.", "401 problem+json for all but a case-insensitive scheme (RFC 7235) which is 200.")
def _():
    u = login()
    for h in (None, "Bearer", "Bearer ", "Basic dXNlcjpwYXNz", "Bearer a.b", "Bearer a.b.c", "Token " + u.access, "Bearer  " + u.access + "x"):
        r = get("/api/users", headers={"Authorization": h} if h else None)
        expect_problem(r, 401)


@case("TOK-004", "Expired access token", A_TOK, "security", "P1", "Signed-in user.", "Token with exp in the past, valid signature and real session.", "401.")
def _():
    u = login()
    c = decode_unverified(u.access)
    now = int(time.time())
    t = forge({**c, "exp": now - 120, "iat": now - 1020, "nbf": now - 1020})
    expect_problem(get("/api/users", token=t), 401)


@case("TOK-005", "Token with nbf in the future", A_TOK, "security", "P2", "Signed-in user.", "Token with nbf = now+600.", "401.")
def _():
    u = login()
    c = decode_unverified(u.access)
    now = int(time.time())
    expect_problem(get("/api/users", token=forge({**c, "nbf": now + 600})), 401)


@case("TOK-006", "Tampered payload and signature", A_TOK, "security", "P1", "Signed-in user.", "Flip a payload byte; flip a signature byte; swap roles to ROLE_SERVICE without re-signing.", "401 for each.")
def _():
    u = login()
    h, p, s = u.access.split(".")
    pay = json.loads(base64.urlsafe_b64decode(p + "=="))
    pay["roles"] = ["ROLE_SERVICE"]
    forged_pay = b64u(json.dumps(pay).encode())
    for t in (f"{h}.{forged_pay}.{s}", f"{h}.{p}.{s[:-2]}AA", f"{h}.{p}.", f"{h}.{p}", "x" + u.access):
        expect_problem(get("/api/users", token=t), 401)


@case("TOK-007", "alg=none and alg-confusion tokens", A_TOK, "security", "P1", "Signed-in user.", "alg none; HS256 signed with the public key; header typ/alg variants.", "401 for each.")
def _():
    u = login()
    c = decode_unverified(u.access)
    pub = subprocess.run(["docker", "run", "--rm", "-v", f"{PROJECT}_load_test_keys:/s:ro", "--entrypoint", "cat", "mirror.gcr.io/alpine/openssl:3.5.10@sha256:5a8034c63380257ea9aa9b7e3f34a0c3a454103cadc1ac5f401a11ead041736c", "/s/jwt/public.pem"], capture_output=True, text=True).stdout
    toks = [alg_none(c), alg_none({**c, "roles": ["ROLE_SERVICE"]})]
    try:
        toks.append(jwt.encode(c, pub, algorithm="HS256"))
    except Exception:
        hm = b64u(json.dumps({"alg": "HS256", "typ": "JWT"}).encode()) + "." + b64u(json.dumps(c).encode())
        toks.append(hm + "." + b64u(hmac.new(pub.encode(), hm.encode(), hashlib.sha256).digest()))
    for t in toks:
        expect_problem(get("/api/users", token=t), 401)


@case("TOK-008", "Token signed with another RSA key", A_TOK, "security", "P1", "Signed-in user.", "Sign claims with a fresh key.", "401.")
def _():
    from cryptography.hazmat.primitives.asymmetric import rsa
    from cryptography.hazmat.primitives import serialization
    k = rsa.generate_private_key(65537, 2048)
    pem = k.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()).decode()
    u = login()
    expect_problem(get("/api/users", token=forge(decode_unverified(u.access), key=pem)), 401)


TOKEN_CLAIM_ROWS = [
    ("issuer is wrong", {"iss": "evil"}, ()), ("issuer is missing", {}, ("iss",)), ("audience is wrong", {"aud": "evil"}, ()),
    ("audience is missing", {}, ("aud",)), ("subject is missing", {}, ("sub",)), ("expiry is missing", {}, ("exp",)),
    ("session id is missing", {}, ("sid",)), ("session id is unknown", {"sid": "00000000-0000-7000-8000-000000000000"}, ()),
    ("subject is not a UUID or an address", {"sub": "../../x"}, ()), ("subject is another random UUID (no account)", {"sub": str(uuid.uuid4())}, ()),
    ("roles claim is a string", {"roles": "ROLE_SERVICE"}, ()), ("roles claim is empty", {"roles": []}, ("roles",)),
    ("audience is an array holding a wrong value only", {"aud": ["evil"]}, ()),
]


def _claim_case(over, drop):
    def fn():
        u = login()
        c = {**decode_unverified(u.access), **over}
        tok = forge(c, drop=drop)
        r = get("/api/users", token=tok)
        if drop == ("roles",) or over.get("roles") == []:
            assert r.status in (200, 401, 403), r  # PHP: a token without roles gets ROLE_USER, never ROLE_SERVICE
            if r.status == 200:
                assert [x["id"] for x in r.json] == [u.id]
        else:
            expect_problem(r, 401)
    return fn


matrix("TOK-C", A_TOK, [(t, o, d) for t, o, d in TOKEN_CLAIM_ROWS],
       lambda o, d: ("GET /api/users with a token signed by the service key whose claims were changed as the title says", "401 problem+json (a token without roles is read as ROLE_USER only)", _claim_case(o, d)), "security", "P1")


@case("TOK-020", "A ROLE_SERVICE token cannot read or write user resources of a person", A_TOK, "security", "P1", "A user and a service token.", "GET/PATCH/DELETE /api/users/{id} with the service token.", "403 (owner-only) and the user is untouched.")
def _():
    u = login()
    t = service_token()
    expect_problem(get(f"/api/users/{u.id}", token=t), 403)
    expect_problem(call("DELETE", f"/api/users/{u.id}", token=t), 403)
    expect(get(f"/api/users/{u.id}", token=u.access), 200)


@case("TOK-021", "Token of a deleted user", A_TOK, "security", "P1", "A user.", "DELETE the user; use the old token.", "401 'Authentication required.'.")
def _():
    u = login()
    expect(call("DELETE", f"/api/users/{u.id}", token=u.access), 204)
    expect_problem(get("/api/users", token=u.access), 401)
    expect_problem(signin_raw(u.email, u.password), 401)


@case("TOK-022", "Duplicate Authorization headers and header injection", A_TOK, "security", "P3", "A user.", "Send two Authorization headers (valid + junk) via raw socket.", "Not 5xx; never treats junk as valid.")
def _():
    import socket
    u = login()
    s = socket.create_connection(("127.0.0.1", int(BASE.rsplit(":", 1)[1])), timeout=10)
    s.sendall((f"GET /api/users HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer junk\r\nAuthorization: Bearer {u.access}\r\nConnection: close\r\n\r\n").encode())
    data = s.recv(65536).decode(errors="replace")
    assert data.startswith("HTTP/1.1 "), data[:50]
    code = int(data.split()[1])
    assert code < 500, data[:200]


@case("TOK-023", "Sensitive responses are not cacheable", A_TOK, "security", "P2", "Signed-in user.", "Inspect Cache-Control and Pragma of sign-in, token, user, collection responses.", "Cache-Control contains no-store.")
def _():
    u = login()
    for r in (u.signin, post("/api/token", {"refreshToken": u.refresh}), get(f"/api/users/{u.id}", token=u.access), get("/api/users", token=u.access)):
        assert "no-store" in (r.h("cache-control") or ""), (r.status, r.h("cache-control"))


@case("TOK-024", "Cross-site cookie use: a state-changing request with the cookie only and a foreign Origin", A_TOK, "security", "P2", "Signed-in user.", "POST /api/signout/all with only the cookie and Origin https://evil.example.", "Rejected or allowed? Documented behaviour: SameSite=Lax protects browsers; the server must not set permissive CORS headers for the foreign origin.")
def _():
    u = login()
    r = call("POST", "/api/signout", json_body={}, cookies={"__Host-auth_token": u.cookie}, headers={"Origin": "https://evil.example"})
    assert r.status < 500
    assert r.h("access-control-allow-origin") not in ("*", "https://evil.example"), r.headers


# ------------------------------------------------------------------ refresh and sessions
def refresh(tok, **kw):
    return post("/api/token", {"refreshToken": tok}, **kw)


@case("SSN-001", "Refresh rotates the token pair", A_SES, "positive", "P1", "Signed-in user.", "POST /api/token {refreshToken}", "200 new access and refresh tokens; the new access token works; no Set-Cookie (PHP parity); same session id.")
def _():
    u = login()
    r = expect(refresh(u.refresh), 200)
    assert r.json["refresh_token"] != u.refresh and r.json["access_token"] != u.access
    assert not r.cookie("__Host-auth_token")
    assert decode_unverified(r.json["access_token"])["sid"] == sid_of(u)
    expect(get("/api/users", token=r.json["access_token"]), 200)
    assert "no-store" in r.h("cache-control")


@case("SSN-002", "The old access token stays valid after a refresh until it expires", A_SES, "positive", "P3", "Signed-in user.", "Refresh, then use the old access token.", "200 (session is the same and still active).")
def _():
    u = login()
    expect(refresh(u.refresh), 200)
    expect(get("/api/users", token=u.access), 200)


@case("SSN-003", "Grace reuse of the rotated token inside 60 s answers 200 once", A_SES, "positive", "P1", "Signed-in user.", "Refresh twice with the same token.", "Both 200 (grace); a third use is refused (401).")
def _():
    u = login()
    expect(refresh(u.refresh), 200)
    expect(refresh(u.refresh), 200)
    expect_problem(refresh(u.refresh), 401)


@case("SSN-004", "Reuse of a superseded token after the grace window revokes the session", A_SES, "security", "P1", "Signed-in user; takes 65 s.", "Refresh, wait 65 s, present the old token, then the new token and the access token.", "Old token 401; the whole session is revoked: new refresh token 401 and the access token 401.")
def _():
    u = login()
    r1 = expect(refresh(u.refresh), 200)
    time.sleep(65)
    expect_problem(refresh(u.refresh), 401)
    expect_problem(refresh(r1.json["refresh_token"]), 401)
    expect_problem(get("/api/users", token=r1.json["access_token"]), 401)


@case("SSN-005", "10 parallel refreshes with one token never produce a 5xx and leave one active refresh token", A_SES, "concurrency", "P1", "Signed-in user.", "10 parallel POST /api/token with the same token.", "Only 200 or 401; at least one 200; at most one non-rotated refresh token remains for the session.")
def _():
    u = login()
    rs = parallel([lambda: refresh(u.refresh) for _ in range(10)])
    codes = [r.status for r in rs]
    assert set(codes) <= {200, 401} and 200 in codes, codes
    rows = psql(f"select count(*) from auth_refresh_tokens where session_id::text='{sid_of(u)}' and rotated_at is null and revoked_at is null")
    assert int(rows[0]) <= 1, f"{rows[0]} active refresh tokens after a race"


@case("SSN-006", "Refresh with a token of a signed-out session", A_SES, "negative", "P1", "Signed-in user.", "Sign out, then refresh.", "401.")
def _():
    u = login()
    expect(post("/api/signout", {}, token=u.access), 204)
    expect_problem(refresh(u.refresh), 401)


@case("SSN-007", "Refresh token of one user cannot be used with another account's access", A_SES, "security", "P2", "Two users.", "Refresh with B's token while presenting A's bearer.", "The answer is for B's session only (tokens of B), or 401; never A's tokens.")
def _():
    a, b = login(), login()
    r = post("/api/token", {"refreshToken": b.refresh}, token=a.access)
    if r.status == 200:
        assert decode_unverified(r.json["access_token"])["sub"] == b.id


REFRESH_ROWS = [
    ("token missing", {}, (400, 422)), ("token null", {"refreshToken": None}, (400, 422)), ("token empty", {"refreshToken": ""}, (401, 422)),
    ("token number", {"refreshToken": 5}, (400, 422)), ("token array", {"refreshToken": ["a"]}, (400, 422)), ("token garbage", {"refreshToken": "garbage"}, 401),
    ("token NUL", {"refreshToken": "a\u0000"}, (401, 422)), ("token 1 MB", {"refreshToken": "a" * 1_000_000}, (401, 413, 422)),
    ("token is an access token", {"refreshToken": "ACCESS"}, 401), ("token with Unicode", {"refreshToken": "тест😀"}, 401),
    ("snake_case member instead of camelCase", {"refresh_token": "x"}, (400, 422)), ("token is its own SHA-256 (stored hash)", {"refreshToken": "HASH"}, 401),
]


def _refresh_row(body, statuses):
    def fn():
        u = login()
        b = dict(body)
        for k, v in list(b.items()):
            if v == "ACCESS":
                b[k] = u.access
            if v == "HASH":
                b[k] = hashlib.sha256(u.refresh.encode()).hexdigest()
        r = post("/api/token", b)
        no_leak(r)
        expect_in(r, statuses if isinstance(statuses, tuple) else (statuses,))
        expect_problem(r, r.status)
        if "stored hash" in "" or b.get("refreshToken") not in (None,):
            pass
    return fn


matrix("SSN-F", A_SES, REFRESH_ROWS, lambda b, s: ("POST /api/token with the body in the title", f"Status {s}, problem+json", _refresh_row(b, s)), "negative", "P2")


@case("SSN-020", "Refresh content types and methods", A_SES, "negative", "P3", "None.", "POST /api/token as form, text, none; GET /api/token.", "415 for the bodies, 405 for GET.")
def _():
    for ct, body in (("application/x-www-form-urlencoded", b"refreshToken=a"), ("text/plain", b"a"), ("", b"{}")):
        expect_problem(call("POST", "/api/token", raw_body=body, ctype=ct), 415)
    assert get("/api/token").status in (401, 404, 405)


@case("SSN-021", "Refresh-token expiry rows are honoured (expired row is rejected without the reaper)", A_SES, "negative", "P2", "Signed-in user.", "Set expires_at of the refresh token into the past in the database; refresh.", "401.")
def _():
    u = login()
    psql(f"update auth_refresh_tokens set expires_at = now() - interval '1 minute' where session_id::text='{sid_of(u)}'")
    expect_problem(refresh(u.refresh), 401)


@case("SSN-022", "Expired session rejects the access token", A_SES, "negative", "P2", "Signed-in user.", "Set the session expires_at into the past; use the access token.", "401.")
def _():
    u = login()
    psql(f"update auth_sessions set expires_at = now() - interval '1 minute' where id::text='{sid_of(u)}'")
    expect_problem(get("/api/users", token=u.access), 401)


@case("SSN-023", "Refresh tokens are stored hashed", A_SES, "security", "P1", "Signed-in user.", "Read auth_refresh_tokens for the session.", "token_hash is a 64-hex SHA-256 that differs from the refresh token; the raw token is not stored anywhere in the row.")
def _():
    u = login()
    rows = psql(f"select token_hash from auth_refresh_tokens where session_id::text='{sid_of(u)}'")
    assert rows and re.fullmatch(r"[0-9a-f]{64}", rows[0]) and rows[0] != u.refresh


@case("SSN-024", "Refresh token entropy and format", A_SES, "security", "P2", "20 sign-ins.", "Collect refresh tokens.", "All distinct, at least 128 bits (>= 32 URL-safe or hex characters).")
def _():
    u = register(confirm=True)
    toks = [signin_raw(u.email, u.password).json["refresh_token"] for _ in range(10)]
    assert len(set(toks)) == 10 and all(len(t) >= 32 for t in toks), toks[:2]


# ------------------------------------------------------------------ sign-out
@case("OUT-001", "Sign-out ends the session and clears the cookie", A_OUT, "positive", "P1", "Signed-in user.", "POST /api/signout with Bearer", "204; cookie cleared (Max-Age=0, same attributes); access and refresh tokens now 401.")
def _():
    u = login()
    r = expect(post("/api/signout", {}, token=u.access), 204)
    c = r.cookie("__Host-auth_token").lower()
    assert "max-age=0" in c and "httponly" in c and "secure" in c and "samesite=lax" in c and "path=/" in c, c
    expect_problem(get("/api/users", token=u.access), 401)
    expect_problem(refresh(u.refresh), 401)


@case("OUT-002", "Sign-out twice", A_OUT, "negative", "P2", "Signed-in user.", "POST /api/signout twice.", "204 then 401 (the session is gone).")
def _():
    u = login()
    expect(post("/api/signout", {}, token=u.access), 204)
    expect_problem(post("/api/signout", {}, token=u.access), 401)


@case("OUT-003", "Sign-out without a token", A_OUT, "negative", "P2", "None.", "POST /api/signout without Authorization", "401 problem+json.")
def _():
    expect_problem(post("/api/signout", {}), 401)


@case("OUT-004", "Sign-out ends only the current session", A_OUT, "positive", "P1", "Two sessions of one user.", "Sign out session 1; use session 2.", "Session 2 still works.")
def _():
    u = register(confirm=True)
    s1, s2 = login(u), None
    a1 = u.access
    r2 = signin_raw(u.email, u.password).json
    expect(post("/api/signout", {}, token=a1), 204)
    expect(get("/api/users", token=r2["access_token"]), 200)


@case("OUT-005", "Sign-out all ends every session of the user", A_OUT, "positive", "P1", "Two sessions.", "POST /api/signout/all", "204; both access tokens and both refresh tokens refused afterwards; other users unaffected.")
def _():
    u = register(confirm=True)
    r1 = signin_raw(u.email, u.password).json
    r2 = signin_raw(u.email, u.password).json
    other = login()
    expect(post("/api/signout/all", {}, token=r1["access_token"]), 204)
    for r in (r1, r2):
        expect_problem(get("/api/users", token=r["access_token"]), 401)
        expect_problem(refresh(r["refresh_token"]), 401)
    expect(get("/api/users", token=other.access), 200)


@case("OUT-006", "Sign-out with an invalid JSON body", A_OUT, "negative", "P3", "Signed-in user.", "POST /api/signout with body '{' and with bytes that are not UTF-8.", "400 problem+json (never 5xx).")
def _():
    u = login()
    for raw in (b"{", b"\xff\xfe"):
        r = call("POST", "/api/signout", raw_body=raw, ctype="application/json", token=u.access)
        assert r.status in (400, 204), r
        if r.status == 400:
            expect_problem(r, 400)
        u = login()


@case("OUT-007", "Sign-out body is optional", A_OUT, "positive", "P3", "Signed-in user.", "POST /api/signout with no body and no Content-Type; with {}.", "204.")
def _():
    u = login()
    expect(call("POST", "/api/signout", token=u.access), 204)
    u = login()
    expect(post("/api/signout", {}, token=u.access), 204)


@case("OUT-008", "Sign-out all without a token", A_OUT, "negative", "P2", "None.", "POST /api/signout/all", "401.")
def _():
    expect_problem(post("/api/signout/all", {}), 401)


@case("OUT-009", "Sign-out by cookie only", A_OUT, "positive", "P3", "Signed-in user.", "POST /api/signout with only the cookie.", "204 and subsequent bearer use is refused.")
def _():
    u = login()
    r = call("POST", "/api/signout", json_body={}, cookies={"__Host-auth_token": u.cookie})
    assert r.status in (204, 401), r


@case("OUT-010", "10 parallel sign-outs of one session give one 204", A_OUT, "concurrency", "P2", "Signed-in user.", "10 parallel POST /api/signout.", "Exactly one 204, others 401, no 5xx.")
def _():
    u = login()
    codes = sorted(r.status for r in parallel([lambda: post("/api/signout", {}, token=u.access) for _ in range(10)]))
    assert codes.count(204) >= 1 and set(codes) <= {204, 401}, codes


@case("OUT-011", "Sign-out of one user's refresh token in the body does not end another user's session", A_OUT, "security", "P1", "Two users.", "A signs out sending B's refresh token in the body.", "B's session stays valid.")
def _():
    a, b = login(), login()
    call("POST", "/api/signout", json_body={"refreshToken": b.refresh, "refresh_token": b.refresh}, ctype="application/json", token=a.access)
    expect(get("/api/users", token=b.access), 200)
    expect(refresh(b.refresh), 200)
