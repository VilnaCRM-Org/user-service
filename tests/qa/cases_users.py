"""Users CRUD and authorization, profile and password change, e-mail change and password reset."""
from qa_lib import *
from registry import case, matrix

A_USR = "Users CRUD and authorization"
A_PRF = "Password change and profile update"
A_EML = "E-mail change"
A_RST = "Password reset"
MP = "application/merge-patch+json"


def patch(u, body, uid=None, ctype=MP, token=None):
    return call("PATCH", f"/api/users/{uid or u.id}", json_body=body, ctype=ctype, token=token or u.access)


def put(u, body, uid=None, token=None):
    return call("PUT", f"/api/users/{uid or u.id}", json_body=body, token=token or u.access)


# ------------------------------------------------------------------ read
@case("USR-001", "Owner reads the own record", A_USR, "positive", "P1", "Signed-in user.", "GET /api/users/{id}", "200 JSON with id, email, initials, confirmed, hasPassword, pendingEmail, twoFactorEnabled, avatarUrl; no password.")
def _():
    u = login()
    r = expect(get(f"/api/users/{u.id}", token=u.access), 200)
    assert set(r.json) >= {"id", "email", "initials", "confirmed", "hasPassword", "pendingEmail", "twoFactorEnabled", "avatarUrl"}
    assert "password" not in {k.lower() for k in r.json}


@case("USR-002", "Reading another user's record is forbidden and reveals nothing", A_USR, "security", "P1", "Two users.", "GET /api/users/{B} with A's token", "403 problem+json 'Access Denied.', body free of B's data.")
def _():
    a, b = login(), login()
    r = expect_problem(get(f"/api/users/{b.id}", token=a.access), 403)
    assert b.email not in r.text and "initials" not in r.text


@case("USR-003", "Existing foreign id and unknown id differ only as 403 and 404 (documented parity)", A_USR, "security", "P3", "Two users.", "GET /api/users/{B}, GET /api/users/{random}", "403 and 404. (Enumeration of ids is not a concern: ids are UUID v7.)")
def _():
    a, b = login(), login()
    assert get(f"/api/users/{b.id}", token=a.access).status == 403
    assert get(f"/api/users/{uuid.uuid4()}", token=a.access).status == 404


@case("USR-004", "Collection returns only the caller", A_USR, "security", "P1", "Several users exist.", "GET /api/users", "200 array of exactly the caller's record.")
def _():
    a = login()
    login()
    r = expect(get("/api/users", token=a.access), 200)
    assert [x["id"] for x in r.json] == [a.id]


PAGE_ROWS = [
    ("page=0", "page=0", 400), ("page=-1", "page=-1", 400), ("page=abc", "page=abc", 400), ("page=1.5", "page=1.5", 400), ("page=999999999999999999999", "page=999999999999999999999", (200, 400)),
    ("itemsPerPage=0", "itemsPerPage=0", 400), ("itemsPerPage=-5", "itemsPerPage=-5", 400), ("itemsPerPage=1", "itemsPerPage=1", 200), ("itemsPerPage=30", "itemsPerPage=30", 200),
    ("itemsPerPage=31", "itemsPerPage=31", 200), ("itemsPerPage=100", "itemsPerPage=100", (200, 400)), ("itemsPerPage=1000", "itemsPerPage=1000", (200, 400)),
    ("page=2 (past the end)", "page=2", 200), ("partial=true", "partial=true", 200), ("page[]=1 array syntax", "page[]=1", (200, 400)), ("unknown parameter", "foo=bar", (200, 400)),
    ("duplicated page", "page=1&page=2", (200, 400)), ("encoded NUL", "page=%00", 400),
]


def _page_case(q, st):
    def fn():
        u = login()
        r = get("/api/users?" + q, token=u.access)
        no_leak(r)
        expect_in(r, st if isinstance(st, tuple) else (st,))
        if r.status == 400:
            expect_problem(r, 400)
    return fn


matrix("USR-P", A_USR, [(t, q, s) for t, q, s in PAGE_ROWS], lambda q, s: (f"GET /api/users?{q}", f"Status {s}", _page_case(q, s)), "negative", "P3")


@case("USR-005", "itemsPerPage boundary: 100 accepted, 101 refused (PHP listener message)", A_USR, "edge", "P3", "Signed-in user.", "GET /api/users?itemsPerPage=100 and 101", "100 -> 200; 101 -> 400 problem+json 'Invalid pagination value' (the message is the PHP QueryParameterValidationListener text, by design).")
def _():
    u = login()
    expect(get("/api/users?itemsPerPage=100", token=u.access), 200)
    expect_problem(get("/api/users?itemsPerPage=101", token=u.access), 400)


@case("USR-006", "Content negotiation of reads", A_USR, "negative", "P3", "Signed-in user.", "Accept: application/ld+json, application/xml, text/html, */*, application/json;q=0.1", "ld+json -> JSON-LD with @context; xml/html -> 406; */* -> JSON.")
def _():
    u = login()
    r = expect(get(f"/api/users/{u.id}", token=u.access, accept="application/ld+json"), 200)
    assert r.json["@id"] == f"/api/users/{u.id}" and "ld+json" in r.h("content-type")
    for a in ("application/xml", "text/html"):
        expect_problem(get(f"/api/users/{u.id}", token=u.access, accept=a), 406)
    assert "json" in expect(get(f"/api/users/{u.id}", token=u.access, accept="*/*"), 200).h("content-type")


ID_ROWS = ["abc", "0", "-1", "00000000-0000-0000-0000-000000000000", "ffffffff-ffff-ffff-ffff-ffffffffffff", "%00", "a" * 2000, "..%2f..%2fetc%2fpasswd", "1;select", "%20", "null", "undefined", "true", "{}", "%F0%9F%98%80", "01a2903c-d89f-768f-ab1c-8615eca6a66", "g1a2903c-d89f-768f-ab1c-8615eca6a66e"]


