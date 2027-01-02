// SPDX-License-Identifier: GPL-3.0-or-later
//! High-Level Emulation (HLE) thunk dispatcher for Android NDK shared libraries.
//! Routes EGL/GLES3 calls to real ANGLE (`AngleGles`) when active, falling back
//! to `HardwareGpu` (`wgpu`) for basic clear/draw/swap. Also serves `AAssetManager`.

use crate::android_shell::{ClipboardState, PackageManagerState, WebViewState};
use crate::angle_gles::AngleGles;
use crate::app_services::{ContentProviderRegistry, NotificationCenter, WorkManagerState};
use crate::app_store::AppStoreManager;
use crate::arm64_jit::Arm64CpuState;
use crate::audio_host::{AudioRecordState, CameraHalState, HostAudioOutput};
use crate::game_runtime::{AudioState, InputEvent, InputQueueState, PthreadState, AINPUT_EVENT_TYPE_KEY, AINPUT_EVENT_TYPE_MOTION};
use crate::gpu_hw::HardwareGpu;
use crate::jni_bridge::JniGuestState;
use crate::media_codec::{MediaCodecState, MediaMuxerState, SurfaceTextureState};
use crate::memory::GuestMemory;
use crate::microg_shim::MicroGShimState;
use crate::native_activity::{ConfigState, LooperState, NativeActivityState};
use crate::net_http::{HttpClientState, PushMessageQueue};
use crate::sqlite_store::SqliteEngine;
use crate::ui_canvas::ViewTree;
use crate::vulkan_hw::VulkanHostBridge;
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
    pub pthread: PthreadState,
    pub audio: AudioState,
    pub host_audio: HostAudioOutput,
    pub input: InputQueueState,
    pub looper: LooperState,
    pub config: ConfigState,
    pub activity: NativeActivityState,
    pub media_codec: MediaCodecState,
    pub surface_tex: SurfaceTextureState,
    pub media_muxer: MediaMuxerState,
    pub providers: ContentProviderRegistry,
    pub work_manager: WorkManagerState,
    pub notifications: NotificationCenter,
    pub http_client: HttpClientState,
    pub push_queue: PushMessageQueue,
    pub app_store: AppStoreManager,
    pub sqlite: SqliteEngine,
    pub packages: PackageManagerState,
    pub clipboard: ClipboardState,
    pub webview: WebViewState,
    pub ui_tree: ViewTree,
    pub microg: MicroGShimState,
    pub mic: AudioRecordState,
    pub camera: CameraHalState,
    pub pending_join: Option<(u64, u64)>,
    pub global_exports: HashMap<String, u64>,
    dl_handles: HashMap<u64, String>,
    next_dl_handle: u64,
    vk: Option<VulkanHostBridge>,
    vk_probed: bool,
    gl_string_cache: HashMap<u32, u64>,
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
            pthread: PthreadState::new(),
            audio: AudioState::new(),
            host_audio: HostAudioOutput::new(),
            input: InputQueueState::new(),
            looper: LooperState::new(),
            config: ConfigState::new(),
            activity: NativeActivityState::new(),
            media_codec: MediaCodecState::new(),
            surface_tex: SurfaceTextureState::new(),
            media_muxer: MediaMuxerState::new(),
            providers: ContentProviderRegistry::new(),
            work_manager: WorkManagerState::new(),
            notifications: NotificationCenter::new(),
            http_client: HttpClientState::new(),
            push_queue: PushMessageQueue::new(),
            app_store: AppStoreManager::new(),
            sqlite: SqliteEngine::new(),
            packages: PackageManagerState::new(),
            clipboard: ClipboardState::new(),
            webview: WebViewState::new(),
            ui_tree: ViewTree::new(),
            microg: MicroGShimState::new(),
            mic: AudioRecordState::new(),
            camera: CameraHalState::new(),
            pending_join: None,
            global_exports: HashMap::new(),
            dl_handles: HashMap::new(),
            next_dl_handle: 2,
            vk: None,
            vk_probed: false,
            gl_string_cache: HashMap::new(),
            open_assets: HashMap::new(),
            next_asset_handle: 1,
        }
    }

    fn ensure_vk(&mut self) -> Option<&mut VulkanHostBridge> {
        if !self.vk_probed {
            self.vk_probed = true;
            self.vk = VulkanHostBridge::load().ok();
        }
        self.vk.as_mut()
    }

    pub fn register_exports(&mut self, exports: &HashMap<String, u64>) {
        for (k, &v) in exports {
            self.global_exports.insert(k.clone(), v);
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
            "calloc" => {
                let total = cpu.x[0].saturating_mul(cpu.x[1]);
                let va = mem.malloc_simple(total);
                if va != 0 && total > 0 {
                    let zeros = vec![0u8; (total as usize).min(64 * 1024 * 1024)];
                    let _ = mem.write_bytes(va, &zeros);
                }
                va
            }
            "realloc" => {
                let old_va = cpu.x[0];
                let new_sz = cpu.x[1];
                let new_va = mem.malloc_simple(new_sz);
                if old_va != 0 && new_va != 0 && new_sz > 0 {
                    let copy_n = (new_sz as usize).min(65536);
                    let mut buf = vec![0u8; copy_n];
                    if mem.read_bytes(old_va, &mut buf).is_ok() {
                        let _ = mem.write_bytes(new_va, &buf);
                    }
                }
                new_va
            }
            "memmove" => {
                let dst = cpu.x[0];
                let src = cpu.x[1];
                let n = (cpu.x[2] as usize).min(64 * 1024 * 1024);
                let mut buf = vec![0u8; n];
                if mem.read_bytes(src, &mut buf).is_ok() {
                    let _ = mem.write_bytes(dst, &buf);
                }
                dst
            }
            "memcmp" => {
                let n = (cpu.x[2] as usize).min(64 * 1024 * 1024);
                let mut a = vec![0u8; n];
                let mut b = vec![0u8; n];
                let _ = mem.read_bytes(cpu.x[0], &mut a);
                let _ = mem.read_bytes(cpu.x[1], &mut b);
                let mut cmp = 0i64;
                for i in 0..n {
                    if a[i] != b[i] {
                        cmp = (a[i] as i64) - (b[i] as i64);
                        break;
                    }
                }
                cmp as u64
            }
            "strcmp" => {
                let a = mem.read_cstr(cpu.x[0], 65536).unwrap_or_default();
                let b = mem.read_cstr(cpu.x[1], 65536).unwrap_or_default();
                match a.cmp(&b) {
                    std::cmp::Ordering::Less => (-1i64) as u64,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }
            }
            "strncmp" => {
                let n = (cpu.x[2] as usize).min(65536);
                let a = mem.read_cstr(cpu.x[0], n).unwrap_or_default();
                let b = mem.read_cstr(cpu.x[1], n).unwrap_or_default();
                let ab = &a.as_bytes()[..a.len().min(n)];
                let bb = &b.as_bytes()[..b.len().min(n)];
                match ab.cmp(bb) {
                    std::cmp::Ordering::Less => (-1i64) as u64,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }
            }
            "strcpy" => {
                let dst = cpu.x[0];
                let s = mem.read_cstr(cpu.x[1], 65536).unwrap_or_default();
                let _ = mem.write_cstr(dst, &s);
                dst
            }
            "strncpy" => {
                let dst = cpu.x[0];
                let n = (cpu.x[2] as usize).min(65536);
                let s = mem.read_cstr(cpu.x[1], n).unwrap_or_default();
                let mut out = vec![0u8; n];
                let sb = s.as_bytes();
                let copy_len = sb.len().min(n);
                out[..copy_len].copy_from_slice(&sb[..copy_len]);
                let _ = mem.write_bytes(dst, &out);
                dst
            }

            // libdl.so
            "dlopen" => {
                if cpu.x[0] == 0 {
                    1
                } else {
                    let name = mem.read_cstr(cpu.x[0], 512).unwrap_or_default();
                    let h = self.next_dl_handle.max(2);
                    self.next_dl_handle = h + 1;
                    self.dl_handles.insert(h, name);
                    h
                }
            }
            "dlsym" => {
                let sym = mem.read_cstr(cpu.x[1], 512).unwrap_or_default();
                if let Some(&va) = self.global_exports.get(&sym) {
                    va
                } else {
                    mem.allocate_hle_slot(&sym).unwrap_or(0)
                }
            }
            "dlclose" | "dlerror" => 0,
            "dl_iterate_phdr" => 0,
            "_Unwind_RaiseException" | "_Unwind_Resume" => 0,
            "__cxa_atexit" | "__cxa_finalize" => 0,

            // libm.so (FP32 AAPCS64)
            "sinf" => {
                let r = f32::from_bits(cpu.v[0] as u32).sin();
                cpu.v[0] = r.to_bits() as u128;
                r.to_bits() as u64
            }
            "cosf" => {
                let r = f32::from_bits(cpu.v[0] as u32).cos();
                cpu.v[0] = r.to_bits() as u128;
                r.to_bits() as u64
            }
            "tanf" => {
                let r = f32::from_bits(cpu.v[0] as u32).tan();
                cpu.v[0] = r.to_bits() as u128;
                r.to_bits() as u64
            }
            "sqrtf" => {
                let r = f32::from_bits(cpu.v[0] as u32).sqrt();
                cpu.v[0] = r.to_bits() as u128;
                r.to_bits() as u64
            }
            "floorf" => {
                let r = f32::from_bits(cpu.v[0] as u32).floor();
                cpu.v[0] = r.to_bits() as u128;
                r.to_bits() as u64
            }
            "ceilf" => {
                let r = f32::from_bits(cpu.v[0] as u32).ceil();
                cpu.v[0] = r.to_bits() as u128;
                r.to_bits() as u64
            }
            "powf" => {
                let r = f32::from_bits(cpu.v[0] as u32).powf(f32::from_bits(cpu.v[1] as u32));
                cpu.v[0] = r.to_bits() as u128;
                r.to_bits() as u64
            }
            "atan2f" => {
                let r = f32::from_bits(cpu.v[0] as u32).atan2(f32::from_bits(cpu.v[1] as u32));
                cpu.v[0] = r.to_bits() as u128;
                r.to_bits() as u64
            }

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
            "glGetString" => {
                let name = cpu.x[0] as u32;
                if let Some(&cached) = self.gl_string_cache.get(&name) {
                    cached
                } else if let Some(a) = angle {
                    let s = a.gl_get_string_value(name);
                    if s.is_empty() {
                        0
                    } else {
                        let va = mem.malloc_simple((s.len() + 1) as u64);
                        if va != 0 {
                            let _ = mem.write_cstr(va, s);
                            self.gl_string_cache.insert(name, va);
                        }
                        va
                    }
                } else {
                    0
                }
            }
            "glGetIntegerv" => {
                if let Some(a) = angle {
                    let val = a.gl_get_integerv(cpu.x[0] as u32);
                    if cpu.x[1] != 0 {
                        let _ = mem.write_u32(cpu.x[1], val as u32);
                    }
                }
                0
            }
            "glGetShaderiv" => {
                if let Some(a) = angle {
                    let val = a.gl_get_shaderiv(cpu.x[0] as u32, cpu.x[1] as u32);
                    if cpu.x[2] != 0 {
                        let _ = mem.write_u32(cpu.x[2], val as u32);
                    }
                }
                0
            }
            "glGetProgramiv" => {
                if let Some(a) = angle {
                    let val = a.gl_get_programiv(cpu.x[0] as u32, cpu.x[1] as u32);
                    if cpu.x[2] != 0 {
                        let _ = mem.write_u32(cpu.x[2], val as u32);
                    }
                }
                0
            }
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
            "glBlendFuncSeparate" => {
                if let Some(a) = angle {
                    a.gl_blend_func_separate(
                        cpu.x[0] as u32,
                        cpu.x[1] as u32,
                        cpu.x[2] as u32,
                        cpu.x[3] as u32,
                    );
                }
                0
            }
            "glColorMask" => {
                if let Some(a) = angle {
                    a.gl_color_mask(
                        cpu.x[0] != 0,
                        cpu.x[1] != 0,
                        cpu.x[2] != 0,
                        cpu.x[3] != 0,
                    );
                }
                0
            }
            "glGenVertexArrays" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(64);
                    let out_ptr = cpu.x[1];
                    let ids = a.gl_gen_vertex_arrays(n);
                    for (i, id) in ids.iter().enumerate() {
                        let _ = mem.write_u32(out_ptr + (i * 4) as u64, *id);
                    }
                }
                0
            }
            "glBindVertexArray" => {
                if let Some(a) = angle {
                    a.gl_bind_vertex_array(cpu.x[0] as u32);
                }
                0
            }
            "glDeleteVertexArrays" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(64);
                    let ptr = cpu.x[1];
                    let ids: Vec<u32> = (0..n).filter_map(|i| mem.read_u32(ptr + (i * 4) as u64).ok()).collect();
                    a.gl_delete_vertex_arrays(&ids);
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
            "glUniform1i" => {
                if let Some(a) = angle {
                    a.gl_uniform_1i(cpu.x[0] as i32, cpu.x[1] as i32);
                }
                0
            }
            "glUniform2f" => {
                if let Some(a) = angle {
                    a.gl_uniform_2f(
                        cpu.x[0] as i32,
                        f32::from_bits(cpu.v[0] as u32),
                        f32::from_bits(cpu.v[1] as u32),
                    );
                }
                0
            }
            "glUniform3f" => {
                if let Some(a) = angle {
                    a.gl_uniform_3f(
                        cpu.x[0] as i32,
                        f32::from_bits(cpu.v[0] as u32),
                        f32::from_bits(cpu.v[1] as u32),
                        f32::from_bits(cpu.v[2] as u32),
                    );
                }
                0
            }
            "glUniformMatrix4fv" => {
                if let Some(a) = angle {
                    let loc = cpu.x[0] as i32;
                    let count = (cpu.x[1] as usize).min(256);
                    let transpose = cpu.x[2] != 0;
                    let ptr = cpu.x[3];
                    let nf = count * 16;
                    let mut mats = vec![0f32; nf];
                    for i in 0..nf {
                        let bits = mem.read_u32(ptr + (i * 4) as u64).unwrap_or(0);
                        mats[i] = f32::from_bits(bits);
                    }
                    a.gl_uniform_matrix_4fv(loc, count as i32, transpose, &mats);
                }
                0
            }
            "glDepthFunc" => {
                if let Some(a) = angle {
                    a.gl_depth_func(cpu.x[0] as u32);
                }
                0
            }
            "glDepthMask" => {
                if let Some(a) = angle {
                    a.gl_depth_mask(cpu.x[0] != 0);
                }
                0
            }
            "glClearDepthf" => {
                if let Some(a) = angle {
                    a.gl_clear_depthf(f32::from_bits(cpu.v[0] as u32));
                }
                0
            }
            "glCullFace" => {
                if let Some(a) = angle {
                    a.gl_cull_face(cpu.x[0] as u32);
                }
                0
            }
            "glFrontFace" => {
                if let Some(a) = angle {
                    a.gl_front_face(cpu.x[0] as u32);
                }
                0
            }
            "glScissor" => {
                if let Some(a) = angle {
                    a.gl_scissor(cpu.x[0] as i32, cpu.x[1] as i32, cpu.x[2] as i32, cpu.x[3] as i32);
                }
                0
            }
            "glGenFramebuffers" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(64);
                    let out_ptr = cpu.x[1];
                    let ids = a.gl_gen_framebuffers(n);
                    for (i, id) in ids.iter().enumerate() {
                        let _ = mem.write_u32(out_ptr + (i * 4) as u64, *id);
                    }
                }
                0
            }
            "glBindFramebuffer" => {
                if let Some(a) = angle {
                    a.gl_bind_framebuffer(cpu.x[0] as u32, cpu.x[1] as u32);
                }
                0
            }
            "glFramebufferTexture2D" => {
                if let Some(a) = angle {
                    a.gl_framebuffer_texture_2d(
                        cpu.x[0] as u32,
                        cpu.x[1] as u32,
                        cpu.x[2] as u32,
                        cpu.x[3] as u32,
                        cpu.x[4] as i32,
                    );
                }
                0
            }
            "glCheckFramebufferStatus" => angle
                .map(|a| a.gl_check_framebuffer_status(cpu.x[0] as u32) as u64)
                .unwrap_or(0),
            "glDeleteFramebuffers" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(64);
                    let ptr = cpu.x[1];
                    let ids: Vec<u32> = (0..n).filter_map(|i| mem.read_u32(ptr + (i * 4) as u64).ok()).collect();
                    a.gl_delete_framebuffers(&ids);
                }
                0
            }
            "glGenRenderbuffers" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(64);
                    let out_ptr = cpu.x[1];
                    let ids = a.gl_gen_renderbuffers(n);
                    for (i, id) in ids.iter().enumerate() {
                        let _ = mem.write_u32(out_ptr + (i * 4) as u64, *id);
                    }
                }
                0
            }
            "glBindRenderbuffer" => {
                if let Some(a) = angle {
                    a.gl_bind_renderbuffer(cpu.x[0] as u32, cpu.x[1] as u32);
                }
                0
            }
            "glRenderbufferStorage" => {
                if let Some(a) = angle {
                    a.gl_renderbuffer_storage(cpu.x[0] as u32, cpu.x[1] as u32, cpu.x[2] as i32, cpu.x[3] as i32);
                }
                0
            }
            "glFramebufferRenderbuffer" => {
                if let Some(a) = angle {
                    a.gl_framebuffer_renderbuffer(cpu.x[0] as u32, cpu.x[1] as u32, cpu.x[2] as u32, cpu.x[3] as u32);
                }
                0
            }
            "glActiveTexture" => {
                if let Some(a) = angle {
                    a.gl_active_texture(cpu.x[0] as u32);
                }
                0
            }
            "glGenerateMipmap" => {
                if let Some(a) = angle {
                    a.gl_generate_mipmap(cpu.x[0] as u32);
                }
                0
            }
            "glDeleteBuffers" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(64);
                    let ptr = cpu.x[1];
                    let ids: Vec<u32> = (0..n).filter_map(|i| mem.read_u32(ptr + (i * 4) as u64).ok()).collect();
                    a.gl_delete_buffers(&ids);
                }
                0
            }
            "glDeleteTextures" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(64);
                    let ptr = cpu.x[1];
                    let ids: Vec<u32> = (0..n).filter_map(|i| mem.read_u32(ptr + (i * 4) as u64).ok()).collect();
                    a.gl_delete_textures(&ids);
                }
                0
            }
            "glDeleteShader" => {
                if let Some(a) = angle {
                    a.gl_delete_shader(cpu.x[0] as u32);
                }
                0
            }
            "glDeleteProgram" => {
                if let Some(a) = angle {
                    a.gl_delete_program(cpu.x[0] as u32);
                }
                0
            }

            // pthread TLS, mutex, cond & cooperative thread creation/join HLE
            "pthread_create" => {
                let out_tid = cpu.x[0];
                let entry_va = cpu.x[2];
                let arg = cpu.x[3];
                let tid = self.pthread.spawn_thread(entry_va, arg);
                if out_tid != 0 {
                    let _ = mem.write_u64(out_tid, tid);
                }
                0
            }
            "pthread_join" => {
                let tid = cpu.x[0];
                let retval_out = cpu.x[1];
                if let Some(rv) = self.pthread.get_retval(tid) {
                    if retval_out != 0 {
                        let _ = mem.write_u64(retval_out, rv);
                    }
                } else {
                    self.pending_join = Some((tid, retval_out));
                }
                0
            }
            "pthread_key_create" => {
                let key = self.pthread.key_create();
                if cpu.x[0] != 0 {
                    let _ = mem.write_u32(cpu.x[0], key);
                }
                0
            }
            "pthread_setspecific" => self.pthread.setspecific(cpu.x[0] as u32, cpu.x[1]) as u64,
            "pthread_getspecific" => self.pthread.getspecific(cpu.x[0] as u32),
            "pthread_mutex_init" => self.pthread.mutex_init(cpu.x[0]) as u64,
            "pthread_mutex_lock" => self.pthread.mutex_lock(cpu.x[0]) as u64,
            "pthread_mutex_unlock" => self.pthread.mutex_unlock(cpu.x[0]) as u64,
            "pthread_mutex_destroy" => self.pthread.mutex_destroy(cpu.x[0]) as u64,
            "pthread_cond_init" => self.pthread.cond_init(cpu.x[0]) as u64,
            "pthread_cond_signal" => self.pthread.cond_signal(cpu.x[0]) as u64,
            "pthread_cond_broadcast" => self.pthread.cond_broadcast(cpu.x[0]) as u64,
            "pthread_cond_wait" => self.pthread.cond_wait(cpu.x[0], cpu.x[1]) as u64,
            "pthread_cond_destroy" => self.pthread.cond_destroy(cpu.x[0]) as u64,
            "sched_yield" | "usleep" | "nanosleep" => 0,

            // AAudio / OpenSL ES HLE
            "AAudio_createStreamBuilder" => {
                let out_ptr = cpu.x[0];
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, 0xAA00_0001);
                }
                0
            }
            "AAudioStreamBuilder_openStream" => {
                let stream_id = self.audio.create_stream(48_000, 2);
                let out_ptr = cpu.x[1];
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, stream_id);
                }
                0
            }
            "AAudioStream_requestStart" => self.audio.start_stream(cpu.x[0]) as i64 as u64,
            "AAudioStream_write" => {
                let stream_id = cpu.x[0];
                let buf_ptr = cpu.x[1];
                let frames = cpu.x[2];
                if buf_ptr != 0 && frames > 0 {
                    let byte_len = (frames as usize).saturating_mul(2).saturating_mul(2);
                    if byte_len <= 16 * 1024 * 1024 {
                        let mut raw = vec![0u8; byte_len];
                        if mem.read_bytes(buf_ptr, &mut raw).is_ok() {
                            let samples: Vec<i16> = raw
                                .chunks_exact(2)
                                .map(|c| i16::from_le_bytes([c[0], c[1]]))
                                .collect();
                            self.host_audio.write_pcm_i16(&samples, 2);
                        }
                    }
                }
                self.audio.write_frames(stream_id, frames) as u64
            }
            "AAudioStream_close" => self.audio.close_stream(cpu.x[0]) as u64,
            "slCreateEngine" => {
                let eng = self.audio.create_sl_engine();
                if cpu.x[0] != 0 {
                    let _ = mem.write_u64(cpu.x[0], eng);
                }
                0 // SL_RESULT_SUCCESS
            }

            // AInputQueue / AMotionEvent / AKeyEvent HLE
            "AInputQueue_getEvent" => {
                let out_ptr = cpu.x[1];
                match self.input.poll_event() {
                    Some(id) => {
                        if out_ptr != 0 {
                            let _ = mem.write_u64(out_ptr, id);
                        }
                        0
                    }
                    None => (-1i64) as u64,
                }
            }
            "AInputQueue_finishEvent" => {
                self.input.finish_event(cpu.x[1]);
                0
            }
            "AInputEvent_getType" => match self.input.get(cpu.x[0]) {
                Some(InputEvent::Key { .. }) => AINPUT_EVENT_TYPE_KEY as u64,
                Some(InputEvent::Motion { .. }) => AINPUT_EVENT_TYPE_MOTION as u64,
                None => 0,
            },
            "AMotionEvent_getAction" => match self.input.get(cpu.x[0]) {
                Some(InputEvent::Motion { action, .. }) => *action as i64 as u64,
                _ => 0,
            },
            "AMotionEvent_getX" => {
                let x = match self.input.get(cpu.x[0]) {
                    Some(InputEvent::Motion { x, .. }) => *x,
                    _ => 0.0,
                };
                cpu.v[0] = x.to_bits() as u128;
                x.to_bits() as u64
            }
            "AMotionEvent_getY" => {
                let y = match self.input.get(cpu.x[0]) {
                    Some(InputEvent::Motion { y, .. }) => *y,
                    _ => 0.0,
                };
                cpu.v[0] = y.to_bits() as u128;
                y.to_bits() as u64
            }
            "AKeyEvent_getKeyCode" => match self.input.get(cpu.x[0]) {
                Some(InputEvent::Key { keycode, .. }) => *keycode as i64 as u64,
                _ => 0,
            },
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
            "glBufferSubData" => {
                if let Some(a) = angle {
                    let target = cpu.x[0] as u32;
                    let offset = cpu.x[1] as isize;
                    let size = (cpu.x[2] as usize).min(64 * 1024 * 1024);
                    let data_ptr = cpu.x[3];
                    if data_ptr != 0 && size > 0 {
                        let mut buf = vec![0u8; size];
                        if mem.read_bytes(data_ptr, &mut buf).is_ok() {
                            a.gl_buffer_sub_data(target, offset, &buf);
                        }
                    }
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
            "glDrawArraysInstanced" => {
                if let Some(a) = angle {
                    a.gl_draw_arrays_instanced(
                        cpu.x[0] as u32,
                        cpu.x[1] as i32,
                        cpu.x[2] as i32,
                        cpu.x[3] as i32,
                    );
                }
                0
            }
            "glDrawElementsInstanced" => {
                if let Some(a) = angle {
                    a.gl_draw_elements_instanced(
                        cpu.x[0] as u32,
                        cpu.x[1] as i32,
                        cpu.x[2] as u32,
                        cpu.x[3] as usize,
                        cpu.x[4] as i32,
                    );
                }
                0
            }
            "glVertexAttribDivisor" => {
                if let Some(a) = angle {
                    a.gl_vertex_attrib_divisor(cpu.x[0] as u32, cpu.x[1] as u32);
                }
                0
            }
            "glBindBufferBase" => {
                if let Some(a) = angle {
                    a.gl_bind_buffer_base(cpu.x[0] as u32, cpu.x[1] as u32, cpu.x[2] as u32);
                }
                0
            }
            "glBindBufferRange" => {
                if let Some(a) = angle {
                    a.gl_bind_buffer_range(
                        cpu.x[0] as u32,
                        cpu.x[1] as u32,
                        cpu.x[2] as u32,
                        cpu.x[3] as isize,
                        cpu.x[4] as isize,
                    );
                }
                0
            }
            "glDispatchCompute" => {
                if let Some(a) = angle {
                    a.gl_dispatch_compute(cpu.x[0] as u32, cpu.x[1] as u32, cpu.x[2] as u32);
                }
                0
            }
            "glMemoryBarrier" => {
                if let Some(a) = angle {
                    a.gl_memory_barrier(cpu.x[0] as u32);
                }
                0
            }
            "glGetUniformBlockIndex" => {
                let name = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                angle
                    .map(|a| a.gl_get_uniform_block_index(cpu.x[0] as u32, &name) as u64)
                    .unwrap_or(u32::MAX as u64)
            }
            "glUniformBlockBinding" => {
                if let Some(a) = angle {
                    a.gl_uniform_block_binding(cpu.x[0] as u32, cpu.x[1] as u32, cpu.x[2] as u32);
                }
                0
            }
            "glDrawBuffers" => {
                if let Some(a) = angle {
                    let n = (cpu.x[0] as usize).min(16);
                    let ptr = cpu.x[1];
                    let bufs: Vec<u32> = (0..n)
                        .filter_map(|i| mem.read_u32(ptr + (i * 4) as u64).ok())
                        .collect();
                    a.gl_draw_buffers(&bufs);
                }
                0
            }
            "glTexStorage2D" => {
                if let Some(a) = angle {
                    a.gl_tex_storage_2d(
                        cpu.x[0] as u32,
                        cpu.x[1] as i32,
                        cpu.x[2] as u32,
                        cpu.x[3] as i32,
                        cpu.x[4] as i32,
                    );
                }
                0
            }
            "glCompressedTexImage2D" => {
                if let Some(a) = angle {
                    let (target, level, internal_fmt, w, h, border, img_sz) = (
                        cpu.x[0] as u32,
                        cpu.x[1] as i32,
                        cpu.x[2] as u32,
                        cpu.x[3] as i32,
                        cpu.x[4] as i32,
                        cpu.x[5] as i32,
                        (cpu.x[6] as usize).min(64 * 1024 * 1024),
                    );
                    let data_ptr = cpu.x[7];
                    let mut buf = vec![0u8; img_sz];
                    if data_ptr != 0 && img_sz > 0 {
                        let _ = mem.read_bytes(data_ptr, &mut buf);
                    }
                    if internal_fmt == 0x9274 && w > 0 && h > 0 {
                        if let Ok(rgba) =
                            crate::tex_transcode::transcode_etc2_rgb8_to_rgba8(&buf, w as u32, h as u32)
                        {
                            a.gl_tex_image_2d(target, level, 0x1908, w, h, border, 0x1908, 0x1401, Some(&rgba));
                        }
                    } else if internal_fmt == 0x93B0 && w > 0 && h > 0 {
                        if let Ok(rgba) = crate::tex_transcode::transcode_astc_ldr_to_rgba8(
                            &buf, w as u32, h as u32, 4, 4,
                        ) {
                            a.gl_tex_image_2d(target, level, 0x1908, w, h, border, 0x1908, 0x1401, Some(&rgba));
                        }
                    } else {
                        a.gl_compressed_tex_image_2d(target, level, internal_fmt, w, h, border, &buf);
                    }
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

            // libvulkan.so (host ICD bridge with synthetic fallback)
            "vkEnumerateInstanceVersion" => {
                let ver = self
                    .ensure_vk()
                    .map(|vk| vk.enumerate_instance_version())
                    .unwrap_or(1 << 22);
                if cpu.x[0] != 0 {
                    let _ = mem.write_u32(cpu.x[0], ver);
                }
                0
            }
            "vkCreateInstance" => {
                self.vk_instances += 1;
                let out_ptr = cpu.x[2];
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_instance("minidex-m8", 1 << 22)
                        .unwrap_or(0x1000 + self.vk_instances)
                } else {
                    0x1000 + self.vk_instances
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyInstance" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_instance(cpu.x[0]);
                }
                0
            }
            "vkEnumeratePhysicalDevices" => {
                let inst = cpu.x[0];
                let count_ptr = cpu.x[1];
                let devs_ptr = cpu.x[2];
                let devs = self
                    .ensure_vk()
                    .and_then(|vk| vk.enumerate_physical_devices(inst).ok())
                    .unwrap_or_default();
                if devs_ptr == 0 {
                    if count_ptr != 0 {
                        let _ = mem.write_u32(count_ptr, devs.len() as u32);
                    }
                } else if count_ptr != 0 {
                    let cap = mem.read_u32(count_ptr).unwrap_or(0) as usize;
                    let n = cap.min(devs.len());
                    for (i, &h) in devs.iter().take(n).enumerate() {
                        let _ = mem.write_u64(devs_ptr + (i * 8) as u64, h);
                    }
                    let _ = mem.write_u32(count_ptr, n as u32);
                }
                0
            }
            "vkGetPhysicalDeviceProperties" => {
                let phys = cpu.x[0];
                let out_ptr = cpu.x[1];
                if out_ptr != 0 {
                    if let Some(vk) = self.vk.as_ref() {
                        if let Ok(bytes) = vk.get_physical_device_properties_bytes(phys) {
                            let _ = mem.write_bytes(out_ptr, &bytes);
                        }
                    }
                }
                0
            }
            "vkGetPhysicalDeviceQueueFamilyProperties" => {
                let phys = cpu.x[0];
                let count_ptr = cpu.x[1];
                let props_ptr = cpu.x[2];
                let res = self
                    .ensure_vk()
                    .and_then(|vk| vk.get_queue_family_properties_bytes(phys).ok());
                let (count, bytes) = res.unwrap_or_else(|| {
                    let mut synth = vec![0u8; 24];
                    // queueFlags: GRAPHICS | COMPUTE | TRANSFER | SPARSE_BINDING = 0x0F
                    synth[0..4].copy_from_slice(&0x0Fu32.to_le_bytes());
                    // queueCount = 1
                    synth[4..8].copy_from_slice(&1u32.to_le_bytes());
                    (1, synth)
                });
                if props_ptr == 0 {
                    if count_ptr != 0 {
                        let _ = mem.write_u32(count_ptr, count);
                    }
                } else if count_ptr != 0 {
                    let cap = mem.read_u32(count_ptr).unwrap_or(0);
                    let n = cap.min(count);
                    let byte_n = (n as usize) * 24;
                    if byte_n > 0 && byte_n <= bytes.len() {
                        let _ = mem.write_bytes(props_ptr, &bytes[..byte_n]);
                    }
                    let _ = mem.write_u32(count_ptr, n);
                }
                0
            }
            "vkCreateDevice" => {
                let phys = cpu.x[0];
                let create_info_ptr = cpu.x[1];
                let out_ptr = cpu.x[3];
                let mut queue_family_index = 0u32;
                if create_info_ptr != 0 {
                    if let Ok(qci_ptr) = mem.read_u64(create_info_ptr + 24) {
                        if qci_ptr != 0 {
                            queue_family_index = mem.read_u32(qci_ptr + 20).unwrap_or(0);
                        }
                    }
                }
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_device(phys, queue_family_index)
                        .unwrap_or(0x3000 + self.vk_instances)
                } else {
                    0x3000 + self.vk_instances
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyDevice" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_device(cpu.x[0]);
                }
                0
            }
            "vkGetDeviceQueue" => {
                let dev = cpu.x[0];
                let family = cpu.x[1] as u32;
                let queue_index = cpu.x[2] as u32;
                let out_ptr = cpu.x[3];
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.get_device_queue(dev, family, queue_index)
                        .unwrap_or(0x4000 + ((family as u64) << 8) + queue_index as u64)
                } else {
                    0x4000 + ((family as u64) << 8) + queue_index as u64
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkCreateShaderModule" => {
                let dev = cpu.x[0];
                let create_info_ptr = cpu.x[1];
                let out_ptr = cpu.x[3];
                let mut spirv = Vec::new();
                if create_info_ptr != 0 {
                    let code_size = mem.read_u64(create_info_ptr + 24).unwrap_or(0) as usize;
                    let code_ptr = mem.read_u64(create_info_ptr + 32).unwrap_or(0);
                    if code_ptr != 0 && code_size >= 4 && code_size <= 16 * 1024 * 1024 {
                        let mut raw = vec![0u8; code_size & !3];
                        if mem.read_bytes(code_ptr, &mut raw).is_ok() {
                            spirv = raw
                                .chunks_exact(4)
                                .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                                .collect();
                        }
                    }
                }
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_shader_module(dev, &spirv)
                        .unwrap_or(0x5000 + self.call_count)
                } else {
                    0x5000 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyShaderModule" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_shader_module(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkCreateCommandPool" => {
                let dev = cpu.x[0];
                let ci_ptr = cpu.x[1];
                let out_ptr = cpu.x[3];
                let qfam = if ci_ptr != 0 {
                    mem.read_u32(ci_ptr + 20).unwrap_or(0)
                } else {
                    0
                };
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_command_pool(dev, qfam)
                        .unwrap_or(0x6000 + self.call_count)
                } else {
                    0x6000 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyCommandPool" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_command_pool(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkAllocateCommandBuffers" => {
                let dev = cpu.x[0];
                let ai_ptr = cpu.x[1];
                let out_ptr = cpu.x[2];
                let pool = if ai_ptr != 0 {
                    mem.read_u64(ai_ptr + 16).unwrap_or(0)
                } else {
                    0
                };
                let count = if ai_ptr != 0 {
                    mem.read_u32(ai_ptr + 28).unwrap_or(1).min(64)
                } else {
                    1
                };
                for i in 0..count {
                    let handle = if let Some(vk) = self.ensure_vk() {
                        vk.allocate_command_buffer(dev, pool)
                            .unwrap_or(0x7000 + self.call_count + i as u64)
                    } else {
                        0x7000 + self.call_count + i as u64
                    };
                    if out_ptr != 0 {
                        let _ = mem.write_u64(out_ptr + (i * 8) as u64, handle);
                    }
                }
                0
            }
            "vkBeginCommandBuffer" => {
                if let Some(vk) = self.vk.as_mut() {
                    let _ = vk.begin_command_buffer(cpu.x[0]);
                }
                0
            }
            "vkEndCommandBuffer" => {
                if let Some(vk) = self.vk.as_mut() {
                    let _ = vk.end_command_buffer(cpu.x[0]);
                }
                0
            }
            "vkQueueSubmit" => {
                let queue = cpu.x[0];
                let submit_count = cpu.x[1] as usize;
                let submits_ptr = cpu.x[2];
                let fence = if cpu.x[3] != 0 { Some(cpu.x[3]) } else { None };
                let cb = if submit_count > 0 && submits_ptr != 0 {
                    let cb_count = mem.read_u32(submits_ptr + 40).unwrap_or(0);
                    let cbs_ptr = mem.read_u64(submits_ptr + 48).unwrap_or(0);
                    if cb_count > 0 && cbs_ptr != 0 {
                        mem.read_u64(cbs_ptr).ok()
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(vk) = self.vk.as_mut() {
                    let _ = vk.queue_submit_empty(queue, cb, fence);
                }
                0
            }
            "vkQueueWaitIdle" => {
                if let Some(vk) = self.vk.as_ref() {
                    let _ = vk.queue_wait_idle(cpu.x[0]);
                }
                0
            }
            "vkCreateFence" => {
                let dev = cpu.x[0];
                let ci_ptr = cpu.x[1];
                let out_ptr = cpu.x[3];
                let signaled = if ci_ptr != 0 {
                    (mem.read_u32(ci_ptr + 16).unwrap_or(0) & 0x1) != 0
                } else {
                    false
                };
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_fence(dev, signaled)
                        .unwrap_or(0x8000 + self.call_count)
                } else {
                    0x8000 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyFence" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_fence(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkWaitForFences" => {
                let dev = cpu.x[0];
                let count = cpu.x[1] as usize;
                let fences_ptr = cpu.x[2];
                let timeout = cpu.x[4];
                if let Some(vk) = self.vk.as_ref() {
                    for i in 0..count.min(64) {
                        if let Ok(fh) = mem.read_u64(fences_ptr + (i * 8) as u64) {
                            let _ = vk.wait_for_fence(dev, fh, timeout);
                        }
                    }
                }
                0
            }
            "vkCreateBuffer" => {
                let dev = cpu.x[0];
                let ci_ptr = cpu.x[1];
                let out_ptr = cpu.x[3];
                let (size, usage) = if ci_ptr != 0 {
                    (
                        mem.read_u64(ci_ptr + 24).unwrap_or(256),
                        mem.read_u32(ci_ptr + 32).unwrap_or(0x80),
                    )
                } else {
                    (256, 0x80)
                };
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_buffer(dev, size, usage)
                        .unwrap_or(0x9000 + self.call_count)
                } else {
                    0x9000 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyBuffer" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_buffer(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkGetBufferMemoryRequirements" => {
                let dev = cpu.x[0];
                let buf = cpu.x[1];
                let out_ptr = cpu.x[2];
                let (size, align, type_bits) = self
                    .vk
                    .as_ref()
                    .and_then(|vk| vk.get_buffer_memory_requirements(dev, buf).ok())
                    .unwrap_or((256, 256, 0xFFFF));
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, size);
                    let _ = mem.write_u64(out_ptr + 8, align);
                    let _ = mem.write_u32(out_ptr + 16, type_bits);
                }
                0
            }
            "vkAllocateMemory" => {
                let dev = cpu.x[0];
                let ai_ptr = cpu.x[1];
                let out_ptr = cpu.x[3];
                let (size, mem_type) = if ai_ptr != 0 {
                    (
                        mem.read_u64(ai_ptr + 16).unwrap_or(256),
                        mem.read_u32(ai_ptr + 24).unwrap_or(0),
                    )
                } else {
                    (256, 0)
                };
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.allocate_memory(dev, size, mem_type)
                        .unwrap_or(0xA000 + self.call_count)
                } else {
                    0xA000 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkFreeMemory" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.free_memory(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkBindBufferMemory" => {
                if let Some(vk) = self.vk.as_mut() {
                    let _ = vk.bind_buffer_memory(cpu.x[0], cpu.x[1], cpu.x[2], cpu.x[3]);
                }
                0
            }
            "vkCreateImage" => {
                let dev = cpu.x[0];
                let ci_ptr = cpu.x[1];
                let out_ptr = cpu.x[3];
                let (format, w, h, usage) = if ci_ptr != 0 {
                    (
                        mem.read_u32(ci_ptr + 24).unwrap_or(37), // VK_FORMAT_R8G8B8A8_UNORM
                        mem.read_u32(ci_ptr + 28).unwrap_or(64),
                        mem.read_u32(ci_ptr + 32).unwrap_or(64),
                        mem.read_u32(ci_ptr + 52).unwrap_or(0x04), // SAMPLED
                    )
                } else {
                    (37, 64, 64, 0x04)
                };
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_image_2d(dev, w, h, format, usage)
                        .unwrap_or(0xC000 + self.call_count)
                } else {
                    0xC000 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyImage" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_image(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkCreateSampler" => {
                let dev = cpu.x[0];
                let out_ptr = cpu.x[3];
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_sampler(dev)
                        .unwrap_or(0xC100 + self.call_count)
                } else {
                    0xC100 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroySampler" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_sampler(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkCreateRenderPass" => {
                let dev = cpu.x[0];
                let out_ptr = cpu.x[3];
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_simple_render_pass(dev, 37)
                        .unwrap_or(0xC200 + self.call_count)
                } else {
                    0xC200 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyRenderPass" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_render_pass(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkCreateDescriptorSetLayout" => {
                let dev = cpu.x[0];
                let out_ptr = cpu.x[3];
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_descriptor_set_layout(dev)
                        .unwrap_or(0xC300 + self.call_count)
                } else {
                    0xC300 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyDescriptorSetLayout" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_descriptor_set_layout(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkCreatePipelineLayout" => {
                let dev = cpu.x[0];
                let ci_ptr = cpu.x[1];
                let out_ptr = cpu.x[3];
                let mut dsls = Vec::new();
                if ci_ptr != 0 {
                    let count = mem.read_u32(ci_ptr + 20).unwrap_or(0).min(16);
                    let arr_ptr = mem.read_u64(ci_ptr + 24).unwrap_or(0);
                    if arr_ptr != 0 {
                        for i in 0..count {
                            if let Ok(h) = mem.read_u64(arr_ptr + (i * 8) as u64) {
                                dsls.push(h);
                            }
                        }
                    }
                }
                let handle = if let Some(vk) = self.ensure_vk() {
                    vk.create_pipeline_layout(dev, &dsls)
                        .unwrap_or(0xC400 + self.call_count)
                } else {
                    0xC400 + self.call_count
                };
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, handle);
                }
                0
            }
            "vkDestroyPipelineLayout" => {
                if let Some(vk) = self.vk.as_mut() {
                    vk.destroy_pipeline_layout(cpu.x[0], cpu.x[1]);
                }
                0
            }
            "vkCmdDraw" => {
                if let Some(vk) = self.vk.as_ref() {
                    let _ = vk.cmd_draw(
                        cpu.x[0],
                        cpu.x[1] as u32,
                        cpu.x[2] as u32,
                        cpu.x[3] as u32,
                        cpu.x[4] as u32,
                    );
                }
                0
            }
            "vkCmdDrawIndexed" => {
                if let Some(vk) = self.vk.as_ref() {
                    let _ = vk.cmd_draw_indexed(
                        cpu.x[0],
                        cpu.x[1] as u32,
                        cpu.x[2] as u32,
                        cpu.x[3] as u32,
                        cpu.x[4] as i32,
                        cpu.x[5] as u32,
                    );
                }
                0
            }
            "vkCmdDispatch" => {
                if let Some(vk) = self.vk.as_ref() {
                    let _ = vk.cmd_dispatch(
                        cpu.x[0],
                        cpu.x[1] as u32,
                        cpu.x[2] as u32,
                        cpu.x[3] as u32,
                    );
                }
                0
            }
            "vkCreateSwapchainKHR" => {
                let out_ptr = cpu.x[3];
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, 0xD000 + self.call_count);
                }
                0
            }
            "vkAcquireNextImageKHR" => {
                let out_idx = cpu.x[5];
                if out_idx != 0 {
                    let _ = mem.write_u32(out_idx, 0);
                }
                0
            }
            "vkQueuePresentKHR" => 0,

            // AHardwareBuffer synthetic HLE stubs
            "AHardwareBuffer_allocate" => {
                let out_ptr = cpu.x[1];
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, 0xB000_0000 + self.call_count);
                }
                0
            }
            "AHardwareBuffer_release" => 0,

            // libmediandk.so (AMediaCodec / AMediaMuxer)
            "AMediaCodec_createDecoderByType" => {
                let mime = mem.read_cstr(cpu.x[0], 128).unwrap_or_default();
                self.media_codec.create_decoder(&mime)
            }
            "AMediaCodec_configure" => {
                self.media_codec.configure(cpu.x[0], 1280, 720) as i64 as u64
            }
            "AMediaCodec_start" => self.media_codec.start(cpu.x[0]) as i64 as u64,
            "AMediaCodec_stop" => self.media_codec.stop(cpu.x[0]) as i64 as u64,
            "AMediaCodec_delete" => {
                self.media_codec.delete(cpu.x[0]);
                0
            }
            "AMediaMuxer_new" => {
                let out = std::env::temp_dir().join(format!("minidex_muxer_{}.mp4", self.call_count));
                self.media_muxer.create(out)
            }
            "AMediaMuxer_addTrack" => {
                self.media_muxer.add_track(cpu.x[0], "video/avc", 1280, 720) as i64 as u64
            }
            "AMediaMuxer_start" => self.media_muxer.start(cpu.x[0]) as i64 as u64,
            "AMediaMuxer_stop" => match self.media_muxer.stop(cpu.x[0]) {
                Ok(_) => 0,
                Err(_) => (-1i64) as u64,
            },

            // libsqlite.so (clean-room pure-Rust SQLite-compatible table engine)
            "sqlite3_open" => {
                let path = mem.read_cstr(cpu.x[0], 512).unwrap_or_else(|_| ":memory:".to_string());
                let db_id = self.sqlite.open(&path);
                if cpu.x[1] != 0 {
                    let _ = mem.write_u64(cpu.x[1], db_id);
                }
                0 // SQLITE_OK
            }
            "sqlite3_exec" => {
                let db_id = cpu.x[0];
                let sql = mem.read_cstr(cpu.x[1], 16384).unwrap_or_default();
                match self.sqlite.exec(db_id, &sql) {
                    Ok(_) => 0, // SQLITE_OK
                    Err(e) => {
                        if cpu.x[4] != 0 {
                            let msg = e.to_string();
                            let va = mem.malloc_simple((msg.len() + 1) as u64);
                            if va != 0 {
                                let _ = mem.write_cstr(va, &msg);
                                let _ = mem.write_u64(cpu.x[4], va);
                            }
                        }
                        1 // SQLITE_ERROR
                    }
                }
            }
            "sqlite3_close" => self.sqlite.close(cpu.x[0]) as i64 as u64,

            // libandroid.so (ANativeWindow + ALooper + AConfiguration + ANativeActivity + AAssetManager)
            "ALooper_prepare" => self.looper.prepare(cpu.x[0] as i32),
            "ALooper_pollOnce" | "ALooper_pollAll" => {
                self.looper.poll_once(cpu.x[0] as i32) as i64 as u64
            }
            "ALooper_wake" => {
                self.looper.wake();
                0
            }
            "AConfiguration_new" => self.config.create_config(),
            "AConfiguration_getDensity" => self.config.get_density(cpu.x[0]) as i64 as u64,
            "AConfiguration_getSdkVersion" => self.config.get_sdk_version(cpu.x[0]) as i64 as u64,
            "AConfiguration_delete" => {
                self.config.delete_config(cpu.x[0]);
                0
            }
            "ANativeActivity_finish" => {
                self.activity.finish();
                0
            }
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
