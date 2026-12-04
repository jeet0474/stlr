"""Test the Python binding (and the C interface under it):  python bindings/python/test_stlr.py
Needs the library built first: cargo build -p stlr-capi.
The test file is written here by hand, straight from SPEC.md, with struct + zlib only."""
import json
import struct
import sys
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import stlr  # noqa: E402


def write_stlr(timeline, entries, tier=1):
    """entries: [(id, kind4, bytes)] in first-use order. SPEC 1: header | INDX | TIME | ASET* | footer."""
    time = zlib.compress(json.dumps(timeline, separators=(",", ":")).encode(), 9)
    n = len(entries) + 1
    pos = 8 + 12 + 4 + n * 24
    index = [(0, pos + 12, len(time), b"TIME")]
    pos += 12 + len(time)
    for eid, kind, data in entries:
        index.append((eid, pos + 12 + 8, len(data), kind))
        pos += 12 + 8 + len(data)
    out = bytearray(struct.pack("<4sBBBx", b"STLR", 2, tier, 1))
    payload = struct.pack("<I", n) + b"".join(struct.pack("<IQQ4s", *e) for e in index)
    out += struct.pack("<4sQ", b"INDX", len(payload)) + payload
    out += struct.pack("<4sQ", b"TIME", len(time)) + time
    for eid, kind, data in entries:
        out += struct.pack("<4sQ", b"ASET", 8 + len(data)) + struct.pack("<I4s", eid, kind) + data
    out += struct.pack("<Q4s", 8, b"STLR")
    return bytes(out)


TIMELINE = {
    "v": 2, "req": ["anim"], "meta": {"title": "binding test"},
    "visual": {"canvas": [640, 360], "fps": 10, "dur": 6, "bg": "#000000", "scenes": [
        {"t0": 0, "t1": 3, "layers": [{"a": 1, "x": 0, "y": 0, "w": 640, "h": 360},
                                      {"r": [20, 20, 100, 40], "c": "#e8453c", "s": 3, "t": [0, 1]}]},
        {"t0": 3, "t1": 6, "layers": [{"a": 2, "x": 0, "y": 0, "w": 640, "h": 360, "fi": 0.5,
                                       "crop": [0, 0, 1, 1], "crop1": [0.5, 0, 0.5, 0.5], "ease": "inout"}]}]},
    "tracks": [{"id": 3, "type": "audio", "mime": "audio/mp4", "lang": "en", "default": True},
               {"id": 4, "type": "subtitles", "mime": "text/vtt", "lang": "en", "title": "English"}],
    "chapters": [{"t": 0, "title": "Start"}],
}
VTT = b"WEBVTT\n\n00:00.000 --> 00:02.000\nHello\n"