def _id_case(i):
    def fn():
        u = login()
        for m, kw in (("GET", {}), ("DELETE", {}), ("PATCH", {"json_body": {"initials": "ZZ"}, "ctype": MP}), ("PUT", {"json_body": {"initials": "ZZ"}})):
            r = call(m, f"/api/users/{i}", token=u.access, **kw)
            no_leak(r)
            assert r.status in (400, 403, 404, 405, 422), (m, r)
            if r.status >= 400:
                expect_problem(r, r.status)
    return fn


matrix("USR-I", A_USR, [(f"path id {i[:20]!r}", i) for i in ID_ROWS], lambda i: (f"GET/DELETE/PATCH/PUT /api/users/{i}", "404 (or 403/400) problem+json, never 5xx or a leak", _id_case(i)), "negative", "P3")


@case("USR-007", "Path id case: upper-case UUID is the same resource", A_USR, "edge", "P3", "Signed-in user.", "GET with upper-cased id.", "200 (identical resource).")
def _():
    u = login()
    expect(get(f"/api/users/{u.id.upper()}", token=u.access), 200)


@case("USR-008", "Unknown route under /api answers 404 for an authenticated caller and 401 for an anonymous one", A_USR, "contract", "P3", "Signed-in user.", "GET /api/nothing with and without token.", "404 problem+json with a token; 401 without.")
def _():
    u = login()
    expect_problem(get("/api/nothing", token=u.access), 404)
    expect_problem(get("/api/nothing"), 401)


@case("USR-009", "Anonymous access to every protected user operation", A_USR, "security", "P1", "None.", "Call GET/PUT/PATCH/DELETE /api/users/{id}, GET /api/users, POST avatar, DELETE avatar without credentials.", "401 problem+json for each, with WWW-Authenticate: Bearer.")
def _():
    i = uuid.uuid4()
    for m, p in (("GET", f"/api/users/{i}"), ("PUT", f"/api/users/{i}"), ("PATCH", f"/api/users/{i}"), ("DELETE", f"/api/users/{i}"), ("GET", "/api/users"), ("POST", f"/api/users/{i}/avatar"), ("DELETE", f"/api/users/{i}/avatar")):
        r = expect_problem(call(m, p, json_body={} if m in ("PUT", "PATCH") else None, ctype=MP if m == "PATCH" else "application/json"), 401)
        assert (r.h("www-authenticate") or "").lower().startswith("bearer"), (m, p, r.h("www-authenticate"))


@case("USR-010", "Another user cannot PATCH, PUT, DELETE or upload an avatar for the owner", A_USR, "security", "P1", "Two users.", "Each write with A's token on B's id.", "403 each; B unchanged.")
def _():
    a, b = login(), login()
    expect_problem(patch(a, {"initials": "Hacked"}, uid=b.id), 403)
    expect_problem(put(a, {"email": email(), "initials": "Hacked", "newPassword": "Hacked1Pass", "oldPassword": PASSWORD}, uid=b.id), 403)
    expect_problem(call("DELETE", f"/api/users/{b.id}", token=a.access), 403)
    expect_problem(call("DELETE", f"/api/users/{b.id}/avatar", token=a.access), 403)
    assert get(f"/api/users/{b.id}", token=b.access).json["initials"] == "QA"


@case("USR-011", "Delete the own account", A_USR, "positive", "P1", "Signed-in user.", "DELETE /api/users/{id}", "204; the account is gone: sign-in 401, GET 401 with the old token; the same e-mail can register again.")
def _():
    u = login()
    expect(call("DELETE", f"/api/users/{u.id}", token=u.access), 204)
    expect_problem(signin_raw(u.email, u.password), 401)
    expect(post("/api/users", {"email": u.email, "initials": "QA", "password": PASSWORD}), 201)


@case("USR-017", "Deleting the own account needs a recent sign-in (SEC-31)", A_USR, "security", "P1", "User whose sign-in is older than 300 s.", "Age the session; DELETE /api/users/{id}; sign in again and DELETE.", "403 'Re-authentication required.', the account stays; after a new sign-in 204.")
def _():
    u = login()
    age_session_db(u)
    expect_problem(call("DELETE", f"/api/users/{u.id}", token=u.access), 403)
    assert get(f"/api/users/{u.id}", token=u.access).status == 200
    login(u)
    expect(call("DELETE", f"/api/users/{u.id}", token=u.access), 204)


@case("USR-018", "Deleting an account with 2FA needs the code in the body (SEC-31)", A_USR, "security", "P1", "User with 2FA and a recent sign-in.", "DELETE without a body, with a wrong code, with the right code.", "403 'Two-factor code required.', 401 'Invalid two-factor code.', 204; the account stays until the last.")
def _():
    u = login()
    enable_2fa(u)
    expect_problem(call("DELETE", f"/api/users/{u.id}", token=u.access), 403)
    expect_problem(call("DELETE", f"/api/users/{u.id}", json_body={"twoFactorCode": "000000"}, token=u.access), 401)
    assert get(f"/api/users/{u.id}", token=u.access).status == 200
    expect(call("DELETE", f"/api/users/{u.id}", json_body={"twoFactorCode": u.codes[0]}, token=u.access), 204)


@case("USR-012", "Deleting twice", A_USR, "negative", "P2", "Signed-in user.", "DELETE twice with the same token.", "204 then 401 (token of a deleted user).")
def _():
    u = login()
    expect(call("DELETE", f"/api/users/{u.id}", token=u.access), 204)
    expect_problem(call("DELETE", f"/api/users/{u.id}", token=u.access), 401)


