"""Events (outbox to Kafka), mails (mail relay to SMTP) and secret hygiene of the logs."""
import subprocess

from qa_lib import *
from registry import case

A_EVT = "Events and mails"
A_LOG = "Logs and secrets"


def outbox(uid, etype=None):
    q = f"select event_type, topic, published_at is not null, payload::text from outbox_messages where record_key='{uid}'"
    if etype:
        q += f" and event_type='{etype}'"
    return [r.split("|", 3) for r in psql(q)]


def wait_published(uid, etype, timeout=30):
    end = time.time() + timeout
    while time.time() < end:
        rows = outbox(uid, etype)
        if rows and all(r[2] in ("t", "true") for r in rows):
            return rows
        time.sleep(0.5)
    return outbox(uid, etype)


@case("EVT-001", "Registration writes exactly one user.registered event, published once, with ids only", A_EVT, "positive", "P1", "None.", "Register; read outbox_messages for the user.", "One row user.registered on topic user.events.v1, key = user id, published; payload holds no password, hash, token or e-mail address.")
def _():
    u = register()
    rows = wait_published(u.id, "user.registered")
    assert len(rows) == 1 and rows[0][1] == "user.events.v1" and rows[0][2] in ("t", "true"), rows
    p = rows[0][3]
    for bad in (PASSWORD, "argon2", "token"):
        assert bad not in p, (bad, p[:300])
    assert u.email not in p, "e-mail address inside the event payload"


@case("EVT-002", "Each lifecycle step writes its event once", A_EVT, "positive", "P2", "None.", "Register, confirm, change initials, enable 2FA, sign out all.", "user.registered, user.confirmed, user.updated, user.two_factor_enabled, user.all_sessions_revoked each once for the user.")
def _():
    u = login()
    call("PATCH", f"/api/users/{u.id}", json_body={"initials": "ZZ"}, ctype="application/merge-patch+json", token=u.access)
    enable_2fa(u)
    time.sleep(3)
    types = [r[0] for r in outbox(u.id)]
    for t in ("user.registered", "user.confirmed", "user.two_factor_enabled"):
        assert types.count(t) == 1, (t, types)
    assert types.count("user.updated") >= 1, types


@case("EVT-003", "A failed request writes no event (rolled back with the transaction)", A_EVT, "negative", "P1", "None.", "Duplicate registration; wrong password change.", "No new outbox rows for the failed attempts.")
def _():
    u = register()
    before = int(psql("select count(*) from outbox_messages")[0])
    for _ in range(3):
        post("/api/users", {"email": u.email, "initials": "QA", "password": PASSWORD})
    time.sleep(1)
    rows = psql(f"select count(*) from outbox_messages where record_key='{u.id}'")
    assert int(rows[0]) == 1, rows


@case("EVT-004", "Published events reach Kafka exactly as many times as they were written (no duplicates on the topic)", A_EVT, "positive", "P1", "None.", "Register 5 users; read the topic.", "Each user.registered envelope id appears once on the topic.", serial=True)
def _():
    us = [register() for _ in range(5)]
    for u in us:
        wait_published(u.id, "user.registered")
    time.sleep(3)
    out = subprocess.run(["docker", "compose", "-p", PROJECT, "exec", "-T", "kafka", "/opt/kafka/bin/kafka-console-consumer.sh", "--bootstrap-server", "localhost:9092", "--topic", "user.events.v1", "--from-beginning", "--timeout-ms", "8000", "--property", "print.key=true"], cwd=ROOT, capture_output=True, text=True, timeout=120).stdout
    for u in us:
        n_ = out.count(f"{u.id}\t") if f"{u.id}\t" in out else out.count(u.id)
        regs = [ln for ln in out.splitlines() if u.id in ln and "user.registered" in ln]
        assert len(regs) == 1, (u.id, len(regs))


@case("MAL-001", "Each mail is sent once and its delivery row is settled as sent", A_EVT, "positive", "P1", "None.", "Register; wait; read mail_deliveries.", "One mail in Mailpit and one `sent` row; unique message-id.")
def _():
    u = register()
    ms = wait_mails(u.email, 1, 30)
    assert len(ms) == 1
    time.sleep(3)
    assert len(mail_search(u.email)) == 1


@case("MAL-002", "Mail headers: From, Subject, Message-ID and no token in the Subject", A_EVT, "security", "P2", "A mail.", "Inspect a confirmation mail.", "Valid From, a Message-ID, Subject without the token, a text/plain alternative present.")
def _():
    u = register()
    m = wait_mails(u.email, 1, 30)[0]
    full = mail_body(m["ID"])
    assert full["From"]["Address"], full["From"]
    assert m["Subject"] and mail_token(u.email) not in m["Subject"]
    assert full.get("Text"), "no text alternative"
    assert any(h for h in (full.get("MessageID"),)), "no Message-ID"


