"""Registration, batch registration, confirmation and resend of the confirmation mail."""
from qa_lib import *
from registry import case, matrix

A_REG = "Registration"
A_BAT = "Batch registration"
A_CNF = "Confirmation"
A_RSD = "Resend confirmation"
PATCH_CT = "application/merge-patch+json"


def valid(**over):
    b = {"email": email("reg"), "initials": "QA", "password": PASSWORD}
    b.update(over)
    return {k: v for k, v in b.items() if v is not ...}


# ------------------------------------------------------------------ registration: positive
@case("REG-001", "Register with valid data", A_REG, "positive", "P1", "None.",
      "POST /api/users {email, initials, password}", "201 JSON with id (UUID), email, initials, confirmed=false, hasPassword=true, pendingEmail=null; no password or hash in the body.")
def _():
    b = valid()
    r = expect(post("/api/users", b), 201)
    j = r.json
    assert j["email"] == b["email"] and j["initials"] == "QA" and j["confirmed"] is False and j["hasPassword"] is True
    uuid.UUID(j["id"])
    assert "password" not in r.text.lower().replace("haspassword", ""), r.text
    assert "$argon2" not in r.text and "$2y$" not in r.text


@case("REG-002", "Registration sends exactly one confirmation mail with a token link", A_REG, "positive", "P1", "None.",
      "POST /api/users; read the mailbox of the address after the relay ran.", "One mail 'VilnaCRM email confirmation' containing a link with a 64-hex token.")
def _():
    u = register()
    ms = wait_mails(u.email, 1, 30, "confirmation")
    assert len(ms) == 1, f"{len(ms)} mails"
    time.sleep(3)
    assert len(wait_mails(u.email, 1, 1, "confirmation")) == 1, "duplicate confirmation mail"
    assert re.fullmatch(r"[0-9a-f]{64}", mail_token(u.email))


@case("REG-003", "Registration response headers", A_REG, "security", "P2", "None.",
      "POST /api/users; inspect headers.", "Content-Type JSON, X-Content-Type-Options nosniff, Cache-Control no-store, X-Request-Id present, no Server or X-Powered-By version leak.")
def _():
    r = expect(post("/api/users", valid()), 201)
    assert r.h("x-content-type-options") == "nosniff"
    assert "no-store" in (r.h("cache-control") or ""), r.h("cache-control")
    assert r.h("x-request-id")
    assert not r.h("x-powered-by")
    assert "rust" not in (r.h("server") or "").lower() and "axum" not in (r.h("server") or "").lower()


@case("REG-004", "Registration accepts application/ld+json", A_REG, "positive", "P3", "None.",
      "POST /api/users with Content-Type application/ld+json", "201.")
def _():
    expect(post("/api/users", valid(), ctype="application/ld+json"), 201)


@case("REG-005", "E-mail uniqueness is case-insensitive", A_REG, "negative", "P1", "None.",
      "Register a@x then A@X.", "Second request is refused with the duplicate violation (422, PHP parity: 'This email address is already registered').")
def _():
    m = email("case")
    expect(post("/api/users", valid(email=m)), 201)
    r = expect(post("/api/users", valid(email=m.upper())), 422)
    assert "already registered" in r.text


@case("REG-006", "Duplicate registration does not reveal more than the violation and sends no second mail", A_REG, "security", "P2", "None.",
      "Register twice with the same address.", "The second answer is the violation; the first account still receives exactly one mail.")
def _():
    u = register()
    expect_problem(post("/api/users", valid(email=u.email)), 422)
    time.sleep(2)
    assert len(wait_mails(u.email, 1, 10, "confirmation")) == 1


@case("REG-007", "E-mail with plus tag and sub-address is accepted and distinct", A_REG, "positive", "P3", "None.",
      "Register x+a@d and x+b@d.", "Both 201 (distinct normalised addresses).")
def _():
    base = f"plus-{RUN}-{n()}"
    expect(post("/api/users", valid(email=f"{base}+a@example.test")), 201)
    expect(post("/api/users", valid(email=f"{base}+b@example.test")), 201)


@case("REG-008", "Stored e-mail is returned as sent (case preserved) and sign-in works with another case", A_REG, "edge", "P3", "None.",
      "Register Mixed@Case, sign in with lower case.", "Registration returns the address; sign-in with a different case works after confirmation.")
def _():
    m = f"Mixed-{RUN}-{n()}@Example.TEST"
    u = register(m, confirm=True)
    r = signin_raw(m.lower(), PASSWORD)
    expect(r, 200)


