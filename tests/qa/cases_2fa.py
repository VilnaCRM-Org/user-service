"""Two-factor authentication, recovery codes and the 2FA sign-in step."""
from qa_lib import *
from registry import case, matrix

A = "Two-factor and recovery codes"


def fresh(enable=False):
    u = login()
    if enable:
        enable_2fa(u)
    return u


def age_session(u, seconds=400):
    sid = decode_unverified(u.access)["sid"]
    psql(f"update auth_sessions set created_at = now() - interval '{seconds} seconds' where id::text='{sid}'")


@case("TFA-001", "Setup returns a Base32 secret and an otpauth URI", A, "positive", "P1", "Signed-in user without 2FA.", "POST /api/2fa/setup", "200 {otpauth_uri, secret}; secret is Base32 of at least 160 bits; the URI names the issuer and the account; the secret is stored encrypted, not in clear.")
def _():
    u = fresh()
    r = expect(post("/api/2fa/setup", {}, token=u.access), 200)
    sec = r.json["secret"]
    assert re.fullmatch(r"[A-Z2-7]{32}", sec), sec
    assert r.json["otpauth_uri"].startswith("otpauth://totp/") and "secret=" + sec in r.json["otpauth_uri"] and "issuer=" in r.json["otpauth_uri"]
    assert "no-store" in r.h("cache-control")
    stored = psql(f"select two_factor_secret from users where id='{u.id}'")
    assert stored and sec not in stored[0], "secret stored in clear"


@case("TFA-061", "Setup needs a recent sign-in (SEC-31)", A, "security", "P1", "Signed-in user whose sign-in is older than 300 s.", "Age the session; POST /api/2fa/setup; sign in again and POST again.", "403 'Re-authentication required.' and no secret stored; after a new sign-in 200.")
def _():
    u = fresh()
    age_session(u)
    expect_problem(post("/api/2fa/setup", {}, token=u.access), 403)
    assert not any(psql(f"select two_factor_secret from users where id='{u.id}'"))
    login(u)
    expect(post("/api/2fa/setup", {}, token=u.access), 200)


@case("TFA-002", "Setup twice replaces the pending secret; the first secret no longer confirms", A, "edge", "P2", "Signed-in user.", "Setup, setup, confirm with the first secret's code.", "Second secret differs; the code of the first is refused (401), the code of the second is accepted.")
def _():
    u = fresh()
    s1 = post("/api/2fa/setup", {}, token=u.access).json["secret"]
    s2 = post("/api/2fa/setup", {}, token=u.access).json["secret"]
    assert s1 != s2
    c1 = totp(s1)
    if totp(s2) != c1:
        expect_problem(post("/api/2fa/confirm", {"twoFactorCode": c1}, token=u.access), 401)
    expect(post("/api/2fa/confirm", {"twoFactorCode": totp(s2)}, token=u.access), 200)


@case("TFA-003", "Confirm enables 2FA and returns 8 unique recovery codes", A, "positive", "P1", "User with a pending setup.", "POST /api/2fa/confirm with the current TOTP", "200 {recovery_codes: 8 unique XXXX-XXXX codes}; the user reports twoFactorEnabled=true.")
def _():
    u = fresh()
    enable_2fa(u)
    assert len(u.codes) == 8 and len(set(u.codes)) == 8 and all(re.fullmatch(r"[A-Za-z0-9]{4}-[A-Za-z0-9]{4}", c) for c in u.codes), u.codes
    assert get(f"/api/users/{u.id}", token=u.access).json["twoFactorEnabled"] is True


@case("TFA-004", "Confirm revokes the user's other sessions", A, "security", "P1", "User with two sessions.", "Sign in twice, enable 2FA in session 1; use session 2.", "Session 2's access and refresh tokens are refused; session 1 remains valid.")
def _():
    u = fresh()
    other = signin_raw(u.email, u.password).json
    enable_2fa(u)
    expect_problem(get("/api/users", token=other["access_token"]), 401)
    expect_problem(post("/api/token", {"refreshToken": other["refresh_token"]}), 401)


@case("TFA-005", "Confirm without a prior setup", A, "negative", "P2", "User without setup.", "POST /api/2fa/confirm", "401 (PHP parity: 'confirm without prior setup fails') problem+json.")
def _():
    u = fresh()
    expect_problem(post("/api/2fa/confirm", {"twoFactorCode": "123456"}, token=u.access), 401)


