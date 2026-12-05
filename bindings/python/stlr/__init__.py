"""Python binding for the STLR decoder and encoder, through the C interface (crates/stlr-capi/include/stlr.h) with ctypes.

    import stlr
    d = stlr.Decoder("video.stlr")          # or stlr.Decoder(data=bytes_object)
    d.info                                  # canvas, fps, duration, ...
    d.frame_at(3.2)                         # {"scene", "base", "draws": [...]}
    d.render(3.2)                           # RGBA bytes of the finished frame
    d.picture(1)                            # (kind, bytes)
    d.tracks, d.track_data(id)              # tracks are returned unchanged (hand them to your media decoder)

    b = stlr.Builder(1920, 1080, fps=30)    # make a file
    b.scene(0, 5)
    b.picture("slide1.png", 0, 0, 1920, 1080)
    b.scene(5, 9)
    b.picture("photo.jpg", 0, 0, 1920, 1080, fi=0.5, crop1=(0.2, 0.2, 0.6, 0.6), ease="inout")
    b.track("voice.m4a", lang="en")
    b.write("out.stlr")                     # or b.to_bytes()
    stlr.build_project("project.json", "out.stlr")

The shared library is found via the STLR_LIB environment variable, next to this package, or in the repository's
target/release or target/debug folder.
"""
import ctypes as C
import json
import os
import sys
from pathlib import Path

__all__ = ["Builder", "Decoder", "StlrError", "build_project", "load_library"]

_NAMES = {"win32": "stlr.dll", "darwin": "libstlr.dylib"}.get(sys.platform, "libstlr.so")


class StlrError(Exception):
    def __init__(self, code, message=""):
        self.code = code
        super().__init__(message or f"stlr error {code}")


class _Info(C.Structure):
    _fields_ = [("version", C.c_uint32), ("tier", C.c_uint32), ("canvas_w", C.c_uint32), ("canvas_h", C.c_uint32),
                ("fps", C.c_double), ("duration", C.c_double), ("scene_count", C.c_uint32),
                ("track_count", C.c_uint32), ("frame_count", C.c_uint64)]


class _Track(C.Structure):
    _fields_ = [("id", C.c_uint32), ("type", C.c_char_p), ("mime", C.c_char_p), ("lang", C.c_char_p),
                ("title", C.c_char_p), ("role", C.c_char_p), ("start", C.c_double), ("is_default", C.c_int32)]


class _Draw(C.Structure):
    _fields_ = [("type", C.c_uint32), ("id", C.c_uint32), ("layer", C.c_uint32), ("_pad", C.c_uint32),
                ("src", C.c_double * 4), ("dst", C.c_double * 4), ("opacity", C.c_double), ("stroke", C.c_double),
                ("color", C.c_uint8 * 4)]


class _Frame(C.Structure):
    _fields_ = [("scene", C.c_int32), ("base", C.c_uint32), ("base_at", C.c_double), ("background", C.c_uint8 * 4),
                ("draw_count", C.c_uint32)]


class _Run(C.Structure):
    _fields_ = [("first", C.c_uint64), ("count", C.c_uint64)]


class _Limits(C.Structure):
    _fields_ = [("max_timeline_bytes", C.c_uint64), ("max_entries", C.c_uint32), ("reserved", C.c_uint32),
                ("cache_bytes", C.c_uint64)]


class _Layer(C.Structure):
    _fields_ = [("x", C.c_double), ("y", C.c_double), ("w", C.c_double), ("h", C.c_double), ("fi", C.c_double),
                ("t0", C.c_double), ("t1", C.c_double), ("crop", C.c_double * 4), ("crop1", C.c_double * 4),
                ("to", C.c_double * 4), ("flags", C.c_uint32), ("reserved", C.c_uint32)]


_lib = None


