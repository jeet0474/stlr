/* C smoke test for include/stlr.h: opens a file through the read callback and prints what it contains, then
 * builds a small file with the encoder and opens that.
 *   cargo build -p stlr-capi
 *   gcc -std=c99 -Wall -Werror -I crates/stlr-capi/include crates/stlr-capi/tests/c/smoke.c -L target/debug -lstlr -o smoke
 *   ./smoke FILE.stlr        (the stlr shared library must be on the library path)
 */
#include <stdio.h>
#include <stdlib.h>
#include "stlr.h"

/* Struct sizes must match the Rust side (checked there too, in tests/abi.rs). */
_Static_assert(sizeof(stlr_info) == 48, "stlr_info layout");
_Static_assert(sizeof(stlr_track) == 64, "stlr_track layout");
_Static_assert(sizeof(stlr_draw) == 104, "stlr_draw layout");
_Static_assert(sizeof(stlr_frame) == 24, "stlr_frame layout");
_Static_assert(sizeof(stlr_run) == 16, "stlr_run layout");
_Static_assert(sizeof(stlr_limits) == 24, "stlr_limits layout");
_Static_assert(sizeof(stlr_layer) == 160, "stlr_layer layout");

static int read_file(void *ctx, uint64_t offset, uint8_t *buf, size_t len) {
    FILE *f = (FILE *)ctx;
    if (fseek(f, (long)offset, SEEK_SET) != 0) return 1;
    return fread(buf, 1, len, f) == len ? 0 : 1;
}

int main(int argc, char **argv) {
    if (argc < 2) { fprintf(stderr, "usage: smoke FILE.stlr\n"); return 2; }
    FILE *f = fopen(argv[1], "rb");
    if (!f) { perror(argv[1]); return 2; }
    fseek(f, 0, SEEK_END);
    uint64_t size = (uint64_t)ftell(f);

    if (stlr_api_version() < 4) { fprintf(stderr, "library too old\n"); return 1; }
    int err = 0;
    stlr_limits limits = {0};
    limits.cache_bytes = 64u << 20;   /* other fields 0: defaults */
    stlr_decoder *d = stlr_open_callback_ex(read_file, f, size, &limits, &err);
    if (!d) { fprintf(stderr, "open failed: %s\n", stlr_error_string(err)); return 1; }

    stlr_info info;
    stlr_get_info(d, &info);
    printf("v%u tier %u %ux%u @ %.0f fps, %.2f s, %u scenes, %u tracks, %llu frames\n", info.version, info.tier,
           info.canvas_w, info.canvas_h, info.fps, info.duration, info.scene_count, info.track_count,
           (unsigned long long)info.frame_count);

    for (uint32_t i = 0; i < info.track_count; i++) {
        stlr_track t;
        stlr_get_track(d, i, &t);
        size_t len = 0;
        stlr_entry_read(d, t.id, NULL, 0, &len, NULL);
        printf("track %u: %s %s, %zu bytes, starts at %.2f s\n", t.id, t.type, t.mime, len, t.start);
    }

    stlr_frame fr;
    stlr_draw draws[32];
    double t = info.duration / 2;
    stlr_frame_at(d, t, &fr, draws, 32);
    printf("frame at %.2f s: scene %d, %u draw commands\n", t, fr.scene, fr.draw_count);
    for (uint32_t i = 0; i < fr.draw_count && i < 32; i++) {
        if (draws[i].type == STLR_DRAW_PICTURE) {
            char kind[5];
            size_t len = 0;
            stlr_entry_read(d, draws[i].id, NULL, 0, &len, kind);
            printf("  picture %u (%s, %zu bytes) -> [%.0f %.0f %.0f %.0f] opacity %.2f\n", draws[i].id, kind, len,
                   draws[i].dst[0], draws[i].dst[1], draws[i].dst[2], draws[i].dst[3], draws[i].opacity);
        } else {
            printf("  rect -> [%.0f %.0f %.0f %.0f]\n", draws[i].dst[0], draws[i].dst[1], draws[i].dst[2], draws[i].dst[3]);
        }
    }

    size_t runs = 0;
    stlr_runs(d, NULL, 0, &runs);
    printf("%zu runs of identical frames (%llu frames)\n", runs, (unsigned long long)info.frame_count);

    stlr_close(d);
    fclose(f);

    /* encoder: two scenes of generated pixels, the second zooming in, then open the result */
    static uint8_t px[160 * 90 * 3];
    for (size_t i = 0; i < sizeof px; i++) px[i] = (uint8_t)(i * 7);
    stlr_builder *b = stlr_builder_new(320, 180, 30, 1);
    stlr_layer still = {0};
    still.w = 320; still.h = 180;
    stlr_layer zoom = still;
    zoom.crop1[0] = 0.25; zoom.crop1[1] = 0.25; zoom.crop1[2] = 0.5; zoom.crop1[3] = 0.5;
    zoom.flags = STLR_EASE_INOUT;
    if (stlr_builder_threads(b, 2) || stlr_builder_scene(b, 0, 1) || stlr_builder_pixels(b, &still, px, 160, 90, 3) ||
        stlr_builder_scene(b, 1, 2) || stlr_builder_pixels(b, &zoom, px, 160, 90, 3) ||
        stlr_builder_chapter(b, 1, "Zoom")) {
        fprintf(stderr, "build failed: %s\n", stlr_builder_error(b));
        return 1;
    }
    uint8_t *data = NULL;
    size_t len = 0;
    if (stlr_builder_finish(b, &data, &len)) { fprintf(stderr, "finish failed: %s\n", stlr_builder_error(b)); return 1; }
    stlr_builder_free(b);
    d = stlr_open_memory(data, len, &err);
    stlr_bytes_free(data, len);
    if (!d) { fprintf(stderr, "built file does not open: %s\n", stlr_error_string(err)); return 1; }
    stlr_get_info(d, &info);
    printf("built %zu bytes: %ux%u, %.2f s, %u scenes\n", len, info.canvas_w, info.canvas_h, info.duration, info.scene_count);
    stlr_close(d);
    return 0;
}