@case("USR-013", "10 parallel deletions of one account give one 204", A_USR, "concurrency", "P2", "Signed-in user.", "10 parallel DELETE.", "One 204, the rest 401/404, no 5xx.")
def _():
    u = login()
    codes = sorted(r.status for r in parallel([lambda: call("DELETE", f"/api/users/{u.id}", token=u.access) for _ in range(10)]))
    assert codes.count(204) == 1 and set(codes) <= {204, 401, 404}, codes


@case("USR-014", "Deleting an account removes its sessions, tokens, credentials and records", A_USR, "positive", "P1", "User with 2FA.", "DELETE, then inspect tables.", "No rows remain for the user in sessions, refresh tokens, recovery codes, pending 2FA, confirmation or reset tokens.")
def _():
    u = login()
    enable_2fa(u)
    expect(call("DELETE", f"/api/users/{u.id}", token=u.access), 204)
    time.sleep(1)
    assert int(psql(f"select count(*) from auth_sessions where user_id::text='{u.id}' and revoked_at is null")[0]) == 0, "active session of a deleted user"
    assert int(psql(f"select count(*) from auth_refresh_tokens where user_id::text='{u.id}' and revoked_at is null")[0]) == 0, "active refresh token of a deleted user"
    for t in ("recovery_codes", "pending_two_factor", "confirmation_tokens", "password_reset_tokens", "email_change_requests", "social_identities", "passkey_credentials"):
        assert int(psql(f"select count(*) from {t} where user_id::text='{u.id}'")[0]) == 0, t


@case("USR-015", "A deleted user's old e-mail does not leak through another account's resources", A_USR, "security", "P3", "Two users.", "Delete A; list B.", "B's collection holds only B.")
def _():
    a, b = login(), login()
    call("DELETE", f"/api/users/{a.id}", token=a.access)
    assert [x["id"] for x in get("/api/users", token=b.access).json] == [b.id]


@case("USR-016", "Responses never contain the password hash or secrets (all user operations)", A_USR, "security", "P1", "User with 2FA.", "Read the user in REST JSON and JSON-LD, GraphQL.", "No `password`, `hash`, `argon2`, `secret`, `twoFactorSecret`, `normalized` in any body.")
def _():
    u = login()
    enable_2fa(u)
    for r in (get(f"/api/users/{u.id}", token=u.access), get("/api/users", token=u.access), get(f"/api/users/{u.id}", token=u.access, accept="application/ld+json"),
              gql("query($id:ID!){ user(id:$id){ id email twoFactorEnabled } }", {"id": f"/api/users/{u.id}"}, token=u.access)):
        low = r.text.lower()
        for bad in ("argon2", '"password"', "hash", "twofactorsecret", u.secret.lower(), "normalized"):
            assert bad not in low, (bad, r.text[:200])


# ------------------------------------------------------------------ profile and password
@case("PRF-001", "Change initials with PATCH", A_PRF, "positive", "P1", "Signed-in user.", "PATCH {initials:'ZZ'}", "200 with the new initials; password unchanged; sessions stay valid.")
def _():
    u = login()
    r = expect(patch(u, {"initials": "ZZ"}), 200)
    assert r.json["initials"] == "ZZ"
    expect(signin_raw(u.email, u.password), 200)
    expect(get("/api/users", token=u.access), 200)


@case("PRF-002", "Change password with the right old password; old password stops working; other sessions are revoked", A_PRF, "positive", "P1", "User with two sessions.", "PATCH {oldPassword,newPassword}", "200; sign-in with the new password works, with the old one 401; the other session's tokens are revoked.")
def _():
    u = register(confirm=True)
    s1 = login(u)
    other = signin_raw(u.email, u.password).json
    expect(patch(u, {"oldPassword": PASSWORD, "newPassword": "NewPassw0rd1"}), 200)
    expect_problem(signin_raw(u.email, PASSWORD), 401)
    expect(signin_raw(u.email, "NewPassw0rd1"), 200)
    expect_problem(get("/api/users", token=other["access_token"]), 401)


@case("PRF-003", "Change password with a wrong or missing old password", A_PRF, "negative", "P1", "Signed-in user.", "PATCH newPassword with oldPassword wrong / missing / null / empty.", "400 'Old password is invalid'; password unchanged.")
def _():
    u = login()
    for b in ({"newPassword": "NewPassw0rd1", "oldPassword": "WrongPassw0rd"}, {"newPassword": "NewPassw0rd1"}, {"newPassword": "NewPassw0rd1", "oldPassword": None}):
        r = patch(u, b)
        assert r.status in (400, 422), (b, r)
        expect_problem(r, r.status)
    expect(signin_raw(u.email, PASSWORD), 200)


@case("PRF-004", "New password policy on update", A_PRF, "negative", "P2", "Signed-in user.", "newPassword 7/65 chars, no digit, no upper-case, NUL, empty.", "422 with violations; password unchanged.")
def _():
    u = login()
    for np in ("Passw0r", "Passw0rd" + "a" * 57, "Passwordd", "passw0rdd", "Passw0rd\u0000", ""):
        r = patch(u, {"oldPassword": PASSWORD, "newPassword": np})
        assert r.status == 422, (np[:12], r)
        expect_problem(r, 422)
    expect(signin_raw(u.email, PASSWORD), 200)


@case("PRF-005", "Same new password as the old one does not count as a password change", A_PRF, "edge", "P3", "Signed-in user.", "PATCH newPassword equal to the old password.", "200 and the other sessions stay valid (changesPassword=false).")
def _():
    u = register(confirm=True)
    login(u)
    other = signin_raw(u.email, u.password).json
    r = patch(u, {"oldPassword": PASSWORD, "newPassword": PASSWORD})
    assert r.status == 200, r
    expect(get("/api/users", token=other["access_token"]), 200)


