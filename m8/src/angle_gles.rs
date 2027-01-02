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

// Error codes (GLES 2.0/3.x).
pub const GL_NO_ERROR: c_uint = 0;
pub const GL_INVALID_ENUM: c_uint = 0x0500;
pub const GL_INVALID_VALUE: c_uint = 0x0501;
pub const GL_INVALID_OPERATION: c_uint = 0x0502;
pub const GL_OUT_OF_MEMORY: c_uint = 0x0505;
pub const GL_INVALID_FRAMEBUFFER_OPERATION: c_uint = 0x0506;
pub const GL_CONTEXT_LOST: c_uint = 0x0507;

// Shader stages.
pub const GL_FRAGMENT_SHADER: u32 = 0x8B30;
pub const GL_VERTEX_SHADER: u32 = 0x8B31;
pub const GL_COMPUTE_SHADER: u32 = 0x91B9;

// Objects, targets and state pnames.
pub const GL_TEXTURE_2D: u32 = 0x0DE1;
pub const GL_TEXTURE_CUBE_MAP: u32 = 0x8513;
pub const GL_TEXTURE_2D_ARRAY: u32 = 0x8C1A;
pub const GL_TEXTURE0: u32 = 0x84C0;
pub const GL_ARRAY_BUFFER: u32 = 0x8892;
pub const GL_ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
pub const GL_UNIFORM_BUFFER: u32 = 0x8A11;
pub const GL_PIXEL_PACK_BUFFER: u32 = 0x88EB;
pub const GL_STATIC_DRAW: u32 = 0x88E4;
pub const GL_DYNAMIC_DRAW: u32 = 0x88E8;
pub const GL_STREAM_DRAW: u32 = 0x88E0;
pub const GL_FRAMEBUFFER: u32 = 0x8D40;
pub const GL_READ_FRAMEBUFFER: u32 = 0x8CA8;
pub const GL_DRAW_FRAMEBUFFER: u32 = 0x8CA9;
pub const GL_RENDERBUFFER: u32 = 0x8D41;
pub const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
pub const GL_DEPTH_ATTACHMENT: u32 = 0x8D00;
pub const GL_STENCIL_ATTACHMENT: u32 = 0x8D20;
pub const GL_DEPTH_STENCIL_ATTACHMENT: u32 = 0x821A;
pub const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
pub const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
pub const GL_DEPTH_BUFFER_BIT: u32 = 0x0100;
pub const GL_STENCIL_BUFFER_BIT: u32 = 0x0400;
pub const GL_BACK: u32 = 0x0405;
pub const GL_COLOR: u32 = 0x1800;
pub const GL_PACK_ALIGNMENT: u32 = 0x0D05;
pub const GL_UNPACK_ALIGNMENT: u32 = 0x0CF5;
pub const GL_READ_BUFFER: u32 = 0x0C02;

// Pixel formats and types.
pub const GL_RED: u32 = 0x1903;
pub const GL_RG: u32 = 0x8227;
pub const GL_RGB: u32 = 0x1907;
pub const GL_BGRA: u32 = 0x80E1;
pub const GL_UNSIGNED_SHORT: u32 = 0x1403;
pub const GL_UNSIGNED_INT: u32 = 0x1405;
pub const GL_FLOAT: u32 = 0x1406;
pub const GL_HALF_FLOAT: u32 = 0x140B;
pub const GL_UNSIGNED_SHORT_5_6_5: u32 = 0x8363;
pub const GL_UNSIGNED_SHORT_4_4_4_4: u32 = 0x8033;
pub const GL_UNSIGNED_SHORT_5_5_5_1: u32 = 0x8034;
pub const GL_UNSIGNED_INT_2_10_10_10_REV: u32 = 0x8368;

// Sized internal formats.
pub const GL_R8: u32 = 0x8229;
pub const GL_RG8: u32 = 0x822B;
pub const GL_RGB8: u32 = 0x8051;
pub const GL_RGBA8: u32 = 0x8058;
pub const GL_SRGB8_ALPHA8: u32 = 0x8C43;
pub const GL_R16F: u32 = 0x822D;
pub const GL_RG16F: u32 = 0x822F;
pub const GL_RGBA16F: u32 = 0x881A;
pub const GL_R32F: u32 = 0x822E;
pub const GL_RGBA32F: u32 = 0x8814;
pub const GL_R11F_G11F_B10F: u32 = 0x8C3A;
pub const GL_RGB10_A2: u32 = 0x8059;
pub const GL_DEPTH_COMPONENT16: u32 = 0x81A5;
pub const GL_DEPTH_COMPONENT24: u32 = 0x81A6;
pub const GL_DEPTH24_STENCIL8: u32 = 0x88F0;

// Texture parameters.
pub const GL_NEAREST: i32 = 0x2600;
pub const GL_LINEAR: i32 = 0x2601;
pub const GL_LINEAR_MIPMAP_LINEAR: i32 = 0x2703;
pub const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
pub const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
pub const GL_TEXTURE_WRAP_S: u32 = 0x2802;
pub const GL_TEXTURE_WRAP_T: u32 = 0x2803;
pub const GL_CLAMP_TO_EDGE: i32 = 0x812F;
pub const GL_REPEAT: i32 = 0x2901;

// Compressed texture formats (ETC1/ETC2/EAC/ASTC, GLES 2.0 ext + GLES 3.0/3.2 core).
pub const GL_COMPRESSED_R11_EAC: u32 = 0x9270;
pub const GL_COMPRESSED_SIGNED_R11_EAC: u32 = 0x9271;
pub const GL_COMPRESSED_RG11_EAC: u32 = 0x9272;
pub const GL_COMPRESSED_SIGNED_RG11_EAC: u32 = 0x9273;
pub const GL_COMPRESSED_RGB8_ETC2: u32 = 0x9274;
pub const GL_COMPRESSED_SRGB8_ETC2: u32 = 0x9275;
pub const GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2: u32 = 0x9276;
pub const GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2: u32 = 0x9277;
pub const GL_COMPRESSED_RGBA8_ETC2_EAC: u32 = 0x9278;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC: u32 = 0x9279;
pub const GL_ETC1_RGB8_OES: u32 = 0x8D64;
pub const GL_COMPRESSED_RGBA_ASTC_4X4: u32 = 0x93B0;
pub const GL_COMPRESSED_RGBA_ASTC_5X4: u32 = 0x93B1;
pub const GL_COMPRESSED_RGBA_ASTC_5X5: u32 = 0x93B2;
pub const GL_COMPRESSED_RGBA_ASTC_6X5: u32 = 0x93B3;
pub const GL_COMPRESSED_RGBA_ASTC_6X6: u32 = 0x93B4;
pub const GL_COMPRESSED_RGBA_ASTC_8X5: u32 = 0x93B5;
pub const GL_COMPRESSED_RGBA_ASTC_8X6: u32 = 0x93B6;
pub const GL_COMPRESSED_RGBA_ASTC_8X8: u32 = 0x93B7;
pub const GL_COMPRESSED_RGBA_ASTC_10X5: u32 = 0x93B8;
pub const GL_COMPRESSED_RGBA_ASTC_10X6: u32 = 0x93B9;
pub const GL_COMPRESSED_RGBA_ASTC_10X8: u32 = 0x93BA;
pub const GL_COMPRESSED_RGBA_ASTC_10X10: u32 = 0x93BB;
pub const GL_COMPRESSED_RGBA_ASTC_12X10: u32 = 0x93BC;
pub const GL_COMPRESSED_RGBA_ASTC_12X12: u32 = 0x93BD;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_4X4: u32 = 0x93D0;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_5X4: u32 = 0x93D1;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_5X5: u32 = 0x93D2;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_6X5: u32 = 0x93D3;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_6X6: u32 = 0x93D4;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_8X5: u32 = 0x93D5;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_8X6: u32 = 0x93D6;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_8X8: u32 = 0x93D7;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_10X5: u32 = 0x93D8;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_10X6: u32 = 0x93D9;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_10X8: u32 = 0x93DA;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_10X10: u32 = 0x93DB;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_12X10: u32 = 0x93DC;
pub const GL_COMPRESSED_SRGB8_ALPHA8_ASTC_12X12: u32 = 0x93DD;

// Misc queries.
pub const GL_NUM_COMPRESSED_TEXTURE_FORMATS: u32 = 0x86A2;
pub const GL_COMPRESSED_TEXTURE_FORMATS: u32 = 0x86A3;
pub const GL_NUM_EXTENSIONS: u32 = 0x821D;
pub const GL_EXTENSIONS: u32 = 0x1F03;
pub const GL_MAJOR_VERSION: u32 = 0x821B;
pub const GL_MINOR_VERSION: u32 = 0x821C;
pub const GL_SHADING_LANGUAGE_VERSION: u32 = 0x8B8C;
pub const GL_MAX_VERTEX_UNIFORM_BLOCKS: u32 = 0x8A2B;
pub const GL_MAX_FRAGMENT_UNIFORM_BLOCKS: u32 = 0x8A2D;
pub const GL_MAX_UNIFORM_BLOCK_SIZE: u32 = 0x8A30;
pub const GL_MAX_UNIFORM_BUFFER_BINDINGS: u32 = 0x8A2F;
pub const GL_MAX_COMPUTE_WORK_GROUP_INVOCATIONS: u32 = 0x90EB;
pub const GL_MAX_VERTEX_ATTRIBS: u32 = 0x8869;
pub const GL_MAX_TEXTURE_IMAGE_UNITS: u32 = 0x8872;
pub const GL_MAX_DRAW_BUFFERS: u32 = 0x8824;
pub const GL_MAX_SAMPLES: u32 = 0x8D57;
pub const GL_UNIFORM_BUFFER_BINDING: u32 = 0x8A28;
pub const GL_UNIFORM_BUFFER_START: u32 = 0x8A29;
pub const GL_UNIFORM_BUFFER_SIZE: u32 = 0x8A2A;
pub const GL_UNIFORM_BLOCK_BINDING: u32 = 0x8A3F;
pub const GL_UNIFORM_BLOCK_DATA_SIZE: u32 = 0x8A40;
pub const GL_UNIFORM_BLOCK_NAME_LENGTH: u32 = 0x8A41;
pub const GL_UNIFORM_BLOCK_ACTIVE_UNIFORMS: u32 = 0x8A42;
pub const GL_ACTIVE_UNIFORM_BLOCKS: u32 = 0x8A36;
pub const GL_ACTIVE_UNIFORMS: u32 = 0x8B86;
pub const GL_ACTIVE_ATTRIBUTES: u32 = 0x8B89;
pub const GL_BUFFER_SIZE: u32 = 0x8764;
pub const GL_BUFFER_USAGE: u32 = 0x8765;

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
type GlDisableVertexAttribArrayFn = unsafe extern "C" fn(c_uint);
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

type GlGetFloatvFn = unsafe extern "C" fn(c_uint, *mut f32);
type GlGetBooleanvFn = unsafe extern "C" fn(c_uint, *mut u8);
type GlGetStringiFn = unsafe extern "C" fn(c_uint, c_uint) -> *const u8;
type GlGetIntegeriVFn = unsafe extern "C" fn(c_uint, c_uint, *mut c_int);
type GlTexSubImage2DFn =
    unsafe extern "C" fn(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, *const c_void);
type GlCompressedTexSubImage2DFn = unsafe extern "C" fn(
    c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_int, *const c_void,
);
type GlTexParameterfFn = unsafe extern "C" fn(c_uint, c_uint, f32);
type GlTexParameterfvFn = unsafe extern "C" fn(c_uint, c_uint, *const f32);
type GlGetTexParameterivFn = unsafe extern "C" fn(c_uint, c_uint, *mut c_int);
type GlPixelStoreiFn = unsafe extern "C" fn(c_uint, c_int);
type GlReadBufferFn = unsafe extern "C" fn(c_uint);
type GlBindAttribLocationFn = unsafe extern "C" fn(c_uint, c_uint, *const c_char);
type GlGetActiveUniformBlockivFn = unsafe extern "C" fn(c_uint, c_uint, c_uint, *mut c_int);
type GlUniform1fvFn = unsafe extern "C" fn(c_int, c_int, *const f32);
type GlUniform2fvFn = unsafe extern "C" fn(c_int, c_int, *const f32);
type GlUniform3fvFn = unsafe extern "C" fn(c_int, c_int, *const f32);
type GlUniform4fvFn = unsafe extern "C" fn(c_int, c_int, *const f32);
type GlUniform1ivFn = unsafe extern "C" fn(c_int, c_int, *const c_int);
type GlUniform4ivFn = unsafe extern "C" fn(c_int, c_int, *const c_int);
type GlUniformMatrix3fvFn = unsafe extern "C" fn(c_int, c_int, u8, *const f32);
type GlDeleteRenderbuffersFn = unsafe extern "C" fn(c_int, *const c_uint);
type GlGetBufferParameterivFn = unsafe extern "C" fn(c_uint, c_uint, *mut c_int);
type GlBlendColorFn = unsafe extern "C" fn(f32, f32, f32, f32);
type GlBlendEquationFn = unsafe extern "C" fn(c_uint);
type GlHintFn = unsafe extern "C" fn(c_uint, c_uint);

