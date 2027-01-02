// SPDX-License-Identifier: GPL-3.0-or-later
//! M8.2 GLES20 dispatch tests. `gles_dispatch.rs` is included directly via
//! `#[path]` so `lib.rs` stays untouched; a local `m82_gpu` alias mirrors the
//! module path it will see once registered in the crate root.

mod m82_gpu {
    pub use minidex_runtime::m82_gpu::*;
}

#[path = "../src/gles_dispatch.rs"]
mod gles_dispatch;

use gles_dispatch::*;

const VS_FLAT: &str = r#"
attribute vec4 vPosition;
uniform mat4 uMVPMatrix;
void main() {
    gl_Position = uMVPMatrix * vPosition;
}
"#;

const FS_FLAT: &str = r#"
precision mediump float;
uniform vec4 vColor;
void main() {
    gl_FragColor = vColor;
}
"#;

const VS_TEXTURED: &str = r#"
attribute vec4 vPosition;
attribute vec2 vTexCoord;
uniform mat4 uMVPMatrix;
varying vec2 vUv;
void main() {
    gl_Position = uMVPMatrix * vPosition;
    vUv = vTexCoord;
}
"#;

const FS_TEXTURED: &str = r#"
precision mediump float;
uniform sampler2D sTexture;
varying vec2 vUv;
void main() {
    gl_FragColor = texture2D(sTexture, vUv);
}
"#;

const VS_VERTEX_COLOR: &str = r#"
attribute vec4 vPosition;
attribute vec4 vColor;
uniform mat4 uMVPMatrix;
varying vec4 vColorVarying;
void main() {
    gl_Position = uMVPMatrix * vPosition;
    vColorVarying = vColor;
}
"#;

const FS_VERTEX_COLOR: &str = r#"
precision mediump float;
varying vec4 vColorVarying;
void main() {
    gl_FragColor = vColorVarying;
}
"#;

fn build_program(ctx: &mut GlesContext, vs_src: &str, fs_src: &str) -> u32 {
    let vs = ctx.gl_create_shader(GL_VERTEX_SHADER);
    ctx.gl_shader_source(vs, vs_src);
    ctx.gl_compile_shader(vs);
    assert_eq!(
        ctx.gl_get_shader_iv(vs, GL_COMPILE_STATUS),
        GL_TRUE,
        "vs log: {}",
        ctx.gl_get_shader_info_log(vs)
    );
    let fs = ctx.gl_create_shader(GL_FRAGMENT_SHADER);
    ctx.gl_shader_source(fs, fs_src);
    ctx.gl_compile_shader(fs);
    assert_eq!(
        ctx.gl_get_shader_iv(fs, GL_COMPILE_STATUS),
        GL_TRUE,
        "fs log: {}",
        ctx.gl_get_shader_info_log(fs)
    );
    let prog = ctx.gl_create_program();
    ctx.gl_attach_shader(prog, vs);
    ctx.gl_attach_shader(prog, fs);
    ctx.gl_link_program(prog);
    assert_eq!(
        ctx.gl_get_program_iv(prog, GL_LINK_STATUS),
        GL_TRUE,
        "link log: {}",
        ctx.gl_get_program_info_log(prog)
    );
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);
    ctx.gl_use_program(prog);
    prog
}

