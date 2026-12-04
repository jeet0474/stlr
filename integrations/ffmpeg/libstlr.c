/*
 * STLR demuxer through libstlr
 *
 * STLR stores each picture of a video once, with a timeline that says where and when it is drawn; audio and
 * subtitle tracks are stored unchanged. This demuxer gives:
 *  - one raw RGBA video stream, drawn by libstlr: one packet per change in the picture, lasting until the next
 *    change (a still slide is one packet);
 *  - every stored audio and subtitle track as its own streams, read by FFmpeg's demuxers and passed through
 *    unchanged, shifted by the track's start time.
 *
 * This file is MIT licensed (see the STLR repository); it builds into FFmpeg with --enable-libstlr.
 */

#include <stlr.h>

#include "libavutil/avstring.h"
#include "libavutil/mem.h"
#include "libavutil/opt.h"
#include "avformat.h"
#include "demux.h"
#include "internal.h"

typedef struct STLRTrack {
    AVFormatContext *fmt;   /* the stored file, opened with FFmpeg's own demuxer */
    AVIOContext *pb;        /* reads `data` */
    uint8_t *data;          /* the stored file's bytes */
    int64_t len, pos;
    int64_t start;          /* the track's start, in AV_TIME_BASE units */
    int first_stream;       /* index of its first stream in the outer context */
    AVPacket *pkt;          /* the next packet, read ahead to interleave */
    int has_pkt, eof;
} STLRTrack;

typedef struct STLRContext {
    const AVClass *class;
    stlr_decoder *dec;
    stlr_info info;
    AVRational frame_tb;    /* 1 / fps */
    int video_index;
    uint64_t frame;         /* next frame number to send */
    int video_done;
    int64_t drop_before;    /* after a seek: track packets ending before this (AV_TIME_BASE) are dropped */
    STLRTrack *tracks;
    int nb_tracks;
} STLRContext;

static int read_at(void *ctx, uint64_t offset, uint8_t *buf, size_t len)
{
    AVIOContext *pb = ctx;
    if (offset > INT64_MAX || avio_seek(pb, offset, SEEK_SET) < 0)
        return -1;
    while (len) {
        int n = avio_read(pb, buf, FFMIN(len, INT_MAX));
        if (n <= 0)
            return -1;
        buf += n;
        len -= n;
    }
    return 0;
}

/* AVIO over a stored track's bytes */
static int track_read(void *opaque, uint8_t *buf, int size)
{
    STLRTrack *t = opaque;
    int n = FFMIN((int64_t)size, t->len - t->pos);
    if (n <= 0)
        return AVERROR_EOF;
    memcpy(buf, t->data + t->pos, n);
    t->pos += n;
    return n;
}

static int64_t track_seek(void *opaque, int64_t offset, int whence)
{
    STLRTrack *t = opaque;
    int64_t to;
    switch (whence & ~AVSEEK_FORCE) {
    case AVSEEK_SIZE: return t->len;
    case SEEK_SET:    to = offset; break;
    case SEEK_CUR:    to = t->pos + offset; break;
    case SEEK_END:    to = t->len + offset; break;
    default:          return AVERROR(EINVAL);
    }
    if (to < 0 || to > t->len)
        return AVERROR(EINVAL);
    return t->pos = to;
}

static int stlr_probe(const AVProbeData *p)
{
    if (p->buf_size >= 8 && !memcmp(p->buf, "STLR", 4))
        return AVPROBE_SCORE_MAX;
    return 0;
}

static int open_track(AVFormatContext *s, const stlr_track *st_info)
{
    STLRContext *c = s->priv_data;
    STLRTrack *t = &c->tracks[c->nb_tracks];
    const AVInputFormat *hint = NULL;
    size_t len = 0;
    uint8_t *buf;
    int ret;

    if (stlr_entry_read(c->dec, st_info->id, NULL, 0, &len, NULL) || !len)
        return AVERROR_INVALIDDATA;
    /* ponytail: the whole stored track is read into memory (as the VLC plugin does); read it in pieces through
     * the decoder if long tracks need it */
    if (!(t->data = av_malloc(len)))
        return AVERROR(ENOMEM);
    if (stlr_entry_read(c->dec, st_info->id, t->data, len, &len, NULL))
        return AVERROR_INVALIDDATA;
    t->len   = len;
    t->start = llrint(st_info->start * AV_TIME_BASE);
    if (!(t->pkt = av_packet_alloc()))
        return AVERROR(ENOMEM);
    if (!(buf = av_malloc(4096)))
        return AVERROR(ENOMEM);
    if (!(t->pb = avio_alloc_context(buf, 4096, 0, t, track_read, NULL, track_seek))) {
        av_free(buf);
        return AVERROR(ENOMEM);
    }
    if (!(t->fmt = avformat_alloc_context()))
        return AVERROR(ENOMEM);
    t->fmt->pb                 = t->pb;
    t->fmt->flags             |= AVFMT_FLAG_CUSTOM_IO;
    t->fmt->interrupt_callback = s->interrupt_callback;
    if ((ret = ff_copy_whiteblacklists(t->fmt, s)) < 0)
        return ret;
    if (strstr(st_info->mime, "vtt"))
        hint = av_find_input_format("webvtt");
    else if (strstr(st_info->mime, "subrip") || strstr(st_info->mime, "srt"))
        hint = av_find_input_format("srt");
    if ((ret = avformat_open_input(&t->fmt, "", hint, NULL)) < 0) {
        av_log(s, AV_LOG_WARNING, "track %u (%s): no demuxer, skipped\n", st_info->id, st_info->mime);
        return ret;
    }
    if ((ret = avformat_find_stream_info(t->fmt, NULL)) < 0)
        return ret;

    t->first_stream = s->nb_streams;
    for (unsigned i = 0; i < t->fmt->nb_streams; i++) {
        AVStream *in = t->fmt->streams[i], *st = avformat_new_stream(s, NULL);
        if (!st)
            return AVERROR(ENOMEM);
        if ((ret = avcodec_parameters_copy(st->codecpar, in->codecpar)) < 0)
            return ret;
        avpriv_set_pts_info(st, 64, in->time_base.num, in->time_base.den);
        st->disposition = st_info->is_default ? AV_DISPOSITION_DEFAULT : 0;
        if (*st_info->lang)
            av_dict_set(&st->metadata, "language", st_info->lang, 0);
        if (*st_info->title)
            av_dict_set(&st->metadata, "title", st_info->title, 0);
    }
    c->nb_tracks++;
    return 0;
}

