"""Python binding for the STLR decoder, through the C interface (crates/stlr-capi/include/stlr.h) with ctypes.

    import stlr
    d = stlr.Decoder("video.stlr")          # or stlr.Decoder(data=bytes_object)
    d.info                                  # canvas, fps, duration, ...
    d.frame_at(3.2)                         # {"scene", "base", "draws": [...]}
    d.render(3.2)                           # RGBA bytes of the finished frame
    d.picture(1)                            # (kind, bytes)
    d.tracks, d.track_data(id)              # tracks are returned unchanged (hand them to your media decoder)

The shared library is found via the STLR_LIB environment variable, next to this package, or in the repository's
target/release or target/debug folder.
"""
import ctypes as C
import json
import os
import sys
from pathlib import Path

__all__ = ["Decoder", "StlrError", "load_library"]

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
    }
    for name, (args, res) in sig.items():
        f = getattr(lib, name)
        f.argtypes, f.restype = args, res
    if lib.stlr_api_version() < 2:   # versions only add functions; 2 added stlr_open_memory_ex
        raise OSError(f"stlr library too old (API {lib.stlr_api_version()}, need 2 or newer)")
    _lib = lib
    return lib


def _s(b):
    return b.decode("utf-8") if b else ""


class Decoder:
    """An open .stlr file (L1 bytes and L2 draw lists)."""

    def __init__(self, path=None, data=None, lib=None, limits=None):
        """limits: optional dict with max_timeline_bytes, max_entries, cache_bytes (missing or 0 = default)."""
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
