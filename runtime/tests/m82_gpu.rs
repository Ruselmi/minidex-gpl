// SPDX-License-Identifier: GPL-3.0-or-later
//! M8.2 clean-room software GPU pipeline tests.

use minidex_runtime::m82_gpu::*;

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

fn assert_color(c: Color, expected: Color, tol: f32) {
    assert!(
        close(c.r, expected.r, tol)
            && close(c.g, expected.g, tol)
            && close(c.b, expected.b, tol)
            && close(c.a, expected.a, tol),
        "color {:?} != expected {:?} (tol {})",
        c,
        expected,
        tol
    );
}

fn fullscreen_quad(color: Color, z: f32) -> [Vertex; 4] {
    [
        Vertex {
            pos: [-1.0, -1.0, z],
            color,
            uv: [0.0, 1.0],
        },
        Vertex {
            pos: [1.0, -1.0, z],
            color,
            uv: [1.0, 1.0],
        },
        Vertex {
            pos: [1.0, 1.0, z],
            color,
            uv: [1.0, 0.0],
        },
        Vertex {
            pos: [-1.0, 1.0, z],
            color,
            uv: [0.0, 0.0],
        },
    ]
}

fn pixel_pipeline(width: i32, height: i32) -> Pipeline {
    let mut p = Pipeline::new(width, height, ColorFormat::Rgba8888);
    p.transform.load_matrix(Matrix4::ortho(
        0.0,
        width as f32,
        height as f32,
        0.0,
        -1.0,
        1.0,
    ));
    p.state.cull = CullMode::None;
    p.clear(Color::BLACK);
    p
}

fn count_non_black(fb: &Framebuffer) -> usize {
    let mut n = 0;
    for y in 0..fb.height {
        for x in 0..fb.width {
            let c = fb.pixel(x, y);
            if c.r > 0.01 || c.g > 0.01 || c.b > 0.01 {
                n += 1;
            }
        }
    }
    n
}

// ---------------------------------------------------------------------------
// Matrix math
// ---------------------------------------------------------------------------

#[test]
fn matrix_translate_scale_product() {
    let m = Matrix4::translate(2.0, 3.0, 0.0).mul(&Matrix4::scale(2.0, 2.0, 2.0));
    let p = m.transform_vec4([1.0, 1.0, 1.0, 1.0]);
    assert!(close(p[0], 4.0, 1e-5));
    assert!(close(p[1], 5.0, 1e-5));
    assert!(close(p[2], 2.0, 1e-5));
    assert!(close(p[3], 1.0, 1e-5));
}

#[test]
fn matrix_rotations_are_orthonormal() {
    let r = Matrix4::rotate_z(std::f32::consts::FRAC_PI_2);
    let p = r.transform_vec4([1.0, 0.0, 0.0, 1.0]);
    assert!(close(p[0], 0.0, 1e-5));
    assert!(close(p[1], 1.0, 1e-5));
    let x = Matrix4::rotate_x(std::f32::consts::FRAC_PI_2).transform_vec4([0.0, 1.0, 0.0, 1.0]);
    assert!(close(x[1], 0.0, 1e-5));
    assert!(close(x[2], 1.0, 1e-5));
    let y = Matrix4::rotate_y(std::f32::consts::FRAC_PI_2).transform_vec4([1.0, 0.0, 0.0, 1.0]);
    assert!(close(y[0], 0.0, 1e-5));
    assert!(close(y[2], -1.0, 1e-5));
}

#[test]
fn matrix_ortho_maps_pixel_corners_to_ndc() {
    let m = Matrix4::ortho(0.0, 640.0, 480.0, 0.0, -1.0, 1.0);
    let top_left = m.transform_vec4([0.0, 0.0, 0.0, 1.0]);
    assert!(close(top_left[0], -1.0, 1e-5));
    assert!(close(top_left[1], 1.0, 1e-5));
    let bottom_right = m.transform_vec4([640.0, 480.0, 0.0, 1.0]);
    assert!(close(bottom_right[0], 1.0, 1e-5));
    assert!(close(bottom_right[1], -1.0, 1e-5));
}

#[test]
fn matrix_perspective_maps_near_and_far_to_ndc_bounds() {
    let m = Matrix4::perspective(60.0, 16.0 / 9.0, 1.0, 100.0);
    let near = m.transform_vec4([0.0, 0.0, -1.0, 1.0]);
    assert!(close(near[2] / near[3], -1.0, 1e-5));
    let far = m.transform_vec4([0.0, 0.0, -100.0, 1.0]);
    assert!(close(far[2] / far[3], 1.0, 1e-4));
    let point = m.transform_vec4([0.0, 0.0, -10.0, 1.0]);
    assert!(close(point[2] / point[3], 0.8181809, 1e-3));
    assert!(point[3] > 0.0);
}