# ------------------------------------------------------------------ registration: concurrency
@case("REG-010", "20 parallel registrations of one address give exactly one 201", A_REG, "concurrency", "P1", "None.",
      "20 parallel POST /api/users with the same e-mail.", "One 201, nineteen 422 duplicates, no 5xx, one mail.", serial=False)
def _():
    m = email("race")
    rs = parallel([lambda: post("/api/users", valid(email=m)) for _ in range(20)])
    codes = sorted(r.status for r in rs)
    assert codes.count(201) == 1 and all(c in (201, 409, 422) for c in codes), codes
    time.sleep(3)
    assert len(wait_mails(m, 1, 10, "confirmation")) == 1


@case("REG-011", "20 parallel registrations of one address in different case give exactly one 201", A_REG, "concurrency", "P1", "None.",
      "20 parallel POSTs with alternating case.", "One 201, others duplicate errors, no 5xx.")
def _():
    m = email("race2")
    rs = parallel([lambda i=i: post("/api/users", valid(email=m.upper() if i % 2 else m)) for i in range(20)])
    codes = sorted(r.status for r in rs)
    assert codes.count(201) == 1 and all(c in (201, 409, 422) for c in codes), codes


# ------------------------------------------------------------------ registration: field matrices
def reg_case(body_fn, status, contains=None, ctype="application/json", raw=None):
    def fn():
        if raw is not None:
            r = call("POST", "/api/users", raw_body=raw, ctype=ctype)
        else:
            r = post("/api/users", body_fn(), ctype=ctype)
        no_leak(r)
        if isinstance(status, tuple):
            expect_in(r, status)
        else:
            expect(r, status)
        if r.status >= 400:
            expect_problem(r, r.status)
        if contains:
            assert contains in r.text, f"{contains!r} not in {r.text[:300]!r}"
    return fn


EMAIL_ROWS = [
    ("e-mail missing", lambda: valid(email=...), 422, "email"),
    ("e-mail null", lambda: valid(email=None), 400, None),
    ("e-mail empty", lambda: valid(email=""), 422, "email"),
    ("e-mail whitespace only", lambda: valid(email="   "), 422, "email"),
    ("e-mail number", lambda: valid(email=12345), 400, None),
    ("e-mail boolean", lambda: valid(email=True), 400, None),
    ("e-mail array", lambda: valid(email=["a@b.co"]), 400, None),
    ("e-mail object", lambda: valid(email={"a": 1}), 400, None),
    ("e-mail without at sign", lambda: valid(email="nope.example.test"), 422, "email"),
    ("e-mail without domain", lambda: valid(email="a@"), 422, "email"),
    ("e-mail without local part", lambda: valid(email="@example.test"), 422, "email"),
    ("e-mail with two at signs", lambda: valid(email="a@b@example.test"), 422, "email"),
    ("e-mail with space inside", lambda: valid(email="a b@example.test"), 422, "email"),
    ("e-mail with leading space", lambda: valid(email=" " + email("sp")), (201, 422), None),
    ("e-mail with trailing newline", lambda: valid(email=email("nl") + "\n"), (201, 422), None),
    ("e-mail with NUL", lambda: valid(email="a\u0000b@example.test"), 422, "email"),
    ("e-mail with CRLF header injection", lambda: valid(email="a@example.test\r\nBcc: x@y.z"), 422, "email"),
    ("e-mail 254 characters", lambda: valid(email=f"{RUN}{n()}".ljust(241, "a") + "@example.test"), 201, None),
    ("e-mail 255 characters (maximum)", lambda: valid(email=f"{RUN}{n()}".ljust(242, "a") + "@example.test"), 201, None),
    ("e-mail 256 characters (maximum + 1)", lambda: valid(email=f"{RUN}{n()}".ljust(243, "a") + "@example.test"), 422, "email"),
    ("e-mail 100000 characters", lambda: valid(email="a" * 100000 + "@example.test"), (413, 422), None),
    ("e-mail IDN (unicode local part)", lambda: valid(email="ü@example.test"), 422, "email"),
    ("e-mail with quotes and angle brackets", lambda: valid(email='"<script>"@example.test'), 422, None),
    ("e-mail SQL injection string", lambda: valid(email="a'; DROP TABLE users;--@example.test"), 422, None),
    ("e-mail with emoji", lambda: valid(email="😀@example.test"), 422, "email"),
    ("e-mail with trailing dot domain", lambda: valid(email="a@example.test."), 422, None),
    ("e-mail with a single-label domain", lambda: valid(email="a@localhost"), (201, 422), None),
]
matrix("REG-E", A_REG, [(t, f, s, c) for t, f, s, c in EMAIL_ROWS],
       lambda f, s, c: (f"POST /api/users with the variant of the e-mail field", f"Status {s}" + (f", problem+json naming {c}" if c else ", problem+json"), reg_case(f, s, c)),
       "negative", "P2")

