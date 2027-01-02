// SPDX-License-Identifier: GPL-3.0-or-later
//! High-Level Emulation (HLE) thunk dispatcher for Android NDK shared libraries.
//! Routes EGL/GLES3 calls to real ANGLE (`AngleGles`) when active, falling back
//! to `HardwareGpu` (`wgpu`) for basic clear/draw/swap. Also serves `AAssetManager`.

use crate::android_shell::{ClipboardState, PackageManagerState, WebViewState};
use crate::angle_gles::AngleGles;
use crate::app_services::{ContentProviderRegistry, NotificationCenter, WorkManagerState};
use crate::app_store::AppStoreManager;
use crate::arm64_jit::Arm64CpuState;
use crate::audio_host::HostAudioOutput;
use crate::game_runtime::{AudioState, InputEvent, InputQueueState, PthreadState, AINPUT_EVENT_TYPE_KEY, AINPUT_EVENT_TYPE_MOTION};
use crate::gpu_hw::HardwareGpu;
use crate::jni_bridge::JniGuestState;
use crate::media_codec::{
    CodecBridge, MediaCodecState as MediaPipelineState, MediaMuxerState,
    SurfaceTextureState,
};
use crate::memory::GuestMemory;
use crate::native_activity::{ConfigState, LooperState, NativeActivityState};
use crate::net_http::{HttpClientState, PushMessageQueue};
use crate::sqlite_store::SqliteEngine;
use crate::thread_runtime::{
    FutexWaitResult, SharedGuestMemory as ThreadSharedGuestMemory, ThreadError, ThreadRuntime,
};
use crate::ui_canvas::ViewTree;
use crate::vulkan_hw::VulkanHostBridge;
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct OpenAsset {
    data: Vec<u8>,
    offset: usize,
    buf_va: Option<u64>,
}

struct AssetDir {
    entries: Vec<String>,
    cursor: usize,
}

#[derive(Default)]
struct WindowState {
    width: u32,
    height: u32,
    format: i32,
    frames_posted: u64,
    pixel_va: u64,
    pixel_size: usize,
    frame_rate: f32,
}

#[derive(Clone, Debug)]
enum FormatValue {
    Int(i64),
    Float(f32),
    Str(String),
    Buf { bytes: Vec<u8>, va: u64 },
}

#[derive(Default)]
struct MediaFormatState {
    values: Vec<(String, FormatValue)>,
}

const HLE_CODEC_BUFFER_CAP: usize = 256 * 1024;

struct MediaCodecState {
    mime: String,
    is_encoder: bool,
    format: Option<u64>,
    started: bool,
    input_va: Vec<u64>,
    output_va: Vec<u64>,
    output_cap: Vec<usize>,
    eos_pending: bool,
    eos_delivered: bool,
    input_dequeued: u64,
    bridge: CodecBridge,
}

impl MediaCodecState {
    fn new(mime: String, is_encoder: bool) -> Self {
        let bridge = CodecBridge::new(&mime, is_encoder);
        Self {
            mime,
            is_encoder,
            format: None,
            started: false,
            input_va: Vec::new(),
            output_va: Vec::new(),
            output_cap: Vec::new(),
            eos_pending: false,
            eos_delivered: false,
            input_dequeued: 0,
            bridge,
        }
    }

    fn slot_va(&mut self, is_input: bool, idx: usize, mem: &mut GuestMemory) -> u64 {
        let slots = if is_input {
            &mut self.input_va
        } else {
            &mut self.output_va
        };
        while slots.len() <= idx {
            slots.push(0);
        }
        if slots[idx] == 0 {
            slots[idx] = mem.malloc_simple(HLE_CODEC_BUFFER_CAP as u64);
        }
        slots[idx]
    }

    fn output_slot_va(&mut self, idx: usize, need: usize, mem: &mut GuestMemory) -> (u64, usize) {
        while self.output_va.len() <= idx {
            self.output_va.push(0);
            self.output_cap.push(0);
        }
        let current_cap = self.output_cap[idx];
        if self.output_va[idx] == 0 || current_cap < need {
            let cap = need.max(HLE_CODEC_BUFFER_CAP);
            self.output_va[idx] = mem.malloc_simple(cap as u64);
            self.output_cap[idx] = cap;
        }
        (self.output_va[idx], self.output_cap[idx])
    }
}

struct ThreadBridge {
    runtime: ThreadRuntime,
    authoritative_memory: bool,
}

fn read_timespec_guest(mem: &GuestMemory, va: u64) -> Option<Duration> {
    if va == 0 {
        return None;
    }
    let secs = mem.read_u64(va).ok()?;
    let nsecs = mem.read_u64(va + 8).ok()?;
    Some(
        Duration::from_secs(secs)
            .saturating_add(Duration::from_nanos(nsecs.min(999_999_999))),
    )
}

fn thread_join_error_code(err: &ThreadError) -> u64 {
    match err {
        ThreadError::InvalidThread(_) | ThreadError::Detached(_) => 3,
        _ => 22,
    }
}

/// Try to serve a thread/synchronisation symbol through the real
/// `ThreadRuntime`. `allow_spawn` gates `pthread_create`/`join`/`detach` so a
/// registry that only borrowed the runtime for sync tables never spawns guest
/// code against memory the runtime does not own.
fn handle_runtime_symbol(
    rt: &ThreadRuntime,
    authoritative: bool,
    allow_spawn: bool,
    symbol: &str,
    cpu: &mut Arm64CpuState,
    mem: Option<&mut GuestMemory>,
) -> Option<u64> {
    let tid = rt.current_tid().unwrap_or(1);
    let write_u64 = |target: u64, val: u64, mem: &mut Option<&mut GuestMemory>| {
        if target == 0 {
            return;
        }
        if authoritative {
            let _ = rt.memory().write_u64(target, val);
        } else if let Some(m) = mem.as_deref_mut() {
            let _ = m.write_u64(target, val);
        }
    };
    let read_timespec = |target: u64, mem: &Option<&mut GuestMemory>| -> Option<Duration> {
        if authoritative {
            rt.memory().with(|m| read_timespec_guest(m, target))
        } else {
            mem.as_deref().and_then(|m| read_timespec_guest(m, target))
        }
    };

    let ret = match symbol {
        "pthread_create" if allow_spawn => {
            let out_tid = cpu.x[0];
            let entry_va = cpu.x[2];
            let arg = cpu.x[3];
            let child = rt.spawn_guest(entry_va, arg);
            let mut mem = mem;
            write_u64(out_tid, child, &mut mem);
            0
        }
        "pthread_join" if allow_spawn => {
            let target = cpu.x[0];
            let retval_out = cpu.x[1];
            match rt.join(target) {
                Ok(rv) => {
                    let mut mem = mem;
                    write_u64(retval_out, rv, &mut mem);
                    0
                }
                Err(err) => thread_join_error_code(&err),
            }
        }
        "pthread_detach" if allow_spawn => match rt.detach(cpu.x[0]) {
            Ok(()) => 0,
            Err(_) => 3,
        },
        "pthread_self" => tid,
        "pthread_equal" => u64::from(cpu.x[0] == cpu.x[1]),
        "pthread_mutex_init" => {
            rt.mutexes().init(cpu.x[0]);
            0
        }
        "pthread_mutex_lock" => {
            rt.mutexes().lock(cpu.x[0], tid);
            0
        }
        "pthread_mutex_trylock" => {
            if rt.mutexes().try_lock(cpu.x[0], tid) {
                0
            } else {
                16
            }
        }
        "pthread_mutex_unlock" => u64::from(!rt.mutexes().unlock(cpu.x[0], tid)),
        "pthread_mutex_destroy" => {
            let _ = rt.mutexes().destroy(cpu.x[0]);
            0
        }
        "pthread_cond_init" => {
            rt.condvars().init(cpu.x[0]);
            0
        }
        "pthread_cond_destroy" => {
            let _ = rt.condvars().destroy(cpu.x[0]);
            0
        }
        "pthread_cond_signal" => {
            let _ = rt.condvars().signal(cpu.x[0]);
            0
        }
        "pthread_cond_broadcast" => {
            let _ = rt.condvars().broadcast(cpu.x[0]);
            0
        }
        "pthread_cond_wait" => match rt.condvars().wait(cpu.x[0], rt.mutexes(), cpu.x[1], tid) {
            Ok(()) => 0,
            Err(_) => 1,
        },
        "pthread_cond_timedwait" => {
            let timeout = read_timespec(cpu.x[2], &mem);
            match timeout {
                Some(d) => {
                    match rt
                        .condvars()
                        .wait_timeout(cpu.x[0], rt.mutexes(), cpu.x[1], tid, d)
                    {
                        Ok(true) => 0,
                        Ok(false) => 110,
                        Err(_) => 1,
                    }
                }
                None => match rt.condvars().wait(cpu.x[0], rt.mutexes(), cpu.x[1], tid) {
                    Ok(()) => 0,
                    Err(_) => 1,
                },
            }
        }
        "pthread_key_create" => {
            let key = rt.tls().key_create_with_destructor(cpu.x[1]);
            if cpu.x[0] != 0 {
                let mut mem = mem;
                let target = cpu.x[0];
                if authoritative {
                    let _ = rt.memory().write_u32(target, key);
                } else if let Some(m) = mem.as_deref_mut() {
                    let _ = m.write_u32(target, key);
                }
            }
            0
        }
        "pthread_key_delete" => {
            let _ = rt.tls().key_delete(cpu.x[0] as u32);
            0
        }
        "pthread_setspecific" => {
            if rt.tls().set_specific(tid, cpu.x[0] as u32, cpu.x[1]) {
                0
            } else {
                22
            }
        }
        "pthread_getspecific" => rt.tls().get_specific(tid, cpu.x[0] as u32),
        "sched_yield" => {
            std::thread::yield_now();
            0
        }
        "usleep" => {
            std::thread::sleep(Duration::from_micros(cpu.x[0].min(60_000_000)));
            0
        }
        "nanosleep" => {
            if let Some(d) = read_timespec(cpu.x[0], &mem) {
                std::thread::sleep(d.min(Duration::from_secs(60)));
            }
            0
        }
        "futex_wait" | "__futex_wait" | "guest_futex_wait" if authoritative => {
            let addr = cpu.x[0];
            let expected = cpu.x[1] as u32;
            let timeout_ms = cpu.x[2];
            let res = if timeout_ms == 0 || timeout_ms == u64::MAX {
                rt.futex().wait(rt.memory(), addr, expected)
            } else {
                rt.futex()
                    .wait_timeout(rt.memory(), addr, expected, Duration::from_millis(timeout_ms))
            };
            match res {
                Ok(FutexWaitResult::Woken) => 0,
                Ok(FutexWaitResult::Mismatch(_)) => 11,
                Ok(FutexWaitResult::TimedOut) => 110,
                Err(_) => 22,
            }
        }
        "futex_wake" | "__futex_wake" | "guest_futex_wake" if authoritative => {
            let count = if cpu.x[1] == 0 {
                usize::MAX
            } else {
                cpu.x[1].min(usize::MAX as u64) as usize
            };
            rt.futex().wake(cpu.x[0], count) as u64
        }
        _ => return None,
    };
    Some(ret)
}

