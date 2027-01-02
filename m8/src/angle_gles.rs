// SPDX-License-Identifier: GPL-3.0-or-later
//! Real ANGLE EGL + OpenGL ES 3.0 backend loaded dynamically via `libloading`.
//! Works on Windows with `D:\ucrt64\bin\libEGL.dll` / `libGLESv2.dll` (or any
//! ANGLE binaries on PATH) and on Linux with `libEGL.so.1` / `libGLESv2.so.2`.

use anyhow::{bail, Context, Result};
use libloading::Library;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::ptr;
use std::sync::{Mutex, OnceLock};

// ANGLE returns the same process-wide EGLDisplay for EGL_DEFAULT_DISPLAY.
// Serialize EGL init/teardown and refcount active contexts so parallel threads
// never terminate a display that another context is still using.
struct EglDisplayGuard {
    active_contexts: usize,
}
static EGL_DISPLAY_STATE: OnceLock<Mutex<EglDisplayGuard>> = OnceLock::new();
fn egl_state() -> &'static Mutex<EglDisplayGuard> {
    EGL_DISPLAY_STATE.get_or_init(|| Mutex::new(EglDisplayGuard { active_contexts: 0 }))
}

type EGLDisplay = *mut c_void;
type EGLConfig = *mut c_void;
type EGLSurface = *mut c_void;
type EGLContext = *mut c_void;
type EGLNativeDisplayType = *mut c_void;
type EGLBoolean = c_uint;
type EGLint = i32;
type EGLenum = c_uint;

pub const EGL_DEFAULT_DISPLAY: EGLNativeDisplayType = ptr::null_mut();
pub const EGL_NO_DISPLAY: EGLDisplay = ptr::null_mut();
pub const EGL_NO_SURFACE: EGLSurface = ptr::null_mut();
pub const EGL_NO_CONTEXT: EGLContext = ptr::null_mut();
pub const EGL_OPENGL_ES_API: EGLenum = 0x30A0;
pub const EGL_SURFACE_TYPE: EGLint = 0x3033;
pub const EGL_PBUFFER_BIT: EGLint = 0x0001;
pub const EGL_WINDOW_BIT: EGLint = 0x0004;
pub const EGL_RENDERABLE_TYPE: EGLint = 0x3040;
pub const EGL_OPENGL_ES2_BIT: EGLint = 0x0004;
pub const EGL_OPENGL_ES3_BIT: EGLint = 0x0040;
pub const EGL_RED_SIZE: EGLint = 0x3024;
pub const EGL_GREEN_SIZE: EGLint = 0x3023;
pub const EGL_BLUE_SIZE: EGLint = 0x3022;
pub const EGL_ALPHA_SIZE: EGLint = 0x3021;
pub const EGL_DEPTH_SIZE: EGLint = 0x3025;
pub const EGL_WIDTH: EGLint = 0x3057;
pub const EGL_HEIGHT: EGLint = 0x3056;
pub const EGL_CONTEXT_CLIENT_VERSION: EGLint = 0x3098;
pub const EGL_NONE: EGLint = 0x3038;

pub const GL_VENDOR: c_uint = 0x1F00;
pub const GL_RENDERER: c_uint = 0x1F01;
pub const GL_VERSION: c_uint = 0x1F02;
pub const GL_RGBA: c_uint = 0x1908;
pub const GL_UNSIGNED_BYTE: c_uint = 0x1401;
pub const GL_COMPILE_STATUS: c_uint = 0x8B81;
pub const GL_LINK_STATUS: c_uint = 0x8B82;
pub const GL_INFO_LOG_LENGTH: c_uint = 0x8B84;
pub const GL_MAX_TEXTURE_SIZE: c_uint = 0x0D33;

type EglGetDisplayFn = unsafe extern "C" fn(EGLNativeDisplayType) -> EGLDisplay;
type EglInitializeFn = unsafe extern "C" fn(EGLDisplay, *mut EGLint, *mut EGLint) -> EGLBoolean;
type EglBindApiFn = unsafe extern "C" fn(EGLenum) -> EGLBoolean;
type EglChooseConfigFn =
    unsafe extern "C" fn(EGLDisplay, *const EGLint, *mut EGLConfig, EGLint, *mut EGLint) -> EGLBoolean;
type EglCreatePbufferSurfaceFn =
    unsafe extern "C" fn(EGLDisplay, EGLConfig, *const EGLint) -> EGLSurface;
type EglCreateWindowSurfaceFn =
    unsafe extern "C" fn(EGLDisplay, EGLConfig, *mut c_void, *const EGLint) -> EGLSurface;
type EglSwapIntervalFn = unsafe extern "C" fn(EGLDisplay, EGLint) -> EGLBoolean;
type EglCreateContextFn =
    unsafe extern "C" fn(EGLDisplay, EGLConfig, EGLContext, *const EGLint) -> EGLContext;
type EglMakeCurrentFn =
    unsafe extern "C" fn(EGLDisplay, EGLSurface, EGLSurface, EGLContext) -> EGLBoolean;
type EglSwapBuffersFn = unsafe extern "C" fn(EGLDisplay, EGLSurface) -> EGLBoolean;
type EglDestroySurfaceFn = unsafe extern "C" fn(EGLDisplay, EGLSurface) -> EGLBoolean;
type EglDestroyContextFn = unsafe extern "C" fn(EGLDisplay, EGLContext) -> EGLBoolean;
type EglTerminateFn = unsafe extern "C" fn(EGLDisplay) -> EGLBoolean;
type EglGetErrorFn = unsafe extern "C" fn() -> EGLint;

type GlGetStringFn = unsafe extern "C" fn(c_uint) -> *const u8;
type GlGetIntegervFn = unsafe extern "C" fn(c_uint, *mut c_int);
type GlGetErrorFn = unsafe extern "C" fn() -> c_uint;
type GlViewportFn = unsafe extern "C" fn(c_int, c_int, c_int, c_int);
type GlClearColorFn = unsafe extern "C" fn(f32, f32, f32, f32);
type GlClearFn = unsafe extern "C" fn(c_uint);
type GlEnableFn = unsafe extern "C" fn(c_uint);
type GlDisableFn = unsafe extern "C" fn(c_uint);
type GlBlendFuncFn = unsafe extern "C" fn(c_uint, c_uint);
type GlBlendFuncSeparateFn = unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint);
type GlColorMaskFn = unsafe extern "C" fn(u8, u8, u8, u8);
type GlCreateShaderFn = unsafe extern "C" fn(c_uint) -> c_uint;
type GlShaderSourceFn =
    unsafe extern "C" fn(c_uint, c_int, *const *const c_char, *const c_int);
