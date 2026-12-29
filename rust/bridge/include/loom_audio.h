#ifndef LOOM_AUDIO_H
#define LOOM_AUDIO_H

#include "loom_bridge.h"

typedef struct {
    int64_t max_file_bytes;
    double max_seconds;
    int64_t max_payload_bytes;
    int64_t min_sample_rate;
    int64_t max_sample_rate;
    int64_t max_channels;
} LoomAudioBounds;

typedef struct {
    LoomBridgeAnswer samples;
    int64_t rate;
    int64_t channels;
    uint32_t error;
} LoomAudioResult;

typedef struct {
    uint8_t kind;
    bool executable;
} LoomAudioProbe;

typedef struct {
    uint32_t rate;
    uint32_t channels;
    uint32_t frames;
    uint32_t error;
} LoomAudioHeader;

LoomAudioHeader loom_audio_payload_header(uint32_t magic, uint32_t format, uint32_t rate, uint32_t frames, size_t length, LoomAudioBounds limits);
LoomAudioProbe loom_audio_probe(const uint8_t *_Nonnull input, size_t length);
#if defined(__clang__)
__attribute__((pure))
#endif
uint32_t loom_audio_validate(const float *_Nonnull samples, size_t count, int64_t rate, int64_t channels, int64_t frames,
                             double max_seconds, int64_t max_payload_bytes, int64_t min_sample_rate, int64_t max_sample_rate, int64_t max_channels);
LoomAudioResult loom_audio_decode_file(const uint8_t *_Nonnull input, size_t length, LoomAudioBounds limits, bool wave_only);
bool loom_audio_copy_samples(uint64_t id, float *_Nonnull output, size_t count);

#endif
