// SPDX-License-Identifier: GPL-3.0-or-later
//! ANGLE GLES 3.2 expansion coverage: shader stages/uniform blocks, VAO/EBO
//! persistence, instancing, FBO readback, texture formats/compression, glGet*,
//! error checking, context recovery, and HLE thunk mapping.
//!
//! Tests that need a live driver skip cleanly when ANGLE is unavailable.

use minidex_m8::angle_gles::{
    compressed_format_info, compressed_image_size, gles_thunk_version, gles_thunks_at_most,
    internal_format_layout, parse_gles_version, pixel_format_bytes, AngleGles, GlesArg,
    GlesVersion, ShaderStage, GL_COMPRESSED_R11_EAC, GL_COMPRESSED_RGBA8_ETC2_EAC,
    GL_COMPRESSED_RGBA_ASTC_10X10, GL_COMPRESSED_RGBA_ASTC_4X4, GL_COMPRESSED_RGBA_ASTC_5X5,
    GL_COMPRESSED_RGB8_ETC2, GL_DEPTH24_STENCIL8, GL_ELEMENT_ARRAY_BUFFER, GL_ETC1_RGB8_OES,
    GL_FRAMEBUFFER, GL_FRAMEBUFFER_COMPLETE, GL_INVALID_ENUM, GL_NO_ERROR, GL_R16F, GL_R8,
    GL_RED, GL_RG8, GL_RGBA, GL_RGBA16F, GL_RGBA8, GL_UNSIGNED_BYTE, GL_UNSIGNED_INT,
    GL_VERTEX_SHADER,
};

/// Serializes live-context tests: ANGLE shares one D3D11 device process-wide and
/// concurrent pbuffer contexts on separate threads trigger device-lost errors.
static ANGLE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct AngleSession {
    _guard: std::sync::MutexGuard<'static, ()>,
    angle: AngleGles,
}

impl std::ops::Deref for AngleSession {
    type Target = AngleGles;
    fn deref(&self) -> &AngleGles {
        &self.angle
    }
}
impl std::ops::DerefMut for AngleSession {
    fn deref_mut(&mut self) -> &mut AngleGles {
        &mut self.angle
    }
}

fn open(w: u32, h: u32) -> Option<AngleSession> {
    let guard = ANGLE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match AngleGles::new(w, h) {
        Ok(angle) => Some(AngleSession { _guard: guard, angle }),
        Err(e) => {
            eprintln!("skipping ANGLE test: {e}");
            None
        }
    }
}

