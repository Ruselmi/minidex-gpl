// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room GLES20 call dispatch over the M8.2 software GPU ([`crate::m82_gpu`]).
//!
//! The module owns a GLES-style context ([`GlesContext`]): bound buffers,
//! textures, vertex attribute pointers, shaders/programs, uniforms and the
//! fixed-function render state (viewport, scissor, depth, blend, cull). Each
//! `gl_*` method validates GLES arguments, records the first error for
//! [`GlesContext::gl_get_error`], and maps draw calls onto
//! [`crate::m82_gpu::Pipeline`] so the result is an RGBA framebuffer.
//!
//! Standalone: `lib.rs` is untouched; integration tests include this file
//! with `#[path = "../src/gles_dispatch.rs"]` and alias `crate::m82_gpu`.

use crate::m82_gpu::*;
use std::collections::HashMap;

pub use crate::m82_gpu::{
    GL_CLAMP_TO_EDGE, GL_LINEAR, GL_LINE_STRIP, GL_LINES, GL_MIRRORED_REPEAT, GL_NEAREST,
    GL_POINTS, GL_REPEAT, GL_TEXTURE_MAG_FILTER, GL_TEXTURE_MIN_FILTER, GL_TEXTURE_WRAP_S,
    GL_TEXTURE_WRAP_T, GL_TRIANGLE_FAN, GL_TRIANGLE_STRIP, GL_TRIANGLES,
};

// ---------------------------------------------------------------------------
// GLES20 constants
// ---------------------------------------------------------------------------

pub const GL_NO_ERROR: i32 = 0;
pub const GL_INVALID_ENUM: i32 = 0x0500;
pub const GL_INVALID_VALUE: i32 = 0x0501;
pub const GL_INVALID_OPERATION: i32 = 0x0502;
pub const GL_OUT_OF_MEMORY: i32 = 0x0505;

pub const GL_FALSE: i32 = 0;
pub const GL_TRUE: i32 = 1;

pub const GL_DEPTH_BUFFER_BIT: i32 = 0x0100;
pub const GL_STENCIL_BUFFER_BIT: i32 = 0x0400;
pub const GL_COLOR_BUFFER_BIT: i32 = 0x4000;

pub const GL_DEPTH_TEST: i32 = 0x0B71;
pub const GL_BLEND: i32 = 0x0BE2;
pub const GL_CULL_FACE: i32 = 0x0B44;
pub const GL_SCISSOR_TEST: i32 = 0x0C11;

pub const GL_FRONT: i32 = 0x0404;
pub const GL_BACK: i32 = 0x0405;
pub const GL_FRONT_AND_BACK: i32 = 0x0408;

pub const GL_NEVER: i32 = 0x0200;
pub const GL_LESS: i32 = 0x0201;
pub const GL_EQUAL: i32 = 0x0202;
pub const GL_LEQUAL: i32 = 0x0203;
pub const GL_GREATER: i32 = 0x0204;
pub const GL_NOTEQUAL: i32 = 0x0205;
pub const GL_GEQUAL: i32 = 0x0206;
pub const GL_ALWAYS: i32 = 0x0207;

pub const GL_ZERO: i32 = 0;
pub const GL_ONE: i32 = 1;
pub const GL_SRC_COLOR: i32 = 0x0300;
pub const GL_ONE_MINUS_SRC_COLOR: i32 = 0x0301;
pub const GL_SRC_ALPHA: i32 = 0x0302;
pub const GL_ONE_MINUS_SRC_ALPHA: i32 = 0x0303;
pub const GL_DST_ALPHA: i32 = 0x0304;
pub const GL_ONE_MINUS_DST_ALPHA: i32 = 0x0305;
pub const GL_DST_COLOR: i32 = 0x0306;
pub const GL_ONE_MINUS_DST_COLOR: i32 = 0x0307;
pub const GL_SRC_ALPHA_SATURATE: i32 = 0x0308;

pub const GL_VERTEX_SHADER: i32 = 0x8B31;
pub const GL_FRAGMENT_SHADER: i32 = 0x8B30;
pub const GL_COMPILE_STATUS: i32 = 0x8B81;
pub const GL_LINK_STATUS: i32 = 0x8B82;
pub const GL_VALIDATE_STATUS: i32 = 0x8B83;
pub const GL_INFO_LOG_LENGTH: i32 = 0x8B84;
pub const GL_ACTIVE_UNIFORMS: i32 = 0x8B86;
pub const GL_ACTIVE_ATTRIBUTES: i32 = 0x8B89;
pub const GL_SHADER_TYPE: i32 = 0x8B4F;
pub const GL_DELETE_STATUS: i32 = 0x8B80;

pub const GL_ARRAY_BUFFER: i32 = 0x8892;
pub const GL_ELEMENT_ARRAY_BUFFER: i32 = 0x8893;
pub const GL_STREAM_DRAW: i32 = 0x88E0;
pub const GL_STATIC_DRAW: i32 = 0x88E4;
pub const GL_DYNAMIC_DRAW: i32 = 0x88E8;

pub const GL_BYTE: i32 = 0x1400;
pub const GL_UNSIGNED_BYTE: i32 = 0x1401;
pub const GL_SHORT: i32 = 0x1402;
pub const GL_UNSIGNED_SHORT: i32 = 0x1403;
pub const GL_INT: i32 = 0x1404;
pub const GL_UNSIGNED_INT: i32 = 0x1405;
pub const GL_FLOAT: i32 = 0x1406;
pub const GL_UNSIGNED_SHORT_5_6_5: i32 = 0x8363;

pub const GL_TEXTURE_2D: i32 = 0x0DE1;
pub const GL_TEXTURE0: i32 = 0x84C0;
pub const GL_RGB565: i32 = 0x8D62;
pub const GL_RGB: i32 = 0x1907;
pub const GL_RGBA: i32 = 0x1908;

// ---------------------------------------------------------------------------
// Internal state
// ---------------------------------------------------------------------------

const MAX_ATTRIBS: usize = 16;

