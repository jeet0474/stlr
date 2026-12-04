/* VLC 3.0 demux plugin for STLR files.
 *
 * Pictures: each frame is drawn with stlr_render (L3) and sent as raw RGBA video, only when it changes
 * (stlr_next_change) and every frame during a fade or a move.
 * Audio and subtitles are stored unchanged inside the file, so each one is opened with VLC's own demuxer
 * (mp4, webvtt, ...) on an in-memory stream. Their clock updates are held back so the shared clock never passes
 * the next video frame. */

#include <stdlib.h>
#include <string.h>

#ifdef _WIN32   /* what VLC's own build gets from compat/vlc_fixups.h; poll() is only named in an unused inline */
#  include <winsock2.h>
int poll(struct pollfd *, unsigned, int);
#endif
#include <vlc_common.h>
#include <vlc_plugin.h>
#include <vlc_demux.h>
#include <vlc_stream.h>

#include "stlr.h"

static int Open(vlc_object_t *);
static void Close(vlc_object_t *);

vlc_module_begin()
    set_shortname("STLR")
    set_description("STLR: still pictures and a timeline")
    set_category(CAT_INPUT)
    set_subcategory(SUBCAT_INPUT_DEMUX)
    set_capability("demux", 200)
    set_callbacks(Open, Close)
    add_shortcut("stlr")
vlc_module_end()

typedef struct sub_t {         /* one stored track played through a nested VLC demuxer */
    es_out_t out;              /* wrapper handed to the nested demuxer; must stay first */
    demux_t *parent;
    demux_t *demux;
    uint8_t *buf;              /* the track's bytes, freed here: the plugin and VLC may use different C runtimes */
    int64_t pcr;               /* last clock the nested demuxer reported (presentation time), VLC_TS_INVALID before */
    int64_t start;             /* the track's `start`: presentation time of its time 0, in microseconds */
    bool is_default;
    bool eof;
} sub_t;

struct demux_sys_t {
    stlr_decoder *dec;
    stlr_info info;
    es_out_id_t *video;
    uint8_t *rgba;
    size_t frame_bytes;
    uint64_t frame;            /* next video frame number to send */
    bool video_done;
    int64_t pcr;               /* the shared clock last set, VLC_TS_INVALID before the first */
    int64_t drop_before;       /* after a seek: stored-track blocks ending before this are dropped */
    sub_t **subs;              /* every audio and subtitle track: the format sets no limit */
    int sub_count;
};

static int64_t frame_pts(const demux_sys_t *s, uint64_t k) {
    return VLC_TS_0 + (int64_t)((double)k / s->info.fps * CLOCK_FREQ);
}

/* ------------------------------------------------------------------ reading the file through VLC's stream */

static int read_at(void *ctx, uint64_t offset, uint8_t *buf, size_t len) {
    stream_t *st = ctx;
    if (vlc_stream_Seek(st, offset) != VLC_SUCCESS)
        return -1;
    return vlc_stream_Read(st, buf, len) == (ssize_t)len ? 0 : -1;
}

/* ------------------------------------------------------------------ es_out wrapper for the nested demuxers */

