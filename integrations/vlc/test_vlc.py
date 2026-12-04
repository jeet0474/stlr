"""Plays STLR files in the installed VLC through the plugin and checks what VLC displays.

For each file and start time, VLC plays 2 seconds with a dummy video output; its `scene` filter saves the pictures
the output receives. The first one must be pixel for pixel the frame our renderer draws at that time (raw RGBA
passes through VLC unchanged), and the log must show the stlr demuxer. Runs several VLCs at once.

  python integrations/vlc/test_vlc.py a.stlr b.stlr ...   [--jobs 8] [--vlc "C:/Program Files/VideoLAN/VLC/vlc.exe"]
Needs: the plugin in target/vlc (build.sh), numpy, Pillow, and the Python binding (bindings/python).
"""
import argparse
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "bindings" / "python"))
import stlr  # noqa: E402


def frame(d, t):
    w, h = d.info["canvas"]
    return np.frombuffer(d.render(t), np.uint8).reshape(h, w, 4)[:, :, :3]


def play(vlc, path, start, tmp):
    out = Path(tmp)
    log = out / "vlc.log"
    subprocess.run([vlc, "-I", "dummy", "--dummy-quiet", "--no-repeat", "--no-loop", "--vout=dummy", "--aout=dummy",
                    "--video-filter=scene", "--scene-format=png", "--scene-ratio=1", "--scene-prefix=f",
                    f"--scene-path={out}", "--file-logging", f"--logfile={log}", "--log-verbose=2",
                    f"--start-time={start}", f"--stop-time={start + 2}", str(path), "vlc://quit"],
                   env={**__import__("os").environ, "VLC_PLUGIN_PATH": str(ROOT / "target" / "vlc")},
                   capture_output=True, timeout=120)
    text = log.read_text(encoding="utf-8", errors="replace") if log.exists() else ""
    pics = sorted(out.glob("f*.png"))
    return 'using demux module "stlr"' in text, (np.asarray(Image.open(pics[0]).convert("RGB")) if pics else None), len(pics)


def check(vlc, path, start):
    with tempfile.TemporaryDirectory() as tmp:
        used, first, n = play(vlc, path, start, tmp)
    with stlr.Decoder(path) as d:
        fps = d.info["fps"]
        k = int(start * fps)
        want = frame(d, (k + 0.5) / fps)
    exact = first is not None and first.shape == want.shape and np.array_equal(first, want)
    ok = used and exact
    return ok, f"{'ok  ' if ok else 'FAIL'} {Path(path).name} from {start:g} s: stlr demuxer {'used' if used else 'NOT used'}, " \
               f"{n} pictures, first {'is' if exact else 'is NOT'} the exact frame"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("files", nargs="+")
    ap.add_argument("--jobs", type=int, default=8)
    ap.add_argument("--vlc", default="C:/Program Files/VideoLAN/VLC/vlc.exe")
    a = ap.parse_args()
    cases = []
    for f in a.files:
        with stlr.Decoder(f) as d:
            dur = d.info["duration"]
        cases += [(f, s) for s in sorted({0.0, round(dur * 0.37, 1), round(max(0.0, dur - 3), 1)})]
    with ThreadPoolExecutor(a.jobs) as ex:
        results = list(ex.map(lambda c: check(a.vlc, *c), cases))
    for _, line in results:
        print(line)
    bad = sum(1 for ok, _ in results if not ok)
    print(f"{len(results) - bad} of {len(results)} passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
