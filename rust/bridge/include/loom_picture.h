#ifndef LOOM_PICTURE_H
#define LOOM_PICTURE_H
#include "loom_bridge.h"

LoomBridgeAnswer loom_picture_bgra(size_t width, size_t height, size_t stride, const uint8_t *_Nonnull pixels, size_t length);
LoomBridgeAnswer loom_picture_draw(size_t width, size_t height, bool opaque, const double *_Nullable program, size_t count, const uint64_t *_Nullable images, size_t image_count);
bool loom_picture_read(uint64_t id, uint8_t *_Nonnull output, size_t length);
#endif