static es_out_id_t *sub_add(es_out_t *o, const es_format_t *f) {
    sub_t *t = (sub_t *)o;
    es_format_t g;
    es_format_Copy(&g, f);
    /* the file's default track of each type is the one VLC selects first */
    g.i_priority = t->is_default ? ES_PRIORITY_SELECTABLE_MIN + 1 : ES_PRIORITY_SELECTABLE_MIN;
    es_out_id_t *id = es_out_Add(t->parent->out, &g);
    es_format_Clean(&g);
    return id;
}
static int64_t shifted(const sub_t *t, int64_t ts) {   /* track time to presentation time */
    return ts == VLC_TS_INVALID ? ts : ts + t->start;
}
static int sub_send(es_out_t *o, es_out_id_t *id, block_t *b) {
    sub_t *t = (sub_t *)o;
    /* after a seek, VLC's demuxers may restart a little early (mp4 restarts at a chunk boundary): drop what ends
     * before the seek point. A subtitle still on screen ends later and is kept. */
    b->i_pts = shifted(t, b->i_pts);
    b->i_dts = shifted(t, b->i_dts);
    /* this also drops what a negative `start` puts before the presentation begins */
    int64_t from = t->parent->p_sys->drop_before;
    int64_t ts = b->i_pts != VLC_TS_INVALID ? b->i_pts : b->i_dts;   /* a block may carry only its decode time */
    if (ts != VLC_TS_INVALID && ts + b->i_length < from) {
        block_Release(b);
        return VLC_SUCCESS;
    }
    return es_out_Send(t->parent->out, id, b);
}
static void sub_del(es_out_t *o, es_out_id_t *id) {
    sub_t *t = (sub_t *)o;
    es_out_Del(t->parent->out, id);
}
static int sub_control(es_out_t *o, int q, va_list ap) {
    sub_t *t = (sub_t *)o;
    switch (q) {
    case ES_OUT_SET_PCR:                  /* kept; the parent sets the shared clock */
        t->pcr = shifted(t, va_arg(ap, int64_t));
        return VLC_SUCCESS;
    case ES_OUT_SET_GROUP_PCR:
        (void)va_arg(ap, int);
        t->pcr = shifted(t, va_arg(ap, int64_t));
        return VLC_SUCCESS;
    case ES_OUT_RESET_PCR:
        t->pcr = VLC_TS_INVALID;
        return VLC_SUCCESS;
    default:
        return es_out_vaControl(t->parent->out, q, ap);
    }
}

static void open_track(demux_t *d, const stlr_track *tr) {
    demux_sys_t *s = d->p_sys;
    size_t len = 0;
    if (stlr_entry_read(s->dec, tr->id, NULL, 0, &len, NULL) != 0 || len == 0)
        return;
    sub_t **more = realloc(s->subs, (s->sub_count + 1) * sizeof(*more));
    if (!more)
        return;
    s->subs = more;
    uint8_t *buf = malloc(len);
    if (!buf)
        return;
    if (stlr_entry_read(s->dec, tr->id, buf, len, &len, NULL) != 0) {
        free(buf);
        return;
    }
    stream_t *mem = vlc_stream_MemoryNew(d, buf, len, true);    /* preserve: VLC never frees buf */
    if (!mem) {
        free(buf);
        return;
    }
    sub_t *t = calloc(1, sizeof(*t));
    if (!t) {
        vlc_stream_Delete(mem);
        free(buf);
        return;
    }
    t->out.pf_add = sub_add;
    t->out.pf_send = sub_send;
    t->out.pf_del = sub_del;
    t->out.pf_control = sub_control;
    t->parent = d;
    t->pcr = VLC_TS_INVALID;
    t->start = (int64_t)(tr->start * CLOCK_FREQ);
    t->is_default = tr->is_default != 0;
    const char *mod = strstr(tr->mime, "vtt") ? "webvtt" : strstr(tr->mime, "subrip") ? "subtitle" : "any";
    t->demux = demux_New(VLC_OBJECT(d), mod, "", mem, &t->out);
    if (!t->demux) {
        msg_Warn(d, "no VLC demuxer for track %u (%s)", tr->id, tr->mime);
        vlc_stream_Delete(mem);
        free(buf);
        free(t);
        return;
    }
    t->buf = buf;
    if (t->start < 0)   /* the track's first -start seconds come before the presentation: skip them */
        demux_Control(t->demux, DEMUX_SET_TIME, -t->start, true);
    s->subs[s->sub_count++] = t;
}

/* ------------------------------------------------------------------ demux */

