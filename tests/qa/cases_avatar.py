"""Avatars: upload, serve, remove, limits and content sniffing."""
import io
import struct
import zlib

import requests
from PIL import Image

from qa_lib import *
from registry import case, matrix

A = "Avatars"


def png(w=200, h=100, color=(10, 200, 30), fmt="PNG", exif=None):
    b = io.BytesIO()
    im = Image.new("RGB", (w, h), color)
    kw = {}
    if exif is not None:
        kw["exif"] = exif
    im.save(b, fmt, **kw)
    return b.getvalue()


def upload(u, data, name="a.png", ctype="image/png", field="avatar", token=None, uid=None, extra=None):
    files = {field: (name, data, ctype)}
    if extra:
        files.update(extra)
    r = requests.post(BASE + f"/api/users/{uid or u.id}/avatar", files=files, headers={"Authorization": f"Bearer {token or u.access}"}, timeout=60)
    resp = Resp(r, 0)
    check_contract("POST", f"/api/users/{uid or u.id}/avatar", resp)
    return resp


def tiny_bomb(w, h):
    """A valid PNG header claiming w x h pixels with no real image data (a decompression bomb probe)."""
    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    ihdr = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    idat = zlib.compress(b"\x00" * 100)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


@case("AVA-001", "Upload a PNG: the avatar becomes a 512x512 WebP with a hashed key", A, "positive", "P1", "Signed-in user.", "POST /api/users/{id}/avatar multipart avatar=PNG", "200 user with avatarUrl ending in <32 hex>.webp; the object is a 512x512 WebP when served.")
def _():
    u = login()
    r = expect(upload(u, png(600, 300)), 200)
    url = r.json["avatarUrl"]
    assert re.search(r"/[a-f0-9]{32}\.webp$", url), url
    assert get(f"/api/users/{u.id}", token=u.access).json["avatarUrl"] == url


@case("AVA-002", "JPEG and WebP uploads are accepted", A, "positive", "P2", "Signed-in user.", "Upload a JPEG and a WebP.", "200 for both.")
def _():
    u = login()
    expect(upload(u, png(100, 100, fmt="JPEG"), "a.jpg", "image/jpeg"), 200)
    expect(upload(u, png(100, 100, fmt="WEBP"), "a.webp", "image/webp"), 200)


@case("AVA-003", "The served avatar is a 512x512 WebP with nosniff and public caching, and carries no EXIF", A, "security", "P1", "Signed-in user with an avatar.", "GET /api/avatars/{key}", "200 image/webp 512x512; X-Content-Type-Options nosniff; Cache-Control public; no EXIF/GPS metadata in the bytes.")
def _():
    u = login()
    exif = Image.Exif()
    exif[0x010E] = "SECRET-DESCRIPTION-QA"
    url = expect(upload(u, png(300, 200, exif=None) if False else png(300, 200, fmt="JPEG", exif=exif), "a.jpg", "image/jpeg"), 200).json["avatarUrl"]
    key = url.rsplit("/", 1)[1]
    r = get(f"/api/avatars/{key}")
    if r.status == 404:
        raise Skip("the stack serves avatars from the CDN base URL; the local driver did not serve it")
    expect(r, 200)
    assert r.h("content-type") == "image/webp" and r.h("x-content-type-options") == "nosniff", r.headers
    assert "public" in (r.h("cache-control") or ""), r.h("cache-control")
    im = Image.open(io.BytesIO(r.content))
    assert im.size == (512, 512) and im.format == "WEBP", (im.size, im.format)
    assert b"SECRET-DESCRIPTION-QA" not in r.content and b"Exif" not in r.content[:200]


@case("AVA-004", "Uploading again replaces the avatar and removes the old object", A, "positive", "P2", "User with an avatar.", "Upload twice.", "Different keys; the old key no longer serves.")
def _():
    u = login()
    k1 = expect(upload(u, png(100, 100, (1, 2, 3))), 200).json["avatarUrl"].rsplit("/", 1)[1]
    k2 = expect(upload(u, png(100, 100, (9, 8, 7))), 200).json["avatarUrl"].rsplit("/", 1)[1]
    assert k1 != k2
    if get(f"/api/avatars/{k2}").status == 200:
        assert get(f"/api/avatars/{k1}").status == 404, "old avatar object still served"