fn pixel(ctx: &GlesContext, x: i32, y: i32) -> [u8; 4] {
    let rgba = ctx.rgba();
    let w = ctx.framebuffer().width as usize;
    let off = (y as usize * w + x as usize) * 4;
    [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
}

fn assert_pixel(ctx: &GlesContext, x: i32, y: i32, expected: [u8; 4], tol: i32) {
    let got = pixel(ctx, x, y);
    for i in 0..4 {
        assert!(
            (got[i] as i32 - expected[i] as i32).abs() <= tol,
            "pixel ({}, {}) = {:?}, expected {:?} (tol {})",
            x,
            y,
            got,
            expected,
            tol
        );
    }
}

fn identity() -> [f32; 16] {
    m82_gpu::Matrix4::identity().as_array()
}

fn upload_attrib(
    ctx: &mut GlesContext,
    location: i32,
    size: i32,
    stride: i32,
    offset: usize,
    data: &[f32],
) {
    let buf = ctx.gl_gen_buffers(1)[0];
    ctx.gl_bind_buffer(GL_ARRAY_BUFFER, buf);
    ctx.gl_buffer_data_f32(GL_ARRAY_BUFFER, data, GL_STATIC_DRAW);
    ctx.gl_vertex_attrib_pointer(location, size, GL_FLOAT, false, stride, offset);
    ctx.gl_enable_vertex_attrib_array(location);
}

// ---------------------------------------------------------------------------
// Clear / scissor / readback
// ---------------------------------------------------------------------------

#[test]
fn clear_and_scissored_clear() {
    let mut ctx = GlesContext::new(8, 8);
    ctx.gl_clear_color(0.05, 0.75, 0.90, 1.0);
    ctx.gl_clear(GL_COLOR_BUFFER_BIT);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);
    assert_pixel(&ctx, 0, 0, [13, 191, 230, 255], 1);
    assert_pixel(&ctx, 7, 7, [13, 191, 230, 255], 1);

    ctx.gl_scissor(0, 0, 4, 4);
    ctx.gl_enable(GL_SCISSOR_TEST);
    ctx.gl_clear_color(1.0, 0.0, 0.0, 1.0);
    ctx.gl_clear(GL_COLOR_BUFFER_BIT);
    assert_pixel(&ctx, 1, 1, [255, 0, 0, 255], 1);
    assert_pixel(&ctx, 6, 6, [13, 191, 230, 255], 1);
    ctx.gl_disable(GL_SCISSOR_TEST);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);

    // glReadPixels returns bottom-up rows (GLES convention): GL row 0 is the
    // bottom of the framebuffer (fb y = 7 here).
    let mut out = vec![0u8; 8 * 8 * 4];
    ctx.gl_read_pixels(0, 0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, &mut out);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);
    assert_eq!(out[0..4], [13, 191, 230, 255]);
    let top_row_off = 7 * 8 * 4;
    assert_eq!(out[top_row_off..top_row_off + 4], [255, 0, 0, 255]);

    let mut one = [0u8; 3];
    ctx.gl_read_pixels(1, 1, 1, 1, GL_RGB, GL_UNSIGNED_BYTE, &mut one);
    assert_eq!(one, [13, 191, 230]);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);

    // Invalid clear mask / readback args.
    ctx.gl_clear(0x8000);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_VALUE);
    ctx.gl_read_pixels(0, 0, 2, 2, 0x1234, GL_UNSIGNED_BYTE, &mut out);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_ENUM);
}

// ---------------------------------------------------------------------------
// Flat color triangle (glprobe pattern)
// ---------------------------------------------------------------------------

#[test]
fn flat_color_triangle() {
    let mut ctx = GlesContext::new(64, 64);
    ctx.gl_clear_color(0.05, 0.75, 0.90, 1.0);
    ctx.gl_clear(GL_COLOR_BUFFER_BIT);

    let prog = build_program(&mut ctx, VS_FLAT, FS_FLAT);
    let pos_loc = ctx.gl_get_attrib_location(prog, "vPosition");
    assert_eq!(pos_loc, 0);
    assert_eq!(ctx.gl_get_attrib_location(prog, "missing"), -1);

    let mvp = ctx.gl_get_uniform_location(prog, "uMVPMatrix");
    let color = ctx.gl_get_uniform_location(prog, "vColor");
    assert!(mvp >= 0 && color >= 0);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);

    ctx.gl_uniform_matrix_4fv(mvp, false, &identity());
    ctx.gl_uniform_4f(color, 1.0, 0.45, 0.10, 1.0);

    upload_attrib(
        &mut ctx,
        pos_loc,
        3,
        0,
        0,
        &[-0.5, -0.5, 0.0, 0.5, -0.5, 0.0, 0.0, 0.5, 0.0],
    );
    ctx.gl_draw_arrays(GL_TRIANGLES, 0, 3);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);

    // NDC y=0 maps to screen row 32 of 64; triangle covers the middle.
    assert_pixel(&ctx, 32, 40, [255, 115, 26, 255], 2);
    assert_pixel(&ctx, 2, 2, [13, 191, 230, 255], 1);
}

// ---------------------------------------------------------------------------
// Textured quad with stride/offset attribute layout
// ---------------------------------------------------------------------------

