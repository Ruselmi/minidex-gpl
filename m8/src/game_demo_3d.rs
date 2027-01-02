// SPDX-License-Identifier: GPL-3.0-or-later
//! Self-contained 3D game-loop benchmark driven by AArch64 guest code:
//! - Perspective textured & lit spinning cube on ANGLE GLES 3.0
//! - ETC2 -> RGBA8 texture transcoded via `crate::tex_transcode`
//! - `AAudioStream_write` stereo sine wave each frame
//! - Simulated touch/key input queued each frame

use crate::memory::{PROT_EXEC, PROT_READ, PROT_WRITE};
use crate::tex_transcode::transcode_etc2_rgb8_to_rgba8;
use crate::M8Runtime;
use anyhow::Result;
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct Game3DBenchmarkResult {
    pub frames: u32,
    pub elapsed_secs: f64,
    pub fps: f64,
    pub draw_calls: u64,
    pub audio_frames: u64,
    pub gl_error: u32,
    pub lit_pixels: usize,
    pub total_pixels: usize,
}

fn movz64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn movk64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn stp_pre(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA980_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldp_post(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA8C0_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn blr(rn: u32) -> u32 {
    0xD63F_0000 | (rn << 5)
}
fn push_u64_imm(code: &mut Vec<u32>, rd: u32, val: u64) {
    code.push(movz64(rd, (val & 0xFFFF) as u16, 0));
    code.push(movk64(rd, ((val >> 16) & 0xFFFF) as u16, 1));
    code.push(movk64(rd, ((val >> 32) & 0xFFFF) as u16, 2));
    code.push(movk64(rd, ((val >> 48) & 0xFFFF) as u16, 3));
}

fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = sum;
        }
    }
    out
}

fn build_mvp(aspect: f32, angle_y: f32, angle_x: f32) -> [f32; 16] {
    let fovy = 45.0f32.to_radians();
    let f = 1.0 / (fovy * 0.5).tan();
    let (near, far) = (0.1f32, 100.0f32);
    let proj: [f32; 16] = [
        f / aspect.max(0.1), 0.0, 0.0, 0.0,
        0.0, f, 0.0, 0.0,
        0.0, 0.0, (far + near) / (near - far), -1.0,
        0.0, 0.0, (2.0 * far * near) / (near - far), 0.0,
    ];
    let trans: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, -4.0, 1.0,
    ];
    let (sy, cy) = angle_y.sin_cos();
    let rot_y: [f32; 16] = [
        cy, 0.0, -sy, 0.0,
        0.0, 1.0, 0.0, 0.0,
        sy, 0.0, cy, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    let (sx, cx) = angle_x.sin_cos();
    let rot_x: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, cx, sx, 0.0,
        0.0, -sx, cx, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    mat4_mul(&proj, &mat4_mul(&trans, &mat4_mul(&rot_y, &rot_x)))
}

fn build_etc2_checkerboard_8x8() -> Vec<u8> {
    // 2x2 grid of 4x4 ETC1/ETC2 individual-mode blocks (8 bytes each).
    // Byte 0..2: R1(7..4)|R2(3..0), G1|G2, B1|B2; byte 3: table/diff=0/flip=0; bytes 4..7: selectors=0.
    let teal: [u8; 8] = [0x22, 0xCC, 0xAA, 0x22, 0x00, 0x00, 0x00, 0x00];
    let amber: [u8; 8] = [0xEE, 0x88, 0x22, 0x22, 0x00, 0x00, 0x00, 0x00];
    let mut out = Vec::with_capacity(32);
    out.extend_from_slice(&teal);
    out.extend_from_slice(&amber);
    out.extend_from_slice(&amber);
    out.extend_from_slice(&teal);
    out
}

