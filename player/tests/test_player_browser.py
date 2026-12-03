"""End-to-end test of the web player in a real browser (Microsoft Edge through Playwright), on real .stlr files.
  python player/tests/test_player_browser.py [file.stlr ...] [file.mp4]
(default: the fixtures, built with `stlr build`; needs Edge, ffprobe on PATH or in FFPROBE, and the C library built.)
Loads every file through the player's own file input and checks, per file:
  opens without errors; duration; frames on the canvas vs the Rust renderer (PSNR); the audio track decoded by the
  browser; playback advances and ends; captions toggle. Then an MP4 plays in the same player (the .stlr is released).
Screenshots go to target/player-tests/browser/.
"""
import base64
import io
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

import numpy as np
from PIL import Image
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
PLAYER = ROOT / "player"
sys.path.insert(0, str(ROOT / "bindings" / "python"))
import stlr  # noqa: E402

FFPROBE = os.environ.get("FFPROBE") or shutil.which("ffprobe")
ARGS = [Path(a).resolve() for a in sys.argv[1:]]
FILES = [a for a in ARGS if a.suffix == ".stlr"] or sorted((ROOT / "player" / "tests" / "fixtures").glob("*.stlr"))
MP4 = next((a for a in ARGS if a.suffix != ".stlr"), None)
SHOTS = ROOT / "target" / "player-tests" / "browser"
MIN_PSNR = 30.0   # the browser scales pictures with its own filter; a wrong picture or position scores far lower


def psnr(a, b):
    m = ((a.astype(float) - b.astype(float)) ** 2).mean()
    return 99.0 if m == 0 else 10 * np.log10(255 ** 2 / m)


