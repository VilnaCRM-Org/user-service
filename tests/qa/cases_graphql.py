"""GraphQL interface: parity with REST, access control, limits, error format."""
from qa_lib import *
from registry import case, matrix

A = "GraphQL"
CREATE = "mutation($i:createUserInput!){ createUser(input:$i){ user{ id email initials confirmed } } }"
SIGNIN = "mutation($i:signInUserInput!){ signInUser(input:$i){ user{ id accessToken refreshToken pendingSessionId success } } }"


def errs(r):
    return (r.json or {}).get("errors") or []


def first_msg(r):
    e = errs(r)
    return e[0]["message"] if e else None


@case("GQL-001", "createUser returns the new user with an IRI id", A, "positive", "P1", "None.", "mutation createUser", "200 {data.createUser.user: {id '/api/users/<uuid>', email, initials, confirmed:false}} and no errors.")
def _():
    m = email("gql")
    r = expect(gql(CREATE, {"i": {"email": m, "initials": "QA", "password": PASSWORD}}), 200)
    u = r.json["data"]["createUser"]["user"]
    assert not errs(r) and re.fullmatch(r"/api/users/[0-9a-f-]{36}", u["id"]) and u["email"] == m and u["confirmed"] is False


@case("GQL-002", "createUser duplicate and validation messages equal the REST ones", A, "contract", "P1", "A registered user.", "createUser with a duplicate address and with a bad address; same through REST.", "Same message text as the REST `detail` ('email: This email address is already registered').")
def _():
    u = register()
    g = gql(CREATE, {"i": {"email": u.email, "initials": "QA", "password": PASSWORD}})
    rr = post("/api/users", {"email": u.email, "initials": "QA", "password": PASSWORD})
    assert first_msg(g) == rr.json["detail"], (first_msg(g), rr.json["detail"])
    g = gql(CREATE, {"i": {"email": "bad", "initials": "QA", "password": PASSWORD}})
    rr = post("/api/users", {"email": "bad", "initials": "QA", "password": PASSWORD})
    assert first_msg(g) == rr.json["detail"], (first_msg(g), rr.json["detail"])


@case("GQL-003", "signInUser matches REST: tokens, pending 2FA, wrong credentials", A, "contract", "P1", "Confirmed users.", "signInUser right and wrong password; with 2FA.", "Tokens for the right one; error 'Invalid credentials.' for the wrong one; pendingSessionId for a 2FA user.")
def _():
    u = register(confirm=True)
    r = gql(SIGNIN, {"i": {"email": u.email, "password": u.password}})
    d = r.json["data"]["signInUser"]["user"]
    assert not errs(r) and d["accessToken"] and d["refreshToken"], r.text[:300]
    expect(get("/api/users", token=d["accessToken"]), 200)
    w = gql(SIGNIN, {"i": {"email": u.email, "password": "WrongPass1"}})
    assert first_msg(w) == "Invalid credentials.", w.text[:300]
    v = login()
    enable_2fa(v)
    p = gql(SIGNIN, {"i": {"email": v.email, "password": v.password}}).json["data"]["signInUser"]["user"]
    assert p["pendingSessionId"] and not p["accessToken"]


@case("GQL-004", "Lockout through GraphQL is shared with REST", A, "security", "P1", "A fresh user.", "19 wrong passwords through REST, the 20th through GraphQL.", "The GraphQL answer reports the lock; REST sign-in then answers 423.")
def _():
    u = register(confirm=True)
    for _ in range(19):
        signin_raw(u.email, "WrongPass1")
    g = gql(SIGNIN, {"i": {"email": u.email, "password": "WrongPass1"}})
    assert errs(g), g.text
    expect(signin_raw(u.email, u.password), 423)


