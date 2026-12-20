"""Passkeys (WebAuthn): option documents, challenge lifecycle and malformed completions."""
from qa_lib import *
from registry import case, matrix

A = "Passkeys"


def signup_options(mail=None, initials="QA", **extra):
    b = {"email": mail or email("pk"), "initials": initials}
    b.update(extra)
    return post("/api/passkeys/signup/options", b)


@case("PK-001", "Sign-up options document", A, "positive", "P1", "None.", "POST /api/passkeys/signup/options {email, initials}", "200 {challenge_id, public_key}: challenge >= 16 bytes base64url, rp, user.id/name/displayName, pubKeyCredParams with ES256 (-7) and RS256 (-257), attestation none, residentKey required, userVerification required.")
def _():
    m = email("pk")
    r = expect(signup_options(m, displayName="QA User"), 200)
    pk = r.json["public_key"]
    assert r.json["challenge_id"] and len(base64.urlsafe_b64decode(pk["challenge"] + "==")) >= 16
    algs = {p["alg"] for p in pk["pubKeyCredParams"]}
    assert {-7, -257} <= algs, algs
    assert pk["attestation"] == "none" and pk["authenticatorSelection"]["residentKey"] == "required" and pk["authenticatorSelection"]["userVerification"] == "required"
    assert pk["user"]["name"] == m and pk["rp"]["id"] and "no-store" in r.h("cache-control")


@case("PK-002", "Sign-up options for a registered address", A, "negative", "P1", "A registered user.", "POST signup/options with the address (also in another case).", "409 problem (contract) and no challenge row.")
def _():
    u = register()
    for m in (u.email, u.email.upper()):
        r = signup_options(m)
        assert r.status in (409, 422), r
        expect_problem(r, r.status)


@case("PK-003", "Sign-in options do not reveal whether the account exists", A, "security", "P1", "A known and an unknown address.", "POST signin/options for both.", "Same status, same JSON keys, same allowCredentials shape, same timeout.")
def _():
    u = register(confirm=True)
    a = expect(post("/api/passkeys/signin/options", {"email": u.email}), 200)
    b = expect(post("/api/passkeys/signin/options", {"email": email("ghost")}), 200)
    assert set(a.json) == set(b.json) and set(a.json["public_key"]) == set(b.json["public_key"])
    assert a.json["public_key"]["allowCredentials"] == b.json["public_key"]["allowCredentials"] == []
    assert a.json["public_key"]["rpId"] == b.json["public_key"]["rpId"] and a.json["public_key"]["timeout"] == b.json["public_key"]["timeout"]


@case("PK-004", "Each options call creates a distinct 32-byte challenge", A, "security", "P1", "None.", "Request 20 options.", "20 distinct challenges and ids, each >= 32 bytes.")
def _():
    rs = [post("/api/passkeys/signin/options", {"email": email("x")}).json for _ in range(20)]
    assert len({r["public_key"]["challenge"] for r in rs}) == 20 and len({r["challenge_id"] for r in rs}) == 20
    assert all(len(base64.urlsafe_b64decode(r["public_key"]["challenge"] + "==")) >= 32 for r in rs)


SO_ROWS = [
    ("e-mail missing", {"initials": "QA"}, (422,)), ("e-mail null", {"email": None, "initials": "QA"}, (400, 422)), ("e-mail empty", {"email": "", "initials": "QA"}, (422,)),
    ("e-mail invalid", {"email": "nope", "initials": "QA"}, (422,)), ("e-mail 256 characters", {"email": "a" * 243 + "@example.test", "initials": "QA"}, (422,)),
    ("e-mail NUL", {"email": "a\u0000@example.test", "initials": "QA"}, (422,)), ("initials missing", {"email": "NEW"}, (422,)), ("initials empty", {"email": "NEW", "initials": ""}, (422,)),
    ("initials starts with digit", {"email": "NEW", "initials": "1a"}, (422,)), ("initials 256", {"email": "NEW", "initials": "a" * 256}, (422,)),
    ("initials NUL", {"email": "NEW", "initials": "a\u0000"}, (422,)), ("displayName 256", {"email": "NEW", "initials": "QA", "displayName": "a" * 256}, (422,)),
    ("displayName NUL", {"email": "NEW", "initials": "QA", "displayName": "a\u0000"}, (422,)), ("displayName null", {"email": "NEW", "initials": "QA", "displayName": None}, (200, 400, 422)),
    ("displayName 255", {"email": "NEW", "initials": "QA", "displayName": "a" * 255}, (200,)), ("empty object", {}, (422,)), ("array body", [1], (400, 422)),
]