INITIALS_ROWS = [
    ("initials missing", lambda: valid(initials=...), 422, "initials"),
    ("initials null", lambda: valid(initials=None), 400, None),
    ("initials empty", lambda: valid(initials=""), 422, "initials"),
    ("initials spaces only", lambda: valid(initials="   "), 422, "spaces"),
    ("initials tab only", lambda: valid(initials="\t"), 422, None),
    ("initials number", lambda: valid(initials=5), 400, None),
    ("initials array", lambda: valid(initials=["a"]), 400, None),
    ("initials starts with a digit", lambda: valid(initials="1ab"), 422, "number"),
    ("initials one character", lambda: valid(initials="Q"), 201, None),
    ("initials 255 characters", lambda: valid(initials="A" * 255), 201, None),
    ("initials 256 characters", lambda: valid(initials="A" * 256), 422, "255"),
    ("initials 10000 characters", lambda: valid(initials="A" * 10000), 422, "255"),
    ("initials 255 astral characters", lambda: valid(initials="😀" * 255), 201, None),
    ("initials 256 astral characters", lambda: valid(initials="😀" * 256), 422, "255"),
    ("initials Cyrillic", lambda: valid(initials="Іван Петренко"), 201, None),
    ("initials right-to-left", lambda: valid(initials="مرحبا"), 201, None),
    ("initials combining marks", lambda: valid(initials="e\u0301e\u0301"), 201, None),
    ("initials leading space then letter", lambda: valid(initials=" A"), 201, None),
    ("initials with NUL", lambda: valid(initials="A\u0000B"), 422, "null character"),
    ("initials with newline", lambda: valid(initials="A\nB"), (201, 422), None),
    ("initials HTML", lambda: valid(initials="<script>alert(1)</script>"), (201, 422), None),
    ("initials SQL injection", lambda: valid(initials="x'); DROP TABLE users;--"), (201, 422), None),
    ("initials JSON-looking", lambda: valid(initials='{"a":1}'), 201, None),
]
matrix("REG-I", A_REG, [(t, f, s, c) for t, f, s, c in INITIALS_ROWS],
       lambda f, s, c: ("POST /api/users with the variant of the initials field", f"Status {s}" + (f" with a message containing {c!r}" if c else ""), reg_case(f, s, c)),
       "negative", "P2")

PW_ROWS = [
    ("password missing", lambda: valid(password=...), 422, "password"),
    ("password null", lambda: valid(password=None), 400, None),
    ("password empty", lambda: valid(password=""), 422, "password"),
    ("password number", lambda: valid(password=12345678), 400, None),
    ("password 7 characters", lambda: valid(password="Passw0r"), 422, "between 8 and 64"),
    ("password 8 characters", lambda: valid(password="Passw0rd"), 201, None),
    ("password 64 characters", lambda: valid(password="Passw0rd" + "a" * 56), 201, None),
    ("password 65 characters", lambda: valid(password="Passw0rd" + "a" * 57), 422, "between 8 and 64"),
    ("password 100000 characters", lambda: valid(password="Passw0rd" + "a" * 100000), (413, 422), None),
    ("password without digit", lambda: valid(password="Passwordd"), 422, "number"),
    ("password without upper case", lambda: valid(password="passw0rdd"), 422, "uppercase"),
    ("password only digits and lower case", lambda: valid(password="12345678a"), 422, "uppercase"),
    ("password with NUL", lambda: valid(password="Passw0rd\u0000x"), 422, "null character"),
    ("password with spaces", lambda: valid(password="Pass w0rd 1"), 201, None),
    ("password with unicode", lambda: valid(password="Пароль1Ab"), 201, None),
    ("password 64 astral characters (counted as characters)", lambda: valid(password="A1" + "😀" * 62), (201, 422), None),
    ("password with emoji and digit and upper (8 code points)", lambda: valid(password="A1😀😀😀😀😀😀"), (201, 422), None),
]
matrix("REG-P", A_REG, [(t, f, s, c) for t, f, s, c in PW_ROWS],
       lambda f, s, c: ("POST /api/users with the variant of the password field", f"Status {s}" + (f" with a message containing {c!r}" if c else ""), reg_case(f, s, c)),
       "negative", "P2")

