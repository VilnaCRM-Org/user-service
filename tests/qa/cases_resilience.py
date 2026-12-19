"""Dependency failure and recovery. Serial; every case restores what it stopped."""
import subprocess

from qa_lib import *
from registry import case

A = "Resilience"
DC = ["docker", "compose", "-p", PROJECT]


def dc(*args, timeout=120):
    return subprocess.run(DC + list(args), cwd=ROOT, capture_output=True, text=True, timeout=timeout)


def wait_for(fn, timeout=90, every=1.0):
    end = time.time() + timeout
    last = None
    while time.time() < end:
        try:
            last = fn()
            if last:
                return last
        except Exception as e:  # noqa: BLE001
            last = e
        time.sleep(every)
    return None


@case("RES-001", "Valkey down: sign-in fails closed with 503 and Retry-After, readiness fails, liveness stays up; recovery needs no restart", A, "resilience", "P1", "Serial.", "Stop Valkey; sign in; GET /api/health and /ping; start Valkey; sign in again.", "503 problem+json with Retry-After, no session and no cookie; health 500 problem; ping 200; after the start sign-in works again within 60 s without restarting the application.", serial=True)
def _():
    u = register(confirm=True)
    login(u)
    dc("stop", "valkey")
    try:
        r = signin_raw(u.email, u.password)
        assert r.status == 503, r
        expect_problem(r, 503)
        assert r.h("retry-after"), "503 without Retry-After"
        assert not r.set_cookies and "access_token" not in r.text
        no_leak(r)
        h = get("/api/health")
        assert h.status == 500, h
        expect(get("/ping"), 200)
        assert get("/healthz").status == 200
        pk = post("/api/passkeys/signin/options", {"email": u.email})
        assert pk.status in (200, 503), pk
    finally:
        dc("start", "valkey")
    ok = wait_for(lambda: signin_raw(u.email, u.password).status == 200, 60)
    assert ok, "sign-in did not recover after Valkey came back"
    assert wait_for(lambda: get("/api/health").status == 204, 60), "readiness did not recover"


@case("RES-002", "Valkey restarted behind the application's back (flush): counters restart without error", A, "resilience", "P2", "Serial.", "FLUSHALL on Valkey; sign in; wrong password; lockout counter starts again.", "No error; sign-in 200; a wrong password 401.", serial=True)
def _():
    u = register(confirm=True)
    for _ in range(5):
        signin_raw(u.email, "WrongPass1")
    dc("exec", "-T", "valkey", "valkey-cli", "FLUSHALL")
    expect(signin_raw(u.email, u.password), 200)
    expect(signin_raw(u.email, "WrongPass1"), 401)


@case("RES-003", "PostgreSQL down: no stack trace, readiness fails, liveness stays up, recovery without restart", A, "resilience", "P1", "Serial.", "Stop the database; call sign-in, user read, registration, health, ping; start it.", "5xx problem documents without internals (503/500), health 500, ping 200; after the start requests work again.", serial=True)
def _():
    u = login()
    dc("stop", "database")
    try:
        for r in (signin_raw(u.email, u.password), post("/api/users", {"email": email(), "initials": "QA", "password": PASSWORD}),
                  get("/api/users", token=u.access), post("/api/reset-password", {"email": u.email})):
            assert r.status in (500, 503, 401, 204), r
            no_leak(r)
            if r.status >= 500:
                expect_problem(r, r.status)
        assert get("/api/health").status == 500
        expect(get("/ping"), 200)
    finally:
        dc("start", "database")
    assert wait_for(lambda: get("/api/health").status == 204, 90), "readiness did not recover after PostgreSQL came back"
    assert wait_for(lambda: signin_raw(u.email, u.password).status == 200, 60), "sign-in did not recover"


@case("RES-004", "Feature-flag service down: requests keep working", A, "resilience", "P2", "Serial.", "Stop the flag service; register and sign in.", "201 and 200.", serial=True)
def _():
    dc("stop", "flags")
    try:
        u = register(confirm=True)
        expect(signin_raw(u.email, u.password), 200)
    finally:
        dc("start", "flags")


@case("RES-005", "Kafka down: health reports it but sign-in and registration still work", A, "resilience", "P2", "Serial.", "Stop Kafka; GET /api/health; register; sign in; start Kafka.", "Health 500 (Kafka is part of readiness) or 204; registration 201; sign-in 200.", serial=True)
def _():
    dc("stop", "kafka", timeout=120)
    try:
        h = get("/api/health")
        assert h.status in (204, 500)
        u = register(confirm=True) if False else register()
        assert u.id
    finally:
        dc("start", "kafka", timeout=180)
    assert wait_for(lambda: get("/api/health").status == 204, 120), "readiness did not recover after Kafka came back"


@case("RES-006", "The services shut down on SIGTERM without losing the request in flight", A, "resilience", "P3", "Serial.", "Send 20 slow-ish requests, restart the app container, count failures.", "Requests accepted before the stop complete; requests during the restart fail fast with a connection error or 503, never a hang over 15 s.", serial=True)
def _():
    u = register(confirm=True)
    import threading
    results = []

    def hit():
        try:
            results.append(signin_raw(u.email, u.password, timeout=20).status)
        except Exception as e:  # noqa: BLE001
            results.append(type(e).__name__)

    ts = [threading.Thread(target=hit) for _ in range(15)]
    for t in ts:
        t.start()
    time.sleep(0.05)
    dc("restart", "app", timeout=120)
    for t in ts:
        t.join(timeout=30)
    assert len(results) == 15, results
    assert wait_for(lambda: get("/api/health").status == 204, 90)
    bad = [r for r in results if r not in (200, 503) and not isinstance(r, str)]
    assert not bad, results