static void close_track(STLRTrack *t)
{
    avformat_close_input(&t->fmt);
    if (t->pb)
        av_freep(&t->pb->buffer);
    avio_context_free(&t->pb);
    av_packet_free(&t->pkt);
    av_freep(&t->data);
}

static int stlr_read_close(AVFormatContext *s)
{
    STLRContext *c = s->priv_data;
    for (int i = 0; i < c->nb_tracks; i++)
        close_track(&c->tracks[i]);
    av_freep(&c->tracks);
    c->nb_tracks = 0;
    stlr_close(c->dec);
    c->dec = NULL;
    return 0;
}

static int stlr_read_header(AVFormatContext *s)
{
    STLRContext *c = s->priv_data;
    int64_t size = avio_size(s->pb);
    int err = 0;
    AVStream *st;

    if (size <= 0) {
        av_log(s, AV_LOG_ERROR, "the input must have a known size and allow seeking\n");
        return AVERROR(ENOSYS);
    }
    c->dec = stlr_open_callback(read_at, s->pb, size, &err);
    if (!c->dec || stlr_get_info(c->dec, &c->info) || c->info.fps <= 0 || !c->info.canvas_w) {
        av_log(s, AV_LOG_ERROR, "not a usable STLR file: %s\n", stlr_error_string(err));
        return AVERROR_INVALIDDATA;
    }

    if (!(st = avformat_new_stream(s, NULL)))
        return AVERROR(ENOMEM);
    c->video_index            = st->index;
    c->frame_tb               = av_inv_q(av_d2q(c->info.fps, 1 << 24));
    st->codecpar->codec_type  = AVMEDIA_TYPE_VIDEO;
    st->codecpar->codec_id    = AV_CODEC_ID_RAWVIDEO;
    st->codecpar->format      = AV_PIX_FMT_RGBA;
    st->codecpar->width       = c->info.canvas_w;
    st->codecpar->height      = c->info.canvas_h;
    st->codecpar->codec_tag   = 0;
    st->avg_frame_rate        = av_inv_q(c->frame_tb);
    st->duration              = c->info.frame_count;
    st->start_time            = 0;
    st->disposition           = AV_DISPOSITION_DEFAULT;
    avpriv_set_pts_info(st, 64, c->frame_tb.num, c->frame_tb.den);
    s->duration = llrint(c->info.duration * AV_TIME_BASE);

    if (!(c->tracks = av_calloc(c->info.track_count ? c->info.track_count : 1, sizeof(*c->tracks))))
        return AVERROR(ENOMEM);
    for (uint32_t i = 0; i < c->info.track_count; i++) {
        stlr_track tr;
        if (stlr_get_track(c->dec, i, &tr) || !strcmp(tr.type, "attachment"))
            continue;
        if (open_track(s, &tr) < 0) {   /* a track FFmpeg cannot read is left out, the rest still plays */
            close_track(&c->tracks[c->nb_tracks]);
            memset(&c->tracks[c->nb_tracks], 0, sizeof(*c->tracks));
        }
    }
    return 0;
}

/* the next packet of a track, read ahead; its time in AV_TIME_BASE units, or INT64_MAX at its end */
static int64_t track_next(STLRTrack *t)
{
    while (!t->has_pkt && !t->eof) {
        if (av_read_frame(t->fmt, t->pkt) < 0)
            t->eof = 1;
        else
            t->has_pkt = 1;
    }
    if (!t->has_pkt)
        return INT64_MAX;
    {
        AVStream *in = t->fmt->streams[t->pkt->stream_index];
        int64_t ts   = t->pkt->dts != AV_NOPTS_VALUE ? t->pkt->dts : t->pkt->pts;
        return ts == AV_NOPTS_VALUE ? INT64_MIN : av_rescale_q(ts, in->time_base, AV_TIME_BASE_Q) + t->start;
    }
}