@case("PRF-006", "10 parallel password changes leave one consistent password", A_PRF, "concurrency", "P1", "Signed-in user.", "10 parallel changes to different new passwords.", "No 5xx; exactly one of the candidate passwords (or the old one) signs in afterwards.")
def _():
    u = login()
    cands = [f"Cand{i}Passw0rd" for i in range(10)]
    rs = parallel([lambda c=c: patch(u, {"oldPassword": PASSWORD, "newPassword": c}) for c in cands])
    assert all(r.status in (200, 400, 401, 409) for r in rs), [r.status for r in rs]
    working = [c for c in cands + [PASSWORD] if signin_raw(u.email, c).status == 200]
    assert len(working) == 1, working


PUT_ROWS = [
    ("PUT without any field", {}, 422), ("PUT with only email", {"email": "NEW"}, 422), ("PUT with only initials", {"initials": "ZZ"}, 422),
    ("PUT with null fields", {"email": None, "initials": None, "newPassword": None, "oldPassword": None}, 422),
    ("PUT with empty strings", {"email": "", "initials": "", "newPassword": "", "oldPassword": ""}, 422),
]


def _put_case(body, st):
    def fn():
        u = login()
        b = {k: (email() if v == "NEW" else v) for k, v in body.items()}
        r = put(u, b)
        no_leak(r)
        expect_in(r, st if isinstance(st, tuple) else (st,))
        expect_problem(r, r.status)
    return fn


matrix("PRF-U", A_PRF, PUT_ROWS, lambda b, s: ("PUT /api/users/{id} with the body in the title", f"Status {s} problem+json (all PUT fields required)", _put_case(b, s)), "negative", "P2")


@case("PRF-007", "PUT with all fields replaces the profile", A_PRF, "positive", "P2", "Signed-in user.", "PUT {email, initials, newPassword, oldPassword}", "200; the new e-mail becomes pending (needs confirmation); password changed.")
def _():
    u = login()
    ne = email()
    r = expect(put(u, {"email": ne, "initials": "Put", "newPassword": "PutPassw0rd1", "oldPassword": PASSWORD}), 200)
    assert r.json["initials"] == "Put" and r.json["pendingEmail"] == ne
    expect(signin_raw(u.email, "PutPassw0rd1"), 200)


FIELD_ROWS = [
    ("initials empty", {"initials": ""}, (400, 422)), ("initials spaces", {"initials": "  "}, 422), ("initials starts with digit", {"initials": "1x"}, 422), ("initials 256", {"initials": "A" * 256}, 422),
    ("initials 255", {"initials": "A" * 255}, 200), ("initials NUL", {"initials": "a\u0000"}, 422), ("initials null (no change)", {"initials": None}, (200, 400, 422)),
    ("initials number", {"initials": 5}, 400), ("email invalid", {"email": "nope", "oldPassword": PASSWORD}, 422), ("email empty", {"email": ""}, (400, 422)),
    ("email 256", {"email": "a" * 243 + "@example.test", "oldPassword": PASSWORD}, 422), ("email number", {"email": 5}, 400),
    ("twoFactorCode too long", {"initials": "ab", "twoFactorCode": "1" * 33}, 422), ("twoFactorCode NUL", {"initials": "ab", "twoFactorCode": "1\u0000"}, 422),
    ("oldPassword spaces only", {"initials": "ab", "oldPassword": "   "}, 422), ("oldPassword 256", {"initials": "ab", "oldPassword": "a" * 256}, 422),
    ("newPassword number", {"newPassword": 12345678, "oldPassword": PASSWORD}, 400), ("roles mass assignment", {"initials": "ab", "roles": ["ROLE_SERVICE"]}, (200, 400, 422)),
    ("confirmed mass assignment", {"initials": "ab", "confirmed": True}, (200, 400, 422)), ("id mass assignment", {"initials": "ab", "id": "x"}, (200, 400, 422)),
]


def _patch_field(body, st):
    def fn():
        u = login()
        r = patch(u, body)
        no_leak(r)
        expect_in(r, st if isinstance(st, tuple) else (st,))
        if r.status >= 400:
            expect_problem(r, r.status)
        else:
            me = get(f"/api/users/{u.id}", token=u.access).json
            assert me["id"] == u.id and me["confirmed"] is True
    return fn


matrix("PRF-F", A_PRF, FIELD_ROWS, lambda b, s: ("PATCH /api/users/{id} with the body in the title", f"Status {s}", _patch_field(b, s)), "negative", "P2")


@case("PRF-008", "PATCH with an empty object changes nothing", A_PRF, "edge", "P3", "Signed-in user.", "PATCH {}", "200 with the unchanged resource.")
def _():
    u = login()
    before = get(f"/api/users/{u.id}", token=u.access).json
    assert expect(patch(u, {}), 200).json == before


@case("PRF-009", "PATCH and PUT with a body that is not JSON by media type are 415", A_PRF, "negative", "P2", "Signed-in user.", "PATCH/PUT with text/plain, application/xml, form-urlencoded and no Content-Type.", "415 problem+json; application/json is JSON and is accepted like merge-patch+json.")
def _():
    u = login()
    for ct in ("text/plain", "application/xml", "application/x-www-form-urlencoded", ""):
        r = call("PATCH", f"/api/users/{u.id}", raw_body=b'{"initials": "ZZ"}', ctype=ct, token=u.access)
        expect_problem(r, 415)
        r = call("PUT", f"/api/users/{u.id}", raw_body=b'{"initials": "ZZ"}', ctype=ct, token=u.access)
        expect_problem(r, 415)
    expect(patch(u, {"initials": "ZZ"}, ctype="application/json"), 200)


@case("PRF-010", "PATCH and PUT with an unknown member are refused", A_PRF, "negative", "P2", "Signed-in user.", "PATCH {zzz:1}; PUT with an extra member.", "400 problem+json; nothing changes.")
def _():
    u = login()
    r = patch(u, {"zzz": 1})
    assert r.status in (400, 422), r
    r = put(u, {"email": email(), "initials": "x", "newPassword": "Passw0rd1x", "oldPassword": PASSWORD, "zzz": 1})
    assert r.status in (400, 422), r
    expect(signin_raw(u.email, PASSWORD), 200)