#[test]
fn matrix_look_at_moves_camera_target_to_origin() {
    let view = Matrix4::look_at([0.0, 0.0, 5.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let p = view.transform_point([0.0, 0.0, 0.0]);
    assert!(close(p[0], 0.0, 1e-5));
    assert!(close(p[1], 0.0, 1e-5));
    assert!(close(p[2], -5.0, 1e-5));
}

#[test]
fn transform_stack_push_pop_and_hierarchy() {
    let mut stack = TransformStack::new();
    stack.translate(10.0, 0.0, 0.0);
    stack.push();
    stack.translate(0.0, 5.0, 0.0);
    stack.rotate_z(std::f32::consts::FRAC_PI_2);
    stack.scale(2.0, 2.0, 1.0);
    let inner = stack.current().transform_point([1.0, 0.0, 0.0]);
    assert!(close(inner[0], 10.0, 1e-4));
    assert!(close(inner[1], 7.0, 1e-4));
    assert!(stack.pop());
    let outer = stack.current().transform_point([0.0, 0.0, 0.0]);
    assert!(close(outer[0], 10.0, 1e-5));
    assert!(close(outer[1], 0.0, 1e-5));
    assert_eq!(stack.depth(), 1);
}

#[test]
fn transform_stack_projections() {
    let mut stack = TransformStack::new();
    stack.perspective(60.0, 1.0, 1.0, 100.0);
    let p = stack.current().transform_point([0.0, 0.0, -1.0]);
    assert!(close(p[2], -1.0, 1e-4));
    stack.load_identity();
    stack.ortho(0.0, 10.0, 10.0, 0.0, -1.0, 1.0);
    let q = stack.current().transform_point([5.0, 5.0, 0.0]);
    assert!(close(q[0], 0.0, 1e-5));
    assert!(close(q[1], 0.0, 1e-5));
}

// ---------------------------------------------------------------------------
// Color formats and framebuffer storage
// ---------------------------------------------------------------------------

#[test]
fn rgba8888_and_rgb565_framebuffer_roundtrip() {
    let mut fb = Framebuffer::new(2, 2, ColorFormat::Rgba8888);
    fb.set_pixel(0, 0, Color::from_u8(255, 128, 0, 255));
    fb.set_pixel(1, 1, Color::from_u8(0, 64, 255, 128));
    assert_eq!(fb.pixels.len(), 2 * 2 * 4);
    assert_eq!(&fb.pixels[0..4], &[255, 128, 0, 255]);
    assert_color(fb.pixel(0, 0), Color::from_u8(255, 128, 0, 255), 0.002);
    assert_color(fb.pixel(1, 1), Color::from_u8(0, 64, 255, 128), 0.002);
    // out of bounds reads are transparent and writes are ignored
    assert_eq!(fb.pixel(9, 9), Color::TRANSPARENT);
    fb.set_pixel(9, 9, Color::RED);

    let mut fb565 = Framebuffer::new(2, 2, ColorFormat::Rgb565);
    fb565.set_pixel(0, 0, Color::RED);
    fb565.set_pixel(1, 1, Color::from_u8(0, 255, 0, 255));
    assert_eq!(fb565.pixels.len(), 2 * 2 * 2);
    let expected_red = Color::from_rgb565(Color::RED.to_rgb565());
    assert_color(fb565.pixel(0, 0), expected_red, 0.02);
    assert_eq!(fb565.pixel(0, 0).a, 1.0);
    assert!(fb565.pixel(1, 1).g > 0.97);
    assert_eq!(fb565.to_rgb565().len(), 8);
}

#[test]
fn pipeline_renders_into_rgb565_target() {
    let mut p = Pipeline::new(4, 4, ColorFormat::Rgb565);
    p.clear(Color::BLACK);
    p.shader = Shader::Flat(Color::from_u8(255, 0, 0, 255));
    let quad = fullscreen_quad(Color::WHITE, 0.0);
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    let c = p.framebuffer.pixel(2, 2);
    assert!(c.r > 0.95 && c.g < 0.05 && c.b < 0.05);
    assert_eq!(p.framebuffer.to_rgb888().len(), 4 * 4 * 3);
    assert_eq!(p.framebuffer.to_rgba8888().len(), 4 * 4 * 4);
}

#[test]
fn framebuffer_to_surface_and_bmp() {
    let fb = render_demo(64, 48, ColorFormat::Rgba8888);
    let surface = fb.to_surface();
    assert_eq!(surface.width, 64);
    assert_eq!(surface.height, 48);
    assert_eq!(surface.pixels, fb.to_rgb888());
    let bmp = fb.to_bmp();
    assert_eq!(&bmp[0..2], b"BM");
    assert_eq!(bmp.len(), 54 + 64 * 48 * 3);
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("m82_gpu_demo.bmp");
    std::fs::write(&path, &bmp).expect("write demo BMP");
    assert!(std::fs::metadata(&path).unwrap().len() > 0);
}

// ---------------------------------------------------------------------------
// Triangle rasterization, clipping, culling
// ---------------------------------------------------------------------------

#[test]
fn triangle_pixel_coverage_and_top_left_rule() {
    let mut p = pixel_pipeline(8, 8);
    p.shader = Shader::Flat(Color::RED);
    let tri = [
        Vertex::xy(0.0, 0.0),
        Vertex::xy(8.0, 0.0),
        Vertex::xy(0.0, 8.0),
    ];
    p.draw_arrays(Primitive::Triangles, &tri);
    // pixel centers with px + py <= 7 are inside (edge pixels included once)
    assert_eq!(count_non_black(&p.framebuffer), 36);
    assert_color(p.framebuffer.pixel(1, 1), Color::RED, 0.002);
    assert_color(p.framebuffer.pixel(6, 1), Color::RED, 0.002);
    assert_color(p.framebuffer.pixel(1, 6), Color::RED, 0.002);
    assert_color(p.framebuffer.pixel(7, 1), Color::BLACK, 0.002);
    assert_color(p.framebuffer.pixel(6, 6), Color::BLACK, 0.002);
    // depth was written as the ortho mid-plane
    assert!(close(p.framebuffer.depth_at(1, 1), 0.5, 1e-5));
}

#[test]
fn triangle_coverage_is_winding_independent() {
    let mut a = pixel_pipeline(8, 8);
    a.shader = Shader::Flat(Color::RED);
    a.draw_arrays(
        Primitive::Triangles,
        &[Vertex::xy(0.0, 0.0), Vertex::xy(8.0, 0.0), Vertex::xy(0.0, 8.0)],
    );
    let mut b = pixel_pipeline(8, 8);
    b.shader = Shader::Flat(Color::RED);
    b.draw_arrays(
        Primitive::Triangles,
        &[Vertex::xy(0.0, 0.0), Vertex::xy(0.0, 8.0), Vertex::xy(8.0, 0.0)],
    );
    assert_eq!(count_non_black(&a.framebuffer), 36);
    assert_eq!(count_non_black(&b.framebuffer), 36);
    for y in 0..8 {
        for x in 0..8 {
            assert_eq!(
                a.framebuffer.pixel(x, y),
                b.framebuffer.pixel(x, y),
                "coverage mismatch at ({}, {})",
                x,
                y
            );
        }
    }
}

#[test]
fn back_and_front_face_culling() {
    // (0,0) -> (8,0) -> (0,8) is clockwise on screen (y-down), i.e. back-facing
    // by the GLES CCW-in-NDC convention.
    let cw = [Vertex::xy(0.0, 0.0), Vertex::xy(8.0, 0.0), Vertex::xy(0.0, 8.0)];
    let ccw = [Vertex::xy(0.0, 0.0), Vertex::xy(0.0, 8.0), Vertex::xy(8.0, 0.0)];

    let mut p = pixel_pipeline(8, 8);
    p.shader = Shader::Flat(Color::RED);
    p.state.cull = CullMode::Back;
    p.draw_arrays(Primitive::Triangles, &cw);
    assert_eq!(count_non_black(&p.framebuffer), 0, "back face should be culled");
    p.draw_arrays(Primitive::Triangles, &ccw);
    assert_eq!(count_non_black(&p.framebuffer), 36, "front face should draw");

    let mut p = pixel_pipeline(8, 8);
    p.shader = Shader::Flat(Color::RED);
    p.state.cull = CullMode::Front;
    p.draw_arrays(Primitive::Triangles, &cw);
    assert_eq!(count_non_black(&p.framebuffer), 36, "back face draws when front is culled");
    p.clear(Color::BLACK);
    p.draw_arrays(Primitive::Triangles, &ccw);
    assert_eq!(count_non_black(&p.framebuffer), 0, "front face should be culled");
}

#[test]
fn viewport_transforms_and_clips_geometry() {
    let mut p = Pipeline::new(8, 8, ColorFormat::Rgba8888);
    p.clear(Color::BLACK);
    p.shader = Shader::Flat(Color::RED);
    p.state.viewport = Some(Rect::new(2, 2, 4, 4));
    let quad = fullscreen_quad(Color::WHITE, 0.0);
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    assert_eq!(count_non_black(&p.framebuffer), 16);
    assert_color(p.framebuffer.pixel(1, 1), Color::BLACK, 0.002);
    assert_color(p.framebuffer.pixel(2, 2), Color::RED, 0.002);
    assert_color(p.framebuffer.pixel(5, 5), Color::RED, 0.002);
    assert_color(p.framebuffer.pixel(6, 6), Color::BLACK, 0.002);
}

#[test]
fn scissor_clips_pixels() {
    let mut p = Pipeline::new(8, 8, ColorFormat::Rgba8888);
    p.clear(Color::BLACK);
    p.shader = Shader::Flat(Color::GREEN);
    p.state.scissor = Some(Rect::new(2, 2, 4, 4));
    let quad = fullscreen_quad(Color::WHITE, 0.0);
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    assert_eq!(count_non_black(&p.framebuffer), 16);
    assert_color(p.framebuffer.pixel(1, 1), Color::BLACK, 0.002);
    assert_color(p.framebuffer.pixel(3, 3), Color::GREEN, 0.002);
    assert_color(p.framebuffer.pixel(6, 6), Color::BLACK, 0.002);
}

#[test]
fn triangle_extending_past_viewport_is_clipped() {
    let mut p = pixel_pipeline(8, 8);
    p.shader = Shader::Flat(Color::RED);
    let tri = [
        Vertex::xy(-8.0, -8.0),
        Vertex::xy(16.0, -8.0),
        Vertex::xy(4.0, 16.0),
    ];
    p.draw_arrays(Primitive::Triangles, &tri);
    assert_eq!(count_non_black(&p.framebuffer), 64);
    assert_color(p.framebuffer.pixel(0, 0), Color::RED, 0.002);
    assert_color(p.framebuffer.pixel(7, 7), Color::RED, 0.002);
}

#[test]
fn triangle_strip_and_fan_cover_quad() {
    // NDC quad: BL, BR, TL, TR with a strip then a fan over the same corners.
    let mut strip = Pipeline::new(8, 8, ColorFormat::Rgba8888);
    strip.clear(Color::BLACK);
    strip.shader = Shader::Flat(Color::RED);
    // Strip order is BL, BR, TL, TR so successive triangles share an edge.
    let strip_verts = [
        Vertex::xy(-1.0, -1.0),
        Vertex::xy(1.0, -1.0),
        Vertex::xy(-1.0, 1.0),
        Vertex::xy(1.0, 1.0),
    ];
    strip.draw_arrays(Primitive::TriangleStrip, &strip_verts);
    assert_eq!(count_non_black(&strip.framebuffer), 64);

    let mut fan = Pipeline::new(8, 8, ColorFormat::Rgba8888);
    fan.clear(Color::BLACK);
    fan.shader = Shader::Flat(Color::RED);
    let quad = fullscreen_quad(Color::WHITE, 0.0);
    fan.draw_arrays(Primitive::TriangleFan, &quad);
    assert_eq!(count_non_black(&fan.framebuffer), 64);
}

// ---------------------------------------------------------------------------
// Depth, blending
// ---------------------------------------------------------------------------

#[test]
fn depth_test_keeps_near_fragment() {
    let mut p = Pipeline::new(8, 8, ColorFormat::Rgba8888);
    p.clear(Color::BLACK);
    p.state.cull = CullMode::None;
    p.state.depth_test = true;
    p.state.depth_write = true;
    p.state.depth_func = DepthFunc::Less;

    let near = fullscreen_quad(Color::RED, -0.5);
    let far = fullscreen_quad(Color::BLUE, 0.5);
    p.shader = Shader::Flat(Color::RED);
    p.draw_elements(Primitive::Triangles, &near, &[0, 1, 2, 0, 2, 3]);
    p.shader = Shader::Flat(Color::BLUE);
    p.draw_elements(Primitive::Triangles, &far, &[0, 1, 2, 0, 2, 3]);
    assert_color(p.framebuffer.pixel(3, 3), Color::RED, 0.002);
    assert!(close(p.framebuffer.depth_at(3, 3), 0.25, 1e-5));

    // Far first, near second: near still wins.
    p.clear(Color::BLACK);
    p.shader = Shader::Flat(Color::BLUE);
    p.draw_elements(Primitive::Triangles, &far, &[0, 1, 2, 0, 2, 3]);
    p.shader = Shader::Flat(Color::RED);
    p.draw_elements(Primitive::Triangles, &near, &[0, 1, 2, 0, 2, 3]);
    assert_color(p.framebuffer.pixel(3, 3), Color::RED, 0.002);

    // GEqual also lets the near one through; Less rejects it once near is stored.
    p.clear(Color::BLACK);
    p.shader = Shader::Flat(Color::RED);
    p.draw_elements(Primitive::Triangles, &near, &[0, 1, 2, 0, 2, 3]);
    p.state.depth_func = DepthFunc::Greater;
    p.shader = Shader::Flat(Color::BLUE);
    p.draw_elements(Primitive::Triangles, &far, &[0, 1, 2, 0, 2, 3]);
    assert_color(p.framebuffer.pixel(3, 3), Color::BLUE, 0.002);

    // Depth test disabled: later draw overwrites regardless of depth.
    p.state.depth_test = false;
    p.shader = Shader::Flat(Color::GREEN);
    p.draw_elements(Primitive::Triangles, &near, &[0, 1, 2, 0, 2, 3]);
    assert_color(p.framebuffer.pixel(3, 3), Color::GREEN, 0.002);
}

#[test]
fn depth_write_disabled_does_not_update_buffer() {
    let mut p = Pipeline::new(4, 4, ColorFormat::Rgba8888);
    p.clear(Color::BLACK);
    p.state.depth_test = true;
    p.state.depth_write = false;
    p.shader = Shader::Flat(Color::RED);
    let quad = fullscreen_quad(Color::WHITE, -0.5);
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    assert_color(p.framebuffer.pixel(1, 1), Color::RED, 0.002);
    assert!(close(p.framebuffer.depth_at(1, 1), 1.0, 1e-6));
}

#[test]
fn alpha_blending_composites_over_destination() {
    let mut p = Pipeline::new(4, 4, ColorFormat::Rgba8888);
    p.clear(Color::BLACK);
    p.state.blend = Some(BlendState::ALPHA);
    p.shader = Shader::Flat(Color::new(1.0, 0.0, 0.0, 0.5));
    let quad = fullscreen_quad(Color::WHITE, 0.0);
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    let c = p.framebuffer.pixel(2, 2);
    assert!(close(c.r, 0.5, 0.01), "r = {}", c.r);
    assert!(close(c.g, 0.0, 0.01));
    assert!(close(c.b, 0.0, 0.01));
    // alpha: 0.5*0.5 + 1.0*0.5 = 0.75
    assert!(close(c.a, 0.75, 0.01), "a = {}", c.a);

    // Additive blending brightens the existing destination.
    p.clear(Color::from_u8(64, 0, 0, 255));
    p.state.blend = Some(BlendState::ADDITIVE);
    p.shader = Shader::Flat(Color::new(0.5, 0.0, 0.0, 1.0));
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    let c = p.framebuffer.pixel(1, 1);
    assert!(close(c.r, (64.0f32 / 255.0 + 0.5).min(1.0), 0.01), "r = {}", c.r);
}

#[test]
fn blend_factor_math() {
    let src = Color::new(0.8, 0.4, 0.0, 0.5);
    let dst = Color::new(0.2, 0.4, 1.0, 1.0);
    let out = blend_colors(BlendState::ALPHA, src, dst);
    assert!(close(out.r, 0.8 * 0.5 + 0.2 * 0.5, 1e-5));
    assert!(close(out.g, 0.4 * 0.5 + 0.4 * 0.5, 1e-5));
    assert!(close(out.b, 0.0 * 0.5 + 1.0 * 0.5, 1e-5));
    assert!(close(out.a, 0.5 * 0.5 + 1.0 * 0.5, 1e-5));
}

// ---------------------------------------------------------------------------
// Textures
// ---------------------------------------------------------------------------

fn sample_texture() -> Texture {
    let pixels = [
        Color::RED,
        Color::GREEN,
        Color::BLUE,
        Color::WHITE,
    ];
    let mut rgba = Vec::new();
    for c in pixels {
        rgba.extend_from_slice(&c.to_rgba_u8());
    }
    Texture::from_rgba(2, 2, &rgba).unwrap()
}

#[test]
fn texture_nearest_and_bilinear_sampling() {
    let tex = sample_texture();
    assert_eq!(tex.mag_filter, TextureFilter::Nearest);
    assert_color(tex.sample(0.25, 0.25), Color::RED, 0.002);
    assert_color(tex.sample(0.75, 0.25), Color::GREEN, 0.002);
    assert_color(tex.sample(0.25, 0.75), Color::BLUE, 0.002);
    assert_color(tex.sample(0.75, 0.75), Color::WHITE, 0.002);

    let mut linear = tex.clone();
    linear.mag_filter = TextureFilter::Linear;
    // Center of a 2x2 texture is the average of red, green, blue and white.
    assert_color(linear.sample(0.5, 0.5), Color::new(0.5, 0.5, 0.5, 1.0), 0.002);
    assert_color(linear.sample(0.25, 0.25), Color::RED, 0.002);
    // Halfway between the red and green texels.
    let mid = linear.sample(0.5, 0.25);
    assert!(mid.r > 0.4 && mid.g > 0.4 && mid.b < 0.1 && mid.a > 0.99);
}

#[test]
fn texture_wrap_modes() {
    let mut rgba = Vec::new();
    rgba.extend_from_slice(&Color::RED.to_rgba_u8());
    rgba.extend_from_slice(&Color::GREEN.to_rgba_u8());
    let base = Texture::from_rgba(2, 1, &rgba).unwrap();

    // Repeat: u=1.25 -> texel index 2 -> wraps to 0.
    let repeat = base.clone();
    assert_eq!(repeat.wrap_s, TextureWrap::Repeat);
    assert_color(repeat.sample(1.25, 0.5), Color::RED, 0.002);
    assert_color(repeat.sample(-0.25, 0.5), Color::GREEN, 0.002);

    // Clamp: u=1.25 -> index 2 clamped to 1.
    let mut clamp = base.clone();
    clamp.set_wrap(TextureWrap::ClampToEdge);
    assert_color(clamp.sample(1.25, 0.5), Color::GREEN, 0.002);
    assert_color(clamp.sample(-0.25, 0.5), Color::RED, 0.002);
    assert_color(clamp.sample(0.75, 0.5), Color::GREEN, 0.002);

    // Mirrored repeat: indices 0,1,1,0.
    let mut mirror = base.clone();
    mirror.set_wrap(TextureWrap::MirroredRepeat);
    assert_color(mirror.sample(1.25, 0.5), Color::GREEN, 0.002);
    assert_color(mirror.sample(2.25, 0.5), Color::RED, 0.002);
}

#[test]
fn texture_gles_parameters_and_constructors() {
    let mut tex = Texture::solid(2, 2, Color::WHITE);
    assert_eq!(tex.get_param(GL_TEXTURE_MAG_FILTER), Some(GL_NEAREST));
    assert_eq!(tex.get_param(GL_TEXTURE_MIN_FILTER), Some(GL_NEAREST));
    assert_eq!(tex.get_param(GL_TEXTURE_WRAP_S), Some(GL_REPEAT));
    assert_eq!(tex.get_param(GL_TEXTURE_WRAP_T), Some(GL_REPEAT));

    assert!(tex.set_param(GL_TEXTURE_MAG_FILTER, GL_LINEAR));
    assert!(tex.set_param(GL_TEXTURE_MIN_FILTER, GL_LINEAR));
    assert!(tex.set_param(GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE));
    assert!(tex.set_param(GL_TEXTURE_WRAP_T, GL_MIRRORED_REPEAT));
    assert_eq!(tex.mag_filter, TextureFilter::Linear);
    assert_eq!(tex.min_filter, TextureFilter::Linear);
    assert_eq!(tex.wrap_s, TextureWrap::ClampToEdge);
    assert_eq!(tex.wrap_t, TextureWrap::MirroredRepeat);
    assert_eq!(tex.get_param(GL_TEXTURE_WRAP_T), Some(GL_MIRRORED_REPEAT));
    assert!(!tex.set_param(0x1234, GL_LINEAR));
    assert!(!tex.set_param(GL_TEXTURE_MAG_FILTER, 0x9999));
    assert_eq!(tex.get_param(0x1234), None);

    let rgb = [255u8, 0, 0, 0, 255, 0];
    let from_rgb = Texture::from_rgb888(2, 1, &rgb).unwrap();
    assert_color(from_rgb.texel(0, 0), Color::RED, 0.002);
    assert_color(from_rgb.texel(1, 0), Color::GREEN, 0.002);

    let mut rgb565 = Vec::new();
    rgb565.extend_from_slice(&Color::BLUE.to_rgb565().to_le_bytes());
    rgb565.extend_from_slice(&Color::RED.to_rgb565().to_le_bytes());
    let from_565 = Texture::from_rgb565(2, 1, &rgb565).unwrap();
    assert!(from_565.texel(0, 0).b > 0.95);
    assert!(from_565.texel(1, 0).r > 0.95);

    assert!(Texture::from_rgba(2, 2, &[0; 4]).is_err());
    let checker = Texture::checker(4, 4, 2, Color::RED, Color::BLUE);
    assert_color(checker.texel(0, 0), Color::RED, 0.002);
    assert_color(checker.texel(2, 0), Color::BLUE, 0.002);
}

#[test]
fn textured_quad_samples_texels_across_screen() {
    let mut p = Pipeline::new(4, 4, ColorFormat::Rgba8888);
    p.clear(Color::BLACK);
    p.state.cull = CullMode::None;
    p.bind_texture(Some(sample_texture()));
    p.shader = Shader::Textured { tint: Color::WHITE };
    let quad = fullscreen_quad(Color::WHITE, 0.0);
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    assert_color(p.framebuffer.pixel(0, 0), Color::RED, 0.01);
    assert_color(p.framebuffer.pixel(3, 0), Color::GREEN, 0.01);
    assert_color(p.framebuffer.pixel(0, 3), Color::BLUE, 0.01);
    assert_color(p.framebuffer.pixel(3, 3), Color::WHITE, 0.01);

    // Tint modulates the texture sample; disabled texture falls back to tint.
    p.shader = Shader::Textured {
        tint: Color::new(0.5, 0.5, 0.5, 1.0),
    };
    p.clear(Color::BLACK);
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    assert_color(p.framebuffer.pixel(3, 3), Color::new(0.5, 0.5, 0.5, 1.0), 0.01);
    p.bind_texture(None);
    p.clear(Color::BLACK);
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    assert_color(p.framebuffer.pixel(1, 1), Color::new(0.5, 0.5, 0.5, 1.0), 0.01);
}

// ---------------------------------------------------------------------------
// Shaders
// ---------------------------------------------------------------------------

#[test]
fn vertex_color_shader_interpolates_gradient() {
    let mut p = Pipeline::new(8, 1, ColorFormat::Rgba8888);
    p.clear(Color::BLACK);
    p.state.cull = CullMode::None;
    p.shader = Shader::VertexColor;
    let quad = [
        Vertex {
            pos: [-1.0, -1.0, 0.0],
            color: Color::RED,
            uv: [0.0, 1.0],
        },
        Vertex {
            pos: [1.0, -1.0, 0.0],
            color: Color::BLUE,
            uv: [1.0, 1.0],
        },
        Vertex {
            pos: [1.0, 1.0, 0.0],
            color: Color::BLUE,
            uv: [1.0, 0.0],
        },
        Vertex {
            pos: [-1.0, 1.0, 0.0],
            color: Color::RED,
            uv: [0.0, 0.0],
        },
    ];
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    let left = p.framebuffer.pixel(0, 0);
    let right = p.framebuffer.pixel(7, 0);
    assert!(left.r > 0.88 && left.b < 0.12, "left = {:?}", left);
    assert!(right.r < 0.12 && right.b > 0.88, "right = {:?}", right);
    let mid_l = p.framebuffer.pixel(3, 0);
    let mid_r = p.framebuffer.pixel(4, 0);
    assert!((mid_l.r + mid_l.b - 1.0).abs() < 0.02);
    assert!(mid_l.r > mid_r.r);
    assert!(close(mid_l.r + mid_r.r, 1.0, 0.02));
}

#[test]
fn gradient_shader_spans_viewport() {
    let mut p = Pipeline::new(8, 1, ColorFormat::Rgba8888);
    p.clear(Color::BLACK);
    p.shader = Shader::Gradient {
        from: Color::RED,
        to: Color::BLUE,
        horizontal: true,
    };
    let quad = fullscreen_quad(Color::WHITE, 0.0);
    p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);
    let left = p.framebuffer.pixel(0, 0);
    let right = p.framebuffer.pixel(7, 0);
    // x=0 center -> t = 0.5/8 = 0.0625; x=7 center -> t = 7.5/8 = 0.9375
    assert!(close(left.r, 0.9375, 0.01) && close(left.b, 0.0625, 0.01), "{:?}", left);
    assert!(close(right.r, 0.0625, 0.01) && close(right.b, 0.9375, 0.01), "{:?}", right);
}

// ---------------------------------------------------------------------------
// Points, lines, indexed draws
// ---------------------------------------------------------------------------

#[test]
fn point_and_line_primitives() {
    let mut p = pixel_pipeline(16, 16);
    p.shader = Shader::Flat(Color::YELLOW);
    p.draw_arrays(Primitive::Points, &[Vertex::xy(3.5, 4.5)]);
    assert_color(p.framebuffer.pixel(3, 4), Color::YELLOW, 0.002);
    assert_color(p.framebuffer.pixel(4, 4), Color::BLACK, 0.002);
    assert_color(p.framebuffer.pixel(3, 5), Color::BLACK, 0.002);
    assert_eq!(count_non_black(&p.framebuffer), 1);

    // Horizontal line crossing beyond both scissor edges gets clipped to the
    // scissor rect.
    p.clear(Color::BLACK);
    p.state.scissor = Some(Rect::new(4, 0, 8, 16));
    p.shader = Shader::Flat(Color::GREEN);
    p.draw_arrays(
        Primitive::Lines,
        &[Vertex::xy(-5.0, 8.25), Vertex::xy(20.0, 8.25)],
    );
    assert_eq!(count_non_black(&p.framebuffer), 8);
    for x in 0..16 {
        let c = p.framebuffer.pixel(x, 8);
        if (4..12).contains(&x) {
            assert_color(c, Color::GREEN, 0.002);
        } else {
            assert_color(c, Color::BLACK, 0.002);
        }
    }
    // Line strip draws connected segments.
    p.clear(Color::BLACK);
    p.state.scissor = None;
    p.draw_arrays(
        Primitive::LineStrip,
        &[Vertex::xy(2.5, 2.5), Vertex::xy(6.5, 2.5), Vertex::xy(6.5, 6.5)],
    );
    assert_color(p.framebuffer.pixel(4, 2), Color::GREEN, 0.002);
    assert_color(p.framebuffer.pixel(6, 4), Color::GREEN, 0.002);
    assert_color(p.framebuffer.pixel(3, 5), Color::BLACK, 0.002);
}

#[test]
fn indexed_draw_matches_array_draw() {
    let quad = [
        Vertex::xy(1.0, 1.0),
        Vertex::xy(7.0, 1.0),
        Vertex::xy(7.0, 7.0),
        Vertex::xy(1.0, 7.0),
    ];
    let mut array_p = pixel_pipeline(8, 8);
    array_p.shader = Shader::Flat(Color::CYAN);
    array_p.draw_arrays(
        Primitive::Triangles,
        &[quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]],
    );

    let mut indexed_p = pixel_pipeline(8, 8);
    indexed_p.shader = Shader::Flat(Color::CYAN);
    indexed_p.draw_elements(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);

    let mut u16_p = pixel_pipeline(8, 8);
    u16_p.shader = Shader::Flat(Color::CYAN);
    u16_p.draw_elements_u16(Primitive::Triangles, &quad, &[0, 1, 2, 0, 2, 3]);

    assert_eq!(array_p.framebuffer.pixels, indexed_p.framebuffer.pixels);
    assert_eq!(array_p.framebuffer.pixels, u16_p.framebuffer.pixels);
    assert_eq!(count_non_black(&array_p.framebuffer), 36);
    assert_color(array_p.framebuffer.pixel(7, 7), Color::BLACK, 0.002);
}