#[derive(Default)]
struct MediaExtractorState {
    track: i64,
    selected: Option<u64>,
}

/// Safe guest-visible metadata for one loaded shared object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedModuleInfo {
    pub name: String,
    pub name_va: u64,
    pub base_va: u64,
    pub phdr_va: u64,
    pub phnum: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingPhdrCallback {
    pub callback: u64,
    pub data: u64,
    pub info_va: u64,
    pub info_size: u64,
}

#[derive(Debug, Clone)]
struct PhdrIterState {
    callback: u64,
    data: u64,
    info_va: u64,
    index: usize,
    finished: bool,
    result: u64,
}

pub const DL_PHDR_INFO_SIZE: u64 = 64;

fn write_dl_phdr_info(
    mem: &mut GuestMemory,
    info_va: u64,
    module: &LoadedModuleInfo,
    adds: u64,
    subs: u64,
) {
    let mut info = [0u8; DL_PHDR_INFO_SIZE as usize];
    info[0..8].copy_from_slice(&module.base_va.to_le_bytes());
    info[8..16].copy_from_slice(&module.name_va.to_le_bytes());
    info[16..24].copy_from_slice(&module.phdr_va.to_le_bytes());
    info[24..26].copy_from_slice(&module.phnum.to_le_bytes());
    info[32..40].copy_from_slice(&adds.to_le_bytes());
    info[40..48].copy_from_slice(&subs.to_le_bytes());
    let _ = mem.write_bytes(info_va, &info);
}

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
    pub media_codec: MediaPipelineState,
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
    pub pending_join: Option<(u64, u64)>,
    pub global_exports: HashMap<String, u64>,
    pub abort_message: String,
    pub min_log_priority: i32,
    dl_handles: HashMap<u64, String>,
    loaded_modules: Vec<LoadedModuleInfo>,
    phdr_iter: Option<PhdrIterState>,
    pub pending_phdr_callback: Option<PendingPhdrCallback>,
    next_dl_handle: u64,
    vk: Option<VulkanHostBridge>,
    vk_probed: bool,
    gl_string_cache: HashMap<u32, u64>,
    open_assets: HashMap<u64, OpenAsset>,
    next_asset_handle: u64,
    asset_dirs: HashMap<u64, AssetDir>,
    next_asset_dir_handle: u64,
    cached_strings: HashMap<String, u64>,
    errno: i32,
    errno_va: u64,
    clock_origin: Instant,
    tm_buf_va: u64,
    locale: String,
    localeconv_va: u64,
    window: WindowState,
    egl_display: u64,
    egl_context: u64,
    egl_surface: u64,
    media_formats: HashMap<u64, MediaFormatState>,
    next_media_format: u64,
    media_codecs: HashMap<u64, MediaCodecState>,
    next_media_codec: u64,
    media_extractors: HashMap<u64, MediaExtractorState>,
    next_media_extractor: u64,
    thread_bridge: Option<ThreadBridge>,
}