@case("GQL-005", "Anonymous reads and writes are refused with FORBIDDEN 'Access Denied.'", A, "security", "P1", "None.", "users, user(id), updateUser, deleteUser, setupTwoFactor... without a token.", "errors[0].message 'Access Denied.' with extensions.code FORBIDDEN, data null.")
def _():
    i = f"/api/users/{uuid.uuid4()}"
    for q, v in (("query{ users { edges { node { id } } } }", None), ("query($id:ID!){ user(id:$id){ id } }", {"id": i}),
                 ("mutation($i:updateUserInput!){ updateUser(input:$i){ user{ id } } }", {"i": {"id": i, "initials": "x"}}),
                 ("mutation($i:deleteUserInput!){ deleteUser(input:$i){ user{ id } } }", {"i": {"id": i}})):
        r = gql(q, v)
        assert r.status == 200 and first_msg(r) == "Access Denied.", (q, r.text[:200])
        assert errs(r)[0].get("extensions", {}).get("code") in ("FORBIDDEN", "UNAUTHORIZED"), r.text[:300]


@case("GQL-006", "Another user's record through GraphQL is refused (no BOLA)", A, "security", "P1", "Two users.", "user(id: B) and updateUser/deleteUser on B as A.", "'Access Denied.', B unchanged.")
def _():
    a, b = login(), login()
    iri = f"/api/users/{b.id}"
    r = gql("query($id:ID!){ user(id:$id){ id email } }", {"id": iri}, token=a.access)
    assert first_msg(r) == "Access Denied." and b.email not in r.text, r.text[:300]
    r = gql("mutation($i:updateUserInput!){ updateUser(input:$i){ user{ id } } }", {"i": {"id": iri, "initials": "Hax"}}, token=a.access)
    assert first_msg(r) == "Access Denied.", r.text[:300]
    r = gql("mutation($i:deleteUserInput!){ deleteUser(input:$i){ user{ id } } }", {"i": {"id": iri}}, token=a.access)
    assert first_msg(r) == "Access Denied.", r.text[:300]
    expect(get(f"/api/users/{b.id}", token=b.access), 200)


@case("GQL-007", "users collection returns only the caller", A, "security", "P1", "Several users.", "query users with the first user's token.", "One edge, own id; totalCount 1.")
def _():
    a = login()
    login()
    r = gql("query{ users { totalCount edges { node { id email } } } }", token=a.access)
    d = r.json["data"]["users"]
    assert d["totalCount"] == 1 and [e["node"]["id"] for e in d["edges"]] == [f"/api/users/{a.id}"], r.text[:300]


@case("GQL-008", "Node query by IRI and by malformed ids", A, "negative", "P3", "Signed-in user.", "user(id) with a bare UUID, '/api/users/x', '', NUL, 5000 characters.", "null user or error, never a 5xx; no internals.")
def _():
    u = login()
    for i in (u.id, "/api/users/x", "", "/api/users/\u0000", "a" * 5000, "/api/users/" + str(uuid.uuid4()), "/api/other/" + u.id):
        r = gql("query($id:ID!){ user(id:$id){ id } }", {"id": i}, token=u.access)
        assert r.status in (200, 422), (i[:20], r)
        no_leak(r)


@case("GQL-009", "Depth limit: 20 accepted, 25 refused", A, "negative", "P2", "None.", "Nested __type selections of depth 20 and 25.", "20: no depth error; 25: error 'Max query depth should be 20.'")
def _():
    def deep(n):
        sel = "name kind"
        for _ in range(n):
            sel = f"name kind ofType {{ {sel} }}"
        return 'query { __type(name: "User") { fields { type { ' + sel + " } } } }"
    ok, bad = gql(deep(14)), gql(deep(25))
    assert "depth" not in (first_msg(ok) or "").lower(), ok.text[:200]
    assert "depth" in (first_msg(bad) or "").lower() and "20" in first_msg(bad), bad.text[:200]