#[test]
fn textured_quad() {
    let mut ctx = GlesContext::new(32, 32);
    ctx.gl_clear(GL_COLOR_BUFFER_BIT);

    let prog = build_program(&mut ctx, VS_TEXTURED, FS_TEXTURED);
    let pos_loc = ctx.gl_get_attrib_location(prog, "vPosition");
    let uv_loc = ctx.gl_get_attrib_location(prog, "vTexCoord");
    assert_eq!(pos_loc, 0);
    assert_eq!(uv_loc, 1);
    let mvp = ctx.gl_get_uniform_location(prog, "uMVPMatrix");
    ctx.gl_uniform_matrix_4fv(mvp, false, &identity());

    let tex = ctx.gl_gen_textures(1)[0];
    ctx.gl_bind_texture(GL_TEXTURE_2D, tex);
    // GLES texture data: first row is v=0 (bottom). 2x2: bottom red|green,
    // top blue|white.
    let rgba: [u8; 16] = [
        255, 0, 0, 255, // (0,0) red
        0, 255, 0, 255, // (1,0) green
        0, 0, 255, 255, // (0,1) blue
        255, 255, 255, 255, // (1,1) white
    ];
    ctx.gl_tex_image_2d(
        GL_TEXTURE_2D,
        0,
        GL_RGBA,
        2,
        2,
        0,
        GL_RGBA,
        GL_UNSIGNED_BYTE,
        &rgba,
    );
    ctx.gl_tex_parameter_i(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    ctx.gl_tex_parameter_i(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    ctx.gl_tex_parameter_i(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    ctx.gl_tex_parameter_i(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);

    // Interleaved pos(3) + uv(2) = 20 byte stride; uv at byte offset 12.
    // Zigzag strip order (BL, BR, TL, TR) so the two triangles share the
    // diagonal and cover the quad exactly once.
    let data: [f32; 20] = [
        -1.0, -1.0, 0.0, 0.0, 0.0, // bottom-left
        1.0, -1.0, 0.0, 1.0, 0.0, // bottom-right
        -1.0, 1.0, 0.0, 0.0, 1.0, // top-left
        1.0, 1.0, 0.0, 1.0, 1.0, // top-right
    ];
    let buf = ctx.gl_gen_buffers(1)[0];
    ctx.gl_bind_buffer(GL_ARRAY_BUFFER, buf);
    ctx.gl_buffer_data_f32(GL_ARRAY_BUFFER, &data, GL_STATIC_DRAW);
    ctx.gl_vertex_attrib_pointer(pos_loc, 3, GL_FLOAT, false, 20, 0);
    ctx.gl_enable_vertex_attrib_array(pos_loc);
    ctx.gl_vertex_attrib_pointer(uv_loc, 2, GL_FLOAT, false, 20, 12);
    ctx.gl_enable_vertex_attrib_array(uv_loc);
    ctx.gl_draw_arrays(GL_TRIANGLE_STRIP, 0, 4);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);

    // Screen y is top-down: y=8 is the top half (blue|white), y=24 bottom.
    assert_pixel(&ctx, 8, 24, [255, 0, 0, 255], 1);
    assert_pixel(&ctx, 24, 24, [0, 255, 0, 255], 1);
    assert_pixel(&ctx, 8, 8, [0, 0, 255, 255], 1);
    assert_pixel(&ctx, 24, 8, [255, 255, 255, 255], 1);
}

// ---------------------------------------------------------------------------
// Uniform matrix transform, pixel-space ortho projection
// ---------------------------------------------------------------------------

#[test]
fn uniform_matrix_projection() {
    let mut ctx = GlesContext::new(64, 64);
    ctx.gl_clear_color(0.0, 0.0, 0.0, 1.0);
    ctx.gl_clear(GL_COLOR_BUFFER_BIT);

    let prog = build_program(&mut ctx, VS_FLAT, FS_FLAT);
    let pos_loc = ctx.gl_get_attrib_location(prog, "vPosition");
    let mvp = ctx.gl_get_uniform_location(prog, "uMVPMatrix");
    let color = ctx.gl_get_uniform_location(prog, "vColor");
    ctx.gl_uniform_4f(color, 0.2, 0.9, 0.3, 1.0);

    // Project pixel coordinates (x right, y down) into NDC.
    let ortho = m82_gpu::Matrix4::ortho(0.0, 64.0, 64.0, 0.0, -1.0, 1.0).as_array();
    ctx.gl_uniform_matrix_4fv(mvp, false, &ortho);

    // Only the left 32px half should be covered.
    upload_attrib(
        &mut ctx,
        pos_loc,
        3,
        0,
        0,
        &[4.0, 4.0, 0.0, 28.0, 4.0, 0.0, 28.0, 60.0, 0.0, 4.0, 60.0, 0.0],
    );
    ctx.gl_draw_arrays(GL_TRIANGLE_FAN, 0, 4);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);
    assert_pixel(&ctx, 16, 30, [51, 230, 77, 255], 2);
    assert_pixel(&ctx, 50, 30, [0, 0, 0, 255], 1);
    assert_pixel(&ctx, 2, 2, [0, 0, 0, 255], 1);

    // Transpose must be rejected on GLES2.
    ctx.gl_uniform_matrix_4fv(mvp, true, &ortho);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_VALUE);
}

