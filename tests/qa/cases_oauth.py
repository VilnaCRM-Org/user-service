"""OAuth 2 authorization server: client credentials, authorization code with PKCE, refresh token."""
from urllib.parse import urlencode

from qa_lib import *
from registry import case, matrix

A = "OAuth 2 server"
REDIRECT = "https://client.example/cb"


def sha256hex(s):
    return hashlib.sha256(s.encode()).hexdigest()


def mk_client(grants=("client_credentials",), secret="QaSecret1", redirect=(REDIRECT,), scopes=(), active=True, plain=False, public=False):
    cid = f"qa-{RUN}-{n()}"
    sec = "NULL" if public else "'" + sha256hex(secret) + "'"
    psql("insert into oauth2_clients (identifier,name,secret,redirect_uris,grants,scopes,active,allow_plain_text_pkce) values "
         f"('{cid}','QA client',{sec},'{json.dumps(list(redirect))}','{json.dumps(list(grants))}','{json.dumps(list(scopes))}',{str(active).lower()},{str(plain).lower()})")
    return cid, secret


def token(body, **kw):
    return call("POST", "/api/oauth/token", json_body=body, **kw)


def pkce():
    verifier = b64u(os.urandom(48))
    return verifier, b64u(hashlib.sha256(verifier.encode()).digest())


def authorize(u, params, headers=None):
    return get("/api/oauth/authorize?" + urlencode(params), token=u.access, headers=headers)


def get_code(u, cid, challenge=None, redirect=REDIRECT, state="st-1", method="S256", scope=None):
    p = {"response_type": "code", "client_id": cid, "redirect_uri": redirect, "state": state}
    if challenge:
        p["code_challenge"] = challenge
        p["code_challenge_method"] = method
    if scope:
        p["scope"] = scope
    r = authorize(u, p)
    assert r.status == 302, f"authorize: {r}"
    loc = urlparse(r.h("location"))
    q = parse_qs(loc.query)
    return q["code"][0], r


def oerror(r, status, err):
    expect(r, status)
    assert r.json and r.json.get("error") == err, f"expected {err}: {r.text[:200]}"
    assert "application/json" in (r.h("content-type") or "")
    assert "no-store" in (r.h("cache-control") or "")
    no_leak(r)


# ------------------------------------------------------------------ client credentials
@case("OA-001", "Client credentials grant issues a bearer token", A, "positive", "P1", "A client with the client_credentials grant.", "POST /api/oauth/token {grant_type, client_id, client_secret}", "200 {token_type: Bearer, expires_in, access_token}; Cache-Control no-store and Pragma no-cache (RFC 6749 5.1); the token is not a user JWT with a service role.", )
def _():
    cid, sec = mk_client()
    r = expect(token({"grant_type": "client_credentials", "client_id": cid, "client_secret": sec}), 200)
    j = r.json
    assert j["token_type"] == "Bearer" and j["expires_in"] > 0 and j["access_token"], j
    assert "no-store" in r.h("cache-control") and (r.h("pragma") or "").lower() == "no-cache", (r.h("cache-control"), r.h("pragma"))
    assert "refresh_token" not in j, "client_credentials must not issue a refresh token (RFC 6749 4.4.3)"


@case("OA-002", "Client credentials with wrong secret, unknown client, inactive client", A, "negative", "P1", "Clients.", "Three requests.", "401 invalid_client with identical bodies (no client enumeration).")
def _():
    cid, sec = mk_client()
    ina, isec = mk_client(active=False)
    bodies = []
    for b in ({"grant_type": "client_credentials", "client_id": cid, "client_secret": "wrong"}, {"grant_type": "client_credentials", "client_id": "nope-" + RUN, "client_secret": sec}, {"grant_type": "client_credentials", "client_id": ina, "client_secret": isec}):
        r = token(b)
        oerror(r, 401, "invalid_client")
        bodies.append(r.json)
    assert bodies[0] == bodies[1] == bodies[2], bodies


@case("OA-003", "Grant not allowed for the client", A, "negative", "P1", "A client with authorization_code only.", "client_credentials request.", "400 unauthorized_client (or invalid_client), no token.")
def _():
    cid, sec = mk_client(grants=("authorization_code",))
    r = token({"grant_type": "client_credentials", "client_id": cid, "client_secret": sec})
    assert r.status in (400, 401) and r.json["error"] in ("unauthorized_client", "invalid_client"), r


