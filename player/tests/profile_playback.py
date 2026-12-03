"""Playback cost of the web player, the same video as .stlr and as .mp4, in Edge through Playwright.
  python player/tests/profile_playback.py FILE.stlr FILE.mp4 [...]

For each file: open time, seek time, and while playing a few windows of the video:
  - frame pacing (requestAnimationFrame intervals) and long main-thread tasks;
  - main-thread busy time (Chrome's TaskDuration) and CPU of all browser processes (psutil);
  - for .stlr, where the main thread goes: draw-list calls into the decoder, drawImage, picture decodes;
  - for .mp4, the frames the browser dropped.
Prints a log line per window and a summary table; nothing passes or fails.
"""
import json
import sys
import time
from pathlib import Path

import psutil
from playwright.sync_api import sync_playwright

PLAYER = Path(__file__).resolve().parents[1]
WINDOWS = [0.1, 0.35, 0.6, 0.85]   # where to play, as fractions of the duration
SECONDS = 6.0                      # per window

HOOKS = """(() => {
  const P = window.__prof = { frameCalls: 0, frameMs: 0, drawImages: 0, drawImageMs: 0, bitmaps: 0, bitmapMs: 0,
                              raf: [], longTasks: 0, longTaskMs: 0 };
  if (typeof STLR !== 'undefined') {
    const f = STLR.Decoder.prototype.frame;
    STLR.Decoder.prototype.frame = function (t) { const s = performance.now(); try { return f.call(this, t); }
      finally { P.frameCalls++; P.frameMs += performance.now() - s; } };
  }
  const di = CanvasRenderingContext2D.prototype.drawImage;
  CanvasRenderingContext2D.prototype.drawImage = function (...a) { const s = performance.now(); try { return di.apply(this, a); }
    finally { P.drawImages++; P.drawImageMs += performance.now() - s; } };
  const cib = window.createImageBitmap;
  window.createImageBitmap = function (...a) { const s = performance.now();
    return cib.apply(this, a).then((b) => { P.bitmaps++; P.bitmapMs += performance.now() - s; return b; }); };
  new PerformanceObserver((l) => { for (const e of l.getEntries()) { P.longTasks++; P.longTaskMs += e.duration; } })
    .observe({ type: 'longtask', buffered: false });
  let last = 0;
  const loop = (t) => { if (last) P.raf.push(t - last); last = t; requestAnimationFrame(loop); };
  requestAnimationFrame(loop);
})()"""

RESET = "Object.assign(__prof, {frameCalls:0,frameMs:0,drawImages:0,drawImageMs:0,bitmaps:0,bitmapMs:0,raf:[],longTasks:0,longTaskMs:0})"


def browser_cpu():
    """CPU seconds of every Edge process started by Playwright."""
    total = 0.0
    for p in psutil.process_iter(["name", "cmdline"]):
        try:
            if (p.info["name"] or "").lower().startswith("msedge") and any("playwright" in a for a in p.info["cmdline"] or []):
                c = p.cpu_times()
                total += c.user + c.system
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            pass
    return total


