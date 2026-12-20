#!/usr/bin/env python3
"""Fake MAL server to test the app without an account (dev only).

    python3 tools/fakemal.py [port]
    BAKASWIPE_API_BASE=http://127.0.0.1:8765/v2 BAKASWIPE_OAUTH_BASE=http://127.0.0.1:8765/v1/oauth2 bakaswipe

Generated catalog (fixed seed), in-memory user list, generated posters (Pillow if available).
"""
import io
import json
import os
import random
import sys
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8765
# URL as seen by the app (Android emulator: adb reverse tcp:8765 tcp:8765, then 127.0.0.1)
BASE = os.environ.get("FAKEMAL_PUBLIC", f"http://127.0.0.1:{PORT}")
rnd = random.Random(42)

SYL = ["ka", "shi", "ro", "mi", "na", "to", "ra", "ki", "yu", "ze", "no", "ha", "su", "ri", "ko", "me", "da", "sen"]
WORDS = ["Chronicle", "Academy", "Blade", "Requiem", "Star", "Garden", "Hunter", "Dream", "Shadow", "Melody"]
GENRES = ["Action", "Adventure", "Comedy", "Drama", "Fantasy", "Romance", "Sci-Fi", "Slice of Life", "Mystery", "Sports"]
STUDIOS = ["Bones", "Madhouse", "Sunrise", "Kyoto Animation", "MAPPA", "Wit Studio", "Trigger"]
TYPES = ["tv"] * 6 + ["movie", "ova", "ona", "special", "tv_special", "music"]
SEASONS = ["winter", "spring", "summer", "fall"]


def name():
    jp = "".join(rnd.choice(SYL) for _ in range(rnd.randint(2, 4))).capitalize()
    return f"{jp} no {rnd.choice(SYL).capitalize()}{rnd.choice(SYL)}", f"{rnd.choice(WORDS)} {rnd.choice(WORDS)}"


CATALOGUE = []
for i in range(1, 601):
    jp, en = name()
    t = rnd.choice(TYPES)
    CATALOGUE.append({
        "id": i,
        "title": jp,
        "alternative_titles": {"en": en if rnd.random() < 0.8 else ""},
        "main_picture": {"medium": f"{BASE}/img/{i}.png?s=m", "large": f"{BASE}/img/{i}.png"},
        "start_season": {"year": rnd.randint(1985, 2026), "season": rnd.choice(SEASONS)},
        "mean": round(rnd.uniform(5.5, 9.2), 2),
        "genres": [{"id": j, "name": g} for j, g in enumerate(rnd.sample(GENRES, rnd.randint(1, 4)))],
        "num_episodes": 1 if t == "movie" else rnd.choice([0, 12, 13, 24, 26, 50]),
        "media_type": t,
        "synopsis": " ".join(["A tale of adventure and friendship where nothing goes as planned."] * rnd.randint(1, 6)),
        "studios": [{"id": 1, "name": rnd.choice(STUDIOS)}],
    })
BY_ID = {a["id"]: a for a in CATALOGUE}
POPULAR = sorted(CATALOGUE, key=lambda a: -a["mean"])

STATUSES = ["completed", "watching", "plan_to_watch", "on_hold", "dropped"]
LIST = {}
for k, a in enumerate(rnd.sample(CATALOGUE, 45)):
    st = rnd.choice(STATUSES + ["completed"] * 3)
    LIST[a["id"]] = {
        "status": st,
        "score": rnd.choice([0, 5, 6, 7, 7, 8, 8, 8, 9, 10]) if st != "plan_to_watch" else 0,
        "num_episodes_watched": a["num_episodes"] if st == "completed" else rnd.randint(0, 6),
        "updated_at": f"2026-{1 + k % 12:02d}-{1 + k % 28:02d}T12:00:00+00:00",
    }

PALETTE = [(91, 192, 222), (255, 93, 115), (76, 209, 138), (255, 200, 61), (150, 110, 255), (255, 140, 60)]