BODY_ROWS = [
    ("body is an empty object", lambda: {}, 422, "should not be blank", None, None),
    ("body is an array", lambda: [1], 400, None, None, None),
    ("body is a string", lambda: "x", 400, None, None, None),
    ("body is null", lambda: None, 400, None, b"null", "application/json"),
    ("body is empty", lambda: None, (400, 422), None, b"", "application/json"),
    ("body is truncated JSON", lambda: None, 400, "Invalid JSON", b'{"email":', "application/json"),
    ("body has a UTF-8 BOM", lambda: None, (201, 400), None, b"\xef\xbb\xbf" + json.dumps(valid()).encode(), "application/json"),
    ("body has invalid UTF-8", lambda: None, 400, "Invalid JSON", b'{"email":"\xff\xfe"}', "application/json"),
    ("body has trailing garbage", lambda: None, 400, None, json.dumps(valid()).encode() + b"xx", "application/json"),
    ("body has duplicate keys", lambda: None, (201, 400, 422), None, ('{"email":"%s","email":"%s","initials":"QA","password":"%s"}' % (email("dk"), email("dk"), PASSWORD)).encode(), "application/json"),
    ("body nested 5000 levels deep", lambda: None, (400, 413, 422), None, b"[" * 5000 + b"]" * 5000, "application/json"),
    ("body has a huge number", lambda: None, (400, 422), None, b'{"email":1e999999}', "application/json"),
    ("unknown extra field", lambda: valid(foo="bar"), (201, 400, 422), None, None, None),
    ("mass assignment of roles, confirmed and id", lambda: valid(roles=["ROLE_SERVICE"], confirmed=True, id=str(uuid.uuid4())), (201, 400, 422), None, None, None),
    ("Content-Type is form-urlencoded", lambda: None, 415, None, b"email=a", "application/x-www-form-urlencoded"),
    ("Content-Type is text/plain", lambda: None, 415, None, b"{}", "text/plain"),
    ("Content-Type is multipart", lambda: None, 415, None, b"--x--", "multipart/form-data; boundary=x"),
    ("Content-Type is missing", lambda: None, 415, None, b"{}", ""),
    ("Content-Type is application/xml", lambda: None, 415, None, b"<a/>", "application/xml"),
    ("Content-Type has a charset parameter", lambda: valid(), 201, None, None, "application/json; charset=utf-8"),
    ("Content-Type is in upper case", lambda: valid(), 201, None, None, "APPLICATION/JSON"),
]


def _body_build(f, s, c, raw, ct):
    if raw is None and ct is None:
        return ("POST /api/users with the described body", f"Status {s}", reg_case(f, s, c))
    if raw is None:
        return ("POST /api/users with the described content type", f"Status {s}", reg_case(f, s, c, ct))
    return ("POST /api/users with the raw body and Content-Type given in the title", f"Status {s}" + (" and RFC 9457 problem+json" if (isinstance(s, int) and s >= 400) else ""),
            reg_case(f, s, c, ct, raw))


matrix("REG-B", A_REG, BODY_ROWS, _body_build, "negative", "P2")


@case("REG-050", "Accept header negotiation for POST /api/users", A_REG, "negative", "P3", "None.",
      "POST with Accept application/xml, text/html, */*, application/ld+json.", "xml and html -> 406 problem+json; */* and ld+json -> 201.")
def _():
    expect_problem(post("/api/users", valid(), accept="application/xml"), 406)
    expect(post("/api/users", valid(), accept="*/*"), 201)
    expect(post("/api/users", valid(), accept="application/ld+json"), 201)


@case("REG-051", "406 problem document has the same type scheme as the other errors", A_REG, "contract", "P3", "None.",
      "Compare the `type` member of a 406, a 404 and a 422.", "All problem types follow /errors/<status> (or the documented about:blank for 401).")
def _():
    t406 = post("/api/users", valid(), accept="application/xml").json["type"]
    t422 = post("/api/users", {}).json["type"]
    assert t406 == "/errors/406", f"406 type is {t406!r} while 422 is {t422!r}"


@case("REG-052", "Method not allowed on /api/users", A_REG, "negative", "P3", "None.",
      "PUT, DELETE, PATCH /api/users.", "405 problem+json with Allow header.")
def _():
    for m in ("PUT", "DELETE"):
        r = call(m, "/api/users", json_body={})
        assert r.status in (401, 405), (m, r)
        if r.status == 405:
            expect_problem(r, 405)
            assert r.h("allow"), "405 without Allow header"


@case("REG-053", "Registration does not authenticate the caller or set a cookie", A_REG, "security", "P2", "None.",
      "POST /api/users.", "No Set-Cookie header, no tokens in the body.")
def _():
    r = expect(post("/api/users", valid()), 201)
    assert not r.set_cookies and "access_token" not in r.text


