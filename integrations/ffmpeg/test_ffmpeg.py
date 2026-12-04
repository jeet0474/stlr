"""Checks FFmpeg built with the STLR demuxer (build.sh) against our own renderer.

For each file:
  - ffprobe: the duration, the canvas size and one stream per audio or subtitle track, with its language;
  - frames: `ffmpeg -ss T` from three points (the start, about a third in, near the end) gives exactly the frame our
    renderer draws for the first frame starting at T or later, pixel for pixel (ffmpeg counts T from the file's start time: with AAC audio that is a few
    hundredths of a second before 0, because of the encoder's priming packet);
  - conversion: the whole video written losslessly (FFV1) holds exactly our frames at 10 moments.
And once, with a file built here: audio that starts 2 s in has its first packet at 2 s, also after `-ss` 1 and 3 s;
subtitles keep their times, shifted by their start.

  python integrations/ffmpeg/test_ffmpeg.py a.stlr b.stlr ...   [--jobs 8]
Needs: target/ffmpeg/bin (build.sh), numpy and the Python binding (bindings/python, with the C library built).
"""
import argparse
import json
import math
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "bindings" / "python"))
import stlr  # noqa: E402

BIN = ROOT / "target" / "ffmpeg" / "bin"
EXE = ".exe" if sys.platform == "win32" else ""
FFMPEG, FFPROBE = str(BIN / f"ffmpeg{EXE}"), str(BIN / f"ffprobe{EXE}")


def ours(d, k):
    w, h = d.info["canvas"]
    return np.frombuffer(d.render((k + 0.5) / d.info["fps"]), np.uint8).reshape(h, w, 4)[:, :, :3]