static int send_frame(AVFormatContext *s, AVPacket *pkt)
{
    STLRContext *c = s->priv_data;
    double t = ((double)c->frame + 0.5) / c->info.fps;   /* frame k shows time (k + 0.5) / fps */
    size_t stride = (size_t)c->info.canvas_w * 4;
    uint64_t next = c->frame + 1;
    double change;
    int ret;

    if ((ret = av_new_packet(pkt, stride * c->info.canvas_h)) < 0)
        return ret;
    if (stlr_render(c->dec, t, pkt->data, stride)) {
        av_log(s, AV_LOG_ERROR, "drawing %.3f s failed: %s\n", t, stlr_last_error(c->dec));
        return AVERROR_INVALIDDATA;
    }
    /* the frame lasts until the picture next changes; while something moves that is the very next frame */
    if (stlr_next_change(c->dec, t, &change) == 1)
        next = FFMAX(next, (uint64_t)(change * c->info.fps));
    else
        next = c->info.frame_count;
    next = FFMIN(FFMAX(next, c->frame + 1), FFMAX(c->info.frame_count, c->frame + 1));
    pkt->stream_index = c->video_index;
    pkt->pts = pkt->dts = c->frame;
    pkt->duration     = next - c->frame;
    pkt->flags       |= AV_PKT_FLAG_KEY;
    c->frame          = next;
    c->video_done     = c->frame >= c->info.frame_count;
    return 0;
}

static int stlr_read_packet(AVFormatContext *s, AVPacket *pkt)
{
    STLRContext *c = s->priv_data;
    for (;;) {
        /* whatever comes first: the next video frame or the next packet of any track */
        int64_t best = c->video_done ? INT64_MAX : av_rescale_q(c->frame, c->frame_tb, AV_TIME_BASE_Q);
        STLRTrack *t = NULL;
        for (int i = 0; i < c->nb_tracks; i++) {
            int64_t ts = track_next(&c->tracks[i]);
            if (ts < best) {
                best = ts;
                t    = &c->tracks[i];
            }
        }
        if (!t) {
            if (c->video_done)
                return AVERROR_EOF;
            return send_frame(s, pkt);
        }
        {
            AVStream *in  = t->fmt->streams[t->pkt->stream_index];
            int64_t shift = av_rescale_q(t->start, AV_TIME_BASE_Q, in->time_base);
            int64_t end;
            av_packet_move_ref(pkt, t->pkt);
            t->has_pkt = 0;
            if (pkt->pts != AV_NOPTS_VALUE)
                pkt->pts += shift;
            if (pkt->dts != AV_NOPTS_VALUE)
                pkt->dts += shift;
            /* after a seek the track's demuxer may restart a little early; drop what ends before the seek point,
             * which also drops what a negative start puts before the presentation */
            end = pkt->pts != AV_NOPTS_VALUE ? pkt->pts : pkt->dts;
            if (end != AV_NOPTS_VALUE &&
                av_rescale_q(end + pkt->duration, in->time_base, AV_TIME_BASE_Q) < c->drop_before) {
                av_packet_unref(pkt);
                continue;
            }
            pkt->stream_index = t->first_stream + pkt->stream_index;
            return 0;
        }
    }
}

static int stlr_read_seek(AVFormatContext *s, int stream_index, int64_t ts, int flags)
{
    STLRContext *c = s->priv_data;
    int64_t us = stream_index < 0 ? ts : av_rescale_q(ts, s->streams[stream_index]->time_base, AV_TIME_BASE_Q);
    us = FFMAX(us, 0);
    c->frame       = (uint64_t)((double)us / AV_TIME_BASE * c->info.fps);
    c->video_done  = c->frame >= c->info.frame_count;
    c->drop_before = us;
    for (int i = 0; i < c->nb_tracks; i++) {
        STLRTrack *t = &c->tracks[i];
        av_packet_unref(t->pkt);
        t->has_pkt = t->eof = 0;
        /* a track that starts later is read from its beginning */
        av_seek_frame(t->fmt, -1, FFMAX(us - t->start, 0), AVSEEK_FLAG_BACKWARD);
    }
    return 0;
}

static const AVClass stlr_class = {
    .class_name = "libstlr",
    .item_name  = av_default_item_name,
    .version    = LIBAVUTIL_VERSION_INT,
};

const FFInputFormat ff_libstlr_demuxer = {
    .p.name         = "libstlr",
    .p.long_name    = NULL_IF_CONFIG_SMALL("STLR (pictures and a timeline) via libstlr"),
    .p.extensions   = "stlr",
    .p.priv_class   = &stlr_class,
    .priv_data_size = sizeof(STLRContext),
    .flags_internal = FF_INFMT_FLAG_INIT_CLEANUP,
    .read_probe     = stlr_probe,
    .read_header    = stlr_read_header,
    .read_packet    = stlr_read_packet,
    .read_seek      = stlr_read_seek,
    .read_close     = stlr_read_close,
};
