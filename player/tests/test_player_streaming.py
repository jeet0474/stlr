"""Web player memory and streaming, in a real browser (Microsoft Edge through Playwright).
  python player/tests/test_player_streaming.py
(needs Edge, ffmpeg on PATH or in FFMPEG, and `cargo build --release -p stlr-capi -p stlr-cli`.)

A long video (120 distinct 1080p photos, 2 s each with cross-fades, a 4-minute AAC track; about 40 MB) is served
by a local HTTP server that supports Range requests and counts every byte it sends. The player must:
  - open it after fetching only the header, the first pictures and the audio track (not the whole file);
  - keep only the pictures around the playing position decoded, while seeking through the whole video;
  - draw the right frame after each seek (vs the Rust renderer);
  - on a slow network, hold the clock and fire "waiting" until the pictures arrive, then "playing";
  - do the same for a local file picked through the player's file input (read in slices).
"""
import base64
import http.server
import io
import json
import os
import re
import shutil
import socketserver
import subprocess
import sys
import threading
import time
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
PLAYER = ROOT / "player"
OUT = ROOT / "target" / "player-tests" / "streaming"
CLI = ROOT / "target" / "release" / ("stlr.exe" if os.name == "nt" else "stlr")
FFMPEG = os.environ.get("FFMPEG") or shutil.which("ffmpeg")
sys.path.insert(0, str(ROOT / "bindings" / "python"))
import stlr  # noqa: E402

N, SCENE = 120, 2.0
DECODED = 1920 * 1080 * 4          # bytes of one decoded picture


def make_video():
    """Build long.stlr once (cached)."""
    out = OUT / "long.stlr"
    if out.exists():
        return out
    pics = OUT / "pics"
    pics.mkdir(parents=True, exist_ok=True)
    rng = np.random.default_rng(7)
    font = ImageFont.load_default(size=220)
    for i in range(N):
        y, x = np.mgrid[0:1080, 0:1920]
        base = np.stack([(x * 0.1 + i * 37) % 255, (y * 0.2 + i * 11) % 255, ((x + y) * 0.05 + i * 53) % 255], -1)
        img = Image.fromarray(np.clip(base + rng.normal(0, 18, base.shape), 0, 255).astype(np.uint8))
        ImageDraw.Draw(img).text((80, 700), f"{i:03d}", fill=(255, 255, 255), font=font, stroke_width=8, stroke_fill=(0, 0, 0))
        img.save(pics / f"{i:03d}.jpg", quality=90)
    subprocess.run([FFMPEG, "-y", "-v", "error", "-f", "lavfi", "-i", f"sine=frequency=330:duration={N * SCENE}",
                    "-c:a", "aac", "-b:a", "128k", str(OUT / "tone.m4a")], check=True)
    scenes = [{"t0": i * SCENE, "t1": (i + 1) * SCENE, "layers": [
        {"picture": f"pics/{i:03d}.jpg", "x": 0, "y": 0, "w": 1920, "h": 1080, **({"fi": 0.4} if i else {})}]}
        for i in range(N)]
    (OUT / "long.json").write_text(json.dumps({"canvas": [1920, 1080], "fps": 30, "scenes": scenes,
                                               "tracks": [{"file": "tone.m4a", "lang": "en"}]}), encoding="utf-8")
    subprocess.run([str(CLI), "build", str(OUT / "long.json"), str(out)], check=True)
    return out


class Server:
    """Serves the player at / and the video at /media/long.stlr, with Range support and byte counting."""

    def __init__(self, video):
        self.sent, self.requests, self.delay = 0, 0, 0.0
        server = self

        class Handler(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *a, **k):
                super().__init__(*a, directory=str(PLAYER), **k)

            def log_message(self, *a):
                pass

            def do_GET(self):
                if not self.path.startswith("/media/"):
                    return super().do_GET()
                data_len = video.stat().st_size
                m = re.match(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
                a = int(m.group(1)) if m else 0
                b = min(int(m.group(2)) if m and m.group(2) else data_len - 1, data_len - 1)
                if server.delay:
                    time.sleep(server.delay)
                with open(video, "rb") as f:
                    f.seek(a)
                    body = f.read(b - a + 1)
                self.send_response(206 if m else 200)
                self.send_header("Content-Type", "application/octet-stream")
                self.send_header("Accept-Ranges", "bytes")
                self.send_header("Content-Length", str(len(body)))
                if m:
                    self.send_header("Content-Range", f"bytes {a}-{b}/{data_len}")
                self.end_headers()
                self.wfile.write(body)
                server.sent += len(body)
                server.requests += 1

        socketserver.ThreadingTCPServer.allow_reuse_address = True
        self.httpd = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Handler)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()


def psnr(a, b):
    m = ((a.astype(float) - b.astype(float)) ** 2).mean()
    return 99.0 if m == 0 else 10 * np.log10(255 ** 2 / m)