pub const EGL_CONTEXT_LOST: EGLint = 0x300E;
pub const EGL_SUCCESS: EGLint = 0x3000;

/// Compressed texture block description used by HLE size validation and
/// compressed-upload helpers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompressedBlock {
    pub name: &'static str,
    pub block_w: u32,
    pub block_h: u32,
    pub bytes_per_block: u32,
    pub srgb: bool,
    pub alpha: bool,
}

/// Describes a compressed texture format; returns `None` for uncompressed formats.
pub fn compressed_format_info(fmt: u32) -> Option<CompressedBlock> {
    let astc = |rust_name: &'static str, bw: u32, bh: u32, srgb: bool| CompressedBlock {
        name: rust_name,
        block_w: bw,
        block_h: bh,
        bytes_per_block: 16,
        srgb,
        alpha: true,
    };
    Some(match fmt {
        GL_ETC1_RGB8_OES => CompressedBlock {
            name: "ETC1_RGB8_OES",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 8,
            srgb: false,
            alpha: false,
        },
        GL_COMPRESSED_RGB8_ETC2 => CompressedBlock {
            name: "RGB8_ETC2",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 8,
            srgb: false,
            alpha: false,
        },
        GL_COMPRESSED_SRGB8_ETC2 => CompressedBlock {
            name: "SRGB8_ETC2",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 8,
            srgb: true,
            alpha: false,
        },
        GL_COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2 => CompressedBlock {
            name: "RGB8_PUNCHTHROUGH_ALPHA1_ETC2",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 8,
            srgb: false,
            alpha: true,
        },
        GL_COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2 => CompressedBlock {
            name: "SRGB8_PUNCHTHROUGH_ALPHA1_ETC2",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 8,
            srgb: true,
            alpha: true,
        },
        GL_COMPRESSED_RGBA8_ETC2_EAC => CompressedBlock {
            name: "RGBA8_ETC2_EAC",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 16,
            srgb: false,
            alpha: true,
        },
        GL_COMPRESSED_SRGB8_ALPHA8_ETC2_EAC => CompressedBlock {
            name: "SRGB8_ALPHA8_ETC2_EAC",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 16,
            srgb: true,
            alpha: true,
        },
        GL_COMPRESSED_R11_EAC => CompressedBlock {
            name: "R11_EAC",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 8,
            srgb: false,
            alpha: false,
        },
        GL_COMPRESSED_SIGNED_R11_EAC => CompressedBlock {
            name: "SIGNED_R11_EAC",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 8,
            srgb: false,
            alpha: false,
        },
        GL_COMPRESSED_RG11_EAC => CompressedBlock {
            name: "RG11_EAC",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 16,
            srgb: false,
            alpha: false,
        },
        GL_COMPRESSED_SIGNED_RG11_EAC => CompressedBlock {
            name: "SIGNED_RG11_EAC",
            block_w: 4,
            block_h: 4,
            bytes_per_block: 16,
            srgb: false,
            alpha: false,
        },
        GL_COMPRESSED_RGBA_ASTC_4X4 => astc("RGBA_ASTC_4x4", 4, 4, false),
        GL_COMPRESSED_RGBA_ASTC_5X4 => astc("RGBA_ASTC_5x4", 5, 4, false),
        GL_COMPRESSED_RGBA_ASTC_5X5 => astc("RGBA_ASTC_5x5", 5, 5, false),
        GL_COMPRESSED_RGBA_ASTC_6X5 => astc("RGBA_ASTC_6x5", 6, 5, false),
        GL_COMPRESSED_RGBA_ASTC_6X6 => astc("RGBA_ASTC_6x6", 6, 6, false),
        GL_COMPRESSED_RGBA_ASTC_8X5 => astc("RGBA_ASTC_8x5", 8, 5, false),
        GL_COMPRESSED_RGBA_ASTC_8X6 => astc("RGBA_ASTC_8x6", 8, 6, false),
        GL_COMPRESSED_RGBA_ASTC_8X8 => astc("RGBA_ASTC_8x8", 8, 8, false),
        GL_COMPRESSED_RGBA_ASTC_10X5 => astc("RGBA_ASTC_10x5", 10, 5, false),
        GL_COMPRESSED_RGBA_ASTC_10X6 => astc("RGBA_ASTC_10x6", 10, 6, false),
        GL_COMPRESSED_RGBA_ASTC_10X8 => astc("RGBA_ASTC_10x8", 10, 8, false),
        GL_COMPRESSED_RGBA_ASTC_10X10 => astc("RGBA_ASTC_10x10", 10, 10, false),
        GL_COMPRESSED_RGBA_ASTC_12X10 => astc("RGBA_ASTC_12x10", 12, 10, false),
        GL_COMPRESSED_RGBA_ASTC_12X12 => astc("RGBA_ASTC_12x12", 12, 12, false),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_4X4 => astc("SRGB8_ALPHA8_ASTC_4x4", 4, 4, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_5X4 => astc("SRGB8_ALPHA8_ASTC_5x4", 5, 4, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_5X5 => astc("SRGB8_ALPHA8_ASTC_5x5", 5, 5, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_6X5 => astc("SRGB8_ALPHA8_ASTC_6x5", 6, 5, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_6X6 => astc("SRGB8_ALPHA8_ASTC_6x6", 6, 6, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_8X5 => astc("SRGB8_ALPHA8_ASTC_8x5", 8, 5, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_8X6 => astc("SRGB8_ALPHA8_ASTC_8x6", 8, 6, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_8X8 => astc("SRGB8_ALPHA8_ASTC_8x8", 8, 8, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_10X5 => astc("SRGB8_ALPHA8_ASTC_10x5", 10, 5, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_10X6 => astc("SRGB8_ALPHA8_ASTC_10x6", 10, 6, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_10X8 => astc("SRGB8_ALPHA8_ASTC_10x8", 10, 8, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_10X10 => astc("SRGB8_ALPHA8_ASTC_10x10", 10, 10, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_12X10 => astc("SRGB8_ALPHA8_ASTC_12x10", 12, 10, true),
        GL_COMPRESSED_SRGB8_ALPHA8_ASTC_12X12 => astc("SRGB8_ALPHA8_ASTC_12x12", 12, 12, true),
        _ => return None,
    })
}

/// Byte size of a compressed image in `fmt` at `width` x `height`, per the
/// GLES block layout rules (blocks are padded, small mips stay one block).
pub fn compressed_image_size(fmt: u32, width: u32, height: u32) -> Option<usize> {
    let b = compressed_format_info(fmt)?;
    let bw = width.max(1).div_ceil(b.block_w);
    let bh = height.max(1).div_ceil(b.block_h);
    Some((bw * bh * b.bytes_per_block) as usize)
}

/// Layout of a sized internal format as `(format, type, bytes_per_pixel)`.
pub fn internal_format_layout(internal: u32) -> Option<(u32, u32, usize)> {
    Some(match internal {
        GL_R8 => (GL_RED, GL_UNSIGNED_BYTE, 1),
        GL_RG8 => (GL_RG, GL_UNSIGNED_BYTE, 2),
        GL_RGB8 => (GL_RGB, GL_UNSIGNED_BYTE, 3),
        GL_RGBA8 | GL_SRGB8_ALPHA8 => (GL_RGBA, GL_UNSIGNED_BYTE, 4),
        GL_R16F => (GL_RED, GL_HALF_FLOAT, 2),
        GL_RG16F => (GL_RG, GL_HALF_FLOAT, 4),
        GL_RGBA16F => (GL_RGBA, GL_HALF_FLOAT, 8),
        GL_R32F => (GL_RED, GL_FLOAT, 4),
        GL_RGBA32F => (GL_RGBA, GL_FLOAT, 16),
        GL_R11F_G11F_B10F => (GL_RGB, GL_FLOAT, 4),
        GL_RGB10_A2 => (GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV, 4),
        GL_DEPTH_COMPONENT16 => (0x1902, GL_UNSIGNED_SHORT, 2),
        GL_DEPTH_COMPONENT24 => (0x1902, GL_UNSIGNED_INT, 4),
        GL_DEPTH24_STENCIL8 => (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_2_10_10_10_REV, 4),
        _ => match internal {
            0x1903 => (GL_RED, GL_UNSIGNED_BYTE, 1),
            0x1907 => (GL_RGB, GL_UNSIGNED_BYTE, 3),
            0x1908 => (GL_RGBA, GL_UNSIGNED_BYTE, 4),
            0x1902 => (0x1902, GL_UNSIGNED_INT, 4),
            0x84F9 => (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_2_10_10_10_REV, 4),
            0x8D48 => (GL_STENCIL_INDEX, GL_UNSIGNED_BYTE, 1),
            _ => return None,
        },
    })
}

const GL_DEPTH_STENCIL: u32 = 0x84F9;
const GL_STENCIL_INDEX: u32 = 0x1901;
const GL_DEPTH_COMPONENT: u32 = 0x1902;

/// Bytes per pixel for a `(format, type)` pair, used to validate readback buffers.
pub fn pixel_format_bytes(format: u32, ty: u32) -> Option<usize> {
    if ty == GL_UNSIGNED_SHORT_5_6_5 || ty == GL_UNSIGNED_SHORT_4_4_4_4 || ty == GL_UNSIGNED_SHORT_5_5_5_1 {
        return Some(2);
    }
    if ty == GL_UNSIGNED_INT_2_10_10_10_REV && format == GL_RGBA {
        return Some(4);
    }
    let channels = match format {
        GL_RED => 1,
        GL_RG => 2,
        GL_RGB => 3,
        GL_RGBA | GL_BGRA => 4,
        GL_DEPTH_COMPONENT => 1,
        GL_DEPTH_STENCIL => 1,
        _ => return None,
    };
    let elem = match ty {
        GL_UNSIGNED_BYTE => 1,
        GL_UNSIGNED_SHORT | GL_HALF_FLOAT => 2,
        GL_UNSIGNED_INT | GL_FLOAT => 4,
        _ => return None,
    };
    Some(channels * elem)
}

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
    gl_disable_vertex_attrib_array: Option<GlDisableVertexAttribArrayFn>,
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

    gl_get_floatv: Option<GlGetFloatvFn>,
    gl_get_booleanv: Option<GlGetBooleanvFn>,
    gl_get_string_i: Option<GlGetStringiFn>,
    gl_get_integer_i_v: Option<GlGetIntegeriVFn>,
    gl_tex_sub_image_2d: Option<GlTexSubImage2DFn>,
    gl_compressed_tex_sub_image_2d: Option<GlCompressedTexSubImage2DFn>,
    gl_tex_parameterf: Option<GlTexParameterfFn>,
    gl_tex_parameterfv: Option<GlTexParameterfvFn>,
    gl_get_tex_parameteriv: Option<GlGetTexParameterivFn>,
    gl_pixel_store_i: Option<GlPixelStoreiFn>,
    gl_read_buffer: Option<GlReadBufferFn>,
    gl_bind_attrib_location: Option<GlBindAttribLocationFn>,
    gl_get_active_uniform_block_iv: Option<GlGetActiveUniformBlockivFn>,
    gl_uniform_1fv: Option<GlUniform1fvFn>,
    gl_uniform_2fv: Option<GlUniform2fvFn>,
    gl_uniform_3fv: Option<GlUniform3fvFn>,
    gl_uniform_4fv: Option<GlUniform4fvFn>,
    gl_uniform_1iv: Option<GlUniform1ivFn>,
    gl_uniform_4iv: Option<GlUniform4ivFn>,
    gl_uniform_matrix_3fv: Option<GlUniformMatrix3fvFn>,
    gl_delete_renderbuffers: Option<GlDeleteRenderbuffersFn>,
    gl_get_buffer_parameteriv: Option<GlGetBufferParameterivFn>,
    gl_blend_color: Option<GlBlendColorFn>,
    gl_blend_equation: Option<GlBlendEquationFn>,
    gl_hint: Option<GlHintFn>,

    // Context recovery state.
    egl_get_error: EglGetErrorFn,
    egl_create_pbuffer_surface: EglCreatePbufferSurfaceFn,
    egl_create_window_surface: EglCreateWindowSurfaceFn,
    egl_create_context: EglCreateContextFn,
    egl_swap_interval: EglSwapIntervalFn,
    config: EGLConfig,
    window: Option<*mut c_void>,
    vsync: bool,
    gles_minor: i32,
    context_lost: bool,
    pub context_lost_events: u64,
    pub recoveries: u64,

    // Program cache keyed by caller-supplied key (used by `get_or_build_program`).
    program_cache: std::collections::HashMap<String, u32>,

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
            let gl_disable_vertex_attrib_array: Option<GlDisableVertexAttribArrayFn> =
                load_sym(&gles_lib, b"glDisableVertexAttribArray\0").ok();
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

            let gl_get_floatv: Option<GlGetFloatvFn> = load_sym(&gles_lib, b"glGetFloatv\0").ok();
            let gl_get_booleanv: Option<GlGetBooleanvFn> =
                load_sym(&gles_lib, b"glGetBooleanv\0").ok();
            let gl_get_string_i: Option<GlGetStringiFn> =
                load_sym(&gles_lib, b"glGetStringi\0").ok();
            let gl_get_integer_i_v: Option<GlGetIntegeriVFn> =
                load_sym(&gles_lib, b"glGetIntegeri_v\0").ok();
            let gl_tex_sub_image_2d: Option<GlTexSubImage2DFn> =
                load_sym(&gles_lib, b"glTexSubImage2D\0").ok();
            let gl_compressed_tex_sub_image_2d: Option<GlCompressedTexSubImage2DFn> =
                load_sym(&gles_lib, b"glCompressedTexSubImage2D\0").ok();
            let gl_tex_parameterf: Option<GlTexParameterfFn> =
                load_sym(&gles_lib, b"glTexParameterf\0").ok();
            let gl_tex_parameterfv: Option<GlTexParameterfvFn> =
                load_sym(&gles_lib, b"glTexParameterfv\0").ok();
            let gl_get_tex_parameteriv: Option<GlGetTexParameterivFn> =
                load_sym(&gles_lib, b"glGetTexParameteriv\0").ok();
            let gl_pixel_store_i: Option<GlPixelStoreiFn> =
                load_sym(&gles_lib, b"glPixelStorei\0").ok();
            let gl_read_buffer: Option<GlReadBufferFn> =
                load_sym(&gles_lib, b"glReadBuffer\0").ok();
            let gl_bind_attrib_location: Option<GlBindAttribLocationFn> =
                load_sym(&gles_lib, b"glBindAttribLocation\0").ok();
            let gl_get_active_uniform_block_iv: Option<GlGetActiveUniformBlockivFn> =
                load_sym(&gles_lib, b"glGetActiveUniformBlockiv\0").ok();
            let gl_uniform_1fv: Option<GlUniform1fvFn> =
                load_sym(&gles_lib, b"glUniform1fv\0").ok();
            let gl_uniform_2fv: Option<GlUniform2fvFn> =
                load_sym(&gles_lib, b"glUniform2fv\0").ok();
            let gl_uniform_3fv: Option<GlUniform3fvFn> =
                load_sym(&gles_lib, b"glUniform3fv\0").ok();
            let gl_uniform_4fv: Option<GlUniform4fvFn> =
                load_sym(&gles_lib, b"glUniform4fv\0").ok();
            let gl_uniform_1iv: Option<GlUniform1ivFn> =
                load_sym(&gles_lib, b"glUniform1iv\0").ok();
            let gl_uniform_4iv: Option<GlUniform4ivFn> =
                load_sym(&gles_lib, b"glUniform4iv\0").ok();
            let gl_uniform_matrix_3fv: Option<GlUniformMatrix3fvFn> =
                load_sym(&gles_lib, b"glUniformMatrix3fv\0").ok();
            let gl_delete_renderbuffers: Option<GlDeleteRenderbuffersFn> =
                load_sym(&gles_lib, b"glDeleteRenderbuffers\0").ok();
            let gl_get_buffer_parameteriv: Option<GlGetBufferParameterivFn> =
                load_sym(&gles_lib, b"glGetBufferParameteriv\0").ok();
            let gl_blend_color: Option<GlBlendColorFn> =
                load_sym(&gles_lib, b"glBlendColor\0").ok();
            let gl_blend_equation: Option<GlBlendEquationFn> =
                load_sym(&gles_lib, b"glBlendEquation\0").ok();
            let gl_hint: Option<GlHintFn> = load_sym(&gles_lib, b"glHint\0").ok();

            let vendor = gl_string(gl_get_string, GL_VENDOR);
            let renderer = gl_string(gl_get_string, GL_RENDERER);
            let version = gl_string(gl_get_string, GL_VERSION);
            let gles_minor = parse_gles_version(&version)
                .map(|(_, minor)| minor)
                .unwrap_or(if gles_major >= 3 { 0 } else { 0 });
            if let Some(f) = gl_pixel_store_i {
                f(GL_PACK_ALIGNMENT, 1);
                f(GL_UNPACK_ALIGNMENT, 1);
            }
            // Consume any error raised by probing optional entry points.
            while gl_get_error() != 0 {}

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
                gl_disable_vertex_attrib_array,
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
                gl_get_floatv,
                gl_get_booleanv,
                gl_get_string_i,
                gl_get_integer_i_v,
                gl_tex_sub_image_2d,
                gl_compressed_tex_sub_image_2d,
                gl_tex_parameterf,
                gl_tex_parameterfv,
                gl_get_tex_parameteriv,
                gl_pixel_store_i,
                gl_read_buffer,
                gl_bind_attrib_location,
                gl_get_active_uniform_block_iv,
                gl_uniform_1fv,
                gl_uniform_2fv,
                gl_uniform_3fv,
                gl_uniform_4fv,
                gl_uniform_1iv,
                gl_uniform_4iv,
                gl_uniform_matrix_3fv,
                gl_delete_renderbuffers,
                gl_get_buffer_parameteriv,
                gl_blend_color,
                gl_blend_equation,
                gl_hint,
                egl_get_error,
                egl_create_pbuffer_surface,
                egl_create_window_surface,
                egl_create_context,
                egl_swap_interval,
                config,
                window: native_window,
                vsync,
                gles_minor,
                context_lost: false,
                context_lost_events: 0,
                recoveries: 0,
                program_cache: std::collections::HashMap::new(),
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
    pub fn gl_disable_vertex_attrib_array(&mut self, index: u32) {
        if let Some(f) = self.gl_disable_vertex_attrib_array {
            unsafe { f(index) };
        }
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
        let ok = unsafe { (self.egl_swap_buffers)(self.display, self.surface) };
        self.swaps += 1;
        if ok == 0 {
            let err = unsafe { (self.egl_get_error)() };
            if err == EGL_CONTEXT_LOST {
                self.mark_context_lost();
            }
        }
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

/// Parses `"OpenGL ES 3.2 (ANGLE ...)"` (or `"OpenGL ES 2.0"`) into `(major, minor)`.
pub fn parse_gles_version(version: &str) -> Option<(i32, i32)> {
    let rest = version.trim().strip_prefix("OpenGL ES ")?;
    let mut parts = rest.split(|c: char| !c.is_ascii_digit());
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor))
}

/// GLES feature level, ordered so `Es32` satisfies `>= Es31` etc.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum GlesVersion {
    Es20,
    Es30,
    Es31,
    Es32,
}

impl GlesVersion {
    pub fn from_pair(major: i32, minor: i32) -> GlesVersion {
        match (major, minor) {
            (m, n) if m > 3 || (m == 3 && n >= 2) => GlesVersion::Es32,
            (3, 1) => GlesVersion::Es31,
            (3, _) => GlesVersion::Es30,
            _ => GlesVersion::Es20,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            GlesVersion::Es20 => "GLES 2.0",
            GlesVersion::Es30 => "GLES 3.0",
            GlesVersion::Es31 => "GLES 3.1",
            GlesVersion::Es32 => "GLES 3.2",
        }
    }
    pub fn number(self) -> (i32, i32) {
        match self {
            GlesVersion::Es20 => (2, 0),
            GlesVersion::Es30 => (3, 0),
            GlesVersion::Es31 => (3, 1),
            GlesVersion::Es32 => (3, 2),
        }
    }
    /// `#version` preamble required by this feature level's GLSL dialect.
    pub fn glsl_preamble(self) -> &'static str {
        match self {
            GlesVersion::Es20 => "",
            GlesVersion::Es30 => "#version 300 es\n",
            GlesVersion::Es31 => "#version 310 es\n",
            GlesVersion::Es32 => "#version 320 es\n",
        }
    }
}

/// Shader stage kinds mapped to their GL enum values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderStage {
    Vertex,
    Fragment,
    Compute,
}

impl ShaderStage {
    pub fn gl_enum(self) -> u32 {
        match self {
            ShaderStage::Vertex => GL_VERTEX_SHADER,
            ShaderStage::Fragment => GL_FRAGMENT_SHADER,
            ShaderStage::Compute => GL_COMPUTE_SHADER,
        }
    }
    pub fn from_gl_enum(v: u32) -> Option<ShaderStage> {
        match v {
            GL_VERTEX_SHADER => Some(ShaderStage::Vertex),
            GL_FRAGMENT_SHADER => Some(ShaderStage::Fragment),
            GL_COMPUTE_SHADER => Some(ShaderStage::Compute),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ShaderStage::Vertex => "vertex",
            ShaderStage::Fragment => "fragment",
            ShaderStage::Compute => "compute",
        }
    }
    pub fn gles_version(self) -> GlesVersion {
        match self {
            ShaderStage::Compute => GlesVersion::Es31,
            _ => GlesVersion::Es20,
        }
    }
}

/// One HLE thunk symbol and the minimum GLES feature level that provides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlesThunkSpec {
    pub name: &'static str,
    pub version: GlesVersion,
}

const fn thunk(name: &'static str, version: GlesVersion) -> GlesThunkSpec {
    GlesThunkSpec { name, version }
}

use GlesVersion::{Es20, Es30, Es31, Es32};

/// HLE thunk mapping table covering GLES 2.0, 3.0, 3.1 and 3.2 entry points.
/// Mirrors the `libGLESv2.so` / `libGLESv3.so` dispatch arms in `hle_thunks.rs`
/// and adds the post-3.0 symbols the thunk layer can adopt.
pub const GLES_THUNKS: &[GlesThunkSpec] = &[
    // ---- GLES 2.0 core ----
    thunk("glActiveTexture", Es20),
    thunk("glAttachShader", Es20),
    thunk("glBindAttribLocation", Es20),
    thunk("glBindBuffer", Es20),
    thunk("glBindFramebuffer", Es20),
    thunk("glBindRenderbuffer", Es20),
    thunk("glBindTexture", Es20),
    thunk("glBlendColor", Es20),
    thunk("glBlendEquation", Es20),
    thunk("glBlendEquationSeparate", Es20),
    thunk("glBlendFunc", Es20),
    thunk("glBlendFuncSeparate", Es20),
    thunk("glBufferData", Es20),
    thunk("glBufferSubData", Es20),
    thunk("glCheckFramebufferStatus", Es20),
    thunk("glClear", Es20),
    thunk("glClearColor", Es20),
    thunk("glClearDepthf", Es20),
    thunk("glClearStencil", Es20),
    thunk("glColorMask", Es20),
    thunk("glCompileShader", Es20),
    thunk("glCompressedTexImage2D", Es20),
    thunk("glCompressedTexSubImage2D", Es20),
    thunk("glCopyTexImage2D", Es20),
    thunk("glCopyTexSubImage2D", Es20),
    thunk("glCreateProgram", Es20),
    thunk("glCreateShader", Es20),
    thunk("glCullFace", Es20),
    thunk("glDeleteBuffers", Es20),
    thunk("glDeleteFramebuffers", Es20),
    thunk("glDeleteProgram", Es20),
    thunk("glDeleteRenderbuffers", Es20),
    thunk("glDeleteShader", Es20),
    thunk("glDeleteTextures", Es20),
    thunk("glDepthFunc", Es20),
    thunk("glDepthMask", Es20),
    thunk("glDepthRangef", Es20),
    thunk("glDetachShader", Es20),
    thunk("glDisable", Es20),
    thunk("glDisableVertexAttribArray", Es20),
    thunk("glDrawArrays", Es20),
    thunk("glDrawElements", Es20),
    thunk("glEnable", Es20),
    thunk("glEnableVertexAttribArray", Es20),
    thunk("glFinish", Es20),
    thunk("glFlush", Es20),
    thunk("glFramebufferRenderbuffer", Es20),
    thunk("glFramebufferTexture2D", Es20),
    thunk("glFrontFace", Es20),
    thunk("glGenBuffers", Es20),
    thunk("glGenFramebuffers", Es20),
    thunk("glGenRenderbuffers", Es20),
    thunk("glGenTextures", Es20),
    thunk("glGenerateMipmap", Es20),
    thunk("glGetActiveAttrib", Es20),
    thunk("glGetActiveUniform", Es20),
    thunk("glGetAttribLocation", Es20),
    thunk("glGetBooleanv", Es20),
    thunk("glGetBufferParameteriv", Es20),
    thunk("glGetError", Es20),
    thunk("glGetFloatv", Es20),
    thunk("glGetFramebufferAttachmentParameteriv", Es20),
    thunk("glGetIntegerv", Es20),
    thunk("glGetProgramInfoLog", Es20),
    thunk("glGetProgramiv", Es20),
    thunk("glGetRenderbufferParameteriv", Es20),
    thunk("glGetShaderInfoLog", Es20),
    thunk("glGetShaderPrecisionFormat", Es20),
    thunk("glGetShaderSource", Es20),
    thunk("glGetShaderiv", Es20),
    thunk("glGetString", Es20),
    thunk("glGetTexParameteriv", Es20),
    thunk("glGetUniformLocation", Es20),
    thunk("glGetVertexAttribiv", Es20),
    thunk("glHint", Es20),
    thunk("glIsBuffer", Es20),
    thunk("glIsEnabled", Es20),
    thunk("glIsFramebuffer", Es20),
    thunk("glIsProgram", Es20),
    thunk("glIsRenderbuffer", Es20),
    thunk("glIsShader", Es20),
    thunk("glIsTexture", Es20),
    thunk("glLineWidth", Es20),
    thunk("glLinkProgram", Es20),
    thunk("glPixelStorei", Es20),
    thunk("glPolygonOffset", Es20),
    thunk("glReadPixels", Es20),
    thunk("glRenderbufferStorage", Es20),
    thunk("glSampleCoverage", Es20),
    thunk("glScissor", Es20),
    thunk("glShaderSource", Es20),
    thunk("glStencilFunc", Es20),
    thunk("glStencilFuncSeparate", Es20),
    thunk("glStencilMask", Es20),
    thunk("glStencilMaskSeparate", Es20),
    thunk("glStencilOp", Es20),
    thunk("glStencilOpSeparate", Es20),
    thunk("glTexImage2D", Es20),
    thunk("glTexParameterf", Es20),
    thunk("glTexParameterfv", Es20),
    thunk("glTexParameteri", Es20),
    thunk("glTexParameteriv", Es20),
    thunk("glTexSubImage2D", Es20),
    thunk("glUniform1f", Es20),
    thunk("glUniform1fv", Es20),
    thunk("glUniform1i", Es20),
    thunk("glUniform1iv", Es20),
    thunk("glUniform2f", Es20),
    thunk("glUniform2fv", Es20),
    thunk("glUniform2i", Es20),
    thunk("glUniform3f", Es20),
    thunk("glUniform3fv", Es20),
    thunk("glUniform3i", Es20),
    thunk("glUniform4f", Es20),
    thunk("glUniform4fv", Es20),
    thunk("glUniform4i", Es20),
    thunk("glUniformMatrix2fv", Es20),
    thunk("glUniformMatrix3fv", Es20),
    thunk("glUniformMatrix4fv", Es20),
    thunk("glUseProgram", Es20),
    thunk("glValidateProgram", Es20),
    thunk("glVertexAttrib1f", Es20),
    thunk("glVertexAttrib2f", Es20),
    thunk("glVertexAttrib3f", Es20),
    thunk("glVertexAttrib4f", Es20),
    thunk("glVertexAttrib4fv", Es20),
    thunk("glVertexAttribPointer", Es20),
    thunk("glViewport", Es20),
    // ---- GLES 3.0 core ----
    thunk("glBeginQuery", Es30),
    thunk("glBeginTransformFeedback", Es30),
    thunk("glBindBufferBase", Es30),
    thunk("glBindBufferRange", Es30),
    thunk("glBindFragDataLocation", Es30),
    thunk("glBindSampler", Es30),
    thunk("glBindTransformFeedback", Es30),
    thunk("glBindVertexArray", Es30),
    thunk("glBlitFramebuffer", Es30),
    thunk("glClearBufferfi", Es30),
    thunk("glClearBufferfv", Es30),
    thunk("glClearBufferiv", Es30),
    thunk("glClearBufferuiv", Es30),
    thunk("glCompressedTexImage3D", Es30),
    thunk("glCompressedTexSubImage3D", Es30),
    thunk("glCopyTexSubImage3D", Es30),
    thunk("glDeleteSamplers", Es30),
    thunk("glDeleteTransformFeedbacks", Es30),
    thunk("glDeleteVertexArrays", Es30),
    thunk("glDrawArraysInstanced", Es30),
    thunk("glDrawBuffers", Es30),
    thunk("glDrawElementsInstanced", Es30),
    thunk("glEndQuery", Es30),
    thunk("glEndTransformFeedback", Es30),
    thunk("glFlushMappedBufferRange", Es30),
    thunk("glFramebufferTextureLayer", Es30),
    thunk("glGenQueries", Es30),
    thunk("glGenSamplers", Es30),
    thunk("glGenTransformFeedbacks", Es30),
    thunk("glGenVertexArrays", Es30),
    thunk("glGetActiveUniformBlockName", Es30),
    thunk("glGetActiveUniformBlockiv", Es30),
    thunk("glGetActiveUniformsiv", Es30),
    thunk("glGetBufferPointerv", Es30),
    thunk("glGetFragDataLocation", Es30),
    thunk("glGetIntegeri_v", Es30),
    thunk("glGetProgramBinary", Es30),
    thunk("glGetQueryObjectuiv", Es30),
    thunk("glGetQueryiv", Es30),
    thunk("glGetSamplerParameterfv", Es30),
    thunk("glGetSamplerParameteriv", Es30),
    thunk("glGetStringi", Es30),
    thunk("glGetTexLevelParameteriv", Es30),
    thunk("glGetTransformFeedbackVarying", Es30),
    thunk("glGetUniformBlockIndex", Es30),
    thunk("glGetUniformIndices", Es30),
    thunk("glGetUniformuiv", Es30),
    thunk("glGetVertexAttribIiv", Es30),
    thunk("glInvalidateFramebuffer", Es30),
    thunk("glInvalidateSubFramebuffer", Es30),
    thunk("glIsQuery", Es30),
    thunk("glIsSampler", Es30),
    thunk("glIsTransformFeedback", Es30),
    thunk("glIsVertexArray", Es30),
    thunk("glMapBufferRange", Es30),
    thunk("glPauseTransformFeedback", Es30),
    thunk("glProgramBinary", Es30),
    thunk("glProgramParameteri", Es30),
    thunk("glReadBuffer", Es30),
    thunk("glRenderbufferStorageMultisample", Es30),
    thunk("glResumeTransformFeedback", Es30),
    thunk("glSamplerParameterf", Es30),
    thunk("glSamplerParameteri", Es30),
    thunk("glTexImage3D", Es30),
    thunk("glTexStorage2D", Es30),
    thunk("glTexStorage3D", Es30),
    thunk("glTexSubImage3D", Es30),
    thunk("glTransformFeedbackVaryings", Es30),
    thunk("glUniform1ui", Es30),
    thunk("glUniform2ui", Es30),
    thunk("glUniform3ui", Es30),
    thunk("glUniform4ui", Es30),
    thunk("glUniformBlockBinding", Es30),
    thunk("glUniformMatrix2x3fv", Es30),
    thunk("glUniformMatrix2x4fv", Es30),
    thunk("glUniformMatrix3x2fv", Es30),
    thunk("glUniformMatrix3x4fv", Es30),
    thunk("glUniformMatrix4x2fv", Es30),
    thunk("glUniformMatrix4x3fv", Es30),
    thunk("glUnmapBuffer", Es30),
    thunk("glVertexAttribDivisor", Es30),
    thunk("glVertexAttribIPointer", Es30),
    // ---- GLES 3.1 core ----
    thunk("glAtomicCounter", Es31),
    thunk("glBindImageTexture", Es31),
    thunk("glDispatchCompute", Es31),
    thunk("glDispatchComputeIndirect", Es31),
    thunk("glDrawArraysIndirect", Es31),
    thunk("glDrawElementsIndirect", Es31),
    thunk("glGetActiveAtomicCounterBufferiv", Es31),
    thunk("glGetBooleani_v", Es31),
    thunk("glGetMultisamplefv", Es31),
    thunk("glGetProgramInterfaceiv", Es31),
    thunk("glGetProgramResourceIndex", Es31),
    thunk("glGetProgramResourceLocation", Es31),
    thunk("glGetProgramResourceName", Es31),
    thunk("glGetProgramResourceiv", Es31),
    thunk("glGetTexLevelParameterfv", Es31),
    thunk("glMemoryBarrier", Es31),
    thunk("glSampleMaski", Es31),
    thunk("glShaderStorageBlockBinding", Es31),
    thunk("glTexStorage2DMultisample", Es31),
    thunk("glTexStorage3DMultisample", Es31),
    // ---- GLES 3.2 core ----
    thunk("glBlendBarrier", Es32),
    thunk("glBlendEquationSeparatei", Es32),
    thunk("glBlendEquationi", Es32),
    thunk("glBlendFuncSeparatei", Es32),
    thunk("glBlendFunci", Es32),
    thunk("glColorMaski", Es32),
    thunk("glCopyImageSubData", Es32),
    thunk("glDebugMessageCallback", Es32),
    thunk("glDebugMessageControl", Es32),
    thunk("glDebugMessageInsert", Es32),
    thunk("glDisablei", Es32),
    thunk("glEnablei", Es32),
    thunk("glGetDebugMessageLog", Es32),
    thunk("glGetGraphicsResetStatus", Es32),
    thunk("glGetObjectLabel", Es32),
    thunk("glGetObjectPtrLabel", Es32),
    thunk("glGetPointerv", Es32),
    thunk("glGetSamplerParameterIiv", Es32),
    thunk("glGetSamplerParameterIuiv", Es32),
    thunk("glGetTexParameterIiv", Es32),
    thunk("glGetTexParameterIuiv", Es32),
    thunk("glGetnUniformfv", Es32),
    thunk("glGetnUniformiv", Es32),
    thunk("glGetnUniformuiv", Es32),
    thunk("glIsEnabledi", Es32),
    thunk("glMinSampleShading", Es32),
    thunk("glObjectLabel", Es32),
    thunk("glObjectPtrLabel", Es32),
    thunk("glPatchParameteri", Es32),
    thunk("glPopDebugGroup", Es32),
    thunk("glPrimitiveBoundingBox", Es32),
    thunk("glPushDebugGroup", Es32),
    thunk("glReadnPixels", Es32),
    thunk("glSamplerParameterIiv", Es32),
    thunk("glSamplerParameterIuiv", Es32),
    thunk("glTexBuffer", Es32),
    thunk("glTexBufferRange", Es32),
    thunk("glTexParameterIiv", Es32),
    thunk("glTexParameterIuiv", Es32),
];

/// Minimum GLES feature level for an HLE thunk symbol, if the table knows it.
pub fn gles_thunk_version(symbol: &str) -> Option<GlesVersion> {
    GLES_THUNKS
        .iter()
        .find(|t| t.name == symbol)
        .map(|t| t.version)
}

/// All thunk names available at or below `version` (i.e. what a context of that
/// level must be able to resolve).
pub fn gles_thunks_at_most(version: GlesVersion) -> Vec<&'static str> {
    GLES_THUNKS
        .iter()
        .filter(|t| t.version <= version)
        .map(|t| t.name)
        .collect()
}

/// Argument value for the host-side GLES thunk dispatcher.
#[derive(Clone, Debug)]
pub enum GlesArg {
    Int(i64),
    UInt(u64),
    Float(f32),
    Str(String),
    Bytes(Vec<u8>),
}

impl GlesArg {
    fn as_u64(&self) -> u64 {
        match self {
            GlesArg::Int(v) => *v as u64,
            GlesArg::UInt(v) => *v,
            GlesArg::Float(v) => *v as u64,
            GlesArg::Str(_) | GlesArg::Bytes(_) => 0,
        }
    }
    fn as_i64(&self) -> i64 {
        match self {
            GlesArg::Int(v) => *v,
            GlesArg::UInt(v) => *v as i64,
            GlesArg::Float(v) => *v as i64,
            GlesArg::Str(_) | GlesArg::Bytes(_) => 0,
        }
    }
    fn as_i32(&self) -> i32 {
        self.as_i64() as i32
    }
    fn as_f32(&self) -> f32 {
        match self {
            GlesArg::Float(v) => *v,
            GlesArg::Int(v) => *v as f32,
            GlesArg::UInt(v) => *v as f32,
            GlesArg::Str(_) | GlesArg::Bytes(_) => 0.0,
        }
    }
    fn as_str(&self) -> &str {
        match self {
            GlesArg::Str(s) => s,
            _ => "",
        }
    }
    fn as_bytes(&self) -> &[u8] {
        match self {
            GlesArg::Bytes(b) => b,
            _ => &[],
        }
    }
}

fn decode_f32s(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn decode_i32s(bytes: &[u8]) -> Vec<i32> {
    bytes
        .chunks_exact(4)
        .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

impl AngleGles {
    pub fn gles_version(&self) -> (i32, i32) {
        (self.gles_major, self.gles_minor)
    }

    pub fn gles_feature_level(&self) -> GlesVersion {
        GlesVersion::from_pair(self.gles_major, self.gles_minor)
    }

    pub fn supports_gles(&self, major: i32, minor: i32) -> bool {
        self.gles_feature_level() >= GlesVersion::from_pair(major, minor)
    }

    pub fn extensions(&self) -> Vec<String> {
        let count = self.gl_get_integerv(GL_NUM_EXTENSIONS);
        if count > 0 {
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count as u32 {
                let s = self.gl_get_string_i(GL_EXTENSIONS, i);
                if !s.is_empty() {
                    out.push(s);
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
        self.gl_get_string_value(GL_EXTENSIONS)
            .split_whitespace()
            .map(|s| s.to_string())
            .collect()
    }

    pub fn has_extension(&self, ext: &str) -> bool {
        self.extensions().iter().any(|e| e == ext)
    }

    /// Colours of an error code for diagnostics.
    pub fn error_name(code: u32) -> &'static str {
        match code {
            GL_NO_ERROR => "GL_NO_ERROR",
            GL_INVALID_ENUM => "GL_INVALID_ENUM",
            GL_INVALID_VALUE => "GL_INVALID_VALUE",
            GL_INVALID_OPERATION => "GL_INVALID_OPERATION",
            GL_OUT_OF_MEMORY => "GL_OUT_OF_MEMORY",
            GL_INVALID_FRAMEBUFFER_OPERATION => "GL_INVALID_FRAMEBUFFER_OPERATION",
            GL_CONTEXT_LOST => "GL_CONTEXT_LOST",
            _ => "GL_UNKNOWN_ERROR",
        }
    }

    /// Drains every pending GL error (stops at 16 to bound runaway loops).
    pub fn drain_gl_errors(&self) -> Vec<u32> {
        let mut errs = Vec::new();
        loop {
            let e = self.gl_get_error();
            if e == GL_NO_ERROR {
                break;
            }
            errs.push(e);
            if errs.len() >= 16 {
                break;
            }
        }
        errs
    }

    /// Drains errors and converts any finding into an `anyhow` error naming `site`.
    pub fn check_gl_error(&self, site: &str) -> Result<()> {
        let errs = self.drain_gl_errors();
        if errs.is_empty() {
            return Ok(());
        }
        let names: Vec<&str> = errs.iter().map(|e| Self::error_name(*e)).collect();
        bail!("GL error at {site}: {}", names.join(", "));
    }

    pub fn clear_gl_errors(&self) -> usize {
        self.drain_gl_errors().len()
    }

    // ---- Context loss / recovery ----

    pub fn is_context_lost(&self) -> bool {
        self.context_lost
    }

    pub fn mark_context_lost(&mut self) {
        if !self.context_lost {
            self.context_lost = true;
            self.context_lost_events += 1;
        }
    }

    /// Test hook simulating a driver reset; the next `recover_if_lost` rebuilds EGL state.
    pub fn simulate_context_loss(&mut self) {
        self.mark_context_lost();
    }

    /// Returns `false` when the context is lost (explicitly marked or reported by EGL).
    pub fn check_context_health(&mut self) -> bool {
        if self.context_lost {
            return false;
        }
        let e = unsafe { (self.egl_get_error)() };
        if e == EGL_CONTEXT_LOST {
            self.mark_context_lost();
            return false;
        }
        true
    }

    /// Tears down and recreates the EGL context/surface on the existing display.
    /// GL object state (textures, buffers, programs) does not survive a real loss.
    pub fn recover(&mut self) -> Result<()> {
        unsafe {
            (self.egl_make_current)(self.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
            (self.egl_destroy_context)(self.display, self.context);
            (self.egl_destroy_surface)(self.display, self.surface);
            self.context = EGL_NO_CONTEXT;
            self.surface = EGL_NO_SURFACE;

            let surface = if let Some(hwnd) = self.window {
                let attrs = [EGL_NONE];
                (self.egl_create_window_surface)(self.display, self.config, hwnd, attrs.as_ptr())
            } else {
                let attrs = [
                    EGL_WIDTH,
                    self.width as EGLint,
                    EGL_HEIGHT,
                    self.height as EGLint,
                    EGL_NONE,
                ];
                (self.egl_create_pbuffer_surface)(self.display, self.config, attrs.as_ptr())
            };
            if surface == EGL_NO_SURFACE {
                bail!(
                    "context recovery: eglCreatePbuffer/WindowSurface failed (err={:#x})",
                    (self.egl_get_error)()
                );
            }
            let ctx_attrs = [EGL_CONTEXT_CLIENT_VERSION, self.gles_major, EGL_NONE];
            let ctx = (self.egl_create_context)(
                self.display,
                self.config,
                EGL_NO_CONTEXT,
                ctx_attrs.as_ptr(),
            );
            if ctx == EGL_NO_CONTEXT {
                (self.egl_destroy_surface)(self.display, surface);
                bail!(
                    "context recovery: eglCreateContext failed (err={:#x})",
                    (self.egl_get_error)()
                );
            }
            if (self.egl_make_current)(self.display, surface, surface, ctx) == 0 {
                (self.egl_destroy_context)(self.display, ctx);
                (self.egl_destroy_surface)(self.display, surface);
                bail!(
                    "context recovery: eglMakeCurrent failed (err={:#x})",
                    (self.egl_get_error)()
                );
            }
            self.surface = surface;
            self.context = ctx;
            if self.window.is_some() {
                (self.egl_swap_interval)(self.display, if self.vsync { 1 } else { 0 });
            }
            if let Some(f) = self.gl_pixel_store_i {
                f(GL_PACK_ALIGNMENT, 1);
                f(GL_UNPACK_ALIGNMENT, 1);
            }
            (self.gl_viewport)(0, 0, self.width as c_int, self.height as c_int);
        }
        self.vendor = self.gl_get_string_value(GL_VENDOR).to_string();
        self.renderer = self.gl_get_string_value(GL_RENDERER).to_string();
        self.version = self.gl_get_string_value(GL_VERSION).to_string();
        if let Some((maj, min)) = parse_gles_version(&self.version) {
            self.gles_major = maj;
            self.gles_minor = min;
        }
        // Programs created before the loss are gone; drop cached handles.
        self.program_cache.clear();
        self.context_lost = false;
        self.recoveries += 1;
        self.clear_gl_errors();
        Ok(())
    }

    /// Recovers only if the context is marked lost; returns whether a recovery ran.
    pub fn recover_if_lost(&mut self) -> Result<bool> {
        if !self.context_lost {
            return Ok(false);
        }
        self.recover()?;
        Ok(true)
    }

    // ---- Shader stages / program building ----

    /// Compiles one shader stage and returns its shader handle.
    pub fn compile_shader_stage(&mut self, stage: ShaderStage, src: &str) -> Result<u32> {
        let shader = self.gl_create_shader(stage.gl_enum());
        if shader == 0 {
            bail!("glCreateShader({}) returned 0", stage.name());
        }
        self.gl_shader_source(shader, src);
        if let Err(e) = self.gl_compile_shader(shader) {
            self.gl_delete_shader(shader);
            return Err(e);
        }
        if let Err(e) = self.check_gl_error("compile_shader_stage") {
            self.gl_delete_shader(shader);
            return Err(e);
        }
        Ok(shader)
    }

    /// Compiles and links a multi-stage program from `(stage, source)` pairs.
    pub fn build_program(&mut self, sources: &[(ShaderStage, &str)]) -> Result<u32> {
        self.build_program_bound(sources, &[])
    }

    /// Like `build_program`, binding attribute locations before the link.
    pub fn build_program_bound(
        &mut self,
        sources: &[(ShaderStage, &str)],
        attrib_bindings: &[(&str, u32)],
    ) -> Result<u32> {
        if sources.is_empty() {
            bail!("build_program requires at least one shader stage");
        }
        let mut shaders = Vec::with_capacity(sources.len());
        for (stage, src) in sources {
            match self.compile_shader_stage(*stage, src) {
                Ok(s) => shaders.push(s),
                Err(e) => {
                    for s in &shaders {
                        self.gl_delete_shader(*s);
                    }
                    return Err(e);
                }
            }
        }
        let program = self.gl_create_program();
        if program == 0 {
            for s in &shaders {
                self.gl_delete_shader(*s);
            }
            bail!("glCreateProgram returned 0");
        }
        for s in &shaders {
            self.gl_attach_shader(program, *s);
        }
        if let Some(f) = self.gl_bind_attrib_location {
            for (name, loc) in attrib_bindings {
                if let Ok(c) = CString::new(*name) {
                    unsafe { f(program, *loc, c.as_ptr()) };
                }
            }
        }
        let link = self.gl_link_program(program);
        for s in shaders {
            self.gl_delete_shader(s);
        }
        if let Err(e) = link {
            self.gl_delete_program(program);
            return Err(e);
        }
        if let Err(e) = self.check_gl_error("build_program") {
            self.gl_delete_program(program);
            return Err(e);
        }
        Ok(program)
    }

    /// Builds a program at most once per `cache_key` (e.g. `"basic:v1"`).
    pub fn get_or_build_program(
        &mut self,
        cache_key: &str,
        sources: &[(ShaderStage, &str)],
    ) -> Result<u32> {
        if let Some(&p) = self.program_cache.get(cache_key) {
            if p != 0 {
                return Ok(p);
            }
        }
        let p = self.build_program(sources)?;
        self.program_cache.insert(cache_key.to_string(), p);
        Ok(p)
    }

    pub fn cached_program(&self, cache_key: &str) -> Option<u32> {
        self.program_cache.get(cache_key).copied()
    }

    // ---- Uniform blocks and uniform arrays ----

    pub fn gl_get_active_uniform_block_iv(&self, program: u32, block: u32, pname: u32) -> i32 {
        let mut val: c_int = 0;
        if let Some(f) = self.gl_get_active_uniform_block_iv {
            unsafe { f(program, block, pname, &mut val) };
        }
        val
    }

    /// Queries the data size in bytes of a named uniform block, if present.
    pub fn uniform_block_size(&self, program: u32, block_name: &str) -> Option<i32> {
        let idx = self.gl_get_uniform_block_index(program, block_name);
        if idx == u32::MAX {
            return None;
        }
        let size = self.gl_get_active_uniform_block_iv(program, idx, GL_UNIFORM_BLOCK_DATA_SIZE);
        if size > 0 {
            Some(size)
        } else {
            None
        }
    }

    /// Resolves and assigns `binding` for the uniform block `block_name`.
    pub fn bind_uniform_block(&mut self, program: u32, block_name: &str, binding: u32) -> Result<()> {
        let idx = self.gl_get_uniform_block_index(program, block_name);
        if idx == u32::MAX {
            bail!("uniform block '{block_name}' not found in program {program}");
        }
        self.gl_uniform_block_binding(program, idx, binding);
        self.check_gl_error("bind_uniform_block")
    }

    /// Uploads a uniform buffer and binds it to `binding` as GL_UNIFORM_BUFFER.
    pub fn bind_uniform_buffer_data(&mut self, binding: u32, data: &[u8]) -> Result<u32> {
        let buf = self.gl_gen_buffers(1)[0];
        self.gl_bind_buffer(GL_UNIFORM_BUFFER, buf);
        self.gl_buffer_data(GL_UNIFORM_BUFFER, data, GL_STATIC_DRAW);
        self.gl_bind_buffer_base(GL_UNIFORM_BUFFER, binding, buf);
        self.check_gl_error("bind_uniform_buffer_data")?;
        Ok(buf)
    }

    pub fn gl_uniform_1fv(&mut self, loc: i32, data: &[f32]) {
        if let Some(f) = self.gl_uniform_1fv {
            unsafe { f(loc, data.len() as c_int, data.as_ptr()) };
        }
    }

    pub fn gl_uniform_2fv(&mut self, loc: i32, data: &[f32]) {
        if let Some(f) = self.gl_uniform_2fv {
            unsafe { f(loc, (data.len() / 2) as c_int, data.as_ptr()) };
        }
    }

    pub fn gl_uniform_3fv(&mut self, loc: i32, data: &[f32]) {
        if let Some(f) = self.gl_uniform_3fv {
            unsafe { f(loc, (data.len() / 3) as c_int, data.as_ptr()) };
        }
    }

    pub fn gl_uniform_4fv(&mut self, loc: i32, data: &[f32]) {
        if let Some(f) = self.gl_uniform_4fv {
            unsafe { f(loc, (data.len() / 4) as c_int, data.as_ptr()) };
        }
    }

    pub fn gl_uniform_1iv(&mut self, loc: i32, data: &[i32]) {
        if let Some(f) = self.gl_uniform_1iv {
            unsafe { f(loc, data.len() as c_int, data.as_ptr()) };
        }
    }

    pub fn gl_uniform_4iv(&mut self, loc: i32, data: &[i32]) {
        if let Some(f) = self.gl_uniform_4iv {
            unsafe { f(loc, (data.len() / 4) as c_int, data.as_ptr()) };
        }
    }

    pub fn gl_uniform_matrix_3fv(&mut self, loc: i32, count: i32, transpose: bool, value: &[f32]) {
        if let Some(f) = self.gl_uniform_matrix_3fv {
            unsafe { f(loc, count, transpose as u8, value.as_ptr()) };
        }
    }

    // ---- glGet* surfaces ----

    pub fn gl_get_floatv(&self, pname: u32) -> f32 {
        let mut val: f32 = 0.0;
        if let Some(f) = self.gl_get_floatv {
            unsafe { f(pname, &mut val) };
        }
        val
    }

    pub fn gl_get_booleanv(&self, pname: u32) -> bool {
        let mut val: u8 = 0;
        if let Some(f) = self.gl_get_booleanv {
            unsafe { f(pname, &mut val) };
        }
        val != 0
    }

    /// `glGetStringi` for indexed string queries (GL_EXTENSIONS on GLES 3.0+).
    pub fn gl_get_string_i(&self, name: u32, index: u32) -> String {
        if let Some(f) = self.gl_get_string_i {
            unsafe {
                let p = f(name, index);
                if p.is_null() {
                    return String::new();
                }
                return CStr::from_ptr(p as *const c_char)
                    .to_string_lossy()
                    .into_owned();
            }
        }
        String::new()
    }

    pub fn gl_get_integer_i_v(&self, target: u32, index: u32) -> i32 {
        let mut val: c_int = 0;
        if let Some(f) = self.gl_get_integer_i_v {
            unsafe { f(target, index, &mut val) };
        }
        val
    }

    /// `glGetIntegerv` writing `n` integers into a local buffer.
    pub fn gl_get_integerv_n(&self, pname: u32, n: usize) -> Vec<i32> {
        let mut vals = vec![0 as c_int; n.max(1)];
        unsafe { (self.gl_get_integerv)(pname, vals.as_mut_ptr()) };
        vals.truncate(n);
        vals
    }

    pub fn gl_get_buffer_parameteriv(&self, target: u32, pname: u32) -> i32 {
        let mut val: c_int = 0;
        if let Some(f) = self.gl_get_buffer_parameteriv {
            unsafe { f(target, pname, &mut val) };
        }
        val
    }

    pub fn gl_get_tex_parameteriv(&self, target: u32, pname: u32) -> i32 {
        let mut val: c_int = 0;
        if let Some(f) = self.gl_get_tex_parameteriv {
            unsafe { f(target, pname, &mut val) };
        }
        val
    }

    /// Formats advertised by the driver via GL_COMPRESSED_TEXTURE_FORMATS.
    pub fn supported_compressed_formats(&self) -> Vec<u32> {
        let count = self.gl_get_integerv(GL_NUM_COMPRESSED_TEXTURE_FORMATS);
        if count <= 0 {
            return Vec::new();
        }
        self.gl_get_integerv_n(GL_COMPRESSED_TEXTURE_FORMATS, count as usize)
            .into_iter()
            .map(|v| v as u32)
            .collect()
    }

    pub fn supports_compressed_format(&self, fmt: u32) -> bool {
        self.supported_compressed_formats().contains(&fmt)
    }

    // ---- Textures ----

    pub fn gl_tex_sub_image_2d(
        &mut self,
        target: u32,
        level: i32,
        xoffset: i32,
        yoffset: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        data: &[u8],
    ) {
        if let Some(f) = self.gl_tex_sub_image_2d {
            let p = if data.is_empty() {
                ptr::null()
            } else {
                data.as_ptr() as *const c_void
            };
            unsafe { f(target, level, xoffset, yoffset, width, height, format, ty, p) };
        }
    }

    pub fn gl_compressed_tex_sub_image_2d(
        &mut self,
        target: u32,
        level: i32,
        xoffset: i32,
        yoffset: i32,
        width: i32,
        height: i32,
        format: u32,
        data: &[u8],
    ) {
        if let Some(f) = self.gl_compressed_tex_sub_image_2d {
            unsafe {
                f(
                    target,
                    level,
                    xoffset,
                    yoffset,
                    width,
                    height,
                    format,
                    data.len() as c_int,
                    data.as_ptr() as *const c_void,
                )
            };
        }
    }

    pub fn gl_tex_parameterf(&mut self, target: u32, pname: u32, param: f32) {
        if let Some(f) = self.gl_tex_parameterf {
            unsafe { f(target, pname, param) };
        }
    }

    pub fn gl_tex_parameterfv(&mut self, target: u32, pname: u32, params: &[f32]) {
        if let Some(f) = self.gl_tex_parameterfv {
            unsafe { f(target, pname, params.as_ptr()) };
        }
    }

    pub fn gl_pixel_store_i(&mut self, pname: u32, param: i32) {
        if let Some(f) = self.gl_pixel_store_i {
            unsafe { f(pname, param) };
        }
    }

    pub fn gl_read_buffer(&mut self, mode: u32) {
        if let Some(f) = self.gl_read_buffer {
            unsafe { f(mode) };
        }
    }

    /// Allocates a 2D texture described by a sized internal format and uploads
    /// `pixels` (empty uploads create an uninitialised texture).
    pub fn upload_texture_2d(
        &mut self,
        width: i32,
        height: i32,
        internal_format: u32,
        pixels: &[u8],
    ) -> Result<u32> {
        let Some((format, ty, bpp)) = internal_format_layout(internal_format) else {
            bail!("unsupported internal format {internal_format:#x}");
        };
        let expected = width.max(0) as usize * height.max(0) as usize * bpp;
        if !pixels.is_empty() && pixels.len() < expected {
            bail!(
                "texture upload has {} bytes but {width}x{height} {internal_format:#x} needs {expected}",
                pixels.len()
            );
        }
        let tex = self.gl_gen_textures(1)[0];
        if tex == 0 {
            bail!("glGenTextures returned 0");
        }
        self.gl_bind_texture(GL_TEXTURE_2D, tex);
        self.gl_tex_image_2d(
            GL_TEXTURE_2D,
            0,
            internal_format as i32,
            width,
            height,
            0,
            format,
            ty,
            if pixels.is_empty() {
                None
            } else {
                Some(pixels)
            },
        );
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        self.check_gl_error("upload_texture_2d")?;
        Ok(tex)
    }

    /// Uploads a block-compressed texture after validating the block layout size.
    pub fn upload_compressed_texture_2d(
        &mut self,
        width: i32,
        height: i32,
        internal_format: u32,
        data: &[u8],
    ) -> Result<u32> {
        let Some(expected) = compressed_image_size(internal_format, width as u32, height as u32)
        else {
            bail!("unsupported compressed format {internal_format:#x}");
        };
        if data.len() < expected {
            bail!(
                "compressed upload has {} bytes but {width}x{height} {internal_format:#x} needs {expected}",
                data.len()
            );
        }
        let tex = self.gl_gen_textures(1)[0];
        if tex == 0 {
            bail!("glGenTextures returned 0");
        }
        self.gl_bind_texture(GL_TEXTURE_2D, tex);
        self.gl_compressed_tex_image_2d(GL_TEXTURE_2D, 0, internal_format, width, height, 0, data);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        self.check_gl_error("upload_compressed_texture_2d")?;
        Ok(tex)
    }

    // ---- Framebuffer helpers ----

    pub fn fbo_complete(&self, target: u32) -> bool {
        self.gl_check_framebuffer_status(target) == GL_FRAMEBUFFER_COMPLETE
    }

    /// Creates a texture-backed colour FBO and binds it as GL_FRAMEBUFFER.
    pub fn create_color_fbo(
        &mut self,
        width: i32,
        height: i32,
        internal_format: u32,
    ) -> Result<(u32, u32)> {
        let (format, ty, _) = internal_format_layout(internal_format)
            .ok_or_else(|| anyhow::anyhow!("unsupported FBO colour format {internal_format:#x}"))?;
        let tex = self.gl_gen_textures(1)[0];
        if tex == 0 {
            bail!("glGenTextures returned 0");
        }
        self.gl_bind_texture(GL_TEXTURE_2D, tex);
        self.gl_tex_image_2d(
            GL_TEXTURE_2D,
            0,
            internal_format as i32,
            width,
            height,
            0,
            format,
            ty,
            None,
        );
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        self.gl_tex_parameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        let fbo = self.gl_gen_framebuffers(1)[0];
        if fbo == 0 {
            bail!("glGenFramebuffers returned 0");
        }
        self.gl_bind_framebuffer(GL_FRAMEBUFFER, fbo);
        self.gl_framebuffer_texture_2d(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        let status = self.gl_check_framebuffer_status(GL_FRAMEBUFFER);
        if status != GL_FRAMEBUFFER_COMPLETE {
            self.gl_bind_framebuffer(GL_FRAMEBUFFER, 0);
            self.gl_delete_framebuffers(&[fbo]);
            self.gl_delete_textures(&[tex]);
            bail!("colour FBO incomplete ({status:#x}) for {internal_format:#x}");
        }
        self.check_gl_error("create_color_fbo")?;
        Ok((fbo, tex))
    }

    /// Attaches a depth (or depth/stencil) renderbuffer to the bound framebuffer.
    pub fn attach_depth_renderbuffer(
        &mut self,
        width: i32,
        height: i32,
        format: u32,
    ) -> Result<u32> {
        let rbo = self.gl_gen_renderbuffers(1)[0];
        if rbo == 0 {
            bail!("glGenRenderbuffers returned 0");
        }
        self.gl_bind_renderbuffer(GL_RENDERBUFFER, rbo);
        self.gl_renderbuffer_storage(GL_RENDERBUFFER, format, width, height);
        let attachment = if format == GL_DEPTH24_STENCIL8 || format == 0x88F0 {
            GL_DEPTH_STENCIL_ATTACHMENT
        } else {
            GL_DEPTH_ATTACHMENT
        };
        self.gl_framebuffer_renderbuffer(GL_FRAMEBUFFER, attachment, GL_RENDERBUFFER, rbo);
        let status = self.gl_check_framebuffer_status(GL_FRAMEBUFFER);
        if status != GL_FRAMEBUFFER_COMPLETE {
            self.gl_delete_renderbuffers(&[rbo]);
            bail!("depth FBO incomplete ({status:#x})");
        }
        self.check_gl_error("attach_depth_renderbuffer")?;
        Ok(rbo)
    }

    pub fn gl_delete_renderbuffers(&mut self, rbos: &[u32]) {
        if let Some(f) = self.gl_delete_renderbuffers {
            unsafe { f(rbos.len() as c_int, rbos.as_ptr()) };
        }
    }

    pub fn gl_blend_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        if let Some(f) = self.gl_blend_color {
            unsafe { f(r, g, b, a) };
        }
    }

    pub fn gl_blend_equation(&mut self, mode: u32) {
        if let Some(f) = self.gl_blend_equation {
            unsafe { f(mode) };
        }
    }

    pub fn gl_hint(&mut self, target: u32, mode: u32) {
        if let Some(f) = self.gl_hint {
            unsafe { f(target, mode) };
        }
    }

    pub fn gl_bind_attrib_location(&mut self, program: u32, index: u32, name: &str) {
        if let Some(f) = self.gl_bind_attrib_location {
            if let Ok(c) = CString::new(name) {
                unsafe { f(program, index, c.as_ptr()) };
            }
        }
    }

    // ---- Readback ----

    /// Raw `glReadPixels` into a caller buffer, validating the buffer length and
    /// checking for GL errors afterwards.
    pub fn gl_read_pixels_into(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        out: &mut [u8],
    ) -> Result<()> {
        let bpp = pixel_format_bytes(format, ty)
            .ok_or_else(|| anyhow::anyhow!("unsupported readback format/type {format:#x}/{ty:#x}"))?;
        let needed = width.max(0) as usize * height.max(0) as usize * bpp;
        if out.len() < needed {
            bail!(
                "glReadPixels buffer is {} bytes, needs {needed} for {width}x{height}",
                out.len()
            );
        }
        unsafe {
            (self.gl_finish)();
            (self.gl_read_pixels)(
                x,
                y,
                width,
                height,
                format,
                ty,
                out.as_mut_ptr() as *mut c_void,
            );
        }
        self.check_gl_error("glReadPixels")
    }

    /// Reads an RGBA/UNSIGNED_BYTE region from the currently bound read framebuffer.
    pub fn readback_rgba_region(
        &self,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        flip: bool,
    ) -> Result<Vec<u8>> {
        let row = (width * 4) as usize;
        let mut raw = vec![0u8; row * height as usize];
        self.gl_read_pixels_into(
            x,
            y,
            width as i32,
            height as i32,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            &mut raw,
        )?;
        if !flip {
            return Ok(raw);
        }
        let mut flipped = vec![0u8; raw.len()];
        for y in 0..height as usize {
            let src = height as usize - 1 - y;
            flipped[y * row..(y + 1) * row].copy_from_slice(&raw[src * row..(src + 1) * row]);
        }
        Ok(flipped)
    }

    /// Reads the bound offscreen framebuffer (top-left PNG order).
    pub fn readback_fbo_rgba(&self, width: u32, height: u32) -> Result<Vec<u8>> {
        self.readback_rgba_region(0, 0, width, height, true)
    }

    /// Error-checked default-framebuffer readback in top-left PNG order.
    pub fn readback_rgba_checked(&self) -> Result<Vec<u8>> {
        self.readback_rgba_region(0, 0, self.width, self.height, true)
    }

    // ---- HLE thunk coverage ----

    /// Whether the loaded context backs `symbol` (loaded entry point and the
    /// context feature level satisfies the symbol's minimum GLES version).
    pub fn supports_thunk(&self, symbol: &str) -> bool {
        let Some(required) = gles_thunk_version(symbol) else {
            return false;
        };
        required <= self.gles_feature_level() && self.has_thunk_impl(symbol)
    }

    fn has_thunk_impl(&self, symbol: &str) -> bool {
        match symbol {
            "glGetString" | "glGetIntegerv" | "glGetError" | "glViewport" | "glClearColor"
            | "glClear" | "glEnable" | "glDisable" | "glBlendFunc" | "glBlendFuncSeparate"
            | "glColorMask" | "glCreateShader" | "glShaderSource" | "glCompileShader"
            | "glGetShaderiv" | "glGetShaderInfoLog" | "glCreateProgram" | "glAttachShader"
            | "glLinkProgram" | "glGetProgramiv" | "glGetProgramInfoLog" | "glUseProgram"
            | "glGetAttribLocation" | "glGetUniformLocation" | "glUniform1f" | "glUniform1i"
            | "glUniform2f" | "glUniform3f" | "glUniform4f" | "glUniformMatrix4fv"
            | "glDepthFunc" | "glDepthMask" | "glClearDepthf" | "glCullFace" | "glFrontFace"
            | "glScissor" | "glGenFramebuffers" | "glBindFramebuffer" | "glFramebufferTexture2D"
            | "glCheckFramebufferStatus" | "glDeleteFramebuffers" | "glGenRenderbuffers"
            | "glBindRenderbuffer" | "glRenderbufferStorage" | "glFramebufferRenderbuffer"
            | "glActiveTexture" | "glGenerateMipmap" | "glDeleteBuffers" | "glDeleteTextures"
            | "glDeleteShader" | "glDeleteProgram" | "glGenBuffers" | "glBindBuffer"
            | "glBufferData" | "glBufferSubData" | "glEnableVertexAttribArray"
            | "glVertexAttribPointer" | "glGenTextures" | "glBindTexture" | "glTexParameteri"
            | "glTexImage2D" | "glDrawArrays" | "glDrawElements" | "glFlush" | "glFinish"
            | "glReadPixels" => true,
            "glGenVertexArrays" => self.gl_gen_vertex_arrays.is_some(),
            "glBindVertexArray" => self.gl_bind_vertex_array.is_some(),
            "glDeleteVertexArrays" => self.gl_delete_vertex_arrays.is_some(),
            "glDrawArraysInstanced" => self.gl_draw_arrays_instanced.is_some(),
            "glDrawElementsInstanced" => self.gl_draw_elements_instanced.is_some(),
            "glVertexAttribDivisor" => self.gl_vertex_attrib_divisor.is_some(),
            "glDisableVertexAttribArray" => self.gl_disable_vertex_attrib_array.is_some(),
            "glBindBufferBase" => self.gl_bind_buffer_base.is_some(),
            "glBindBufferRange" => self.gl_bind_buffer_range.is_some(),
            "glGetUniformBlockIndex" => self.gl_get_uniform_block_index.is_some(),
            "glUniformBlockBinding" => self.gl_uniform_block_binding.is_some(),
            "glGetActiveUniformBlockiv" => self.gl_get_active_uniform_block_iv.is_some(),
            "glDrawBuffers" => self.gl_draw_buffers.is_some(),
            "glTexStorage2D" => self.gl_tex_storage_2d.is_some(),
            "glCompressedTexImage2D" => self.gl_compressed_tex_image_2d.is_some(),
            "glCompressedTexSubImage2D" => self.gl_compressed_tex_sub_image_2d.is_some(),
            "glDispatchCompute" => self.gl_dispatch_compute.is_some(),
            "glMemoryBarrier" => self.gl_memory_barrier.is_some(),
            "glMapBufferRange" => self.gl_map_buffer_range.is_some(),
            "glUnmapBuffer" => self.gl_unmap_buffer.is_some(),
            "glGetFloatv" => self.gl_get_floatv.is_some(),
            "glGetBooleanv" => self.gl_get_booleanv.is_some(),
            "glGetStringi" => self.gl_get_string_i.is_some(),
            "glGetIntegeri_v" => self.gl_get_integer_i_v.is_some(),
            "glTexSubImage2D" => self.gl_tex_sub_image_2d.is_some(),
            "glTexParameterf" => self.gl_tex_parameterf.is_some(),
            "glTexParameterfv" => self.gl_tex_parameterfv.is_some(),
            "glGetTexParameteriv" => self.gl_get_tex_parameteriv.is_some(),
            "glPixelStorei" => self.gl_pixel_store_i.is_some(),
            "glReadBuffer" => self.gl_read_buffer.is_some(),
            "glBindAttribLocation" => self.gl_bind_attrib_location.is_some(),
            "glUniform1fv" => self.gl_uniform_1fv.is_some(),
            "glUniform2fv" => self.gl_uniform_2fv.is_some(),
            "glUniform3fv" => self.gl_uniform_3fv.is_some(),
            "glUniform4fv" => self.gl_uniform_4fv.is_some(),
            "glUniform1iv" => self.gl_uniform_1iv.is_some(),
            "glUniform4iv" => self.gl_uniform_4iv.is_some(),
            "glUniformMatrix3fv" => self.gl_uniform_matrix_3fv.is_some(),
            "glDeleteRenderbuffers" => self.gl_delete_renderbuffers.is_some(),
            "glGetBufferParameteriv" => self.gl_get_buffer_parameteriv.is_some(),
            "glBlendColor" => self.gl_blend_color.is_some(),
            "glBlendEquation" => self.gl_blend_equation.is_some(),
            "glHint" => self.gl_hint.is_some(),
            _ => false,
        }
    }

    /// Table-driven dispatch for HLE GLES thunks. Pointer arguments are modelled
    /// as `Bytes`/`Str` payloads and pointer-out arguments as `Int`/`UInt`
    /// descriptors returned by the call; the guest-memory thunk layer converts
    /// between these and guest addresses.
    pub fn dispatch_gles(&mut self, symbol: &str, args: &[GlesArg]) -> Result<u64> {
        let required = gles_thunk_version(symbol)
            .ok_or_else(|| anyhow::anyhow!("unknown GLES thunk '{symbol}'"))?;
        if required > self.gles_feature_level() {
            bail!(
                "{symbol} requires {} but the context is {}",
                required.label(),
                self.gles_feature_level().label()
            );
        }
        if !self.has_thunk_impl(symbol) {
            bail!("{symbol} is not backed by the loaded ANGLE context");
        }
        let u = |i: usize| args.get(i).map(|a| a.as_u64()).unwrap_or(0);
        let i = |idx: usize| args.get(idx).map(|a| a.as_i32()).unwrap_or(0);
        let f = |idx: usize| args.get(idx).map(|a| a.as_f32()).unwrap_or(0.0);
        let s = |idx: usize| args.get(idx).map(|a| a.as_str()).unwrap_or("");
        let b = |idx: usize| args.get(idx).map(|a| a.as_bytes()).unwrap_or(&[][..]);

        let ret: u64 = match symbol {
            "glGetError" => self.gl_get_error() as u64,
            "glGetIntegerv" => self.gl_get_integerv(u(0) as u32) as i64 as u64,
            "glGetFloatv" => self.gl_get_floatv(u(0) as u32).to_bits() as u64,
            "glGetBooleanv" => self.gl_get_booleanv(u(0) as u32) as u64,
            "glGetStringi" => 0,
            "glGetIntegeri_v" => self.gl_get_integer_i_v(u(0) as u32, u(1) as u32) as i64 as u64,
            "glViewport" => {
                self.gl_viewport(i(0), i(1), i(2), i(3));
                0
            }
            "glClearColor" => {
                self.gl_clear_color(f(0), f(1), f(2), f(3));
                0
            }
            "glClear" => {
                self.gl_clear(u(0) as u32);
                0
            }
            "glEnable" => {
                self.gl_enable(u(0) as u32);
                0
            }
            "glDisable" => {
                self.gl_disable(u(0) as u32);
                0
            }
            "glBlendFunc" => {
                self.gl_blend_func(u(0) as u32, u(1) as u32);
                0
            }
            "glBlendFuncSeparate" => {
                self.gl_blend_func_separate(u(0) as u32, u(1) as u32, u(2) as u32, u(3) as u32);
                0
            }
            "glBlendColor" => {
                self.gl_blend_color(f(0), f(1), f(2), f(3));
                0
            }
            "glBlendEquation" => {
                self.gl_blend_equation(u(0) as u32);
                0
            }
            "glColorMask" => {
                self.gl_color_mask(u(0) != 0, u(1) != 0, u(2) != 0, u(3) != 0);
                0
            }
            "glHint" => {
                self.gl_hint(u(0) as u32, u(1) as u32);
                0
            }
            "glDepthFunc" => {
                self.gl_depth_func(u(0) as u32);
                0
            }
            "glDepthMask" => {
                self.gl_depth_mask(u(0) != 0);
                0
            }
            "glClearDepthf" => {
                self.gl_clear_depthf(f(0));
                0
            }
            "glCullFace" => {
                self.gl_cull_face(u(0) as u32);
                0
            }
            "glFrontFace" => {
                self.gl_front_face(u(0) as u32);
                0
            }
            "glScissor" => {
                self.gl_scissor(i(0), i(1), i(2), i(3));
                0
            }
            "glPixelStorei" => {
                self.gl_pixel_store_i(u(0) as u32, i(1));
                0
            }
            "glCreateShader" => self.gl_create_shader(u(0) as u32) as u64,
            "glShaderSource" => {
                self.gl_shader_source(u(0) as u32, s(1));
                0
            }
            "glCompileShader" => {
                self.gl_compile_shader(u(0) as u32)?;
                0
            }
            "glGetShaderiv" => self.gl_get_shaderiv(u(0) as u32, u(1) as u32) as i64 as u64,
            "glCreateProgram" => self.gl_create_program() as u64,
            "glAttachShader" => {
                self.gl_attach_shader(u(0) as u32, u(1) as u32);
                0
            }
            "glBindAttribLocation" => {
                self.gl_bind_attrib_location(u(0) as u32, u(1) as u32, s(2));
                0
            }
            "glLinkProgram" => {
                self.gl_link_program(u(0) as u32)?;
                0
            }
            "glGetProgramiv" => self.gl_get_programiv(u(0) as u32, u(1) as u32) as i64 as u64,
            "glUseProgram" => {
                self.gl_use_program(u(0) as u32);
                0
            }
            "glDeleteShader" => {
                self.gl_delete_shader(u(0) as u32);
                0
            }
            "glDeleteProgram" => {
                self.gl_delete_program(u(0) as u32);
                0
            }
            "glGetAttribLocation" => self.gl_get_attrib_location(u(0) as u32, s(1)) as i64 as u64,
            "glGetUniformLocation" => self.gl_get_uniform_location(u(0) as u32, s(1)) as i64 as u64,
            "glUniform1f" => {
                self.gl_uniform_1f(i(0), f(1));
                0
            }
            "glUniform1i" => {
                self.gl_uniform_1i(i(0), i(1));
                0
            }
            "glUniform2f" => {
                self.gl_uniform_2f(i(0), f(1), f(2));
                0
            }
            "glUniform3f" => {
                self.gl_uniform_3f(i(0), f(1), f(2), f(3));
                0
            }
            "glUniform4f" => {
                self.gl_uniform_4f(i(0), f(1), f(2), f(3), f(4));
                0
            }
            "glUniform1fv" => {
                let vals = decode_f32s(b(1));
                self.gl_uniform_1fv(i(0), &vals);
                0
            }
            "glUniform2fv" => {
                let vals = decode_f32s(b(1));
                self.gl_uniform_2fv(i(0), &vals);
                0
            }
            "glUniform3fv" => {
                let vals = decode_f32s(b(1));
                self.gl_uniform_3fv(i(0), &vals);
                0
            }
            "glUniform4fv" => {
                let vals = decode_f32s(b(1));
                self.gl_uniform_4fv(i(0), &vals);
                0
            }
            "glUniform1iv" => {
                let vals = decode_i32s(b(1));
                self.gl_uniform_1iv(i(0), &vals);
                0
            }
            "glUniform4iv" => {
                let vals = decode_i32s(b(1));
                self.gl_uniform_4iv(i(0), &vals);
                0
            }
            "glUniformMatrix3fv" => {
                let vals = decode_f32s(b(3));
                self.gl_uniform_matrix_3fv(i(0), i(1), u(2) != 0, &vals);
                0
            }
            "glUniformMatrix4fv" => {
                let vals = decode_f32s(b(3));
                self.gl_uniform_matrix_4fv(i(0), i(1), u(2) != 0, &vals);
                0
            }
            "glGenBuffers" => self.gl_gen_buffers(u(0) as usize).first().copied().unwrap_or(0) as u64,
            "glBindBuffer" => {
                self.gl_bind_buffer(u(0) as u32, u(1) as u32);
                0
            }
            "glBufferData" => {
                self.gl_buffer_data(u(0) as u32, b(1), u(2) as u32);
                0
            }
            "glBufferSubData" => {
                self.gl_buffer_sub_data(u(0) as u32, i(1) as isize, b(2));
                0
            }
            "glDeleteBuffers" => {
                let ids: Vec<u32> = decode_i32s(b(0)).into_iter().map(|v| v as u32).collect();
                self.gl_delete_buffers(&ids);
                0
            }
            "glGetBufferParameteriv" => {
                self.gl_get_buffer_parameteriv(u(0) as u32, u(1) as u32) as i64 as u64
            }
            "glGenVertexArrays" => {
                self.gl_gen_vertex_arrays(u(0) as usize).first().copied().unwrap_or(0) as u64
            }
            "glBindVertexArray" => {
                self.gl_bind_vertex_array(u(0) as u32);
                0
            }
            "glDeleteVertexArrays" => {
                let ids: Vec<u32> = decode_i32s(b(0)).into_iter().map(|v| v as u32).collect();
                self.gl_delete_vertex_arrays(&ids);
                0
            }
            "glEnableVertexAttribArray" => {
                self.gl_enable_vertex_attrib_array(u(0) as u32);
                0
            }
            "glDisableVertexAttribArray" => {
                self.gl_disable_vertex_attrib_array(u(0) as u32);
                0
            }
            "glVertexAttribPointer" => {
                self.gl_vertex_attrib_pointer(
                    u(0) as u32,
                    i(1),
                    u(2) as u32,
                    u(3) != 0,
                    i(4),
                    i(5) as usize,
                );
                0
            }
            "glVertexAttribDivisor" => {
                self.gl_vertex_attrib_divisor(u(0) as u32, u(1) as u32);
                0
            }
            "glGenTextures" => self.gl_gen_textures(u(0) as usize).first().copied().unwrap_or(0) as u64,
            "glBindTexture" => {
                self.gl_bind_texture(u(0) as u32, u(1) as u32);
                0
            }
            "glTexParameteri" => {
                self.gl_tex_parameteri(u(0) as u32, u(1) as u32, i(2));
                0
            }
            "glTexParameterf" => {
                self.gl_tex_parameterf(u(0) as u32, u(1) as u32, f(2));
                0
            }
            "glTexImage2D" => {
                let data = b(8);
                self.gl_tex_image_2d(
                    u(0) as u32,
                    i(1),
                    i(2),
                    i(3),
                    i(4),
                    i(5),
                    u(6) as u32,
                    u(7) as u32,
                    if data.is_empty() { None } else { Some(data) },
                );
                0
            }
            "glTexSubImage2D" => {
                self.gl_tex_sub_image_2d(
                    u(0) as u32,
                    i(1),
                    i(2),
                    i(3),
                    i(4),
                    i(5),
                    u(6) as u32,
                    u(7) as u32,
                    b(8),
                );
                0
            }
            "glCompressedTexImage2D" => {
                self.gl_compressed_tex_image_2d(
                    u(0) as u32,
                    i(1),
                    u(2) as u32,
                    i(3),
                    i(4),
                    i(5),
                    b(6),
                );
                0
            }
            "glCompressedTexSubImage2D" => {
                self.gl_compressed_tex_sub_image_2d(
                    u(0) as u32,
                    i(1),
                    i(2),
                    i(3),
                    i(4),
                    i(5),
                    u(6) as u32,
                    b(7),
                );
                0
            }
            "glActiveTexture" => {
                self.gl_active_texture(u(0) as u32);
                0
            }
            "glGenerateMipmap" => {
                self.gl_generate_mipmap(u(0) as u32);
                0
            }
            "glDeleteTextures" => {
                let ids: Vec<u32> = decode_i32s(b(0)).into_iter().map(|v| v as u32).collect();
                self.gl_delete_textures(&ids);
                0
            }
            "glGetTexParameteriv" => {
                self.gl_get_tex_parameteriv(u(0) as u32, u(1) as u32) as i64 as u64
            }
            "glGenFramebuffers" => {
                self.gl_gen_framebuffers(u(0) as usize).first().copied().unwrap_or(0) as u64
            }
            "glBindFramebuffer" => {
                self.gl_bind_framebuffer(u(0) as u32, u(1) as u32);
                0
            }
            "glFramebufferTexture2D" => {
                self.gl_framebuffer_texture_2d(u(0) as u32, u(1) as u32, u(2) as u32, u(3) as u32, i(4));
                0
            }
            "glCheckFramebufferStatus" => self.gl_check_framebuffer_status(u(0) as u32) as u64,
            "glDeleteFramebuffers" => {
                let ids: Vec<u32> = decode_i32s(b(0)).into_iter().map(|v| v as u32).collect();
                self.gl_delete_framebuffers(&ids);
                0
            }
            "glGenRenderbuffers" => {
                self.gl_gen_renderbuffers(u(0) as usize).first().copied().unwrap_or(0) as u64
            }
            "glBindRenderbuffer" => {
                self.gl_bind_renderbuffer(u(0) as u32, u(1) as u32);
                0
            }
            "glRenderbufferStorage" => {
                self.gl_renderbuffer_storage(u(0) as u32, u(1) as u32, i(2), i(3));
                0
            }
            "glFramebufferRenderbuffer" => {
                self.gl_framebuffer_renderbuffer(u(0) as u32, u(1) as u32, u(2) as u32, u(3) as u32);
                0
            }
            "glDeleteRenderbuffers" => {
                let ids: Vec<u32> = decode_i32s(b(0)).into_iter().map(|v| v as u32).collect();
                self.gl_delete_renderbuffers(&ids);
                0
            }
            "glReadBuffer" => {
                self.gl_read_buffer(u(0) as u32);
                0
            }
            "glDrawBuffers" => {
                let bufs: Vec<u32> = decode_i32s(b(0)).into_iter().map(|v| v as u32).collect();
                self.gl_draw_buffers(&bufs);
                0
            }
            "glDrawArrays" => {
                self.gl_draw_arrays(u(0) as u32, i(1), i(2));
                0
            }
            "glDrawElements" => {
                self.gl_draw_elements(u(0) as u32, i(1), u(2) as u32, u(3) as usize);
                0
            }
            "glDrawArraysInstanced" => {
                self.gl_draw_arrays_instanced(u(0) as u32, i(1), i(2), i(3));
                0
            }
            "glDrawElementsInstanced" => {
                self.gl_draw_elements_instanced(u(0) as u32, i(1), u(2) as u32, u(3) as usize, i(4));
                0
            }
            "glBindBufferBase" => {
                self.gl_bind_buffer_base(u(0) as u32, u(1) as u32, u(2) as u32);
                0
            }
            "glBindBufferRange" => {
                self.gl_bind_buffer_range(
                    u(0) as u32,
                    u(1) as u32,
                    u(2) as u32,
                    i(3) as isize,
                    i(4) as isize,
                );
                0
            }
            "glGetUniformBlockIndex" => self.gl_get_uniform_block_index(u(0) as u32, s(1)) as u64,
            "glUniformBlockBinding" => {
                self.gl_uniform_block_binding(u(0) as u32, u(1) as u32, u(2) as u32);
                0
            }
            "glGetActiveUniformBlockiv" => {
                self.gl_get_active_uniform_block_iv(u(0) as u32, u(1) as u32, u(2) as u32) as i64 as u64
            }
            "glTexStorage2D" => {
                self.gl_tex_storage_2d(u(0) as u32, i(1), u(2) as u32, i(3), i(4));
                0
            }
            "glDispatchCompute" => {
                self.gl_dispatch_compute(u(0) as u32, u(1) as u32, u(2) as u32);
                0
            }
            "glMemoryBarrier" => {
                self.gl_memory_barrier(u(0) as u32);
                0
            }
            "glFlush" => {
                self.gl_flush();
                0
            }
            "glFinish" => {
                self.gl_finish();
                0
            }
            other => bail!("GLES thunk '{other}' is not implemented by the ANGLE dispatcher"),
        };
        Ok(ret)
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