#[test]
fn vertex_buffer_draw_range_and_buffer_wrapper() {
    let mut vb = VertexBuffer::new();
    // Leading vertex is outside the requested range.
    vb.push(Vertex::xy(0.0, 0.0).with_color(Color::BLUE));
    vb.push(Vertex::xy(1.0, 1.0).with_color(Color::RED));
    vb.push(Vertex::xy(7.0, 1.0).with_color(Color::RED));
    vb.push(Vertex::xy(4.0, 7.0).with_color(Color::RED));
    assert_eq!(vb.len(), 4);

    let mut p = pixel_pipeline(8, 8);
    p.shader = Shader::VertexColor;
    p.draw_buffer(Primitive::Triangles, &vb, 1, 3);
    // pixel centers with 1.25 + 0.5*(y-1) < x < 6.75 - 0.5*(y-1)
    assert_eq!(count_non_black(&p.framebuffer), 18);
    assert_color(p.framebuffer.pixel(3, 3), Color::RED, 0.002);
    assert_color(p.framebuffer.pixel(0, 0), Color::BLACK, 0.002);

    // Out-of-range element indices are ignored wholesale (no partial draw).
    p.clear(Color::BLACK);
    p.draw_elements(Primitive::Triangles, vb.as_slice(), &[1, 2, 3, 99]);
    assert_eq!(count_non_black(&p.framebuffer), 0);
}