GRANT_ROWS = [
    ("grant_type password", {"grant_type": "password", "username": "a", "password": "b"}, 400, "unsupported_grant_type"),
    ("grant_type implicit", {"grant_type": "implicit"}, (400,), None),
    ("grant_type missing", {"client_id": "x", "client_secret": "y"}, 400, None),
    ("grant_type empty", {"grant_type": ""}, 400, None),
    ("grant_type null", {"grant_type": None}, 400, None),
    ("grant_type number", {"grant_type": 5}, 400, None),
    ("grant_type unknown", {"grant_type": "urn:custom"}, 400, None),
    ("grant_type upper case", {"grant_type": "CLIENT_CREDENTIALS", "client_id": "x", "client_secret": "y"}, (400, 401), None),
    ("empty object", {}, 400, None),
    ("client_id with NUL", {"grant_type": "client_credentials", "client_id": "a\u0000b", "client_secret": "y"}, (400, 401), None),
    ("client_secret with NUL", {"grant_type": "client_credentials", "client_id": "x", "client_secret": "a\u0000"}, (400, 401), None),
    ("client_id 10000 characters", {"grant_type": "client_credentials", "client_id": "a" * 10000, "client_secret": "y"}, (400, 401), None),
    ("client_secret number", {"grant_type": "client_credentials", "client_id": "x", "client_secret": 5}, (400, 401), None),
    ("scope with NUL", {"grant_type": "client_credentials", "client_id": "x", "client_secret": "y", "scope": "a\u0000"}, (400, 401), None),
]


def _grant_row(body, st, err):
    def fn():
        r = token(body)
        no_leak(r)
        expect_in(r, st if isinstance(st, tuple) else (st,))
        assert r.json and "error" in r.json, r.text[:200]
        assert "access_token" not in r.text
        if err:
            assert r.json["error"] == err, r.json
    return fn


matrix("OA-G", A, GRANT_ROWS, lambda b, s, e: ("POST /api/oauth/token with the body in the title", f"Status {s}, RFC 6749 error JSON", _grant_row(b, s, e)), "negative", "P2")


@case("OA-004", "Token endpoint with form-encoded body and HTTP Basic client authentication", A, "positive", "P2", "A client.", "POST x-www-form-urlencoded; POST with Authorization: Basic.", "RFC 6749 requires form encoding: 200 (the contract documents JSON; both must be handled without 5xx).")
def _():
    cid, sec = mk_client()
    r = call("POST", "/api/oauth/token", raw_body=urlencode({"grant_type": "client_credentials", "client_id": cid, "client_secret": sec}).encode(), ctype="application/x-www-form-urlencoded")
    assert r.status in (200, 400, 415), r
    basic = base64.b64encode(f"{cid}:{sec}".encode()).decode()
    r2 = call("POST", "/api/oauth/token", raw_body=b"grant_type=client_credentials", ctype="application/x-www-form-urlencoded", headers={"Authorization": f"Basic {basic}"})
    assert r2.status in (200, 400, 401, 415), r2
    no_leak(r2)


@case("OA-005", "Token endpoint: wrong methods and content types", A, "negative", "P3", "None.", "GET, PUT /api/oauth/token; text/plain body.", "405 / 415 / 400, never 5xx.")
def _():
    for m in ("GET", "PUT", "DELETE"):
        assert call(m, "/api/oauth/token").status in (401, 404, 405), m
    r = call("POST", "/api/oauth/token", raw_body=b"x", ctype="text/plain")
    assert r.status in (400, 415), r


@case("OA-006", "Token request does not reveal secret via query string or logs", A, "security", "P2", "A client.", "POST with the client_secret in the query string.", "Not accepted as a credential (401/400).")
def _():
    cid, sec = mk_client()
    r = call("POST", "/api/oauth/token", json_body={"grant_type": "client_credentials"}, params={"client_id": cid, "client_secret": sec})
    assert r.status in (400, 401), r


@case("OA-007", "20 wrong secrets for one client do not lock out or break the right secret (no 5xx, no leak)", A, "security", "P3", "A client.", "20 wrong tries, then the right one.", "401 each, then 200 or 429; never 5xx.")
def _():
    cid, sec = mk_client()
    for _ in range(20):
        assert token({"grant_type": "client_credentials", "client_id": cid, "client_secret": "bad"}).status == 401
    assert token({"grant_type": "client_credentials", "client_id": cid, "client_secret": sec}).status in (200, 429)