def audio_seconds(path):
    with stlr.Decoder(path) as d:
        t = next((t for t in d.tracks if t["type"] == "audio"), None)
        if not t:
            return 0.0
        tmp = SHOTS / "track.bin"
        tmp.write_bytes(d.track_data(t["id"]))
    out = subprocess.run([FFPROBE, "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(tmp)],
                         capture_output=True, text=True, check=True).stdout
    return float(out.strip())


def main():
    SHOTS.mkdir(parents=True, exist_ok=True)
    failures, errors = [], []

    def ok(cond, msg):
        print(("PASS " if cond else "FAIL ") + msg)
        if not cond:
            failures.append(msg)

    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge", args=["--autoplay-policy=no-user-gesture-required"])
        page = browser.new_page(viewport={"width": 1600, "height": 1000})
        page.on("pageerror", lambda e: errors.append(f"pageerror: {e}"))
        page.on("console", lambda m: m.type == "error" and errors.append(f"console: {m.text}"))
        page.on("dialog", lambda d: (errors.append(f"dialog: {d.message}"), d.dismiss()))
        page.goto((PLAYER / "index.html").as_uri())
        page.set_input_files("#fileInput", [str(f) for f in FILES + ([MP4] if MP4 else [])])
        page.wait_for_function("document.querySelectorAll('#playlist .item').length > 0")
        names = page.eval_on_selector_all("#playlist .item", "els => els.map(e => e.title.split(' - ')[0])")
        ok(len(names) == len(FILES) + bool(MP4), f"playlist lists all {len(FILES) + bool(MP4)} files")

        canvas = lambda: np.asarray(Image.open(io.BytesIO(base64.b64decode(  # noqa: E731
            page.evaluate("document.getElementById('stlrCanvas').toDataURL('image/png')").split(",")[1]))).convert("RGB"))

        for f in FILES:
            print(f"\n== {f.name} ({f.stat().st_size / 1e6:.1f} MB)")
            n_err = len(errors)
            t0 = time.time()
            page.click(f"#playlist .item >> nth={names.index(f.name)}")
            page.wait_for_function(f"stlr.active && document.getElementById('nowPlaying').textContent === {f.name!r}"
                                   " && document.getElementById('status').textContent === ''", timeout=120_000)
            page.evaluate("video.pause()")
            ok(True, f"opened in {time.time() - t0:.1f} s")
            with stlr.Decoder(f) as d:
                vis = d.timeline.get("visual", d.timeline)   # prototype files keep the version 1 layout
                dur, fps, (w, h), runs = vis["dur"], vis["fps"], d.info["canvas"], d.runs()
                ok(abs(page.evaluate("video.duration") - dur) < 1e-6, f"duration {dur:.2f} s")
                scores, times = [], []
                for i in np.linspace(0, len(runs) - 1, min(5, len(runs))).astype(int):
                    t = (runs[i][0] + 0.5) / fps
                    page.evaluate(f"async () => {{ video.currentTime = {t}; await stlr.ready(); }}")
                    want = np.frombuffer(d.render(t), np.uint8).reshape(h, w, 4)[:, :, :3]
                    scores.append(psnr(canvas(), want))
                    times.append(t)
                ok(min(scores) >= MIN_PSNR, f"canvas vs Rust renderer: min {min(scores):.1f} dB, mean {np.mean(scores):.1f} dB "
                                            f"over {len(scores)} frames" + ("" if min(scores) >= MIN_PSNR else
                                            f" (per frame: {', '.join(f'{t:.3f} s {x:.1f}' for t, x in zip(times, scores))})"))
            want_audio = audio_seconds(f)
            if want_audio:   # the <audio> element reads the track's header in the background
                page.wait_for_function("stlr.stats.audioSeconds > 0", timeout=30_000)
            got_audio = page.evaluate("stlr.stats.audioSeconds")
            ok(abs(got_audio - want_audio) < 0.1, f"browser reads the audio track: {got_audio:.2f} s (file {want_audio:.2f} s)")

            page.evaluate("video.currentTime = 1; video.play()")
            time.sleep(1.5)
            now = page.evaluate("video.currentTime")
            ok(not page.evaluate("video.paused") and 2.0 < now < 3.5, f"playback advances: 1.0 -> {now:.2f} s after 1.5 s")
            page.evaluate("window.__ended = false; video.addEventListener('ended', () => { window.__ended = true; }, { capture: true, once: true })")
            page.evaluate(f"async () => {{ video.pause(); video.currentTime = {dur / 2}; await stlr.ready(); }}")
            page.mouse.move(800, 400)
            page.screenshot(path=str(SHOTS / f"{f.stem}.png"))
            page.evaluate(f"video.currentTime = {dur - 0.4}; video.play()")
            page.wait_for_function("window.__ended === true", timeout=5_000)
            ok(True, "plays to the end: 'ended' fired")
            # the player then moves on to the next playlist item by itself; let that load finish before going on
            page.wait_for_function("document.getElementById('status').textContent === ''", timeout=120_000)
            page.click(f"#playlist .item >> nth={names.index(f.name)}")
            page.wait_for_function(f"stlr.active && document.getElementById('nowPlaying').textContent === {f.name!r}"
                                   " && document.getElementById('status').textContent === ''", timeout=120_000)
            page.evaluate("video.pause()")

            if page.evaluate("document.getElementById('ccBtn').style.display") == "":
                changed = False
                for i in np.linspace(0, len(runs) - 1, 6).astype(int):
                    page.evaluate(f"async () => {{ video.currentTime = {(runs[i][0] + 0.5) / fps}; await stlr.ready(); }}")
                    before = canvas()
                    page.click("#ccBtn")
                    after = canvas()
                    page.click("#ccBtn")
                    if (before != after).any():
                        changed = True
                        page.click("#ccBtn")
                        page.screenshot(path=str(SHOTS / f"{f.stem}_captions.png"))
                        page.click("#ccBtn")
                        break
                ok(changed, "CC button shows captions on the canvas")
            ok(len(errors) == n_err, "no errors in the page" + ("" if len(errors) == n_err else ": " + "; ".join(errors[n_err:])))

        if MP4:
            print(f"\n== {MP4.name} after the .stlr files")
            page.click(f"#playlist .item >> nth={names.index(MP4.name)}")
            page.wait_for_function("!stlr.active && video.readyState >= 1", timeout=30_000)
            ok(page.evaluate("getComputedStyle(document.getElementById('stlrCanvas')).display") == "none"
               and page.evaluate("getComputedStyle(video).display") != "none", "MP4 plays in the plain <video>, canvas hidden")
            time.sleep(1.0)
            ok(page.evaluate("video.currentTime") > 0.3, f"MP4 advances ({page.evaluate('video.currentTime'):.2f} s)")
        ok(not errors, "no errors overall")
        browser.close()

    print(f"\n{'ALL PASS' if not failures else f'{len(failures)} FAILED'}; screenshots in {SHOTS}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