def main():
    quad = (Path(__file__).resolve().parents[2] / "crates/stlr-decode/tests/data/quad.webp").read_bytes()  # real 16x16
    data = write_stlr(TIMELINE, [(1, b"webp", quad), (2, b"jpg ", b"JPG-TWO"), (3, b"trak", b"M4A"), (4, b"trak", VTT)])
    with stlr.Decoder(data=data) as d:
        assert d.info["canvas"] == (640, 360) and d.info["frame_count"] == 60 and d.info["version"] == 2, d.info
        assert d.timeline["meta"]["title"] == "binding test"
        assert d.picture(2) == ("jpg", b"JPG-TWO")
        assert [t["mime"] for t in d.tracks] == ["audio/mp4", "text/vtt"] and d.tracks[1]["title"] == "English"
        assert d.track_data(4) == VTT, "tracks come back byte-for-byte"

        f = d.frame_at(0.5)
        assert [x["type"] for x in f["draws"]] == ["picture", "rect"] and f["draws"][1]["color"] == (232, 69, 60)
        assert len(d.frame_at(1.5)["draws"]) == 1, "rect window over"
        f = d.frame_at(3.25)
        assert f["base"][0] == "previous" and abs(f["draws"][0]["opacity"] - 0.5) < 1e-9, f
        assert d.frame_at(6.5)["scene"] is None

        assert d.next_change(0.2) == 1.0 and d.next_change(1.5) == 3.0
        runs = d.runs()
        assert sum(c for _, c in runs) == 60 and runs[:2] == [(0, 10), (10, 20)], runs[:3]

        rgba = d.render(0.5)
        assert len(rgba) == 640 * 360 * 4
        px = lambda x, y: rgba[(y * 640 + x) * 4:(y * 640 + x) * 4 + 4]  # noqa: E731
        assert px(21, 30) == bytes([232, 69, 60, 255]), "rect outline drawn"
        assert px(30, 30)[:3] == bytes([220, 40, 40]) and px(600, 340)[:3] == bytes([240, 220, 40]), "picture scaled"
        try:
            d.render(4.0)
        except stlr.StlrError as e:
            assert e.code == 3 and "picture 2" in str(e), e   # "JPG-TWO" is not a real JPEG
        else:
            raise AssertionError("fake picture decoded")

        try:
            d.picture(3)
        except stlr.StlrError as e:
            assert e.code == 6
        else:
            raise AssertionError("track read as a picture")

    try:
        stlr.Decoder(data=data[:-40])
    except stlr.StlrError as e:
        assert e.code == 3, e.code
    else:
        raise AssertionError("truncated file accepted")
    bad = dict(TIMELINE, req=["anim", "hologram"])
    try:
        stlr.Decoder(data=write_stlr(bad, [(1, b"png ", b"x"), (2, b"jpg ", b"y"), (3, b"trak", b"z"), (4, b"trak", b"w")]))
    except stlr.StlrError as e:
        assert e.code == 5, e.code
    else:
        raise AssertionError("unknown feature accepted")
    try:
        stlr.Decoder(data=data, limits={"max_timeline_bytes": 16})
    except stlr.StlrError:
        pass
    else:
        raise AssertionError("timeline over the limit opened")
    with stlr.Decoder(data=data, limits={"cache_bytes": 1}) as d:
        assert len(d.render(0.5)) == 640 * 360 * 4, "a tiny cache still renders"

    # encoder: the same picture twice (stored once), generated pixels with a zoom, a rect, a track, a chapter
    with stlr.Builder(640, 360, fps=30, bg="#102030") as b:
        b.scene(0, 2)
        b.picture(quad, 0, 0, 640, 360)
        b.rect(10, 10, 100, 50, "#ff0000", stroke=4, t=(0.5, 1.5))
        b.scene(2, 4)
        b.picture(quad, 0, 0, 640, 360, fi=0.5, crop1=(0.25, 0.25, 0.5, 0.5), ease="inout")
        b.picture((32, 16, 3, bytes(range(256)) * 6), 20, 20, 64, 32)
        tid = b.track(VTT, mime="text/vtt", lang="en", default=True)
        b.chapter(2, "Zoom")
        for bad in ((32, 16, 3, bytes(10)), (32, 16, 3, bytes(32 * 16 * 3 + 1)), (32, 16, 2, bytes(32 * 16 * 2)), (0, 16, 3, b"")):
            try:   # a short buffer would let the C side read past its end
                b.picture(bad, 0, 0, 10, 10)
            except stlr.StlrError:
                pass
            else:
                raise AssertionError(f"pixels {bad[:3]} with {len(bad[3])} bytes accepted")
        built = b.to_bytes()
        try:
            b.scene(4, 5)
        except stlr.StlrError:
            pass
        else:
            raise AssertionError("builder usable after to_bytes")
    with stlr.Decoder(data=built) as d:
        assert d.info["canvas"] == (640, 360) and d.info["duration"] == 4.0, d.info
        layers = d.timeline["visual"]["scenes"][1]["layers"]
        assert layers[0]["a"] == d.timeline["visual"]["scenes"][0]["layers"][0]["a"], "same picture stored once"
        assert layers[0]["crop1"] == [0.25, 0.25, 0.5, 0.5] and layers[0]["ease"] == "inout"
        assert d.timeline["visual"]["bg"] == "#102030" and d.timeline["chapters"] == [{"t": 2.0, "title": "Zoom"}]
        assert d.track_data(tid) == VTT and len(d.render(3.0)) == 640 * 360 * 4
    try:
        stlr.build_project("no/such/project.json", "out.stlr")
    except stlr.StlrError as e:
        assert "project.json" in str(e), e
    else:
        raise AssertionError("missing project built")

    print("OK  python binding: info, timeline, pictures, tracks byte-for-byte, draw lists, fades, next_change, runs, render, "
          "limits, errors, encoder")


if __name__ == "__main__":
    main()