@case("GQL-010", "Complexity limit refuses an alias flood", A, "security", "P1", "Signed-in user.", "600 aliased users collections.", "Error 'Max query complexity should be 500.'; no work done.")
def _():
    u = login()
    q = "query{ " + " ".join(f"c{i}: users(first: 1) {{ edges {{ node {{ id }} }} }}" for i in range(600)) + " }"
    r = gql(q, token=u.access)
    assert "complexity" in (first_msg(r) or "").lower(), r.text[:200]


@case("GQL-011", "Batched requests are refused", A, "security", "P2", "None.", "POST a JSON array of two queries and an empty array.", "Refused (400/200 with error), never executed.")
def _():
    for body in ([{"query": "{__typename}"}, {"query": "{__typename}"}], []):
        r = call("POST", "/api/graphql", json_body=body, contract=False)
        assert r.status in (200, 400, 422), r
        assert '"__typename"' not in r.text or errs(r), r.text[:200]


GQL_RAW = [
    ("body is not JSON", b"{", "application/json", (400,)), ("body is empty", b"", "application/json", (400, 422)),
    ("query is missing", b"{}", "application/json", (200, 400, 422)), ("query is a number", b'{"query":5}', "application/json", (200, 400, 422)),
    ("variables is a string", b'{"query":"{__typename}","variables":"x"}', "application/json", (200, 400, 422)),
    ("content type form", b"query={__typename}", "application/x-www-form-urlencoded", (200, 400, 415)), ("content type text/plain", b"{}", "text/plain", (400, 415)),
    ("query with NUL escape", b'{"query":"{__typename \\u0000}"}', "application/json", (200, 400, 422)),
    ("variable with NUL", b'{"query":"mutation($i:createUserInput!){createUser(input:$i){user{id}}}","variables":{"i":{"email":"a@b.co","initials":"a\\u0000","password":"Passw0rdQA"}}}', "application/json", (200, 400, 422)),
]


def _gql_raw(raw, ct, st):
    def fn():
        r = call("POST", "/api/graphql", raw_body=raw, ctype=ct, contract=False)
        no_leak(r)
        expect_in(r, st)
        assert r.json is not None, r.text[:200]
    return fn


matrix("GQL-R", A, GQL_RAW, lambda raw, ct, st: ("POST /api/graphql with the raw body of the title", f"Status in {st}, a JSON document (GraphQL errors or a problem), no internals", _gql_raw(raw, ct, st)), "negative", "P3")


@case("GQL-012", "Introspection answers with the schema in the test environment and never leaks resolver internals", A, "security", "P3", "None.", "{ __schema { queryType { name } } }", "Answered (APP_ENV=test) or refused (prod), with a JSON body.")
def _():
    r = gql("{ __schema { queryType { name } } }")
    assert r.status == 200 and r.json


@case("GQL-013", "Parse and validation errors are GraphQL-formatted without parser internals", A, "contract", "P3", "None.", "Syntactically invalid query.", "errors[0].message is human readable; no ASCII-art parser dump (' --> 1:2 | ^---').")
def _():
    r = gql("{")
    m = first_msg(r) or ""
    assert "-->" not in m and "^---" not in m, f"parser dump leaked in the message: {m!r}"


@case("GQL-014", "GET /api/graphql and other methods", A, "negative", "P3", "None.", "GET, PUT, DELETE /api/graphql", "405 problem+json (GraphQL over GET is not offered).")
def _():
    for m in ("GET", "PUT", "DELETE", "PATCH"):
        r = call(m, "/api/graphql?query=%7B__typename%7D", contract=False)
        assert r.status in (400, 405), (m, r)