impl Default for HleRegistry {
    fn default() -> Self {
        Self::new()
    }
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
            media_codec: MediaPipelineState::new(),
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
            pending_join: None,
            global_exports: HashMap::new(),
            abort_message: String::new(),
            min_log_priority: 2,
            dl_handles: HashMap::new(),
            loaded_modules: Vec::new(),
            phdr_iter: None,
            pending_phdr_callback: None,
            next_dl_handle: 2,
            vk: None,
            vk_probed: false,
            gl_string_cache: HashMap::new(),
            open_assets: HashMap::new(),
            next_asset_handle: 1,
            asset_dirs: HashMap::new(),
            next_asset_dir_handle: 1,
            cached_strings: HashMap::new(),
            errno: 0,
            errno_va: 0,
            clock_origin: Instant::now(),
            tm_buf_va: 0,
            locale: "C".to_string(),
            localeconv_va: 0,
            window: WindowState::default(),
            egl_display: 0,
            egl_context: 0,
            egl_surface: 0,
            media_formats: HashMap::new(),
            next_media_format: 1,
            media_codecs: HashMap::new(),
            next_media_codec: 1,
            media_extractors: HashMap::new(),
            next_media_extractor: 1,
            thread_bridge: None,
        }
    }

    /// Attach a real OS-thread runtime for the pthread/synchronisation
    /// thunks. Synchronisation tables (mutex/condvar/TLS) are shared with the
    /// runtime; guest thread creation stays cooperative unless the runtime was
    /// also given the authoritative shared guest memory (see
    /// [`Self::with_shared_memory`] and [`Self::attach_shared_thread_runtime`]).
    pub fn attach_thread_runtime(&mut self, rt: ThreadRuntime) {
        self.thread_bridge = Some(ThreadBridge {
            runtime: rt,
            authoritative_memory: false,
        });
    }

    /// Attach a runtime whose [`ThreadSharedGuestMemory`] is the guest memory
    /// this registry dispatches against; pthread symbols can then spawn real
    /// OS threads.
    pub fn attach_shared_thread_runtime(&mut self, rt: ThreadRuntime) {
        self.thread_bridge = Some(ThreadBridge {
            runtime: rt,
            authoritative_memory: true,
        });
    }

    pub fn with_thread_runtime(rt: ThreadRuntime) -> Self {
        let mut reg = Self::new();
        reg.attach_thread_runtime(rt);
        reg
    }

    /// Build a registry backed by a runtime that owns `mem` as its
    /// `SharedGuestMemory`. Use [`Self::dispatch_threaded`] for guest calls.
    pub fn with_shared_memory(mem: ThreadSharedGuestMemory) -> Self {
        let rt = ThreadRuntime::from_memory(mem);
        let mut reg = Self::new();
        reg.attach_shared_thread_runtime(rt);
        reg
    }

    pub fn thread_runtime(&self) -> Option<&ThreadRuntime> {
        self.thread_bridge.as_ref().map(|b| &b.runtime)
    }

    pub fn thread_memory_shared(&self) -> bool {
        self.thread_bridge
            .as_ref()
            .map(|b| b.authoritative_memory)
            .unwrap_or(false)
    }

    pub fn detach_thread_runtime(&mut self) {
        self.thread_bridge = None;
    }

    /// Dispatch one symbol against the attached runtime's shared memory.
    /// Thread primitives (create/join/detach/mutex/condvar/TLS/futex) run on
    /// the real runtime, everything else locks the shared memory and falls
    /// back to the regular [`Self::dispatch`] path. Returns `false` when no
    /// runtime is attached.
    pub fn dispatch_threaded(&mut self, symbol: &str, cpu: &mut Arm64CpuState) -> bool {
        let Some(bridge) = self.thread_bridge.as_ref() else {
            return false;
        };
        let rt = bridge.runtime.clone();
        // Thread primitives are handled before taking the guest memory lock so
        // blocking calls (join / condvar / futex) never stall worker threads.
        if let Some(ret) = handle_runtime_symbol(&rt, true, true, symbol, cpu, None) {
            cpu.x[0] = ret;
            return true;
        }
        rt.memory().with_mut(|mem| {
            self.dispatch(symbol, cpu, mem, None, None);
        });
        true
    }

    fn set_errno(&mut self, mem: &mut GuestMemory, val: i32) {
        self.errno = val;
        if self.errno_va == 0 {
            self.errno_va = mem.malloc_simple(8);
        }
        if self.errno_va != 0 {
            let _ = mem.write_u32(self.errno_va, val as u32);
        }
    }

    fn errno_ptr(&mut self, mem: &mut GuestMemory) -> u64 {
        if self.errno_va == 0 {
            self.errno_va = mem.malloc_simple(8);
        }
        if self.errno_va != 0 {
            let _ = mem.write_u32(self.errno_va, self.errno as u32);
        }
        self.errno_va
    }

    pub fn current_errno(&self) -> i32 {
        self.errno
    }

    pub fn window_frames_posted(&self) -> u64 {
        self.window.frames_posted
    }

    fn guest_string(&mut self, mem: &mut GuestMemory, s: &str) -> u64 {
        if let Some(&va) = self.cached_strings.get(s) {
            return va;
        }
        let va = mem.malloc_simple((s.len() + 1) as u64);
        if va != 0 {
            let _ = mem.write_cstr(va, s);
            self.cached_strings.insert(s.to_string(), va);
        }
        va
    }

    fn alloc_string(&self, mem: &mut GuestMemory, s: &str) -> u64 {
        let va = mem.malloc_simple((s.len() + 1) as u64);
        if va != 0 {
            let _ = mem.write_cstr(va, s);
        }
        va
    }

    fn unix_now() -> (u64, u32) {
        let d = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        (d.as_secs(), d.subsec_nanos())
    }

    fn monotonic_now(&self) -> (u64, u32) {
        let d = self.clock_origin.elapsed();
        (d.as_secs() + 60, d.subsec_nanos())
    }

    fn write_timespec(&self, mem: &mut GuestMemory, va: u64, secs: u64, nsecs: u32) {
        if va == 0 {
            return;
        }
        let _ = mem.write_u64(va, secs);
        let _ = mem.write_u64(va + 8, nsecs as u64);
    }

    fn window_dims(&self, angle: Option<&AngleGles>, gpu: Option<&HardwareGpu>) -> (u32, u32) {
        if self.window.width > 0 && self.window.height > 0 {
            (self.window.width, self.window.height)
        } else if let Some(a) = angle {
            (a.width, a.height)
        } else if let Some(g) = gpu {
            (g.width, g.height)
        } else {
            (1280, 720)
        }
    }

    fn new_format(&mut self) -> u64 {
        let h = self.next_media_format;
        self.next_media_format += 1;
        self.media_formats.insert(h, MediaFormatState::default());
        h
    }

    fn format_set(&mut self, fmt: u64, key: &str, val: FormatValue) {
        if let Some(f) = self.media_formats.get_mut(&fmt) {
            if let Some(slot) = f.values.iter_mut().find(|(k, _)| k == key) {
                slot.1 = val;
            } else {
                f.values.push((key.to_string(), val));
            }
        }
    }

    fn format_get(&self, fmt: u64, key: &str) -> Option<FormatValue> {
        self.media_formats
            .get(&fmt)
            .and_then(|f| f.values.iter().find(|(k, _)| k == key))
            .map(|(_, v)| v.clone())
    }

    fn codec_output_format(&mut self, codec: u64) -> u64 {
        let existing = self.media_codecs.get(&codec).and_then(|c| c.format);
        if let Some(f) = existing {
            return f;
        }
        if self.media_codecs.contains_key(&codec) {
            let f = self.new_format();
            if let Some(c) = self.media_codecs.get_mut(&codec) {
                c.format = Some(f);
            }
            return f;
        }
        0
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

    /// Record loaded-object metadata used by `dl_iterate_phdr` and safe host inspection.
    pub fn register_loaded_module(
        &mut self,
        mem: &mut GuestMemory,
        name: &str,
        base_va: u64,
        phdr_va: u64,
        phnum: u16,
    ) {
        if let Some(existing) = self.loaded_modules.iter_mut().find(|m| m.name == name) {
            existing.base_va = base_va;
            existing.phdr_va = phdr_va;
            existing.phnum = phnum;
            return;
        }
        let name_va = if name.is_empty() {
            0
        } else {
            self.alloc_string(mem, name)
        };
        self.loaded_modules.push(LoadedModuleInfo {
            name: name.to_string(),
            name_va,
            base_va,
            phdr_va,
            phnum,
        });
    }

    /// Snapshot of loaded modules in load order, safe to read while the registry is borrowed.
    pub fn loaded_modules(&self) -> &[LoadedModuleInfo] {
        &self.loaded_modules
    }

    fn begin_dl_iterate_phdr(
        &mut self,
        mem: &mut GuestMemory,
        callback: u64,
        data: u64,
    ) -> u64 {
        if callback == 0
            || self.phdr_iter.is_some()
            || self.pending_phdr_callback.is_some()
            || self.loaded_modules.is_empty()
        {
            return 0;
        }
        let info_va = mem.malloc_simple(DL_PHDR_INFO_SIZE);
        if info_va == 0 {
            return 0;
        }
        let adds = self.loaded_modules.len() as u64;
        let module = self.loaded_modules[0].clone();
        write_dl_phdr_info(mem, info_va, &module, adds, 0);
        self.phdr_iter = Some(PhdrIterState {
            callback,
            data,
            info_va,
            index: 0,
            finished: false,
            result: 0,
        });
        self.pending_phdr_callback = Some(PendingPhdrCallback {
            callback,
            data,
            info_va,
            info_size: DL_PHDR_INFO_SIZE,
        });
        0
    }

    /// Advance the pending `dl_iterate_phdr` state after the guest callback returned `ret`.
    pub fn after_phdr_callback(
        &mut self,
        mem: &mut GuestMemory,
        ret: u64,
    ) -> Option<PendingPhdrCallback> {
        if self.phdr_iter.is_none() {
            return None;
        }
        if ret != 0 {
            if let Some(state) = self.phdr_iter.as_mut() {
                state.result = ret;
                state.finished = true;
            }
            self.pending_phdr_callback = None;
            return None;
        }
        let next = self.phdr_iter.as_ref().map(|s| s.index + 1).unwrap_or(0);
        if next >= self.loaded_modules.len() {
            if let Some(state) = self.phdr_iter.as_mut() {
                state.result = 0;
                state.finished = true;
            }
            self.pending_phdr_callback = None;
            return None;
        }
        let (callback, data, info_va) = {
            let state = self.phdr_iter.as_mut().expect("checked above");
            state.index = next;
            (state.callback, state.data, state.info_va)
        };
        let adds = self.loaded_modules.len() as u64;
        let module = self.loaded_modules[next].clone();
        write_dl_phdr_info(mem, info_va, &module, adds, 0);
        let pending = PendingPhdrCallback {
            callback,
            data,
            info_va,
            info_size: DL_PHDR_INFO_SIZE,
        };
        self.pending_phdr_callback = Some(pending);
        Some(pending)
    }

    /// Consume the final `dl_iterate_phdr` return value after callback enumeration ends.
    pub fn take_phdr_result(&mut self) -> u64 {
        self.pending_phdr_callback = None;
        match self.phdr_iter.take() {
            Some(state) if state.finished => state.result,
            Some(_) => 0,
            None => 0,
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
        if let Some(bridge) = self.thread_bridge.as_ref() {
            let rt = bridge.runtime.clone();
            let authoritative = bridge.authoritative_memory;
            if let Some(res) = handle_runtime_symbol(
                &rt,
                authoritative,
                authoritative,
                symbol,
                cpu,
                Some(&mut *mem),
            ) {
                cpu.x[0] = res;
                return;
            }
        }
        let ret: u64 = match symbol {
            // liblog.so
            "__android_log_write" => {
                let prio = cpu.x[0] as i32;
                let tag = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let msg = mem.read_cstr(cpu.x[2], 512).unwrap_or_default();
                self.android_logs.push((prio, tag, msg));
                0
            }
            "__android_log_print" => {
                let prio = cpu.x[0] as i32;
                let tag = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let fmt = mem.read_cstr(cpu.x[2], 1024).unwrap_or_default();
                let mut args = RegArgs::new(cpu, 3);
                let msg = format_log(&fmt, &mut args, mem);
                self.android_logs.push((prio, tag, msg));
                0
            }
            "__android_log_vprint" => {
                let prio = cpu.x[0] as i32;
                let tag = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let fmt = mem.read_cstr(cpu.x[2], 1024).unwrap_or_default();
                let mut args = VaArgs::new(mem, cpu.x[3]);
                let msg = format_log(&fmt, &mut args, mem);
                self.android_logs.push((prio, tag, msg));
                0
            }
            "__android_log_buf_write" => {
                let prio = cpu.x[1] as i32;
                let tag = mem.read_cstr(cpu.x[2], 128).unwrap_or_default();
                let msg = mem.read_cstr(cpu.x[3], 512).unwrap_or_default();
                self.android_logs.push((prio, tag, msg));
                0
            }
            "__android_log_buf_print" => {
                let prio = cpu.x[1] as i32;
                let tag = mem.read_cstr(cpu.x[2], 128).unwrap_or_default();
                let fmt = mem.read_cstr(cpu.x[3], 1024).unwrap_or_default();
                let mut args = RegArgs::new(cpu, 4);
                let msg = format_log(&fmt, &mut args, mem);
                self.android_logs.push((prio, tag, msg));
                0
            }
            "__android_log_assert" => {
                let tag = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let fmt = mem.read_cstr(cpu.x[2], 1024).unwrap_or_default();
                let mut args = RegArgs::new(cpu, 3);
                let msg = format_log(&fmt, &mut args, mem);
                self.abort_message = msg.clone();
                self.android_logs.push((7, tag, msg));
                0
            }
            "android_set_abort_message" => {
                self.abort_message = mem.read_cstr(cpu.x[0], 512).unwrap_or_default();
                0
            }
            "__android_log_is_loggable" => {
                let prio = cpu.x[0] as i32;
                let default_prio = cpu.x[2] as i32;
                let threshold = if default_prio < 0 {
                    self.min_log_priority
                } else {
                    default_prio
                };
                (prio >= threshold) as u64
            }
            "__android_log_is_loggable_len" => {
                let prio = cpu.x[0] as i32;
                let default_prio = cpu.x[3] as i32;
                let threshold = if default_prio < 0 {
                    self.min_log_priority
                } else {
                    default_prio
                };
                (prio >= threshold) as u64
            }
            "__android_log_set_minimum_priority" => {
                let old = self.min_log_priority;
                self.min_log_priority = cpu.x[0] as i32;
                old as i64 as u64
            }
            "__android_log_get_minimum_priority" => self.min_log_priority as i64 as u64,
            "__android_log_close" => 0,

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
            "dl_iterate_phdr" => {
                let callback = cpu.x[0];
                let data = cpu.x[1];
                self.begin_dl_iterate_phdr(mem, callback, data)
            }

            // bionic errno + networking libc thunks (offline/sane failure mapping)
            "__errno" | "__errno_location" => self.errno_ptr(mem),
            "strerror" => {
                let text = errno_text(cpu.x[0] as i32);
                self.guest_string(mem, text)
            }
            "strerror_r" => {
                let buf = cpu.x[1];
                let len = cpu.x[2] as usize;
                let text = errno_text(cpu.x[0] as i32);
                if buf != 0 && len > 0 {
                    let bytes = text.as_bytes();
                    let n = bytes.len().min(len - 1);
                    let _ = mem.write_bytes(buf, &bytes[..n]);
                    let _ = mem.write_u8(buf + n as u64, 0);
                }
                0
            }
            "htons" | "ntohs" => (cpu.x[0] as u16).swap_bytes() as u64,
            "htonl" | "ntohl" => (cpu.x[0] as u32).swap_bytes() as u64,
            "inet_addr" => {
                let s = mem.read_cstr(cpu.x[0], 64).unwrap_or_default();
                match parse_ipv4(&s) {
                    Some(ip) => u32::from_be_bytes(ip) as u64,
                    None => 0xFFFF_FFFF,
                }
            }
            "inet_pton" => {
                let af = cpu.x[0] as i32;
                if af != 2 {
                    self.set_errno(mem, 97);
                    (-1i64) as u64
                } else {
                    let s = mem.read_cstr(cpu.x[1], 64).unwrap_or_default();
                    match parse_ipv4(&s) {
                        Some(ip) => {
                            if cpu.x[2] != 0 {
                                let _ = mem.write_bytes(cpu.x[2], &ip);
                            }
                            1
                        }
                        None => 0,
                    }
                }
            }
            "inet_ntop" => {
                let af = cpu.x[0] as i32;
                let dst = cpu.x[2];
                let size = cpu.x[3] as usize;
                if af != 2 {
                    self.set_errno(mem, 97);
                    0
                } else {
                    let mut ip = [0u8; 4];
                    if cpu.x[1] == 0 || mem.read_bytes(cpu.x[1], &mut ip).is_err() {
                        self.set_errno(mem, 14);
                        0
                    } else {
                        let text = format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]);
                        if text.len() + 1 > size {
                            self.set_errno(mem, 28);
                            0
                        } else {
                            let _ = mem.write_cstr(dst, &text);
                            dst
                        }
                    }
                }
            }
            "socket" => {
                let domain = cpu.x[0] as i32;
                let err = if domain == 2 { 38 } else { 97 };
                self.set_errno(mem, err);
                (-1i64) as u64
            }
            "connect" | "bind" | "listen" | "accept" | "accept4" | "send" | "recv"
            | "sendto" | "recvfrom" | "getsockname" | "getpeername" | "setsockopt"
            | "getsockopt" | "shutdown" => {
                self.set_errno(mem, 9);
                (-1i64) as u64
            }
            "close" => 0,
            "poll" | "select" => 0,
            "getaddrinfo" => {
                let res = cpu.x[3];
                if res != 0 {
                    let _ = mem.write_u64(res, 0);
                }
                self.set_errno(mem, 101);
                (-2i64) as u64
            }
            "freeaddrinfo" => 0,
            "gai_strerror" => {
                let code = cpu.x[0] as i32;
                let text = match code {
                    -2 => "Name or service not known",
                    -3 => "Temporary failure in name resolution",
                    -4 => "Non-recoverable failure in name resolution",
                    -11 => "System error",
                    _ => "Unknown error",
                };
                self.guest_string(mem, text)
            }
            "gethostbyname" | "gethostbyname2" => {
                self.set_errno(mem, 2);
                0
            }
            "gethostbyname_r" | "gethostbyname2_r" => {
                let result_ptr = cpu.x[4];
                let herr_ptr = cpu.x[5];
                if result_ptr != 0 {
                    let _ = mem.write_u64(result_ptr, 0);
                }
                if herr_ptr != 0 {
                    let _ = mem.write_u32(herr_ptr, 1);
                }
                1
            }
            "getifaddrs" => {
                if cpu.x[0] != 0 {
                    let _ = mem.write_u64(cpu.x[0], 0);
                }
                self.set_errno(mem, 38);
                (-1i64) as u64
            }
            "freeifaddrs" => 0,
            "if_nametoindex" => {
                self.set_errno(mem, 19);
                0
            }
            "if_indextoname" => {
                self.set_errno(mem, 6);
                0
            }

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

            // clock / time / locale (libc)
            "clock_gettime" => {
                let clk = cpu.x[0] as i32;
                if !(0..=11).contains(&clk) {
                    self.set_errno(mem, 22);
                    (-1i64) as u64
                } else {
                    let (secs, nsecs) = match clk {
                        0 | 5 | 8 => Self::unix_now(),
                        6 => {
                            let (s, n) = Self::unix_now();
                            (s, n / 1_000_000 * 1_000_000)
                        }
                        _ => self.monotonic_now(),
                    };
                    self.write_timespec(mem, cpu.x[1], secs, nsecs);
                    0
                }
            }
            "clock_getres" => {
                let clk = cpu.x[0] as i32;
                let res = cpu.x[1];
                if !(0..=11).contains(&clk) {
                    self.set_errno(mem, 22);
                    (-1i64) as u64
                } else {
                    self.write_timespec(mem, res, 0, 1);
                    0
                }
            }
            "clock_nanosleep" | "nanosleep" | "usleep" => 0,
            "gettimeofday" => {
                let tv = cpu.x[0];
                let tz = cpu.x[1];
                let (secs, nsecs) = Self::unix_now();
                if tv != 0 {
                    let _ = mem.write_u64(tv, secs);
                    let _ = mem.write_u64(tv + 8, (nsecs / 1000) as u64);
                }
                if tz != 0 {
                    let _ = mem.write_bytes(tz, &[0u8; 8]);
                }
                0
            }
            "time" => {
                let (secs, _) = Self::unix_now();
                if cpu.x[0] != 0 {
                    let _ = mem.write_u64(cpu.x[0], secs);
                }
                secs
            }
            "clock" => self.clock_origin.elapsed().as_micros() as u64,
            "difftime" => {
                let d = (cpu.x[0] as i64 - cpu.x[1] as i64) as f64;
                cpu.v[0] = d.to_bits() as u128;
                d.to_bits()
            }
            "localtime" | "gmtime" => {
                let secs = mem.read_u64(cpu.x[0]).unwrap_or(0) as i64;
                let (f, _) = tm_fields_from_unix(secs);
                let zone = self.guest_string(mem, "UTC");
                if self.tm_buf_va == 0 {
                    self.tm_buf_va = mem.malloc_simple(64);
                }
                write_tm(mem, self.tm_buf_va, &f, 0, zone);
                self.tm_buf_va
            }
            "localtime_r" | "gmtime_r" => {
                let dst = cpu.x[1];
                if cpu.x[0] == 0 || dst == 0 {
                    0
                } else {
                    let secs = mem.read_u64(cpu.x[0]).unwrap_or(0) as i64;
                    let (f, _) = tm_fields_from_unix(secs);
                    let zone = self.guest_string(mem, "UTC");
                    write_tm(mem, dst, &f, 0, zone);
                    dst
                }
            }
            "mktime" | "timegm" => {
                let tm_va = cpu.x[0];
                match read_tm(mem, tm_va) {
                    Some((f, _)) => {
                        let epoch = unix_from_tm(&f);
                        let (mut nf, _) = tm_fields_from_unix(epoch);
                        nf[8] = f[8];
                        let zone = self.guest_string(mem, "UTC");
                        write_tm(mem, tm_va, &nf, 0, zone);
                        epoch as u64
                    }
                    None => (-1i64) as u64,
                }
            }
            "strftime" => {
                let dst = cpu.x[0];
                let max = cpu.x[1] as usize;
                let fmt = mem.read_cstr(cpu.x[2], 512).unwrap_or_default();
                let (f, _) = read_tm(mem, cpu.x[3]).unwrap_or(([0i32; 9], 0));
                let epoch = unix_from_tm(&f);
                let text = strftime_format(&fmt, &f, epoch);
                let bytes = text.as_bytes();
                if max == 0 || bytes.len() + 1 > max {
                    0
                } else {
                    let _ = mem.write_bytes(dst, bytes);
                    let _ = mem.write_u8(dst + bytes.len() as u64, 0);
                    bytes.len() as u64
                }
            }
            "setlocale" => {
                if cpu.x[1] == 0 {
                    let cur = self.locale.clone();
                    self.guest_string(mem, &cur)
                } else {
                    let name = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                    let chosen = if name.is_empty() {
                        "C".to_string()
                    } else {
                        name
                    };
                    self.locale = chosen.clone();
                    self.guest_string(mem, &chosen)
                }
            }
            "localeconv" => {
                if self.localeconv_va == 0 {
                    let va = mem.malloc_simple(128);
                    let _ = mem.write_bytes(va, &[0u8; 128]);
                    let dot = self.guest_string(mem, ".");
                    let empty = self.guest_string(mem, "");
                    let _ = mem.write_u64(va, dot);
                    let _ = mem.write_u64(va + 8, empty);
                    let _ = mem.write_u64(va + 16, empty);
                    for off in (24..96).step_by(8) {
                        let _ = mem.write_u64(va + off, empty);
                    }
                    let _ = mem.write_bytes(va + 104, &[127u8; 10]);
                    self.localeconv_va = va;
                }
                self.localeconv_va
            }
            "nl_langinfo" => {
                let item = cpu.x[0] as u32;
                let text = match item {
                    14 => "UTF-8",
                    0 => "POSIX",
                    1 => "ASCII",
                    _ => "",
                };
                self.guest_string(mem, text)
            }
            "tzset" => 0,

            // libEGL.so
            "eglGetDisplay" | "eglGetPlatformDisplay" | "eglGetPlatformDisplayEXT" => {
                if self.egl_display == 0 {
                    self.egl_display = 0xE6D0;
                }
                self.egl_display
            }
            "eglInitialize" => {
                let maj = cpu.x[1];
                let min = cpu.x[2];
                if maj != 0 {
                    let _ = mem.write_u32(maj, 1);
                }
                if min != 0 {
                    let _ = mem.write_u32(min, 5);
                }
                if self.egl_display == 0 {
                    self.egl_display = 0xE6D0;
                }
                1
            }
            "eglTerminate" | "eglSwapInterval" | "eglWaitClient" | "eglWaitGL"
            | "eglReleaseThread" | "eglSurfaceAttrib" => 1,
            "eglGetError" => 0x3000,
            "eglBindAPI" => 1,
            "eglQueryString" => {
                let name = cpu.x[1] as u32;
                let s = match name {
                    0x3053 => "MiniDeX",
                    0x3054 => "1.5 MiniDeX",
                    0x3055 => {
                        "EGL_KHR_image_base EGL_KHR_fence_sync EGL_ANDROID_presentation_time EGL_KHR_surfaceless_context"
                    }
                    0x308D => "OpenGL_ES",
                    _ => "",
                };
                if s.is_empty() {
                    0
                } else {
                    self.guest_string(mem, s)
                }
            }
            "eglChooseConfig" | "eglGetConfigs" => {
                let configs_ptr = cpu.x[2];
                let config_size = cpu.x[3] as usize;
                let num_config_ptr = cpu.x[4];
                if num_config_ptr != 0 {
                    let _ = mem.write_u32(num_config_ptr, 1);
                }
                if configs_ptr != 0 && config_size >= 1 {
                    let _ = mem.write_u64(configs_ptr, 0xE601);
                }
                1
            }
            "eglGetConfigAttrib" => {
                let attr = cpu.x[2] as u32;
                let value_ptr = cpu.x[3];
                let value: u32 = match attr {
                    0x3020 => 24,
                    0x3021 => 8,
                    0x3022 => 8,
                    0x3023 => 8,
                    0x3024 => 8,
                    0x3025 => 24,
                    0x3026 => 8,
                    0x3028 => 1,
                    0x3031 => 0,
                    0x3032 => 0,
                    0x3033 => 0x000C,
                    0x3040 => 0x0044,
                    0x3041 => 0x000F,
                    _ => 0,
                };
                if value_ptr != 0 {
                    let _ = mem.write_u32(value_ptr, value);
                }
                1
            }
            "eglCreateContext" => {
                self.egl_context = 0xE6C1;
                self.egl_context
            }
            "eglDestroyContext" => {
                if self.egl_context == cpu.x[1] {
                    self.egl_context = 0;
                }
                1
            }
            "eglCreateWindowSurface" | "eglCreatePbufferSurface" => {
                self.egl_surface = 0xE650;
                self.egl_surface
            }
            "eglDestroySurface" => {
                if self.egl_surface == cpu.x[1] {
                    self.egl_surface = 0;
                }
                1
            }
            "eglMakeCurrent" => {
                self.egl_context = cpu.x[3];
                self.egl_surface = cpu.x[1];
                if self.egl_display == 0 {
                    self.egl_display = cpu.x[0];
                }
                1
            }
            "eglGetCurrentContext" => self.egl_context,
            "eglGetCurrentSurface" => self.egl_surface,
            "eglGetCurrentDisplay" => self.egl_display,
            "eglQuerySurface" => {
                let attr = cpu.x[2] as u32;
                let value_ptr = cpu.x[3];
                let (w, h) = self.window_dims(angle.as_deref(), gpu.as_deref());
                let value: u32 = match attr {
                    0x3057 => w,
                    0x3056 => h,
                    0x3028 => 1,
                    _ => 0,
                };
                if value_ptr != 0 {
                    let _ = mem.write_u32(value_ptr, value);
                }
                1
            }
            "eglGetProcAddress" => {
                let name = mem.read_cstr(cpu.x[0], 256).unwrap_or_default();
                if name.starts_with("gl") || name.starts_with("egl") || name.starts_with("__egl") {
                    mem.allocate_hle_slot(&name).unwrap_or(0)
                } else {
                    0
                }
            }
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
            "sched_yield" => 0,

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

            // AAudio extended stream/builder surface
            "AAudioStreamBuilder_setDeviceId"
            | "AAudioStreamBuilder_setSampleRate"
            | "AAudioStreamBuilder_setChannelCount"
            | "AAudioStreamBuilder_setFormat"
            | "AAudioStreamBuilder_setBufferCapacityInFrames"
            | "AAudioStreamBuilder_setBufferSizeInFrames"
            | "AAudioStreamBuilder_setFramesPerDataCallback"
            | "AAudioStreamBuilder_setDataCallback"
            | "AAudioStreamBuilder_setErrorCallback"
            | "AAudioStreamBuilder_setDirection"
            | "AAudioStreamBuilder_setSharingMode"
            | "AAudioStreamBuilder_setPerformanceMode"
            | "AAudioStreamBuilder_setUsage"
            | "AAudioStreamBuilder_setContentType"
            | "AAudioStreamBuilder_setSessionId"
            | "AAudioStreamBuilder_setPackageName"
            | "AAudioStreamBuilder_setAttributionTag"
            | "AAudioStreamBuilder_setPrivacySensitive"
            | "AAudioStreamBuilder_setChannelConversionAllowed"
            | "AAudioStreamBuilder_setFormatConversionAllowed"
            | "AAudioStreamBuilder_setSampleRateConversionQuality"
            | "AAudioStreamBuilder_setSpatializationBehavior"
            | "AAudioStreamBuilder_setIsContentSpatialized"
            | "AAudioStreamBuilder_delete" => 0,
            "AAudioStream_read" => {
                let id = cpu.x[0];
                let buf = cpu.x[1];
                let frames = cpu.x[2] as usize;
                match self.audio.streams.get(&id) {
                    Some(s) => {
                        let byte_len = frames
                            .saturating_mul(s.channels as usize)
                            .saturating_mul(2)
                            .min(16 * 1024 * 1024);
                        if buf != 0 && byte_len > 0 {
                            let _ = mem.write_bytes(buf, &vec![0u8; byte_len]);
                        }
                        frames as u64
                    }
                    None => (-899i64) as u64,
                }
            }
            "AAudioStream_requestPause" | "AAudioStream_requestFlush" => {
                if self.audio.streams.contains_key(&cpu.x[0]) {
                    0
                } else {
                    (-899i64) as u64
                }
            }
            "AAudioStream_requestStop" => match self.audio.streams.get_mut(&cpu.x[0]) {
                Some(s) => {
                    s.started = false;
                    0
                }
                None => (-899i64) as u64,
            },
            "AAudioStream_waitForStateChange" => {
                let id = cpu.x[0];
                let next_ptr = cpu.x[2];
                match self.audio.streams.get(&id) {
                    Some(s) => {
                        if next_ptr != 0 {
                            let _ = mem.write_u32(next_ptr, if s.started { 3 } else { 1 });
                        }
                        0
                    }
                    None => (-899i64) as u64,
                }
            }
            "AAudioStream_getState" => match self.audio.streams.get(&cpu.x[0]) {
                Some(s) => {
                    if s.started {
                        3
                    } else {
                        1
                    }
                }
                None => 0,
            },
            "AAudioStream_getFramesWritten" => match self.audio.streams.get(&cpu.x[0]) {
                Some(s) => s.frames_written,
                None => 0,
            },
            "AAudioStream_getFramesRead" => 0,
            "AAudioStream_getSampleRate" => match self.audio.streams.get(&cpu.x[0]) {
                Some(s) => s.sample_rate as u64,
                None => 0,
            },
            "AAudioStream_getChannelCount" => match self.audio.streams.get(&cpu.x[0]) {
                Some(s) => s.channels as u64,
                None => 0,
            },
            "AAudioStream_getFormat" => 1,
            "AAudioStream_getBufferSizeInFrames" | "AAudioStream_getBufferCapacityInFrames" => 1024,
            "AAudioStream_getXRunCount" => 0,
            "AAudioStream_isMMapUsed" => 0,
            "AAudioStream_getPerformanceMode" => 12,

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
                    a.gl_compressed_tex_image_2d(target, level, internal_fmt, w, h, border, &buf);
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

            // AHardwareBuffer synthetic HLE stubs
            "AHardwareBuffer_allocate" => {
                let out_ptr = cpu.x[1];
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, 0xB000_0000 + self.call_count);
                }
                0
            }
            "AHardwareBuffer_release" => 0,

            // libmediandk.so (AMediaMuxer)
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
            "sqlite3_libversion" => {
                let v = crate::tls_sqlite::sqlite_version().to_string();
                self.guest_string(mem, &v)
            }
            "sqlite3_libversion_number" => crate::tls_sqlite::sqlite_version_number() as i64 as u64,
            "sqlite3_free" => 0,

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
            "ANativeWindow_fromSurface" | "ANativeWindow_fromSurfaceTexture" => 0x4E57_0001,
            "ANativeWindow_acquire" | "ANativeWindow_release" => 0,
            "ANativeWindow_toSurface" => 0,
            "ANativeWindow_getWidth" => {
                let (w, _) = self.window_dims(angle.as_deref(), gpu.as_deref());
                w as u64
            }
            "ANativeWindow_getHeight" => {
                let (_, h) = self.window_dims(angle.as_deref(), gpu.as_deref());
                h as u64
            }
            "ANativeWindow_getFormat" => {
                if self.window.format != 0 {
                    self.window.format as u64
                } else {
                    1
                }
            }
            "ANativeWindow_setBuffersGeometry" => {
                let w = cpu.x[1] as i32;
                let h = cpu.x[2] as i32;
                let fmt = cpu.x[3] as i32;
                if w > 0 {
                    self.window.width = w as u32;
                }
                if h > 0 {
                    self.window.height = h as u32;
                }
                if fmt != 0 {
                    self.window.format = fmt;
                }
                0
            }
            "ANativeWindow_lock" => {
                let out_ptr = cpu.x[1];
                if out_ptr == 0 {
                    (-1i64) as u64
                } else {
                    let (w, h) = self.window_dims(angle.as_deref(), gpu.as_deref());
                    let need = (w as usize)
                        .saturating_mul(h as usize)
                        .saturating_mul(4);
                    if self.window.pixel_size != need || self.window.pixel_va == 0 {
                        self.window.pixel_va = mem.malloc_simple(need.max(1) as u64);
                        self.window.pixel_size = need;
                    }
                    let mut buf = [0u8; 72];
                    buf[0..4].copy_from_slice(&(w as i32).to_le_bytes());
                    buf[4..8].copy_from_slice(&(h as i32).to_le_bytes());
                    buf[8..12].copy_from_slice(&(w as i32).to_le_bytes());
                    buf[12..16].copy_from_slice(&(self.window.format.max(1)).to_le_bytes());
                    buf[16..24].copy_from_slice(&self.window.pixel_va.to_le_bytes());
                    let _ = mem.write_bytes(out_ptr, &buf);
                    0
                }
            }
            "ANativeWindow_unlockAndPost" => {
                self.window.frames_posted += 1;
                0
            }
            "ANativeWindow_setBuffersTransform"
            | "ANativeWindow_setBuffersDataSpace"
            | "ANativeWindow_setFrameRateWithChangeStrategy" => 0,
            "ANativeWindow_setFrameRate" => {
                self.window.frame_rate = f32::from_bits(cpu.v[0] as u32);
                0
            }
            "AAssetManager_fromJava" => 0xAA01,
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
                            buf_va: None,
                        },
                    );
                    handle
                } else {
                    self.set_errno(mem, 2);
                    0
                }
            }
            "AAssetManager_openDir" => {
                let dir_raw = mem.read_cstr(cpu.x[1], 512).unwrap_or_default();
                let prefix = dir_raw.trim_matches('/').to_string();
                let mut entries: Vec<String> = self
                    .assets
                    .keys()
                    .filter_map(|k| {
                        let norm = k.trim_start_matches('/');
                        if prefix.is_empty() {
                            Some(norm.to_string())
                        } else {
                            let head = format!("{prefix}/");
                            norm.strip_prefix(head.as_str()).map(|rest| rest.to_string())
                        }
                    })
                    .collect();
                entries.sort();
                let handle = self.next_asset_dir_handle;
                self.next_asset_dir_handle += 1;
                self.asset_dirs.insert(handle, AssetDir { entries, cursor: 0 });
                handle
            }
            "AAssetDir_getNextFileName" => {
                let handle = cpu.x[0];
                let next = self.asset_dirs.get_mut(&handle).and_then(|d| {
                    let e = d.entries.get(d.cursor).cloned();
                    if e.is_some() {
                        d.cursor += 1;
                    }
                    e
                });
                match next {
                    Some(name) => self.alloc_string(mem, &name),
                    None => 0,
                }
            }
            "AAssetDir_rewind" => {
                if let Some(d) = self.asset_dirs.get_mut(&cpu.x[0]) {
                    d.cursor = 0;
                }
                0
            }
            "AAssetDir_close" => {
                self.asset_dirs.remove(&cpu.x[0]);
                0
            }
            "AAsset_getLength" | "AAsset_getLength64" => self
                .open_assets
                .get(&cpu.x[0])
                .map(|a| a.data.len() as u64)
                .unwrap_or(0),
            "AAsset_getRemainingLength" | "AAsset_getRemainingLength64" => self
                .open_assets
                .get(&cpu.x[0])
                .map(|a| a.data.len().saturating_sub(a.offset) as u64)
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
            "AAsset_seek" | "AAsset_seek64" => {
                let handle = cpu.x[0];
                let offset = cpu.x[1] as i64;
                let whence = cpu.x[2] as i32;
                if let Some(asset) = self.open_assets.get_mut(&handle) {
                    let len = asset.data.len() as i64;
                    let base = match whence {
                        1 => asset.offset as i64,
                        2 => len,
                        _ => 0,
                    };
                    let target = base.saturating_add(offset);
                    if target < 0 || target > len {
                        (-1i64) as u64
                    } else {
                        asset.offset = target as usize;
                        target as u64
                    }
                } else {
                    (-1i64) as u64
                }
            }
            "AAsset_getBuffer" => {
                let handle = cpu.x[0];
                let needs_copy = match self.open_assets.get(&handle) {
                    Some(a) => {
                        if a.buf_va.is_some() {
                            None
                        } else {
                            Some(a.data.clone())
                        }
                    }
                    None => None,
                };
                if let Some(bytes) = needs_copy {
                    let va = mem.malloc_simple(bytes.len().max(1) as u64);
                    if va != 0 {
                        let _ = mem.write_bytes(va, &bytes);
                        if let Some(a) = self.open_assets.get_mut(&handle) {
                            a.buf_va = Some(va);
                        }
                    }
                    va
                } else {
                    self.open_assets
                        .get(&handle)
                        .and_then(|a| a.buf_va)
                        .unwrap_or(0)
                }
            }
            "AAsset_isAllocated" => (self.open_assets.contains_key(&cpu.x[0])) as u64,
            "AAsset_isCompressed" => 0,
            "AAsset_openFileDescriptor" | "AAsset_openFileDescriptor64" => {
                self.set_errno(mem, 38);
                (-1i64) as u64
            }
            "AAsset_close" => {
                self.open_assets.remove(&cpu.x[0]);
                0
            }

            // AMediaFormat / AMediaCodec / AMediaExtractor stubs
            "AMediaFormat_new" => self.new_format(),
            "AMediaFormat_delete" => {
                self.media_formats.remove(&cpu.x[0]);
                0
            }
            "AMediaFormat_setInt32" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                self.format_set(cpu.x[0], &key, FormatValue::Int(cpu.x[2] as i32 as i64));
                0
            }
            "AMediaFormat_setInt64" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                self.format_set(cpu.x[0], &key, FormatValue::Int(cpu.x[2] as i64));
                0
            }
            "AMediaFormat_setFloat" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let val = f32::from_bits(cpu.v[0] as u32);
                self.format_set(cpu.x[0], &key, FormatValue::Float(val));
                0
            }
            "AMediaFormat_setString" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let val = mem.read_cstr(cpu.x[2], 1024).unwrap_or_default();
                self.format_set(cpu.x[0], &key, FormatValue::Str(val));
                0
            }
            "AMediaFormat_setBuffer" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let ptr = cpu.x[2];
                let size = (cpu.x[3] as usize).min(64 * 1024 * 1024);
                let mut bytes = vec![0u8; size];
                if ptr != 0 && size > 0 {
                    let _ = mem.read_bytes(ptr, &mut bytes);
                }
                let va = if size > 0 {
                    let v = mem.malloc_simple(size as u64);
                    let _ = mem.write_bytes(v, &bytes);
                    v
                } else {
                    0
                };
                self.format_set(
                    cpu.x[0],
                    &key,
                    FormatValue::Buf { bytes, va },
                );
                0
            }
            "AMediaFormat_getInt32" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                match self.format_get(cpu.x[0], &key) {
                    Some(FormatValue::Int(v)) => {
                        if cpu.x[2] != 0 {
                            let _ = mem.write_u32(cpu.x[2], v as u32);
                        }
                        1
                    }
                    _ => 0,
                }
            }
            "AMediaFormat_getInt64" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                match self.format_get(cpu.x[0], &key) {
                    Some(FormatValue::Int(v)) => {
                        if cpu.x[2] != 0 {
                            let _ = mem.write_u64(cpu.x[2], v as u64);
                        }
                        1
                    }
                    _ => 0,
                }
            }
            "AMediaFormat_getFloat" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                match self.format_get(cpu.x[0], &key) {
                    Some(FormatValue::Float(v)) => {
                        if cpu.x[2] != 0 {
                            let _ = mem.write_u32(cpu.x[2], v.to_bits());
                        }
                        1
                    }
                    _ => 0,
                }
            }
            "AMediaFormat_getString" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let out_ptr = cpu.x[2];
                match self.format_get(cpu.x[0], &key) {
                    Some(FormatValue::Str(s)) => {
                        let va = self.alloc_string(mem, &s);
                        if out_ptr != 0 {
                            let _ = mem.write_u64(out_ptr, va);
                        }
                        1
                    }
                    _ => 0,
                }
            }
            "AMediaFormat_getBuffer" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let data_out = cpu.x[2];
                let size_out = cpu.x[3];
                match self.format_get(cpu.x[0], &key) {
                    Some(FormatValue::Buf { bytes, va }) => {
                        if data_out != 0 {
                            let _ = mem.write_u64(data_out, va);
                        }
                        if size_out != 0 {
                            let _ = mem.write_u64(size_out, bytes.len() as u64);
                        }
                        1
                    }
                    _ => 0,
                }
            }
            "AMediaFormat_containsKey" => {
                let key = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                self.format_get(cpu.x[0], &key).is_some() as u64
            }
            "AMediaFormat_toString" => {
                let text = match self.media_formats.get(&cpu.x[0]) {
                    Some(f) => f
                        .values
                        .iter()
                        .map(|(k, v)| match v {
                            FormatValue::Int(i) => format!("{k}={i}"),
                            FormatValue::Float(x) => format!("{k}={x}"),
                            FormatValue::Str(s) => format!("{k}={s}"),
                            FormatValue::Buf { bytes, .. } => {
                                format!("{k}=<{} bytes>", bytes.len())
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                    None => String::new(),
                };
                self.alloc_string(mem, &text)
            }
            "AMediaCodec_createDecoderByType" | "AMediaCodec_createEncoderByType" => {
                let mime = mem.read_cstr(cpu.x[0], 128).unwrap_or_default();
                if mime.is_empty() {
                    0
                } else {
                    let h = self.next_media_codec;
                    self.next_media_codec += 1;
                    let is_encoder = symbol == "AMediaCodec_createEncoderByType";
                    self.media_codecs
                        .insert(h, MediaCodecState::new(mime, is_encoder));
                    h
                }
            }
            "AMediaCodec_delete" | "AMediaCodec_release" => {
                self.media_codecs.remove(&cpu.x[0]);
                0
            }
            "AMediaCodec_configure" => {
                let codec = cpu.x[0];
                let fmt = cpu.x[1];
                let flags = cpu.x[4] as u32;
                let width = match self.format_get(fmt, "width") {
                    Some(FormatValue::Int(v)) if v > 0 => v.min(16_384) as u32,
                    _ => 0,
                };
                let height = match self.format_get(fmt, "height") {
                    Some(FormatValue::Int(v)) if v > 0 => v.min(16_384) as u32,
                    _ => 0,
                };
                let bitrate = match self.format_get(fmt, "bitrate") {
                    Some(FormatValue::Int(v)) if v > 0 => Some(v.min(u32::MAX as i64) as u32),
                    _ => None,
                };
                let frame_rate = match self.format_get(fmt, "frame-rate") {
                    Some(FormatValue::Float(f)) if f > 0.0 => Some(f),
                    _ => None,
                };
                match self.media_codecs.get_mut(&codec) {
                    Some(c) => {
                        if fmt != 0 {
                            c.format = Some(fmt);
                        }
                        if (flags & 1) != 0 && !c.is_encoder {
                            let mime = c.mime.clone();
                            c.is_encoder = true;
                            c.bridge = CodecBridge::new(&mime, true);
                        }
                        c.bridge.configure(width, height, bitrate, frame_rate);
                        0
                    }
                    None => (-10004i64) as u64,
                }
            }
            "AMediaCodec_start" => match self.media_codecs.get_mut(&cpu.x[0]) {
                Some(c) => {
                    c.started = true;
                    c.eos_pending = false;
                    c.eos_delivered = false;
                    c.bridge.start();
                    0
                }
                None => (-10004i64) as u64,
            },
            "AMediaCodec_stop" => match self.media_codecs.get_mut(&cpu.x[0]) {
                Some(c) => {
                    c.started = false;
                    c.bridge.stop();
                    0
                }
                None => (-10004i64) as u64,
            },
            "AMediaCodec_flush" => match self.media_codecs.get_mut(&cpu.x[0]) {
                Some(c) => {
                    c.eos_pending = false;
                    c.eos_delivered = false;
                    c.bridge.reset();
                    0
                }
                None => (-10004i64) as u64,
            },
            "AMediaCodec_getName" => match self.media_codecs.get(&cpu.x[0]) {
                Some(c) => {
                    let mime = c.mime.clone();
                    self.guest_string(mem, &mime)
                }
                None => 0,
            },
            "AMediaCodec_getInputBuffer" | "AMediaCodec_getOutputBuffer" => {
                let codec = cpu.x[0];
                let idx = cpu.x[1] as usize;
                let out_size = cpu.x[2];
                let is_input = symbol == "AMediaCodec_getInputBuffer";
                if idx >= 16 {
                    0
                } else {
                    match self.media_codecs.get_mut(&codec) {
                        Some(c) => {
                            let (va, cap) = if is_input {
                                (c.slot_va(true, idx, mem), HLE_CODEC_BUFFER_CAP)
                            } else {
                                c.output_slot_va(idx, 0, mem)
                            };
                            if out_size != 0 {
                                let _ = mem.write_u64(out_size, cap as u64);
                            }
                            va
                        }
                        None => 0,
                    }
                }
            }
            "AMediaCodec_dequeueInputBuffer" => match self.media_codecs.get_mut(&cpu.x[0]) {
                Some(c) if c.started => {
                    let idx = c.input_dequeued % 4;
                    c.input_dequeued += 1;
                    idx
                }
                _ => (-1i64) as u64,
            },
            "AMediaCodec_queueInputBuffer" | "AMediaCodec_queueSecureInputBuffer" => {
                let codec = cpu.x[0];
                let idx = cpu.x[1] as usize;
                let offset = cpu.x[2] as usize;
                let size = cpu.x[3] as usize;
                let pts_us = cpu.x[4] as i64;
                let flags = cpu.x[5] as u32;
                let mut payload = Vec::new();
                if size > 0 && size <= HLE_CODEC_BUFFER_CAP {
                    if let Some(c) = self.media_codecs.get(&codec) {
                        if let Some(&va) = c.input_va.get(idx) {
                            if va != 0 && offset.saturating_add(size) <= HLE_CODEC_BUFFER_CAP {
                                payload = vec![0u8; size];
                                let _ = mem.read_bytes(va + offset as u64, &mut payload);
                            }
                        }
                    }
                }
                match self.media_codecs.get_mut(&codec) {
                    Some(c) => {
                        if !payload.is_empty() {
                            c.bridge.queue_input(&payload, pts_us);
                        }
                        if (flags & 4) != 0 {
                            c.eos_pending = true;
                            c.bridge.signal_eos();
                        }
                        0
                    }
                    None => (-10004i64) as u64,
                }
            }
            "AMediaCodec_dequeueOutputBuffer" => {
                let codec = cpu.x[0];
                let info_ptr = cpu.x[1];
                let sample = self
                    .media_codecs
                    .get_mut(&codec)
                    .and_then(|c| c.bridge.next_output());
                if let Some(sample) = sample {
                    let idx = 0usize;
                    let (va, _cap) = match self.media_codecs.get_mut(&codec) {
                        Some(c) => c.output_slot_va(idx, sample.data.len(), mem),
                        None => (0, 0),
                    };
                    if va != 0 && !sample.data.is_empty() {
                        let _ = mem.write_bytes(va, &sample.data);
                    }
                    if info_ptr != 0 {
                        let mut info = [0u8; 24];
                        info[0..4].copy_from_slice(&0i32.to_le_bytes());
                        info[4..8].copy_from_slice(&(sample.data.len() as i32).to_le_bytes());
                        info[8..16].copy_from_slice(&sample.pts_us.to_le_bytes());
                        let flags: u32 = u32::from(sample.keyframe);
                        info[16..20].copy_from_slice(&flags.to_le_bytes());
                        let _ = mem.write_bytes(info_ptr, &info);
                    }
                    idx as u64
                } else {
                    match self.media_codecs.get_mut(&codec) {
                        Some(c) => {
                            if c.eos_pending && !c.eos_delivered {
                                c.eos_delivered = true;
                                if info_ptr != 0 {
                                    let mut info = [0u8; 24];
                                    info[16..20].copy_from_slice(&4u32.to_le_bytes());
                                    let _ = mem.write_bytes(info_ptr, &info);
                                }
                                0
                            } else {
                                (-1i64) as u64
                            }
                        }
                        None => (-10004i64) as u64,
                    }
                }
            }
            "AMediaCodec_getOutputFormat" => self.codec_output_format(cpu.x[0]),
            "AMediaCodec_getInputFormat" => self.codec_output_format(cpu.x[0]),
            "AMediaCodec_releaseOutputBuffer" | "AMediaCodec_releaseOutputBufferAtTime" => {
                match self.media_codecs.contains_key(&cpu.x[0]) {
                    true => 0,
                    false => (-10004i64) as u64,
                }
            }
            "AMediaCodec_signalEndOfInputStream" => match self.media_codecs.get_mut(&cpu.x[0]) {
                Some(c) => {
                    c.eos_pending = true;
                    c.bridge.signal_eos();
                    0
                }
                None => (-10004i64) as u64,
            },
            "AMediaCodec_createInputSurface" => {
                let codec = cpu.x[0];
                let out_ptr = cpu.x[1];
                if self.media_codecs.contains_key(&codec) {
                    if out_ptr != 0 {
                        let _ = mem.write_u64(out_ptr, 0xE650);
                    }
                    0
                } else {
                    (-10004i64) as u64
                }
            }
            "AMediaCodec_setAsyncNotifyCallback" => {
                (self.media_codecs.contains_key(&cpu.x[0])) as u64
            }
            "AMediaExtractor_new" => {
                let h = self.next_media_extractor;
                self.next_media_extractor += 1;
                self.media_extractors
                    .insert(h, MediaExtractorState::default());
                h
            }
            "AMediaExtractor_delete" => {
                self.media_extractors.remove(&cpu.x[0]);
                0
            }
            "AMediaExtractor_setDataSource"
            | "AMediaExtractor_setDataSourceFd"
            | "AMediaExtractor_setDataSourceFromFd"
            | "AMediaExtractor_setDataSourceFromUri" => 0,
            "AMediaExtractor_selectTrack" => {
                if let Some(e) = self.media_extractors.get_mut(&cpu.x[0]) {
                    e.track = cpu.x[1] as i64;
                    e.selected = Some(cpu.x[1]);
                }
                0
            }
            "AMediaExtractor_getTrackCount" => 1,
            "AMediaExtractor_getTrackFormat" => {
                if self.media_extractors.contains_key(&cpu.x[0]) {
                    let fmt = self.new_format();
                    self.format_set(fmt, "mime", FormatValue::Str("audio/mpeg".to_string()));
                    if cpu.x[2] != 0 {
                        let _ = mem.write_u64(cpu.x[2], fmt);
                    }
                    0
                } else {
                    (-10004i64) as u64
                }
            }
            "AMediaExtractor_getFileFormat" => {
                let fmt = self.new_format();
                self.format_set(fmt, "mime", FormatValue::Str("video/mp4".to_string()));
                fmt
            }
            "AMediaExtractor_readSampleData" => (-1i64) as u64,
            "AMediaExtractor_advance" => 0,
            "AMediaExtractor_getSampleTime" => (-1i64) as u64,
            "AMediaExtractor_getSampleFlags" => 0,
            "AMediaExtractor_getSampleTrackIndex" => (-1i64) as u64,
            "AMediaExtractor_getSampleSize" => 0,
            "AMediaExtractor_seekTo" => 0,
            "AMediaCodecList_new" => 0x4D43_0001,
            "AMediaCodecList_delete" => 0,
            "AMediaCodecList_getCodecCount" => 2,
            "AMediaCodecList_getCodecName" => {
                let names = ["c2.android.avc.decoder", "c2.android.aac.decoder"];
                match names.get(cpu.x[1] as usize) {
                    Some(n) => self.guest_string(mem, n),
                    None => 0,
                }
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

trait ArgSource {
    fn next_int(&mut self) -> u64;
    fn next_f64(&mut self) -> f64;
}

struct RegArgs<'a> {
    cpu: &'a Arm64CpuState,
    int_idx: usize,
    fp_idx: usize,
}

impl<'a> RegArgs<'a> {
    fn new(cpu: &'a Arm64CpuState, first_int: usize) -> Self {
        Self {
            cpu,
            int_idx: first_int,
            fp_idx: 0,
        }
    }
}

impl<'a> ArgSource for RegArgs<'a> {
    fn next_int(&mut self) -> u64 {
        let v = if self.int_idx <= 7 {
            self.cpu.x[self.int_idx]
        } else {
            0
        };
        self.int_idx += 1;
        v
    }

    fn next_f64(&mut self) -> f64 {
        let bits = if self.fp_idx <= 7 {
            self.cpu.v[self.fp_idx] as u32
        } else {
            0
        };
        self.fp_idx += 1;
        f32::from_bits(bits) as f64
    }
}

struct VaArgs<'a> {
    mem: &'a GuestMemory,
    stack: u64,
    gr_top: u64,
    vr_top: u64,
    gr_offs: i32,
    vr_offs: i32,
}

impl<'a> VaArgs<'a> {
    fn new(mem: &'a GuestMemory, va_ptr: u64) -> Self {
        Self {
            mem,
            stack: mem.read_u64(va_ptr).unwrap_or(0),
            gr_top: mem.read_u64(va_ptr + 8).unwrap_or(0),
            vr_top: mem.read_u64(va_ptr + 16).unwrap_or(0),
            gr_offs: mem.read_u32(va_ptr + 24).unwrap_or(0) as i32,
            vr_offs: mem.read_u32(va_ptr + 28).unwrap_or(0) as i32,
        }
    }
}

impl<'a> ArgSource for VaArgs<'a> {
    fn next_int(&mut self) -> u64 {
        if self.gr_offs < 0 {
            let addr = (self.gr_top as i64 + self.gr_offs as i64) as u64;
            self.gr_offs += 8;
            self.mem.read_u64(addr).unwrap_or(0)
        } else {
            let v = self.mem.read_u64(self.stack).unwrap_or(0);
            self.stack += 8;
            v
        }
    }

    fn next_f64(&mut self) -> f64 {
        if self.vr_offs < 0 {
            let addr = (self.vr_top as i64 + self.vr_offs as i64) as u64;
            self.vr_offs += 16;
            let bits = self.mem.read_u32(addr).unwrap_or(0);
            f32::from_bits(bits) as f64
        } else {
            let bits = self.mem.read_u32(self.stack).unwrap_or(0);
            self.stack += 8;
            f32::from_bits(bits) as f64
        }
    }
}

fn format_log(fmt: &str, args: &mut dyn ArgSource, mem: &GuestMemory) -> String {
    let chars: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '%' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i >= chars.len() {
            out.push('%');
            break;
        }
        if chars[i] == '%' {
            out.push('%');
            i += 1;
            continue;
        }
        let mut left = false;
        let mut zero = false;
        while i < chars.len() && matches!(chars[i], '-' | '0' | '+' | ' ' | '#') {
            match chars[i] {
                '-' => left = true,
                '0' => zero = true,
                _ => {}
            }
            i += 1;
        }
        let mut width = 0usize;
        while i < chars.len() && chars[i].is_ascii_digit() {
            width = width * 10 + (chars[i] as usize - '0' as usize);
            i += 1;
        }
        let mut precision: Option<usize> = None;
        if i < chars.len() && chars[i] == '.' {
            i += 1;
            let mut p = 0usize;
            while i < chars.len() && chars[i].is_ascii_digit() {
                p = p * 10 + (chars[i] as usize - '0' as usize);
                i += 1;
            }
            precision = Some(p);
        }
        while i < chars.len() && matches!(chars[i], 'l' | 'h' | 'z' | 'j' | 't' | 'L') {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let spec = chars[i];
        i += 1;
        let piece = match spec {
            'd' | 'i' => format!("{}", args.next_int() as i64),
            'u' => format!("{}", args.next_int()),
            'x' => format!("{:x}", args.next_int()),
            'X' => format!("{:X}", args.next_int()),
            'o' => format!("{:o}", args.next_int()),
            'p' => format!("0x{:x}", args.next_int()),
            'c' => char::from_u32((args.next_int() & 0xFF) as u32)
                .unwrap_or('?')
                .to_string(),
            's' => {
                let va = args.next_int();
                if va == 0 {
                    "(null)".to_string()
                } else {
                    mem.read_cstr(va, 4096).unwrap_or_default()
                }
            }
            'f' | 'F' => {
                let v = args.next_f64();
                format!("{:.*}", precision.unwrap_or(6), v)
            }
            'g' | 'G' | 'e' | 'E' => format!("{}", args.next_f64()),
            _ => format!("%{spec}"),
        };
        let plen = piece.chars().count();
        if width > plen {
            let pad = width - plen;
            let padc = if zero && !left { '0' } else { ' ' };
            if left {
                out.push_str(&piece);
                for _ in 0..pad {
                    out.push(' ');
                }
            } else {
                for _ in 0..pad {
                    out.push(padc);
                }
                out.push_str(&piece);
            }
        } else {
            out.push_str(&piece);
        }
    }
    out
}

fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut out = [0u8; 4];
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || p.len() > 3 {
            return None;
        }
        let v: u32 = p.parse().ok()?;
        if v > 255 {
            return None;
        }
        out[i] = v as u8;
    }
    Some(out)
}