type GlCompileShaderFn = unsafe extern "C" fn(c_uint);
type GlGetShaderivFn = unsafe extern "C" fn(c_uint, c_uint, *mut c_int);
type GlGetShaderInfoLogFn = unsafe extern "C" fn(c_uint, c_int, *mut c_int, *mut c_char);
type GlCreateProgramFn = unsafe extern "C" fn() -> c_uint;
type GlAttachShaderFn = unsafe extern "C" fn(c_uint, c_uint);
type GlLinkProgramFn = unsafe extern "C" fn(c_uint);
type GlGetProgramivFn = unsafe extern "C" fn(c_uint, c_uint, *mut c_int);
type GlGetProgramInfoLogFn = unsafe extern "C" fn(c_uint, c_int, *mut c_int, *mut c_char);
type GlUseProgramFn = unsafe extern "C" fn(c_uint);
type GlGetAttribLocationFn = unsafe extern "C" fn(c_uint, *const c_char) -> c_int;
type GlGetUniformLocationFn = unsafe extern "C" fn(c_uint, *const c_char) -> c_int;
type GlUniform1fFn = unsafe extern "C" fn(c_int, f32);
type GlUniform1iFn = unsafe extern "C" fn(c_int, c_int);
type GlUniform2fFn = unsafe extern "C" fn(c_int, f32, f32);
type GlUniform3fFn = unsafe extern "C" fn(c_int, f32, f32, f32);
type GlUniform4fFn = unsafe extern "C" fn(c_int, f32, f32, f32, f32);
type GlUniformMatrix4fvFn = unsafe extern "C" fn(c_int, c_int, u8, *const f32);
type GlDepthFuncFn = unsafe extern "C" fn(c_uint);
type GlDepthMaskFn = unsafe extern "C" fn(u8);
type GlClearDepthfFn = unsafe extern "C" fn(f32);
type GlCullFaceFn = unsafe extern "C" fn(c_uint);
type GlFrontFaceFn = unsafe extern "C" fn(c_uint);
type GlScissorFn = unsafe extern "C" fn(c_int, c_int, c_int, c_int);
type GlGenFramebuffersFn = unsafe extern "C" fn(c_int, *mut c_uint);
type GlBindFramebufferFn = unsafe extern "C" fn(c_uint, c_uint);
type GlFramebufferTexture2DFn = unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint, c_int);
type GlCheckFramebufferStatusFn = unsafe extern "C" fn(c_uint) -> c_uint;
type GlDeleteFramebuffersFn = unsafe extern "C" fn(c_int, *const c_uint);
type GlGenRenderbuffersFn = unsafe extern "C" fn(c_int, *mut c_uint);
type GlBindRenderbufferFn = unsafe extern "C" fn(c_uint, c_uint);
type GlRenderbufferStorageFn = unsafe extern "C" fn(c_uint, c_uint, c_int, c_int);
type GlFramebufferRenderbufferFn = unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint);
type GlActiveTextureFn = unsafe extern "C" fn(c_uint);
type GlGenerateMipmapFn = unsafe extern "C" fn(c_uint);
type GlDeleteBuffersFn = unsafe extern "C" fn(c_int, *const c_uint);
type GlDeleteTexturesFn = unsafe extern "C" fn(c_int, *const c_uint);
type GlDeleteShaderFn = unsafe extern "C" fn(c_uint);
type GlDeleteProgramFn = unsafe extern "C" fn(c_uint);
type GlGenBuffersFn = unsafe extern "C" fn(c_int, *mut c_uint);
type GlBindBufferFn = unsafe extern "C" fn(c_uint, c_uint);
type GlBufferDataFn = unsafe extern "C" fn(c_uint, isize, *const c_void, c_uint);
type GlBufferSubDataFn = unsafe extern "C" fn(c_uint, isize, isize, *const c_void);
type GlGenVertexArraysFn = unsafe extern "C" fn(c_int, *mut c_uint);
type GlBindVertexArrayFn = unsafe extern "C" fn(c_uint);
type GlDeleteVertexArraysFn = unsafe extern "C" fn(c_int, *const c_uint);
type GlEnableVertexAttribArrayFn = unsafe extern "C" fn(c_uint);
type GlVertexAttribPointerFn =
    unsafe extern "C" fn(c_uint, c_int, c_uint, u8, c_int, *const c_void);
type GlGenTexturesFn = unsafe extern "C" fn(c_int, *mut c_uint);
type GlBindTextureFn = unsafe extern "C" fn(c_uint, c_uint);
type GlTexParameteriFn = unsafe extern "C" fn(c_uint, c_uint, c_int);
type GlTexImage2DFn =
    unsafe extern "C" fn(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, *const c_void);
type GlDrawArraysFn = unsafe extern "C" fn(c_uint, c_int, c_int);
type GlDrawElementsFn = unsafe extern "C" fn(c_uint, c_int, c_uint, *const c_void);
type GlDrawArraysInstancedFn = unsafe extern "C" fn(c_uint, c_int, c_int, c_int);
type GlDrawElementsInstancedFn = unsafe extern "C" fn(c_uint, c_int, c_uint, *const c_void, c_int);
type GlVertexAttribDivisorFn = unsafe extern "C" fn(c_uint, c_uint);
type GlBindBufferBaseFn = unsafe extern "C" fn(c_uint, c_uint, c_uint);
type GlGetUniformBlockIndexFn = unsafe extern "C" fn(c_uint, *const c_char) -> c_uint;
type GlUniformBlockBindingFn = unsafe extern "C" fn(c_uint, c_uint, c_uint);
type GlDrawBuffersFn = unsafe extern "C" fn(c_int, *const c_uint);
type GlTexStorage2DFn = unsafe extern "C" fn(c_uint, c_int, c_uint, c_int, c_int);
type GlCompressedTexImage2DFn =
    unsafe extern "C" fn(c_uint, c_int, c_uint, c_int, c_int, c_int, c_int, *const c_void);
type GlDispatchComputeFn = unsafe extern "C" fn(c_uint, c_uint, c_uint);
type GlMemoryBarrierFn = unsafe extern "C" fn(c_uint);
type GlBindBufferRangeFn = unsafe extern "C" fn(c_uint, c_uint, c_uint, isize, isize);
type GlMapBufferRangeFn = unsafe extern "C" fn(c_uint, isize, isize, c_uint) -> *mut c_void;
type GlUnmapBufferFn = unsafe extern "C" fn(c_uint) -> u8;
type GlFlushFn = unsafe extern "C" fn();
type GlFinishFn = unsafe extern "C" fn();
type GlReadPixelsFn =
    unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut c_void);

unsafe fn load_sym<T: Copy>(lib: &Library, name: &[u8]) -> Result<T> {
    let sym = lib
        .get::<T>(name)
        .with_context(|| format!("missing symbol {}", String::from_utf8_lossy(name)))?;
    Ok(*sym)
}

unsafe fn gl_string(f: GlGetStringFn, tag: c_uint) -> String {
    let p = f(tag);
    if p.is_null() {
        return String::new();
    }
    CStr::from_ptr(p as *const c_char)
        .to_string_lossy()
        .into_owned()
}

pub struct AngleGles {
    pub width: u32,
    pub height: u32,
    pub vendor: String,
    pub renderer: String,
    pub version: String,
    pub egl_version: (i32, i32),
    pub gles_major: i32,
    pub draw_calls: u64,
    pub swaps: u64,

    display: EGLDisplay,
    surface: EGLSurface,
    context: EGLContext,

    egl_make_current: EglMakeCurrentFn,
    egl_swap_buffers: EglSwapBuffersFn,
    egl_destroy_surface: EglDestroySurfaceFn,
    egl_destroy_context: EglDestroyContextFn,
    egl_terminate: EglTerminateFn,

