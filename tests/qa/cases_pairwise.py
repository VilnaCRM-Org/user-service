"""Pairwise (all-pairs) combinations of request headers on one read operation and one write operation."""
import itertools

from qa_lib import *
from registry import case

A = "Pairwise header combinations"

FACTORS_READ = {
    "accept": [None, "application/json", "application/ld+json", "*/*", "application/xml", "text/html;q=0.9,application/json;q=0.8"],
    "auth": ["valid", "none", "garbage", "cookie"],
    "origin": [None, "https://localhost", "https://evil.example"],
    "lang": [None, "uk", "xx"],
    "ctype": [None, "application/json", "text/plain"],
}
FACTORS_WRITE = {
    "ctype": ["application/json", "application/ld+json", "application/merge-patch+json", "text/plain", "", "application/json; charset=utf-16"],
    "accept": [None, "application/json", "application/xml", "*/*"],
    "origin": [None, "https://localhost", "https://evil.example"],
    "lang": [None, "uk", "fr"],
    "len": ["exact", "chunked-like"],
}


def allpairs(factors):
    names = list(factors)
    uncovered = {(a, va, b, vb) for a, b in itertools.combinations(names, 2) for va in factors[a] for vb in factors[b]}
    rows = []
    while uncovered:
        best, best_gain = None, -1
        for combo in itertools.product(*(factors[n] for n in names)):
            row = dict(zip(names, combo))
            gain = sum(1 for (a, va, b, vb) in uncovered if row[a] == va and row[b] == vb)
            if gain > best_gain:
                best, best_gain = row, gain
        rows.append(best)
        uncovered = {(a, va, b, vb) for (a, va, b, vb) in uncovered if not (best[a] == va and best[b] == vb)}
    return rows


def sec_ok(r):
    for h in ("x-content-type-options", "strict-transport-security", "x-frame-options"):
        assert r.h(h), f"{h} missing on {r.status}"


def _read(row):
    def fn():
        u = login()
        h = {"Accept": row["accept"], "Origin": row["origin"], "Accept-Language": row["lang"]}
        tok, cookies = None, None
        if row["auth"] == "valid":
            tok = u.access
        elif row["auth"] == "garbage":
            tok = "x.y.z"
        elif row["auth"] == "cookie":
            cookies = {"__Host-auth_token": u.cookie}
        r = call("GET", f"/api/users/{u.id}", headers={k: v for k, v in h.items() if v}, token=tok, cookies=cookies, contract=False,
                 raw_body=b"" if row["ctype"] else None, ctype=row["ctype"] or "application/json")
        assert r.status < 500, r
        sec_ok(r)
        no_leak(r)
        if r.status >= 400:
            assert "problem+json" in (r.h("content-type") or ""), (r.status, r.h("content-type"))
        elif row["auth"] in ("valid", "cookie"):
            assert r.json["id"] == u.id
        origin = row["origin"]
        assert r.h("access-control-allow-origin") != "*" and (not origin or r.h("access-control-allow-origin") in (None, origin))
        if row["auth"] in ("none", "garbage"):
            assert r.status in (401, 406), r
    return fn


def _write(row):
    def fn():
        u = register(confirm=True)
        h = {"Accept": row["accept"], "Origin": row["origin"], "Accept-Language": row["lang"]}
        body = json.dumps({"email": u.email, "password": u.password}).encode()
        r = call("POST", "/api/signin", raw_body=body, ctype=row["ctype"], headers={k: v for k, v in h.items() if v}, contract=False)
        assert r.status < 500, r
        sec_ok(r)
        no_leak(r)
        json_like = row["ctype"].split(";")[0] in ("application/json", "application/ld+json", "application/merge-patch+json") and "utf-16" not in row["ctype"]
        if row["ctype"].split(";")[0] in ("text/plain", ""):
            assert r.status == 415, r
        elif row["accept"] == "application/xml" and json_like:
            assert r.status in (200, 406), r
        elif json_like:
            assert r.status == 200, r
        else:
            assert r.status in (200, 400, 415), r
        origin = row["origin"]
        assert r.h("access-control-allow-origin") != "*" and (not origin or r.h("access-control-allow-origin") in (None, origin))
    return fn


for i, row in enumerate(allpairs(FACTORS_READ), 1):
    case(f"PWS-R-{i:02d}", f"GET /api/users/{{id}} pairwise combination {i}: " + ", ".join(f"{k}={v}" for k, v in row.items()), A, "edge", "P3", "A signed-in user.",
         "GET /api/users/{id} with the headers of the title", "Never 5xx; security headers always; problem+json on errors; 401 without a valid credential; no wildcard CORS origin")(_read(row))
for i, row in enumerate(allpairs(FACTORS_WRITE), 1):
    case(f"PWS-W-{i:02d}", f"POST /api/signin pairwise combination {i}: " + ", ".join(f"{k}={v}" for k, v in row.items()), A, "edge", "P3", "A confirmed user.",
         "POST /api/signin with the headers of the title", "415 for non-JSON media types; 200 for JSON media types unless Accept excludes JSON (406); never 5xx; security headers always")(_write(row))
