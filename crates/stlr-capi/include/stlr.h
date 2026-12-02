/* STLR decoder, C interface. See docs/ARCHITECTURE.md.
 *
 * Every function is safe to call with a NULL decoder (it fails). Pointers returned by the library stay valid until
 * stlr_close() unless stated otherwise. Strings are UTF-8 and NUL-terminated. Times are seconds.
 */
#ifndef STLR_H
#define STLR_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define STLR_API_VERSION 2   /* 2: stlr_limits, stlr_open_memory_ex, stlr_open_callback_ex */

typedef struct stlr_decoder stlr_decoder;

/* Error codes. */
enum {
    STLR_OK = 0,
    STLR_ERR_ARGUMENT = 1,     /* NULL pointer, buffer too small, ... */
    STLR_ERR_IO = 2,           /* the read callback failed */
    STLR_ERR_FORMAT = 3,       /* not an STLR file, or damaged */
    STLR_ERR_TIMELINE = 4,     /* timeline broken or breaks the spec */
    STLR_ERR_UNSUPPORTED = 5,  /* needs decoder features this library does not have */
    STLR_ERR_NOT_FOUND = 6,    /* no such entry / track, or wrong kind */
    STLR_ERR_PANIC = 7         /* internal error (bug); the decoder must not be used again */
};

/* Host-supplied reader: fill buf with len bytes starting at offset. Return 0 on success, non-zero on failure. */
typedef int (*stlr_read_fn)(void *ctx, uint64_t offset, uint8_t *buf, size_t len);

typedef struct {
    uint32_t version;       /* container version (2; 1 = prototype file) */
    uint32_t tier;          /* picture tier */
    uint32_t canvas_w, canvas_h;
    double fps;
    double duration;
    uint32_t scene_count;
    uint32_t track_count;
    uint64_t frame_count;   /* frames on the fps grid; frame k shows time (k + 0.5) / fps */
} stlr_info;

typedef struct {
    uint32_t id;            /* entry id: pass to stlr_entry_read() */
    const char *type;       /* "audio", "subtitles", "attachment" */
    const char *mime;       /* media type of the stored file */
    const char *lang;       /* "" when absent */
    const char *title;      /* "" when absent */
    const char *role;       /* "" when absent */
    double start;           /* presentation time of the track's time 0 */
    int32_t is_default;
} stlr_track;

enum { STLR_DRAW_PICTURE = 0, STLR_DRAW_RECT = 1 };

typedef struct {
    uint32_t type;          /* STLR_DRAW_PICTURE or STLR_DRAW_RECT */
    uint32_t id;            /* picture entry id (pictures) */
    uint32_t layer;         /* layer index in its scene */
    uint32_t _pad;
    double src[4];          /* pictures: source x, y, w, h as fractions of the picture */
    double dst[4];          /* destination x, y, w, h on the canvas */
    double opacity;         /* pictures: 0..1 */
    double stroke;          /* rects: 0 = filled, else outline width drawn inside dst */
    uint8_t color[4];       /* rects: r, g, b, 255 */
} stlr_draw;

enum { STLR_BASE_BACKGROUND = 0, STLR_BASE_PREVIOUS_FRAME = 1 };

typedef struct {
    int32_t scene;          /* scene index, -1 outside every scene */
    uint32_t base;          /* STLR_BASE_BACKGROUND or STLR_BASE_PREVIOUS_FRAME */
    double base_at;         /* PREVIOUS_FRAME: draw the frame at this time first (cross-fade) */
    uint8_t background[4];  /* r, g, b, 255 */
    uint32_t draw_count;    /* number of draw commands in this frame */
} stlr_frame;

typedef struct {
    uint64_t first;         /* first frame number */
    uint64_t count;         /* number of identical frames */
} stlr_run;

/* Memory limits for opening. A field left at 0 keeps its default. */
typedef struct {
    uint64_t max_timeline_bytes;  /* timeline size, compressed and decompressed (default 16 MiB) */
    uint32_t max_entries;         /* index entries (default 1048576) */
    uint32_t reserved;            /* 0 */
    uint64_t cache_bytes;         /* stlr_render's cache of decoded and resized pictures (default 512 MiB) */
} stlr_limits;

uint32_t stlr_api_version(void);
const char *stlr_error_string(int code);

/* Open. On failure returns NULL and stores an error code in *err (if err is not NULL). */
stlr_decoder *stlr_open_memory(const uint8_t *data, size_t len, int *err);   /* copies the bytes */
stlr_decoder *stlr_open_callback(stlr_read_fn read, void *ctx, uint64_t size, int *err);
/* The same with limits (NULL = defaults). */
stlr_decoder *stlr_open_memory_ex(const uint8_t *data, size_t len, const stlr_limits *limits, int *err);
stlr_decoder *stlr_open_callback_ex(stlr_read_fn read, void *ctx, uint64_t size, const stlr_limits *limits, int *err);
void stlr_close(stlr_decoder *d);

/* Human-readable message for the last failure on this decoder ("" if none). */
const char *stlr_last_error(const stlr_decoder *d);

int stlr_get_info(const stlr_decoder *d, stlr_info *out);
/* The timeline JSON (NUL-terminated); *len receives its length without the NUL. */
const char *stlr_timeline_json(const stlr_decoder *d, size_t *len);

/* L1: stored bytes of an entry (picture or track). Call with buf = NULL to get the size in *len. kind receives
 * the 4-character kind plus NUL ("jpg ", "png ", "webp", "trak"); may be NULL. */
int stlr_entry_read(stlr_decoder *d, uint32_t id, uint8_t *buf, size_t cap, size_t *len, char kind[5]);
int stlr_get_track(const stlr_decoder *d, uint32_t index, stlr_track *out);

/* L2: what to draw at time t. Writes up to cap commands into draws (may be NULL when cap is 0) and the frame
 * header into frame; frame->draw_count tells how many there are (call again with a bigger buffer if needed). */
int stlr_frame_at(const stlr_decoder *d, double t, stlr_frame *frame, stlr_draw *draws, size_t cap);
/* Earliest time after t at which the frame may change. Returns 1 and sets *next, or 0 if nothing changes again. */
int stlr_next_change(const stlr_decoder *d, double t, double *next);
/* Runs of identical frames. Writes up to cap runs; *count receives the total number. */
int stlr_runs(const stlr_decoder *d, stlr_run *runs, size_t cap, size_t *count);

/* L3: draw the finished frame at time t as RGBA (alpha 255), canvas_h rows of stride bytes (stride >= canvas_w * 4).
 * Decoded pictures are cached inside the decoder. */
int stlr_render(stlr_decoder *d, double t, uint8_t *rgba, size_t stride);

#ifdef __cplusplus
}
#endif
#endif /* STLR_H */