def main():
    video = make_video()
    size = video.stat().st_size
    print(f"{video.name}: {size / 1e6:.1f} MB, {N} pictures; all decoded at once would be {N * DECODED / 1e9:.2f} GB")
    failures = []

    def ok(cond, msg):
        print(("PASS " if cond else "FAIL ") + msg)
        if not cond:
            failures.append(msg)

    srv = Server(video)
    with sync_playwright() as pw, stlr.Decoder(video) as ref:
        browser = pw.chromium.launch(channel="msedge", args=["--autoplay-policy=no-user-gesture-required"])
        page = browser.new_page(viewport={"width": 1600, "height": 1000})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(f"http://127.0.0.1:{srv.port}/index.html")
        page.evaluate("window.__ev = []; for (const n of ['waiting', 'playing', 'seeked']) video.addEventListener(n, () => __ev.push([n, performance.now()]))")

        def frame():
            data = page.evaluate("document.getElementById('stlrCanvas').toDataURL('image/png')").split(",")[1]
            return np.asarray(Image.open(io.BytesIO(base64.b64decode(data))).convert("RGB"))

        def seek(t):
            page.evaluate(f"async () => {{ video.currentTime = {t}; await stlr.ready(); }}")

        stats = lambda: page.evaluate("JSON.parse(JSON.stringify(stlr.stats))")  # noqa: E731

        # ---- 1. open over HTTP
        t0 = time.time()
        page.evaluate("stlr.open('/media/long.stlr')")
        opened = srv.sent
        page.wait_for_function("stlr.stats.audioSeconds > 0", timeout=30_000)
        ok(opened < 0.15 * size, f"open fetched {opened / 1e6:.2f} MB of {size / 1e6:.1f} MB "
                                 f"({opened / size:.1%}: header, index, timeline, first pictures, audio track) in {time.time() - t0:.1f} s")
        ok(abs(page.evaluate("stlr.stats.audioSeconds") - N * SCENE) < 0.2, f"audio track plays from the file: {page.evaluate('stlr.stats.audioSeconds'):.1f} s")

        # ---- 2. play, then seek through the whole video
        page.evaluate("video.play()")
        time.sleep(3)
        ok(2.0 < page.evaluate("video.currentTime") < 4.5, f"plays: {page.evaluate('video.currentTime'):.2f} s after 3 s")
        page.evaluate("video.pause()")
        scores, resident = [], []
        for t in [30.3, 75.1, 120.9, 161.25, 200.7, 238.5, 12.2, 99.9]:
            seek(t)
            s = stats()
            resident.append(s["picturesResident"])
            want = np.frombuffer(ref.render(t), np.uint8).reshape(1080, 1920, 4)[:, :, :3]
            scores.append(psnr(frame(), want))
        s = stats()
        ok(min(scores) >= 30, f"frames after seeks match the Rust renderer: min {min(scores):.1f} dB, mean {np.mean(scores):.1f} dB")
        ok(s["maxPicturesResident"] <= 20,
           f"decoded pictures at most {s['maxPicturesResident']} at a time ({s['maxPictureBytesResident'] / 1e6:.0f} MB) "
           f"of {N} ({N * DECODED / 1e6:.0f} MB); resident after each seek {resident}")
        ok(s["picturesReleased"] > 0 and s["picturesLoaded"] < N, f"{s['picturesLoaded']} pictures decoded, {s['picturesReleased']} released")
        ok(srv.sent < 0.6 * size, f"after 8 seeks the player has fetched {srv.sent / 1e6:.1f} MB of {size / 1e6:.1f} MB "
                                  f"in {srv.requests} requests")

        # ---- 3. slow network: the clock holds while pictures load
        srv.delay = 1.5
        page.evaluate("__ev.length = 0")
        seek(60.0)   # wait for this frame first, so the stall happens during playback below
        page.evaluate("__ev.length = 0; video.play(); setTimeout(() => { video.currentTime = 180.3; }, 300)")
        time.sleep(0.9)
        held = page.evaluate("video.currentTime")
        time.sleep(0.7)
        held2 = page.evaluate("video.currentTime")
        page.wait_for_function("__ev.some((e) => e[0] === 'playing')", timeout=30_000)
        time.sleep(1.0)
        after = page.evaluate("video.currentTime")
        ev = [e[0] for e in page.evaluate("__ev")]
        ok("waiting" in ev and ev.index("waiting") < ev.index("playing"), f"slow network: events {ev}")
        ok(abs(held2 - held) < 0.05 and 180.2 < held < 180.5, f"clock holds while waiting ({held:.2f} -> {held2:.2f} s)")
        ok(after > held2 + 0.5, f"then plays on ({held2:.2f} -> {after:.2f} s)")
        page.evaluate("video.pause()")
        srv.delay = 0.0

        # ---- 4. a local file through the player's own file input (read in slices)
        page.evaluate("stlr.close()")
        page.set_input_files("#fileInput", [str(video)])
        page.wait_for_function("stlr.active && document.getElementById('status').textContent === ''", timeout=60_000)
        page.evaluate("video.pause()")
        local_open = page.evaluate("stlr.stats.bytesRead")
        for t in [50.5, 150.5, 230.5]:
            seek(t)
        s = stats()
        ok(local_open < 0.15 * size, f"local file: open read {local_open / 1e6:.2f} MB of {size / 1e6:.1f} MB")
        ok(s["maxPicturesResident"] <= 20, f"local file: at most {s['maxPicturesResident']} pictures decoded at a time")
        heap = page.evaluate("performance.memory ? performance.memory.usedJSHeapSize : 0")
        ok(heap < 200e6, f"JavaScript heap {heap / 1e6:.0f} MB (the {size / 1e6:.0f} MB file is not in memory)")
        ok(not errors, "no page errors" + ("" if not errors else ": " + "; ".join(errors)))
        page.screenshot(path=str(OUT / "streaming.png"))
        browser.close()
    srv.httpd.shutdown()
    print(f"\n{'ALL PASS' if not failures else f'{len(failures)} FAILED'}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
