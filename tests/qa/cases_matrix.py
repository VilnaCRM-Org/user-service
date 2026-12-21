"""Authentication matrix over every protected operation of the contract, and the credential-less behaviour of the public ones."""
from qa_lib import *
from registry import case

A = "Authorization matrix"
UID = "01a2903c-d89f-768f-ab1c-8615eca6a66e"
MP = "application/merge-patch+json"

# (method, path, body, content type): the protected operations; {id} is any well-formed UUID (the gate answers before the lookup)
PROTECTED = [
    ("POST", "/api/2fa/confirm", {"twoFactorCode": "123456"}, "application/json"), ("POST", "/api/2fa/disable", {"twoFactorCode": "123456"}, "application/json"),
    ("POST", "/api/2fa/recovery-codes", {}, "application/json"), ("POST", "/api/2fa/setup", {}, "application/json"),
    ("GET", "/api/passkeys", None, None), ("DELETE", f"/api/passkeys/{UID}", None, None),
    ("POST", "/api/passkeys/register/complete", {"challengeId": "x", "credential": {"id": "x"}}, "application/json"), ("POST", "/api/passkeys/register/options", {}, "application/json"),
    ("POST", "/api/signout", {}, "application/json"), ("POST", "/api/signout/all", {}, "application/json"),
    ("POST", "/api/social-identities/github/link", None, "application/json"), ("GET", "/api/users", None, None),
    ("POST", "/api/users/batch", {"users": []}, "application/json"), ("GET", f"/api/users/{UID}", None, None), ("PUT", f"/api/users/{UID}", {"email": "a@b.co", "initials": "a", "newPassword": "Passw0rd1", "oldPassword": "x"}, "application/json"),
    ("PATCH", f"/api/users/{UID}", {"initials": "x"}, MP), ("DELETE", f"/api/users/{UID}", None, None), ("POST", f"/api/users/{UID}/avatar", None, None),
    ("DELETE", f"/api/users/{UID}/avatar", None, None), ("POST", f"/api/users/{UID}/resend-confirmation-email", None, None),
    ("GET", "/api/oauth/authorize?response_type=code&client_id=x&redirect_uri=https://x.example", None, None),
]
PUBLIC = [
    ("POST", "/api/users", lambda: {"email": email(), "initials": "QA", "password": PASSWORD}, "application/json", (201,)),
    ("POST", "/api/signin", lambda: {"email": email(), "password": "x"}, "application/json", (401,)),
    ("POST", "/api/signin/2fa", lambda: {"pendingSessionId": "x", "twoFactorCode": "123456"}, "application/json", (401,)),
    ("POST", "/api/token", lambda: {"refreshToken": "x"}, "application/json", (401,)),
    ("POST", "/api/reset-password", lambda: {"email": email()}, "application/json", (204,)),
    ("POST", "/api/reset-password/confirm", lambda: {"token": "x", "newPassword": "Passw0rd1"}, "application/json", (404,)),
    ("PATCH", "/api/users/confirm", lambda: {"token": "x"}, MP, (404,)),
    ("POST", "/api/passkeys/signin/options", lambda: {"email": email()}, "application/json", (200,)),
    ("POST", "/api/passkeys/signup/options", lambda: {"email": email(), "initials": "QA"}, "application/json", (200,)),
    ("GET", "/api/health", None, None, (204,)), ("GET", "/api/auth/social/github", None, None, (302,)),
]


def bad_tokens():
    now = int(time.time())
    return {
        "garbage": "not.a.jwt",
        "expired": forge({"exp": now - 120, "iat": now - 1000, "nbf": now - 1000}),
        "tampered": forge()[:-6] + "AAAAAA",
        "alg none": alg_none({}),
        "wrong issuer": forge({"iss": "evil"}),
    }


def _protected(method, path, body, ctype, state):
    def fn():
        toks = bad_tokens()
        tok = toks[state]
        r = call(method, path, json_body=body, ctype=ctype or "application/json", token=tok, contract=False)
        assert r.status == 401, f"{method} {path.split('?')[0]} with {state} token answered {r.status}: {r.text[:150]}"
        expect_problem(r, 401)
        assert (r.h("www-authenticate") or "").lower().startswith("bearer")
    return fn