// ---------------------------------------------------------------------------
// Vertex color, indexed draw, state mapping
// ---------------------------------------------------------------------------

#[test]
fn vertex_color_indexed_and_state() {
    let mut ctx = GlesContext::new(32, 32);
    ctx.gl_clear(GL_COLOR_BUFFER_BIT);

    let prog = build_program(&mut ctx, VS_VERTEX_COLOR, FS_VERTEX_COLOR);
    let pos_loc = ctx.gl_get_attrib_location(prog, "vPosition");
    let col_loc = ctx.gl_get_attrib_location(prog, "vColor");
    let mvp = ctx.gl_get_uniform_location(prog, "uMVPMatrix");
    ctx.gl_uniform_matrix_4fv(mvp, false, &identity());

    // Interleaved pos(2) + color(4): 24-byte stride, color at byte offset 8.
    let data: [f32; 18] = [
        -1.0, -1.0, 1.0, 0.0, 0.0, 1.0, // bottom-left red
        1.0, -1.0, 0.0, 1.0, 0.0, 1.0, // bottom-right green
        0.0, 1.0, 0.0, 0.0, 1.0, 1.0, // top blue
    ];
    let vbo = ctx.gl_gen_buffers(1)[0];
    ctx.gl_bind_buffer(GL_ARRAY_BUFFER, vbo);
    ctx.gl_buffer_data_f32(GL_ARRAY_BUFFER, &data, GL_STATIC_DRAW);
    ctx.gl_vertex_attrib_pointer(pos_loc, 2, GL_FLOAT, false, 24, 0);
    ctx.gl_enable_vertex_attrib_array(pos_loc);
    ctx.gl_vertex_attrib_pointer(col_loc, 4, GL_FLOAT, false, 24, 8);
    ctx.gl_enable_vertex_attrib_array(col_loc);

    let ebo = ctx.gl_gen_buffers(1)[0];
    ctx.gl_bind_buffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
    ctx.gl_buffer_data_u16(GL_ELEMENT_ARRAY_BUFFER, &[0, 1, 2], GL_STATIC_DRAW);
    // Draw a single triangle through the index buffer; use the upper half
    // via scissor to also exercise state mapping.
    ctx.gl_scissor(0, 0, 32, 16);
    ctx.gl_enable(GL_SCISSOR_TEST);
    ctx.gl_draw_elements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, 0);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);

    // Top-center is blue-ish and inside the scissor; bottom half untouched.
    let top_center = pixel(&ctx, 16, 8);
    assert!(
        top_center[2] > 150 && top_center[0] < 120,
        "unexpected {:?}",
        top_center
    );
    assert_pixel(&ctx, 16, 28, [0, 0, 0, 0], 1);

    // Depth test + viewport clipping: clear color only, depth stays 1.0.
    ctx.gl_disable(GL_SCISSOR_TEST);
    ctx.gl_clear_color(0.0, 0.0, 0.0, 1.0);
    ctx.gl_clear(GL_COLOR_BUFFER_BIT);
    ctx.gl_viewport(0, 0, 16, 16);
    ctx.gl_enable(GL_DEPTH_TEST);
    ctx.gl_depth_func(GL_LESS);
    ctx.gl_draw_elements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, 0);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);
    // In the 16x16 viewport the NDC triangle covers x in [4, 12] at y=8;
    // (14, 8) would have been covered by the full-size viewport and must
    // stay clear.
    let inside = pixel(&ctx, 8, 8);
    assert!(
        inside[0] > 0 || inside[2] > 0 || inside[1] > 0,
        "expected draw inside viewport, got {:?}",
        inside
    );
    assert_pixel(&ctx, 14, 8, [0, 0, 0, 255], 1);

    // Depth GREATER against stored 1.0 rejects everything (depth <= 1).
    ctx.gl_clear(GL_COLOR_BUFFER_BIT);
    ctx.gl_depth_func(GL_GREATER);
    ctx.gl_depth_mask(false);
    ctx.gl_enable(GL_BLEND);
    ctx.gl_blend_func(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
    ctx.gl_enable(GL_CULL_FACE);
    ctx.gl_cull_face(GL_FRONT);
    ctx.gl_draw_elements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, 0);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);
    assert_pixel(&ctx, 8, 8, [0, 0, 0, 255], 1);
    assert_eq!(ctx.pipeline.state.depth_func, m82_gpu::DepthFunc::Greater);
    assert!(!ctx.pipeline.state.depth_write);
    assert_eq!(ctx.pipeline.state.cull, m82_gpu::CullMode::Front);
    assert_eq!(
        ctx.pipeline.state.viewport,
        Some(m82_gpu::Rect::new(0, 0, 16, 16))
    );
    assert!(ctx.pipeline.state.blend.is_some());
}

