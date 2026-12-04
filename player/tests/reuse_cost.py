"""Double work in the web player: how often pictures are fetched and decoded again when they come back.

Each file is opened over local HTTP (Range requests) and played through by seeking 1 second at a time and waiting
until each frame is on screen. Reported per file:
  pictures   distinct pictures the video uses, and their stored size
  decoded    pictures decoded (more than "pictures" = decoded again after being released)
  fetched    bytes the player read from the file, and range requests
  memory     most decoded picture bytes held at once

  python player/tests/reuse_cost.py a.stlr b.stlr ...
"""
import json
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

sys.path.insert(0, str(Path(__file__).resolve().parent))
from first_frame import Server  # noqa: E402

PLAY = """async () => {
  const d = video.duration;
  for (let t = 0.5; t < d; t += 1) { video.currentTime = t; await stlr.ready(); }
  return JSON.parse(JSON.stringify(stlr.stats));
}"""


def main():
    files = [Path(f) for f in sys.argv[1:]]
    srv = Server(files)
    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "bindings" / "python"))
    import stlr
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="msedge")
        for f in files:
            with stlr.Decoder(f) as d:
                ids = sorted({L["a"] for s in d.timeline["visual"]["scenes"] for L in s["layers"] if "a" in L})
                pic_bytes = sum(len(d.picture(i)[1]) for i in ids)
            page = browser.new_page()
            page.goto(f"http://127.0.0.1:{srv.port}/index.html")
            page.evaluate("u => stlr.open(u)", f"/media/{f.name}")
            st = page.evaluate(PLAY)
            requests = page.evaluate("performance.getEntriesByType('resource').filter(e => e.name.includes('/media/')).length")
            row = {"file": f.name, "pictures": len(ids), "pictures_MB": round(pic_bytes / 1e6, 2), "decoded": st["picturesLoaded"],
                   "fetched_MB": round(st["bytesRead"] / 1e6, 2), "requests": requests,
                   "max_decoded_MB": round(st["maxPictureBytesResident"] / 1e6, 1)}
            print(json.dumps(row), flush=True)
            page.close()
        browser.close()


if __name__ == "__main__":
    main()