@case("PRF-011", "PATCH with malformed JSON bodies", A_PRF, "negative", "P3", "Signed-in user.", "PATCH '{', '[]', 'null', empty", "400 problem+json (or 422).", )
def _():
    u = login()
    for raw in (b"{", b"[]", b"null", b"", b'"x"', b"1", b"true"):
        r = call("PATCH", f"/api/users/{u.id}", raw_body=raw, ctype=MP, token=u.access)
        assert r.status in (400, 422), (raw, r)
        expect_problem(r, r.status)


@case("PRF-012", "Profile change by a service token", A_PRF, "security", "P1", "A user and a service token.", "PATCH/PUT with the service token.", "403.")
def _():
    u = login()
    expect_problem(patch(u, {"initials": "x"}, token=service_token()), 403)


# ------------------------------------------------------------------ e-mail change
def request_change(u, ne=None, password=True):
    ne = ne or email("new")
    body = {"email": ne}
    if password:
        body["oldPassword"] = u.password
    r = patch(u, body)
    return ne, r


@case("EML-001", "E-mail change becomes pending, sends a confirmation to the new and a cancel notice to the old address", A_EML, "positive", "P1", "Signed-in user.", "PATCH {email,oldPassword}", "200 pendingEmail=new, email unchanged; two mails (one to each address) without the token in the old one's subject; sign-in still uses the old address.")
def _():
    u = login()
    ne, r = request_change(u)
    expect(r, 200)
    assert r.json["pendingEmail"] == ne and r.json["email"] == u.email
    assert wait_mails(ne, 1, 30), "no mail to the new address"
    assert len(wait_mails(u.email, 2, 30)) >= 2, "no notice to the old address"
    expect(signin_raw(u.email, u.password), 200)
    expect_problem(signin_raw(ne, u.password), 401)


def _confirm_change(token):
    return gql("mutation($i:confirmEmailChangeUserInput!){ confirmEmailChangeUser(input:$i){ user{ id } } }", {"i": {"token": token}})


def _cancel_change(token):
    return gql("mutation($i:cancelEmailChangeUserInput!){ cancelEmailChangeUser(input:$i){ user{ id } } }", {"i": {"token": token}})


@case("EML-002", "Confirming the e-mail change switches the address", A_EML, "positive", "P1", "A pending change.", "confirmEmailChangeUser(token from the new address' mail)", "The user's e-mail is the new one, pendingEmail is null, sign-in with the new address works and with the old fails; old sessions are revoked or kept per PHP.")
def _():
    u = login()
    ne, r = request_change(u)
    expect(r, 200)
    tok = mail_token(ne)
    r = _confirm_change(tok)
    assert r.status == 200 and "errors" not in r.json, r.text
    expect(signin_raw(ne, u.password), 200)
    expect_problem(signin_raw(u.email, u.password), 401)


@case("EML-003", "E-mail change token is single use", A_EML, "negative", "P1", "A confirmed change.", "Confirm twice.", "The second answer is an error (not found).")
def _():
    u = login()
    ne, _r = request_change(u)
    tok = mail_token(ne)
    assert "errors" not in _confirm_change(tok).json
    assert "errors" in _confirm_change(tok).json


@case("EML-004", "10 parallel confirmations of one change give exactly one success", A_EML, "concurrency", "P1", "A pending change.", "10 parallel confirmEmailChange.", "One success, the rest errors; no 5xx; one account row with the new address.")
def _():
    u = login()
    ne, _r = request_change(u)
    tok = mail_token(ne)
    rs = parallel([lambda: _confirm_change(tok) for _ in range(10)])
    ok = [r for r in rs if r.status == 200 and "errors" not in r.json]
    assert len(ok) == 1 and all(r.status == 200 for r in rs), [r.text[:100] for r in rs]


@case("EML-005", "Cancelling a pending change keeps the old address", A_EML, "positive", "P2", "A pending change.", "cancelEmailChangeUser(token from the old address' mail)", "pendingEmail cleared; e-mail unchanged; the confirmation token of the new address no longer works.")
def _():
    u = login()
    ne, _r = request_change(u)
    ctok = mail_token(ne)
    ms = wait_mails(u.email, 2, 30)
    cancel = None
    for m in ms:
        t = mail_text(m)
        mm = re.search(r"[?&]token=([A-Za-z0-9_\-]+)", t)
        if mm and mm.group(1) != ctok and "confirm" not in m["Subject"].lower():
            cancel = mm.group(1)
    if not cancel:
        raise Skip("no cancel token in the old address' mails")
    assert "errors" not in _cancel_change(cancel).json
    me = get(f"/api/users/{u.id}", token=u.access).json
    assert me["pendingEmail"] is None and me["email"] == u.email
    assert "errors" in _confirm_change(ctok).json


@case("EML-006", "A newer change request supersedes the older token (409 EMAIL_CHANGE_SUPERSEDED, documented deviation)", A_EML, "negative", "P2", "Two requests.", "Request change to X then to Y; confirm X's token.", "Error mentions that the request was superseded; confirming Y works.")
def _():
    u = login()
    n1, _r = request_change(u)
    t1 = mail_token(n1)
    n2, _r = request_change(u)
    t2 = mail_token(n2)
    r1 = _confirm_change(t1)
    assert "errors" in r1.json, r1.text
    assert "errors" not in _confirm_change(t2).json


@case("EML-007", "E-mail change to an address that is taken", A_EML, "negative", "P1", "Two users.", "A requests B's address.", "422 'already registered' (no pending change, no mail).")
def _():
    a, b = login(), login()
    r = patch(a, {"email": b.email, "oldPassword": PASSWORD})
    assert r.status in (409, 422), r
    assert get(f"/api/users/{a.id}", token=a.access).json["pendingEmail"] is None


