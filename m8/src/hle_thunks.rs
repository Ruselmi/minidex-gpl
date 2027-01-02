// SPDX-License-Identifier: GPL-3.0-or-later
//! High-Level Emulation (HLE) thunk dispatcher for Android NDK shared libraries.
//! Routes EGL/GLES3 calls to real ANGLE (`AngleGles`) when active, falling back
//! to `HardwareGpu` (`wgpu`) for basic clear/draw/swap. Also serves `AAssetManager`.

use crate::angle_gles::AngleGles;
use crate::arm64_jit::Arm64CpuState;
use crate::gpu_hw::HardwareGpu;
use crate::jni_bridge::JniGuestState;
use crate::memory::GuestMemory;
use std::collections::HashMap;

struct OpenAsset {
    data: Vec<u8>,
    offset: usize,
}

#[derive(Default)]
pub struct HleRegistry {
    pub android_logs: Vec<(i32, String, String)>,
    pub call_count: u64,
    pub vk_instances: u64,
    pub assets: HashMap<String, Vec<u8>>,
    pub jni: JniGuestState,
    open_assets: HashMap<u64, OpenAsset>,
    next_asset_handle: u64,
}

impl HleRegistry {
    pub fn new() -> Self {
        Self {
            android_logs: Vec::new(),
            call_count: 0,
            vk_instances: 0,
            assets: HashMap::new(),
            jni: JniGuestState::new(),
            open_assets: HashMap::new(),
            next_asset_handle: 1,
        }
    }

    pub fn load_assets(&mut self, assets: &HashMap<String, Vec<u8>>) {
        for (k, v) in assets {
            self.assets.insert(k.clone(), v.clone());
        }
    }

    fn arg_f32(cpu: &Arm64CpuState, idx: usize) -> f32 {
        let v = cpu.v[idx] as u32;
        if v != 0 {
            f32::from_bits(v)
        } else {
            f32::from_bits(cpu.x[idx] as u32)
        }
    }