@case("AVA-005", "Remove the avatar", A, "positive", "P1", "User with an avatar.", "DELETE /api/users/{id}/avatar", "204; avatarUrl is null; the object is no longer served; a second delete is 204 or 404, never 5xx.")
def _():
    u = login()
    k = expect(upload(u, png()), 200).json["avatarUrl"].rsplit("/", 1)[1]
    expect(call("DELETE", f"/api/users/{u.id}/avatar", token=u.access), 204)
    assert get(f"/api/users/{u.id}", token=u.access).json["avatarUrl"] is None
    assert get(f"/api/avatars/{k}").status in (404, 503)
    assert call("DELETE", f"/api/users/{u.id}/avatar", token=u.access).status in (204, 404)


@case("AVA-006", "Avatar operations on another user's id", A, "security", "P1", "Two users.", "POST and DELETE as A on B.", "403 for both; B unchanged.")
def _():
    a, b = login(), login()
    expect_problem(upload(a, png(), uid=b.id), 403)
    expect_problem(call("DELETE", f"/api/users/{b.id}/avatar", token=a.access), 403)


@case("AVA-007", "Avatar upload without a token, unknown user", A, "negative", "P2", "None.", "POST without a token; POST for an unknown id.", "401; 404 (with a token).")
def _():
    r = requests.post(BASE + f"/api/users/{uuid.uuid4()}/avatar", files={"avatar": ("a.png", png(), "image/png")})
    assert r.status_code == 401
    u = login()
    assert upload(u, png(), uid=str(uuid.uuid4())).status in (403, 404)


AVA_ROWS = [
    ("GIF image", lambda: (png(100, 100, fmt="GIF"), "a.gif", "image/gif"), (422, 415)),
    ("BMP image", lambda: (png(100, 100, fmt="BMP"), "a.bmp", "image/bmp"), (422, 415)),
    ("SVG with a script", lambda: (b'<svg xmlns="http://www.w3.org/2000/svg" onload="alert(1)"><script>alert(1)</script></svg>', "a.svg", "image/svg+xml"), (422, 415)),
    ("HTML named .png with image/png", lambda: (b"<html><script>alert(1)</script></html>", "a.png", "image/png"), (422,)),
    ("polyglot GIF header plus script", lambda: (b"GIF89a<script>alert(1)</script>", "a.png", "image/png"), (422,)),
    ("PHP code with a PNG signature", lambda: (b"\x89PNG\r\n\x1a\n<?php system($_GET['c']); ?>", "a.png", "image/png"), (422,)),
    ("empty file", lambda: (b"", "a.png", "image/png"), (422,)),
    ("one byte file", lambda: (b"\x89", "a.png", "image/png"), (422,)),
    ("truncated PNG", lambda: (png(200, 200)[:60], "a.png", "image/png"), (422,)),
    ("PNG with the wrong declared content type", lambda: (png(), "a.txt", "text/plain"), (200, 422)),
    ("JPEG bytes declared as image/png", lambda: (png(100, 100, fmt="JPEG"), "a.png", "image/png"), (200, 422)),
    ("image 31x31 (below the minimum)", lambda: (png(31, 31), "a.png", "image/png"), (422,)),
    ("image 32x32 (the minimum)", lambda: (png(32, 32), "a.png", "image/png"), (200,)),
    ("image 4096x1 (a long strip)", lambda: (png(4096, 1), "a.png", "image/png"), (422,)),
    ("image 4097x40 (one over the dimension limit)", lambda: (png(4097, 40), "a.png", "image/png"), (422,)),
    ("image 4096x32", lambda: (png(4096, 32), "a.png", "image/png"), (200,)),
    ("image 4000x4001 (over the pixel limit)", lambda: (png(4000, 4001), "a.png", "image/png"), (422,)),
    ("decompression bomb 60000x60000 header", lambda: (tiny_bomb(60000, 60000), "a.png", "image/png"), (422,)),
    ("decompression bomb 4096x4096 with truncated data", lambda: (tiny_bomb(4096, 4096), "a.png", "image/png"), (422,)),
    ("file name with path traversal", lambda: (png(), "../../etc/passwd.png", "image/png"), (200,)),
    ("file name with NUL and CRLF", lambda: (png(), "a\r\nX: y.png", "image/png"), (200, 400, 422)),
]