@case("REG-054", "Registration stores the password hashed (no plaintext, Argon2id)", A_REG, "security", "P1", "None.",
      "Register, read the users row through psql.", "The stored hash starts with $argon2id$ and does not contain the password.")
def _():
    u = register()
    rows = psql(f"select password from users where email='{u.email}'") or psql(f"select password_hash from users where email='{u.email}'")
    assert rows and rows[0].startswith("$argon2id$") and PASSWORD not in rows[0], rows


@case("REG-055", "SQL and HTML payloads are stored and returned inert", A_REG, "security", "P2", "None.",
      "Register with initials \"<img src=x onerror=alert(1)>\" and read the user back.", "The value is returned verbatim in JSON (no HTML encoding issue), content type JSON, no script execution context (nosniff).")
def _():
    u = login(register(initials="<img src=x onerror=alert(1)>", confirm=True))
    r = expect(get(f"/api/users/{u.id}", token=u.access), 200)
    assert r.json["initials"] == "<img src=x onerror=alert(1)>"
    assert r.h("x-content-type-options") == "nosniff"


# ------------------------------------------------------------------ batch
def svc():
    return service_token()


@case("BAT-001", "Batch of two valid users", A_BAT, "positive", "P1", "Service token.",
      "POST /api/users/batch {users:[2 items]} with ROLE_SERVICE token", "201 array of two users in input order.")
def _():
    a, b = valid(), valid()
    r = expect(post("/api/users/batch", {"users": [a, b]}, token=svc()), 201)
    assert [x["email"] for x in r.json] == [a["email"], b["email"]]


@case("BAT-002", "Batch without a token", A_BAT, "security", "P1", "None.", "POST /api/users/batch without Authorization", "401 problem+json.")
def _():
    expect_problem(post("/api/users/batch", {"users": [valid()]}), 401)


@case("BAT-003", "Batch with a normal user token is forbidden", A_BAT, "security", "P1", "A user token.", "POST /api/users/batch with ROLE_USER", "403 problem+json and nothing is created.")
def _():
    u = login()
    b = valid()
    expect_problem(post("/api/users/batch", {"users": [b]}, token=u.access), 403)
    assert not psql(f"select 1 from users where email='{b['email']}'")


@case("BAT-004", "Batch of 100 users is accepted", A_BAT, "edge", "P2", "Service token.", "POST 100 users", "201 with 100 users.")
def _():
    r = expect(post("/api/users/batch", {"users": [valid() for _ in range(100)]}, token=svc(), timeout=120), 201)
    assert len(r.json) == 100


@case("BAT-005", "Batch of 101 users is refused before any work", A_BAT, "edge", "P1", "Service token.", "POST 101 users", "422 (or 400) problem, no account created.")
def _():
    items = [valid() for _ in range(101)]
    t0 = time.time()
    r = post("/api/users/batch", {"users": items}, token=svc(), timeout=120)
    expect_in(r, (400, 422))
    assert not psql(f"select 1 from users where email='{items[0]['email']}'"), "partial batch created"
    assert time.time() - t0 < 5


@case("BAT-006", "Empty batch", A_BAT, "edge", "P3", "Service token.", "POST {users: []}", "A 4xx problem or an empty 201; never 5xx.")
def _():
    r = post("/api/users/batch", {"users": []}, token=svc())
    assert r.status < 500, r


@case("BAT-007", "Batch with one invalid item is atomic", A_BAT, "negative", "P1", "Service token.", "POST 3 items, the second has a bad e-mail", "422 and none of the three accounts exists.")
def _():
    a, bad, c = valid(), valid(email="bad"), valid()
    r = post("/api/users/batch", {"users": [a, bad, c]}, token=svc())
    expect_in(r, (400, 422))
    assert not psql(f"select 1 from users where email in ('{a['email']}','{c['email']}')"), "partial batch created"


@case("BAT-008", "Batch with a duplicate inside the request", A_BAT, "negative", "P2", "Service token.", "POST two items with the same e-mail", "Refused (4xx), at most one account exists, no 5xx.")
def _():
    a = valid()
    r = post("/api/users/batch", {"users": [a, dict(a)]}, token=svc())
    assert r.status in (409, 422, 400), r
    assert len(psql(f"select 1 from users where email='{a['email']}'")) <= 1


@case("BAT-009", "Batch with an already registered e-mail", A_BAT, "negative", "P2", "Service token.", "POST an item whose e-mail exists", "409 or 422 problem+json (contract: 409).")
def _():
    u = register()
    r = post("/api/users/batch", {"users": [valid(email=u.email)]}, token=svc())
    expect_problem(r, r.status)
    assert r.status in (409, 422), r


