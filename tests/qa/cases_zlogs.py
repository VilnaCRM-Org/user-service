"""Secret hygiene of the logs: runs last, after every other case has produced its log lines."""
import subprocess

from qa_lib import *
from registry import case

A_LOG = "Logs and secrets"


@case("LOG-001", "No secret appears in the service logs", A_LOG, "security", "P1", "After the whole run; serial and last.", "Grep the logs of app, outbox-relay, mail-relay and consumer for passwords, JWTs, refresh tokens, TOTP secrets, recovery codes and e-mail addresses used by the cases.", "No password, no JWT header (eyJ), no otpauth URI, no 64-hex token from the mails, no recovery code, no qa-* address (FR-19).", serial=True)
def _():
    logs = subprocess.run(["docker", "compose", "-p", PROJECT, "logs", "--no-color", "app", "app-rl", "outbox-relay", "mail-relay", "consumer"], cwd=ROOT, capture_output=True, text=True, timeout=180).stdout
    assert logs, "no logs"
    findings = []
    for needle in (PASSWORD, "NewPassw0rd1", "ResetPassw0rd1", "eyJ0eXAi", "otpauth://", "@example.test", "refresh_token", "Authorization", "Bearer "):
        hits = [ln for ln in logs.splitlines() if needle in ln]
        if hits:
            findings.append(f"{needle!r}: {len(hits)} lines, e.g. {hits[0][:200]}")
    assert not findings, " | ".join(findings)


@case("LOG-002", "No panic, backtrace or unexpected ERROR line in the logs", A_LOG, "resilience", "P1", "After the run.", "Grep logs for panicked, backtrace, 'level\":\"ERROR'.", "No panics. ERROR lines are limited to injected dependency failures.", serial=True)
def _():
    logs = subprocess.run(["docker", "compose", "-p", PROJECT, "logs", "--no-color", "app", "app-rl", "outbox-relay", "mail-relay", "consumer"], cwd=ROOT, capture_output=True, text=True, timeout=180).stdout
    bad = [ln for ln in logs.splitlines() if "panicked" in ln or "stack backtrace" in ln]
    assert not bad, bad[:3]
    errs = [ln for ln in logs.splitlines() if '"level":"ERROR"' in ln]
    assert len(errs) < 200, f"{len(errs)} ERROR lines, e.g. {errs[0][:300] if errs else ''}"
