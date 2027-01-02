// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// C ABI contract for optional ANGLE (BSD-3-Clause) EGL/GLES3 backend.
// At runtime, `src/gpu_hw.rs::AngleProbe` probes `libEGL.{dll,so}` and
// `libGLESv2.{dll,so}` dynamically via `libloading`.

typedef struct M8AngleContext M8AngleContext;

M8AngleContext* m8_angle_create_pbuffer(uint32_t width, uint32_t height);
void m8_angle_destroy(M8AngleContext* ctx);
void m8_angle_clear_color(M8AngleContext* ctx, float r, float g, float b, float a);
void m8_angle_clear(M8AngleContext* ctx);
int m8_angle_read_rgba(M8AngleContext* ctx, uint8_t* out_rgba, uint32_t byte_len);

#ifdef __cplusplus
}
#endif