def poster(i, small):
    w, h = (225, 320) if small else (425, 600)
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError:
        return None
    c1, c2 = PALETTE[i % len(PALETTE)], PALETTE[(i * 7 + 3) % len(PALETTE)]
    img = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(img)
    for y in range(h):
        t = y / h
        d.line([(0, y), (w, y)], fill=tuple(int(c1[k] * (1 - t) + c2[k] * t) for k in range(3)))
    try:
        font = ImageFont.truetype("/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf", w // 5)
    except OSError:
        font = ImageFont.load_default()
    d.text((w // 2, h // 3), f"#{i}", fill=(255, 255, 255), font=font, anchor="mm")
    buf = io.BytesIO()
    img.save(buf, "JPEG", quality=85)
    return buf.getvalue()


def node(a):
    return dict(a)


class H(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        sys.stderr.write("fakemal: " + fmt % args + "\n")

    def send(self, code, body, ctype="application/json"):
        if isinstance(body, (dict, list)):
            body = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def form(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n).decode()
        sys.stderr.write(f"fakemal: {self.command} body: {body}\n")
        return dict(urllib.parse.parse_qsl(body))

    def do_GET(self):
        u = urllib.parse.urlparse(self.path)
        q = dict(urllib.parse.parse_qsl(u.query))
        p = u.path
        if p.startswith("/img/"):
            img = poster(int(p[5:].split(".")[0]), q.get("s") == "m")
            return self.send(200, img, "image/jpeg") if img else self.send(404, b"", "text/plain")
        if p == "/v1/oauth2/authorize":
            # Sign-in accepted right away: redirect to the app
            self.send_response(302)
            self.send_header("Location", f"{q.get('redirect_uri', 'bakaswipe://oauth')}?code=fake&state={q.get('state', '')}")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if p == "/v2/users/@me":
            return self.send(200, {"id": 1, "name": "Tester"})
        if p == "/v2/users/@me/animelist":
            data = [{"node": node(BY_ID[i]), "list_status": s} for i, s in LIST.items()]
            return self.send(200, {"data": data, "paging": {}})
        if p == "/v2/anime/ranking":
            kind, off, lim = q.get("ranking_type"), int(q.get("offset", 0)), int(q.get("limit", 50))
            src = POPULAR if kind == "bypopularity" else [a for a in POPULAR if a["media_type"] == kind]
            return self.send(200, {"data": [{"node": node(a)} for a in src[off:off + lim]], "paging": {}})
        if p.startswith("/v2/anime/season/"):
            _, _, _, _, year, season = p.split("/")
            lim = int(q.get("limit", 50))
            src = [a for a in POPULAR if a["start_season"]["year"] == int(year)]
            return self.send(200, {"data": [{"node": node(a)} for a in src[:lim]], "paging": {}})
        self.send(404, {"error": "not_found"})

    def do_PUT(self):
        aid = int(self.path.split("/")[3])
        f = self.form()
        # Like MAL: a new entry without a status defaults to "watching"
        s = LIST.setdefault(aid, {"status": "watching", "score": 0, "num_episodes_watched": 0})
        s["status"] = f.get("status", s["status"])
        s["score"] = int(f.get("score", s["score"]))
        s["num_episodes_watched"] = int(f.get("num_watched_episodes", s["num_episodes_watched"]))
        s["updated_at"] = "2026-12-31T00:00:00+00:00"
        self.send(200, s)

    do_PATCH = do_PUT

    def do_DELETE(self):
        aid = int(self.path.split("/")[3])
        self.send(200 if LIST.pop(aid, None) else 404, [])

    def do_POST(self):
        if self.path.startswith("/v1/oauth2/token"):
            self.form()
            return self.send(200, {"access_token": "fake-access", "refresh_token": "fake-refresh", "expires_in": 3600})
        self.send(404, {"error": "not_found"})


if __name__ == "__main__":
    print(f"fakemal on {BASE}", flush=True)
    ThreadingHTTPServer((os.environ.get("FAKEMAL_BIND", "127.0.0.1"), PORT), H).serve_forever()