    gl_get_string: GlGetStringFn,
    gl_get_integerv: GlGetIntegervFn,
    gl_get_error: GlGetErrorFn,
    gl_viewport: GlViewportFn,
    gl_clear_color: GlClearColorFn,
    gl_clear: GlClearFn,
    gl_enable: GlEnableFn,
    gl_disable: GlDisableFn,
    gl_blend_func: GlBlendFuncFn,
    gl_blend_func_separate: GlBlendFuncSeparateFn,
    gl_color_mask: GlColorMaskFn,
    gl_create_shader: GlCreateShaderFn,
    gl_shader_source: GlShaderSourceFn,
    gl_compile_shader: GlCompileShaderFn,
    gl_get_shaderiv: GlGetShaderivFn,
    gl_get_shader_info_log: GlGetShaderInfoLogFn,
    gl_create_program: GlCreateProgramFn,
    gl_attach_shader: GlAttachShaderFn,
    gl_link_program: GlLinkProgramFn,
    gl_get_programiv: GlGetProgramivFn,
    gl_get_program_info_log: GlGetProgramInfoLogFn,
    gl_use_program: GlUseProgramFn,
    gl_get_attrib_location: GlGetAttribLocationFn,
    gl_get_uniform_location: GlGetUniformLocationFn,
    gl_uniform_1f: GlUniform1fFn,
    gl_uniform_1i: GlUniform1iFn,
    gl_uniform_2f: GlUniform2fFn,
    gl_uniform_3f: GlUniform3fFn,
    gl_uniform_4f: GlUniform4fFn,
    gl_uniform_matrix_4fv: GlUniformMatrix4fvFn,
    gl_depth_func: GlDepthFuncFn,
    gl_depth_mask: GlDepthMaskFn,
    gl_clear_depthf: GlClearDepthfFn,
    gl_cull_face: GlCullFaceFn,
    gl_front_face: GlFrontFaceFn,
    gl_scissor: GlScissorFn,
    gl_gen_framebuffers: GlGenFramebuffersFn,
    gl_bind_framebuffer: GlBindFramebufferFn,
    gl_framebuffer_texture_2d: GlFramebufferTexture2DFn,
    gl_check_framebuffer_status: GlCheckFramebufferStatusFn,
    gl_delete_framebuffers: GlDeleteFramebuffersFn,
    gl_gen_renderbuffers: GlGenRenderbuffersFn,
    gl_bind_renderbuffer: GlBindRenderbufferFn,
    gl_renderbuffer_storage: GlRenderbufferStorageFn,
    gl_framebuffer_renderbuffer: GlFramebufferRenderbufferFn,
    gl_active_texture: GlActiveTextureFn,
    gl_generate_mipmap: GlGenerateMipmapFn,
    gl_delete_buffers: GlDeleteBuffersFn,
    gl_delete_textures: GlDeleteTexturesFn,
    gl_delete_shader: GlDeleteShaderFn,
    gl_delete_program: GlDeleteProgramFn,
    gl_gen_buffers: GlGenBuffersFn,
    gl_bind_buffer: GlBindBufferFn,
    gl_buffer_data: GlBufferDataFn,
    gl_buffer_sub_data: GlBufferSubDataFn,
    gl_gen_vertex_arrays: Option<GlGenVertexArraysFn>,
    gl_bind_vertex_array: Option<GlBindVertexArrayFn>,
    gl_delete_vertex_arrays: Option<GlDeleteVertexArraysFn>,
    gl_enable_vertex_attrib_array: GlEnableVertexAttribArrayFn,
    gl_vertex_attrib_pointer: GlVertexAttribPointerFn,
    gl_gen_textures: GlGenTexturesFn,
    gl_bind_texture: GlBindTextureFn,
    gl_tex_parameteri: GlTexParameteriFn,
    gl_tex_image_2d: GlTexImage2DFn,
    gl_draw_arrays: GlDrawArraysFn,
    gl_draw_elements: GlDrawElementsFn,
    gl_draw_arrays_instanced: Option<GlDrawArraysInstancedFn>,
    gl_draw_elements_instanced: Option<GlDrawElementsInstancedFn>,
    gl_vertex_attrib_divisor: Option<GlVertexAttribDivisorFn>,
    gl_bind_buffer_base: Option<GlBindBufferBaseFn>,
    gl_get_uniform_block_index: Option<GlGetUniformBlockIndexFn>,
    gl_uniform_block_binding: Option<GlUniformBlockBindingFn>,
    gl_draw_buffers: Option<GlDrawBuffersFn>,
    gl_tex_storage_2d: Option<GlTexStorage2DFn>,
    gl_compressed_tex_image_2d: Option<GlCompressedTexImage2DFn>,
    gl_dispatch_compute: Option<GlDispatchComputeFn>,
    gl_memory_barrier: Option<GlMemoryBarrierFn>,
    gl_bind_buffer_range: Option<GlBindBufferRangeFn>,
    #[allow(dead_code)]
    gl_map_buffer_range: Option<GlMapBufferRangeFn>,
    #[allow(dead_code)]
    gl_unmap_buffer: Option<GlUnmapBufferFn>,
    gl_flush: GlFlushFn,
    gl_finish: GlFinishFn,
    gl_read_pixels: GlReadPixelsFn,

    // Keep libraries alive until after Drop cleans up EGL context/surface/display.
    _gles_lib: Library,
    _egl_lib: Library,
}