def load_library(path=None):
    """Load (once) and return the shared library."""
    global _lib
    if _lib is not None:
        return _lib
    here = Path(__file__).resolve().parent
    repo = here.parents[2]
    candidates = [path, os.environ.get("STLR_LIB"), here / _NAMES,
                  repo / "target" / "release" / _NAMES, repo / "target" / "debug" / _NAMES]
    for c in candidates:
        if c and Path(c).exists():
            lib = C.CDLL(str(c))
            break
    else:
        raise OSError(f"{_NAMES} not found: build it with `cargo build -p stlr-capi` or set STLR_LIB")
    D = C.c_void_p
    sig = {
        "stlr_api_version": ([], C.c_uint32),
        "stlr_error_string": ([C.c_int], C.c_char_p),
        "stlr_open_memory_ex": ([C.c_char_p, C.c_size_t, C.POINTER(_Limits), C.POINTER(C.c_int)], D),
        "stlr_close": ([D], None),
        "stlr_last_error": ([D], C.c_char_p),
        "stlr_get_info": ([D, C.POINTER(_Info)], C.c_int),
        "stlr_timeline_json": ([D, C.POINTER(C.c_size_t)], C.c_void_p),
        "stlr_entry_read": ([D, C.c_uint32, C.c_void_p, C.c_size_t, C.POINTER(C.c_size_t), C.c_char_p], C.c_int),
        "stlr_get_track": ([D, C.c_uint32, C.POINTER(_Track)], C.c_int),
        "stlr_frame_at": ([D, C.c_double, C.POINTER(_Frame), C.POINTER(_Draw), C.c_size_t], C.c_int),
        "stlr_next_change": ([D, C.c_double, C.POINTER(C.c_double)], C.c_int),
        "stlr_runs": ([D, C.POINTER(_Run), C.c_size_t, C.POINTER(C.c_size_t)], C.c_int),
        "stlr_render": ([D, C.c_double, C.c_void_p, C.c_size_t], C.c_int),
        "stlr_render_threads": ([D, C.c_uint32], C.c_int),
        "stlr_builder_new": ([C.c_uint32, C.c_uint32, C.c_double, C.c_uint32], D),
        "stlr_builder_free": ([D], None),
        "stlr_builder_error": ([D], C.c_char_p),
        "stlr_builder_background": ([D, C.c_uint32], C.c_int),
        "stlr_builder_threads": ([D, C.c_uint32], C.c_int),
        "stlr_builder_scene": ([D, C.c_double, C.c_double], C.c_int),
        "stlr_builder_picture": ([D, C.POINTER(_Layer), C.c_char_p, C.c_size_t], C.c_int),
        "stlr_builder_pixels": ([D, C.POINTER(_Layer), C.c_char_p, C.c_uint32, C.c_uint32, C.c_uint32], C.c_int),
        "stlr_builder_rect": ([D] + [C.c_double] * 4 + [C.c_uint32] + [C.c_double] * 3, C.c_int),
        "stlr_builder_track": ([D, C.c_char_p, C.c_char_p, C.c_char_p, C.c_double, C.c_int, C.c_char_p, C.c_size_t,
                                C.POINTER(C.c_uint32)], C.c_int),
        "stlr_builder_chapter": ([D, C.c_double, C.c_char_p], C.c_int),
        "stlr_builder_finish": ([D, C.POINTER(C.c_void_p), C.POINTER(C.c_size_t)], C.c_int),
        "stlr_bytes_free": ([C.c_void_p, C.c_size_t], None),
        "stlr_build_project_ex": ([C.c_char_p, C.c_char_p, C.c_uint32, C.c_char_p, C.c_size_t], C.c_int),
    }
    lib.stlr_api_version.restype = C.c_uint32
    if lib.stlr_api_version() < 4:   # versions only add functions; 4 added the thread counts
        raise OSError(f"stlr library too old (API {lib.stlr_api_version()}, need 4 or newer)")
    for name, (args, res) in sig.items():
        f = getattr(lib, name)
        f.argtypes, f.restype = args, res
    _lib = lib
    return lib


def _s(b):
    return b.decode("utf-8") if b else ""