static void send_frame(demux_t *d) {
    demux_sys_t *s = d->p_sys;
    double t = ((double)s->frame + 0.5) / s->info.fps;   /* frame k shows time (k + 0.5) / fps */
    block_t *b = block_Alloc(s->frame_bytes);
    if (b && stlr_render(s->dec, t, b->p_buffer, (size_t)s->info.canvas_w * 4) == 0) {
        b->i_pts = b->i_dts = frame_pts(s, s->frame);
        b->i_length = frame_pts(s, s->frame + 1) - b->i_pts;
        es_out_Send(d->out, s->video, b);
    } else {
        if (b)
            block_Release(b);
        msg_Err(d, "render failed at %.3f s: %s", t, stlr_last_error(s->dec));
    }
    /* next frame: the next change, or the very next frame while something moves. During a still the same picture is
     * sent again once a second, so a player or transcoder that dropped one (after a seek, say) gets it back soon. */
    double next;
    uint64_t k = s->frame + 1;
    if (stlr_next_change(s->dec, t, &next) == 1) {
        uint64_t c = (uint64_t)(next * s->info.fps);
        if (c > k)
            k = c;
    } else {
        k = s->info.frame_count;
    }
    uint64_t again = s->frame + (uint64_t)(s->info.fps + 0.5);
    if (k > again)
        k = again;
    s->frame = k;
    if (s->frame >= s->info.frame_count)
        s->video_done = true;
}

static int Demux(demux_t *d) {
    demux_sys_t *s = d->p_sys;
    int64_t vnext = s->video_done ? INT64_MAX : frame_pts(s, s->frame);

    /* feed the nested demuxer that is furthest behind, as long as it is behind the next video frame */
    sub_t *late = NULL;
    for (int i = 0; i < s->sub_count; i++) {
        sub_t *t = s->subs[i];
        if (!t->eof && t->pcr < vnext && (!late || t->pcr < late->pcr))
            late = t;
    }
    if (late) {
        if (demux_Demux(late->demux) != VLC_DEMUXER_SUCCESS)
            late->eof = true;
    } else if (!s->video_done) {
        send_frame(d);
    } else {
        return VLC_DEMUXER_EOF;
    }

    /* shared clock: the earliest of what is still to come */
    int64_t pcr = s->video_done ? INT64_MAX : frame_pts(s, s->frame);
    for (int i = 0; i < s->sub_count; i++)
        if (!s->subs[i]->eof && s->subs[i]->pcr != VLC_TS_INVALID && s->subs[i]->pcr < pcr)
            pcr = s->subs[i]->pcr;
    if (pcr != INT64_MAX && pcr > s->pcr) {
        es_out_SetPCR(d->out, pcr);
        s->pcr = pcr;
    }
    return VLC_DEMUXER_SUCCESS;
}

static void seek_to(demux_t *d, int64_t us) {
    demux_sys_t *s = d->p_sys;
    double t = (double)us / CLOCK_FREQ;
    s->frame = t <= 0 ? 0 : (uint64_t)(t * s->info.fps);
    s->video_done = s->frame >= s->info.frame_count;
    s->drop_before = VLC_TS_0 + us;
    s->pcr = VLC_TS_INVALID;
    for (int i = 0; i < s->sub_count; i++) {
        int64_t in_track = us - s->subs[i]->start;   /* a track that starts later is read from its beginning */
        demux_Control(s->subs[i]->demux, DEMUX_SET_TIME, in_track > 0 ? in_track : 0, true);
        s->subs[i]->pcr = VLC_TS_INVALID;
        s->subs[i]->eof = false;
    }
}

static int Control(demux_t *d, int q, va_list ap) {
    demux_sys_t *s = d->p_sys;
    int64_t length = (int64_t)(s->info.duration * CLOCK_FREQ);
    /* the clock reached, not the next frame (that may be the next slide, far ahead); right after a seek, its target */
    int64_t now = s->pcr == VLC_TS_INVALID ? frame_pts(s, s->frame) - VLC_TS_0 : s->pcr - VLC_TS_0;
    switch (q) {
    case DEMUX_CAN_SEEK:
    case DEMUX_CAN_PAUSE:
    case DEMUX_CAN_CONTROL_PACE:
        *va_arg(ap, bool *) = true;
        return VLC_SUCCESS;
    case DEMUX_SET_PAUSE_STATE:
        return VLC_SUCCESS;
    case DEMUX_GET_PTS_DELAY:
        *va_arg(ap, int64_t *) = INT64_C(300000);
        return VLC_SUCCESS;
    case DEMUX_GET_LENGTH:
        *va_arg(ap, int64_t *) = length;
        return VLC_SUCCESS;
    case DEMUX_GET_TIME:
        *va_arg(ap, int64_t *) = now;
        return VLC_SUCCESS;
    case DEMUX_GET_POSITION:
        *va_arg(ap, double *) = length > 0 ? (double)now / length : 0.0;
        return VLC_SUCCESS;
    case DEMUX_SET_TIME:
        seek_to(d, va_arg(ap, int64_t));
        return VLC_SUCCESS;
    case DEMUX_SET_POSITION:
        seek_to(d, (int64_t)(va_arg(ap, double) * length));
        return VLC_SUCCESS;
    default:
        return VLC_EGENERIC;
    }
}