impl AngleGles {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        Self::create_internal(None, width, height, false)
    }

    pub fn new_window(
        native_window: *mut c_void,
        width: u32,
        height: u32,
        vsync: bool,
    ) -> Result<Self> {
        if native_window.is_null() {
            bail!("native_window handle is null");
        }
        Self::create_internal(Some(native_window), width, height, vsync)
    }

    fn create_internal(
        native_window: Option<*mut c_void>,
        width: u32,
        height: u32,
        vsync: bool,
    ) -> Result<Self> {
        #[cfg(windows)]
        let (egl_candidates, gles_candidates) = (
            ["libEGL.dll", "angle_libEGL.dll"],
            ["libGLESv2.dll", "angle_libGLESv2.dll"],
        );
        #[cfg(not(windows))]
        let (egl_candidates, gles_candidates) = (
            ["libEGL.so.1", "libEGL.so"],
            ["libGLESv2.so.2", "libGLESv2.so"],
        );

        let _egl_lock = egl_state().lock().unwrap_or_else(|e| e.into_inner());
        let mut guard = _egl_lock;

        let egl_lib = egl_candidates
            .iter()
            .find_map(|n| unsafe { Library::new(n) }.ok())
            .context("could not load ANGLE libEGL")?;
        let gles_lib = gles_candidates
            .iter()
            .find_map(|n| unsafe { Library::new(n) }.ok())
            .context("could not load ANGLE libGLESv2")?;

        unsafe {
            let egl_get_display: EglGetDisplayFn = load_sym(&egl_lib, b"eglGetDisplay\0")?;
            let egl_initialize: EglInitializeFn = load_sym(&egl_lib, b"eglInitialize\0")?;
            let egl_bind_api: EglBindApiFn = load_sym(&egl_lib, b"eglBindAPI\0")?;
            let egl_choose_config: EglChooseConfigFn = load_sym(&egl_lib, b"eglChooseConfig\0")?;
            let egl_create_pbuffer_surface: EglCreatePbufferSurfaceFn =
                load_sym(&egl_lib, b"eglCreatePbufferSurface\0")?;
            let egl_create_window_surface: EglCreateWindowSurfaceFn =
                load_sym(&egl_lib, b"eglCreateWindowSurface\0")?;
            let egl_swap_interval: EglSwapIntervalFn =
                load_sym(&egl_lib, b"eglSwapInterval\0")?;
            let egl_create_context: EglCreateContextFn = load_sym(&egl_lib, b"eglCreateContext\0")?;
            let egl_make_current: EglMakeCurrentFn = load_sym(&egl_lib, b"eglMakeCurrent\0")?;
            let egl_swap_buffers: EglSwapBuffersFn = load_sym(&egl_lib, b"eglSwapBuffers\0")?;
            let egl_destroy_surface: EglDestroySurfaceFn =
                load_sym(&egl_lib, b"eglDestroySurface\0")?;
            let egl_destroy_context: EglDestroyContextFn =
                load_sym(&egl_lib, b"eglDestroyContext\0")?;
            let egl_terminate: EglTerminateFn = load_sym(&egl_lib, b"eglTerminate\0")?;
            let egl_get_error: EglGetErrorFn = load_sym(&egl_lib, b"eglGetError\0")?;

            let display = egl_get_display(EGL_DEFAULT_DISPLAY);
            if display == EGL_NO_DISPLAY {
                bail!("eglGetDisplay returned EGL_NO_DISPLAY (err={:#x})", egl_get_error());
            }
            let (mut maj, mut min) = (0, 0);
            if egl_initialize(display, &mut maj, &mut min) == 0 {
                bail!("eglInitialize failed (err={:#x})", egl_get_error());
            }
            if egl_bind_api(EGL_OPENGL_ES_API) == 0 {
                bail!("eglBindAPI(EGL_OPENGL_ES_API) failed (err={:#x})", egl_get_error());
            }

            let surface_bit = if native_window.is_some() {
                EGL_WINDOW_BIT
            } else {
                EGL_PBUFFER_BIT
            };
            let mut config: EGLConfig = ptr::null_mut();
            let mut num_configs: EGLint = 0;
            let mut gles_major = 3;
            let attrs_es3 = [
                EGL_SURFACE_TYPE, surface_bit,
                EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT,
                EGL_RED_SIZE, 8,
                EGL_GREEN_SIZE, 8,
                EGL_BLUE_SIZE, 8,
                EGL_ALPHA_SIZE, 8,
                EGL_DEPTH_SIZE, 24,
                EGL_NONE,
            ];
            if egl_choose_config(display, attrs_es3.as_ptr(), &mut config, 1, &mut num_configs) == 0
                || num_configs < 1
            {
                gles_major = 2;
                let attrs_es2 = [
                    EGL_SURFACE_TYPE, surface_bit,
                    EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
                    EGL_RED_SIZE, 8,
                    EGL_GREEN_SIZE, 8,
                    EGL_BLUE_SIZE, 8,
                    EGL_ALPHA_SIZE, 8,
                    EGL_DEPTH_SIZE, 16,
                    EGL_NONE,
                ];
                if egl_choose_config(display, attrs_es2.as_ptr(), &mut config, 1, &mut num_configs) == 0
                    || num_configs < 1
                {
                    bail!("eglChooseConfig found no matching config (err={:#x})", egl_get_error());
                }
            }

            let surface = if let Some(hwnd) = native_window {
                let win_attrs = [EGL_NONE];
                let s = egl_create_window_surface(display, config, hwnd, win_attrs.as_ptr());
                if s == EGL_NO_SURFACE {
                    bail!("eglCreateWindowSurface failed (err={:#x})", egl_get_error());
                }
                s
            } else {
                let pbuffer_attrs = [
                    EGL_WIDTH, width as EGLint,
                    EGL_HEIGHT, height as EGLint,
                    EGL_NONE,
                ];
                let s = egl_create_pbuffer_surface(display, config, pbuffer_attrs.as_ptr());
                if s == EGL_NO_SURFACE {
                    bail!("eglCreatePbufferSurface failed (err={:#x})", egl_get_error());
                }
                s
            };

            let mut ctx_attrs = [EGL_CONTEXT_CLIENT_VERSION, gles_major, EGL_NONE];
            let mut context = egl_create_context(display, config, EGL_NO_CONTEXT, ctx_attrs.as_ptr());
            if context == EGL_NO_CONTEXT && gles_major == 3 {
                gles_major = 2;
                ctx_attrs[1] = 2;
                context = egl_create_context(display, config, EGL_NO_CONTEXT, ctx_attrs.as_ptr());
            }
            if context == EGL_NO_CONTEXT {
                egl_destroy_surface(display, surface);
                egl_terminate(display);
                bail!("eglCreateContext failed (err={:#x})", egl_get_error());
            }

            if egl_make_current(display, surface, surface, context) == 0 {
                let err = egl_get_error();
                egl_destroy_context(display, context);
                egl_destroy_surface(display, surface);
                egl_terminate(display);
                bail!("eglMakeCurrent failed (err={err:#x})");
            }
            if native_window.is_some() {
                egl_swap_interval(display, if vsync { 1 } else { 0 });
            }

            let gl_get_string: GlGetStringFn = load_sym(&gles_lib, b"glGetString\0")?;
            let gl_get_integerv: GlGetIntegervFn = load_sym(&gles_lib, b"glGetIntegerv\0")?;
            let gl_get_error: GlGetErrorFn = load_sym(&gles_lib, b"glGetError\0")?;
            let gl_viewport: GlViewportFn = load_sym(&gles_lib, b"glViewport\0")?;
            let gl_clear_color: GlClearColorFn = load_sym(&gles_lib, b"glClearColor\0")?;
            let gl_clear: GlClearFn = load_sym(&gles_lib, b"glClear\0")?;
            let gl_enable: GlEnableFn = load_sym(&gles_lib, b"glEnable\0")?;
            let gl_disable: GlDisableFn = load_sym(&gles_lib, b"glDisable\0")?;
            let gl_blend_func: GlBlendFuncFn = load_sym(&gles_lib, b"glBlendFunc\0")?;
            let gl_blend_func_separate: GlBlendFuncSeparateFn =
                load_sym(&gles_lib, b"glBlendFuncSeparate\0")?;
            let gl_color_mask: GlColorMaskFn = load_sym(&gles_lib, b"glColorMask\0")?;
            let gl_create_shader: GlCreateShaderFn = load_sym(&gles_lib, b"glCreateShader\0")?;
            let gl_shader_source: GlShaderSourceFn = load_sym(&gles_lib, b"glShaderSource\0")?;
            let gl_compile_shader: GlCompileShaderFn = load_sym(&gles_lib, b"glCompileShader\0")?;
            let gl_get_shaderiv: GlGetShaderivFn = load_sym(&gles_lib, b"glGetShaderiv\0")?;
            let gl_get_shader_info_log: GlGetShaderInfoLogFn =
                load_sym(&gles_lib, b"glGetShaderInfoLog\0")?;
            let gl_create_program: GlCreateProgramFn = load_sym(&gles_lib, b"glCreateProgram\0")?;
            let gl_attach_shader: GlAttachShaderFn = load_sym(&gles_lib, b"glAttachShader\0")?;
            let gl_link_program: GlLinkProgramFn = load_sym(&gles_lib, b"glLinkProgram\0")?;
            let gl_get_programiv: GlGetProgramivFn = load_sym(&gles_lib, b"glGetProgramiv\0")?;
            let gl_get_program_info_log: GlGetProgramInfoLogFn =
                load_sym(&gles_lib, b"glGetProgramInfoLog\0")?;
            let gl_use_program: GlUseProgramFn = load_sym(&gles_lib, b"glUseProgram\0")?;
            let gl_get_attrib_location: GlGetAttribLocationFn =
                load_sym(&gles_lib, b"glGetAttribLocation\0")?;
            let gl_get_uniform_location: GlGetUniformLocationFn =
                load_sym(&gles_lib, b"glGetUniformLocation\0")?;
            let gl_uniform_1f: GlUniform1fFn = load_sym(&gles_lib, b"glUniform1f\0")?;
            let gl_uniform_1i: GlUniform1iFn = load_sym(&gles_lib, b"glUniform1i\0")?;
            let gl_uniform_2f: GlUniform2fFn = load_sym(&gles_lib, b"glUniform2f\0")?;
            let gl_uniform_3f: GlUniform3fFn = load_sym(&gles_lib, b"glUniform3f\0")?;
            let gl_uniform_4f: GlUniform4fFn = load_sym(&gles_lib, b"glUniform4f\0")?;
            let gl_uniform_matrix_4fv: GlUniformMatrix4fvFn = load_sym(&gles_lib, b"glUniformMatrix4fv\0")?;
            let gl_depth_func: GlDepthFuncFn = load_sym(&gles_lib, b"glDepthFunc\0")?;
            let gl_depth_mask: GlDepthMaskFn = load_sym(&gles_lib, b"glDepthMask\0")?;
            let gl_clear_depthf: GlClearDepthfFn = load_sym(&gles_lib, b"glClearDepthf\0")?;
            let gl_cull_face: GlCullFaceFn = load_sym(&gles_lib, b"glCullFace\0")?;
            let gl_front_face: GlFrontFaceFn = load_sym(&gles_lib, b"glFrontFace\0")?;
            let gl_scissor: GlScissorFn = load_sym(&gles_lib, b"glScissor\0")?;
            let gl_gen_framebuffers: GlGenFramebuffersFn = load_sym(&gles_lib, b"glGenFramebuffers\0")?;
            let gl_bind_framebuffer: GlBindFramebufferFn = load_sym(&gles_lib, b"glBindFramebuffer\0")?;
            let gl_framebuffer_texture_2d: GlFramebufferTexture2DFn = load_sym(&gles_lib, b"glFramebufferTexture2D\0")?;
            let gl_check_framebuffer_status: GlCheckFramebufferStatusFn = load_sym(&gles_lib, b"glCheckFramebufferStatus\0")?;
            let gl_delete_framebuffers: GlDeleteFramebuffersFn = load_sym(&gles_lib, b"glDeleteFramebuffers\0")?;
            let gl_gen_renderbuffers: GlGenRenderbuffersFn = load_sym(&gles_lib, b"glGenRenderbuffers\0")?;
            let gl_bind_renderbuffer: GlBindRenderbufferFn = load_sym(&gles_lib, b"glBindRenderbuffer\0")?;
            let gl_renderbuffer_storage: GlRenderbufferStorageFn = load_sym(&gles_lib, b"glRenderbufferStorage\0")?;
            let gl_framebuffer_renderbuffer: GlFramebufferRenderbufferFn = load_sym(&gles_lib, b"glFramebufferRenderbuffer\0")?;
            let gl_active_texture: GlActiveTextureFn = load_sym(&gles_lib, b"glActiveTexture\0")?;
            let gl_generate_mipmap: GlGenerateMipmapFn = load_sym(&gles_lib, b"glGenerateMipmap\0")?;
            let gl_delete_buffers: GlDeleteBuffersFn = load_sym(&gles_lib, b"glDeleteBuffers\0")?;
            let gl_delete_textures: GlDeleteTexturesFn = load_sym(&gles_lib, b"glDeleteTextures\0")?;
            let gl_delete_shader: GlDeleteShaderFn = load_sym(&gles_lib, b"glDeleteShader\0")?;
            let gl_delete_program: GlDeleteProgramFn = load_sym(&gles_lib, b"glDeleteProgram\0")?;
            let gl_gen_buffers: GlGenBuffersFn = load_sym(&gles_lib, b"glGenBuffers\0")?;
            let gl_bind_buffer: GlBindBufferFn = load_sym(&gles_lib, b"glBindBuffer\0")?;
            let gl_buffer_data: GlBufferDataFn = load_sym(&gles_lib, b"glBufferData\0")?;
            let gl_buffer_sub_data: GlBufferSubDataFn =
                load_sym(&gles_lib, b"glBufferSubData\0")?;
            let gl_gen_vertex_arrays: Option<GlGenVertexArraysFn> =
                load_sym(&gles_lib, b"glGenVertexArrays\0").ok();
            let gl_bind_vertex_array: Option<GlBindVertexArrayFn> =
                load_sym(&gles_lib, b"glBindVertexArray\0").ok();
            let gl_delete_vertex_arrays: Option<GlDeleteVertexArraysFn> =
                load_sym(&gles_lib, b"glDeleteVertexArrays\0").ok();
            let gl_enable_vertex_attrib_array: GlEnableVertexAttribArrayFn =
                load_sym(&gles_lib, b"glEnableVertexAttribArray\0")?;
            let gl_vertex_attrib_pointer: GlVertexAttribPointerFn =
                load_sym(&gles_lib, b"glVertexAttribPointer\0")?;
            let gl_gen_textures: GlGenTexturesFn = load_sym(&gles_lib, b"glGenTextures\0")?;
            let gl_bind_texture: GlBindTextureFn = load_sym(&gles_lib, b"glBindTexture\0")?;
            let gl_tex_parameteri: GlTexParameteriFn = load_sym(&gles_lib, b"glTexParameteri\0")?;
            let gl_tex_image_2d: GlTexImage2DFn = load_sym(&gles_lib, b"glTexImage2D\0")?;
            let gl_draw_arrays: GlDrawArraysFn = load_sym(&gles_lib, b"glDrawArrays\0")?;
            let gl_draw_elements: GlDrawElementsFn = load_sym(&gles_lib, b"glDrawElements\0")?;
            let gl_draw_arrays_instanced: Option<GlDrawArraysInstancedFn> =
                load_sym(&gles_lib, b"glDrawArraysInstanced\0").ok();
            let gl_draw_elements_instanced: Option<GlDrawElementsInstancedFn> =
                load_sym(&gles_lib, b"glDrawElementsInstanced\0").ok();
            let gl_vertex_attrib_divisor: Option<GlVertexAttribDivisorFn> =
                load_sym(&gles_lib, b"glVertexAttribDivisor\0").ok();
            let gl_bind_buffer_base: Option<GlBindBufferBaseFn> =
                load_sym(&gles_lib, b"glBindBufferBase\0").ok();
            let gl_get_uniform_block_index: Option<GlGetUniformBlockIndexFn> =
                load_sym(&gles_lib, b"glGetUniformBlockIndex\0").ok();
            let gl_uniform_block_binding: Option<GlUniformBlockBindingFn> =
                load_sym(&gles_lib, b"glUniformBlockBinding\0").ok();
            let gl_draw_buffers: Option<GlDrawBuffersFn> =
                load_sym(&gles_lib, b"glDrawBuffers\0").ok();
            let gl_tex_storage_2d: Option<GlTexStorage2DFn> =
                load_sym(&gles_lib, b"glTexStorage2D\0").ok();
            let gl_compressed_tex_image_2d: Option<GlCompressedTexImage2DFn> =
                load_sym(&gles_lib, b"glCompressedTexImage2D\0").ok();
            let gl_dispatch_compute: Option<GlDispatchComputeFn> =
                load_sym(&gles_lib, b"glDispatchCompute\0").ok();
            let gl_memory_barrier: Option<GlMemoryBarrierFn> =
                load_sym(&gles_lib, b"glMemoryBarrier\0").ok();
            let gl_bind_buffer_range: Option<GlBindBufferRangeFn> =
                load_sym(&gles_lib, b"glBindBufferRange\0").ok();
            let gl_map_buffer_range: Option<GlMapBufferRangeFn> =
                load_sym(&gles_lib, b"glMapBufferRange\0").ok();
            let gl_unmap_buffer: Option<GlUnmapBufferFn> =
                load_sym(&gles_lib, b"glUnmapBuffer\0").ok();
            let gl_flush: GlFlushFn = load_sym(&gles_lib, b"glFlush\0")?;
            let gl_finish: GlFinishFn = load_sym(&gles_lib, b"glFinish\0")?;
            let gl_read_pixels: GlReadPixelsFn = load_sym(&gles_lib, b"glReadPixels\0")?;

            let vendor = gl_string(gl_get_string, GL_VENDOR);
            let renderer = gl_string(gl_get_string, GL_RENDERER);
            let version = gl_string(gl_get_string, GL_VERSION);

            gl_viewport(0, 0, width as c_int, height as c_int);
            guard.active_contexts += 1;

            Ok(Self {
                width,
                height,
                vendor,
                renderer,
                version,
                egl_version: (maj, min),
                gles_major,
                draw_calls: 0,
                swaps: 0,
                display,
                surface,
                context,
                egl_make_current,
                egl_swap_buffers,
                egl_destroy_surface,
                egl_destroy_context,
                egl_terminate,
                gl_get_string,
                gl_get_integerv,
                gl_get_error,
                gl_viewport,
                gl_clear_color,
                gl_clear,
                gl_enable,
                gl_disable,
                gl_blend_func,
                gl_blend_func_separate,
                gl_color_mask,
                gl_create_shader,
                gl_shader_source,
                gl_compile_shader,
                gl_get_shaderiv,
                gl_get_shader_info_log,
                gl_create_program,
                gl_attach_shader,
                gl_link_program,
                gl_get_programiv,
                gl_get_program_info_log,
                gl_use_program,
                gl_get_attrib_location,
                gl_get_uniform_location,
                gl_uniform_1f,
                gl_uniform_1i,
                gl_uniform_2f,
                gl_uniform_3f,
                gl_uniform_4f,
                gl_uniform_matrix_4fv,
                gl_depth_func,
                gl_depth_mask,
                gl_clear_depthf,
                gl_cull_face,
                gl_front_face,
                gl_scissor,
                gl_gen_framebuffers,
                gl_bind_framebuffer,
                gl_framebuffer_texture_2d,
                gl_check_framebuffer_status,
                gl_delete_framebuffers,
                gl_gen_renderbuffers,
                gl_bind_renderbuffer,
                gl_renderbuffer_storage,
                gl_framebuffer_renderbuffer,
                gl_active_texture,
                gl_generate_mipmap,
                gl_delete_buffers,
                gl_delete_textures,
                gl_delete_shader,
                gl_delete_program,
                gl_gen_buffers,
                gl_bind_buffer,
                gl_buffer_data,
                gl_buffer_sub_data,
                gl_gen_vertex_arrays,
                gl_bind_vertex_array,
                gl_delete_vertex_arrays,
                gl_enable_vertex_attrib_array,
                gl_vertex_attrib_pointer,
                gl_gen_textures,
                gl_bind_texture,
                gl_tex_parameteri,
                gl_tex_image_2d,
                gl_draw_arrays,
                gl_draw_elements,
                gl_draw_arrays_instanced,
                gl_draw_elements_instanced,
                gl_vertex_attrib_divisor,
                gl_bind_buffer_base,
                gl_get_uniform_block_index,
                gl_uniform_block_binding,
                gl_draw_buffers,
                gl_tex_storage_2d,
                gl_compressed_tex_image_2d,
                gl_dispatch_compute,
                gl_memory_barrier,
                gl_bind_buffer_range,
                gl_map_buffer_range,
                gl_unmap_buffer,
                gl_flush,
                gl_finish,
                gl_read_pixels,
                _gles_lib: gles_lib,
                _egl_lib: egl_lib,
            })
        }
    }

    pub fn gl_get_error(&self) -> u32 {
        unsafe { (self.gl_get_error)() }
    }
    pub fn gl_get_string_value(&self, name: u32) -> &str {
        unsafe {
            let p = (self.gl_get_string)(name);
            if p.is_null() {
                ""
            } else {
                CStr::from_ptr(p as *const c_char).to_str().unwrap_or("")
            }
        }
    }
    pub fn gl_get_integerv(&self, pname: u32) -> i32 {
        let mut val: c_int = 0;
        unsafe { (self.gl_get_integerv)(pname, &mut val) };
        val
    }
    pub fn gl_get_shaderiv(&self, shader: u32, pname: u32) -> i32 {
        let mut val: c_int = 0;
        unsafe { (self.gl_get_shaderiv)(shader, pname, &mut val) };
        val
    }
    pub fn gl_get_programiv(&self, program: u32, pname: u32) -> i32 {
        let mut val: c_int = 0;
        unsafe { (self.gl_get_programiv)(program, pname, &mut val) };
        val
    }
    pub fn gl_viewport(&mut self, x: i32, y: i32, w: i32, h: i32) {
        unsafe { (self.gl_viewport)(x, y, w, h) };
    }
    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.gl_viewport(0, 0, self.width as i32, self.height as i32);
    }
    pub fn gl_clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        unsafe { (self.gl_clear_color)(r, g, b, a) };
    }
    pub fn gl_clear(&mut self, mask: u32) {
        unsafe { (self.gl_clear)(mask) };
    }
    pub fn gl_enable(&mut self, cap: u32) {
        unsafe { (self.gl_enable)(cap) };
    }
    pub fn gl_disable(&mut self, cap: u32) {
        unsafe { (self.gl_disable)(cap) };
    }
    pub fn gl_blend_func(&mut self, sfactor: u32, dfactor: u32) {
        unsafe { (self.gl_blend_func)(sfactor, dfactor) };
    }
    pub fn gl_blend_func_separate(&mut self, src_rgb: u32, dst_rgb: u32, src_a: u32, dst_a: u32) {
        unsafe { (self.gl_blend_func_separate)(src_rgb, dst_rgb, src_a, dst_a) };
    }
    pub fn gl_color_mask(&mut self, r: bool, g: bool, b: bool, a: bool) {
        unsafe { (self.gl_color_mask)(r as u8, g as u8, b as u8, a as u8) };
    }
    pub fn gl_create_shader(&mut self, shader_type: u32) -> u32 {
        unsafe { (self.gl_create_shader)(shader_type) }
    }
    pub fn gl_shader_source(&mut self, shader: u32, src: &str) {
        let ptr = src.as_ptr() as *const c_char;
        let len = src.len() as c_int;
        unsafe { (self.gl_shader_source)(shader, 1, &ptr, &len) };
    }
    pub fn gl_compile_shader(&mut self, shader: u32) -> Result<()> {
        unsafe {
            (self.gl_compile_shader)(shader);
            let mut ok: c_int = 0;
            (self.gl_get_shaderiv)(shader, GL_COMPILE_STATUS, &mut ok);
            if ok == 0 {
                let mut log_len: c_int = 0;
                (self.gl_get_shaderiv)(shader, GL_INFO_LOG_LENGTH, &mut log_len);
                let mut buf = vec![0u8; log_len.max(1) as usize];
                (self.gl_get_shader_info_log)(
                    shader,
                    buf.len() as c_int,
                    ptr::null_mut(),
                    buf.as_mut_ptr() as *mut c_char,
                );
                let msg = String::from_utf8_lossy(&buf).trim_end_matches('\0').to_string();
                bail!("GLSL shader compile failed: {msg}");
            }
        }
        Ok(())
    }
    pub fn gl_create_program(&mut self) -> u32 {
        unsafe { (self.gl_create_program)() }
    }
    pub fn gl_attach_shader(&mut self, program: u32, shader: u32) {
        unsafe { (self.gl_attach_shader)(program, shader) };
    }
    pub fn gl_link_program(&mut self, program: u32) -> Result<()> {
        unsafe {
            (self.gl_link_program)(program);
            let mut ok: c_int = 0;
            (self.gl_get_programiv)(program, GL_LINK_STATUS, &mut ok);
            if ok == 0 {
                let mut log_len: c_int = 0;
                (self.gl_get_programiv)(program, GL_INFO_LOG_LENGTH, &mut log_len);
                let mut buf = vec![0u8; log_len.max(1) as usize];
                (self.gl_get_program_info_log)(
                    program,
                    buf.len() as c_int,
                    ptr::null_mut(),
                    buf.as_mut_ptr() as *mut c_char,
                );
                let msg = String::from_utf8_lossy(&buf).trim_end_matches('\0').to_string();
                bail!("GLSL program link failed: {msg}");
            }
        }
        Ok(())
    }
    pub fn gl_use_program(&mut self, program: u32) {
        unsafe { (self.gl_use_program)(program) };
    }
    pub fn gl_get_attrib_location(&self, program: u32, name: &str) -> i32 {
        let Ok(c) = CString::new(name) else { return -1 };
        unsafe { (self.gl_get_attrib_location)(program, c.as_ptr()) }
    }
    pub fn gl_get_uniform_location(&self, program: u32, name: &str) -> i32 {
        let Ok(c) = CString::new(name) else { return -1 };
        unsafe { (self.gl_get_uniform_location)(program, c.as_ptr()) }
    }
    pub fn gl_uniform_1f(&mut self, loc: i32, v0: f32) {
        unsafe { (self.gl_uniform_1f)(loc, v0) };
    }
    pub fn gl_uniform_4f(&mut self, loc: i32, v0: f32, v1: f32, v2: f32, v3: f32) {
        unsafe { (self.gl_uniform_4f)(loc, v0, v1, v2, v3) };
    }
    pub fn gl_uniform_1i(&mut self, loc: i32, v0: i32) {
        unsafe { (self.gl_uniform_1i)(loc, v0) };
    }
    pub fn gl_uniform_2f(&mut self, loc: i32, v0: f32, v1: f32) {
        unsafe { (self.gl_uniform_2f)(loc, v0, v1) };
    }
    pub fn gl_uniform_3f(&mut self, loc: i32, v0: f32, v1: f32, v2: f32) {
        unsafe { (self.gl_uniform_3f)(loc, v0, v1, v2) };
    }
    pub fn gl_uniform_matrix_4fv(&mut self, loc: i32, count: i32, transpose: bool, value: &[f32]) {
        unsafe { (self.gl_uniform_matrix_4fv)(loc, count, transpose as u8, value.as_ptr()) };
    }
    pub fn gl_depth_func(&mut self, func: u32) {
        unsafe { (self.gl_depth_func)(func) };
    }
    pub fn gl_depth_mask(&mut self, flag: bool) {
        unsafe { (self.gl_depth_mask)(flag as u8) };
    }
    pub fn gl_clear_depthf(&mut self, depth: f32) {
        unsafe { (self.gl_clear_depthf)(depth) };
    }
    pub fn gl_cull_face(&mut self, mode: u32) {
        unsafe { (self.gl_cull_face)(mode) };
    }
    pub fn gl_front_face(&mut self, mode: u32) {
        unsafe { (self.gl_front_face)(mode) };
    }
    pub fn gl_scissor(&mut self, x: i32, y: i32, w: i32, h: i32) {
        unsafe { (self.gl_scissor)(x, y, w, h) };
    }
    pub fn gl_gen_framebuffers(&mut self, count: usize) -> Vec<u32> {
        let mut ids = vec![0u32; count];
        unsafe { (self.gl_gen_framebuffers)(count as c_int, ids.as_mut_ptr()) };
        ids
    }
    pub fn gl_bind_framebuffer(&mut self, target: u32, fbo: u32) {
        unsafe { (self.gl_bind_framebuffer)(target, fbo) };
    }
    pub fn gl_framebuffer_texture_2d(
        &mut self,
        target: u32,
        attachment: u32,
        textarget: u32,
        texture: u32,
        level: i32,
    ) {
        unsafe { (self.gl_framebuffer_texture_2d)(target, attachment, textarget, texture, level) };
    }
    pub fn gl_check_framebuffer_status(&self, target: u32) -> u32 {
        unsafe { (self.gl_check_framebuffer_status)(target) }
    }
    pub fn gl_delete_framebuffers(&mut self, fbos: &[u32]) {
        unsafe { (self.gl_delete_framebuffers)(fbos.len() as c_int, fbos.as_ptr()) };
    }
    pub fn gl_gen_renderbuffers(&mut self, count: usize) -> Vec<u32> {
        let mut ids = vec![0u32; count];
        unsafe { (self.gl_gen_renderbuffers)(count as c_int, ids.as_mut_ptr()) };
        ids
    }
    pub fn gl_bind_renderbuffer(&mut self, target: u32, rbo: u32) {
        unsafe { (self.gl_bind_renderbuffer)(target, rbo) };
    }
    pub fn gl_renderbuffer_storage(&mut self, target: u32, internal_fmt: u32, w: i32, h: i32) {
        unsafe { (self.gl_renderbuffer_storage)(target, internal_fmt, w, h) };
    }
    pub fn gl_framebuffer_renderbuffer(
        &mut self,
        target: u32,
        attachment: u32,
        rb_target: u32,
        rbo: u32,
    ) {
        unsafe { (self.gl_framebuffer_renderbuffer)(target, attachment, rb_target, rbo) };
    }
    pub fn gl_active_texture(&mut self, tex: u32) {
        unsafe { (self.gl_active_texture)(tex) };
    }
    pub fn gl_generate_mipmap(&mut self, target: u32) {
        unsafe { (self.gl_generate_mipmap)(target) };
    }
    pub fn gl_delete_buffers(&mut self, ids: &[u32]) {
        unsafe { (self.gl_delete_buffers)(ids.len() as c_int, ids.as_ptr()) };
    }
    pub fn gl_delete_textures(&mut self, ids: &[u32]) {
        unsafe { (self.gl_delete_textures)(ids.len() as c_int, ids.as_ptr()) };
    }
    pub fn gl_delete_shader(&mut self, shader: u32) {
        unsafe { (self.gl_delete_shader)(shader) };
    }
    pub fn gl_delete_program(&mut self, prog: u32) {
        unsafe { (self.gl_delete_program)(prog) };
    }
    pub fn gl_gen_buffers(&mut self, count: usize) -> Vec<u32> {
        let mut ids = vec![0u32; count];
        unsafe { (self.gl_gen_buffers)(count as c_int, ids.as_mut_ptr()) };
        ids
    }
    pub fn gl_bind_buffer(&mut self, target: u32, buffer: u32) {
        unsafe { (self.gl_bind_buffer)(target, buffer) };
    }
    pub fn gl_buffer_data(&mut self, target: u32, data: &[u8], usage: u32) {
        let ptr = if data.is_empty() { ptr::null() } else { data.as_ptr() as *const c_void };
        unsafe { (self.gl_buffer_data)(target, data.len() as isize, ptr, usage) };
    }
    pub fn gl_buffer_sub_data(&mut self, target: u32, offset: isize, data: &[u8]) {
        if !data.is_empty() {
            unsafe {
                (self.gl_buffer_sub_data)(
                    target,
                    offset,
                    data.len() as isize,
                    data.as_ptr() as *const c_void,
                )
            };
        }
    }
    pub fn gl_gen_vertex_arrays(&mut self, count: usize) -> Vec<u32> {
        let mut ids = vec![0u32; count];
        if let Some(f) = self.gl_gen_vertex_arrays {
            unsafe { f(count as c_int, ids.as_mut_ptr()) };
        }
        ids
    }
    pub fn gl_bind_vertex_array(&mut self, array: u32) {
        if let Some(f) = self.gl_bind_vertex_array {
            unsafe { f(array) };
        }
    }
    pub fn gl_delete_vertex_arrays(&mut self, arrays: &[u32]) {
        if let Some(f) = self.gl_delete_vertex_arrays {
            unsafe { f(arrays.len() as c_int, arrays.as_ptr()) };
        }
    }
    pub fn gl_enable_vertex_attrib_array(&mut self, index: u32) {
        unsafe { (self.gl_enable_vertex_attrib_array)(index) };
    }
    pub fn gl_vertex_attrib_pointer(
        &mut self,
        index: u32,
        size: i32,
        ty: u32,
        normalized: bool,
        stride: i32,
        offset: usize,
    ) {
        unsafe {
            (self.gl_vertex_attrib_pointer)(
                index,
                size,
                ty,
                normalized as u8,
                stride,
                offset as *const c_void,
            )
        };
    }
    pub fn gl_gen_textures(&mut self, count: usize) -> Vec<u32> {
        let mut ids = vec![0u32; count];
        unsafe { (self.gl_gen_textures)(count as c_int, ids.as_mut_ptr()) };
        ids
    }
    pub fn gl_bind_texture(&mut self, target: u32, tex: u32) {
        unsafe { (self.gl_bind_texture)(target, tex) };
    }
    pub fn gl_tex_parameteri(&mut self, target: u32, pname: u32, param: i32) {
        unsafe { (self.gl_tex_parameteri)(target, pname, param) };
    }
    pub fn gl_tex_image_2d(
        &mut self,
        target: u32,
        level: i32,
        internal_format: i32,
        width: i32,
        height: i32,
        border: i32,
        format: u32,
        ty: u32,
        data: Option<&[u8]>,
    ) {
        let ptr = data
            .map(|d| d.as_ptr() as *const c_void)
            .unwrap_or(ptr::null());
        unsafe {
            (self.gl_tex_image_2d)(
                target,
                level,
                internal_format,
                width,
                height,
                border,
                format,
                ty,
                ptr,
            )
        };
    }
    pub fn gl_draw_arrays(&mut self, mode: u32, first: i32, count: i32) {
        unsafe { (self.gl_draw_arrays)(mode, first, count) };
        self.draw_calls += 1;
    }
    pub fn gl_draw_elements(&mut self, mode: u32, count: i32, ty: u32, offset: usize) {
        unsafe { (self.gl_draw_elements)(mode, count, ty, offset as *const c_void) };
        self.draw_calls += 1;
    }
    pub fn gl_draw_arrays_instanced(&mut self, mode: u32, first: i32, count: i32, instances: i32) {
        if let Some(f) = self.gl_draw_arrays_instanced {
            unsafe { f(mode, first, count, instances) };
            self.draw_calls += 1;
        }
    }
    pub fn gl_draw_elements_instanced(
        &mut self,
        mode: u32,
        count: i32,
        ty: u32,
        offset: usize,
        instances: i32,
    ) {
        if let Some(f) = self.gl_draw_elements_instanced {
            unsafe { f(mode, count, ty, offset as *const c_void, instances) };
            self.draw_calls += 1;
        }
    }
    pub fn gl_vertex_attrib_divisor(&mut self, index: u32, divisor: u32) {
        if let Some(f) = self.gl_vertex_attrib_divisor {
            unsafe { f(index, divisor) };
        }
    }
    pub fn gl_bind_buffer_base(&mut self, target: u32, index: u32, buffer: u32) {
        if let Some(f) = self.gl_bind_buffer_base {
            unsafe { f(target, index, buffer) };
        }
    }
    pub fn gl_get_uniform_block_index(&self, program: u32, name: &str) -> u32 {
        let Ok(c) = CString::new(name) else { return u32::MAX };
        if let Some(f) = self.gl_get_uniform_block_index {
            unsafe { f(program, c.as_ptr()) }
        } else {
            u32::MAX
        }
    }
    pub fn gl_uniform_block_binding(&mut self, program: u32, block_index: u32, binding: u32) {
        if let Some(f) = self.gl_uniform_block_binding {
            unsafe { f(program, block_index, binding) };
        }
    }
    pub fn gl_draw_buffers(&mut self, bufs: &[u32]) {
        if let Some(f) = self.gl_draw_buffers {
            unsafe { f(bufs.len() as c_int, bufs.as_ptr()) };
        }
    }
    pub fn gl_tex_storage_2d(&mut self, target: u32, levels: i32, internal_fmt: u32, w: i32, h: i32) {
        if let Some(f) = self.gl_tex_storage_2d {
            unsafe { f(target, levels, internal_fmt, w, h) };
        }
    }
    pub fn gl_compressed_tex_image_2d(
        &mut self,
        target: u32,
        level: i32,
        internal_fmt: u32,
        w: i32,
        h: i32,
        border: i32,
        data: &[u8],
    ) {
        if let Some(f) = self.gl_compressed_tex_image_2d {
            unsafe {
                f(
                    target,
                    level,
                    internal_fmt,
                    w,
                    h,
                    border,
                    data.len() as c_int,
                    data.as_ptr() as *const c_void,
                )
            };
        }
    }
    pub fn gl_has_compute(&self) -> bool {
        self.gl_dispatch_compute.is_some()
    }
    pub fn gl_dispatch_compute(&mut self, num_groups_x: u32, num_groups_y: u32, num_groups_z: u32) {
        if let Some(f) = self.gl_dispatch_compute {
            unsafe { f(num_groups_x, num_groups_y, num_groups_z) };
        }
    }
    pub fn gl_memory_barrier(&mut self, barriers: u32) {
        if let Some(f) = self.gl_memory_barrier {
            unsafe { f(barriers) };
        }
    }
    pub fn gl_bind_buffer_range(
        &mut self,
        target: u32,
        index: u32,
        buffer: u32,
        offset: isize,
        size: isize,
    ) {
        if let Some(f) = self.gl_bind_buffer_range {
            unsafe { f(target, index, buffer, offset, size) };
        }
    }
    pub fn gl_flush(&mut self) {
        unsafe { (self.gl_flush)() };
    }
    pub fn gl_finish(&mut self) {
        unsafe { (self.gl_finish)() };
    }
    pub fn egl_swap_buffers(&mut self) {
        unsafe {
            (self.egl_swap_buffers)(self.display, self.surface);
        }
        self.swaps += 1;
    }

    pub fn readback_rgba(&self) -> Vec<u8> {
        let row_bytes = (self.width * 4) as usize;
        let mut raw = vec![0u8; row_bytes * self.height as usize];
        unsafe {
            (self.gl_finish)();
            (self.gl_read_pixels)(
                0,
                0,
                self.width as c_int,
                self.height as c_int,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                raw.as_mut_ptr() as *mut c_void,
            );
        }
        // Flip vertically from GL bottom-left origin to top-left PNG order.
        let mut flipped = vec![0u8; raw.len()];
        for y in 0..self.height as usize {
            let src_y = self.height as usize - 1 - y;
            flipped[y * row_bytes..(y + 1) * row_bytes]
                .copy_from_slice(&raw[src_y * row_bytes..(src_y + 1) * row_bytes]);
        }
        flipped
    }

    pub fn save_png(&self, path: &Path) -> Result<(usize, usize)> {
        let rgba = self.readback_rgba();
        let total = (self.width * self.height) as usize;
        let non_black = rgba
            .chunks_exact(4)
            .filter(|px| px[0] > 4 || px[1] > 4 || px[2] > 4)
            .count();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let file = File::create(path)?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgba)?;
        Ok((non_black, total))
    }
}

impl Drop for AngleGles {
    fn drop(&mut self) {
        let mut guard = egl_state().lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            (self.egl_make_current)(self.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
            (self.egl_destroy_context)(self.display, self.context);
            (self.egl_destroy_surface)(self.display, self.surface);
            if guard.active_contexts > 0 {
                guard.active_contexts -= 1;
            }
            if guard.active_contexts == 0 {
                (self.egl_terminate)(self.display);
            }
        }
    }
}