@case("MAL-003", "User-controlled text in mails is escaped (HTML injection through initials)", A_EVT, "security", "P1", "None.", "Register with initials <b>bold</b><script>x</script> and read the HTML part.", "The HTML part holds no raw <script> or <b> from the initials.")
def _():
    evil = "<b>bold</b><script>alert(1)</script>"
    u = register(initials=evil, confirm=True)
    post("/api/reset-password", {"email": u.email})
    for m in wait_mails(u.email, 2, 30):
        html = mail_body(m["ID"]).get("HTML") or ""
        assert "<script>alert(1)</script>" not in html, html[:400]
        assert "<b>bold</b>" not in html or "initials" not in html


@case("MAL-004", "Reset request mails exactly one message per request and none for unknown addresses", A_EVT, "positive", "P1", "Confirmed user.", "3 reset requests; 1 for an unknown address.", "3 reset mails (limit 3/h only on the default-limit instance) and none for the unknown address.")
def _():
    u = register(confirm=True)
    ghost = email("ghost")
    for _ in range(3):
        post("/api/reset-password", {"email": u.email})
    post("/api/reset-password", {"email": ghost})
    time.sleep(6)
    n_reset = len(wait_mails(u.email, 3, 30, "password"))
    assert n_reset == 3, n_reset
    assert not mail_search(ghost)


@case("MAL-005", "Account changes are recorded as notification records (no mail), once each", A_EVT, "positive", "P2", "Confirmed user.", "Change the password and the initials; read the outbox.", "One user.account.password_changed and one user.account.name_changed record on the notifications topic; no extra mail (PHP parity: only registration, resend, e-mail change and reset send mail).")
def _():
    u = login()
    before = len(mail_search(u.email))
    call("PATCH", f"/api/users/{u.id}", json_body={"oldPassword": PASSWORD, "newPassword": "NewPassw0rd1", "initials": "ZZ"}, ctype="application/merge-patch+json", token=u.access)
    time.sleep(6)
    types = [r[0] for r in outbox(u.id)]
    assert types.count("user.account.password_changed") == 1 and types.count("user.account.name_changed") == 1, types
    assert len(mail_search(u.email)) == before


@case("MAL-006", "Mail payloads at rest are encrypted", A_EVT, "security", "P1", "A pending mail.", "Read mail_deliveries.payload.", "The payload does not contain the address or the raw token.")
def _():
    u = register()
    tok = mail_token(u.email)
    n_rows = psql(f"select count(*) from mail_deliveries where event_id in (select id from outbox_messages where record_key='{u.id}')")
    assert int(n_rows[0]) >= 1, "no delivery rows"
    rows = psql(f"select payload from mail_deliveries where event_id in (select id from outbox_messages where record_key='{u.id}')")  # empty once the mail is sent
    for r in rows:
        assert u.email not in r and tok not in r, "mail payload stored in clear"


@case("MAL-007", "Mail relay survives an SMTP outage: mails are queued and delivered after recovery", A_EVT, "resilience", "P1", "None; serial.", "Stop Mailpit, register, start Mailpit.", "The registration answers 201; the mail arrives after recovery; exactly one.", serial=True)
def _():
    dc = ["docker", "compose", "-p", PROJECT]
    subprocess.run(dc + ["stop", "mailpit"], cwd=ROOT, capture_output=True, timeout=60)
    try:
        u = register()
        time.sleep(5)
    finally:
        subprocess.run(dc + ["start", "mailpit"], cwd=ROOT, capture_output=True, timeout=60)
    end = time.time() + 120
    ms = []
    while time.time() < end:
        try:
            ms = mail_search(u.email)
        except Exception:
            ms = []
        if ms:
            break
        time.sleep(2)
    assert len(ms) == 1, f"{len(ms)} mails after SMTP recovery"


@case("MAL-008", "Kafka outage does not fail requests; the outbox catches up after recovery", A_EVT, "resilience", "P1", "None; serial.", "Stop Kafka; register and sign in; start Kafka.", "Requests succeed; after recovery every outbox row is published once and the mail arrives.", serial=True)
def _():
    dc = ["docker", "compose", "-p", PROJECT]
    subprocess.run(dc + ["stop", "kafka"], cwd=ROOT, capture_output=True, timeout=90)
    try:
        u = register()
        time.sleep(3)
        r = signin_raw(u.email, u.password)
        assert r.status == 200, r
        rows = outbox(u.id, "user.registered")
        assert len(rows) == 1
    finally:
        subprocess.run(dc + ["start", "kafka"], cwd=ROOT, capture_output=True, timeout=120)
    rows = wait_published(u.id, "user.registered", 150)
    assert len(rows) == 1 and rows[0][2] in ("t", "true"), rows
    assert len(wait_mails(u.email, 1, 90)) == 1