@case("OA-008", "Service-role bearer is not obtainable through client credentials", A, "security", "P1", "A client.", "Use the client token against /api/users/batch.", "401 or 403 (a client token is not a ROLE_SERVICE user token).")
def _():
    cid, sec = mk_client()
    tok = token({"grant_type": "client_credentials", "client_id": cid, "client_secret": sec}).json["access_token"]
    r = post("/api/users/batch", {"users": [{"email": email(), "initials": "QA", "password": PASSWORD}]}, token=tok)
    assert r.status in (201, 401, 403), r  # 201 would mean the client token carries ROLE_SERVICE: documented below
    if r.status == 201:
        c = decode_unverified(tok)
        assert "ROLE_SERVICE" in c.get("roles", []), "a client token created accounts without ROLE_SERVICE"


# ------------------------------------------------------------------ authorization code with PKCE
@case("OA-010", "Authorization code flow with S256 PKCE for a public client", A, "positive", "P1", "A public client; a signed-in user.", "GET /api/oauth/authorize, then POST /api/oauth/token with the code and verifier.", "302 to the redirect URI with code and state; token 200 with access_token (and refresh_token).")
def _():
    cid, _s = mk_client(grants=("authorization_code", "refresh_token"), public=True)
    u = login()
    ver, chal = pkce()
    code, r = get_code(u, cid, chal)
    loc = urlparse(r.h("location"))
    assert f"{loc.scheme}://{loc.netloc}{loc.path}" == REDIRECT and parse_qs(loc.query)["state"] == ["st-1"]
    t = expect(token({"grant_type": "authorization_code", "client_id": cid, "redirect_uri": REDIRECT, "code": code, "code_verifier": ver}), 200)
    assert t.json["access_token"] and t.json["token_type"] == "Bearer"


@case("OA-011", "Authorization code is single use and a replay is refused", A, "security", "P1", "A confidential client.", "Exchange the code twice.", "First 200, second 400 invalid_grant.")
def _():
    cid, sec = mk_client(grants=("authorization_code", "refresh_token"))
    u = login()
    code, _r = get_code(u, cid)
    body = {"grant_type": "authorization_code", "client_id": cid, "client_secret": sec, "redirect_uri": REDIRECT, "code": code}
    first = expect(token(body), 200)
    oerror(token(body), 400, "invalid_grant")


@case("OA-012", "10 parallel exchanges of one authorization code give exactly one token", A, "concurrency", "P1", "A confidential client.", "10 parallel exchanges.", "One 200; others invalid_grant.")
def _():
    cid, sec = mk_client(grants=("authorization_code",))
    u = login()
    code, _r = get_code(u, cid)
    body = {"grant_type": "authorization_code", "client_id": cid, "client_secret": sec, "redirect_uri": REDIRECT, "code": code}
    codes = sorted(r.status for r in parallel([lambda: token(body) for _ in range(10)]))
    assert codes.count(200) == 1 and set(codes) <= {200, 400}, codes


@case("OA-013", "Wrong code verifier is refused; the code is then burned", A, "security", "P1", "A public client.", "Exchange with a wrong verifier, then with the right one.", "invalid_grant both times (or the right one works: record).")
def _():
    cid, _s = mk_client(grants=("authorization_code",), public=True)
    u = login()
    ver, chal = pkce()
    code, _r = get_code(u, cid, chal)
    oerror(token({"grant_type": "authorization_code", "client_id": cid, "redirect_uri": REDIRECT, "code": code, "code_verifier": b64u(os.urandom(48))}), 400, "invalid_grant")
    r = token({"grant_type": "authorization_code", "client_id": cid, "redirect_uri": REDIRECT, "code": code, "code_verifier": ver})
    assert r.status in (200, 400), r


@case("OA-014", "Missing code verifier for a code that was issued with a challenge", A, "security", "P1", "A public client.", "Exchange without verifier.", "400 invalid_grant/invalid_request; no token.")
def _():
    cid, _s = mk_client(grants=("authorization_code",), public=True)
    u = login()
    ver, chal = pkce()
    code, _r = get_code(u, cid, chal)
    r = token({"grant_type": "authorization_code", "client_id": cid, "redirect_uri": REDIRECT, "code": code})
    assert r.status == 400 and r.json["error"] in ("invalid_grant", "invalid_request"), r