def main():
    files = [Path(a).resolve() for a in sys.argv[1:]]
    rows = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge", args=["--autoplay-policy=no-user-gesture-required"])
        page = browser.new_page(viewport={"width": 1600, "height": 1000})
        cdp = page.context.new_cdp_session(page)
        cdp.send("Performance.enable")
        metrics = lambda: {m["name"]: m["value"] for m in cdp.send("Performance.getMetrics")["metrics"]}  # noqa: E731
        page.goto((PLAYER / "index.html").as_uri())
        page.evaluate(HOOKS)
        page.set_input_files("#fileInput", [str(f) for f in files])
        page.wait_for_function("document.querySelectorAll('#playlist .item').length >= %d" % len(files))
        names = page.eval_on_selector_all("#playlist .item", "els => els.map(e => e.title.split(' - ')[0])")
        for f in files:
            is_stlr = f.suffix == ".stlr"
            page.wait_for_function("document.getElementById('status').textContent === ''", timeout=60_000)
            t0 = time.time()
            page.click(f"#playlist .item >> nth={names.index(f.name)}")
            page.wait_for_function("document.getElementById('nowPlaying').textContent === %s && (stlr.active || video.readyState >= 1)"
                                   " && document.getElementById('status').textContent === ''" % json.dumps(f.name), timeout=60_000)
            if is_stlr:
                page.evaluate("stlr.ready()")
            page.evaluate("video.pause()")
            opened = time.time() - t0
            dur = page.evaluate("video.duration")
            seeks = []
            for frac in (0.5, 0.2, 0.9, 0.4):
                s = time.time()
                page.evaluate("async (t) => { video.currentTime = t; await new Promise((r) => video.addEventListener('seeked', r, {once: true})); }",
                              dur * frac)
                seeks.append(time.time() - s)
            print(f"\n== {f.name}: {f.stat().st_size / 1e6:.1f} MB, {dur:.0f} s; open {opened * 1000:.0f} ms; "
                  f"seeks {', '.join(f'{x * 1000:.0f}' for x in seeks)} ms")
            agg = {"busy": 0.0, "cpu": 0.0, "wall": 0.0, "jank": 0, "frames": 0, "long": 0, "frameMs": 0.0, "frameCalls": 0,
                   "drawMs": 0.0, "draws": 0, "bitmapMs": 0.0, "bitmaps": 0, "dropped": 0, "decoded": 0, "worst": 0.0}
            for frac in WINDOWS:
                page.evaluate("async (t) => { video.currentTime = t; await new Promise((r) => video.addEventListener('seeked', r, {once: true})); }",
                              dur * frac)
                q0 = page.evaluate("video.getVideoPlaybackQuality ? video.getVideoPlaybackQuality().droppedVideoFrames : 0") if not is_stlr else 0
                f0 = page.evaluate("video.getVideoPlaybackQuality ? video.getVideoPlaybackQuality().totalVideoFrames : 0") if not is_stlr else 0
                page.evaluate(RESET)
                m0, c0, w0 = metrics(), browser_cpu(), time.time()
                page.evaluate("video.play()")
                time.sleep(SECONDS)
                page.evaluate("video.pause()")
                m1, c1, wall = metrics(), browser_cpu(), time.time() - w0
                p = page.evaluate("__prof")
                raf = sorted(p["raf"])
                busy = m1["TaskDuration"] - m0["TaskDuration"]
                cpu = c1 - c0
                jank = sum(1 for x in raf if x > 34)
                dropped = decoded = 0
                if not is_stlr:
                    dropped = page.evaluate("video.getVideoPlaybackQuality().droppedVideoFrames") - q0
                    decoded = page.evaluate("video.getVideoPlaybackQuality().totalVideoFrames") - f0
                worst = raf[-1] if raf else 0
                print(f"  @{dur * frac:6.1f} s: main thread busy {busy / wall:5.1%}, browser CPU {cpu / wall:6.1%} of a core, "
                      f"{len(raf) / wall:4.0f} rAF/s, worst gap {worst:4.0f} ms, gaps >34 ms {jank}, long tasks {p['longTasks']}"
                      + (f"; decoder.frame {p['frameCalls']}x {p['frameMs']:.0f} ms, drawImage {p['drawImages']}x {p['drawImageMs']:.0f} ms, "
                         f"bitmaps {p['bitmaps']}x {p['bitmapMs']:.0f} ms" if is_stlr else f"; video frames {decoded}, dropped {dropped}"))
                for k, v in (("busy", busy), ("cpu", cpu), ("wall", wall), ("jank", jank), ("frames", len(raf)), ("long", p["longTasks"]),
                             ("frameMs", p["frameMs"]), ("frameCalls", p["frameCalls"]), ("drawMs", p["drawImageMs"]),
                             ("draws", p["drawImages"]), ("bitmapMs", p["bitmapMs"]), ("bitmaps", p["bitmaps"]),
                             ("dropped", dropped), ("decoded", decoded)):
                    agg[k] += v
                agg["worst"] = max(agg["worst"], worst)
            heap = metrics()["JSHeapUsedSize"]
            rows.append((f.name, opened, max(seeks), agg, heap))
        browser.close()

    print("\n| File | Open | Slowest seek | Main thread busy | Browser CPU (of one core) | Worst frame gap | Gaps > 34 ms | Long tasks | JS heap |")
    print("|---|---|---|---|---|---|---|---|---|")
    for name, opened, seek, a, heap in rows:
        print(f"| {name} | {opened * 1000:.0f} ms | {seek * 1000:.0f} ms | {a['busy'] / a['wall']:.1%} | {a['cpu'] / a['wall']:.1%} | "
              f"{a['worst']:.0f} ms | {a['jank']} of {a['frames']} | {a['long']} | {heap / 1e6:.1f} MB |")


if __name__ == "__main__":
    main()