    /// Dispatch a guest call to an imported symbol using AAPCS64 calling convention.
    /// Sets `cpu.x[0]` to the return value.
    pub fn dispatch(
        &mut self,
        symbol: &str,
        cpu: &mut Arm64CpuState,
        mem: &mut GuestMemory,
        gpu: Option<&mut HardwareGpu>,
        angle: Option<&mut AngleGles>,
    ) {
        self.call_count += 1;
        if symbol.starts_with("jni::") {
            if let Some(res) = self.jni.dispatch(symbol, cpu, mem) {
                cpu.x[0] = res;
                return;
            }
        }
        let ret: u64 = match symbol {
            // liblog.so
            "__android_log_write" | "__android_log_print" => {
                let prio = cpu.x[0] as i32;
                let tag = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let msg = mem.read_cstr(cpu.x[2], 512).unwrap_or_default();
                self.android_logs.push((prio, tag, msg));
                0
            }

            // libc.so
            "malloc" => mem.malloc_simple(cpu.x[0]),
            "free" => 0,
            "memset" => {
                let dst = cpu.x[0];
                let val = (cpu.x[1] & 0xFF) as u8;
                let n = cpu.x[2] as usize;
                let buf = vec![val; n];
                let _ = mem.write_bytes(dst, &buf);
                dst
            }
            "memcpy" => {
                let dst = cpu.x[0];
                let src = cpu.x[1];
                let n = cpu.x[2] as usize;
                let mut buf = vec![0u8; n];
                if mem.read_bytes(src, &mut buf).is_ok() {
                    let _ = mem.write_bytes(dst, &buf);
                }
                dst
            }
            "strlen" => mem
                .read_cstr(cpu.x[0], 65536)
                .map(|s| s.len() as u64)
                .unwrap_or(0),
            "pthread_self" => 1,

            // libEGL.so
            "eglInitialize" => 1,
            "eglSwapBuffers" => {
                if let Some(a) = angle {
                    a.egl_swap_buffers();
                } else if let Some(g) = gpu {
                    g.egl_swap_buffers();
                }
                1
            }

            // libGLESv2.so / libGLESv3.so
            "glGetError" => angle.map(|a| a.gl_get_error() as u64).unwrap_or(0),
            "glViewport" => {
                let (x, y, w, h) = (cpu.x[0] as i32, cpu.x[1] as i32, cpu.x[2] as i32, cpu.x[3] as i32);
                if let Some(a) = angle {
                    a.gl_viewport(x, y, w, h);
                } else if let Some(g) = gpu {
                    g.gl_viewport(x, y, w, h);
                }
                0
            }
            "glClearColor" => {
                let (r, g, b, al) = (
                    Self::arg_f32(cpu, 0),
                    Self::arg_f32(cpu, 1),
                    Self::arg_f32(cpu, 2),
                    Self::arg_f32(cpu, 3),
                );
                if let Some(a) = angle {
                    a.gl_clear_color(r, g, b, al);
                } else if let Some(gp) = gpu {
                    gp.gl_clear_color(r, g, b, al);
                }
                0
            }
            "glClear" => {
                if let Some(a) = angle {
                    a.gl_clear(cpu.x[0] as u32);
                } else if let Some(g) = gpu {
                    g.gl_clear();
                }
                0
            }
            "glEnable" => {
                if let Some(a) = angle {
                    a.gl_enable(cpu.x[0] as u32);
                }
                0
            }
            "glDisable" => {
                if let Some(a) = angle {
                    a.gl_disable(cpu.x[0] as u32);
                }
                0
            }
            "glBlendFunc" => {
                if let Some(a) = angle {
                    a.gl_blend_func(cpu.x[0] as u32, cpu.x[1] as u32);
                }
                0
            }
            "glCreateShader" => angle
                .map(|a| a.gl_create_shader(cpu.x[0] as u32) as u64)
                .unwrap_or(0),
            "glShaderSource" => {
                if let Some(a) = angle {
                    let shader = cpu.x[0] as u32;
                    let count = (cpu.x[1] as usize).min(16);
                    let strings_ptr = cpu.x[2];
                    let lengths_ptr = cpu.x[3];
                    let mut combined = String::new();
                    for i in 0..count {
                        let Ok(str_va) = mem.read_u64(strings_ptr + (i * 8) as u64) else {
                            break;
                        };
                        let explicit_len = if lengths_ptr != 0 {
                            mem.read_u32(lengths_ptr + (i * 4) as u64).ok().map(|v| v as i32)
                        } else {
                            None
                        };
                        let part = match explicit_len {
                            Some(n) if n >= 0 => {
                                let mut buf = vec![0u8; n as usize];
                                if mem.read_bytes(str_va, &mut buf).is_ok() {
                                    String::from_utf8_lossy(&buf).into_owned()
                                } else {
                                    String::new()
                                }
                            }
                            _ => mem.read_cstr(str_va, 65536).unwrap_or_default(),
                        };
                        combined.push_str(&part);
                    }
                    a.gl_shader_source(shader, &combined);
                }
                0
            }
            "glCompileShader" => {
                if let Some(a) = angle {
                    if let Err(e) = a.gl_compile_shader(cpu.x[0] as u32) {
                        self.android_logs.push((6, "minidex-gl".to_string(), e.to_string()));
                    }
                }
                0
            }
            "glCreateProgram" => angle.map(|a| a.gl_create_program() as u64).unwrap_or(0),
            "glAttachShader" => {
                if let Some(a) = angle {
                    a.gl_attach_shader(cpu.x[0] as u32, cpu.x[1] as u32);
                }
                0
            }
            "glLinkProgram" => {
                if let Some(a) = angle {
                    if let Err(e) = a.gl_link_program(cpu.x[0] as u32) {
                        self.android_logs.push((6, "minidex-gl".to_string(), e.to_string()));
                    }
                }
                0
            }
            "glUseProgram" => {
                if let Some(a) = angle {
                    a.gl_use_program(cpu.x[0] as u32);
                }
                0
            }
            "glGetAttribLocation" => {
                let name = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                angle
                    .map(|a| a.gl_get_attrib_location(cpu.x[0] as u32, &name) as i64 as u64)
                    .unwrap_or((-1i64) as u64)
            }
            "glGetUniformLocation" => {
                let name = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                angle
                    .map(|a| a.gl_get_uniform_location(cpu.x[0] as u32, &name) as i64 as u64)
                    .unwrap_or((-1i64) as u64)
            }
            "glUniform1f" => {
                if let Some(a) = angle {
                    a.gl_uniform_1f(cpu.x[0] as i32, f32::from_bits(cpu.v[0] as u32));
                }
                0
            }
            "glUniform4f" => {
                if let Some(a) = angle {
                    a.gl_uniform_4f(
                        cpu.x[0] as i32,
                        f32::from_bits(cpu.v[0] as u32),
                        f32::from_bits(cpu.v[1] as u32),
                        f32::from_bits(cpu.v[2] as u32),
                        f32::from_bits(cpu.v[3] as u32),
                    );
                }
                0
            }
            "glGenBuffers" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(64);
                    let out_ptr = cpu.x[1];
                    let ids = a.gl_gen_buffers(n);
                    for (i, id) in ids.iter().enumerate() {
                        let _ = mem.write_u32(out_ptr + (i * 4) as u64, *id);
                    }
                }
                0
            }
            "glBindBuffer" => {
                if let Some(a) = angle {
                    a.gl_bind_buffer(cpu.x[0] as u32, cpu.x[1] as u32);
                }
                0
            }
            "glBufferData" => {
                if let Some(a) = angle {
                    let target = cpu.x[0] as u32;
                    let size = (cpu.x[1] as usize).min(64 * 1024 * 1024);
                    let data_ptr = cpu.x[2];
                    let usage = cpu.x[3] as u32;
                    let mut buf = vec![0u8; size];
                    if data_ptr != 0 {
                        let _ = mem.read_bytes(data_ptr, &mut buf);
                    }
                    a.gl_buffer_data(target, &buf, usage);
                }
                0
            }
            "glEnableVertexAttribArray" => {
                if let Some(a) = angle {
                    a.gl_enable_vertex_attrib_array(cpu.x[0] as u32);
                }
                0
            }
            "glVertexAttribPointer" => {
                if let Some(a) = angle {
                    a.gl_vertex_attrib_pointer(
                        cpu.x[0] as u32,
                        cpu.x[1] as i32,
                        cpu.x[2] as u32,
                        cpu.x[3] != 0,
                        cpu.x[4] as i32,
                        cpu.x[5] as usize,
                    );
                }
                0
            }
            "glGenTextures" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(64);
                    let out_ptr = cpu.x[1];
                    let ids = a.gl_gen_textures(n);
                    for (i, id) in ids.iter().enumerate() {
                        let _ = mem.write_u32(out_ptr + (i * 4) as u64, *id);
                    }
                }
                0
            }
            "glBindTexture" => {
                if let Some(a) = angle {
                    a.gl_bind_texture(cpu.x[0] as u32, cpu.x[1] as u32);
                }
                0
            }
            "glTexParameteri" => {
                if let Some(a) = angle {
                    a.gl_tex_parameteri(cpu.x[0] as u32, cpu.x[1] as u32, cpu.x[2] as i32);
                }
                0
            }
            "glTexImage2D" => {
                if let Some(a) = angle {
                    let (target, level, internal_fmt, w, h, border, fmt, ty) = (
                        cpu.x[0] as u32,
                        cpu.x[1] as i32,
                        cpu.x[2] as i32,
                        cpu.x[3] as i32,
                        cpu.x[4] as i32,
                        cpu.x[5] as i32,
                        cpu.x[6] as u32,
                        cpu.x[7] as u32,
                    );
                    let data_ptr = mem.read_u64(cpu.sp).unwrap_or(0);
                    let data = if data_ptr != 0 && w > 0 && h > 0 {
                        let n = (w as usize) * (h as usize) * 4;
                        let mut buf = vec![0u8; n];
                        if mem.read_bytes(data_ptr, &mut buf).is_ok() {
                            Some(buf)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    a.gl_tex_image_2d(
                        target,
                        level,
                        internal_fmt,
                        w,
                        h,
                        border,
                        fmt,
                        ty,
                        data.as_deref(),
                    );
                }
                0
            }
            "glDrawArrays" => {
                if let Some(a) = angle {
                    a.gl_draw_arrays(cpu.x[0] as u32, cpu.x[1] as i32, cpu.x[2] as i32);
                } else if let Some(g) = gpu {
                    g.gl_draw_arrays(cpu.x[2] as u32);
                }
                0
            }
            "glDrawElements" => {
                if let Some(a) = angle {
                    a.gl_draw_elements(
                        cpu.x[0] as u32,
                        cpu.x[1] as i32,
                        cpu.x[2] as u32,
                        cpu.x[3] as usize,
                    );
                }
                0
            }
            "glFlush" => {
                if let Some(a) = angle {
                    a.gl_flush();
                }
                0
            }
            "glFinish" => {
                if let Some(a) = angle {
                    a.gl_finish();
                }
                0
            }

            // libvulkan.so
            "vkCreateInstance" => {
                self.vk_instances += 1;
                let out_ptr = cpu.x[2];
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, 0x1000 + self.vk_instances);
                }
                0
            }

            // libandroid.so (ANativeWindow + AAssetManager)
            "ANativeWindow_getWidth" => angle
                .map(|a| a.width as u64)
                .or_else(|| gpu.map(|g| g.width as u64))
                .unwrap_or(1280),
            "ANativeWindow_getHeight" => angle
                .map(|a| a.height as u64)
                .or_else(|| gpu.map(|g| g.height as u64))
                .unwrap_or(720),
            "AAssetManager_open" => {
                let path = mem.read_cstr(cpu.x[1], 512).unwrap_or_default();
                let key = path.trim_start_matches('/').replace('\\', "/");
                if let Some(bytes) = self.assets.get(&key) {
                    let handle = self.next_asset_handle;
                    self.next_asset_handle += 1;
                    self.open_assets.insert(
                        handle,
                        OpenAsset {
                            data: bytes.clone(),
                            offset: 0,
                        },
                    );
                    handle
                } else {
                    0
                }
            }
            "AAsset_getLength" => self
                .open_assets
                .get(&cpu.x[0])
                .map(|a| a.data.len() as u64)
                .unwrap_or(0),
            "AAsset_read" => {
                let handle = cpu.x[0];
                let dst = cpu.x[1];
                let count = cpu.x[2] as usize;
                if let Some(asset) = self.open_assets.get_mut(&handle) {
                    let avail = asset.data.len().saturating_sub(asset.offset);
                    let n = avail.min(count);
                    if n > 0 && mem.write_bytes(dst, &asset.data[asset.offset..asset.offset + n]).is_ok() {
                        asset.offset += n;
                        n as u64
                    } else {
                        0
                    }
                } else {
                    (-1i64) as u64
                }
            }
            "AAsset_close" => {
                self.open_assets.remove(&cpu.x[0]);
                0
            }

            _ => {
                self.android_logs
                    .push((5, "minidex-hle".to_string(), format!("unhandled symbol: {symbol}")));
                0
            }
        };
        cpu.x[0] = ret;
    }
}