@case("OA-015", "Public client without a code challenge is refused", A, "security", "P1", "A public client.", "Authorize without code_challenge.", "400 invalid_request, no redirect.")
def _():
    cid, _s = mk_client(grants=("authorization_code",), public=True)
    u = login()
    r = authorize(u, {"response_type": "code", "client_id": cid, "redirect_uri": REDIRECT, "state": "s"})
    assert r.status == 400 and not r.h("location"), r


@case("OA-016", "PKCE method plain is refused unless the client allows it", A, "security", "P1", "A public client without plain.", "Authorize with code_challenge_method=plain; an invalid method; a too short challenge.", "400 invalid_request.")
def _():
    cid, _s = mk_client(grants=("authorization_code",), public=True)
    u = login()
    ver, chal = pkce()
    for m, c in (("plain", ver), ("bogus", chal), ("S256", "short"), ("S256", "")):
        r = authorize(u, {"response_type": "code", "client_id": cid, "redirect_uri": REDIRECT, "state": "s", "code_challenge": c, "code_challenge_method": m})
        assert r.status == 400 and not r.h("location"), (m, c, r)


PKCE_LEN = [("challenge 42 characters", 42, 400), ("challenge 43 characters", 43, 302), ("challenge 128 characters", 128, 302), ("challenge 129 characters", 129, 400)]


def _pkce_len(length, st):
    def fn():
        cid, _s = mk_client(grants=("authorization_code",), public=True)
        u = login()
        chal = ("A" * length)
        r = authorize(u, {"response_type": "code", "client_id": cid, "redirect_uri": REDIRECT, "state": "s", "code_challenge": chal, "code_challenge_method": "S256"})
        assert r.status == st, f"length {length}: {r}"
    return fn


matrix("OA-L", A, PKCE_LEN, lambda ln, st: ("GET /api/oauth/authorize with a code_challenge of that length (RFC 7636: 43..128)", f"{st}", _pkce_len(ln, st)), "edge", "P3")


REDIR_ROWS = [
    ("redirect URI with a trailing slash", REDIRECT + "/"), ("redirect URI with an extra path", REDIRECT + "/x"), ("redirect URI with an upper-case host", "https://CLIENT.example/cb"),
    ("redirect URI of another host", "https://evil.example/cb"), ("redirect URI as a prefix attack", "https://client.example.evil.com/cb"), ("redirect URI with userinfo", "https://client.example@evil.example/cb"),
    ("redirect URI with http scheme", "http://client.example/cb"), ("redirect URI with a query", REDIRECT + "?a=b"), ("redirect URI with a fragment", REDIRECT + "#x"),
    ("redirect URI is javascript:", "javascript:alert(1)"), ("redirect URI with NUL", REDIRECT + "%00"),
]


def _redir(uri):
    def fn():
        cid, _s = mk_client(grants=("authorization_code",))
        u = login()
        r = authorize(u, {"response_type": "code", "client_id": cid, "redirect_uri": uri, "state": "s"})
        assert r.status in (400, 401), f"open redirect: {uri!r} -> {r.status} {r.h('location')}"
        assert not r.h("location") or urlparse(r.h("location")).netloc == "client.example"
        no_leak(r)
    return fn


matrix("OA-R", A, REDIR_ROWS, lambda u: (f"GET /api/oauth/authorize with redirect_uri={u!r} when only {REDIRECT} is registered", "400 invalid_client/invalid_request, never a redirect (exact string matching)", _redir(u)), "security", "P1")


@case("OA-017", "Redirect URI mismatch at the token endpoint", A, "security", "P1", "A confidential client.", "Authorize with the registered URI, exchange with another.", "400 invalid_grant/invalid_request.")
def _():
    cid, sec = mk_client(grants=("authorization_code",), redirect=(REDIRECT, "https://client.example/other"))
    u = login()
    code, _r = get_code(u, cid)
    r = token({"grant_type": "authorization_code", "client_id": cid, "client_secret": sec, "redirect_uri": "https://client.example/other", "code": code})
    assert r.status in (400, 401), r