class Decoder:
    """An open .stlr file (L1 bytes and L2 draw lists)."""

    def __init__(self, path=None, data=None, lib=None, limits=None, threads=0):
        """limits: optional dict with max_timeline_bytes, max_entries, cache_bytes (missing or 0 = default).
        threads: threads `render` uses to resize pictures (0 = half the cores)."""
        self._lib = load_library(lib)
        if data is None:
            data = Path(path).read_bytes()
        self._buf = bytes(data)
        unknown = set(limits or {}) - {"max_timeline_bytes", "max_entries", "cache_bytes"}
        if unknown:
            raise ValueError(f"unknown limits: {sorted(unknown)}")
        lim = _Limits(**(limits or {}))
        err = C.c_int(0)
        self._d = self._lib.stlr_open_memory_ex(self._buf, len(self._buf), C.byref(lim), C.byref(err))
        if not self._d:
            raise StlrError(err.value, _s(self._lib.stlr_error_string(err.value)))
        if threads:
            self._check(self._lib.stlr_render_threads(self._d, threads))
        info = _Info()
        self._check(self._lib.stlr_get_info(self._d, C.byref(info)))
        self.info = {k: getattr(info, k) for k, _ in _Info._fields_}
        self.info["canvas"] = (info.canvas_w, info.canvas_h)
        n = C.c_size_t()
        ptr = self._lib.stlr_timeline_json(self._d, C.byref(n))
        self.timeline = json.loads(C.string_at(ptr, n.value))
        self.tracks = []
        for i in range(info.track_count):
            t = _Track()
            self._check(self._lib.stlr_get_track(self._d, i, C.byref(t)))
            self.tracks.append({"id": t.id, "type": _s(t.type), "mime": _s(t.mime), "lang": _s(t.lang),
                                "title": _s(t.title), "role": _s(t.role), "start": t.start, "default": bool(t.is_default)})

    def _check(self, code):
        if code != 0:
            raise StlrError(code, _s(self._lib.stlr_last_error(self._d)) or _s(self._lib.stlr_error_string(code)))

    def close(self):
        if getattr(self, "_d", None):
            self._lib.stlr_close(self._d)
            self._d = None

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def __del__(self):
        self.close()

    def _entry(self, entry_id):
        n, kind = C.c_size_t(), C.create_string_buffer(5)
        self._check(self._lib.stlr_entry_read(self._d, entry_id, None, 0, C.byref(n), kind))
        buf = C.create_string_buffer(n.value)
        self._check(self._lib.stlr_entry_read(self._d, entry_id, buf, n.value, C.byref(n), kind))
        return kind.value.decode().strip(), buf.raw[:n.value]

    def picture(self, entry_id):
        """(kind, bytes) of a stored picture: kind is "jpg", "png" or "webp"."""
        kind, data = self._entry(entry_id)
        if kind not in ("jpg", "png", "webp"):
            raise StlrError(6, f"entry {entry_id} is not a picture")
        return kind, data

    def track_data(self, entry_id):
        """The stored file of a track, unchanged."""
        if not any(t["id"] == entry_id for t in self.tracks):
            raise StlrError(6, f"entry {entry_id} is not a track")
        return self._entry(entry_id)[1]

    def frame_at(self, t):
        """{"scene": int|None, "base": ("background", (r,g,b)) | ("previous", at), "draws": [...]}"""
        f = _Frame()
        cap = 16
        while True:
            draws = (_Draw * cap)()
            self._check(self._lib.stlr_frame_at(self._d, t, C.byref(f), draws, cap))
            if f.draw_count <= cap:
                break
            cap = f.draw_count
        out = []
        for d in draws[:f.draw_count]:
            if d.type == 0:
                out.append({"type": "picture", "id": d.id, "layer": d.layer, "src": list(d.src), "dst": list(d.dst),
                            "opacity": d.opacity})
            else:
                out.append({"type": "rect", "layer": d.layer, "dst": list(d.dst), "color": tuple(d.color[:3]),
                            "stroke": d.stroke})
        base = ("previous", f.base_at) if f.base == 1 else ("background", tuple(f.background[:3]))
        return {"scene": None if f.scene < 0 else f.scene, "base": base, "draws": out}

    def next_change(self, t):
        """Earliest time after t at which the frame may change, or None."""
        nxt = C.c_double()
        return nxt.value if self._lib.stlr_next_change(self._d, t, C.byref(nxt)) == 1 else None

    def render(self, t):
        """The finished frame at time t: RGBA bytes, canvas_w * canvas_h * 4."""
        w, h = self.info["canvas"]
        buf = C.create_string_buffer(w * h * 4)
        self._check(self._lib.stlr_render(self._d, t, buf, w * 4))
        return buf.raw

    def runs(self):
        """[(first_frame, count)] runs of identical frames on the fps grid."""
        n = C.c_size_t()
        self._check(self._lib.stlr_runs(self._d, None, 0, C.byref(n)))
        arr = (_Run * max(1, n.value))()
        self._check(self._lib.stlr_runs(self._d, arr, n.value, C.byref(n)))
        return [(r.first, r.count) for r in arr[:n.value]]


# Media types by extension, as `stlr build` uses (crates/stlr-encode/src/project.rs).
_MIME = {"m4a": "audio/mp4", "mp4": "audio/mp4", "m4b": "audio/mp4", "mp3": "audio/mpeg", "aac": "audio/aac",
         "ogg": "audio/ogg", "oga": "audio/ogg", "opus": "audio/ogg; codecs=opus", "flac": "audio/flac",
         "wav": "audio/wav", "vtt": "text/vtt", "srt": "application/x-subrip", "ass": "text/x-ssa",
         "ssa": "text/x-ssa", "ttf": "font/ttf", "otf": "font/otf", "jpg": "image/jpeg", "jpeg": "image/jpeg",
         "png": "image/png"}


def _color(c):
    return int(c.lstrip("#"), 16) if isinstance(c, str) else int(c)


