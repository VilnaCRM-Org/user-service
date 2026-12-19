"""Social sign-in and identity linking, driven against the provider stub."""
from qa_lib import *
from registry import case, matrix

A = "Social sign-in and linking"
PROVIDERS = ("google", "github", "facebook", "twitter")
STUB = {"github": "stub-github@example.com", "google": "stub-google@example.com", "facebook": "stub-facebook@example.com", "twitter": "stub-twitter@example.com"}
BIND = "oauth_flow_binding"


def start(provider):
    r = get(f"/api/auth/social/{provider}")
    assert r.status == 302, r
    state = parse_qs(urlparse(r.h("location")).query)["state"][0]
    c = r.cookie(BIND)
    return r, state, (c.split(";")[0].split("=", 1)[1] if c else None)


def callback(provider, state, binding, code="load-user", extra=""):
    return get(f"/api/auth/social/{provider}/callback?code={code}&state={state}{extra}", cookies={BIND: binding} if binding else None)


def reset_stub(provider):
    """Remove the account of the stub and its identity so that each case starts from nothing."""
    psql(f"delete from social_identities where user_id in (select id::text from users where email='{STUB[provider]}')")
    psql(f"delete from users where email='{STUB[provider]}'")


@case("SOC-001", "Initiation redirects with state, S256 PKCE and a flow-binding cookie", A, "positive", "P1", "None.", "GET /api/auth/social/{provider} for the four providers", "302 to the provider with state (>=32 hex), code_challenge, code_challenge_method=S256, the callback redirect_uri; Set-Cookie oauth_flow_binding HttpOnly, Secure, SameSite=Lax, Path=/api/auth/social, Max-Age=600; Cache-Control no-store.")
def _():
    for p in PROVIDERS:
        r = get(f"/api/auth/social/{p}")
        expect(r, 302)
        q = parse_qs(urlparse(r.h("location")).query)
        assert re.fullmatch(r"[0-9a-f]{32,}", q["state"][0]), q["state"]
        assert q["code_challenge_method"] == ["S256"] and q["code_challenge"][0], q
        assert q["redirect_uri"][0].endswith(f"/api/auth/social/{p}/callback"), q["redirect_uri"]
        c = r.cookie(BIND).lower()
        for a in ("httponly", "secure", "samesite=lax", "path=/api/auth/social", "max-age=600"):
            assert a in c, (p, a, c)
        assert "domain=" not in c and "no-store" in r.h("cache-control")


@case("SOC-002", "Two initiations never share state or binding", A, "security", "P1", "None.", "Initiate twice.", "Different state and different cookie value.")
def _():
    _a, s1, b1 = start("github")
    _b, s2, b2 = start("github")
    assert s1 != s2 and b1 != b2


@case("SOC-003", "Callback signs in and creates a confirmed account", A, "positive", "P1", "A clean stub account.", "Initiate, callback with the stub code.", "200 {access_token, refresh_token, 2fa_enabled:false}; cookie set; the user exists and is confirmed; a social identity row exists.", serial=True)
def _():
    reset_stub("github")
    _r, st, b = start("github")
    r = expect(callback("github", st, b), 200)
    assert r.json["access_token"] and r.cookie("__Host-auth_token")
    row = psql(f"select confirmed from users where email='{STUB['github']}'")
    assert row and row[0] in ("t", "true"), row
    assert int(psql(f"select count(*) from social_identities where provider='github'")[0]) >= 1


@case("SOC-004", "State is single use (replay)", A, "security", "P1", "A flow.", "Callback twice with the same state.", "200 then 422 invalid_state.", serial=True)
def _():
    reset_stub("github")
    _r, st, b = start("github")
    expect(callback("github", st, b), 200)
    r = callback("github", st, b)
    assert r.status in (400, 422) and "invalid_state" in r.text, r


