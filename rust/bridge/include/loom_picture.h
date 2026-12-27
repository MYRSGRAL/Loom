#ifndef LOOM_PICTURE_H
#define LOOM_PICTURE_H
#include "loom_bridge.h"

LoomBridgeAnswer loom_picture_bgra(size_t width, size_t height, size_t stride, const uint8_t *_Nonnull pixels, size_t length);
LoomBridgeAnswer loom_picture_draw(size_t width, size_t height, bool opaque, const double *_Nullable program, size_t count, const uint64_t *_Nullable images, size_t image_count);
typedef struct { size_t first_column, end_column, first_row, end_row; bool crisp; } LoomPictureClip;
LoomBridgeAnswer loom_picture_paint(uint64_t id, bool opaque, LoomPictureClip clip, const float *_Nullable mask, size_t mask_count, const double *_Nullable program, size_t count, const uint64_t *_Nullable images, size_t image_count);
bool loom_picture_read(uint64_t id, uint8_t *_Nonnull output, size_t length);

typedef struct { double x, y, width, height; } LoomPictureRect;
typedef struct { double a, b, c, d, tx, ty; } LoomPictureTransform;
typedef struct { LoomPictureRect frame; double radius; uint32_t bits; } LoomPictureCorners;
enum { LOOM_PICTURE_NEAREST = 1, LOOM_PICTURE_TINT = 2, LOOM_PICTURE_CLIP = 4 };
enum { LOOM_PICTURE_PUSH, LOOM_PICTURE_OVER, LOOM_PICTURE_KEEP_ALPHA };

LoomBridgeAnswer loom_picture_layer_open(LoomPictureRect frame);
bool loom_picture_layer_image(uint64_t layer, uint64_t image, LoomPictureRect frame, LoomPictureTransform transform, uint32_t flags, uint32_t tint_rgba, LoomPictureCorners clip);
bool loom_picture_layer_corners(uint64_t layer, LoomPictureTransform transform, LoomPictureCorners clip);
bool loom_picture_layer_group(uint64_t layer, uint32_t operation, float opacity);
LoomBridgeAnswer loom_picture_layer_bitmap(uint64_t layer);
#endif