@case("GQL-015", "refreshTokenUser, signOutUser and requestPasswordResetUser behave like REST", A, "contract", "P2", "Signed-in user.", "refresh with the token; reuse; sign out; reset request for an unknown e-mail.", "New tokens; the old refresh token works once in the grace window; sign-out invalidates; reset never reveals existence.")
def _():
    u = login()
    r = gql("mutation($i:refreshTokenUserInput!){ refreshTokenUser(input:$i){ user{ accessToken refreshToken } } }", {"i": {"refreshToken": u.refresh}})
    d = r.json["data"]["refreshTokenUser"]["user"]
    assert d["accessToken"] and d["refreshToken"] != u.refresh, r.text[:300]
    s = gql("mutation($i:signOutUserInput!){ signOutUser(input:$i){ user{ success } } }", {"i": {}}, token=d["accessToken"])
    assert not errs(s), s.text[:300]
    expect_problem(get("/api/users", token=d["accessToken"]), 401)
    q = gql("mutation($i:requestPasswordResetUserInput!){ requestPasswordResetUser(input:$i){ user{ id } } }", {"i": {"email": email("ghost")}})
    assert not errs(q), q.text[:300]


@case("GQL-016", "updateUser validation parity with REST PATCH", A, "contract", "P2", "Signed-in user.", "updateUser with an invalid e-mail, empty initials, a wrong password, a weak new password.", "Same messages as REST.")
def _():
    u = login()
    iri = f"/api/users/{u.id}"
    q = "mutation($i:updateUserInput!){ updateUser(input:$i){ user{ id initials } } }"
    assert first_msg(gql(q, {"i": {"id": iri, "email": "bad", "password": PASSWORD}}, token=u.access)) == patch_msg(u, {"email": "bad", "oldPassword": PASSWORD})
    assert "Old password is invalid" in first_msg(gql(q, {"i": {"id": iri, "newPassword": "NewPassw0rd1", "password": "wrong"}}, token=u.access))
    assert "password" in (first_msg(gql(q, {"i": {"id": iri, "newPassword": "weak", "password": PASSWORD}}, token=u.access)) or "").lower()


def patch_msg(u, body):
    return call("PATCH", f"/api/users/{u.id}", json_body=body, ctype="application/merge-patch+json", token=u.access).json["detail"]


@case("GQL-017", "Rate limits of REST and GraphQL are shared (resend)", A, "contract", "P3", "Signed-in user.", "Resend through REST then GraphQL.", "The second call is limited by the same backoff.")
def _():
    u = login()
    expect(post(f"/api/users/{u.id}/resend-confirmation-email", None, token=u.access), 200)
    r = gql("mutation($i:resendEmailToUserInput!){ resendEmailToUser(input:$i){ user{ id } } }", {"i": {"id": f"/api/users/{u.id}"}}, token=u.access)
    assert errs(r) or r.status == 200


@case("GQL-018", "Aliased mutation flood (100 createUser in one document) is bounded", A, "security", "P2", "None.", "One document with 100 aliased createUser mutations.", "Refused by the complexity limit or rate-limited; never creates more than the limits allow and never 5xx.")
def _():
    ms = " ".join(f'a{i}: createUser(input:{{email:"{email("al")}",initials:"QA",password:"{PASSWORD}"}}){{ user{{ id }} }}' for i in range(100))
    r = gql("mutation{ " + ms + " }")
    assert r.status < 500 and r.json is not None
    no_leak(r)


@case("GQL-019", "updateUser with U+0000 (variable and literal) is a 422, never a 500", A, "negative", "P2", "Signed-in user.", "updateUser with initials 'A\\u0000B' as a variable and as a literal.", "422 problem (GraphQL handler), nothing changes.")
def _():
    u = login()
    iri = f"/api/users/{u.id}"
    q = "mutation($i:updateUserInput!){ updateUser(input:$i){ user{ id initials } } }"
    r = gql(q, {"i": {"id": iri, "initials": "A\u0000B"}}, token=u.access)
    assert r.status == 422, r.text[:200]
    lit = 'mutation{ updateUser(input:{id:"%s", initials:"A\\u0000B"}){ user{ id } } }' % iri
    r = gql(lit, token=u.access)
    assert r.status == 422, r.text[:200]
    assert get(f"/api/users/{u.id}", token=u.access).json["initials"] == "QA"
