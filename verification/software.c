#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/pixdesc.h>
#include <stdio.h>
#include <string.h>

static enum AVPixelFormat software(AVCodecContext *ctx, const enum AVPixelFormat *fmt) {
    (void)ctx;
    for (; *fmt != AV_PIX_FMT_NONE; ++fmt) {
        const AVPixFmtDescriptor *d = av_pix_fmt_desc_get(*fmt);
        if (d && !(d->flags & AV_PIX_FMT_FLAG_HWACCEL)) return *fmt;
    }
    return AV_PIX_FMT_NONE;
}

static int drain(AVCodecContext *ctx, AVFrame *frame, int *count) {
    int r;
    while ((r = avcodec_receive_frame(ctx, frame)) >= 0) {
        if (frame->hw_frames_ctx || frame->format != AV_PIX_FMT_YUV420P ||
            frame->width != 320 || frame->height != 240) return AVERROR_INVALIDDATA;
        ++*count;
        av_frame_unref(frame);
    }
    return r;
}

int main(int argc, char **argv) {
    AVFormatContext *input = NULL;
    if (argc != 2 || avformat_open_input(&input, argv[1], NULL, NULL) < 0 ||
        input->nb_streams != 1 || input->streams[0]->codecpar->codec_id != AV_CODEC_ID_AV1) return 2;
    const AVCodec *codec = avcodec_find_decoder(AV_CODEC_ID_AV1);
    AVCodecContext *ctx = codec ? avcodec_alloc_context3(codec) : NULL;
    if (!ctx || avcodec_parameters_to_context(ctx, input->streams[0]->codecpar) < 0) return 3;
    ctx->thread_count = 16;
    ctx->get_format = software;
    if (avcodec_open2(ctx, codec, NULL) < 0) return 4;
    AVPacket *pkt = av_packet_alloc();
    AVFrame *frame = av_frame_alloc();
    if (!pkt || !frame) return 5;
    int r, frames = 0, packets = 0;
    while ((r = av_read_frame(input, pkt)) >= 0) {
        ++packets;
        r = avcodec_send_packet(ctx, pkt);
        av_packet_unref(pkt);
        if (r < 0) break;
        r = drain(ctx, frame, &frames);
        if (r != AVERROR(EAGAIN)) break;
    }
    if (r == AVERROR_EOF && (r = avcodec_send_packet(ctx, NULL)) >= 0)
        r = drain(ctx, frame, &frames);
    printf("decoder=%s packets=%d frames=%d status=%s\n", codec->name, packets, frames, av_err2str(r));
    av_packet_free(&pkt);
    av_frame_free(&frame);
    avcodec_free_context(&ctx);
    avformat_close_input(&input);
    if (!strcmp(codec->name, "av1") && packets > 0 && !frames && r == AVERROR(ENOSYS)) return 38;
    return frames == 50 && r == AVERROR_EOF && !strcmp(codec->name, "libdav1d") ? 0 : 6;
}