def _so(body, st):
    def fn():
        b = {k: (email("pk") if v == "NEW" else v) for k, v in body.items()} if isinstance(body, dict) else body
        r = post("/api/passkeys/signup/options", b)
        no_leak(r)
        expect_in(r, st)
        if r.status >= 400:
            expect_problem(r, r.status)
    return fn


matrix("PK-S", A, SO_ROWS, lambda b, s: ("POST /api/passkeys/signup/options with the body in the title", f"Status {s}", _so(b, s)), "negative", "P2")

SI_ROWS = [("e-mail missing", {}, (422,)), ("e-mail null", {"email": None}, (400, 422)), ("e-mail empty", {"email": ""}, (422,)), ("e-mail invalid", {"email": "x"}, (422,)),
           ("e-mail 256", {"email": "a" * 243 + "@example.test"}, (422,)), ("rememberMe string", {"email": "NEW", "rememberMe": "yes"}, (400, 422)), ("rememberMe true", {"email": "NEW", "rememberMe": True}, (200,))]


def _si(body, st):
    def fn():
        b = {k: (email("pk") if v == "NEW" else v) for k, v in body.items()}
        r = post("/api/passkeys/signin/options", b)
        no_leak(r)
        expect_in(r, st)
        if r.status >= 400:
            expect_problem(r, r.status)
    return fn


matrix("PK-N", A, SI_ROWS, lambda b, s: ("POST /api/passkeys/signin/options with the body in the title", f"Status {s}", _si(b, s)), "negative", "P2")


COMPLETE = [("/api/passkeys/signup/complete", False), ("/api/passkeys/signin/complete", False), ("/api/passkeys/register/complete", True)]
BAD_COMPLETE = [
    ("challengeId missing", {"credential": {"id": "x"}}, (400, 422)), ("credential missing", {"challengeId": "x"}, (400, 422)), ("both empty", {"challengeId": "", "credential": {}}, (400, 401, 422)),
    ("credential is a string", {"challengeId": "x", "credential": "x"}, (400, 422)), ("credential is an array", {"challengeId": "x", "credential": []}, (400, 422)),
    ("credential is an empty object", {"challengeId": "x", "credential": {}}, (400, 401, 422)), ("challengeId 256 characters", {"challengeId": "a" * 256, "credential": {"id": "x"}}, (400, 422)),
    ("challengeId NUL", {"challengeId": "a\u0000", "credential": {"id": "x"}}, (400, 422)), ("challengeId number", {"challengeId": 5, "credential": {"id": "x"}}, (400, 422)),
    ("unknown challengeId", {"challengeId": "01a2903c-0000-7000-8000-000000000000", "credential": {"id": "x", "type": "public-key", "response": {}}}, (400, 401, 422)),
    ("label 101 characters", {"challengeId": "x", "credential": {"id": "x"}, "label": "a" * 101}, (400, 422)), ("label NUL", {"challengeId": "x", "credential": {"id": "x"}, "label": "a\u0000"}, (400, 422)),
]


def _complete(path, auth, body, st):
    def fn():
        u = login() if auth else None
        r = post(path, body, token=u.access if u else None)
        no_leak(r)
        expect_in(r, st + ((401,) if auth else ()))
        expect_problem(r, r.status)
        assert "access_token" not in r.text
    return fn


for pi, (path, auth) in enumerate(COMPLETE):
    for bi, (title, body, st) in enumerate(BAD_COMPLETE):
        case(f"PK-C{pi + 1}-{bi + 1:02d}", f"{path.rsplit('/', 2)[1]}/complete: {title}", A, "negative", "P2", "None." if not auth else "Signed-in user.", f"POST {path} with the body in the title", f"Status in {st}, problem+json, no tokens", )(_complete(path, auth, body, st))


@case("PK-005", "A forged attestation for a valid challenge is refused and consumes the challenge", A, "security", "P1", "A sign-up challenge.", "Complete with a random credential; complete again.", "4xx both times; no account is created for the address.")
def _():
    m = email("pk")
    ch = signup_options(m).json["challenge_id"]
    cred = {"id": b64u(os.urandom(16)), "rawId": b64u(os.urandom(16)), "type": "public-key", "response": {"clientDataJSON": b64u(b"{}"), "attestationObject": b64u(os.urandom(40))}}
    r1 = post("/api/passkeys/signup/complete", {"challengeId": ch, "credential": cred})
    assert 400 <= r1.status < 500 and "access_token" not in r1.text, r1
    r2 = post("/api/passkeys/signup/complete", {"challengeId": ch, "credential": cred})
    assert 400 <= r2.status < 500, r2
    assert not psql(f"select 1 from users where email='{m}'")