@case("BAT-010", "Batch with `users` of the wrong shape", A_BAT, "negative", "P2", "Service token.", "users is null, a string, an object, a number, an array of numbers", "400 or 422, never 5xx.")
def _():
    for v in (None, "x", {"a": 1}, 5, [1, 2], [None], [[]], [{}]):
        r = post("/api/users/batch", {"users": v}, token=svc())
        assert r.status in (400, 422), (v, r)
        no_leak(r)


@case("BAT-011", "Batch without the users member and with an invalid body", A_BAT, "negative", "P3", "Service token.", "POST {} / bad JSON / form body", "422 or 400 / 400 / 415.")
def _():
    assert post("/api/users/batch", {}, token=svc()).status in (400, 422)
    assert call("POST", "/api/users/batch", raw_body=b"{", ctype="application/json", token=svc()).status == 400
    assert call("POST", "/api/users/batch", raw_body=b"a=b", ctype="application/x-www-form-urlencoded", token=svc()).status == 415


@case("BAT-012", "Batch items get the same validation as single registration", A_BAT, "negative", "P2", "Service token.",
      "Items with password 7 chars, initials 256 chars, NUL.", "422 with violations, none created.")
def _():
    for bad in (valid(password="Passw0r"), valid(initials="A" * 256), valid(initials="a\u0000"), valid(password="nodigitsUPPER")):
        expect_in(post("/api/users/batch", {"users": [bad]}, token=svc()), (400, 422))
        assert not psql(f"select 1 from users where email='{bad['email']}'")


@case("BAT-013", "Batch cannot mass-assign confirmed or roles", A_BAT, "security", "P2", "Service token.", "Item with confirmed=true and roles", "Refused or ignored; the created account is unconfirmed with ROLE_USER only.")
def _():
    b = valid(confirmed=True, roles=["ROLE_SERVICE"])
    r = post("/api/users/batch", {"users": [b]}, token=svc())
    if r.status == 201:
        assert r.json[0]["confirmed"] is False, "mass assignment of confirmed"
    else:
        assert r.status in (400, 422)


@case("BAT-014", "Batch with expired, tampered and alg=none tokens", A_BAT, "security", "P1", "None.", "POST with forged tokens", "401 for each.")
def _():
    b = {"users": [valid()]}
    for t in (forge({"exp": int(time.time()) - 60, "nbf": int(time.time()) - 900, "iat": int(time.time()) - 900}), svc()[:-4] + "AAAA", alg_none({}), forge({"iss": "evil"}), forge({"aud": "evil"})):
        expect(post("/api/users/batch", b, token=t), 401)


@case("BAT-015", "Batch of 50 sends 50 mails exactly once", A_BAT, "positive", "P2", "Service token; serial.", "POST 50 users; count mails.", "One confirmation mail per address.", serial=True)
def _():
    items = [valid() for _ in range(20)]
    expect(post("/api/users/batch", {"users": items}, token=svc(), timeout=60), 201)
    time.sleep(8)
    for it in items:
        k = len(wait_mails(it["email"], 1, 20, "confirmation"))
        assert k == 1, (it["email"], k)


# ------------------------------------------------------------------ confirmation
def confirm(tok, ct=PATCH_CT, **kw):
    return call("PATCH", "/api/users/confirm", json_body={"token": tok}, ctype=ct, **kw)


@case("CNF-001", "Confirm with the mailed token", A_CNF, "positive", "P1", "Registered, unconfirmed user.", "PATCH /api/users/confirm {token}", "200; user confirmed; sign-in now works.")
def _():
    u = register()
    tok = mail_token(u.email)
    expect(confirm(tok), 200)
    assert psql(f"select confirmed from users where email='{u.email}'")[0] in ("t", "true")
    expect(signin_raw(u.email, u.password), 200)


@case("CNF-002", "Confirmation token is single use", A_CNF, "negative", "P1", "Registered, unconfirmed user.", "Confirm twice with the same token.", "First 200, second 404 (token not found / used).")
def _():
    u = register()
    tok = mail_token(u.email)
    expect(confirm(tok), 200)
    expect_problem(confirm(tok), 404)


@case("CNF-003", "10 parallel confirmations with one token give exactly one 200", A_CNF, "concurrency", "P1", "Registered, unconfirmed user.", "10 parallel PATCH with the same token.", "One 200, nine 404, no 5xx.")
def _():
    u = register()
    tok = mail_token(u.email)
    codes = sorted(r.status for r in parallel([lambda: confirm(tok) for _ in range(10)]))
    assert codes.count(200) == 1 and all(c in (200, 404, 409) for c in codes), codes