for method, path, body, ctype in PROTECTED:
    short = path.split("?")[0].replace(UID, "{id}")
    for state in ("none", "garbage", "expired", "tampered", "alg none", "wrong issuer"):
        cid = f"AZM-{method[:3]}-{short.replace('/api/', '').replace('/', '_').replace('{id}', 'id').replace('-', '')}-{state.replace(' ', '')}"
        if state == "none":
            def mk(method=method, path=path, body=body, ctype=ctype):
                def fn():
                    r = call(method, path, json_body=body, ctype=ctype or "application/json", contract=False)
                    assert r.status == 401, f"{method} {path.split('?')[0]} without a token answered {r.status}: {r.text[:150]}"
                    expect_problem(r, 401)
                    assert (r.h("www-authenticate") or "").lower().startswith("bearer")
                return fn
            fn = mk()
        else:
            fn = _protected(method, path, body, ctype, state)
        case(cid, f"{method} {short} with {state if state != 'none' else 'no'} token is 401", A, "security", "P1", "None.",
             f"{method} {short} with {'no Authorization header' if state == 'none' else 'a ' + state + ' bearer token'}", "401 application/problem+json with WWW-Authenticate: Bearer; nothing is executed")(fn)

SVC_REFUSED = [p for p in PROTECTED if p[1] != "/api/users/batch" and not p[1].startswith("/api/oauth/authorize")]


def _svc(method, path, body, ctype):
    def fn():
        r = call(method, path, json_body=body, ctype=ctype or "application/json", token=service_token(), contract=False)
        assert r.status in (400, 401, 403, 404, 405, 415, 422), f"{method} {path} with a service token answered {r.status}: {r.text[:150]}"
        assert r.status < 500
    return fn


for method, path, body, ctype in SVC_REFUSED:
    short = path.split("?")[0].replace(UID, "{id}")
    cid = f"AZM-{method[:3]}-{short.replace('/api/', '').replace('/', '_').replace('{id}', 'id').replace('-', '')}-service"
    case(cid, f"{method} {short} with a service token never succeeds on a person's resources", A, "security", "P1", "A ROLE_SERVICE token.", f"{method} {short} with the service token", "4xx (the service role only opens the batch operation); never 2xx or 5xx")(_svc(method, path, body, ctype))


def _public(method, path, body, ctype, ok, token):
    def fn():
        b = body() if body else None
        r = call(method, path, json_body=b, ctype=ctype or "application/json", token=token, contract=False)
        assert r.status < 500, r
        assert r.status in ok + (401,), f"{method} {path} with a bad token answered {r.status}: {r.text[:150]}"
    return fn


for method, path, body, ctype, ok in PUBLIC:
    for label, token in (("garbage", "not.a.jwt"), ("expired", None)):
        t = token if token else None
        cid = f"AZM-PUB-{method[:3]}-{path.replace('/api/', '').replace('/', '_').replace('-', '')}-{label}"
        if label == "expired":
            def mk(method=method, path=path, body=body, ctype=ctype, ok=ok):
                def fn():
                    now = int(time.time())
                    tok = forge({"exp": now - 120, "iat": now - 1000, "nbf": now - 1000})
                    b = body() if body else None
                    r = call(method, path, json_body=b, ctype=ctype or "application/json", token=tok, contract=False)
                    assert r.status < 500 and r.status in ok + (401,), f"{method} {path} with an expired token answered {r.status}: {r.text[:150]}"
                return fn
            fn = mk()
        else:
            fn = _public(method, path, body, ctype, ok, t)
        case(cid, f"{method} {path} is not broken by a {label} bearer token on a public operation", A, "negative", "P3", "None.",
             f"{method} {path} with Authorization: Bearer <{label}>", f"The public answer {ok} or 401, never 5xx")(fn)