#[test]
fn primitive_gl_constants_roundtrip() {
    assert_eq!(Primitive::from_gl(GL_TRIANGLES), Some(Primitive::Triangles));
    assert_eq!(Primitive::from_gl(GL_LINES), Some(Primitive::Lines));
    assert_eq!(Primitive::from_gl(GL_POINTS), Some(Primitive::Points));
    assert_eq!(Primitive::from_gl(0x7777), None);
    for mode in [
        Primitive::Points,
        Primitive::Lines,
        Primitive::LineStrip,
        Primitive::Triangles,
        Primitive::TriangleStrip,
        Primitive::TriangleFan,
    ] {
        assert_eq!(Primitive::from_gl(mode.to_gl()), Some(mode));
    }
}

#[test]
fn demo_scene_renders_varied_pixels() {
    let fb = render_demo(64, 48, ColorFormat::Rgba8888);
    let mut colors = std::collections::HashSet::new();
    for y in 0..fb.height {
        for x in 0..fb.width {
            let [r, g, b] = fb.pixel(x, y).to_rgb_u8();
            colors.insert((r, g, b));
        }
    }
    assert!(colors.len() > 32, "demo produced only {} distinct colors", colors.len());
    // Background gradient is darker at the top and brighter at the bottom.
    let top = fb.pixel(2, 1);
    let bottom = fb.pixel(2, 46);
    assert!(bottom.b > top.b + 0.2, "top {:?} bottom {:?}", top, bottom);
    // Orange triangle over the gradient adds warm pixels in the lower center.
    let warm = fb.pixel(32, 40);
    assert!(warm.r > 0.5 && warm.r > warm.b, "warm pixel {:?}", warm);
}