fn pixel_at(rgba: &[u8], w: u32, h: u32, ndc_x: f32, ndc_y: f32) -> [u8; 4] {
    let x = (((ndc_x * 0.5 + 0.5) * w as f32) as u32).min(w - 1);
    let y = (((0.5 - ndc_y * 0.5) * h as f32) as u32).min(h - 1);
    let i = ((y * w + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn lit_pixels(rgba: &[u8]) -> usize {
    rgba.chunks_exact(4)
        .filter(|px| px[0] > 8 || px[1] > 8 || px[2] > 8)
        .count()
}

const ES3_VS: &str = r#"#version 300 es
layout(location = 0) in vec2 aPos;
layout(location = 1) in vec3 aCol;
out vec3 vCol;
void main() { vCol = aCol; gl_Position = vec4(aPos, 0.0, 1.0); }
"#;

const ES3_FS: &str = r#"#version 300 es
precision mediump float;
in vec3 vCol;
out vec4 oColor;
void main() { oColor = vec4(vCol, 1.0); }
"#;

// ---------------------------------------------------------------------------
// Pure tables / version mapping (no driver required)
// ---------------------------------------------------------------------------

#[test]
fn gles_version_parsing_and_feature_levels() {
    assert_eq!(parse_gles_version("OpenGL ES 3.2 (ANGLE 2.1.0)"), Some((3, 2)));
    assert_eq!(parse_gles_version("OpenGL ES 2.0"), Some((2, 0)));
    assert_eq!(parse_gles_version("garbage"), None);
    assert_eq!(GlesVersion::from_pair(2, 0), GlesVersion::Es20);
    assert_eq!(GlesVersion::from_pair(3, 0), GlesVersion::Es30);
    assert_eq!(GlesVersion::from_pair(3, 1), GlesVersion::Es31);
    assert_eq!(GlesVersion::from_pair(3, 2), GlesVersion::Es32);
    assert_eq!(GlesVersion::from_pair(4, 0), GlesVersion::Es32);
    assert!(GlesVersion::Es32 > GlesVersion::Es31);
    assert_eq!(GlesVersion::Es30.number(), (3, 0));
    assert!(GlesVersion::Es30.glsl_preamble().contains("300 es"));
    assert_eq!(GlesVersion::Es20.glsl_preamble(), "");
}

#[test]
fn gles_thunk_table_is_versioned_and_monotonic() {
    assert_eq!(gles_thunk_version("glClear"), Some(GlesVersion::Es20));
    assert_eq!(gles_thunk_version("glGenVertexArrays"), Some(GlesVersion::Es30));
    assert_eq!(gles_thunk_version("glDispatchCompute"), Some(GlesVersion::Es31));
    assert_eq!(gles_thunk_version("glBlendBarrier"), Some(GlesVersion::Es32));
    assert_eq!(gles_thunk_version("glNotARealEntryPoint"), None);

    let es20 = gles_thunks_at_most(GlesVersion::Es20);
    let es30 = gles_thunks_at_most(GlesVersion::Es30);
    let es31 = gles_thunks_at_most(GlesVersion::Es31);
    let es32 = gles_thunks_at_most(GlesVersion::Es32);
    assert!(es20.len() > 100, "ES 2.0 core table too small: {}", es20.len());
    assert!(es30.len() > es20.len());
    assert!(es31.len() > es30.len());
    assert!(es32.len() > es31.len());
    assert!(es20.iter().all(|n| es30.contains(n)));
    assert!(es30.iter().all(|n| es31.contains(n)));
    assert!(es31.iter().all(|n| es32.contains(n)));

    // Every GLES entry point currently dispatched by hle_thunks.rs must be in the table.
    let hle_covered = [
        "glGetError", "glGetString", "glGetIntegerv", "glGetShaderiv", "glGetProgramiv",
        "glViewport", "glClearColor", "glClear", "glEnable", "glDisable", "glBlendFunc",
        "glBlendFuncSeparate", "glColorMask", "glGenVertexArrays", "glBindVertexArray",
        "glDeleteVertexArrays", "glCreateShader", "glShaderSource", "glCompileShader",
        "glCreateProgram", "glAttachShader", "glLinkProgram", "glUseProgram",
        "glGetAttribLocation", "glGetUniformLocation", "glUniform1f", "glUniform4f",
        "glUniform1i", "glUniform2f", "glUniform3f", "glUniformMatrix4fv", "glDepthFunc",
        "glDepthMask", "glClearDepthf", "glCullFace", "glFrontFace", "glScissor",
        "glGenFramebuffers", "glBindFramebuffer", "glFramebufferTexture2D",
        "glCheckFramebufferStatus", "glDeleteFramebuffers", "glGenRenderbuffers",
        "glBindRenderbuffer", "glRenderbufferStorage", "glFramebufferRenderbuffer",
        "glActiveTexture", "glGenerateMipmap", "glDeleteBuffers", "glDeleteTextures",
        "glDeleteShader", "glDeleteProgram", "glGenBuffers", "glBindBuffer", "glBufferData",
        "glBufferSubData", "glEnableVertexAttribArray", "glVertexAttribPointer",
        "glGenTextures", "glBindTexture", "glTexParameteri", "glTexImage2D", "glDrawArrays",
        "glDrawElements", "glDrawArraysInstanced", "glDrawElementsInstanced",
        "glVertexAttribDivisor", "glBindBufferBase", "glBindBufferRange", "glDispatchCompute",
        "glMemoryBarrier", "glGetUniformBlockIndex", "glUniformBlockBinding", "glDrawBuffers",
        "glTexStorage2D", "glCompressedTexImage2D", "glFlush", "glFinish",
    ];
    for name in hle_covered {
        assert!(gles_thunk_version(name).is_some(), "{name} missing from GLES_THUNKS");
    }
    // 3.1/3.2 symbols must not leak into the 3.0 set.
    assert!(!es30.contains(&"glDispatchCompute"));
    assert!(!es31.contains(&"glDebugMessageCallback"));
    assert!(es32.contains(&"glDebugMessageCallback"));
}

#[test]
fn compressed_and_pixel_format_tables() {
    let etc2 = compressed_format_info(GL_COMPRESSED_RGB8_ETC2).unwrap();
    assert_eq!((etc2.block_w, etc2.block_h, etc2.bytes_per_block), (4, 4, 8));
    assert!(!etc2.srgb && !etc2.alpha);
    let eac = compressed_format_info(GL_COMPRESSED_RGBA8_ETC2_EAC).unwrap();
    assert_eq!(eac.bytes_per_block, 16);
    assert!(eac.alpha);
    let r11 = compressed_format_info(GL_COMPRESSED_R11_EAC).unwrap();
    assert_eq!(r11.bytes_per_block, 8);
    let etc1 = compressed_format_info(GL_ETC1_RGB8_OES).unwrap();
    assert_eq!(etc1.block_w, 4);
    let astc = compressed_format_info(GL_COMPRESSED_RGBA_ASTC_5X5).unwrap();
    assert_eq!((astc.block_w, astc.block_h, astc.bytes_per_block), (5, 5, 16));
    let astc10 = compressed_format_info(GL_COMPRESSED_RGBA_ASTC_10X10).unwrap();
    assert_eq!((astc10.block_w, astc10.block_h), (10, 10));
    assert!(compressed_format_info(0x1234).is_none());

    assert_eq!(compressed_image_size(GL_COMPRESSED_RGB8_ETC2, 4, 4), Some(8));
    assert_eq!(compressed_image_size(GL_COMPRESSED_RGB8_ETC2, 8, 8), Some(32));
    // Partial blocks round up: 5x5 ETC2 = 2x2 blocks of 8 bytes.
    assert_eq!(compressed_image_size(GL_COMPRESSED_RGB8_ETC2, 5, 5), Some(32));
    // Padding to block multiples: 10x10 ASTC 4x4 -> 3x3 blocks of 16 bytes.
    assert_eq!(compressed_image_size(GL_COMPRESSED_RGBA_ASTC_4X4, 10, 10), Some(144));
    assert_eq!(compressed_image_size(GL_COMPRESSED_RGBA_ASTC_5X5, 10, 10), Some(64));
    assert_eq!(compressed_image_size(GL_RGBA8, 4, 4), None);

    assert_eq!(internal_format_layout(GL_R8), Some((GL_RED, GL_UNSIGNED_BYTE, 1)));
    assert_eq!(internal_format_layout(GL_RG8), Some((0x8227, GL_UNSIGNED_BYTE, 2)));
    assert_eq!(internal_format_layout(GL_RGBA8), Some((GL_RGBA, GL_UNSIGNED_BYTE, 4)));
    assert_eq!(internal_format_layout(GL_RGBA16F).unwrap().2, 8);
    assert_eq!(internal_format_layout(GL_R16F).unwrap().2, 2);
    assert_eq!(internal_format_layout(GL_DEPTH24_STENCIL8).unwrap().2, 4);
    assert!(internal_format_layout(0x1).is_none());

    assert_eq!(pixel_format_bytes(GL_RGBA, GL_UNSIGNED_BYTE), Some(4));
    assert_eq!(pixel_format_bytes(GL_RED, GL_UNSIGNED_BYTE), Some(1));
    assert_eq!(pixel_format_bytes(GL_RGBA, 0x1406), Some(16)); // FLOAT
    assert_eq!(pixel_format_bytes(GL_RGBA, 0x8363), Some(2)); // 5_6_5
    assert_eq!(pixel_format_bytes(GL_RGBA, 0x1405), Some(16)); // UNSIGNED_INT
    assert_eq!(pixel_format_bytes(0x9999, GL_UNSIGNED_BYTE), None);
    let _ = GL_UNSIGNED_INT;
}

// ---------------------------------------------------------------------------
// Shader stages, program cache, uniform blocks
// ---------------------------------------------------------------------------

#[test]
fn shader_stages_program_cache_and_uniform_blocks() {
    let Some(mut a) = open(320, 240) else { return };
    assert!(a.gles_version().0 >= 2);
    assert_eq!(ShaderStage::Vertex.gl_enum(), GL_VERTEX_SHADER);
    assert_eq!(ShaderStage::from_gl_enum(0x8B30), Some(ShaderStage::Fragment));
    assert_eq!(ShaderStage::from_gl_enum(0x1234), None);
    assert_eq!(ShaderStage::Compute.gles_version(), GlesVersion::Es31);
    assert!(a.supports_gles(2, 0));

    let vs = r#"#version 300 es
layout(std140) uniform Scene { vec4 color; } scene;
uniform mat3 xform;
uniform vec4 tint;
uniform int mode;
out vec3 vCol;
void main() {
  const vec2 pts[3] = vec2[3](vec2(0.0, 0.7), vec2(-0.8, -0.7), vec2(0.8, -0.7));
  vec3 p = xform * vec3(pts[gl_VertexID], 1.0);
  vCol = scene.color.rgb * tint.rgb;
  if (mode == 1) vCol.g *= 0.5;
  gl_Position = vec4(p.xy, 0.0, 1.0);
}
"#;
    let fs = r#"#version 300 es
precision mediump float;
in vec3 vCol;
out vec4 oColor;
void main() { oColor = vec4(vCol, 1.0); }
"#;
    let prog = a
        .build_program(&[(ShaderStage::Vertex, vs), (ShaderStage::Fragment, fs)])
        .expect("build_program");
    assert_ne!(prog, 0);
    assert!(a.check_gl_error("build_program").is_ok());

    // Program cache returns the same compiled handle for the same key.
    let cached = a
        .get_or_build_program("scene-v1", &[(ShaderStage::Vertex, vs), (ShaderStage::Fragment, fs)])
        .unwrap();
    let cached_again = a
        .get_or_build_program("scene-v1", &[(ShaderStage::Vertex, vs), (ShaderStage::Fragment, fs)])
        .unwrap();
    assert_eq!(cached, cached_again);
    assert_eq!(a.cached_program("scene-v1"), Some(cached));

    // Uniform block discovery and sizing.
    let block = a.gl_get_uniform_block_index(prog, "Scene");
    assert_ne!(block, u32::MAX, "Scene uniform block not found");
    assert_eq!(a.uniform_block_size(prog, "Scene"), Some(16));
    assert_eq!(a.uniform_block_size(prog, "Missing"), None);
    assert!(a.bind_uniform_block(prog, "Scene", 0).is_ok());
    assert!(a.bind_uniform_block(prog, "Missing", 0).is_err());

    // Upload a std140 UBO with a solid color.
    let color: [f32; 4] = [0.25, 0.75, 0.5, 1.0];
    let cbytes: Vec<u8> = color.iter().flat_map(|v| v.to_le_bytes()).collect();
    let ubo = a.bind_uniform_buffer_data(0, &cbytes).unwrap();
    assert_eq!(a.gl_get_integer_i_v(0x8A28, 0) as u32, ubo); // GL_UNIFORM_BUFFER_BINDING
    assert!(a.check_gl_error("ubo setup").is_ok());

    a.gl_use_program(prog);
    let identity: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let rot = a.gl_get_uniform_location(prog, "xform");
    a.gl_uniform_matrix_3fv(rot, 1, false, &identity);
    let tint = a.gl_get_uniform_location(prog, "tint");
    a.gl_uniform_4fv(tint, &[1.0, 1.0, 1.0, 1.0]);
    let mode = a.gl_get_uniform_location(prog, "mode");
    a.gl_uniform_1iv(mode, &[0]);

    a.gl_clear_color(0.0, 0.0, 0.0, 1.0);
    a.gl_clear(0x4000);
    a.gl_viewport(0, 0, 320, 240);
    a.gl_draw_arrays(0x0004, 0, 3);
    assert!(a.check_gl_error("draw").is_ok());
    assert_eq!(a.gl_get_error(), GL_NO_ERROR);

    let rgba = a.readback_rgba_checked().unwrap();
    let c = pixel_at(&rgba, 320, 240, 0.0, -0.2);
    assert!((c[0] as i32 - 64).abs() < 20, "red {} ~64", c[0]);
    assert!((c[1] as i32 - 191).abs() < 20, "green {} ~191", c[1]);
    assert!((c[2] as i32 - 128).abs() < 20, "blue {} ~128", c[2]);

    // mode=1 halves green: array-of-int uniform path.
    a.gl_uniform_1iv(mode, &[1]);
    a.gl_clear(0x4000);
    a.gl_draw_arrays(0x0004, 0, 3);
    let rgba2 = a.readback_rgba_checked().unwrap();
    let c2 = pixel_at(&rgba2, 320, 240, 0.0, -0.2);
    assert!(c2[1] < c[1], "mode=1 should halve green: {} vs {}", c2[1], c[1]);

    // Compile failures report the GLSL log and do not poison the context.
    let bad = a.compile_shader_stage(ShaderStage::Vertex, "void main() { this is not glsl }");
    assert!(bad.is_err());

    // A syntactically invalid fragment shader is rejected without poisoning the context.
    let bad_fs = a.compile_shader_stage(
        ShaderStage::Fragment,
        "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = nope; }\n",
    );
    assert!(bad_fs.is_err(), "invalid ES 3.00 fragment shader unexpectedly compiled");
    a.clear_gl_errors();

    // Compute stage: ES 3.1+ only.
    let compute_src = "#version 310 es\nlayout(local_size_x = 1) in;\nvoid main() {}\n";
    if a.supports_gles(3, 1) {
        let cs = a
            .build_program(&[(ShaderStage::Compute, compute_src)])
            .expect("compute program on GLES 3.1+");
        assert_ne!(cs, 0);
        a.gl_use_program(cs);
        a.gl_dispatch_compute(1, 1, 1);
        a.gl_memory_barrier(0x0000_2000);
        assert!(a.check_gl_error("dispatch").is_ok());
        assert!(a.gl_has_compute());
    } else {
        assert!(a
            .build_program(&[(ShaderStage::Compute, compute_src)])
            .is_err());
        a.clear_gl_errors();
    }
}

// ---------------------------------------------------------------------------
// VAO / EBO persistence and instanced draws
// ---------------------------------------------------------------------------

#[test]
fn vao_ebo_persistence_and_instanced_draws() {
    let Some(mut a) = open(320, 240) else { return };
    if !a.supports_gles(3, 0) {
        eprintln!("skipping VAO/instancing test: needs GLES 3.0");
        return;
    }
    let vs = r#"#version 300 es
layout(location = 0) in vec2 aPos;
layout(location = 1) in vec3 aCol;
layout(location = 2) in vec2 aOffset;
out vec3 vCol;
void main() { vCol = aCol; gl_Position = vec4(aPos + aOffset, 0.0, 1.0); }
"#;
    let prog = a
        .build_program_bound(
            &[(ShaderStage::Vertex, vs), (ShaderStage::Fragment, ES3_FS)],
            &[("aPos", 0), ("aCol", 1), ("aOffset", 2)],
        )
        .unwrap();
    a.gl_use_program(prog);
    assert_eq!(a.gl_get_attrib_location(prog, "aPos"), 0);
    assert_eq!(a.gl_get_attrib_location(prog, "aCol"), 1);
    assert_eq!(a.gl_get_attrib_location(prog, "aOffset"), 2);

    // Interleaved quad: pos.xy + col.rgb, stride 20.
    let quad: [f32; 20] = [
        -0.2, -0.2, 0.2, 0.9, 0.4,
        -0.2, 0.2, 0.2, 0.9, 0.4,
        0.2, -0.2, 0.2, 0.9, 0.4,
        0.2, 0.2, 0.2, 0.9, 0.4,
    ];
    let quad_bytes: Vec<u8> = quad.iter().flat_map(|v| v.to_le_bytes()).collect();
    let indices: [u16; 6] = [0, 1, 2, 2, 1, 3];
    let idx_bytes: Vec<u8> = indices.iter().flat_map(|v| v.to_le_bytes()).collect();

    let vao_inst = a.gl_gen_vertex_arrays(1)[0];
    let vao_plain = a.gl_gen_vertex_arrays(1)[0];
    assert_ne!(vao_inst, 0);
    assert_ne!(vao_plain, 0);

    // --- VAO 1: interleaved attribs + EBO + per-instance offset buffer ---
    a.gl_bind_vertex_array(vao_inst);
    let vbo = a.gl_gen_buffers(1)[0];
    a.gl_bind_buffer(0x8892, vbo);
    a.gl_buffer_data(0x8892, &quad_bytes, 0x88E4);
    assert_eq!(a.gl_get_buffer_parameteriv(0x8892, 0x8764), quad_bytes.len() as i32);
    let ebo = a.gl_gen_buffers(1)[0];
    a.gl_bind_buffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
    a.gl_buffer_data(GL_ELEMENT_ARRAY_BUFFER, &idx_bytes, 0x88E4);
    assert_eq!(a.gl_get_buffer_parameteriv(GL_ELEMENT_ARRAY_BUFFER, 0x8764), idx_bytes.len() as i32);
    a.gl_enable_vertex_attrib_array(0);
    a.gl_vertex_attrib_pointer(0, 2, 0x1406, false, 20, 0);
    a.gl_enable_vertex_attrib_array(1);
    a.gl_vertex_attrib_pointer(1, 3, 0x1406, false, 20, 8);
    let inst_buf = a.gl_gen_buffers(1)[0];
    a.gl_bind_buffer(0x8892, inst_buf);
    let offsets: [f32; 4] = [-0.4, 0.0, 0.4, 0.0];
    let off_bytes: Vec<u8> = offsets.iter().flat_map(|v| v.to_le_bytes()).collect();
    a.gl_buffer_data(0x8892, &off_bytes, 0x88E4);
    a.gl_enable_vertex_attrib_array(2);
    a.gl_vertex_attrib_pointer(2, 2, 0x1406, false, 0, 0);
    a.gl_vertex_attrib_divisor(2, 1);
    // Unbind ARRAY_BUFFER; attribute state stays captured in the VAO.
    a.gl_bind_buffer(0x8892, 0);
    assert!(a.check_gl_error("vao_inst setup").is_ok());

    // --- VAO 2: non-indexed plain triangle, no EBO, no instancing ---
    a.gl_bind_vertex_array(vao_plain);
    let tri: [f32; 15] = [
        0.0, 0.6, 0.9, 0.2, 0.8,
        -0.5, -0.5, 0.9, 0.2, 0.8,
        0.5, -0.5, 0.9, 0.2, 0.8,
    ];
    let tri_bytes: Vec<u8> = tri.iter().flat_map(|v| v.to_le_bytes()).collect();
    let tri_vbo = a.gl_gen_buffers(1)[0];
    a.gl_bind_buffer(0x8892, tri_vbo);
    a.gl_buffer_data(0x8892, &tri_bytes, 0x88E4);
    a.gl_enable_vertex_attrib_array(0);
    a.gl_vertex_attrib_pointer(0, 2, 0x1406, false, 20, 0);
    a.gl_enable_vertex_attrib_array(1);
    a.gl_vertex_attrib_pointer(1, 3, 0x1406, false, 20, 8);
    a.gl_disable_vertex_attrib_array(2);
    a.gl_bind_buffer(0x8892, 0);
    assert!(a.check_gl_error("vao_plain setup").is_ok());

    // EBO binding is per-VAO state (GL_ELEMENT_ARRAY_BUFFER_BINDING = 0x8895).
    a.gl_bind_vertex_array(vao_inst);
    assert_eq!(a.gl_get_integerv(0x8895) as u32, ebo);
    a.gl_bind_vertex_array(vao_plain);
    assert_eq!(a.gl_get_integerv(0x8895) as u32, 0);
    a.gl_bind_vertex_array(0);

    a.gl_clear_color(0.0, 0.0, 0.0, 1.0);
    a.gl_clear(0x4000);
    a.gl_viewport(0, 0, 320, 240);

    // Instanced draw straight from the persisted VAO (no re-binding of EBO/VBO).
    a.gl_bind_vertex_array(vao_inst);
    a.gl_draw_elements_instanced(0x0004, 6, 0x1403, 0, 2);
    assert!(a.check_gl_error("instanced draw").is_ok());
    let inst_rgba = a.readback_rgba_checked().unwrap();
    let left = pixel_at(&inst_rgba, 320, 240, -0.4, 0.0);
    let right = pixel_at(&inst_rgba, 320, 240, 0.4, 0.0);
    let center = pixel_at(&inst_rgba, 320, 240, 0.0, 0.0);
    assert!(left[1] > 150, "left instance not drawn: {left:?}");
    assert!(right[1] > 150, "right instance not drawn: {right:?}");
    assert!(center[1] < 30, "center should stay clear: {center:?}");

    // Plain VAO draw without EBO after switching VAOs.
    a.gl_bind_vertex_array(vao_plain);
    a.gl_clear(0x4000);
    a.gl_draw_arrays(0x0004, 0, 3);
    assert!(a.check_gl_error("plain draw").is_ok());
    let plain_rgba = a.readback_rgba_checked().unwrap();
    let c = pixel_at(&plain_rgba, 320, 240, 0.0, -0.2);
    assert!(c[0] > 180 && c[2] > 160, "plain VAO triangle missing: {c:?}");
    a.gl_bind_vertex_array(0);

    // Element buffer survives re-binding the VAO; contents remain the same.
    a.gl_bind_vertex_array(vao_inst);
    a.gl_clear(0x4000);
    a.gl_draw_elements(0x0004, 6, 0x1403, 0);
    assert!(a.check_gl_error("draw_elements after VAO re-bind").is_ok());
    let again = a.readback_rgba_checked().unwrap();
    assert!(lit_pixels(&again) > 320 * 240 / 40, "re-bound VAO drew nothing");

    a.gl_bind_vertex_array(0);
    a.gl_delete_vertex_arrays(&[vao_inst, vao_plain]);
    a.gl_delete_buffers(&[vbo, ebo, inst_buf, tri_vbo]);
    assert!(a.check_gl_error("cleanup").is_ok());
}

// ---------------------------------------------------------------------------
// FBO and readback robustness
// ---------------------------------------------------------------------------

#[test]
fn fbo_attachments_and_checked_readback() {
    let Some(mut a) = open(128, 96) else { return };
    if !a.supports_gles(3, 0) {
        eprintln!("skipping FBO test: needs GLES 3.0");
        return;
    }
    let (fbo, tex) = a.create_color_fbo(64, 48, GL_RGBA8).unwrap();
    assert!(a.fbo_complete(GL_FRAMEBUFFER));
    let _rbo = a.attach_depth_renderbuffer(64, 48, GL_DEPTH24_STENCIL8).unwrap();
    assert_eq!(a.gl_check_framebuffer_status(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);

    a.gl_viewport(0, 0, 64, 48);
    a.gl_clear_color(0.8, 0.4, 0.2, 1.0);
    a.gl_clear(0x4000);
    assert!(a.check_gl_error("fbo clear").is_ok());

    let rgba = a.readback_fbo_rgba(64, 48).unwrap();
    assert_eq!(rgba.len(), 64 * 48 * 4);
    let c = pixel_at(&rgba, 64, 48, 0.0, 0.0);
    assert!((c[0] as i32 - 204).abs() < 12, "fbo red {}", c[0]);
    assert!((c[1] as i32 - 102).abs() < 12, "fbo green {}", c[1]);
    assert!((c[2] as i32 - 51).abs() < 12, "fbo blue {}", c[2]);

    // Robust readback: undersized buffers and unsupported formats fail before GL.
    let mut small = vec![0u8; 16];
    assert!(a
        .gl_read_pixels_into(0, 0, 64, 48, GL_RGBA, GL_UNSIGNED_BYTE, &mut small)
        .is_err());
    let mut ok_buf = vec![0u8; 64 * 48 * 4];
    assert!(a
        .gl_read_pixels_into(0, 0, 64, 48, GL_RGBA, 0x9999, &mut ok_buf)
        .is_err());
    assert!(a
        .gl_read_pixels_into(0, 0, 64, 48, GL_RGBA, GL_UNSIGNED_BYTE, &mut ok_buf)
        .is_ok());

    // Sub-region read from the offscreen FBO.
    let region = a.readback_rgba_region(8, 8, 16, 16, false).unwrap();
    assert_eq!(region.len(), 16 * 16 * 4);
    assert!(region[0] > 180);

    // Switching back to the default framebuffer restores window readback.
    a.gl_bind_framebuffer(GL_FRAMEBUFFER, 0);
    a.gl_viewport(0, 0, 128, 96);
    a.gl_clear_color(0.1, 0.2, 0.9, 1.0);
    a.gl_clear(0x4000);
    let def = a.readback_rgba_checked().unwrap();
    let dc = pixel_at(&def, 128, 96, 0.0, 0.0);
    assert!(dc[2] > 200, "default framebuffer readback wrong: {dc:?}");

    // Half-float colour attachments on ES 3.0 (RGBA16F is colour-renderable).
    match a.create_color_fbo(32, 32, GL_RGBA16F) {
        Ok((hf_fbo, hf_tex)) => {
            a.gl_viewport(0, 0, 32, 32);
            a.gl_clear_color(0.5, 0.25, 0.75, 1.0);
            a.gl_clear(0x4000);
            // Float colour attachments read back as RGBA/FLOAT, not RGBA/UNSIGNED_BYTE.
            let mut floats = vec![0u8; 32 * 32 * 16];
            a.gl_read_pixels_into(0, 0, 32, 32, GL_RGBA, 0x1406, &mut floats)
                .expect("RGBA16F float readback");
            let f32s: Vec<f32> = floats
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            let mid = (16 * 32 + 16) * 4;
            assert!((f32s[mid] - 0.5).abs() < 0.05, "RGBA16F red {}", f32s[mid]);
            assert!((f32s[mid + 1] - 0.25).abs() < 0.05, "RGBA16F green {}", f32s[mid + 1]);
            assert!((f32s[mid + 2] - 0.75).abs() < 0.05, "RGBA16F blue {}", f32s[mid + 2]);
            // Unsigned-byte readback from a float FBO is rejected by the driver.
            assert!(a.readback_fbo_rgba(32, 32).is_err());
            a.clear_gl_errors();
            a.gl_bind_framebuffer(GL_FRAMEBUFFER, 0);
            a.gl_delete_framebuffers(&[hf_fbo]);
            a.gl_delete_textures(&[hf_tex]);
        }
        Err(e) => {
            eprintln!("RGBA16F FBO unsupported by driver: {e}");
            a.clear_gl_errors();
        }
    }

    a.gl_bind_framebuffer(GL_FRAMEBUFFER, 0);
    a.gl_delete_framebuffers(&[fbo]);
    a.gl_delete_textures(&[tex]);
    assert!(a.check_gl_error("fbo cleanup").is_ok());
}

// ---------------------------------------------------------------------------
// Texture formats and compressed uploads
// ---------------------------------------------------------------------------

#[test]
fn texture_formats_subimage_and_compressed_paths() {
    let Some(mut a) = open(160, 120) else { return };
    if !a.supports_gles(3, 0) {
        eprintln!("skipping texture format test: needs GLES 3.0");
        return;
    }
    // Uncompressed single-channel and half-float uploads.
    let r8 = a.upload_texture_2d(4, 4, GL_R8, &[128u8; 16]).unwrap();
    assert_ne!(r8, 0);
    let rg8 = a.upload_texture_2d(4, 4, GL_RG8, &[255u8; 32]).unwrap();
    assert_ne!(rg8, 0);
    let half: Vec<u8> = vec![0u8; 4 * 4 * 8];
    let hf = a.upload_texture_2d(4, 4, GL_RGBA16F, &half).unwrap();
    assert_ne!(hf, 0);
    // Short payload is rejected before touching GL.
    assert!(a.upload_texture_2d(4, 4, GL_RGBA8, &[0u8; 8]).is_err());

    // Sub-image upload and texture parameters.
    a.gl_bind_texture(0x0DE1, r8);
    a.gl_tex_sub_image_2d(0x0DE1, 0, 2, 2, 2, 2, GL_RED, GL_UNSIGNED_BYTE, &[200u8; 4]);
    a.gl_tex_parameterf(0x0DE1, 0x2801, 0x2600 as f32); // MIN_FILTER = NEAREST
    assert_eq!(a.gl_get_tex_parameteriv(0x0DE1, 0x2801), 0x2600);
    a.gl_tex_parameterfv(0x0DE1, 0x2801, &[0x2601 as f32]); // LINEAR via float path
    assert!(a.check_gl_error("texture params").is_ok());

    // Sampling an RGBA8 texture through an ES 3.0 shader.
    let base: [u8; 16] = [
        255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
    ];
    let tex = a.upload_texture_2d(2, 2, GL_RGBA8, &base).unwrap();
    let vs = r#"#version 300 es
out vec2 vUV;
void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  vUV = p;
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;
    let fs = r#"#version 300 es
precision mediump float;
uniform sampler2D tex;
in vec2 vUV;
out vec4 oColor;
void main() { oColor = texture(tex, vUV); }
"#;
    let prog = a
        .build_program(&[(ShaderStage::Vertex, vs), (ShaderStage::Fragment, fs)])
        .unwrap();
    a.gl_use_program(prog);
    a.gl_active_texture(0x84C0);
    a.gl_bind_texture(0x0DE1, tex);
    let tex_loc = a.gl_get_uniform_location(prog, "tex");
    a.gl_uniform_1i(tex_loc, 0);
    a.gl_clear_color(0.0, 0.0, 0.0, 1.0);
    a.gl_clear(0x4000);
    a.gl_viewport(0, 0, 160, 120);
    a.gl_draw_arrays(0x0004, 0, 3);
    assert!(a.check_gl_error("textured draw").is_ok());
    let rgba = a.readback_rgba_checked().unwrap();
    let c = pixel_at(&rgba, 160, 120, 0.0, 0.0);
    assert!(c[0] > 200 && c[1] < 40 && c[2] < 40, "texture sample wrong: {c:?}");

    // Compressed formats: only upload ones the driver advertises.
    let advertised = a.supported_compressed_formats();
    let mut tried = 0;
    for fmt in [GL_COMPRESSED_RGB8_ETC2, GL_COMPRESSED_RGBA8_ETC2_EAC, GL_COMPRESSED_R11_EAC, GL_ETC1_RGB8_OES] {
        if !advertised.contains(&fmt) {
            continue;
        }
        let size = compressed_image_size(fmt, 8, 8).unwrap();
        let data = vec![0u8; size];
        match a.upload_compressed_texture_2d(8, 8, fmt, &data) {
            Ok(tex) => {
                assert_ne!(tex, 0);
                tried += 1;
                a.gl_compressed_tex_sub_image_2d(0x0DE1, 0, 0, 0, 4, 4, fmt, &data[..size.min(16)]);
            }
            Err(e) => eprintln!("compressed upload {fmt:#x} failed: {e}"),
        }
        a.clear_gl_errors();
    }
    eprintln!("compressed uploads exercised: {tried} (advertised {})", advertised.len());
    // Truncated compressed payloads are rejected before GL.
    assert!(a
        .upload_compressed_texture_2d(8, 8, GL_COMPRESSED_RGB8_ETC2, &[0u8; 4])
        .is_err());
    // Unknown compressed format is rejected.
    assert!(a.upload_compressed_texture_2d(4, 4, 0x1234, &[0u8; 16]).is_err());

    a.clear_gl_errors();
    a.gl_delete_textures(&[r8, rg8, hf, tex]);
}

// ---------------------------------------------------------------------------
// glGet*, error checking
// ---------------------------------------------------------------------------

#[test]
fn gl_get_queries_and_error_checking() {
    let Some(mut a) = open(64, 64) else { return };
    assert_eq!(a.gl_get_error(), GL_NO_ERROR);
    assert!(a.check_gl_error("clean").is_ok());
    assert!(a.drain_gl_errors().is_empty());

    let max_tex = a.gl_get_integerv(0x0D33);
    assert!(max_tex >= 2048, "GL_MAX_TEXTURE_SIZE too small: {max_tex}");
    assert!(a.supports_gles(3, 0));
    let major = a.gl_get_integerv(0x821B);
    let minor = a.gl_get_integerv(0x821C);
    assert_eq!((major, minor), a.gles_version());
    assert!(a.gl_get_floatv(0x846D) > 0.0 || a.gl_get_floatv(0x846D) >= 0.0);
    let _ = a.gl_get_booleanv(0x0BE2); // GL_BLEND
    let exts = a.extensions();
    assert!(!exts.is_empty(), "no extensions reported");
    let shading = a.gl_get_string_value(0x8B8C);
    assert!(shading.contains("GLSL ES"), "unexpected shading language: {shading:?}");
    assert_eq!(a.gl_get_string_i(0x1F03, 0), exts[0]);

    // Error paths: bogus enum produces GL_INVALID_ENUM and is drained by check_gl_error.
    a.gl_enable(0xFFFF);
    let err = a.check_gl_error("bogus enable").unwrap_err().to_string();
    assert!(err.contains("GL_INVALID_ENUM"), "unexpected error text: {err}");
    assert!(a.check_gl_error("after drain").is_ok());

    // Single-error peek via glGetError.
    a.gl_enable(0xFFFE);
    assert_eq!(a.gl_get_error(), GL_INVALID_ENUM);
    assert_eq!(a.gl_get_error(), GL_NO_ERROR);

    // A negative vertex count is GL_INVALID_VALUE.
    a.gl_draw_arrays(0x0004, 0, -1);
    let errs = a.drain_gl_errors();
    assert!(errs.contains(&0x0501), "expected GL_INVALID_VALUE, got {errs:?}");
    assert_eq!(AngleGles::error_name(0x0501), "GL_INVALID_VALUE");
    assert_eq!(AngleGles::error_name(0x0502), "GL_INVALID_OPERATION");
}

// ---------------------------------------------------------------------------
// Context loss / recovery
// ---------------------------------------------------------------------------

#[test]
fn context_loss_and_recovery_rerenders() {
    let Some(mut a) = open(96, 64) else { return };
    if !a.supports_gles(3, 0) {
        eprintln!("skipping context recovery test: needs GLES 3.0");
        return;
    }
    let prog = a
        .build_program(&[(ShaderStage::Vertex, ES3_VS), (ShaderStage::Fragment, ES3_FS)])
        .unwrap();
    a.gl_use_program(prog);
    let vbo = a.gl_gen_buffers(1)[0];
    a.gl_bind_buffer(0x8892, vbo);
    let verts: [f32; 15] = [
        0.0, 0.7, 0.9, 0.3, 0.2,
        -0.7, -0.6, 0.2, 0.9, 0.3,
        0.7, -0.6, 0.9, 0.3, 0.9,
    ];
    let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
    a.gl_buffer_data(0x8892, &vbytes, 0x88E4);
    a.gl_enable_vertex_attrib_array(0);
    a.gl_vertex_attrib_pointer(0, 2, 0x1406, false, 20, 0);
    a.gl_enable_vertex_attrib_array(1);
    a.gl_vertex_attrib_pointer(1, 3, 0x1406, false, 20, 8);
    a.gl_clear_color(0.0, 0.0, 0.0, 1.0);
    a.gl_clear(0x4000);
    a.gl_viewport(0, 0, 96, 64);
    a.gl_draw_arrays(0x0004, 0, 3);
    let before = a.readback_rgba_checked().unwrap();
    assert!(lit_pixels(&before) > 50);
    let version_before = a.gles_version();
    assert!(!a.is_context_lost());
    assert!(!a.recover_if_lost().unwrap());
    assert_eq!(a.recoveries, 0);

    // Simulate a driver reset (EGL_CONTEXT_LOST): health check fails, then recover.
    a.simulate_context_loss();
    assert!(a.is_context_lost());
    assert_eq!(a.context_lost_events, 1);
    assert!(!a.check_context_health());
    a.simulate_context_loss(); // idempotent while already lost
    assert_eq!(a.context_lost_events, 1);
    assert!(a.recover_if_lost().unwrap());
    assert!(!a.is_context_lost());
    assert_eq!(a.recoveries, 1);
    assert_eq!(a.gles_version(), version_before);
    assert!(a.cached_program("scene-v1").is_none());
    assert!(a.check_context_health());
    assert!(a.check_gl_error("post-recovery").is_ok());

    // Mesh and programs were invalidated; rebuild through the cache and render again.
    let prog2 = a
        .get_or_build_program(
            "recover-basic",
            &[(ShaderStage::Vertex, ES3_VS), (ShaderStage::Fragment, ES3_FS)],
        )
        .unwrap();
    a.gl_use_program(prog2);
    let vbo2 = a.gl_gen_buffers(1)[0];
    a.gl_bind_buffer(0x8892, vbo2);
    a.gl_buffer_data(0x8892, &vbytes, 0x88E4);
    a.gl_enable_vertex_attrib_array(0);
    a.gl_vertex_attrib_pointer(0, 2, 0x1406, false, 20, 0);
    a.gl_enable_vertex_attrib_array(1);
    a.gl_vertex_attrib_pointer(1, 3, 0x1406, false, 20, 8);
    a.gl_clear(0x4000);
    a.gl_viewport(0, 0, 96, 64);
    a.gl_draw_arrays(0x0004, 0, 3);
    assert!(a.check_gl_error("post-recovery draw").is_ok());
    let after = a.readback_rgba_checked().unwrap();
    assert!(lit_pixels(&after) > 50, "scene not re-rendered after recovery");
    assert!(!a.recover_if_lost().unwrap());
    assert_eq!(a.recoveries, 1);
}

// ---------------------------------------------------------------------------
// HLE thunk dispatcher coverage
// ---------------------------------------------------------------------------

fn f32_bytes(vals: &[f32]) -> Vec<u8> {
    vals.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn hle_thunk_dispatcher_drives_full_pipeline_and_gates_versions() {
    let Some(mut a) = open(96, 96) else { return };
    assert!(a.supports_thunk("glGetString"));
    assert!(a.supports_thunk("glClear"));
    assert!(!a.supports_thunk("glNotAThunk"));
    let level = a.gles_feature_level();
    assert_eq!(a.supports_thunk("glBindBufferBase"), level >= GlesVersion::Es30);
    assert_eq!(a.supports_thunk("glDispatchCompute"), level >= GlesVersion::Es31);
    assert!(!a.supports_thunk("glBlendBarrier"), "ES 3.2-only symbol must be gated");
    assert!(!a.supports_thunk("glCopyImageSubData"));

    // Version gate: 3.2-only thunk is rejected on any pre-3.2 context.
    if level < GlesVersion::Es32 {
        assert!(a.dispatch_gles("glBlendBarrier", &[]).is_err());
    }
    // Unknown symbol is rejected rather than silently ignored.
    assert!(a.dispatch_gles("glNotARealEntryPoint", &[]).is_err());

    let vs = r#"#version 300 es
layout(location = 0) in vec2 aPos;
layout(location = 1) in vec3 aCol;
out vec3 vCol;
void main() { vCol = aCol; gl_Position = vec4(aPos, 0.0, 1.0); }
"#;
    let fs = r#"#version 300 es
precision mediump float;
in vec3 vCol;
out vec4 oColor;
void main() { oColor = vec4(vCol, 1.0); }
"#;

    let sh_vs = a
        .dispatch_gles("glCreateShader", &[GlesArg::UInt(0x8B31)])
        .unwrap() as u32;
    let sh_fs = a
        .dispatch_gles("glCreateShader", &[GlesArg::UInt(0x8B30)])
        .unwrap() as u32;
    assert_ne!(sh_vs, 0);
    assert_ne!(sh_fs, 0);
    a.dispatch_gles("glShaderSource", &[GlesArg::UInt(sh_vs as u64), GlesArg::Str(vs.into())])
        .unwrap();
    a.dispatch_gles("glShaderSource", &[GlesArg::UInt(sh_fs as u64), GlesArg::Str(fs.into())])
        .unwrap();
    a.dispatch_gles("glCompileShader", &[GlesArg::UInt(sh_vs as u64)]).unwrap();
    a.dispatch_gles("glCompileShader", &[GlesArg::UInt(sh_fs as u64)]).unwrap();
    assert_eq!(
        a.dispatch_gles("glGetShaderiv", &[GlesArg::UInt(sh_vs as u64), GlesArg::UInt(0x8B81)])
            .unwrap(),
        1
    );

    let prog = a.dispatch_gles("glCreateProgram", &[]).unwrap() as u32;
    a.dispatch_gles("glAttachShader", &[GlesArg::UInt(prog as u64), GlesArg::UInt(sh_vs as u64)])
        .unwrap();
    a.dispatch_gles("glAttachShader", &[GlesArg::UInt(prog as u64), GlesArg::UInt(sh_fs as u64)])
        .unwrap();
    a.dispatch_gles("glBindAttribLocation", &[GlesArg::UInt(prog as u64), GlesArg::UInt(0), GlesArg::Str("aPos".into())])
        .unwrap();
    a.dispatch_gles("glLinkProgram", &[GlesArg::UInt(prog as u64)]).unwrap();
    assert_eq!(
        a.dispatch_gles("glGetProgramiv", &[GlesArg::UInt(prog as u64), GlesArg::UInt(0x8B82)])
            .unwrap(),
        1
    );
    a.dispatch_gles("glUseProgram", &[GlesArg::UInt(prog as u64)]).unwrap();
    assert_eq!(
        a.dispatch_gles("glGetAttribLocation", &[GlesArg::UInt(prog as u64), GlesArg::Str("aCol".into())])
            .unwrap() as i64,
        1
    );

    let vbo = a.dispatch_gles("glGenBuffers", &[GlesArg::UInt(1)]).unwrap();
    a.dispatch_gles("glBindBuffer", &[GlesArg::UInt(0x8892), GlesArg::UInt(vbo)]).unwrap();
    let verts: [f32; 15] = [
        0.0, 0.6, 0.9, 0.3, 0.2,
        -0.6, -0.5, 0.2, 0.9, 0.3,
        0.6, -0.5, 0.9, 0.3, 0.9,
    ];
    a.dispatch_gles(
        "glBufferData",
        &[GlesArg::UInt(0x8892), GlesArg::Bytes(f32_bytes(&verts)), GlesArg::UInt(0x88E4)],
    )
    .unwrap();
    assert_eq!(
        a.dispatch_gles("glGetBufferParameteriv", &[GlesArg::UInt(0x8892), GlesArg::UInt(0x8764)])
            .unwrap(),
        (verts.len() * 4) as u64
    );
    a.dispatch_gles("glEnableVertexAttribArray", &[GlesArg::UInt(0)]).unwrap();
    a.dispatch_gles(
        "glVertexAttribPointer",
        &[
            GlesArg::UInt(0),
            GlesArg::Int(2),
            GlesArg::UInt(0x1406),
            GlesArg::UInt(0),
            GlesArg::Int(20),
            GlesArg::UInt(0),
        ],
    )
    .unwrap();
    a.dispatch_gles("glEnableVertexAttribArray", &[GlesArg::UInt(1)]).unwrap();
    a.dispatch_gles(
        "glVertexAttribPointer",
        &[
            GlesArg::UInt(1),
            GlesArg::Int(3),
            GlesArg::UInt(0x1406),
            GlesArg::UInt(0),
            GlesArg::Int(20),
            GlesArg::UInt(8),
        ],
    )
    .unwrap();

    a.dispatch_gles("glViewport", &[GlesArg::Int(0), GlesArg::Int(0), GlesArg::Int(96), GlesArg::Int(96)])
        .unwrap();
    a.dispatch_gles(
        "glClearColor",
        &[GlesArg::Float(0.0), GlesArg::Float(0.0), GlesArg::Float(0.0), GlesArg::Float(1.0)],
    )
    .unwrap();
    a.dispatch_gles("glClear", &[GlesArg::UInt(0x4000)]).unwrap();
    a.dispatch_gles("glDrawArrays", &[GlesArg::UInt(0x0004), GlesArg::Int(0), GlesArg::Int(3)])
        .unwrap();
    a.dispatch_gles("glFinish", &[]).unwrap();
    assert_eq!(a.dispatch_gles("glGetError", &[]).unwrap(), 0);

    let rgba = a.readback_rgba_checked().unwrap();
    assert!(lit_pixels(&rgba) > 96 * 96 / 20, "dispatcher draw produced no pixels");

    // Cleanup through the dispatcher as well.
    let mut ids = Vec::new();
    ids.extend_from_slice(&(vbo as i32).to_le_bytes());
    a.dispatch_gles("glDeleteBuffers", &[GlesArg::Bytes(ids)]).unwrap();
    a.dispatch_gles("glDeleteShader", &[GlesArg::UInt(sh_vs as u64)]).unwrap();
    a.dispatch_gles("glDeleteShader", &[GlesArg::UInt(sh_fs as u64)]).unwrap();
    a.dispatch_gles("glDeleteProgram", &[GlesArg::UInt(prog as u64)]).unwrap();
    assert_eq!(a.dispatch_gles("glGetError", &[]).unwrap(), 0);
}