/* ------------------------------------------------------------------ open / close */

static int Open(vlc_object_t *obj) {
    demux_t *d = (demux_t *)obj;
    const uint8_t *peek;
    if (vlc_stream_Peek(d->s, &peek, 4) < 4 || memcmp(peek, "STLR", 4) != 0)
        return VLC_EGENERIC;
    uint64_t size;
    if (vlc_stream_GetSize(d->s, &size) != VLC_SUCCESS)
        return VLC_EGENERIC;

    demux_sys_t *s = calloc(1, sizeof(*s));
    if (!s)
        return VLC_ENOMEM;
    int err = 0;
    s->dec = stlr_open_callback(read_at, d->s, size, &err);
    if (!s->dec || stlr_get_info(s->dec, &s->info) != 0 || s->info.fps <= 0 || s->info.canvas_w == 0) {
        msg_Err(d, "not a usable STLR file (%s)", stlr_error_string(err));
        if (s->dec)
            stlr_close(s->dec);
        free(s);
        return VLC_EGENERIC;
    }
    d->p_sys = s;
    s->drop_before = VLC_TS_0;
    s->frame_bytes = (size_t)s->info.canvas_w * s->info.canvas_h * 4;

    es_format_t fmt;
    es_format_Init(&fmt, VIDEO_ES, VLC_CODEC_RGBA);
    fmt.video.i_chroma = VLC_CODEC_RGBA;
    fmt.video.i_width = fmt.video.i_visible_width = s->info.canvas_w;
    fmt.video.i_height = fmt.video.i_visible_height = s->info.canvas_h;
    fmt.video.i_sar_num = fmt.video.i_sar_den = 1;
    fmt.video.i_frame_rate = (unsigned)(s->info.fps * 1000 + 0.5);
    fmt.video.i_frame_rate_base = 1000;
    s->video = es_out_Add(d->out, &fmt);

    for (uint32_t i = 0; i < s->info.track_count; i++) {
        stlr_track tr;
        if (stlr_get_track(s->dec, i, &tr) == 0 && strcmp(tr.type, "attachment") != 0)
            open_track(d, &tr);
    }
    msg_Dbg(d, "STLR %ux%u, %.2f fps, %.1f s, %u scenes, %d stored tracks", s->info.canvas_w, s->info.canvas_h,
            s->info.fps, s->info.duration, s->info.scene_count, s->sub_count);

    /* VLC reads once before it applies --start-time, so the tracks would send a block from their beginning first
     * (a stream output keeps it). Start there now; VLC's own seek to the same time later changes nothing. */
    float start = var_InheritFloat(d, "start-time");
    if (start > 0)
        seek_to(d, (int64_t)(start * CLOCK_FREQ));

    d->pf_demux = Demux;
    d->pf_control = Control;
    return VLC_SUCCESS;
}

static void Close(vlc_object_t *obj) {
    demux_t *d = (demux_t *)obj;
    demux_sys_t *s = d->p_sys;
    for (int i = 0; i < s->sub_count; i++) {
        demux_Delete(s->subs[i]->demux);   /* also deletes its memory stream */
        free(s->subs[i]->buf);
        free(s->subs[i]);
    }
    free(s->subs);
    stlr_close(s->dec);
    free(s);
}
