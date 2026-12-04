"""Plays STLR files in the installed VLC through the plugin and checks what VLC displays.

For each file and start time, VLC plays 2 seconds with a dummy video output; its `scene` filter saves the pictures
the output receives. The first one must be pixel for pixel the frame our renderer draws at that time (raw RGBA
passes through VLC unchanged), and the log must show the stlr demuxer. Runs several VLCs at once.

Track timing: a file whose audio starts 2 s into the presentation (`start`) is remuxed by VLC to Matroska from 0, 1
and 3 s; its first audio packet must come 2, 1 and 0 s after the first video packet. Subtitles go through the same
code in the plugin; VLC's stream output does not carry them, so they are not checked here.

  python integrations/vlc/test_vlc.py a.stlr b.stlr ...   [--jobs 8] [--vlc "C:/Program Files/VideoLAN/VLC/vlc.exe"]
Needs: the plugin in target/vlc (build.sh), numpy, Pillow, the Python binding (bindings/python), and ffprobe on PATH
or in FFPROBE.
"""
import argparse
import os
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


FFPROBE = os.environ.get("FFPROBE", "ffprobe")


def first_pts(path, sel):
    out = subprocess.run([FFPROBE, "-v", "error", "-select_streams", sel, "-show_entries", "packet=pts_time", "-of",
                          "csv=p=0", str(path)], capture_output=True, text=True).stdout.split()
    return float(out[0]) if out else None


def track_start(vlc, start, tmp):
    tmp = Path(tmp)
    # a slow crop, so every frame differs: VLC's transcoder may drop the first frame after a seek, and with a still
    # picture the next one would come a second later
    px = bytes(v for y in range(64) for x in range(64) for v in (x * 4, y * 4, 128))
    with stlr.Builder(64, 64, fps=30) as b:
        b.scene(0, 8)
        b.picture((64, 64, 3, px), 0, 0, 64, 64, crop=(0, 0, 0.5, 0.5), crop1=(0.5, 0.5, 0.5, 0.5))
        b.track((ROOT / "player" / "tests" / "fixtures" / "tone.m4a").read_bytes(), mime="audio/mp4", start=2.0)
        (tmp / "t.stlr").write_bytes(b.to_bytes())
    out = tmp / "o.mkv"
    subprocess.run([vlc, "-I", "dummy", "--dummy-quiet", f"--start-time={start}",
                    "--sout=#transcode{vcodec=mp2v,vb=500}:std{access=file,mux=mkv,dst=" + str(out) + "}",
                    str(tmp / "t.stlr"), "vlc://quit"],
                   env={**os.environ, "VLC_PLUGIN_PATH": str(ROOT / "target" / "vlc")}, capture_output=True, timeout=120)
    v, a = first_pts(out, "v"), first_pts(out, "a")
    want = 2.0 - start if start < 2 else 0.0
    ok = v is not None and a is not None and abs(a - v - want) < 0.1   # AAC adds a few ms of encoder delay
    gap = f"{a - v:.3f} s" if ok or (v is not None and a is not None) else "missing streams"
    return ok, f"{'ok  ' if ok else 'FAIL'} audio with start 2 s, played from {start:g} s: audio {gap} after video, want {want:g} s"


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
    def timing(start):
        with tempfile.TemporaryDirectory() as tmp:
            return track_start(a.vlc, start, tmp)

    with ThreadPoolExecutor(a.jobs) as ex:
        results = list(ex.map(lambda c: check(a.vlc, *c), cases)) + list(ex.map(timing, [0.0, 1.0, 3.0]))
    for _, line in results:
        print(line)
    bad = sum(1 for ok, _ in results if not ok)
    print(f"{len(results) - bad} of {len(results)} passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