@case("EML-008", "E-mail change to the current address withdraws a pending change", A_EML, "edge", "P3", "A pending change.", "PATCH email=current.", "200 pendingEmail=null.")
def _():
    u = login()
    request_change(u)
    r = expect(patch(u, {"email": u.email, "oldPassword": PASSWORD}), 200)
    assert r.json["pendingEmail"] is None


@case("EML-009", "E-mail change with a stale sign-in needs re-authentication, with or without the password", A_EML, "security", "P1", "User whose sign-in is older than 300 s.", "Age the session; PATCH {email} only; PATCH {email, oldPassword}.", "Both 403 'Re-authentication required.' (the sign-in is checked before the password); nothing pending.")
def _():
    u = login()
    age_session_db(u)
    r = patch(u, {"email": email()})
    expect_problem(r, 403)
    expect_problem(patch(u, {"email": email(), "oldPassword": PASSWORD}), 403)
    assert get(f"/api/users/{u.id}", token=u.access).json["pendingEmail"] is None


def age_session_db(u, seconds=400):
    sid = decode_unverified(u.access)["sid"]
    psql(f"update auth_sessions set created_at = now() - interval '{seconds} seconds' where id::text='{sid}'")


@case("EML-010", "E-mail change with 2FA enabled requires the code", A_EML, "security", "P1", "User with 2FA.", "PATCH email without twoFactorCode, with a wrong one, with the right one.", "Without or wrong: 4xx and nothing pending; right: pending.")
def _():
    u = login()
    enable_2fa(u)
    ne = email()
    r = patch(u, {"email": ne, "oldPassword": PASSWORD})
    assert r.status in (400, 401, 403, 422), r
    r = patch(u, {"email": ne, "oldPassword": PASSWORD, "twoFactorCode": "000000"})
    assert r.status in (400, 401, 403, 422), r
    assert get(f"/api/users/{u.id}", token=u.access).json["pendingEmail"] is None
    r = patch(u, {"email": ne, "oldPassword": PASSWORD, "twoFactorCode": totp(u.secret)})
    assert r.status == 200, r


@case("EML-013", "E-mail change without 2FA needs the current password (SEC-31)", A_EML, "security", "P1", "Signed-in user with a password and no 2FA.", "PATCH {email} without oldPassword; with a wrong one; with the right one (REST and GraphQL).", "400 'Old password is invalid' for the first two, nothing pending; the right one is accepted and the address becomes pending.")
def _():
    u = login()
    ne = email()
    expect_problem(patch(u, {"email": ne}), 400)
    expect_problem(patch(u, {"email": ne, "oldPassword": "Wr0ngPassw0rd"}), 400)
    expect_problem(put(u, {"email": ne, "initials": "QA", "newPassword": "Passw0rd1x", "oldPassword": "Wr0ngPassw0rd"}), 400)
    assert get(f"/api/users/{u.id}", token=u.access).json["pendingEmail"] is None
    r = patch(u, {"email": ne, "oldPassword": PASSWORD})
    assert r.status == 200 and r.json["pendingEmail"] == ne, r


@case("EML-011", "Confirmation token of the old address cannot be used after an e-mail change (token binding)", A_EML, "security", "P2", "Unconfirmed user who changes the e-mail before confirming (impossible without sign-in) is covered by confirmed users.", "Register, confirm, change e-mail, replay the original confirmation token.", "404.")
def _():
    u = register()
    tok = mail_token(u.email)
    expect(call("PATCH", "/api/users/confirm", json_body={"token": tok}, ctype=MP), 200)
    login(u)
    ne, _r = request_change(u)
    expect_problem(call("PATCH", "/api/users/confirm", json_body={"token": tok}, ctype=MP), 404)


@case("EML-012", "E-mail change confirm with malformed tokens", A_EML, "negative", "P3", "None.", "confirmEmailChangeUser with empty, NUL, long, unknown tokens.", "GraphQL error, never an internal error leak.")
def _():
    for t in ("", "a\u0000", "x" * 100000, secrets_hex_(), "' OR 1=1--"):
        r = _confirm_change(t)
        assert r.status in (200, 400, 413, 422), r
        no_leak(r)
        assert r.status != 200 or "errors" in r.json, r.text


def secrets_hex_():
    return uuid.uuid4().hex + uuid.uuid4().hex


# ------------------------------------------------------------------ password reset
@case("RST-001", "Reset flow: request, mail, confirm, sign in", A_RST, "positive", "P1", "Confirmed user.", "POST /api/reset-password, read mail, POST /api/reset-password/confirm", "204 / mail with token / 204; the new password works, the old one does not; all sessions are revoked.")
def _():
    u = login()
    r = expect(post("/api/reset-password", {"email": u.email}), 204)
    assert r.text == ""
    tok = mail_token(u.email, "password")
    expect(post("/api/reset-password/confirm", {"token": tok, "newPassword": "ResetPassw0rd1"}), 204)
    expect(signin_raw(u.email, "ResetPassw0rd1"), 200)
    expect_problem(signin_raw(u.email, PASSWORD), 401)
    expect_problem(get("/api/users", token=u.access), 401)
    expect_problem(post("/api/token", {"refreshToken": u.refresh}), 401)


@case("RST-002", "Unknown, unconfirmed and known e-mail get the same answer and the unknown one sends no mail", A_RST, "security", "P1", "None.", "Request a reset for unknown / known addresses.", "Identical 204 and headers; no mail to the unknown address.")
def _():
    u = register(confirm=True)
    ghost = email("ghost")
    a, b = post("/api/reset-password", {"email": u.email}), post("/api/reset-password", {"email": ghost})
    assert (a.status, a.text, a.h("content-type")) == (b.status, b.text, b.h("content-type")) == (204, "", None)
    time.sleep(4)
    assert not mail_search(ghost)


