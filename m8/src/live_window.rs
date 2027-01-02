// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive real-time desktop window (up to 165 FPS) powered by `winit` +
//! ANGLE OpenGL ES 3.0 (`eglCreateWindowSurface`) driven by AArch64 Cranelift JIT.

use crate::angle_gles::AngleGles;
use crate::frame_pacer::FramePacer;
use crate::memory::{PROT_EXEC, PROT_READ, PROT_WRITE};
use crate::ui_canvas::Bitmap;
use crate::M8Runtime;
use anyhow::{bail, Result};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId};

const ANIM_VS_SRC: &str = r#"
precision mediump float;
attribute vec2 aPos;
attribute vec3 aColor;
uniform float uAngle;
uniform vec4 uPointer;
varying vec3 vColor;
void main() {
    float c = cos(uAngle);
    float s = sin(uAngle);
    vec2 rot = vec2(aPos.x * c - aPos.y * s, aPos.x * s + aPos.y * c);
    vec2 offset = uPointer.xy * (0.28 + 0.14 * uPointer.z);
    vColor = aColor;
    gl_Position = vec4(rot + offset, 0.0, 1.0);
}
"#;

const ANIM_FS_SRC: &str = r#"
precision mediump float;
uniform vec4 uPointer;
varying vec3 vColor;
void main() {
    float pulse = 0.88 + 0.12 * sin(uPointer.w * 4.0);
    float clickBoost = 1.0 + 0.35 * uPointer.z;
    gl_FragColor = vec4(vColor * pulse * clickBoost, 1.0);
}
"#;

#[derive(Debug, Clone)]
pub struct LiveWindowConfig {
    pub width: u32,
    pub height: u32,
    pub target_fps: u32,
    pub vsync: bool,
    pub duration_secs: Option<f64>,
    pub snapshot_out: Option<PathBuf>,
}