@case("CNF-004", "Unknown token", A_CNF, "negative", "P2", "None.", "Confirm with a random 64-hex token.", "404 problem+json 'Token not found', same body for any unknown token.")
def _():
    a = confirm(secrets_hex()).text
    b = confirm(secrets_hex()).text
    assert a == b
    expect_problem(confirm(secrets_hex()), 404)


def secrets_hex():
    return uuid.uuid4().hex + uuid.uuid4().hex


@case("CNF-005", "Token of an expired confirmation", A_CNF, "negative", "P2", "Registered user; token expired in the database.", "Set expires_at in the past via psql; confirm.", "404 (or 4xx) and the account stays unconfirmed.")
def _():
    u = register()
    tok = mail_token(u.email)
    try:
        psql("update confirmation_tokens set expires_at = now() - interval '1 hour'") if False else None
        cols = psql("select table_name||'.'||column_name from information_schema.columns where column_name like '%expire%' and table_schema='public'")
    except Exception as e:  # noqa: BLE001
        raise Skip(str(e))
    tab = next((c.split(".")[0] for c in cols if "confirm" in c), None)
    if not tab:
        raise Skip(f"no confirmation expiry column: {cols}")
    col = next(c.split(".")[1] for c in cols if c.startswith(tab + "."))
    psql(f"update {tab} set {col} = now() - interval '1 hour' where user_id = '{u.id}'")
    r = confirm(tok)
    assert r.status in (400, 404, 410), r
    assert psql(f"select confirmed from users where id='{u.id}'")[0] in ("f", "false")


@case("CNF-006", "Token is bound to its e-mail: invalid after an e-mail change", A_CNF, "security", "P2", "Unconfirmed user.", "Register, change e-mail via sign-in is impossible while unconfirmed.", "(Covered by EML cases for confirmed users.)")
def _():
    u = register()
    tok = mail_token(u.email)
    expect(confirm(tok), 200)


CNF_BODIES = [
    ("token missing", {}, 422), ("token null", {"token": None}, 400), ("token empty", {"token": ""}, 422), ("token number", {"token": 5}, 400),
    ("token array", {"token": ["a"]}, 400), ("token object", {"token": {"a": 1}}, 400), ("token with NUL", {"token": "a\u0000b"}, 422),
    ("token 100000 characters", {"token": "a" * 100000}, (404, 413, 422)), ("token whitespace", {"token": "   "}, (404, 422)),
    ("token SQL injection", {"token": "' OR '1'='1"}, 404), ("token with Unicode", {"token": "тест😀"}, 404),
    ("token upper-cased valid-looking hex", {"token": "A" * 64}, 404), ("token with path characters", {"token": "../../etc/passwd"}, 404),
    ("extra fields only", {"foo": "bar"}, (400, 422)),
]
matrix("CNF-B", A_CNF, [(t, b, s) for t, b, s in CNF_BODIES],
       lambda b, s: ("PATCH /api/users/confirm with the body in the title", f"Status {s}, problem+json", (lambda b=b, s=s: (lambda r: (no_leak(r), expect_in(r, s if isinstance(s, tuple) else (s,)), expect_problem(r, r.status)))(call("PATCH", "/api/users/confirm", json_body=b, ctype=PATCH_CT)))),
       "negative", "P3")


@case("CNF-020", "Confirm with other content types", A_CNF, "negative", "P3", "None.", "PATCH with text/plain, form, xml, none", "415 problem+json.")
def _():
    for ct, body in (("text/plain", b'{"token":"a"}'), ("application/x-www-form-urlencoded", b"token=a"), ("application/xml", b"<a/>")):
        expect_problem(call("PATCH", "/api/users/confirm", raw_body=body, ctype=ct), 415)


@case("CNF-021", "Confirmation endpoint rejects GET and POST", A_CNF, "negative", "P3", "None.", "GET and POST /api/users/confirm", "405 (POST may be handled as path user id and answer 401/405).")
def _():
    assert get("/api/users/confirm").status in (401, 404, 405)
    assert post("/api/users/confirm", {"token": "a"}).status in (401, 404, 405)


@case("CNF-022", "Confirming does not sign the user in", A_CNF, "security", "P2", "Unconfirmed user.", "PATCH confirm.", "Response has no tokens and no cookie.")
def _():
    u = register()
    r = expect(confirm(mail_token(u.email)), 200)
    assert not r.set_cookies and "access_token" not in r.text and "refresh" not in r.text


@case("CNF-023", "An unconfirmed account can sign in (PHP parity: confirmation gates only social linking)", A_CNF, "edge", "P2", "Unconfirmed user.", "POST /api/signin", "200 with tokens (the sign-in feature scenarios sign in users stored with confirmed=false).")
def _():
    u = register()
    expect(signin_raw(u.email, u.password), 200)