pub fn run_3d_game_benchmark(
    frames: u32,
    width: u32,
    height: u32,
    snapshot_out: Option<&Path>,
) -> Result<Game3DBenchmarkResult> {
    let mut rt = M8Runtime::new_with_angle(width, height)?;
    let etc2 = build_etc2_checkerboard_8x8();
    let checker_rgba = transcode_etc2_rgb8_to_rgba8(&etc2, 8, 8)?;

    let u_mvp_loc = {
        let a = rt.angle_gles.as_mut().expect("angle_gles initialized");
        let vs = a.gl_create_shader(0x8B31);
        a.gl_shader_source(
            vs,
            "attribute vec3 aPos;\n\
             attribute vec3 aNormal;\n\
             attribute vec2 aUv;\n\
             uniform mat4 uMvp;\n\
             varying vec3 vNormal;\n\
             varying vec2 vUv;\n\
             void main() {\n\
                 vNormal = aNormal;\n\
                 vUv = aUv;\n\
                 gl_Position = uMvp * vec4(aPos, 1.0);\n\
             }",
        );
        a.gl_compile_shader(vs)?;

        let fs = a.gl_create_shader(0x8B30);
        a.gl_shader_source(
            fs,
            "precision mediump float;\n\
             uniform sampler2D uTex;\n\
             varying vec3 vNormal;\n\
             varying vec2 vUv;\n\
             void main() {\n\
                 vec3 lightDir = normalize(vec3(0.45, 0.75, 0.6));\n\
                 float diff = max(dot(normalize(vNormal), lightDir), 0.25);\n\
                 vec3 tex = texture2D(uTex, vUv).rgb;\n\
                 gl_FragColor = vec4(tex * diff, 1.0);\n\
             }",
        );
        a.gl_compile_shader(fs)?;

        let prog = a.gl_create_program();
        a.gl_attach_shader(prog, vs);
        a.gl_attach_shader(prog, fs);
        a.gl_link_program(prog)?;
        a.gl_use_program(prog);

        // 24 vertices (pos xyz, normal xyz, uv)
        #[rustfmt::skip]
        let verts: [f32; 24 * 8] = [
            // Front (+Z)
            -1.0, -1.0,  1.0,  0.0,  0.0,  1.0,  0.0, 0.0,
             1.0, -1.0,  1.0,  0.0,  0.0,  1.0,  1.0, 0.0,
             1.0,  1.0,  1.0,  0.0,  0.0,  1.0,  1.0, 1.0,
            -1.0,  1.0,  1.0,  0.0,  0.0,  1.0,  0.0, 1.0,
            // Back (-Z)
             1.0, -1.0, -1.0,  0.0,  0.0, -1.0,  0.0, 0.0,
            -1.0, -1.0, -1.0,  0.0,  0.0, -1.0,  1.0, 0.0,
            -1.0,  1.0, -1.0,  0.0,  0.0, -1.0,  1.0, 1.0,
             1.0,  1.0, -1.0,  0.0,  0.0, -1.0,  0.0, 1.0,
            // Left (-X)
            -1.0, -1.0, -1.0, -1.0,  0.0,  0.0,  0.0, 0.0,
            -1.0, -1.0,  1.0, -1.0,  0.0,  0.0,  1.0, 0.0,
            -1.0,  1.0,  1.0, -1.0,  0.0,  0.0,  1.0, 1.0,
            -1.0,  1.0, -1.0, -1.0,  0.0,  0.0,  0.0, 1.0,
            // Right (+X)
             1.0, -1.0,  1.0,  1.0,  0.0,  0.0,  0.0, 0.0,
             1.0, -1.0, -1.0,  1.0,  0.0,  0.0,  1.0, 0.0,
             1.0,  1.0, -1.0,  1.0,  0.0,  0.0,  1.0, 1.0,
             1.0,  1.0,  1.0,  1.0,  0.0,  0.0,  0.0, 1.0,
            // Top (+Y)
            -1.0,  1.0,  1.0,  0.0,  1.0,  0.0,  0.0, 0.0,
             1.0,  1.0,  1.0,  0.0,  1.0,  0.0,  1.0, 0.0,
             1.0,  1.0, -1.0,  0.0,  1.0,  0.0,  1.0, 1.0,
            -1.0,  1.0, -1.0,  0.0,  1.0,  0.0,  0.0, 1.0,
            // Bottom (-Y)
            -1.0, -1.0, -1.0,  0.0, -1.0,  0.0,  0.0, 0.0,
             1.0, -1.0, -1.0,  0.0, -1.0,  0.0,  1.0, 0.0,
             1.0, -1.0,  1.0,  0.0, -1.0,  0.0,  1.0, 1.0,
            -1.0, -1.0,  1.0,  0.0, -1.0,  0.0,  0.0, 1.0,
        ];
        #[rustfmt::skip]
        let indices: [u16; 36] = [
             0,  1,  2,  0,  2,  3,
             4,  5,  6,  4,  6,  7,
             8,  9, 10,  8, 10, 11,
            12, 13, 14, 12, 14, 15,
            16, 17, 18, 16, 18, 19,
            20, 21, 22, 20, 22, 23,
        ];

        let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
        let ibytes: Vec<u8> = indices.iter().flat_map(|i| i.to_le_bytes()).collect();

        let vbo = a.gl_gen_buffers(1)[0];
        a.gl_bind_buffer(0x8892, vbo);
        a.gl_buffer_data(0x8892, &vbytes, 0x88E4);

        let ebo = a.gl_gen_buffers(1)[0];
        a.gl_bind_buffer(0x8893, ebo);
        a.gl_buffer_data(0x8893, &ibytes, 0x88E4);

        let stride = 8 * 4;
        let loc_pos = a.gl_get_attrib_location(prog, "aPos") as u32;
        let loc_norm = a.gl_get_attrib_location(prog, "aNormal") as u32;
        let loc_uv = a.gl_get_attrib_location(prog, "aUv") as u32;
        a.gl_enable_vertex_attrib_array(loc_pos);
        a.gl_vertex_attrib_pointer(loc_pos, 3, 0x1406, false, stride, 0);
        a.gl_enable_vertex_attrib_array(loc_norm);
        a.gl_vertex_attrib_pointer(loc_norm, 3, 0x1406, false, stride, 12);
        a.gl_enable_vertex_attrib_array(loc_uv);
        a.gl_vertex_attrib_pointer(loc_uv, 2, 0x1406, false, stride, 24);

        let tex = a.gl_gen_textures(1)[0];
        a.gl_active_texture(0x84C0); // GL_TEXTURE0
        a.gl_bind_texture(0x0DE1, tex);
        a.gl_tex_parameteri(0x0DE1, 0x2801, 0x2600); // MIN_FILTER = NEAREST
        a.gl_tex_parameteri(0x0DE1, 0x2800, 0x2600); // MAG_FILTER = NEAREST
        a.gl_tex_parameteri(0x0DE1, 0x2802, 0x2901); // WRAP_S = REPEAT
        a.gl_tex_parameteri(0x0DE1, 0x2803, 0x2901); // WRAP_T = REPEAT
        a.gl_tex_image_2d(0x0DE1, 0, 0x1908, 8, 8, 0, 0x1908, 0x1401, Some(&checker_rgba));

        let u_tex = a.gl_get_uniform_location(prog, "uTex");
        if u_tex >= 0 {
            a.gl_uniform_1i(u_tex, 0);
        }

        a.gl_enable(0x0B71); // GL_DEPTH_TEST
        a.gl_enable(0x0B44); // GL_CULL_FACE
        a.gl_clear_color(0.05, 0.07, 0.12, 1.0);
        a.gl_get_uniform_location(prog, "uMvp")
    };

    let stream_id = rt.hle.audio.create_stream(48_000, 2);
    rt.hle.audio.start_stream(stream_id);

    let data_va = 0x0050_0000u64;
    let mvp_va = data_va;
    let pcm_va = data_va + 0x100;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE)?;

    let mut pcm_bytes = Vec::with_capacity(256 * 2 * 2);
    for i in 0..256u32 {
        let s = ((i as f32 * 0.22).sin() * 14_000.0) as i16;
        pcm_bytes.extend_from_slice(&s.to_le_bytes());
        pcm_bytes.extend_from_slice(&s.to_le_bytes());
    }
    rt.mem.write_bytes(pcm_va, &pcm_bytes)?;

    let s_clear = rt.mem.allocate_hle_slot("glClear")?;
    let s_mat = rt.mem.allocate_hle_slot("glUniformMatrix4fv")?;
    let s_drwe = rt.mem.allocate_hle_slot("glDrawElements")?;
    let s_aw = rt.mem.allocate_hle_slot("AAudioStream_write")?;
    let s_swp = rt.mem.allocate_hle_slot("eglSwapBuffers")?;

    let mut c = vec![stp_pre(29, 30, -2)];
    c.push(movz64(0, 0x4100, 0));
    push_u64_imm(&mut c, 9, s_clear);
    c.push(blr(9));

    c.push(movz64(0, u_mvp_loc.max(0) as u16, 0));
    c.push(movz64(1, 1, 0));
    c.push(movz64(2, 0, 0));
    push_u64_imm(&mut c, 3, mvp_va);
    push_u64_imm(&mut c, 9, s_mat);
    c.push(blr(9));

    c.push(movz64(0, 4, 0));
    c.push(movz64(1, 36, 0));
    c.push(movz64(2, 0x1403, 0));
    c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 9, s_drwe);
    c.push(blr(9));

    push_u64_imm(&mut c, 0, stream_id);
    push_u64_imm(&mut c, 1, pcm_va);
    c.push(movz64(2, 256, 0));
    c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 9, s_aw);
    c.push(blr(9));

    c.push(movz64(0, 0, 0));
    c.push(movz64(1, 0, 0));
    push_u64_imm(&mut c, 9, s_swp);
    c.push(blr(9));

    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    let code_va = 0x0040_0000u64;
    let mut code_bytes = Vec::with_capacity(c.len() * 4);
    for &w in &c {
        code_bytes.extend_from_slice(&w.to_le_bytes());
    }
    rt.mem.alloc_at(code_va, code_bytes.len() as u64, PROT_READ | PROT_EXEC)?;
    rt.mem.write_bytes(code_va, &code_bytes)?;

    let aspect = width as f32 / height.max(1) as f32;
    let start = Instant::now();
    for frame in 0..frames {
        rt.hle.input.push_motion(
            2,
            (width as f32) * 0.5 + (frame as f32 * 0.1).sin() * 40.0,
            (height as f32) * 0.5,
            0,
        );
        rt.hle.input.push_key(0, 29);

        let mvp = build_mvp(aspect, frame as f32 * 0.06, 0.45 + (frame as f32 * 0.03).sin() * 0.25);
        for (i, f) in mvp.iter().enumerate() {
            rt.mem.write_u32(mvp_va + (i * 4) as u64, f.to_bits())?;
        }
        rt.call(code_va, 2_000)?;
    }
    let elapsed_secs = start.elapsed().as_secs_f64();
    let fps = frames as f64 / elapsed_secs.max(1e-6);

    let a = rt.angle_gles.as_ref().expect("angle_gles initialized");
    let gl_error = a.gl_get_error();
    let draw_calls = a.draw_calls;
    let audio_frames = rt.hle.audio.streams.get(&stream_id).map(|s| s.frames_written).unwrap_or(0);

    let (lit_pixels, total_pixels) = if let Some(out) = snapshot_out {
        a.save_png(out)?
    } else {
        let rgba = a.readback_rgba();
        let total = rgba.len() / 4;
        let lit = rgba
            .chunks_exact(4)
            .filter(|px| px[0] > 30 || px[1] > 30 || px[2] > 45)
            .count();
        (lit, total)
    };

    Ok(Game3DBenchmarkResult {
        frames,
        elapsed_secs,
        fps,
        draw_calls,
        audio_frames,
        gl_error,
        lit_pixels,
        total_pixels,
    })
}