class Builder:
    """Makes an .stlr file: scenes of picture and rectangle layers, plus tracks and chapters (docs/USAGE.md).
    Layers go into the scene started last. The same picture used many times is stored once."""

    def __init__(self, width, height, fps=30.0, tier=1, bg=None, lib=None, threads=0):
        """threads: threads used to encode the pictures (0 = half the cores)."""
        self._lib = load_library(lib)
        self._b = self._lib.stlr_builder_new(width, height, fps, tier)
        if not self._b:
            raise ValueError("invalid size, fps or tier")
        if threads:
            self._check(self._lib.stlr_builder_threads(self._b, threads))
        if bg is not None:
            self._check(self._lib.stlr_builder_background(self._b, _color(bg)))

    def _check(self, code):
        if code:
            raise StlrError(code, _s(self._lib.stlr_builder_error(self._b)) or _s(self._lib.stlr_error_string(code)))

    def scene(self, t0, t1):
        self._check(self._lib.stlr_builder_scene(self._b, t0, t1))

    def picture(self, src, x, y, w, h, fi=0.0, t=None, crop=None, crop1=None, to=None, ease=None, lossless=False):
        """src: a path, the bytes of a JPEG/PNG/WebP file, or (width, height, channels, pixels) with channels 3
        (RGB) or 4 (RGBA). crop/crop1: (sx, sy, sw, sh) fractions; to: (x, y, w, h) at the scene end."""
        quad = lambda v: (C.c_double * 4)(*(v or (0, 0, 0, 0)))  # noqa: E731
        layer = _Layer(x, y, w, h, fi, *(t or (0, 0)), quad(crop), quad(crop1), quad(to),
                       (1 if ease == "inout" else 0) | (2 if lossless else 0), 0)
        if isinstance(src, tuple):
            pw, ph, ch, px = src
            px = bytes(px)
            # the C call reads width * height * channels bytes; it cannot see how long this buffer is
            if ch not in (3, 4) or pw <= 0 or ph <= 0 or len(px) != pw * ph * ch:
                raise StlrError(1, f"pixels must be width * height * channels bytes with 3 or 4 channels, got {len(px)}")
            self._check(self._lib.stlr_builder_pixels(self._b, C.byref(layer), px, pw, ph, ch))
            return
        data = bytes(src) if isinstance(src, (bytes, bytearray, memoryview)) else Path(src).read_bytes()
        self._check(self._lib.stlr_builder_picture(self._b, C.byref(layer), data, len(data)))

    def rect(self, x, y, w, h, color, stroke=0.0, t=None):
        """color: "#rrggbb" or 0xRRGGBB; stroke 0 = filled; t = (from, to) seconds from the scene start."""
        self._check(self._lib.stlr_builder_rect(self._b, x, y, w, h, _color(color), stroke, *(t or (0, 0))))

    def track(self, src, mime=None, lang=None, title=None, start=0.0, default=False):
        """An audio, subtitle or attachment track stored unchanged: a path, or bytes plus mime. Returns its id."""
        if isinstance(src, (bytes, bytearray, memoryview)):
            data = bytes(src)
        else:
            data = Path(src).read_bytes()
            mime = mime or _MIME.get(Path(src).suffix.lower().lstrip("."))
        if not mime:
            raise ValueError("mime is needed for this track")
        enc = lambda v: v.encode() if v else None  # noqa: E731
        out = C.c_uint32(0)
        self._check(self._lib.stlr_builder_track(self._b, mime.encode(), enc(lang), enc(title), start, int(default),
                                                 data, len(data), C.byref(out)))
        return out.value

    def chapter(self, t, title):
        self._check(self._lib.stlr_builder_chapter(self._b, t, title.encode()))

    def to_bytes(self):
        """Encode the pictures and return the file. The builder cannot be used afterwards."""
        data, n = C.c_void_p(), C.c_size_t()
        self._check(self._lib.stlr_builder_finish(self._b, C.byref(data), C.byref(n)))
        try:
            return C.string_at(data, n.value)
        finally:
            self._lib.stlr_bytes_free(data, n)

    def write(self, path):
        data = self.to_bytes()
        Path(path).write_bytes(data)
        return len(data)

    def close(self):
        if self._b:
            self._lib.stlr_builder_free(self._b)
            self._b = None

    __del__ = close

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()


def build_project(project, out, lib=None, threads=0):
    """Build `out` from a project file (docs/PROJECT.md), like `stlr build`; threads 0 = half the cores."""
    lib = load_library(lib)
    err = C.create_string_buffer(1024)
    code = lib.stlr_build_project_ex(str(project).encode(), str(out).encode(), threads, err, len(err))
    if code:
        raise StlrError(code, err.value.decode("utf-8", "replace"))
