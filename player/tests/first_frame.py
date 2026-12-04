"""Time to the first frame over a slow connection: the same video as .stlr (web player) and as .mp4 (<video>), in Edge.

A local HTTP server with Range support serves the player and the files; Edge's network throttling (DevTools protocol)
sets the connection. For each file and connection, in a fresh browser page:
  .stlr  time from stlr.open(url) until the first frame is drawn (stlr.ready());
  .mp4   time from setting <video>.src until its first frame is decoded ('loadeddata').
Then it calls play() and records when playback has run 0.2 s ("start_s": what a viewer waits before the video
plays with its sound). It also records the bytes the browser received over the network until playback ran (DevTools events; the
player's own in-memory blob: reads are not counted). Each case runs 3 times; the median is reported.

  python player/tests/first_frame.py a.stlr a.mp4 b.stlr b.mp4 ...   -> a table on stdout, rows as JSON lines
"""
import json
import re
import socketserver
import http.server
import statistics
import sys
import threading
import time
from pathlib import Path

from playwright.sync_api import sync_playwright

PLAYER = Path(__file__).resolve().parents[1]
NETWORKS = {   # download, upload in bytes per second; latency in ms (round trip added per request)
    "4G (9 Mbit/s, 170 ms)": (9e6 / 8, 1.5e6 / 8, 170),
    "3G (1.6 Mbit/s, 300 ms)": (1.6e6 / 8, 0.75e6 / 8, 300),
}
RUNS = 3


class Server:
    """Serves the player at / and any file passed in at /media/<name>, with Range support and byte counting."""

    def __init__(self, files):
        self.sent = 0
        files = {Path(f).name: Path(f) for f in files}
        server = self

        class Handler(http.server.SimpleHTTPRequestHandler):
            def __init__(self, *a, **k):
                super().__init__(*a, directory=str(PLAYER), **k)

            def log_message(self, *a):
                pass

            def do_GET(self):
                if not self.path.startswith("/media/"):
                    return super().do_GET()
                path = files[self.path[len("/media/"):]]
                size = path.stat().st_size
                m = re.match(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
                a = int(m.group(1)) if m else 0
                b = min(int(m.group(2)) if m and m.group(2) else size - 1, size - 1)
                with open(path, "rb") as f:
                    f.seek(a)
                    body = f.read(b - a + 1)
                self.send_response(206 if m else 200)
                self.send_header("Content-Type", "video/mp4" if path.suffix == ".mp4" else "application/octet-stream")
                self.send_header("Accept-Ranges", "bytes")
                self.send_header("Content-Length", str(len(body)))
                if m:
                    self.send_header("Content-Range", f"bytes {a}-{b}/{size}")
                self.end_headers()
                try:
                    self.wfile.write(body)
                    server.sent += len(body)
                except ConnectionError:   # the browser may stop reading once it has what it needs
                    pass

        socketserver.ThreadingTCPServer.allow_reuse_address = True
        self.httpd = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Handler)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()


RUN_JS = """(el, t) => new Promise((ok) => { el.play(); const c = () => el.currentTime > 0.2 ? ok(performance.now() - t - 200)
  : setTimeout(c, 20); c(); })"""
STLR_JS = """async (url) => { const t = performance.now(); await stlr.open(url); await stlr.ready();
  const first = performance.now() - t; return [first, await (""" + RUN_JS + """)(video, t)]; }"""
MP4_JS = """(url) => new Promise((ok, fail) => { const v = document.createElement('video'); v.preload = 'auto';
  const t = performance.now(); v.addEventListener('loadeddata', () => { const first = performance.now() - t;
    (""" + RUN_JS + """)(v, t).then((start) => ok([first, start])); }, { once: true });
  v.addEventListener('error', () => fail(new Error('video error ' + (v.error && v.error.code))), { once: true });
  v.src = url; document.body.appendChild(v); })"""


def main():
    files = sys.argv[1:]
    srv = Server(files)
    rows = []
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge", args=["--autoplay-policy=no-user-gesture-required"])
        for net, (down, up, rtt) in NETWORKS.items():
            for f in files:
                name = Path(f).name
                ms, starts, sent = [], [], []
                for _ in range(RUNS):
                    ctx = browser.new_context(viewport={"width": 1280, "height": 800})
                    page = ctx.new_page()
                    page.goto(f"http://127.0.0.1:{srv.port}/index.html")   # the player page loads unthrottled
                    cdp = ctx.new_cdp_session(page)
                    cdp.send("Network.enable")
                    cdp.send("Network.setCacheDisabled", {"cacheDisabled": True})
                    cdp.send("Network.emulateNetworkConditions", {"offline": False, "latency": rtt,
                                                                  "downloadThroughput": down, "uploadThroughput": up})
                    got, net_ids = [], set()   # only requests over the network: not blob: URLs the player makes locally
                    cdp.on("Network.requestWillBeSent", lambda e: e["request"]["url"].startswith("http") and net_ids.add(e["requestId"]))
                    cdp.on("Network.dataReceived", lambda e: e["requestId"] in net_ids and got.append(e.get("encodedDataLength") or e["dataLength"]))
                    first, start = page.evaluate(STLR_JS if name.endswith(".stlr") else MP4_JS, f"/media/{name}")
                    ms.append(first)
                    starts.append(start)
                    sent.append(sum(got))
                    ctx.close()
                row = {"network": net, "file": name, "size_MB": round(Path(f).stat().st_size / 1e6, 2),
                       "first_frame_s": round(statistics.median(ms) / 1000, 2), "start_s": round(statistics.median(starts) / 1000, 2), "bytes_before_MB": round(statistics.median(sent) / 1e6, 2)}
                rows.append(row)
                print(json.dumps(row), flush=True)
        browser.close()
    print()
    for r in rows:
        print(f"{r['network']:<26} {r['file']:<22} {r['size_MB']:>7.2f} MB  first frame {r['first_frame_s']:>6.2f} s  "
              f"plays {r['start_s']:>6.2f} s  received {r['bytes_before_MB']:.2f} MB")


if __name__ == "__main__":
    main()