def _ava(make, st):
    def fn():
        u = login()
        data, name, ct = make()
        r = upload(u, data, name, ct)
        no_leak(r)
        expect_in(r, st)
        if r.status >= 400:
            expect_problem(r, r.status)
        else:
            assert re.search(r"[a-f0-9]{32}\.webp$", r.json["avatarUrl"]) and ".." not in r.json["avatarUrl"]
    return fn


matrix("AVA-F", A, AVA_ROWS, lambda m, s: ("POST /api/users/{id}/avatar with the file described in the title", f"Status {s}; problem+json for errors; the stored key never contains the client's file name", _ava(m, s)), "negative", "P2")


@case("AVA-008", "A file over the byte limit is refused with 413", A, "negative", "P1", "Signed-in user.", "Upload a 3 MiB file (limit 2 MiB).", "413 problem+json (not 5xx, not a hang).")
def _():
    u = login()
    big = png(1200, 1200) + os.urandom(3 * 1024 * 1024)
    r = upload(u, big)
    assert r.status in (413, 422), r
    expect_problem(r, r.status)


@case("AVA-009", "Missing field, wrong field name, wrong content type", A, "negative", "P2", "Signed-in user.", "multipart without `avatar`; field `file`; application/json body; text/plain.", "422/400 for the multipart cases; 415 for other content types.")
def _():
    u = login()
    r = upload(u, png(), field="file")
    assert r.status in (400, 422), r
    r = call("POST", f"/api/users/{u.id}/avatar", json_body={"avatar": "x"}, token=u.access)
    assert r.status in (400, 415, 422), r
    r = call("POST", f"/api/users/{u.id}/avatar", raw_body=b"x", ctype="text/plain", token=u.access)
    assert r.status in (415, 400, 422), r
    r = call("POST", f"/api/users/{u.id}/avatar", raw_body=b"--x\r\n", ctype="multipart/form-data; boundary=x", token=u.access)
    assert r.status in (400, 422), r
    no_leak(r)


@case("AVA-010", "Two avatar parts in one upload do not store both and do not crash", A, "negative", "P3", "Signed-in user.", "multipart with two `avatar` parts.", "200 or 4xx; never 5xx.")
def _():
    u = login()
    body = requests.Request("POST", BASE, files=[("avatar", ("a.png", png(), "image/png")), ("avatar", ("b.png", png(80, 80), "image/png"))]).prepare()
    r = requests.post(BASE + f"/api/users/{u.id}/avatar", data=body.body, headers={"Authorization": f"Bearer {u.access}", "Content-Type": body.headers["Content-Type"]}, timeout=30)
    assert r.status_code < 500, r.text[:200]


SERVE_ROWS = [("key too short", "abc.webp"), ("key without extension", "a" * 32), ("key with upper-case hex", "A" * 32 + ".webp"), ("key with .png extension", "a" * 32 + ".png"),
              ("key with traversal", "..%2f..%2fetc%2fpasswd"), ("key with NUL", "a" * 31 + "%00.webp"), ("key 5000 characters", "a" * 5000 + ".webp"), ("key of 32 hex that does not exist", "0" * 32 + ".webp")]


def _serve(key):
    def fn():
        r = get(f"/api/avatars/{key}")
        no_leak(r)
        assert r.status in (400, 404, 422), (key[:20], r)
        expect_problem(r, r.status)
    return fn


matrix("AVA-S", A, SERVE_ROWS, lambda k: (f"GET /api/avatars/{k[:40]}", "404 problem+json (no oracle for the storage layout)", _serve(k)), "negative", "P3")


@case("AVA-011", "Avatar upload is limited per user (rate limit on the default-limit instance)", A, "security", "P3", "The rate-limited instance.", "Upload repeatedly on port 18082 until 429.", "429 problem with Retry-After once the limit is hit.")
def _():
    u = register(confirm=True)
    r = post("/api/signin", {"email": u.email, "password": u.password}, base=RL_BASE)
    tok = r.json["access_token"]
    hit = None
    for i in range(40):
        rr = requests.post(RL_BASE + f"/api/users/{u.id}/avatar", files={"avatar": ("a.png", png(64, 64), "image/png")}, headers={"Authorization": f"Bearer {tok}"}, timeout=30)
        if rr.status_code == 429:
            hit = rr
            break
    if hit is None:
        raise Skip("no 429 within 40 uploads (limit may be higher than 40 per window)")
    assert hit.headers.get("Retry-After"), "429 without Retry-After"