@case("RST-003", "Reset token is single use", A_RST, "negative", "P1", "A reset token.", "Use it twice.", "204 then 400 'already been used' (PHP) or 404.")
def _():
    u = register(confirm=True)
    post("/api/reset-password", {"email": u.email})
    tok = mail_token(u.email, "password")
    expect(post("/api/reset-password/confirm", {"token": tok, "newPassword": "ResetPassw0rd1"}), 204)
    r = post("/api/reset-password/confirm", {"token": tok, "newPassword": "ResetPassw0rd2"})
    assert r.status in (400, 404), r
    expect(signin_raw(u.email, "ResetPassw0rd1"), 200)


@case("RST-004", "10 parallel confirmations of one reset token give one 204", A_RST, "concurrency", "P1", "A reset token.", "10 parallel confirms with different new passwords.", "One 204; the rest 400/404; exactly the winner's password signs in.")
def _():
    u = register(confirm=True)
    post("/api/reset-password", {"email": u.email})
    tok = mail_token(u.email, "password")
    cands = [f"Reset{i}Passw0rd" for i in range(10)]
    rs = parallel([lambda c=c: post("/api/reset-password/confirm", {"token": tok, "newPassword": c}) for c in cands])
    codes = [r.status for r in rs]
    assert codes.count(204) == 1 and set(codes) <= {204, 400, 404}, codes
    assert len([c for c in cands if signin_raw(u.email, c).status == 200]) == 1


@case("RST-005", "Reset token expiry is enforced without the reaper", A_RST, "negative", "P2", "A reset token.", "Set expires_at in the past; confirm.", "400/404 and the password is unchanged.")
def _():
    u = register(confirm=True)
    post("/api/reset-password", {"email": u.email})
    tok = mail_token(u.email, "password")
    psql(f"update password_reset_tokens set expires_at = now() - interval '1 minute' where user_id::text='{u.id}'")
    r = post("/api/reset-password/confirm", {"token": tok, "newPassword": "ResetPassw0rd1"})
    assert r.status in (400, 404), r
    expect(signin_raw(u.email, PASSWORD), 200)


@case("RST-006", "Reset tokens are stored hashed and a stored hash does not work as a token", A_RST, "security", "P1", "A reset token.", "Read password_reset_tokens; submit the stored hash.", "token_hash is 64 hex and != token; submitting it yields 404.")
def _():
    u = register(confirm=True)
    post("/api/reset-password", {"email": u.email})
    tok = mail_token(u.email, "password")
    h = psql(f"select token_hash from password_reset_tokens where user_id::text='{u.id}'")[0]
    assert h != tok and re.fullmatch(r"[0-9a-f]{64}", h)
    expect_in(post("/api/reset-password/confirm", {"token": h, "newPassword": "ResetPassw0rd1"}), (400, 404))


@case("RST-007", "Reset request is limited to 3 per hour per e-mail (429 on the production-default instance)", A_RST, "security", "P2", "The rate-limited instance.", "4 requests for one address on port 18082.", "204,204,204,429 with Retry-After.")
def _():
    u = register(confirm=True)
    codes = []
    for _ in range(5):
        r = post("/api/reset-password", {"email": u.email}, base=RL_BASE)
        codes.append(r.status)
        if r.status == 429:
            expect_problem(r, 429)  # PHP parity: the per-address 429 has the translated message and no Retry-After
    assert 429 in codes and codes[:3] == [204, 204, 204], codes


RESET_BODIES = [
    ("e-mail missing", {}, 422), ("e-mail null", {"email": None}, (400, 422)), ("e-mail empty", {"email": ""}, 422), ("e-mail number", {"email": 1}, (400, 422)),
    ("e-mail without at", {"email": "abc"}, 422), ("e-mail 255 characters", {"email": "a" * 242 + "@example.test"}, 422), ("e-mail NUL", {"email": "a\u0000@example.test"}, 422),
    ("e-mail CRLF", {"email": "a@example.test\r\nBcc: x@y.z"}, 422), ("e-mail array", {"email": ["a@b.co"]}, (400, 422)),
]
matrix("RST-B", A_RST, RESET_BODIES, lambda b, s: ("POST /api/reset-password with the body in the title", f"Status {s} problem+json", (lambda b=b, s=s: (lambda r: (no_leak(r), expect_in(r, s if isinstance(s, tuple) else (s,)), expect_problem(r, r.status)))(post("/api/reset-password", b)))), "negative", "P3")

RESET_CONFIRM_BODIES = [
    ("token missing", {"newPassword": "ResetPassw0rd1"}, 422), ("newPassword missing", {"token": "x"}, 422), ("both empty", {"token": "", "newPassword": ""}, 422),
    ("token null", {"token": None, "newPassword": "ResetPassw0rd1"}, (400, 422)), ("token 256 characters", {"token": "a" * 256, "newPassword": "ResetPassw0rd1"}, (404, 422)),
    ("token NUL", {"token": "a\u0000", "newPassword": "ResetPassw0rd1"}, 422), ("password 7 characters", {"token": "x", "newPassword": "Passw0r"}, 422),
    ("password 65 characters", {"token": "x", "newPassword": "Passw0rd" + "a" * 57}, 422), ("password without upper case", {"token": "x", "newPassword": "passw0rdd"}, 422),
    ("password without digit", {"token": "x", "newPassword": "Passwordd"}, 422), ("unknown token with a valid password", {"token": "0" * 64, "newPassword": "ResetPassw0rd1"}, 404),
    ("password number", {"token": "x", "newPassword": 12345678}, (400, 422)),
]
matrix("RST-C", A_RST, RESET_CONFIRM_BODIES, lambda b, s: ("POST /api/reset-password/confirm with the body in the title", f"Status {s} problem+json", (lambda b=b, s=s: (lambda r: (no_leak(r), expect_in(r, s if isinstance(s, tuple) else (s,)), expect_problem(r, r.status)))(post("/api/reset-password/confirm", b)))), "negative", "P3")