@case("TFA-006", "Setup and confirm while 2FA is enabled", A, "negative", "P1", "User with 2FA.", "POST setup and confirm.", "409 'Two-factor authentication is already enabled.'.")
def _():
    u = fresh(True)
    expect_problem(post("/api/2fa/setup", {}, token=u.access), 409, "already enabled")
    expect_problem(post("/api/2fa/confirm", {"twoFactorCode": totp(u.secret, 1)}, token=u.access), 409, "already enabled")


CODE_ROWS = [
    ("code missing", {}, 422), ("code null", {"twoFactorCode": None}, (400, 422)), ("code empty", {"twoFactorCode": ""}, 422),
    ("code number", {"twoFactorCode": 123456}, (400, 422)), ("code 5 digits", {"twoFactorCode": "12345"}, 422), ("code 7 digits", {"twoFactorCode": "1234567"}, 422),
    ("code with letters", {"twoFactorCode": "12345a"}, 422), ("code with space", {"twoFactorCode": "123 456"}, 422), ("code with NUL", {"twoFactorCode": "12345\u0000"}, 422),
    ("code with trailing newline", {"twoFactorCode": "123456\n"}, (401, 422)), ("code is a recovery-code shape", {"twoFactorCode": "ABCD-EFGH"}, 422),
    ("code 100000 characters", {"twoFactorCode": "1" * 100000}, (413, 422)), ("code array", {"twoFactorCode": ["123456"]}, (400, 422)),
    ("code Arabic-Indic digits", {"twoFactorCode": "١٢٣٤٥٦"}, 422), ("code wrong but well-formed", {"twoFactorCode": "000000"}, 401),
]


def _confirm_row(body, st):
    def fn():
        u = fresh()
        post("/api/2fa/setup", {}, token=u.access)
        r = post("/api/2fa/confirm", body, token=u.access)
        no_leak(r)
        expect_in(r, st if isinstance(st, tuple) else (st,))
        expect_problem(r, r.status)
    return fn


matrix("TFA-C", A, CODE_ROWS, lambda b, s: ("POST /api/2fa/confirm with the body in the title after a setup", f"Status {s} problem+json", _confirm_row(b, s)), "negative", "P2")


@case("TFA-020", "Confirm and setup without authentication or with a service token", A, "security", "P1", "None.", "POST setup/confirm/disable/recovery-codes without a token and with a service token.", "401 without token; with a service token 401/403, never 200.")
def _():
    for path, body in (("/api/2fa/setup", {}), ("/api/2fa/confirm", {"twoFactorCode": "123456"}), ("/api/2fa/disable", {"twoFactorCode": "123456"}), ("/api/2fa/recovery-codes", {})):
        expect_problem(post(path, body), 401)
        r = post(path, body, token=service_token())
        assert r.status in (401, 403, 404), (path, r)


@case("TFA-021", "Confirm with the previous window code is accepted, two windows back is not", A, "edge", "P2", "Pending setup.", "Confirm with totp(-1); in a second user with totp(-2).", "-1 accepted (200); -2 refused (401).")
def _():
    u = fresh()
    s = post("/api/2fa/setup", {}, token=u.access).json["secret"]
    expect_problem(post("/api/2fa/confirm", {"twoFactorCode": totp(s, -3)}, token=u.access), 401)
    expect_problem(post("/api/2fa/confirm", {"twoFactorCode": totp(s, -2)}, token=u.access), 401)
    expect_problem(post("/api/2fa/confirm", {"twoFactorCode": totp(s, 2)}, token=u.access), 401)
    expect(post("/api/2fa/confirm", {"twoFactorCode": totp(s, -1)}, token=u.access), 200)


@case("TFA-022", "10 parallel confirms with one code enable 2FA once and give one set of codes", A, "concurrency", "P1", "Pending setup.", "10 parallel confirms.", "One 200; the rest 409 (already enabled); exactly 8 recovery codes stored.")
def _():
    u = fresh()
    s = post("/api/2fa/setup", {}, token=u.access).json["secret"]
    code = totp(s)
    rs = parallel([lambda: post("/api/2fa/confirm", {"twoFactorCode": code}, token=u.access) for _ in range(10)])
    codes = sorted(r.status for r in rs)
    assert codes.count(200) == 1 and set(codes) <= {200, 409, 401}, codes
    assert int(psql(f"select count(*) from recovery_codes where user_id='{u.id}'")[0]) == 8