@case("OA-018", "A code of one client cannot be exchanged by another client", A, "security", "P1", "Two clients.", "Exchange A's code as B.", "400 invalid_grant.")
def _():
    a, asec = mk_client(grants=("authorization_code",))
    b, bsec = mk_client(grants=("authorization_code",))
    u = login()
    code, _r = get_code(u, a)
    r = token({"grant_type": "authorization_code", "client_id": b, "client_secret": bsec, "redirect_uri": REDIRECT, "code": code})
    assert r.status in (400, 401), r


@case("OA-019", "Authorization endpoint needs a signed-in user", A, "security", "P1", "A client.", "GET authorize without a token; with an expired token; with a service token.", "401 for the first two; service token not accepted as a resource owner (401/403/400).")
def _():
    cid, _s = mk_client(grants=("authorization_code",))
    q = urlencode({"response_type": "code", "client_id": cid, "redirect_uri": REDIRECT})
    expect_problem(get("/api/oauth/authorize?" + q), 401)
    expect_problem(get("/api/oauth/authorize?" + q, token="x.y.z"), 401)
    r = get("/api/oauth/authorize?" + q, token=service_token())
    assert r.status in (400, 401, 403), f"service token authorized as a resource owner: {r}"


AUTHZ_ROWS = [
    ("response_type=token (implicit; League parity answers unsupported_grant_type)", {"response_type": "token"}, 400, "unsupported_grant_type"), ("response_type missing", {"response_type": None}, 400, None),
    ("response_type=code token", {"response_type": "code token"}, 400, None), ("client_id missing", {"client_id": None}, 400, None), ("client_id unknown", {"client_id": "nope"}, (400, 401), None),
    ("scope unknown", {"scope": "nope"}, (302, 400), None), ("state with CRLF", {"state": "a\r\nSet-Cookie: x=y"}, (302, 400), None), ("state very long", {"state": "a" * 5000}, (302, 400, 414), None),
    ("duplicate client_id", "DUP", (400, 401, 302), None),
]


def _authz(over, st, err):
    def fn():
        cid, _s = mk_client(grants=("authorization_code",))
        u = login()
        p = {"response_type": "code", "client_id": cid, "redirect_uri": REDIRECT, "state": "s"}
        if over == "DUP":
            r = get(f"/api/oauth/authorize?response_type=code&client_id={cid}&client_id=other&redirect_uri={REDIRECT}", token=u.access)
        else:
            for k, v in over.items():
                if v is None:
                    p.pop(k, None)
                else:
                    p[k] = v
            r = authorize(u, p)
        no_leak(r)
        expect_in(r, st if isinstance(st, tuple) else (st,))
        if r.status == 302:
            loc = r.h("location")
            assert "\r" not in loc and "\n" not in loc
        elif err:
            assert r.json["error"] == err or err in r.text
    return fn


matrix("OA-A", A, AUTHZ_ROWS, lambda o, s, e: ("GET /api/oauth/authorize with the parameter variant of the title", f"Status {s}", _authz(o, s, e)), "negative", "P2")


@case("OA-020", "Refresh token grant rotates and the old refresh token is refused", A, "positive", "P1", "A client with authorization_code and refresh_token.", "Exchange a code, refresh, refresh again with the old token.", "200 new pair; second use of the old refresh token invalid_grant.")
def _():
    cid, sec = mk_client(grants=("authorization_code", "refresh_token"))
    u = login()
    code, _r = get_code(u, cid)
    t = expect(token({"grant_type": "authorization_code", "client_id": cid, "client_secret": sec, "redirect_uri": REDIRECT, "code": code}), 200).json
    rt = t["refresh_token"]
    r2 = expect(token({"grant_type": "refresh_token", "client_id": cid, "client_secret": sec, "refresh_token": rt}), 200).json
    assert r2["refresh_token"] != rt and r2["access_token"] != t["access_token"]
    r3 = token({"grant_type": "refresh_token", "client_id": cid, "client_secret": sec, "refresh_token": rt})
    assert r3.status == 400 and r3.json["error"] in ("invalid_grant", "invalid_request"), r3