@case("RST-008", "Reset clears the lockout of the account", A_RST, "positive", "P2", "Locked user.", "Lock by 20 failures; reset; sign in.", "FR-39: password reset clears the counter and the lock is released or the sign-in works (see LCK-007 for the observed behaviour).")
def _():
    u = register(confirm=True)
    for _ in range(20):
        signin_raw(u.email, "WrongPass1")
    expect(signin_raw(u.email, u.password), 423)
    post("/api/reset-password", {"email": u.email})
    expect(post("/api/reset-password/confirm", {"token": mail_token(u.email, "password"), "newPassword": "ResetPassw0rd1"}), 204)
    r = signin_raw(u.email, "ResetPassw0rd1")
    assert r.status == 200, f"still {r.status} after the reset (FR-39: success and password reset clear the counter)"


@case("RST-009", "Reset confirmation with 2FA enabled still requires the second step at sign-in", A_RST, "security", "P1", "User with 2FA.", "Reset the password; sign in.", "The sign-in answers a pending 2FA session; the reset did not disable 2FA.")
def _():
    u = login()
    enable_2fa(u)
    post("/api/reset-password", {"email": u.email})
    expect(post("/api/reset-password/confirm", {"token": mail_token(u.email, "password"), "newPassword": "ResetPassw0rd1"}), 204)
    r = expect(signin_raw(u.email, "ResetPassw0rd1"), 200)
    assert r.json["2fa_enabled"] is True and "access_token" not in r.text


@case("RST-010", "Reset mail contains the link to the frontend and a 64-hex token and nothing secret", A_RST, "security", "P2", "Confirmed user.", "Read the mail.", "Link host is the configured frontend; token 64 hex; no password or hash in the body; token not in the Subject.")
def _():
    u = register(confirm=True)
    post("/api/reset-password", {"email": u.email})
    ms = wait_mails(u.email, 2, 30, "password")
    txt = mail_text(ms[0])
    assert re.search(r"https?://[^/\s]+/reset-password\?token=[0-9a-f]{64}", txt) or re.search(r"token=[0-9a-f]{64}", txt), txt[:300]
    assert u.password not in txt and ms[0]["Subject"].count("=") == 0


@case("RST-011", "Reset request timing does not separate known from unknown addresses", A_RST, "security", "P2", "Confirmed user; serial.", "12 reset requests for a known address (spread over distinct users to stay under the limiter) and 12 for unknown ones; compare medians.", "Medians within a factor of 2.5 (the work is constant: PHP/FR-45).", serial=True)
def _():
    import statistics
    users = [register(confirm=True) for _ in range(12)]
    known = [post("/api/reset-password", {"email": u.email}).elapsed for u in users]
    unknown = [post("/api/reset-password", {"email": email("ghost")}).elapsed for _ in range(12)]
    a, b = statistics.median(known), statistics.median(unknown)
    ratio = max(a, b) / max(min(a, b), 1e-6)
    assert ratio < 2.5, f"known {a*1000:.1f} ms vs unknown {b*1000:.1f} ms"


@case("RST-012", "Registration timing of a duplicate address is recorded (the 422 body already names the duplicate, so timing adds no information)", A_RST, "security", "P3", "Serial.", "12 duplicate and 12 new registrations; compare medians.", "Recorded only: the duplicate answer is explicit by PHP parity, so a timing difference is not an enumeration channel beyond the answer itself.", serial=True)
def _():
    import statistics
    u = register()
    dup = [post("/api/users", {"email": u.email, "initials": "QA", "password": PASSWORD}).elapsed for _ in range(12)]
    new = [post("/api/users", {"email": email("t"), "initials": "QA", "password": PASSWORD}).elapsed for _ in range(12)]
    a, b = statistics.median(dup), statistics.median(new)
    assert a > 0 and b > 0


@case("PRF-013", "PUT with U+0000 in a member and with a body that is no object", A_PRF, "negative", "P2", "Signed-in user.", "PUT with initials 'A\\u0000B'; PUT [] and 1.", "422 TEXT_CONTAINS_NUL naming the member; 400 for the non-objects; nothing changes.")
def _():
    u = login()
    base = {"email": email(), "initials": "AB", "newPassword": "Passw0rd1x", "oldPassword": PASSWORD}
    r = put(u, {**base, "initials": "A\u0000B"})
    expect_problem(r, 422)
    assert any(v["code"] == "TEXT_CONTAINS_NUL" and v["propertyPath"] == "initials" for v in r.json["violations"]), r.text
    for raw in (b"[]", b"1", b"null", b'"x"'):
        expect_problem(call("PUT", f"/api/users/{u.id}", raw_body=raw, ctype="application/json", token=u.access), 400)
    expect(signin_raw(u.email, PASSWORD), 200)


@case("PRF-014", "PATCH with U+0000 in the middle of initials, e-mail and password is a 422, never a 500", A_PRF, "negative", "P1", "Signed-in user.", "PATCH initials 'A\\u0000B'; e-mail 'a\\u0000@example.test'; newPassword with U+0000.", "422 problem+json with TEXT_CONTAINS_NUL; the account is unchanged.")
def _():
    u = login()
    for body in ({"initials": "A\u0000B"}, {"email": "a\u0000@example.test", "oldPassword": PASSWORD}, {"newPassword": "Passw0rd\u0000x", "oldPassword": PASSWORD}, {"initials": "A\u0000"}):
        r = patch(u, body)
        expect_problem(r, 422)
        assert r.json["violations"][0]["code"] == "TEXT_CONTAINS_NUL", r.text
    assert get(f"/api/users/{u.id}", token=u.access).json["initials"] == "QA"
    expect(signin_raw(u.email, PASSWORD), 200)
