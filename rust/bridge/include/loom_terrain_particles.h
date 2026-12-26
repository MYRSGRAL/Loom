#ifndef LOOM_TERRAIN_PARTICLES_H
#define LOOM_TERRAIN_PARTICLES_H

#include "loom_bridge.h"

uint32_t loom_3d_fill(uint32_t op, const uint32_t *_Nonnull input, size_t count,
                      const float *_Nonnull samples, size_t sample_count, uint32_t *_Nonnull output, size_t length);
uint32_t loom_3d_heights(uint32_t op, const uint32_t *_Nonnull input, size_t count, float *_Nonnull output, size_t length);
LoomBridgeAnswer loom_3d_words(uint32_t op, const uint32_t *_Nonnull input, size_t count,
                               const float *_Nonnull samples, size_t sample_count,
                               const float *_Nonnull original, size_t original_count);
LoomBridgeAnswer loom_3d_voxels(const uint32_t *_Nonnull input, size_t count, const uint8_t *_Nonnull bytes, size_t length);
LoomBridgeAnswer loom_3d_make(uint32_t op, const uint32_t *_Nonnull input, size_t count);
uint32_t loom_3d_object_fill(uint64_t id, uint32_t op, const uint32_t *_Nonnull input, size_t count,
                             uint32_t *_Nonnull output, size_t length);

typedef struct { double x, y; } LoomParticlePoint;
typedef struct { double x, y, width, height; } LoomParticleArea;

uint32_t loom_particle_rules(uint32_t op, const double *_Nonnull input, size_t count, double *_Nonnull output, size_t length);
uint64_t loom_particle_seed(const uint8_t *_Nonnull bytes, size_t count);
LoomParticleArea loom_particle_area(double width, double height, double x, double y, double w, double h);
LoomParticlePoint loom_particle_circle(double x, double y, double width, double angle, double fraction);
double loom_particle_rate_scale(double live, double limit, bool f32);
double loom_particle_fraction(double start, double end, double progress, bool f32);
double loom_particle_radians(double degrees);

#endif