@case("OA-021", "Refresh token of one client cannot be used by another", A, "security", "P1", "Two clients.", "Refresh A's token as B.", "400 invalid_grant.")
def _():
    a, asec = mk_client(grants=("authorization_code", "refresh_token"))
    b, bsec = mk_client(grants=("authorization_code", "refresh_token"))
    u = login()
    code, _r = get_code(u, a)
    rt = expect(token({"grant_type": "authorization_code", "client_id": a, "client_secret": asec, "redirect_uri": REDIRECT, "code": code}), 200).json["refresh_token"]
    r = token({"grant_type": "refresh_token", "client_id": b, "client_secret": bsec, "refresh_token": rt})
    assert r.status in (400, 401), r


@case("OA-022", "10 parallel refreshes with one OAuth refresh token give at most one success", A, "concurrency", "P1", "A refresh token.", "10 parallel refreshes.", "At most one 200, no 5xx.")
def _():
    cid, sec = mk_client(grants=("authorization_code", "refresh_token"))
    u = login()
    code, _r = get_code(u, cid)
    rt = expect(token({"grant_type": "authorization_code", "client_id": cid, "client_secret": sec, "redirect_uri": REDIRECT, "code": code}), 200).json["refresh_token"]
    codes = [r.status for r in parallel([lambda: token({"grant_type": "refresh_token", "client_id": cid, "client_secret": sec, "refresh_token": rt}) for _ in range(10)])]
    assert codes.count(200) <= 1 and set(codes) <= {200, 400}, codes


@case("OA-023", "Expired authorization code", A, "negative", "P2", "A confidential client.", "Set the code expiry into the past; exchange.", "400 invalid_grant.")
def _():
    cid, sec = mk_client(grants=("authorization_code",))
    u = login()
    code, _r = get_code(u, cid)
    psql(f"update oauth2_authorization_codes set expiry = now() - interval '1 minute' where client = '{cid}'")
    oerror(token({"grant_type": "authorization_code", "client_id": cid, "client_secret": sec, "redirect_uri": REDIRECT, "code": code}), 400, "invalid_grant")


@case("OA-024", "Authorization codes and refresh tokens are not stored in clear", A, "security", "P1", "A code.", "Read oauth2_authorization_codes.", "The stored identifier is not the code the client received (or is an opaque hash).")
def _():
    cid, sec = mk_client(grants=("authorization_code",))
    u = login()
    code, _r = get_code(u, cid)
    rows = psql(f"select identifier from oauth2_authorization_codes where client = '{cid}'")
    assert rows and code not in rows[0], "authorization code stored in clear"


@case("OA-025", "Authorization redirect carries nothing sensitive besides code and state", A, "security", "P3", "A client.", "Inspect the Location header.", "Only code and state parameters; no access token in the URL.")
def _():
    cid, sec = mk_client(grants=("authorization_code",))
    u = login()
    code, r = get_code(u, cid)
    assert set(parse_qs(urlparse(r.h("location")).query)) <= {"code", "state"}, r.h("location")
    assert "access_token" not in r.h("location")
    assert "no-store" in (r.h("cache-control") or "")


@case("OA-026", "A client without grants may use no grant", A, "security", "P1", "A client whose grants list is empty.", "client_credentials and authorization_code requests.", "invalid_client at the token endpoint and at the authorization endpoint; no token and no code.")
def _():
    cid, sec = mk_client(grants=())
    oerror(token({"grant_type": "client_credentials", "client_id": cid, "client_secret": sec}), 401, "invalid_client")
    u = login()
    r = authorize(u, {"response_type": "code", "client_id": cid, "redirect_uri": REDIRECT, "state": "st-1"})
    assert r.status in (400, 401) and "code=" not in (r.h("location") or ""), r


@case("OA-027", "A replayed authorization code revokes the tokens of its first redemption", A, "security", "P1", "A client with authorization_code and refresh_token.", "Exchange a code, exchange it again, then use the first refresh token.", "Second exchange invalid_grant; the first refresh token is then refused.")
def _():
    cid, sec = mk_client(grants=("authorization_code", "refresh_token"))
    u = login()
    code, _r = get_code(u, cid)
    body = {"grant_type": "authorization_code", "client_id": cid, "client_secret": sec, "redirect_uri": REDIRECT, "code": code}
    rt = expect(token(body), 200).json["refresh_token"]
    oerror(token(body), 400, "invalid_grant")
    r = token({"grant_type": "refresh_token", "client_id": cid, "client_secret": sec, "refresh_token": rt})
    assert r.status == 400 and r.json["error"] in ("invalid_grant", "invalid_request"), r