fn errno_text(e: i32) -> &'static str {
    match e {
        2 => "No such file or directory",
        9 => "Bad file descriptor",
        14 => "Bad address",
        19 => "No such device",
        22 => "Invalid argument",
        28 => "No space left on device",
        38 => "Function not implemented",
        97 => "Address family not supported by protocol",
        101 => "Network is unreachable",
        111 => "Connection refused",
        _ => "Unknown error",
    }
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = ((m + 9) % 12) as u64;
    let doy = (153 * mp + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + (doe as i64) - 719468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 { y + 1 } else { y },
        m as u32,
        d as u32,
    )
}

fn tm_fields_from_unix(secs: i64) -> ([i32; 9], i64) {
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    let hour = (sod / 3600) as i32;
    let min = ((sod % 3600) / 60) as i32;
    let sec = (sod % 60) as i32;
    let wday = ((days + 4).rem_euclid(7)) as i32;
    let jan1 = days_from_civil(y, 1, 1);
    let yday = (days - jan1) as i32;
    (
        [
            sec,
            min,
            hour,
            d as i32,
            (m - 1) as i32,
            (y - 1900) as i32,
            wday,
            yday,
            0,
        ],
        0,
    )
}

fn unix_from_tm(f: &[i32; 9]) -> i64 {
    let year = f[5] as i64 + 1900;
    let mon = (f[4] as i64).rem_euclid(12);
    let day = f[3] as i64;
    let days = days_from_civil(year, (mon + 1) as u32, 1) + (day - 1);
    days * 86400 + f[2] as i64 * 3600 + f[1] as i64 * 60 + f[0] as i64
}