impl Default for LiveWindowConfig {
    fn default() -> Self {
        Self {
            width: 960,
            height: 640,
            target_fps: 165,
            vsync: false,
            duration_secs: None,
            snapshot_out: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LiveWindowStats {
    pub frames: u64,
    pub elapsed_secs: f64,
    pub avg_fps: f64,
    pub renderer: String,
    pub gl_version: String,
}

fn movz64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn movk64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn push_addr(code: &mut Vec<u32>, rd: u32, va: u64) {
    code.push(movz64(rd, (va & 0xFFFF) as u16, 0));
    code.push(movk64(rd, ((va >> 16) & 0xFFFF) as u16, 1));
    code.push(movk64(rd, ((va >> 32) & 0xFFFF) as u16, 2));
    code.push(movk64(rd, ((va >> 48) & 0xFFFF) as u16, 3));
}
fn blr(rn: u32) -> u32 {
    0xD63F_0000 | (rn << 5)
}
fn stp_pre(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA980_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldp_post(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA8C0_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}

/// Build an AArch64 per-frame render entry point executed by `CraneliftArm64Jit`.
/// Expects uniform floats pre-loaded in `cpu.v[0]` (`uAngle`) and `cpu.v[1..5]` (`uPointer`).
pub fn build_frame_entry(
    rt: &mut M8Runtime,
    u_angle_loc: i32,
    u_ptr_loc: i32,
) -> Result<u64> {
    let s_clear = rt.mem.allocate_hle_slot("glClear")?;
    let s_u1f = rt.mem.allocate_hle_slot("glUniform1f")?;
    let s_u4f = rt.mem.allocate_hle_slot("glUniform4f")?;
    let s_draw = rt.mem.allocate_hle_slot("glDrawArrays")?;
    let s_swap = rt.mem.allocate_hle_slot("eglSwapBuffers")?;

    let mut code = vec![stp_pre(29, 30, -2)];
    // glClear(GL_COLOR_BUFFER_BIT = 0x4000)
    code.push(movz64(0, 0x4000, 0));
    push_addr(&mut code, 9, s_clear);
    code.push(blr(9));

    // glUniform1f(u_angle_loc, v0)
    if u_angle_loc >= 0 {
        code.push(movz64(0, u_angle_loc as u16, 0));
        push_addr(&mut code, 9, s_u1f);
        code.push(blr(9));
    }

    // glUniform4f(u_ptr_loc, v0..v3) — note live loop sets v[0..4] separately via guest calls.
    if u_ptr_loc >= 0 {
        code.push(movz64(0, u_ptr_loc as u16, 0));
        push_addr(&mut code, 9, s_u4f);
        code.push(blr(9));
    }

    // glDrawArrays(GL_TRIANGLES=4, 0, 3)
    code.push(movz64(0, 4, 0));
    code.push(movz64(1, 0, 0));
    code.push(movz64(2, 3, 0));
    push_addr(&mut code, 9, s_draw);
    code.push(blr(9));

    // eglSwapBuffers(0, 0)
    code.push(movz64(0, 0, 0));
    code.push(movz64(1, 0, 0));
    push_addr(&mut code, 9, s_swap);
    code.push(blr(9));

    code.push(ldp_post(29, 30, 2));
    code.push(0xD65F_03C0);

    let code_va = 0x0041_0000u64;
    let mut bytes = Vec::with_capacity(code.len() * 4);
    for w in code {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    rt.mem.alloc_at(code_va, bytes.len() as u64, PROT_READ | PROT_EXEC)?;
    rt.mem.write_bytes(code_va, &bytes)?;
    Ok(code_va)
}

struct LiveApp {
    cfg: LiveWindowConfig,
    window: Option<Arc<Window>>,
    rt: Option<M8Runtime>,
    frame_entry: u64,
    u_angle_loc: i32,
    u_ptr_loc: i32,
    pacer: FramePacer,
    start_time: Instant,
    last_title_update: Instant,
    mouse_ndc: (f32, f32),
    mouse_down: bool,
    stats: Option<LiveWindowStats>,
    init_err: Option<anyhow::Error>,
}

impl LiveApp {
    fn new(cfg: LiveWindowConfig) -> Self {
        let pacer = FramePacer::new(cfg.target_fps);
        let now = Instant::now();
        Self {
            cfg,
            window: None,
            rt: None,
            frame_entry: 0,
            u_angle_loc: -1,
            u_ptr_loc: -1,
            pacer,
            start_time: now,
            last_title_update: now,
            mouse_ndc: (0.0, 0.0),
            mouse_down: false,
            stats: None,
            init_err: None,
        }
    }

    fn init_graphics(&mut self, window: Arc<Window>) -> Result<()> {
        let size = window.inner_size();
        let w = size.width.max(1);
        let h = size.height.max(1);

        let raw = window.window_handle()?.as_raw();
        let hwnd: *mut c_void = match raw {
            RawWindowHandle::Win32(h) => h.hwnd.get() as *mut c_void,
            _ => bail!("unsupported native window handle for ANGLE window surface"),
        };

        let mut rt = M8Runtime::new(None)?;
        let mut angle = AngleGles::new_window(hwnd, w, h, self.cfg.vsync)?;
        angle.gl_clear_color(0.04, 0.07, 0.13, 1.0);

        let vs = angle.gl_create_shader(0x8B31);
        angle.gl_shader_source(vs, ANIM_VS_SRC);
        angle.gl_compile_shader(vs)?;
        let fs = angle.gl_create_shader(0x8B30);
        angle.gl_shader_source(fs, ANIM_FS_SRC);
        angle.gl_compile_shader(fs)?;
        let prog = angle.gl_create_program();
        angle.gl_attach_shader(prog, vs);
        angle.gl_attach_shader(prog, fs);
        angle.gl_link_program(prog)?;
        angle.gl_use_program(prog);

        let verts: [f32; 15] = [
             0.0,  0.58, 0.12, 0.96, 0.56,
            -0.58, -0.44, 0.16, 0.58, 1.00,
             0.58, -0.44, 1.00, 0.36, 0.24,
        ];
        let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
        let vbo = angle.gl_gen_buffers(1)[0];
        angle.gl_bind_buffer(0x8892, vbo);
        angle.gl_buffer_data(0x8892, &vbytes, 0x88E4);

        let pos_loc = angle.gl_get_attrib_location(prog, "aPos") as u32;
        let col_loc = angle.gl_get_attrib_location(prog, "aColor") as u32;
        angle.gl_enable_vertex_attrib_array(pos_loc);
        angle.gl_vertex_attrib_pointer(pos_loc, 2, 0x1406, false, 20, 0);
        angle.gl_enable_vertex_attrib_array(col_loc);
        angle.gl_vertex_attrib_pointer(col_loc, 3, 0x1406, false, 20, 8);

        self.u_angle_loc = angle.gl_get_uniform_location(prog, "uAngle");
        self.u_ptr_loc = angle.gl_get_uniform_location(prog, "uPointer");
        println!(
            "[LIVE] {} | GLES {} | {}x{} | target={} FPS | vsync={}",
            angle.renderer, angle.gles_major, w, h, self.cfg.target_fps, self.cfg.vsync
        );

        rt.angle_gles = Some(angle);
        // Ensure writable scratch page exists if guest touches stack/data.
        rt.mem.alloc_at(0x0050_0000, 0x1000, PROT_READ | PROT_WRITE)?;
        // Call build_frame_entry with glUniform4f skipped inside the block so uPointer
        // and uAngle are both updated cleanly without clobbering v[0].
        self.frame_entry = build_frame_entry(&mut rt, self.u_angle_loc, -1)?;
        self.rt = Some(rt);
        self.window = Some(window);
        self.start_time = Instant::now();
        self.last_title_update = self.start_time;
        Ok(())
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        let elapsed = self.start_time.elapsed().as_secs_f64();
        let angle_rad = (elapsed * 1.15) as f32;

        if let Some(rt) = self.rt.as_mut() {
            if let Some(angle) = rt.angle_gles.as_mut() {
                if self.u_ptr_loc >= 0 {
                    angle.gl_uniform_4f(
                        self.u_ptr_loc,
                        self.mouse_ndc.0,
                        self.mouse_ndc.1,
                        if self.mouse_down { 1.0 } else { 0.0 },
                        elapsed as f32,
                    );
                }
            }
            // Pass uAngle in AAPCS64 FP register v[0] to the Cranelift-compiled AArch64 frame entry.
            rt.cpu.v[0] = angle_rad.to_bits() as u128;
            if let Err(e) = rt.call(self.frame_entry, 256) {
                self.init_err = Some(e);
                event_loop.exit();
                return;
            }
        }

        let m = self.pacer.wait_next_frame();
        if let Some(ref win) = self.window {
            if self.last_title_update.elapsed() >= Duration::from_millis(250) {
                win.set_title(&format!(
                    "MiniDeX M8 — ANGLE GLES 3.0 | {:.1} FPS (cap {}) | {}x{}",
                    m.fps, self.cfg.target_fps, self.cfg.width, self.cfg.height
                ));
                self.last_title_update = Instant::now();
            }
        }

        if let Some(limit) = self.cfg.duration_secs {
            if m.elapsed_secs >= limit {
                if let Some(rt) = self.rt.as_ref() {
                    if let Some(angle) = rt.angle_gles.as_ref() {
                        if let Some(ref snap) = self.cfg.snapshot_out {
                            let _ = angle.save_png(snap);
                        }
                        self.stats = Some(LiveWindowStats {
                            frames: m.frame_count,
                            elapsed_secs: m.elapsed_secs,
                            avg_fps: m.frame_count as f64 / m.elapsed_secs.max(1e-6),
                            renderer: angle.renderer.clone(),
                            gl_version: angle.version.clone(),
                        });
                    }
                }
                event_loop.exit();
            }
        }
    }
}

impl ApplicationHandler for LiveApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title(format!(
                "MiniDeX M8 — ANGLE GLES 3.0 | target {} FPS",
                self.cfg.target_fps
            ))
            .with_inner_size(LogicalSize::new(self.cfg.width, self.cfg.height));
        match event_loop.create_window(attrs) {
            Ok(win) => {
                if let Err(e) = self.init_graphics(Arc::new(win)) {
                    self.init_err = Some(e);
                    event_loop.exit();
                }
            }
            Err(e) => {
                self.init_err = Some(e.into());
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                self.cfg.width = new_size.width.max(1);
                self.cfg.height = new_size.height.max(1);
                if let Some(rt) = self.rt.as_mut() {
                    if let Some(angle) = rt.angle_gles.as_mut() {
                        angle.resize(self.cfg.width, self.cfg.height);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let w = self.cfg.width.max(1) as f32;
                let h = self.cfg.height.max(1) as f32;
                let nx = (position.x as f32 / w) * 2.0 - 1.0;
                let ny = -((position.y as f32 / h) * 2.0 - 1.0);
                self.mouse_ndc = (nx.clamp(-1.0, 1.0), ny.clamp(-1.0, 1.0));
                if let Some(rt) = self.rt.as_mut() {
                    // AMOTION_EVENT_ACTION_MOVE = 2
                    rt.hle.input.push_motion(2, position.x as f32, position.y as f32, 0);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if button == MouseButton::Left {
                    self.mouse_down = state == ElementState::Pressed;
                    if let Some(rt) = self.rt.as_mut() {
                        // AMOTION_EVENT_ACTION_DOWN = 0, UP = 1
                        let action = if self.mouse_down { 0 } else { 1 };
                        let px = (self.mouse_ndc.0 + 1.0) * 0.5 * self.cfg.width as f32;
                        let py = (1.0 - self.mouse_ndc.1) * 0.5 * self.cfg.height as f32;
                        rt.hle.input.push_motion(action, px, py, 0);
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Some(rt) = self.rt.as_mut() {
                    // AKEY_EVENT_ACTION_DOWN = 0, UP = 1
                    let action = if event.state == ElementState::Pressed { 0 } else { 1 };
                    let keycode = match &event.logical_key {
                        Key::Named(NamedKey::Escape) => 111,
                        Key::Named(NamedKey::Enter) => 66,
                        Key::Named(NamedKey::Space) => 62,
                        Key::Named(NamedKey::ArrowUp) => 19,
                        Key::Named(NamedKey::ArrowDown) => 20,
                        Key::Named(NamedKey::ArrowLeft) => 21,
                        Key::Named(NamedKey::ArrowRight) => 22,
                        Key::Character(s) => s.chars().next().map(|c| c as i32).unwrap_or(0),
                        _ => 0,
                    };
                    rt.hle.input.push_key(action, keycode);
                }
                if event.state == ElementState::Pressed {
                    if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
                        event_loop.exit();
                    }
                }
            }
            WindowEvent::RedrawRequested => self.render_frame(event_loop),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() && !event_loop.exiting() {
            if let Some(ref win) = self.window {
                win.request_redraw();
            }
        }
    }
}

pub fn run_live_window(cfg: LiveWindowConfig) -> Result<LiveWindowStats> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = LiveApp::new(cfg.clone());
    event_loop.run_app(&mut app)?;
    if let Some(err) = app.init_err {
        return Err(err);
    }
    Ok(app.stats.unwrap_or_else(|| {
        let elapsed = app.start_time.elapsed().as_secs_f64();
        let (renderer, gl_version) = app
            .rt
            .as_ref()
            .and_then(|r| r.angle_gles.as_ref())
            .map(|a| (a.renderer.clone(), a.version.clone()))
            .unwrap_or_default();
        LiveWindowStats {
            frames: 0,
            elapsed_secs: elapsed,
            avg_fps: 0.0,
            renderer,
            gl_version,
        }
    }))
}

// ---- Software-rendered interactive window (2D ViewTree / launcher) ----

const SW_VS_SRC: &str = r#"
attribute vec2 aPos;
varying vec2 vUv;
void main() {
    vUv = vec2(aPos.x * 0.5 + 0.5, 0.5 - aPos.y * 0.5);
    gl_Position = vec4(aPos, 0.0, 1.0);
}
"#;

const SW_FS_SRC: &str = r#"
precision mediump float;
uniform sampler2D uTex;
varying vec2 vUv;
void main() {
    gl_FragColor = texture2D(uTex, vUv);
}
"#;

/// A 2D surface that renders itself into a `Bitmap` and consumes pointer input
/// in bitmap pixel coordinates (top-left origin).
pub trait SoftwareSurface {
    fn preferred_size(&self) -> (u32, u32);
    fn window_title(&self) -> String;
    fn render_frame(&mut self, width: u32, height: u32) -> Bitmap;
    fn pointer_move(&mut self, _x: i32, _y: i32) -> bool {
        false
    }
    fn pointer_click(&mut self, _x: i32, _y: i32) -> bool {
        false
    }
    /// `lines` follows winit's wheel convention: positive scrolls up.
    fn wheel(&mut self, _x: i32, _y: i32, _lines: i32) -> bool {
        false
    }
}

#[derive(Debug, Clone)]
pub struct SoftwareWindowConfig {
    pub width: u32,
    pub height: u32,
    pub vsync: bool,
    pub duration_secs: Option<f64>,
    pub snapshot_out: Option<PathBuf>,
}

impl Default for SoftwareWindowConfig {
    fn default() -> Self {
        Self {
            width: 960,
            height: 640,
            vsync: false,
            duration_secs: None,
            snapshot_out: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SoftwareWindowStats {
    pub frames: u64,
    pub clicks: u64,
    pub hover_events: u64,
    pub wheel_events: u64,
    pub elapsed_secs: f64,
    pub renderer: String,
    pub gl_version: String,
}

struct SoftwareApp<'a, S: SoftwareSurface + ?Sized> {
    surface: &'a mut S,
    cfg: SoftwareWindowConfig,
    window: Option<Arc<Window>>,
    angle: Option<AngleGles>,
    texture: u32,
    tex_size: (u32, u32),
    dirty: bool,
    cursor: (f32, f32),
    start: Instant,
    frames: u64,
    clicks: u64,
    hovers: u64,
    wheels: u64,
    last_bitmap: Option<Bitmap>,
    init_err: Option<anyhow::Error>,
    stats: Option<SoftwareWindowStats>,
    frame_w: u32,
    frame_h: u32,
}

impl<'a, S: SoftwareSurface + ?Sized> SoftwareApp<'a, S> {
    fn new(surface: &'a mut S, cfg: SoftwareWindowConfig) -> Self {
        let (pw, ph) = surface.preferred_size();
        let width = if cfg.width == 0 { pw } else { cfg.width };
        let height = if cfg.height == 0 { ph } else { cfg.height };
        let cfg = SoftwareWindowConfig {
            width,
            height,
            ..cfg
        };
        Self {
            surface,
            cfg,
            window: None,
            angle: None,
            texture: 0,
            tex_size: (0, 0),
            dirty: true,
            cursor: (0.0, 0.0),
            start: Instant::now(),
            frames: 0,
            clicks: 0,
            hovers: 0,
            wheels: 0,
            last_bitmap: None,
            init_err: None,
            stats: None,
            frame_w: width,
            frame_h: height,
        }
    }

    fn init_graphics(&mut self, window: Arc<Window>) -> Result<()> {
        let size = window.inner_size();
        let w = size.width.max(1);
        let h = size.height.max(1);

        let raw = window.window_handle()?.as_raw();
        let hwnd: *mut c_void = match raw {
            RawWindowHandle::Win32(h) => h.hwnd.get() as *mut c_void,
            _ => bail!("unsupported native window handle for ANGLE window surface"),
        };

        let mut angle = AngleGles::new_window(hwnd, w, h, self.cfg.vsync)?;
        angle.gl_clear_color(0.02, 0.03, 0.05, 1.0);

        let vs = angle.gl_create_shader(0x8B31);
        angle.gl_shader_source(vs, SW_VS_SRC);
        angle.gl_compile_shader(vs)?;
        let fs = angle.gl_create_shader(0x8B30);
        angle.gl_shader_source(fs, SW_FS_SRC);
        angle.gl_compile_shader(fs)?;
        let prog = angle.gl_create_program();
        angle.gl_attach_shader(prog, vs);
        angle.gl_attach_shader(prog, fs);
        angle.gl_link_program(prog)?;
        angle.gl_use_program(prog);

        // Fullscreen quad: two triangles over NDC [-1, 1].
        let verts: [f32; 12] = [
            -1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0,
        ];
        let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
        let vbo = angle.gl_gen_buffers(1)[0];
        angle.gl_bind_buffer(0x8892, vbo);
        angle.gl_buffer_data(0x8892, &vbytes, 0x88E4);
        let pos_loc = angle.gl_get_attrib_location(prog, "aPos") as u32;
        angle.gl_enable_vertex_attrib_array(pos_loc);
        angle.gl_vertex_attrib_pointer(pos_loc, 2, 0x1406, false, 8, 0);

        let tex_loc = angle.gl_get_uniform_location(prog, "uTex");
        let texture = angle.gl_gen_textures(1)[0];
        angle.gl_active_texture(0x84C0);
        angle.gl_bind_texture(0x0DE1, texture);
        angle.gl_tex_parameteri(0x0DE1, 0x2801, 0x2600);
        angle.gl_tex_parameteri(0x0DE1, 0x2800, 0x2600);
        angle.gl_tex_parameteri(0x0DE1, 0x2802, 0x812F);
        angle.gl_tex_parameteri(0x0DE1, 0x2803, 0x812F);
        angle.gl_pixel_store_i(0x0CF5, 1);
        if tex_loc >= 0 {
            angle.gl_uniform_1i(tex_loc, 0);
        }

        self.texture = texture;
        self.tex_size = (0, 0);
        self.angle = Some(angle);
        self.window = Some(window);
        self.frame_w = w;
        self.frame_h = h;
        self.start = Instant::now();
        self.dirty = true;
        Ok(())
    }

    fn render_and_present(&mut self) {
        let w = self.frame_w.max(1);
        let h = self.frame_h.max(1);
        let bmp = self.surface.render_frame(w, h);
        if let Some(angle) = self.angle.as_mut() {
            angle.gl_viewport(0, 0, w as i32, h as i32);
            angle.gl_bind_texture(0x0DE1, self.texture);
            if self.tex_size != (bmp.width, bmp.height) {
                angle.gl_tex_image_2d(
                    0x0DE1,
                    0,
                    0x1908,
                    bmp.width as i32,
                    bmp.height as i32,
                    0,
                    0x1908,
                    0x1401,
                    Some(&bmp.rgba),
                );
                self.tex_size = (bmp.width, bmp.height);
            } else {
                angle.gl_tex_sub_image_2d(
                    0x0DE1,
                    0,
                    0,
                    0,
                    bmp.width as i32,
                    bmp.height as i32,
                    0x1908,
                    0x1401,
                    &bmp.rgba,
                );
            }
            angle.gl_clear(0x4000);
            angle.gl_draw_arrays(0x0004, 0, 6);
            angle.egl_swap_buffers();
        }
        self.frames += 1;
        self.last_bitmap = Some(bmp);
    }

    fn finish(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(snap) = &self.cfg.snapshot_out {
            if let Some(bmp) = &self.last_bitmap {
                let _ = bmp.save_png(snap);
            }
        }
        let (renderer, gl_version) = self
            .angle
            .as_ref()
            .map(|a| (a.renderer.clone(), a.version.clone()))
            .unwrap_or_default();
        self.stats = Some(SoftwareWindowStats {
            frames: self.frames,
            clicks: self.clicks,
            hover_events: self.hovers,
            wheel_events: self.wheels,
            elapsed_secs: self.start.elapsed().as_secs_f64(),
            renderer,
            gl_version,
        });
        event_loop.exit();
    }
}

impl<S: SoftwareSurface + ?Sized> ApplicationHandler for SoftwareApp<'_, S> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title(self.surface.window_title())
            .with_inner_size(LogicalSize::new(self.cfg.width, self.cfg.height));
        match event_loop.create_window(attrs) {
            Ok(win) => {
                if let Err(e) = self.init_graphics(Arc::new(win)) {
                    self.init_err = Some(e);
                    event_loop.exit();
                }
            }
            Err(e) => {
                self.init_err = Some(e.into());
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => self.finish(event_loop),
            WindowEvent::Resized(new_size) => {
                self.frame_w = new_size.width.max(1);
                self.frame_h = new_size.height.max(1);
                if let Some(angle) = self.angle.as_mut() {
                    angle.resize(self.frame_w, self.frame_h);
                }
                self.dirty = true;
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32, position.y as f32);
                if self
                    .surface
                    .pointer_move(position.x as i32, position.y as i32)
                {
                    self.hovers += 1;
                    self.dirty = true;
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = (self.cursor.0 as i32, self.cursor.1 as i32);
                if self.surface.pointer_click(x, y) {
                    self.clicks += 1;
                }
                self.dirty = true;
                if let Some(win) = &self.window {
                    win.set_title(&self.surface.window_title());
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 48.0) as f32,
                };
                let lines = lines.round() as i32;
                if lines != 0 {
                    let (x, y) = (self.cursor.0 as i32, self.cursor.1 as i32);
                    if self.surface.wheel(x, y, lines) {
                        self.wheels += 1;
                        self.dirty = true;
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && matches!(event.logical_key, Key::Named(NamedKey::Escape))
                {
                    self.finish(event_loop);
                }
            }
            WindowEvent::RedrawRequested => {
                if self.dirty {
                    self.dirty = false;
                    self.render_and_present();
                    if let Some(win) = &self.window {
                        win.set_title(&self.surface.window_title());
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(limit) = self.cfg.duration_secs {
            if self.start.elapsed().as_secs_f64() >= limit {
                self.finish(event_loop);
                return;
            }
        }
        if self.dirty && !event_loop.exiting() {
            if let Some(win) = &self.window {
                win.request_redraw();
            }
        }
    }
}

/// Opens a native window, presents a [`SoftwareSurface`] as a fullscreen RGBA
/// texture through ANGLE GLES, and routes click / hover / wheel input back
/// into the surface in bitmap pixel coordinates.
pub fn run_software_window<S: SoftwareSurface + ?Sized>(
    surface: &mut S,
    cfg: SoftwareWindowConfig,
) -> Result<SoftwareWindowStats> {
    let event_loop = EventLoop::new()?;
    let control = if cfg.duration_secs.is_some() {
        ControlFlow::Poll
    } else {
        ControlFlow::Wait
    };
    event_loop.set_control_flow(control);
    let mut app = SoftwareApp::new(surface, cfg);
    event_loop.run_app(&mut app)?;
    if let Some(err) = app.init_err.take() {
        return Err(err);
    }
    if let Some(stats) = app.stats.take() {
        return Ok(stats);
    }
    let (renderer, gl_version) = app
        .angle
        .as_ref()
        .map(|a| (a.renderer.clone(), a.version.clone()))
        .unwrap_or_default();
    Ok(SoftwareWindowStats {
        frames: app.frames,
        clicks: app.clicks,
        hover_events: app.hovers,
        wheel_events: app.wheels,
        elapsed_secs: app.start.elapsed().as_secs_f64(),
        renderer,
        gl_version,
    })
}