// ---------------------------------------------------------------------------
// Error handling
// ---------------------------------------------------------------------------

#[test]
fn bad_enums_and_program_errors() {
    let mut ctx = GlesContext::new(16, 16);

    // First error wins until queried.
    ctx.gl_enable(0x1234);
    ctx.gl_depth_func(0x0205); // GL_NOTEQUAL unsupported by m82_gpu
    assert_eq!(ctx.gl_get_error(), GL_INVALID_ENUM);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);

    ctx.gl_blend_func(GL_SRC_ALPHA, GL_SRC_ALPHA_SATURATE);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_ENUM);
    ctx.gl_cull_face(0x1111);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_ENUM);
    ctx.gl_viewport(0, 0, -1, 4);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_VALUE);
    ctx.gl_clear(0xFFFF);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_VALUE);

    // Unknown program / shader handles.
    ctx.gl_use_program(999);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_VALUE);
    assert_eq!(ctx.gl_get_attrib_location(999, "vPosition"), -1);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_VALUE);
    assert_eq!(ctx.gl_get_uniform_location(999, "uMVPMatrix"), -1);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_VALUE);

    // Draw with no program bound; invalid primitive enum.
    ctx.gl_draw_arrays(GL_TRIANGLES, 0, 3);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_OPERATION);
    ctx.gl_draw_arrays(0x0002, 0, 3); // GL_LINE_LOOP unsupported
    assert_eq!(ctx.gl_get_error(), GL_INVALID_ENUM);

    // Invalid texture binds / params.
    ctx.gl_bind_texture(GL_TEXTURE_2D, 999);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_OPERATION);
    ctx.gl_tex_parameter_i(GL_TEXTURE_2D, 0x1234, 0);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_ENUM);
    ctx.gl_bind_texture(GL_TEXTURE_2D, 0);
    ctx.gl_tex_parameter_i(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, 0x9999);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_ENUM);

    // Shader compile failure carries a log.
    let bad_vs = ctx.gl_create_shader(GL_VERTEX_SHADER);
    ctx.gl_shader_source(bad_vs, "this is not glsl");
    ctx.gl_compile_shader(bad_vs);
    assert_eq!(ctx.gl_get_shader_iv(bad_vs, GL_COMPILE_STATUS), GL_FALSE);
    assert!(!ctx.gl_get_shader_info_log(bad_vs).is_empty());
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);

    let fs = ctx.gl_create_shader(GL_FRAGMENT_SHADER);
    ctx.gl_shader_source(fs, FS_FLAT);
    ctx.gl_compile_shader(fs);
    assert_eq!(ctx.gl_get_shader_iv(fs, GL_COMPILE_STATUS), GL_TRUE);

    // Link with only a fragment shader fails.
    let bad_prog = ctx.gl_create_program();
    ctx.gl_attach_shader(bad_prog, fs);
    ctx.gl_link_program(bad_prog);
    assert_eq!(ctx.gl_get_program_iv(bad_prog, GL_LINK_STATUS), GL_FALSE);
    assert!(!ctx.gl_get_program_info_log(bad_prog).is_empty());
    ctx.gl_use_program(bad_prog);
    ctx.gl_draw_arrays(GL_TRIANGLES, 0, 3);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_OPERATION);

    // Invalid uniform location on a linked program.
    let prog = build_program(&mut ctx, VS_FLAT, FS_FLAT);
    assert_eq!(ctx.gl_get_uniform_location(prog, "doesNotExist"), -1);
    assert_eq!(ctx.gl_get_error(), GL_NO_ERROR);
    ctx.gl_uniform_4f(99, 1.0, 1.0, 1.0, 1.0);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_OPERATION);
    let mvp = ctx.gl_get_uniform_location(prog, "uMVPMatrix");
    ctx.gl_uniform_4f(mvp, 1.0, 1.0, 1.0, 1.0); // kind mismatch
    assert_eq!(ctx.gl_get_error(), GL_INVALID_OPERATION);

    // Invalid vertex attribute pointer args.
    ctx.gl_enable_vertex_attrib_array(99);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_VALUE);
    ctx.gl_vertex_attrib_pointer(0, 5, GL_FLOAT, false, 0, 0);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_VALUE);
    ctx.gl_vertex_attrib_pointer(0, 4, GL_SHORT, false, 0, 0);
    assert_eq!(ctx.gl_get_error(), GL_INVALID_ENUM);
}