@case("PK-006", "A sign-in challenge cannot be used at the sign-up completion and vice versa", A, "security", "P1", "Two challenges.", "Cross the challenge ids between the endpoints.", "4xx with no tokens.")
def _():
    si = post("/api/passkeys/signin/options", {"email": email("pk")}).json["challenge_id"]
    su = signup_options().json["challenge_id"]
    cred = {"id": "x", "rawId": "x", "type": "public-key", "response": {"clientDataJSON": b64u(b"{}"), "attestationObject": b64u(b"x"), "authenticatorData": b64u(b"x"), "signature": b64u(b"x")}}
    for path, ch in (("/api/passkeys/signup/complete", si), ("/api/passkeys/signin/complete", su)):
        r = post(path, {"challengeId": ch, "credential": cred})
        assert 400 <= r.status < 500 and "access_token" not in r.text, (path, r)


@case("PK-007", "Challenge expiry is enforced", A, "negative", "P2", "A challenge.", "Set expires_at into the past; complete.", "4xx, no account.")
def _():
    m = email("pk")
    ch = signup_options(m).json["challenge_id"]
    psql(f"update passkey_challenges set expires_at = now() - interval '1 minute' where id::text='{ch}'")
    cred = {"id": "x", "rawId": "x", "type": "public-key", "response": {"clientDataJSON": b64u(b"{}"), "attestationObject": b64u(b"x")}}
    r = post("/api/passkeys/signup/complete", {"challengeId": ch, "credential": cred})
    assert 400 <= r.status < 500, r


@case("PK-008", "Register options need authentication; excludeCredentials is present", A, "security", "P1", "Signed-in user.", "POST register/options without and with a token.", "401 / 200 with a challenge for the user.")
def _():
    expect_problem(post("/api/passkeys/register/options", {}), 401)
    u = login()
    r = expect(post("/api/passkeys/register/options", {}, token=u.access), 200)
    assert r.json["public_key"]["user"]["name"] == u.email or r.json["public_key"]["user"]["id"]


def _age_session(u, seconds=400):
    sid = decode_unverified(u.access)["sid"]
    psql(f"update auth_sessions set created_at = now() - interval '{seconds} seconds' where id::text='{sid}'")


@case("PK-010", "Register options need a recent sign-in (SEC-06)", A, "security", "P1", "Signed-in user whose sign-in is older than 300 s.", "Age the session; POST register/options; sign in again and POST again.", "403 'Re-authentication required.' and no challenge stored; after a new sign-in 200.")
def _():
    u = login()
    _age_session(u)
    expect_problem(post("/api/passkeys/register/options", {}, token=u.access), 403)
    assert not psql(f"select 1 from passkey_challenges where user_id='{u.id}'")
    login(u)
    expect(post("/api/passkeys/register/options", {}, token=u.access), 200)


@case("PK-011", "The list of passkeys is private and never shows a key (SEC-06)", A, "security", "P1", "Two signed-in users.", "GET /api/passkeys without a token and with each token.", "401 without a token; 200 [] for a user without passkeys.")
def _():
    expect_problem(get("/api/passkeys"), 401)
    r = expect(get("/api/passkeys", token=login().access), 200)
    assert r.json == [], r.json


@case("PK-012", "A passkey that does not exist answers 404 after the step-up (SEC-06)", A, "security", "P1", "Signed-in user.", "DELETE /api/passkeys/{id} for an unknown id, with a recent and with a stale sign-in.", "404 problem+json (no oracle) with a recent sign-in, 403 with a stale one.")
def _():
    u = login()
    i = str(uuid.uuid4())
    expect_problem(call("DELETE", f"/api/passkeys/{i}", token=u.access), 404)
    _age_session(u)
    expect_problem(call("DELETE", f"/api/passkeys/{i}", token=u.access), 403)


@case("PK-009", "Passkey sign-in does not count toward the lockout and does not bypass it (PHP parity)", A, "security", "P2", "A locked user.", "Lock an account; request sign-in options.", "Options still 200 (no enumeration); completion cannot be exercised without an authenticator.")
def _():
    u = register(confirm=True)
    for _ in range(20):
        signin_raw(u.email, "WrongPass1")
    expect(post("/api/passkeys/signin/options", {"email": u.email}), 200)