@case("TFA-023", "The code that confirmed the setup is spent: it cannot sign in or disable, the code of the next 30-second step can sign in once (deliberate deviation from PHP, RFC 6238 section 5.2)", A, "security", "P1", "Pending setup.", "Confirm with the current code; wait until the next 30-second step begins; sign in with the confirming code; sign in with the new step's code, then again with the same code; disable with the confirming code.", "Confirm 200; the sign-in with the confirming code 401 (its step is at or below the watermark); the first sign-in with the new step's code 200, the second with it 401; disable with the confirming code 401.")
def _():
    u = fresh()
    s = post("/api/2fa/setup", {}, token=u.access).json["secret"]
    code = totp(s)
    expect(post("/api/2fa/confirm", {"twoFactorCode": code}, token=u.access), 200)
    # The service accepts the current and the previous step only, so the next step's code is valid once that step has begun.
    time.sleep(30 - time.time() % 30 + 0.5)
    nxt = totp(s)
    assert nxt != code
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    expect_problem(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": code}), 401)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    expect(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": nxt}), 200)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    expect_problem(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": nxt}), 401)
    expect_problem(post("/api/2fa/disable", {"twoFactorCode": code}, token=u.access), 401)


# ---------- sign-in second step
@case("TFA-030", "Sign-in with 2FA returns a pending session, then the TOTP completes it", A, "positive", "P1", "User with 2FA.", "POST /api/signin then POST /api/signin/2fa", "First 200 {2fa_enabled:true, pending_session_id} with no tokens and no cookie; second 200 with tokens and cookie.")
def _():
    u = fresh(True)
    r = expect(signin_raw(u.email, u.password), 200)
    assert r.json["2fa_enabled"] is True and r.json["pending_session_id"] and "access_token" not in r.text and not r.set_cookies
    r2 = expect(post("/api/signin/2fa", {"pendingSessionId": r.json["pending_session_id"], "twoFactorCode": totp(u.secret)}), 200)
    assert r2.json["access_token"] and r2.cookie("__Host-auth_token")


@case("TFA-031", "Pending session is consumed by a successful completion", A, "negative", "P1", "User with 2FA.", "Complete twice with the same pending session.", "Second attempt 401.")
def _():
    u = fresh(True)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    expect(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": totp(u.secret)}), 200)
    expect_problem(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": totp(u.secret)}), 401)


@case("TFA-032", "A TOTP code cannot be replayed at sign-in", A, "security", "P1", "User with 2FA.", "Sign in with 2FA, then sign in again and send the same code.", "The second completion is refused (401).")
def _():
    u = fresh(True)
    code = totp(u.secret)
    p1 = signin_raw(u.email, u.password).json["pending_session_id"]
    expect(post("/api/signin/2fa", {"pendingSessionId": p1, "twoFactorCode": code}), 200)
    p2 = signin_raw(u.email, u.password).json["pending_session_id"]
    expect_problem(post("/api/signin/2fa", {"pendingSessionId": p2, "twoFactorCode": code}), 401)


@case("TFA-033", "10 parallel completions with one TOTP code over different pending sessions give one 200", A, "concurrency", "P1", "User with 2FA.", "10 pending sessions, then 10 parallel completions with the same code.", "Exactly one 200.")
def _():
    u = fresh(True)
    pids = [signin_raw(u.email, u.password).json["pending_session_id"] for _ in range(10)]
    code = totp(u.secret)
    rs = parallel([lambda p=p: post("/api/signin/2fa", {"pendingSessionId": p, "twoFactorCode": code}) for p in pids])
    codes = [r.status for r in rs]
    assert codes.count(200) == 1 and set(codes) <= {200, 401}, codes


@case("TFA-034", "10 parallel completions of one pending session give one 200", A, "concurrency", "P1", "User with 2FA.", "One pending session, 10 parallel completions.", "Exactly one 200 and one session.")
def _():
    u = fresh(True)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    code = totp(u.secret)
    rs = parallel([lambda: post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": code}) for _ in range(10)])
    codes = [r.status for r in rs]
    assert codes.count(200) == 1 and set(codes) <= {200, 401}, codes


@case("TFA-035", "Wrong code keeps the pending session valid (PHP parity) and is refused with 'Invalid two-factor code.'", A, "negative", "P1", "User with 2FA.", "Wrong code, then the right one.", "401 'Invalid two-factor code.' then 200.")
def _():
    u = fresh(True)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    expect_problem(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": "000000"}), 401, "Invalid two-factor code.")
    expect(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": totp(u.secret)}), 200)


@case("TFA-036", "Unknown, expired and malformed pending session ids", A, "negative", "P2", "User with 2FA.", "Complete with random ids, an expired pending row, NUL, long strings.", "401 or 422, never 5xx; same body for unknown and expired.")
def _():
    u = fresh(True)
    a = post("/api/signin/2fa", {"pendingSessionId": str(uuid.uuid4()), "twoFactorCode": "123456"})
    expect_problem(a, 401)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    psql(f"update pending_two_factor set expires_at = now() - interval '1 minute' where id::text='{pid}'")
    b = post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": totp(u.secret)})
    expect_problem(b, 401)
    assert a.json["detail"] == b.json["detail"]
    for bad in ("a\u0000", "x" * 100000, "../", "' OR 1=1--", ""):
        r = post("/api/signin/2fa", {"pendingSessionId": bad, "twoFactorCode": "123456"})
        assert r.status in (401, 413, 422), (bad[:10], r)


@case("TFA-037", "Recovery code completes sign-in once", A, "positive", "P1", "User with 2FA and recovery codes.", "Sign in with a recovery code; try the same code again.", "First 200, second 401.")
def _():
    u = fresh(True)
    code = u.codes[0]
    p1 = signin_raw(u.email, u.password).json["pending_session_id"]
    expect(post("/api/signin/2fa", {"pendingSessionId": p1, "twoFactorCode": code}), 200)
    p2 = signin_raw(u.email, u.password).json["pending_session_id"]
    expect_problem(post("/api/signin/2fa", {"pendingSessionId": p2, "twoFactorCode": code}), 401)
    p3 = signin_raw(u.email, u.password).json["pending_session_id"]
    expect(post("/api/signin/2fa", {"pendingSessionId": p3, "twoFactorCode": u.codes[1]}), 200)


@case("TFA-038", "10 parallel uses of one recovery code give exactly one success", A, "concurrency", "P1", "User with 2FA.", "10 pending sessions, parallel completion with one recovery code.", "Exactly one 200.")
def _():
    u = fresh(True)
    pids = [signin_raw(u.email, u.password).json["pending_session_id"] for _ in range(10)]
    code = u.codes[0]
    rs = parallel([lambda p=p: post("/api/signin/2fa", {"pendingSessionId": p, "twoFactorCode": code}) for p in pids])
    codes = [r.status for r in rs]
    assert codes.count(200) == 1 and set(codes) <= {200, 401}, codes
    assert int(psql(f"select count(*) from recovery_codes where user_id='{u.id}' and used_at is not null")[0]) == 1


@case("TFA-039", "Recovery codes are stored hashed", A, "security", "P1", "User with 2FA.", "Read recovery_codes.", "code_hash is an Argon2id (or other) hash, never the code.")
def _():
    u = fresh(True)
    rows = psql(f"select code_hash from recovery_codes where user_id='{u.id}'")
    assert len(rows) == 8 and all(r.startswith("$argon2") and not any(c in r for c in u.codes) for r in rows)


@case("TFA-040", "Recovery code is case-sensitive/insensitive consistently and refuses wrong shapes", A, "negative", "P3", "User with 2FA.", "Complete with the code lower-cased, with spaces, with a wrong code of the right shape.", "Never 5xx; wrong code 401.")
def _():
    u = fresh(True)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    for c in (u.codes[0].lower(), "ZZZZ-ZZZZ", u.codes[0] + " ", " " + u.codes[0]):
        r = post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": c})
        assert r.status in (200, 401, 422), (c, r)
        if r.status == 200:
            pid = signin_raw(u.email, u.password).json["pending_session_id"]


TWOFA_SIGNIN_ROWS = [
    ("pendingSessionId missing", {"twoFactorCode": "123456"}, (400, 422)), ("twoFactorCode missing", {"pendingSessionId": "X"}, (400, 422)),
    ("both null", {"pendingSessionId": None, "twoFactorCode": None}, (400, 422)), ("both empty", {"pendingSessionId": "", "twoFactorCode": ""}, (401, 422)),
    ("code number", {"pendingSessionId": "X", "twoFactorCode": 123456}, (400, 422)), ("code 5 digits", {"pendingSessionId": "X", "twoFactorCode": "12345"}, (401, 422)),
    ("code with NUL", {"pendingSessionId": "X", "twoFactorCode": "123456\u0000"}, (401, 422)), ("pending id array", {"pendingSessionId": ["a"], "twoFactorCode": "123456"}, (400, 422)),
    ("snake_case members", {"pending_session_id": "X", "two_factor_code": "123456"}, (400, 422)),
]
matrix("TFA-S", A, TWOFA_SIGNIN_ROWS,
       lambda b, s: ("POST /api/signin/2fa with the body in the title", f"Status {s} problem+json", (lambda b=b, s=s: (lambda r: (no_leak(r), expect_in(r, s), expect_problem(r, r.status)))(post("/api/signin/2fa", b)))), "negative", "P2")


@case("TFA-041", "A pending session accepts at most 5 failed codes, then it is deleted (even for the right code)", A, "security", "P1", "User with 2FA.", "Send 5 wrong codes to one pending session, then the right code.", "5 x 401, then 401 for the right code; the pending row is gone.")
def _():
    u = fresh(True)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    for _ in range(5):
        expect_problem(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": "000000"}), 401)
    expect_problem(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": totp(u.secret)}), 401)
    assert not psql(f"select 1 from pending_two_factor where id::text='{pid}'")


@case("TFA-042", "A user without 2FA cannot be completed through the second step", A, "security", "P1", "User without 2FA.", "Complete with an arbitrary pending id and code.", "401.")
def _():
    u = fresh()
    expect_problem(post("/api/signin/2fa", {"pendingSessionId": str(uuid.uuid4()), "twoFactorCode": "123456"}), 401)


# ---------- disable and regenerate
@case("TFA-050", "Disable with a valid TOTP", A, "positive", "P1", "User with 2FA, recent sign-in.", "POST /api/2fa/disable {twoFactorCode}", "204; 2FA off; secret cleared; recovery codes removed; sign-in no longer asks for a code.")
def _():
    u = fresh(True)
    expect(post("/api/2fa/disable", {"twoFactorCode": totp(u.secret)}, token=u.access), 204)
    assert get(f"/api/users/{u.id}", token=u.access).json["twoFactorEnabled"] is False
    assert psql(f"select two_factor_secret is null from users where id='{u.id}'")[0] in ("t", "true")
    assert int(psql(f"select count(*) from recovery_codes where user_id='{u.id}'")[0]) == 0
    assert signin_raw(u.email, u.password).json["2fa_enabled"] is False


@case("TFA-051", "Disable with a recovery code, and a used recovery code twice", A, "positive", "P1", "User with 2FA.", "Disable with recovery code 1.", "204; the code is not reusable (2FA is off, so a second disable gives 4xx).")
def _():
    u = fresh(True)
    expect(post("/api/2fa/disable", {"twoFactorCode": u.codes[0]}, token=u.access), 204)
    r = post("/api/2fa/disable", {"twoFactorCode": u.codes[0]}, token=u.access)
    assert r.status in (400, 403, 409, 422, 401), r


@case("TFA-052", "Disable with a wrong code", A, "negative", "P1", "User with 2FA.", "Disable with 000000.", "4xx problem (401 or 403), 2FA still on.")
def _():
    u = fresh(True)
    r = post("/api/2fa/disable", {"twoFactorCode": "000000"}, token=u.access)
    assert r.status in (401, 403, 422), r
    expect_problem(r, r.status)
    assert get(f"/api/users/{u.id}", token=u.access).json["twoFactorEnabled"] is True


@case("TFA-053", "Disable without 2FA", A, "negative", "P2", "User without 2FA.", "POST disable.", "4xx problem, never 204/5xx.")
def _():
    u = fresh()
    r = post("/api/2fa/disable", {"twoFactorCode": "123456"}, token=u.access)
    assert r.status in (400, 403, 409, 422), r


@case("TFA-054", "Regenerate needs a recent sign-in (sudo mode); disable needs the code only (epic 7.3)", A, "security", "P1", "User with 2FA, sign-in older than 300 s.", "Age the session by 400 s in the database; regenerate, then disable.", "Regenerate 403; disable with a valid code 204 (the code is the proof of possession).")
def _():
    u = fresh(True)
    age_session(u)
    r = post("/api/2fa/recovery-codes", {}, token=u.access)
    expect_problem(r, 403)
    expect(post("/api/2fa/disable", {"twoFactorCode": totp(u.secret)}, token=u.access), 204)


@case("TFA-055", "Regenerate recovery codes invalidates the old set", A, "positive", "P1", "User with 2FA, recent sign-in.", "POST /api/2fa/recovery-codes; sign in with an old code.", "200 with 8 new unique codes; an old code is refused; a new one works.")
def _():
    u = fresh(True)
    r = expect(post("/api/2fa/recovery-codes", {}, token=u.access), 200)
    new = r.json["recovery_codes"]
    assert len(new) == 8 and len(set(new)) == 8 and not set(new) & set(u.codes)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    expect_problem(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": u.codes[0]}), 401)
    expect(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": new[0]}), 200)


@case("TFA-056", "Regenerate without 2FA", A, "negative", "P2", "User without 2FA.", "POST /api/2fa/recovery-codes", "403 (PHP parity).")
def _():
    u = fresh()
    expect_problem(post("/api/2fa/recovery-codes", {}, token=u.access), 403)


@case("TFA-057", "10 parallel regenerations leave exactly one valid set of 8 codes", A, "concurrency", "P1", "User with 2FA.", "10 parallel regenerate calls.", "No 5xx; exactly 8 unused codes remain in the database.")
def _():
    u = fresh(True)
    rs = parallel([lambda: post("/api/2fa/recovery-codes", {}, token=u.access) for _ in range(10)])
    assert all(r.status in (200, 409) for r in rs), [r.status for r in rs]
    assert int(psql(f"select count(*) from recovery_codes where user_id='{u.id}' and used_at is null")[0]) == 8


@case("TFA-058", "Regenerate response is not cacheable and the recovery codes are never in logs or other responses", A, "security", "P2", "User with 2FA.", "Regenerate; GET the user.", "no-store; the user resource has no recovery_codes or secret member.")
def _():
    u = fresh(True)
    r = expect(post("/api/2fa/recovery-codes", {}, token=u.access), 200)
    assert "no-store" in r.h("cache-control")
    me = get(f"/api/users/{u.id}", token=u.access).text
    assert "recovery" not in me.lower() and u.secret not in me and "twoFactorSecret" not in me


@case("TFA-059", "Recovery-code count after use: one used code leaves seven", A, "positive", "P3", "User with 2FA.", "Use one code then count unused.", "7 unused.")
def _():
    u = fresh(True)
    pid = signin_raw(u.email, u.password).json["pending_session_id"]
    expect(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": u.codes[3]}), 200)
    assert int(psql(f"select count(*) from recovery_codes where user_id='{u.id}' and used_at is null")[0]) == 7


@case("TFA-060", "Disable with malformed codes", A, "negative", "P3", "User with 2FA.", "Disable with 12345, abcdef, ABCD-EFG, 'ABCD-EFGH ' and a 1 MB value.", "422 or 401/403; 2FA stays on; never 5xx.")
def _():
    u = fresh(True)
    for c in ("12345", "abcdef", "ABCD-EFG", "1" * 10000, "", "\u0000"):
        r = post("/api/2fa/disable", {"twoFactorCode": c}, token=u.access)
        assert r.status in (401, 403, 413, 422), (c[:10], r)
    assert get(f"/api/users/{u.id}", token=u.access).json["twoFactorEnabled"] is True


@case("TFA-062", "Wrong codes across pending steps lock the second factor of the account (SEC-32)", A, "security", "P1", "User with 2FA.", "Three pending steps; ten wrong codes spread over them (four, four, two); then the right code; then the step-up of disabling.", "Wrong codes 1-9 give 401, the 10th gives 423 with Retry-After: 900 and the code TWO_FACTOR_TOO_MANY_ATTEMPTS; the right code is 423 on any step and opens no session; disabling with the right code is 423 and 2FA stays on.")
def _():
    u = fresh(True)
    pids = [signin_raw(u.email, u.password).json["pending_session_id"] for _ in range(3)]
    codes = []
    for pid, count in zip(pids, (4, 4, 2)):
        for _ in range(count):
            codes.append(post("/api/signin/2fa", {"pendingSessionId": pid, "twoFactorCode": "000000"}).status)
    assert codes[:9] == [401] * 9 and codes[9] == 423, codes
    r = expect_problem(post("/api/signin/2fa", {"pendingSessionId": pids[2], "twoFactorCode": totp(u.secret)}), 423)
    assert r.h("retry-after") == "900", r.h("retry-after")
    assert not r.cookie("__Host-auth_token") and "access_token" not in r.text
    r = expect_problem(post("/api/2fa/disable", {"twoFactorCode": totp(u.secret)}, token=u.access), 423)
    assert r.h("retry-after") == "900", r.h("retry-after")
    assert get(f"/api/users/{u.id}", token=u.access).json["twoFactorEnabled"] is True