#[derive(Clone, Debug)]
struct ShaderObj {
    kind: i32,
    source: String,
    compiled: bool,
    log: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UniformKind {
    Mat4,
    Vec4,
    Int,
    Float,
}

#[derive(Clone, Debug)]
enum UniformValue {
    Mat4(Option<[f32; 16]>),
    Vec4([f32; 4]),
    Int(i32),
    Float(f32),
}

#[derive(Clone, Debug)]
struct UniformVar {
    name: String,
    kind: UniformKind,
    value: UniformValue,
    in_fragment: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProgramKind {
    Flat,
    VertexColor,
    Textured,
}

#[derive(Clone, Debug)]
struct Program {
    vertex_shader: u32,
    fragment_shader: u32,
    linked: bool,
    log: String,
    kind: ProgramKind,
    attributes: Vec<String>,
    position_attr: Option<usize>,
    color_attr: Option<usize>,
    texcoord_attr: Option<usize>,
    color_uniform: Option<usize>,
    uniforms: Vec<UniformVar>,
}

impl Default for Program {
    fn default() -> Program {
        Program {
            vertex_shader: 0,
            fragment_shader: 0,
            linked: false,
            log: String::new(),
            kind: ProgramKind::Flat,
            attributes: Vec::new(),
            position_attr: None,
            color_attr: None,
            texcoord_attr: None,
            color_uniform: None,
            uniforms: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
struct AttribPointer {
    enabled: bool,
    buffer: u32,
    size: i32,
    type_: i32,
    normalized: bool,
    stride: i32,
    offset: usize,
}

impl Default for AttribPointer {
    fn default() -> AttribPointer {
        AttribPointer {
            enabled: false,
            buffer: 0,
            size: 4,
            type_: GL_FLOAT,
            normalized: false,
            stride: 0,
            offset: 0,
        }
    }
}

#[derive(Clone, Default)]
struct TextureObj {
    texture: Option<Texture>,
    params: Vec<(i32, i32)>,
}

struct DrawInfo {
    kind: ProgramKind,
    position: Option<usize>,
    color: Option<usize>,
    texcoord: Option<usize>,
    color_value: [f32; 4],
    has_color_uniform: bool,
    matrix: [f32; 16],
    texture: Option<Texture>,
}

// ---------------------------------------------------------------------------
// Shader source helpers
// ---------------------------------------------------------------------------

fn strip_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

fn parse_decls(src: &str, keyword: &str) -> Vec<(String, String)> {
    let cleaned = strip_comments(src);
    let mut decls = Vec::new();
    for stmt in cleaned.split(';') {
        let tokens: Vec<&str> = stmt.split_whitespace().collect();
        if tokens.is_empty() || tokens[0] != keyword {
            continue;
        }
        let mut idx = 1;
        if keyword == "uniform" {
            while idx < tokens.len()
                && matches!(tokens[idx], "lowp" | "mediump" | "highp")
            {
                idx += 1;
            }
        }
        if idx + 1 >= tokens.len() {
            continue;
        }
        let ty = tokens[idx];
        let rest = tokens[idx + 1..].join(" ");
        for part in rest.split(',') {
            let name = part
                .trim()
                .split('[')
                .next()
                .unwrap_or("")
                .split('=')
                .next()
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                decls.push((ty.to_string(), name.to_string()));
            }
        }
    }
    decls
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AttrRole {
    Position,
    Color,
    TexCoord,
    Other,
}

fn attr_role(name: &str) -> AttrRole {
    let lower = name.to_ascii_lowercase();
    if lower.contains("color") || lower.contains("colour") {
        AttrRole::Color
    } else if lower.contains("tex") || lower.contains("uv") || lower == "st" || lower.contains("coord") {
        AttrRole::TexCoord
    } else if lower.contains("position")
        || lower == "vpos"
        || lower == "apos"
        || lower.ends_with("pos")
        || lower.contains("vertex")
    {
        AttrRole::Position
    } else {
        AttrRole::Other
    }
}

fn uniform_kind(ty: &str) -> Option<UniformKind> {
    match ty {
        "mat4" => Some(UniformKind::Mat4),
        "vec4" => Some(UniformKind::Vec4),
        "int" | "bool" | "sampler2D" | "samplerCube" => Some(UniformKind::Int),
        "float" => Some(UniformKind::Float),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Context
// ---------------------------------------------------------------------------

/// GLES20 state machine backed by an `m82_gpu` [`Pipeline`].
pub struct GlesContext {
    pub pipeline: Pipeline,
    error: i32,

    depth_test: bool,
    blend: bool,
    cull_face: bool,
    scissor_test: bool,
    depth_func: DepthFunc,
    depth_mask: bool,
    blend_src: BlendFactor,
    blend_dst: BlendFactor,
    cull_mode: i32,
    clear_color: [f32; 4],
    viewport: Rect,
    scissor: Rect,

    shaders: Vec<ShaderObj>,
    programs: Vec<Program>,
    current_program: u32,

    buffers: HashMap<u32, Vec<u8>>,
    next_buffer_id: u32,
    bound_array_buffer: u32,
    bound_element_buffer: u32,

    textures: HashMap<u32, TextureObj>,
    next_texture_id: u32,
    bound_texture: u32,

    attribs: Vec<AttribPointer>,
}

impl GlesContext {
    /// Creates an RGBA8888 context with a `width x height` target.
    pub fn new(width: i32, height: i32) -> GlesContext {
        GlesContext::with_format(width, height, ColorFormat::Rgba8888)
    }

    pub fn with_format(width: i32, height: i32, format: ColorFormat) -> GlesContext {
        let width = width.max(0);
        let height = height.max(0);
        let mut textures = HashMap::new();
        textures.insert(0, TextureObj::default());
        GlesContext {
            pipeline: Pipeline::new(width, height, format),
            error: GL_NO_ERROR,
            depth_test: false,
            blend: false,
            cull_face: false,
            scissor_test: false,
            depth_func: DepthFunc::Less,
            depth_mask: true,
            blend_src: BlendFactor::One,
            blend_dst: BlendFactor::Zero,
            cull_mode: GL_BACK,
            clear_color: [0.0, 0.0, 0.0, 0.0],
            viewport: Rect::new(0, 0, width, height),
            scissor: Rect::new(0, 0, width, height),
            shaders: Vec::new(),
            programs: Vec::new(),
            current_program: 0,
            buffers: HashMap::new(),
            next_buffer_id: 1,
            bound_array_buffer: 0,
            bound_element_buffer: 0,
            textures,
            next_texture_id: 1,
            bound_texture: 0,
            attribs: vec![AttribPointer::default(); MAX_ATTRIBS],
        }
    }

    pub fn framebuffer(&self) -> &Framebuffer {
        &self.pipeline.framebuffer
    }

    /// Tightly packed RGBA8888 copy of the color target (top-left origin).
    pub fn rgba(&self) -> Vec<u8> {
        self.pipeline.framebuffer.to_rgba8888()
    }

    pub fn into_framebuffer(self) -> Framebuffer {
        self.pipeline.framebuffer
    }

    fn set_error(&mut self, err: i32) {
        if self.error == GL_NO_ERROR {
            self.error = err;
        }
    }

    // -- error ------------------------------------------------------------

    pub fn gl_get_error(&mut self) -> i32 {
        let e = self.error;
        self.error = GL_NO_ERROR;
        e
    }

    // -- clear / viewport / scissor ---------------------------------------

    pub fn gl_clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.clear_color = [r, g, b, a];
    }

    pub fn gl_clear(&mut self, mask: i32) {
        let allowed = GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT;
        if mask & !allowed != 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let color = Color::new(
            self.clear_color[0],
            self.clear_color[1],
            self.clear_color[2],
            self.clear_color[3],
        )
        .clamp();
        let clear_color = mask & GL_COLOR_BUFFER_BIT != 0;
        let clear_depth = mask & GL_DEPTH_BUFFER_BIT != 0;
        if self.scissor_test {
            let fb = Rect::new(
                0,
                0,
                self.pipeline.framebuffer.width,
                self.pipeline.framebuffer.height,
            );
            let clip = self.scissor.intersect(fb);
            for y in clip.y..clip.y + clip.h {
                for x in clip.x..clip.x + clip.w {
                    if clear_color {
                        self.pipeline.framebuffer.set_pixel(x, y, color);
                    }
                    if clear_depth {
                        self.pipeline.framebuffer.set_depth(x, y, 1.0);
                    }
                }
            }
        } else {
            if clear_color {
                self.pipeline.clear_color(color);
            }
            if clear_depth {
                self.pipeline.clear_depth(1.0);
            }
        }
    }

    pub fn gl_viewport(&mut self, x: i32, y: i32, width: i32, height: i32) {
        if width < 0 || height < 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        self.viewport = Rect::new(x, y, width, height);
    }

    pub fn gl_scissor(&mut self, x: i32, y: i32, width: i32, height: i32) {
        if width < 0 || height < 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        self.scissor = Rect::new(x, y, width, height);
    }

    // -- fixed-function state ---------------------------------------------

    fn set_cap(&mut self, cap: i32, enabled: bool) {
        match cap {
            GL_DEPTH_TEST => self.depth_test = enabled,
            GL_BLEND => self.blend = enabled,
            GL_CULL_FACE => self.cull_face = enabled,
            GL_SCISSOR_TEST => self.scissor_test = enabled,
            _ => self.set_error(GL_INVALID_ENUM),
        }
    }

    pub fn gl_enable(&mut self, cap: i32) {
        self.set_cap(cap, true);
    }

    pub fn gl_disable(&mut self, cap: i32) {
        self.set_cap(cap, false);
    }

    pub fn gl_depth_func(&mut self, func: i32) {
        let mapped = match func {
            GL_NEVER => DepthFunc::Never,
            GL_LESS => DepthFunc::Less,
            GL_EQUAL => DepthFunc::Equal,
            GL_LEQUAL => DepthFunc::LessEqual,
            GL_GREATER => DepthFunc::Greater,
            GL_GEQUAL => DepthFunc::GreaterEqual,
            GL_ALWAYS => DepthFunc::Always,
            _ => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        self.depth_func = mapped;
    }

    pub fn gl_depth_mask(&mut self, flag: bool) {
        self.depth_mask = flag;
    }

    fn blend_factor(v: i32) -> Option<BlendFactor> {
        match v {
            GL_ZERO => Some(BlendFactor::Zero),
            GL_ONE => Some(BlendFactor::One),
            GL_SRC_COLOR => Some(BlendFactor::SrcColor),
            GL_ONE_MINUS_SRC_COLOR => Some(BlendFactor::OneMinusSrcColor),
            GL_SRC_ALPHA => Some(BlendFactor::SrcAlpha),
            GL_ONE_MINUS_SRC_ALPHA => Some(BlendFactor::OneMinusSrcAlpha),
            GL_DST_COLOR => Some(BlendFactor::DstColor),
            GL_ONE_MINUS_DST_COLOR => Some(BlendFactor::OneMinusDstColor),
            GL_DST_ALPHA => Some(BlendFactor::DstAlpha),
            GL_ONE_MINUS_DST_ALPHA => Some(BlendFactor::OneMinusDstAlpha),
            _ => None,
        }
    }

    pub fn gl_blend_func(&mut self, src: i32, dst: i32) {
        let s = match Self::blend_factor(src) {
            Some(v) => v,
            None => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        let d = match Self::blend_factor(dst) {
            Some(v) => v,
            None => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        self.blend_src = s;
        self.blend_dst = d;
    }

    pub fn gl_cull_face(&mut self, mode: i32) {
        match mode {
            GL_FRONT | GL_BACK | GL_FRONT_AND_BACK => self.cull_mode = mode,
            _ => self.set_error(GL_INVALID_ENUM),
        }
    }

    fn sync_state(&mut self) {
        let state = &mut self.pipeline.state;
        state.cull = if self.cull_face {
            match self.cull_mode {
                GL_FRONT => CullMode::Front,
                // m82_gpu has no "cull both" mode; FRONT_AND_BACK falls back
                // to back-face culling.
                _ => CullMode::Back,
            }
        } else {
            CullMode::None
        };
        state.depth_test = self.depth_test;
        state.depth_write = self.depth_mask;
        state.depth_func = self.depth_func;
        state.blend = if self.blend {
            Some(BlendState {
                src: self.blend_src,
                dst: self.blend_dst,
            })
        } else {
            None
        };
        state.viewport = Some(self.viewport);
        state.scissor = if self.scissor_test {
            Some(self.scissor)
        } else {
            None
        };
    }

    // -- shaders / programs -----------------------------------------------

    pub fn gl_create_shader(&mut self, kind: i32) -> u32 {
        if kind != GL_VERTEX_SHADER && kind != GL_FRAGMENT_SHADER {
            self.set_error(GL_INVALID_ENUM);
            return 0;
        }
        self.shaders.push(ShaderObj {
            kind,
            source: String::new(),
            compiled: false,
            log: String::new(),
        });
        self.shaders.len() as u32
    }

    pub fn gl_shader_source(&mut self, shader: u32, source: &str) {
        let idx = match shader.checked_sub(1) {
            Some(i) if (i as usize) < self.shaders.len() => i as usize,
            _ => {
                self.set_error(GL_INVALID_VALUE);
                return;
            }
        };
        let s = &mut self.shaders[idx];
        s.source = source.to_string();
        s.compiled = false;
    }

    pub fn gl_compile_shader(&mut self, shader: u32) {
        let idx = match shader.checked_sub(1) {
            Some(i) if (i as usize) < self.shaders.len() => i as usize,
            _ => {
                self.set_error(GL_INVALID_VALUE);
                return;
            }
        };
        let s = &mut self.shaders[idx];
        let src = strip_comments(&s.source);
        let trimmed = src.trim();
        let mut log = String::new();
        let mut ok = true;
        if trimmed.is_empty() {
            ok = false;
            log.push_str("0:0: error: empty shader source\n");
        } else if !trimmed.contains("void") || !trimmed.contains("main") {
            ok = false;
            log.push_str("0:0: error: missing main()\n");
        } else if s.kind == GL_VERTEX_SHADER && !trimmed.contains("gl_Position") {
            ok = false;
            log.push_str("0:0: error: vertex shader does not write gl_Position\n");
        } else if s.kind == GL_FRAGMENT_SHADER
            && !trimmed.contains("gl_FragColor")
            && !trimmed.contains("gl_FragData")
        {
            ok = false;
            log.push_str("0:0: error: fragment shader does not write gl_FragColor\n");
        }
        s.compiled = ok;
        s.log = log;
    }

    pub fn gl_get_shader_iv(&mut self, shader: u32, pname: i32) -> i32 {
        let s = match self.shaders.get(shader.wrapping_sub(1) as usize) {
            Some(s) if shader != 0 => s,
            _ => {
                self.set_error(GL_INVALID_VALUE);
                return 0;
            }
        };
        match pname {
            GL_COMPILE_STATUS => {
                if s.compiled {
                    GL_TRUE
                } else {
                    GL_FALSE
                }
            }
            GL_SHADER_TYPE => s.kind,
            GL_DELETE_STATUS => GL_FALSE,
            GL_INFO_LOG_LENGTH => (s.log.len() + 1) as i32,
            _ => {
                self.set_error(GL_INVALID_ENUM);
                0
            }
        }
    }

    pub fn gl_get_shader_info_log(&mut self, shader: u32) -> String {
        match self.shaders.get(shader.wrapping_sub(1) as usize) {
            Some(s) if shader != 0 => s.log.clone(),
            _ => {
                self.set_error(GL_INVALID_VALUE);
                String::new()
            }
        }
    }

    pub fn gl_create_program(&mut self) -> u32 {
        self.programs.push(Program::default());
        self.programs.len() as u32
    }

    pub fn gl_attach_shader(&mut self, program: u32, shader: u32) {
        if shader == 0 || (shader as usize) > self.shaders.len() {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let s = &self.shaders[shader as usize - 1];
        let p = match self.programs.get_mut(program.wrapping_sub(1) as usize) {
            Some(p) if program != 0 => p,
            _ => {
                self.set_error(GL_INVALID_VALUE);
                return;
            }
        };
        match s.kind {
            GL_VERTEX_SHADER => p.vertex_shader = shader,
            GL_FRAGMENT_SHADER => p.fragment_shader = shader,
            _ => {}
        }
        p.linked = false;
    }

    pub fn gl_link_program(&mut self, program: u32) {
        let idx = match program.checked_sub(1) {
            Some(i) if (i as usize) < self.programs.len() => i as usize,
            _ => {
                self.set_error(GL_INVALID_VALUE);
                return;
            }
        };
        let vs_id = self.programs[idx].vertex_shader;
        let fs_id = self.programs[idx].fragment_shader;
        let vs_ok = vs_id != 0
            && self
                .shaders
                .get(vs_id as usize - 1)
                .map(|s| s.compiled && s.kind == GL_VERTEX_SHADER)
                .unwrap_or(false);
        let fs_ok = fs_id != 0
            && self
                .shaders
                .get(fs_id as usize - 1)
                .map(|s| s.compiled && s.kind == GL_FRAGMENT_SHADER)
                .unwrap_or(false);
        if !vs_ok || !fs_ok {
            let p = &mut self.programs[idx];
            p.linked = false;
            p.log = "link failed: vertex and fragment shaders must be compiled and attached\n"
                .to_string();
            return;
        }
        let vs_src = strip_comments(&self.shaders[vs_id as usize - 1].source);
        let fs_src = strip_comments(&self.shaders[fs_id as usize - 1].source);

        let mut attributes: Vec<String> = Vec::new();
        for (_, name) in parse_decls(&vs_src, "attribute") {
            if !attributes.contains(&name) {
                attributes.push(name);
            }
        }
        let mut position_attr = None;
        let mut color_attr = None;
        let mut texcoord_attr = None;
        for (loc, name) in attributes.iter().enumerate() {
            match attr_role(name) {
                AttrRole::Color => {
                    if color_attr.is_none() {
                        color_attr = Some(loc);
                    }
                }
                AttrRole::TexCoord => {
                    if texcoord_attr.is_none() {
                        texcoord_attr = Some(loc);
                    }
                }
                AttrRole::Position => {
                    if position_attr.is_none() {
                        position_attr = Some(loc);
                    }
                }
                AttrRole::Other => {}
            }
        }
        if position_attr.is_none() && !attributes.is_empty() {
            position_attr = Some(0);
        }

        let mut uniforms: Vec<UniformVar> = Vec::new();
        for (is_fragment, src) in [(false, &vs_src), (true, &fs_src)] {
            for (ty, name) in parse_decls(src, "uniform") {
                let kind = match uniform_kind(&ty) {
                    Some(k) => k,
                    None => continue,
                };
                if uniforms.iter().any(|u| u.name == name) {
                    continue;
                }
                let value = match kind {
                    UniformKind::Mat4 => UniformValue::Mat4(None),
                    UniformKind::Vec4 => UniformValue::Vec4([0.0, 0.0, 0.0, 0.0]),
                    UniformKind::Int => UniformValue::Int(0),
                    UniformKind::Float => UniformValue::Float(0.0),
                };
                uniforms.push(UniformVar {
                    name,
                    kind,
                    value,
                    in_fragment: is_fragment,
                });
            }
        }

        let mut color_uniform = None;
        for (i, u) in uniforms.iter().enumerate() {
            if u.kind != UniformKind::Vec4 {
                continue;
            }
            let lower = u.name.to_ascii_lowercase();
            if u.in_fragment
                && (lower.contains("color") || lower.contains("colour") || lower.contains("tint"))
            {
                color_uniform = Some(i);
                break;
            }
        }
        if color_uniform.is_none() {
            for (i, u) in uniforms.iter().enumerate() {
                if u.kind != UniformKind::Vec4 {
                    continue;
                }
                let lower = u.name.to_ascii_lowercase();
                if lower.contains("color") || lower.contains("colour") || lower.contains("tint") {
                    color_uniform = Some(i);
                    break;
                }
            }
        }
        if color_uniform.is_none() {
            for (i, u) in uniforms.iter().enumerate() {
                if u.in_fragment && u.kind == UniformKind::Vec4 {
                    color_uniform = Some(i);
                    break;
                }
            }
        }

        let has_sampler = (fs_src.contains("sampler2D") || vs_src.contains("sampler2D"))
            && (fs_src.contains("texture2D") || fs_src.contains("texture"));
        let has_varying_color = fs_src.contains("varying") && color_attr.is_some();
        let kind = if has_sampler {
            ProgramKind::Textured
        } else if has_varying_color {
            ProgramKind::VertexColor
        } else {
            ProgramKind::Flat
        };

        let p = &mut self.programs[idx];
        p.attributes = attributes;
        p.position_attr = position_attr;
        p.color_attr = color_attr;
        p.texcoord_attr = texcoord_attr;
        p.color_uniform = color_uniform;
        p.uniforms = uniforms;
        p.kind = kind;
        p.linked = true;
        p.log = String::new();
    }

    pub fn gl_get_program_iv(&mut self, program: u32, pname: i32) -> i32 {
        let p = match self.programs.get(program.wrapping_sub(1) as usize) {
            Some(p) if program != 0 => p,
            _ => {
                self.set_error(GL_INVALID_VALUE);
                return 0;
            }
        };
        match pname {
            GL_LINK_STATUS => {
                if p.linked {
                    GL_TRUE
                } else {
                    GL_FALSE
                }
            }
            GL_VALIDATE_STATUS => {
                if p.linked {
                    GL_TRUE
                } else {
                    GL_FALSE
                }
            }
            GL_DELETE_STATUS => GL_FALSE,
            GL_ACTIVE_ATTRIBUTES => p.attributes.len() as i32,
            GL_ACTIVE_UNIFORMS => p.uniforms.len() as i32,
            GL_INFO_LOG_LENGTH => (p.log.len() + 1) as i32,
            _ => {
                self.set_error(GL_INVALID_ENUM);
                0
            }
        }
    }

    pub fn gl_get_program_info_log(&mut self, program: u32) -> String {
        match self.programs.get(program.wrapping_sub(1) as usize) {
            Some(p) if program != 0 => p.log.clone(),
            _ => {
                self.set_error(GL_INVALID_VALUE);
                String::new()
            }
        }
    }

    pub fn gl_use_program(&mut self, program: u32) {
        if program == 0 {
            self.current_program = 0;
            return;
        }
        if (program as usize) > self.programs.len() {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        self.current_program = program;
    }

    pub fn gl_get_attrib_location(&mut self, program: u32, name: &str) -> i32 {
        match self.programs.get(program.wrapping_sub(1) as usize) {
            Some(p) if program != 0 => p
                .attributes
                .iter()
                .position(|a| a == name)
                .map(|i| i as i32)
                .unwrap_or(-1),
            _ => {
                self.set_error(GL_INVALID_VALUE);
                -1
            }
        }
    }

    pub fn gl_get_uniform_location(&mut self, program: u32, name: &str) -> i32 {
        match self.programs.get(program.wrapping_sub(1) as usize) {
            Some(p) if program != 0 => p
                .uniforms
                .iter()
                .position(|u| u.name == name)
                .map(|i| i as i32)
                .unwrap_or(-1),
            _ => {
                self.set_error(GL_INVALID_VALUE);
                -1
            }
        }
    }

    // -- uniforms ---------------------------------------------------------

    fn uniform_mut(&mut self, location: i32) -> Option<(usize, usize)> {
        let prog = match self.current_program.checked_sub(1) {
            Some(i) => i as usize,
            None => {
                self.set_error(GL_INVALID_OPERATION);
                return None;
            }
        };
        if location == -1 {
            return None;
        }
        if location < -1 {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        let loc = location as usize;
        let p = match self.programs.get(prog) {
            Some(p) if p.linked => p,
            _ => {
                self.set_error(GL_INVALID_OPERATION);
                return None;
            }
        };
        if loc >= p.uniforms.len() {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        Some((prog, loc))
    }

    pub fn gl_uniform_matrix_4fv(&mut self, location: i32, transpose: bool, value: &[f32]) {
        if transpose {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        if location == -1 {
            return;
        }
        if value.len() < 16 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        if let Some((prog, loc)) = self.uniform_mut(location) {
            let u = &mut self.programs[prog].uniforms[loc];
            if u.kind != UniformKind::Mat4 {
                self.set_error(GL_INVALID_OPERATION);
                return;
            }
            let mut m = [0.0f32; 16];
            m.copy_from_slice(&value[..16]);
            u.value = UniformValue::Mat4(Some(m));
        }
    }

    pub fn gl_uniform_4f(&mut self, location: i32, x: f32, y: f32, z: f32, w: f32) {
        if location == -1 {
            return;
        }
        if let Some((prog, loc)) = self.uniform_mut(location) {
            let u = &mut self.programs[prog].uniforms[loc];
            if u.kind != UniformKind::Vec4 {
                if self.error == GL_NO_ERROR {
                    self.error = GL_INVALID_OPERATION;
                }
                return;
            }
            u.value = UniformValue::Vec4([x, y, z, w]);
        }
    }

    pub fn gl_uniform_1i(&mut self, location: i32, v: i32) {
        if location == -1 {
            return;
        }
        if let Some((prog, loc)) = self.uniform_mut(location) {
            let u = &mut self.programs[prog].uniforms[loc];
            if u.kind != UniformKind::Int {
                if self.error == GL_NO_ERROR {
                    self.error = GL_INVALID_OPERATION;
                }
                return;
            }
            u.value = UniformValue::Int(v);
        }
    }

    pub fn gl_uniform_1f(&mut self, location: i32, v: f32) {
        if location == -1 {
            return;
        }
        if let Some((prog, loc)) = self.uniform_mut(location) {
            let u = &mut self.programs[prog].uniforms[loc];
            if u.kind != UniformKind::Float {
                if self.error == GL_NO_ERROR {
                    self.error = GL_INVALID_OPERATION;
                }
                return;
            }
            u.value = UniformValue::Float(v);
        }
    }

    // -- buffers ----------------------------------------------------------

    pub fn gl_gen_buffers(&mut self, n: i32) -> Vec<u32> {
        if n < 0 {
            self.set_error(GL_INVALID_VALUE);
            return Vec::new();
        }
        let mut out = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let id = self.next_buffer_id;
            self.next_buffer_id += 1;
            self.buffers.insert(id, Vec::new());
            out.push(id);
        }
        out
    }

    pub fn gl_bind_buffer(&mut self, target: i32, buffer: u32) {
        match target {
            GL_ARRAY_BUFFER => {
                if buffer != 0 && !self.buffers.contains_key(&buffer) {
                    self.set_error(GL_INVALID_OPERATION);
                    return;
                }
                self.bound_array_buffer = buffer;
            }
            GL_ELEMENT_ARRAY_BUFFER => {
                if buffer != 0 && !self.buffers.contains_key(&buffer) {
                    self.set_error(GL_INVALID_OPERATION);
                    return;
                }
                self.bound_element_buffer = buffer;
            }
            _ => self.set_error(GL_INVALID_ENUM),
        }
    }

    pub fn gl_buffer_data(&mut self, target: i32, data: &[u8], _usage: i32) {
        let id = match target {
            GL_ARRAY_BUFFER => self.bound_array_buffer,
            GL_ELEMENT_ARRAY_BUFFER => self.bound_element_buffer,
            _ => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        if id == 0 {
            self.set_error(GL_INVALID_OPERATION);
            return;
        }
        match self.buffers.get_mut(&id) {
            Some(buf) => *buf = data.to_vec(),
            None => self.set_error(GL_INVALID_OPERATION),
        }
    }

    pub fn gl_buffer_data_f32(&mut self, target: i32, data: &[f32], usage: i32) {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        self.gl_buffer_data(target, &bytes, usage);
    }

    pub fn gl_buffer_data_u16(&mut self, target: i32, data: &[u16], usage: i32) {
        let mut bytes = Vec::with_capacity(data.len() * 2);
        for v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        self.gl_buffer_data(target, &bytes, usage);
    }

    pub fn gl_buffer_data_u32(&mut self, target: i32, data: &[u32], usage: i32) {
        let mut bytes = Vec::with_capacity(data.len() * 4);
        for v in data {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        self.gl_buffer_data(target, &bytes, usage);
    }

    // -- vertex attributes ------------------------------------------------

    pub fn gl_enable_vertex_attrib_array(&mut self, index: i32) {
        if index < 0 || index as usize >= MAX_ATTRIBS {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        self.attribs[index as usize].enabled = true;
    }

    pub fn gl_disable_vertex_attrib_array(&mut self, index: i32) {
        if index < 0 || index as usize >= MAX_ATTRIBS {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        self.attribs[index as usize].enabled = false;
    }

    pub fn gl_vertex_attrib_pointer(
        &mut self,
        index: i32,
        size: i32,
        type_: i32,
        normalized: bool,
        stride: i32,
        offset: usize,
    ) {
        if index < 0 || index as usize >= MAX_ATTRIBS {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        if size < 1 || size > 4 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        if type_ != GL_FLOAT && type_ != GL_UNSIGNED_BYTE {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        if stride < 0 || stride > 255 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let a = &mut self.attribs[index as usize];
        a.buffer = self.bound_array_buffer;
        a.size = size;
        a.type_ = type_;
        a.normalized = normalized;
        a.stride = stride;
        a.offset = offset;
    }

    // -- textures ---------------------------------------------------------

    pub fn gl_gen_textures(&mut self, n: i32) -> Vec<u32> {
        if n < 0 {
            self.set_error(GL_INVALID_VALUE);
            return Vec::new();
        }
        let mut out = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let id = self.next_texture_id;
            self.next_texture_id += 1;
            self.textures.insert(id, TextureObj::default());
            out.push(id);
        }
        out
    }

    pub fn gl_bind_texture(&mut self, target: i32, texture: u32) {
        if target != GL_TEXTURE_2D {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        if !self.textures.contains_key(&texture) {
            self.set_error(GL_INVALID_OPERATION);
            return;
        }
        self.bound_texture = texture;
    }

    pub fn gl_tex_image_2d(
        &mut self,
        target: i32,
        level: i32,
        internal_format: i32,
        width: i32,
        height: i32,
        border: i32,
        format: i32,
        type_: i32,
        pixels: &[u8],
    ) {
        if target != GL_TEXTURE_2D {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        if level != 0 || border != 0 || width <= 0 || height <= 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        if internal_format != GL_RGBA && internal_format != GL_RGB && internal_format != GL_RGB565
        {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        let w = width as u32;
        let h = height as u32;
        let tex = match (format, type_) {
            (GL_RGBA, GL_UNSIGNED_BYTE) => {
                let need = (w as usize) * (h as usize) * 4;
                if pixels.len() < need {
                    self.set_error(GL_INVALID_VALUE);
                    return;
                }
                Texture::from_rgba(w, h, &pixels[..need])
            }
            (GL_RGB, GL_UNSIGNED_BYTE) => {
                let need = (w as usize) * (h as usize) * 3;
                if pixels.len() < need {
                    self.set_error(GL_INVALID_VALUE);
                    return;
                }
                Texture::from_rgb888(w, h, &pixels[..need])
            }
            (GL_RGB, GL_UNSIGNED_SHORT_5_6_5) | (GL_RGB565, GL_UNSIGNED_SHORT_5_6_5) => {
                let need = (w as usize) * (h as usize) * 2;
                if pixels.len() < need {
                    self.set_error(GL_INVALID_VALUE);
                    return;
                }
                Texture::from_rgb565(w, h, &pixels[..need])
            }
            _ => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        let mut tex = match tex {
            Ok(t) => t,
            Err(_) => {
                self.set_error(GL_INVALID_VALUE);
                return;
            }
        };
        let obj = self.textures.entry(self.bound_texture).or_default();
        for (pname, value) in &obj.params {
            tex.set_param(*pname, *value);
        }
        obj.texture = Some(tex);
    }

    pub fn gl_tex_parameter_i(&mut self, target: i32, pname: i32, param: i32) {
        if target != GL_TEXTURE_2D {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        let valid = match pname {
            GL_TEXTURE_MAG_FILTER | GL_TEXTURE_MIN_FILTER => {
                param == GL_NEAREST || param == GL_LINEAR
            }
            GL_TEXTURE_WRAP_S | GL_TEXTURE_WRAP_T => {
                param == GL_REPEAT || param == GL_CLAMP_TO_EDGE || param == GL_MIRRORED_REPEAT
            }
            _ => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        if !valid {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        let obj = self.textures.entry(self.bound_texture).or_default();
        if let Some(existing) = obj.params.iter_mut().find(|(p, _)| *p == pname) {
            existing.1 = param;
        } else {
            obj.params.push((pname, param));
        }
        if let Some(tex) = obj.texture.as_mut() {
            tex.set_param(pname, param);
        }
    }

    // -- readback ---------------------------------------------------------

    pub fn gl_read_pixels(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: i32,
        type_: i32,
        pixels: &mut [u8],
    ) {
        if width < 0 || height < 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let bpp = match format {
            GL_RGBA => 4usize,
            GL_RGB => 3usize,
            _ => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        if type_ != GL_UNSIGNED_BYTE {
            self.set_error(GL_INVALID_ENUM);
            return;
        }
        let need = (width as usize) * (height as usize) * bpp;
        if pixels.len() < need {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let fb = &self.pipeline.framebuffer;
        let fb_h = fb.height;
        let mut out = 0usize;
        for row in 0..height {
            let fb_y = fb_h - 1 - (y + row);
            for col in 0..width {
                let c = fb.pixel(x + col, fb_y).clamp();
                let u = c.to_rgba_u8();
                pixels[out] = u[0];
                pixels[out + 1] = u[1];
                pixels[out + 2] = u[2];
                if bpp == 4 {
                    pixels[out + 3] = u[3];
                }
                out += bpp;
            }
        }
    }

    // -- draw -------------------------------------------------------------

    fn draw_info(&self, p: &Program) -> DrawInfo {
        let color_value = match p.color_uniform {
            Some(i) => match &p.uniforms[i].value {
                UniformValue::Vec4(v) => *v,
                _ => [1.0, 1.0, 1.0, 1.0],
            },
            None => [1.0, 1.0, 1.0, 1.0],
        };
        let matrix = Self::select_matrix(p);
        let texture = if p.kind == ProgramKind::Textured {
            self.textures
                .get(&self.bound_texture)
                .and_then(|t| t.texture.clone())
        } else {
            None
        };
        DrawInfo {
            kind: p.kind,
            position: p.position_attr,
            color: p.color_attr,
            texcoord: p.texcoord_attr,
            color_value,
            has_color_uniform: p.color_uniform.is_some(),
            matrix,
            texture,
        }
    }

    fn select_matrix(p: &Program) -> [f32; 16] {
        let value_of = |u: &UniformVar| -> Option<[f32; 16]> {
            match &u.value {
                UniformValue::Mat4(Some(m)) => Some(*m),
                _ => None,
            }
        };
        let mut mvp: Option<usize> = None;
        let mut proj: Option<usize> = None;
        let mut mv: Option<usize> = None;
        let mut first_set: Option<usize> = None;
        for (i, u) in p.uniforms.iter().enumerate() {
            if u.kind != UniformKind::Mat4 || value_of(u).is_none() {
                continue;
            }
            let lower = u.name.to_ascii_lowercase();
            if lower.contains("mvp") || lower.contains("modelviewprojection") {
                if mvp.is_none() {
                    mvp = Some(i);
                }
            } else if lower.contains("projection") {
                if proj.is_none() {
                    proj = Some(i);
                }
            } else if lower.contains("modelview") {
                if mv.is_none() {
                    mv = Some(i);
                }
            }
            if first_set.is_none() {
                first_set = Some(i);
            }
        }
        if let Some(i) = mvp {
            return value_of(&p.uniforms[i]).unwrap_or_else(|| Matrix4::identity().as_array());
        }
        if let (Some(pi), Some(mi)) = (proj, mv) {
            if let (Some(pm), Some(mm)) = (value_of(&p.uniforms[pi]), value_of(&p.uniforms[mi])) {
                let product = Matrix4::from_array(pm).mul(&Matrix4::from_array(mm));
                return product.as_array();
            }
        }
        if let Some(i) = first_set {
            return value_of(&p.uniforms[i]).unwrap_or_else(|| Matrix4::identity().as_array());
        }
        Matrix4::identity().as_array()
    }

    fn read_attrib(&self, loc: usize, index: usize) -> Result<Option<[f32; 4]>, i32> {
        let a = match self.attribs.get(loc) {
            Some(a) => a,
            None => return Ok(None),
        };
        if !a.enabled {
            return Ok(None);
        }
        let buf = match self.buffers.get(&a.buffer) {
            Some(b) => b,
            None => return Err(GL_INVALID_OPERATION),
        };
        let size = a.size as usize;
        if size == 0 || size > 4 {
            return Err(GL_INVALID_OPERATION);
        }
        let comp = match a.type_ {
            GL_FLOAT => 4usize,
            GL_UNSIGNED_BYTE => 1usize,
            _ => return Err(GL_INVALID_OPERATION),
        };
        let stride = if a.stride > 0 {
            a.stride as usize
        } else {
            size * comp
        };
        let start = index
            .checked_mul(stride)
            .and_then(|v| a.offset.checked_add(v))
            .ok_or(GL_INVALID_OPERATION)?;
        let end = start
            .checked_add(size * comp)
            .ok_or(GL_INVALID_OPERATION)?;
        if end > buf.len() {
            return Err(GL_INVALID_OPERATION);
        }
        let mut out = [0.0f32; 4];
        for i in 0..size {
            let off = start + i * comp;
            out[i] = match a.type_ {
                GL_FLOAT => f32::from_le_bytes([
                    buf[off],
                    buf[off + 1],
                    buf[off + 2],
                    buf[off + 3],
                ]),
                GL_UNSIGNED_BYTE => {
                    let v = buf[off] as f32;
                    if a.normalized {
                        v / 255.0
                    } else {
                        v
                    }
                }
                _ => 0.0,
            };
        }
        Ok(Some(out))
    }

    fn gather_vertex(&self, info: &DrawInfo, index: usize) -> Result<Vertex, i32> {
        let pos_loc = info.position.ok_or(GL_INVALID_OPERATION)?;
        let p = self
            .read_attrib(pos_loc, index)?
            .ok_or(GL_INVALID_OPERATION)?;
        let pos = [p[0], p[1], p[2]];
        let color = match info.color {
            Some(loc) => match self.read_attrib(loc, index)? {
                Some(c) => {
                    let a = if self.attribs[loc].size >= 4 { c[3] } else { 1.0 };
                    Color::new(c[0], c[1], c[2], a).clamp()
                }
                None => Color::WHITE,
            },
            None => Color::WHITE,
        };
        let uv = match info.texcoord {
            Some(loc) => match self.read_attrib(loc, index)? {
                Some(t) => [t[0], t[1]],
                None => [0.0, 0.0],
            },
            None => [0.0, 0.0],
        };
        Ok(Vertex { pos, color, uv })
    }

    fn prepare_draw(&mut self) -> Option<DrawInfo> {
        let info = match self.current_program.checked_sub(1) {
            Some(i) => match self.programs.get(i as usize) {
                Some(p) if p.linked => self.draw_info(p),
                _ => {
                    self.set_error(GL_INVALID_OPERATION);
                    return None;
                }
            },
            None => {
                self.set_error(GL_INVALID_OPERATION);
                return None;
            }
        };
        let enabled = info
            .position
            .and_then(|loc| self.attribs.get(loc))
            .map(|a| a.enabled)
            .unwrap_or(false);
        if !enabled {
            self.set_error(GL_INVALID_OPERATION);
            return None;
        }
        Some(info)
    }

    fn configure_pipeline(&mut self, info: &DrawInfo) {
        self.sync_state();
        self.pipeline
            .transform
            .load_matrix(Matrix4::from_array(info.matrix));
        let shader = match info.kind {
            ProgramKind::Flat => {
                let c = Color::new(
                    info.color_value[0],
                    info.color_value[1],
                    info.color_value[2],
                    info.color_value[3],
                )
                .clamp();
                Shader::Flat(c)
            }
            ProgramKind::VertexColor => Shader::VertexColor,
            ProgramKind::Textured => {
                let tint = if info.has_color_uniform {
                    Color::new(
                        info.color_value[0],
                        info.color_value[1],
                        info.color_value[2],
                        info.color_value[3],
                    )
                    .clamp()
                } else {
                    Color::WHITE
                };
                Shader::Textured { tint }
            }
        };
        self.pipeline.set_shader(shader);
        self.pipeline.bind_texture(info.texture.clone());
    }

    fn draw_vertices(&mut self, mode: Primitive, info: &DrawInfo, vertices: &[Vertex]) {
        if vertices.is_empty() {
            return;
        }
        self.configure_pipeline(info);
        self.pipeline.draw_arrays(mode, vertices);
    }

    pub fn gl_draw_arrays(&mut self, mode: i32, first: i32, count: i32) {
        let prim = match Primitive::from_gl(mode) {
            Some(p) => p,
            None => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        if first < 0 || count < 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        if count == 0 {
            return;
        }
        let info = match self.prepare_draw() {
            Some(info) => info,
            None => return,
        };
        let first = first as usize;
        let count = count as usize;
        let mut verts = Vec::with_capacity(count);
        for i in 0..count {
            match self.gather_vertex(&info, first + i) {
                Ok(v) => verts.push(v),
                Err(e) => {
                    self.set_error(e);
                    return;
                }
            }
        }
        self.draw_vertices(prim, &info, &verts);
    }

    pub fn gl_draw_elements(&mut self, mode: i32, count: i32, type_: i32, offset: usize) {
        let prim = match Primitive::from_gl(mode) {
            Some(p) => p,
            None => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        if count < 0 {
            self.set_error(GL_INVALID_VALUE);
            return;
        }
        let index_size = match type_ {
            GL_UNSIGNED_BYTE => 1usize,
            GL_UNSIGNED_SHORT => 2usize,
            GL_UNSIGNED_INT => 4usize,
            _ => {
                self.set_error(GL_INVALID_ENUM);
                return;
            }
        };
        if count == 0 {
            return;
        }
        let buf_id = self.bound_element_buffer;
        let end = match offset.checked_add((count as usize) * index_size) {
            Some(e) => e,
            None => {
                self.set_error(GL_INVALID_OPERATION);
                return;
            }
        };
        let indices: Vec<u32> = {
            let buf = match self.buffers.get(&buf_id) {
                Some(b) if !b.is_empty() => b,
                _ => {
                    self.set_error(GL_INVALID_OPERATION);
                    return;
                }
            };
            if end > buf.len() {
                self.set_error(GL_INVALID_OPERATION);
                return;
            }
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count as usize {
                let off = offset + i * index_size;
                let v = match type_ {
                    GL_UNSIGNED_BYTE => buf[off] as u32,
                    GL_UNSIGNED_SHORT => {
                        u16::from_le_bytes([buf[off], buf[off + 1]]) as u32
                    }
                    GL_UNSIGNED_INT => u32::from_le_bytes([
                        buf[off],
                        buf[off + 1],
                        buf[off + 2],
                        buf[off + 3],
                    ]),
                    _ => 0,
                };
                out.push(v);
            }
            out
        };
        let info = match self.prepare_draw() {
            Some(info) => info,
            None => return,
        };
        let mut verts = Vec::with_capacity(indices.len());
        for idx in indices {
            match self.gather_vertex(&info, idx as usize) {
                Ok(v) => verts.push(v),
                Err(e) => {
                    self.set_error(e);
                    return;
                }
            }
        }
        self.draw_vertices(prim, &info, &verts);
    }
}