def theirs(path, w, h, args):
    raw = subprocess.run([FFMPEG, "-v", "error", *args, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
                         capture_output=True, check=True).stdout
    return np.frombuffer(raw, np.uint8).reshape(-1, h, w, 3)


def probe(path):
    out = subprocess.run([FFPROBE, "-v", "error", "-show_format", "-show_streams", "-of", "json", str(path)],
                         capture_output=True, text=True, check=True).stdout
    return json.loads(out)


def check_file(path):
    lines, ok = [], True
    with stlr.Decoder(path) as d:
        w, h = d.info["canvas"]
        fps, dur = d.info["fps"], d.info["duration"]
        tracks = [t for t in d.tracks if t["type"] in ("audio", "subtitles")]
        p = probe(path)
        video = [s for s in p["streams"] if s["codec_type"] == "video"]
        others = [s for s in p["streams"] if s["codec_type"] != "video"]
        good = (abs(float(p["format"]["duration"]) - dur) < 0.01 and len(video) == 1
                and (video[0]["width"], video[0]["height"]) == (w, h) and len(others) >= len(tracks)
                and all(s.get("tags", {}).get("language") == t["lang"] for s, t in zip(others, tracks) if t.get("lang")))
        ok &= good
        lines.append(f"{'ok  ' if good else 'FAIL'} {path.name}: ffprobe {float(p['format']['duration']):.2f} s, {w}x{h}, "
                     f"{len(others)} track stream(s) for {len(tracks)} track(s)")
        # ffmpeg counts -ss from the file's start time, which AAC's priming packet puts a little before 0
        origin = float(p["format"].get("start_time", 0))
        for start in sorted({0.0, round(dur * 0.37, 1), round(max(0.0, dur - 3), 1)}):
            k = max(0, math.ceil((start + origin) * fps - 1e-9))   # the first frame starting at or after that point
            got = theirs(path, w, h, ["-ss", f"{start}", "-i", str(path), "-frames:v", "1"])
            exact = len(got) == 1 and np.array_equal(got[0], ours(d, k))
            ok &= exact
            lines.append(f"{'ok  ' if exact else 'FAIL'} {path.name} from {start:g} s: frame {k} is "
                         f"{'exactly' if exact else 'NOT'} our frame")
        with tempfile.TemporaryDirectory() as tmp:
            mkv = Path(tmp) / "v.mkv"
            subprocess.run([FFMPEG, "-v", "error", "-i", str(path), "-map", "0:v", "-c:v", "ffv1", "-fps_mode", "passthrough",
                            str(mkv)], check=True)
            ks = sorted({int(x) for x in np.linspace(0, d.info["frame_count"] - 1, 10)})
            sel = "+".join(f"eq(n\\,{k})" for k in ks)
            got = theirs(mkv, w, h, ["-i", str(mkv), "-vf", f"fps={fps},select='{sel}'", "-fps_mode", "passthrough"])
            exact = len(got) == len(ks) and all(np.array_equal(g, ours(d, k)) for g, k in zip(got, ks))
            ok &= exact
            lines.append(f"{'ok  ' if exact else 'FAIL'} {path.name}: lossless conversion holds our frames at "
                         f"{len(ks)} moments ({len(got)} decoded)")
    return ok, lines


def first_pts(path, sel, args=()):
    out = subprocess.run([FFPROBE, "-v", "error", *args, "-select_streams", sel, "-show_entries", "packet=pts_time",
                          "-of", "csv=p=0", str(path)], capture_output=True, text=True, check=True).stdout.split()
    return float(out[0].rstrip(",")) if out else None   # ffprobe may add a comma (side data)


def check_timing():
    lines, ok = [], True
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        srt = b"1\n00:00:00,500 --> 00:00:01,000\nA\n\n2\n00:00:03,000 --> 00:00:03,500\nB\n"
        with stlr.Builder(64, 64, fps=30) as b:
            b.scene(0, 8)
            b.picture((64, 64, 3, bytes([90, 120, 200]) * 64 * 64), 0, 0, 64, 64)
            b.track((ROOT / "player" / "tests" / "fixtures" / "tone.m4a").read_bytes(), mime="audio/mp4", start=2.0)
            b.track(srt, mime="application/x-subrip", lang="en", start=1.0)
            f = tmp / "t.stlr"
            f.write_bytes(b.to_bytes())
        a = first_pts(f, "a")
        good = a is not None and abs(a - 2.0) < 0.05
        ok &= good
        lines.append(f"{'ok  ' if good else 'FAIL'} audio with start 2 s: first packet at {a} s")
        for start in (1.0, 3.0):
            nut = tmp / f"s{start:g}.nut"
            subprocess.run([FFMPEG, "-v", "error", "-ss", f"{start}", "-i", str(f), "-map", "0:v", "-map", "0:a",
                            "-c", "copy", "-copyts", str(nut)], check=True)
            v, a = first_pts(nut, "v"), first_pts(nut, "a")
            want = max(2.0, start)
            good = v is not None and a is not None and abs(a - want) < 0.05 and abs(v - int(start * 30) / 30) < 0.04
            ok &= good
            lines.append(f"{'ok  ' if good else 'FAIL'} from {start:g} s: video at {v} s, audio at {a} s, want audio at {want:g} s")
        out = tmp / "s.srt"
        subprocess.run([FFMPEG, "-v", "error", "-i", str(f), "-map", "0:s", str(out)], check=True)
        text = out.read_text(encoding="utf-8")
        good = "00:00:01,500 --> 00:00:02,000" in text and "00:00:04,000 --> 00:00:04,500" in text
        ok &= good
        lines.append(f"{'ok  ' if good else 'FAIL'} subtitles with start 1 s: cues at 1.5 s and 4 s")
    return ok, lines


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("files", nargs="+", type=Path)
    ap.add_argument("--jobs", type=int, default=8)
    a = ap.parse_args()
    with ThreadPoolExecutor(a.jobs) as ex:
        results = list(ex.map(check_file, a.files)) + [check_timing()]
    for _, lines in results:
        print("\n".join(lines))
    checks = [line for _, lines in results for line in lines]
    bad = sum(1 for line in checks if line.startswith("FAIL"))
    print(f"{len(checks) - bad} of {len(checks)} passed")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