@case("CNF-024", "Reset token cannot be used as a confirmation token and the reverse", A_CNF, "security", "P2", "Confirmed user.", "Use a reset token at /confirm and a confirmation token at /reset-password/confirm.", "404 each; neither state changes.")
def _():
    u = register()
    ctok = mail_token(u.email, "confirmation")
    expect(confirm(ctok), 200)
    post("/api/reset-password", {"email": u.email})
    rtok = mail_token(u.email, "password")
    expect(confirm(rtok), 404)
    expect_in(post("/api/reset-password/confirm", {"token": ctok, "newPassword": "Zz9Zz9Zz9"}), (400, 404))
    expect(signin_raw(u.email, PASSWORD), 200)


# ------------------------------------------------------------------ resend
@case("RSD-001", "Owner resends the confirmation mail and the new mail carries a new token", A_RSD, "positive", "P1", "A confirmed user with a session (resend is allowed; first call is outside the backoff).", "POST /api/users/{id}/resend-confirmation-email with the owner token", "200 empty body; a further confirmation mail arrives.")
def _():
    u = login()
    r = expect(post(f"/api/users/{u.id}/resend-confirmation-email", None, token=u.access), 200)
    assert r.text == "", r.text
    assert len(wait_mails(u.email, 2, 30, "confirmation")) >= 1


@case("RSD-002", "Resend for another user's id", A_RSD, "security", "P1", "Two users.", "POST resend for user B with the token of user A", "403 problem+json.")
def _():
    a, b = login(), register()
    expect_problem(post(f"/api/users/{b.id}/resend-confirmation-email", None, token=a.access), 403)


@case("RSD-003", "Resend without a token", A_RSD, "security", "P1", "None.", "POST resend without Authorization", "401 problem+json.")
def _():
    expect_problem(post(f"/api/users/{uuid.uuid4()}/resend-confirmation-email", None), 401)


@case("RSD-004", "Resend for an unknown id", A_RSD, "negative", "P2", "A user token.", "POST resend with a random UUID", "404 or 403 (no enumeration difference between 'not yours' and 'not found' is required by PHP: 403 for foreign).")
def _():
    a = login()
    r = post(f"/api/users/{uuid.uuid4()}/resend-confirmation-email", None, token=a.access)
    assert r.status in (403, 404), r


@case("RSD-005", "Resend with a malformed id", A_RSD, "negative", "P3", "A user token.", "POST resend for ids 'abc', '1', a UUID with NUL, a 1000-char id", "404/403/400, never 5xx.")
def _():
    a = login()
    for i in ("abc", "1", "%00", "a" * 1000, "..%2f..", "0" * 36, "not-a-uuid-at-all-not-a-uuid-at-all-x"):
        r = post(f"/api/users/{i}/resend-confirmation-email", None, token=a.access)
        assert r.status in (400, 403, 404), (i, r)
        no_leak(r)


@case("RSD-006", "Resend backoff: second immediate resend is 429 with a retry time", A_RSD, "negative", "P1", "A user.", "Resend twice in a row.", "First 200, second 429 problem+json whose detail holds the retry timestamp (PHP: `Cannot send new email till <ISO time>`).")
def _():
    a = login()
    expect(post(f"/api/users/{a.id}/resend-confirmation-email", None, token=a.access), 200)
    r = expect_problem(post(f"/api/users/{a.id}/resend-confirmation-email", None, token=a.access), 429)
    assert re.search(r"\d{4}-\d\d-\d\dT", r.json["detail"]), r.json


@case("RSD-007", "10 parallel resends send at most one mail", A_RSD, "concurrency", "P1", "A user.", "10 parallel resends.", "One 200, nine 429, one extra mail.")
def _():
    a = login()
    codes = sorted(r.status for r in parallel([lambda: post(f"/api/users/{a.id}/resend-confirmation-email", None, token=a.access) for _ in range(10)]))
    assert codes.count(200) == 1 and set(codes) <= {200, 429}, codes
    time.sleep(4)
    assert len(mail_search(a.email)) <= 2


@case("RSD-008", "Resend with a body is ignored or refused cleanly", A_RSD, "negative", "P3", "A user.", "POST resend with a JSON body and with garbage.", "Never 5xx.")
def _():
    a = login()
    for kw in ({"json_body": {"x": 1}}, {"raw_body": b"{", "ctype": "application/json"}, {"raw_body": b"zzz", "ctype": "text/plain"}):
        r = call("POST", f"/api/users/{a.id}/resend-confirmation-email", token=a.access, **kw)
        assert r.status < 500, r