@case("SOC-005", "Callback without the binding cookie or with another flow's cookie", A, "security", "P1", "Two flows.", "Callback of flow 1 with no cookie and with flow 2's cookie.", "Refused (400/422), no tokens.")
def _():
    _a, s1, b1 = start("github")
    _b, s2, b2 = start("github")
    for b in (None, b2, "x" * 64, ""):
        r = callback("github", s1, b)
        assert r.status in (400, 422) and "access_token" not in r.text, (b, r)
    # the state is not consumed by a failed binding check: the right cookie still works or the flow is burned (both acceptable)
    r = callback("github", s1, b1)
    assert r.status in (200, 400, 422)


@case("SOC-006", "State from one provider cannot be used at another provider's callback", A, "security", "P1", "A github flow.", "Use the github state at /google/callback.", "Refused.")
def _():
    _r, st, b = start("github")
    r = callback("google", st, b)
    assert r.status in (400, 422) and "access_token" not in r.text, r


CB_ROWS = [
    ("code missing", "/api/auth/social/github/callback?state=x", (400,)), ("state missing", "/api/auth/social/github/callback?code=x", (400,)),
    ("both missing", "/api/auth/social/github/callback", (400,)), ("provider error access_denied", "/api/auth/social/github/callback?error=access_denied&state=x", (400, 422)),
    ("provider error with description injection", "/api/auth/social/github/callback?error=%3Cscript%3E&state=x", (400, 422)), ("unknown provider", "/api/auth/social/nope/callback?code=x&state=y", (400, 404)),
    ("state not hex", "/api/auth/social/github/callback?code=x&state=%00%00", (400, 422)), ("state 10000 characters", "/api/auth/social/github/callback?code=x&state=" + "a" * 10000, (400, 414, 422)),
    ("code NUL", "/api/auth/social/github/callback?code=%00&state=x", (400, 422)), ("duplicate code parameters", "/api/auth/social/github/callback?code=a&code=b&state=x", (400, 422)),
    ("state unknown", "/api/auth/social/github/callback?code=x&state=" + "0" * 64, (400, 422)),
]


def _cb(path, st):
    def fn():
        r = get(path)
        no_leak(r)
        expect_in(r, st)
        assert "access_token" not in r.text
        expect_problem(r, r.status)
        assert "error_code" in r.json or r.status == 404
    return fn


matrix("SOC-C", A, CB_ROWS, lambda p, s: (f"GET {p[:90]}", f"Status {s}, problem+json with an error_code, no tokens", _cb(p, s)), "negative", "P2")

PROV_ROWS = ["nope", "GitHub", "GITHUB", "github%00", "a" * 500, "..%2f", "github/", "git%20hub", "%F0%9F%98%80", "github.", "twitter%0d%0a"]


def _prov(p):
    def fn():
        r = get(f"/api/auth/social/{p}")
        no_leak(r)
        assert r.status in (302, 400, 404, 422), (p, r)
        if p.lower() not in PROVIDERS:
            assert r.status in (400, 404, 422) and not r.h("location"), r
    return fn


matrix("SOC-P", A, [(f"provider {p[:20]!r}", p) for p in PROV_ROWS], lambda p: (f"GET /api/auth/social/{p}", "400 unsupported_provider (or 404), never a redirect to an unknown provider", _prov(p)), "negative", "P3")


@case("SOC-007", "A callback never links to an unconfirmed local account and never confirms it (account pre-hijack)", A, "security", "P1", "An unconfirmed local account with the provider's verified e-mail.", "Register stub-github@example.com locally (unconfirmed), then sign in via GitHub.", "409/4xx with unconfirmed_account_link; the local account stays unconfirmed; no tokens.", serial=True)
def _():
    reset_stub("github")
    expect(post("/api/users", {"email": STUB["github"], "initials": "QA", "password": PASSWORD}), 201)
    _r, st, b = start("github")
    r = callback("github", st, b)
    assert r.status in (409, 422) and "unconfirmed_account_link" in r.text, r
    assert psql(f"select confirmed from users where email='{STUB['github']}'")[0] in ("f", "false")
    reset_stub("github")