fn write_tm(mem: &mut GuestMemory, va: u64, f: &[i32; 9], gmtoff: i64, zone_va: u64) {
    if va == 0 {
        return;
    }
    let mut buf = [0u8; 56];
    for (i, v) in f.iter().enumerate() {
        buf[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    buf[40..48].copy_from_slice(&gmtoff.to_le_bytes());
    buf[48..56].copy_from_slice(&zone_va.to_le_bytes());
    let _ = mem.write_bytes(va, &buf);
}

fn read_tm(mem: &GuestMemory, va: u64) -> Option<([i32; 9], i64)> {
    if va == 0 {
        return None;
    }
    let mut buf = [0u8; 56];
    mem.read_bytes(va, &mut buf).ok()?;
    let mut f = [0i32; 9];
    for i in 0..9 {
        f[i] = i32::from_le_bytes([buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], buf[i * 4 + 3]]);
    }
    let gmtoff = i64::from_le_bytes(buf[40..48].try_into().ok()?);
    Some((f, gmtoff))
}

fn strftime_format(fmt: &str, f: &[i32; 9], epoch: i64) -> String {
    const WDAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const WDAY_LONG: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    const MON_SHORT: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const MON_LONG: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let year = f[5] as i64 + 1900;
    let mon = f[4].rem_euclid(12) as usize;
    let mday = f[3];
    let hour = f[2].rem_euclid(24);
    let min = f[1].rem_euclid(60);
    let sec = f[0].rem_euclid(60);
    let wday = f[6].rem_euclid(7) as usize;
    let yday = f[7].rem_euclid(366);
    let chars: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '%' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i < chars.len() && (chars[i] == 'E' || chars[i] == 'O') {
            i += 1;
        }
        if i >= chars.len() {
            out.push('%');
            break;
        }
        let c = chars[i];
        i += 1;
        match c {
            '%' => out.push('%'),
            'Y' => out.push_str(&format!("{year}")),
            'y' => out.push_str(&format!("{:02}", year.rem_euclid(100))),
            'm' => out.push_str(&format!("{:02}", mon + 1)),
            'd' => out.push_str(&format!("{:02}", mday)),
            'e' => out.push_str(&format!("{:2}", mday)),
            'H' => out.push_str(&format!("{:02}", hour)),
            'M' => out.push_str(&format!("{:02}", min)),
            'S' => out.push_str(&format!("{:02}", sec)),
            'j' => out.push_str(&format!("{:03}", yday + 1)),
            'a' => out.push_str(WDAY_SHORT.get(wday).copied().unwrap_or("")),
            'A' => out.push_str(WDAY_LONG.get(wday).copied().unwrap_or("")),
            'b' | 'h' => out.push_str(MON_SHORT.get(mon).copied().unwrap_or("")),
            'B' => out.push_str(MON_LONG.get(mon).copied().unwrap_or("")),
            'p' => out.push_str(if hour < 12 { "AM" } else { "PM" }),
            'I' => {
                let h12 = match hour % 12 {
                    0 => 12,
                    v => v,
                };
                out.push_str(&format!("{:02}", h12));
            }
            'Z' => out.push_str("UTC"),
            'z' => out.push_str("+0000"),
            's' => out.push_str(&format!("{epoch}")),
            'F' => out.push_str(&format!("{year}-{:02}-{:02}", mon + 1, mday)),
            'T' => out.push_str(&format!("{:02}:{:02}:{:02}", hour, min, sec)),
            other => {
                out.push('%');
                out.push(other);
            }
        }
    }
    out
}