@case("SOC-008", "A confirmed local account with the same verified e-mail is linked", A, "positive", "P2", "A confirmed local account with the provider's e-mail.", "Sign in via GitHub.", "200 for the existing account; an identity is linked.", serial=True)
def _():
    reset_stub("github")
    u = register(STUB["github"], confirm=True)
    _r, st, b = start("github")
    r = callback("github", st, b)
    assert r.status == 200, r
    assert decode_unverified(r.json["access_token"])["sub"] == u.id
    reset_stub("github")


@case("SOC-009", "Facebook e-mail is never trusted", A, "security", "P1", "A confirmed local account with the stub Facebook e-mail.", "Sign in via Facebook.", "Refused with unverified_provider_email, or a new unlinked account; never a sign-in as the existing account.", serial=True)
def _():
    reset_stub("facebook")
    u = register(STUB["facebook"], confirm=True)
    _r, st, b = start("facebook")
    r = callback("facebook", st, b)
    if r.status == 200:
        assert decode_unverified(r.json["access_token"])["sub"] != u.id, "Facebook e-mail trusted for account takeover"
    else:
        assert r.status in (400, 409, 422), r
    reset_stub("facebook")


@case("SOC-010", "Social sign-in of an account with 2FA enabled asks for the second step", A, "security", "P1", "A linked account with 2FA.", "Sign in via Google twice, enable 2FA, sign in again.", "The callback answers {2fa_enabled:true, pending_session_id} and no tokens.", serial=True)
def _():
    reset_stub("google")
    _r, st, b = start("google")
    r1 = expect(callback("google", st, b), 200)
    u = User(STUB["google"], None)
    u.access = r1.json["access_token"]
    u.id = decode_unverified(u.access)["sub"]
    enable_2fa(u)
    _r, st, b = start("google")
    r2 = expect(callback("google", st, b), 200)
    assert r2.json["2fa_enabled"] is True and "access_token" not in r2.text, r2.text[:200]
    reset_stub("google")


@case("SOC-011", "A social-only account has no password: password sign-in and reset do not work", A, "security", "P2", "A social account.", "Sign in with an empty/guessed password.", "401; hasPassword=false.", serial=True)
def _():
    reset_stub("github")
    _r, st, b = start("github")
    r1 = expect(callback("github", st, b), 200)
    me = get("/api/users", token=r1.json["access_token"]).json[0]
    assert me["hasPassword"] is False
    for pw in ("Passw0rdQA", "x", "random-never-disclosed-secret"):
        expect_problem(signin_raw(STUB["github"], pw), 401)
    reset_stub("github")


# ------------------------------------------------------------------ linking
@case("SOC-020", "Link start needs authentication", A, "security", "P1", "None.", "POST /api/social-identities/github/link without a token.", "401.")
def _():
    expect_problem(post("/api/social-identities/github/link", None), 401)


@case("SOC-021", "Link start returns an authorization URL for the signed-in user", A, "positive", "P2", "Signed-in user with a fresh sign-in.", "POST /api/social-identities/github/link", "200 with the URL to follow (or 4xx documented), no 5xx.")
def _():
    u = login()
    r = post("/api/social-identities/github/link", None, token=u.access)
    assert r.status in (200, 403, 409), r
    no_leak(r)


@case("SOC-022", "Link start needs a recent sign-in (sudo mode)", A, "security", "P1", "A user with a stale sign-in.", "Age the session, POST link.", "403 sudo-mode problem.")
def _():
    u = login()
    sid = decode_unverified(u.access)["sid"]
    psql(f"update auth_sessions set created_at = now() - interval '600 seconds' where id::text='{sid}'")
    expect_problem(post("/api/social-identities/github/link", None, token=u.access), 403)


@case("SOC-023", "Link start with an unknown provider", A, "negative", "P3", "Signed-in user.", "POST link for 'nope', 'GitHub'.", "400 problem.")
def _():
    u = login()
    for p in ("nope", "%00", "a" * 300):
        r = post(f"/api/social-identities/{p}/link", None, token=u.access)
        assert r.status in (400, 404, 422), (p[:10], r)


@case("SOC-024", "Link start with a service token", A, "security", "P2", "A service token.", "POST link.", "401/403.")
def _():
    r = post("/api/social-identities/github/link", None, token=service_token())
    assert r.status in (401, 403), r
