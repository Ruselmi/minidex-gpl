//! Windows presentation adapter for `crates/droiduin/src/display` (stage 3a).
//!
//! Wraps `win32_host::HostWindow` and translates `HostEvent` into the display layer's
//! [`Event`] types so the rest of Droiduin can drive a native Win32 window per Android app
//! through the same event contract as Wayland.

#![cfg(target_os = "windows")]

use std::io;
use std::time::Instant;

use skia_safe::{AlphaType, Canvas, Color, ColorType, ImageInfo, Picture, surfaces};
use win32_host::{HostEvent, HostWindow, PointerButton, WindowConfig};

use super::event::{Event, Modifiers, PointerKind, TouchKind, WindowId};
use super::metrics::WindowSize;

/// Linux evdev button codes used by `PointerKind::{Down, Up}`.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

/// Wraps a [`HostWindow`] and converts its events into [`Event`]s.
pub struct Win32Window {
    id: WindowId,
    inner: HostWindow,
    framebuffer: Vec<u8>,
    started: Instant,
    last_x: f32,
    last_y: f32,
}

impl Win32Window {
    /// Opens a native Win32 window with the given `WindowId` and config.
    pub fn create(id: WindowId, config: WindowConfig) -> io::Result<Self> {
        let inner = HostWindow::create(config)?;
        Ok(Self {
            id,
            inner,
            framebuffer: Vec::new(),
            started: Instant::now(),
            last_x: 0.0,
            last_y: 0.0,
        })
    }

    pub fn id(&self) -> WindowId {
        self.id
    }

    pub fn hwnd(&self) -> usize {
        self.inner.hwnd()
    }

    pub fn dpi_scale(&self) -> f32 {
        self.inner.dpi_scale()
    }

    pub fn client_size(&self) -> (u32, u32) {
        self.inner.client_size()
    }

    /// Presents a tightly packed 32-bit BGRA framebuffer to the Win32 window.
    pub fn present_bgra(&self, pixels: &[u8], width: u32, height: u32) -> io::Result<()> {
        self.inner.present_bgra(pixels, width, height)
    }

    /// Renders a frame into the window's BGRA raster buffer using a Skia [`Canvas`] and
    /// presents it via `win32_host::HostWindow::present_bgra`.
    pub fn draw_frame<F>(&mut self, clear: Color, draw: F) -> io::Result<()>
    where
        F: FnOnce(&Canvas, u32, u32),
    {
        let (w, h) = self.inner.client_size();
        let w = w.max(1);
        let h = h.max(1);
        let row_bytes = (w as usize) * 4;
        let needed = row_bytes * (h as usize);
        if self.framebuffer.len() != needed {
            self.framebuffer.resize(needed, 0);
        }
        let info = ImageInfo::new(
            (w as i32, h as i32),
            ColorType::BGRA8888,
            AlphaType::Premul,
            None,
        );
        let mut surface = surfaces::wrap_pixels(&info, &mut self.framebuffer, row_bytes, None)
            .ok_or_else(|| io::Error::other("failed to wrap Win32 BGRA framebuffer with Skia"))?;
        let canvas = surface.canvas();
        canvas.clear(clear);
        draw(canvas, w, h);
        drop(surface);
        self.inner.present_bgra(&self.framebuffer, w, h)
    }

    /// Replays a recorded Skia [`Picture`] onto the window's raster surface and presents it.
    pub fn present_picture(&mut self, picture: &Picture, clear: Color) -> io::Result<()> {
        self.draw_frame(clear, |canvas, _, _| {
            picture.playback(canvas);
        })
    }

    /// Drains pending Win32 messages and maps them to Droiduin display [`Event`]s.
    pub fn poll_events(&mut self) -> Vec<Event> {
        let dpi_scale = self.inner.dpi_scale();
        let time_ms = self.started.elapsed().as_millis() as u64;
        let raw = self.inner.poll_events();
        let mut out = Vec::with_capacity(raw.len());
        for ev in raw {
            if let Some(mapped) = self.translate(ev, dpi_scale, time_ms) {
                out.push(mapped);
            }
        }
        out
    }

    fn translate(&mut self, ev: HostEvent, dpi_scale: f32, time_ms: u64) -> Option<Event> {
        let scale_120 = (dpi_scale.max(0.5) * 120.0).round() as u32;
        match ev {
            HostEvent::Resize { width, height } => {
                let w = width.max(1);
                let h = height.max(1);
                let size = WindowSize {
                    width_px: w,
                    height_px: h,
                    width_logical: ((w as f32) / dpi_scale.max(0.5)).round().max(1.0) as u32,
                    height_logical: ((h as f32) / dpi_scale.max(0.5)).round().max(1.0) as u32,
                    scale_120,
                    host_scale_120: scale_120,
                    density: dpi_scale.max(0.5),
                };
                Some(Event::Configure {
                    window: self.id,
                    size,
                    activated: true,
                    maximized: false,
                    floating: true,
                })
            }
            HostEvent::Close => Some(Event::Close { window: self.id }),
            HostEvent::Key { vk, pressed } => Some(Event::Key {
                window: self.id,
                pressed,
                code: vk,
                utf8: None,
                modifiers: Modifiers::default(),
                time_ms,
            }),
            HostEvent::Char { ch } => Some(Event::Key {
                window: self.id,
                pressed: true,
                code: 0,
                utf8: Some(ch.to_string()),
                modifiers: Modifiers::default(),
                time_ms,
            }),
            HostEvent::MouseMove { x, y } => {
                self.last_x = x as f32;
                self.last_y = y as f32;
                Some(Event::Pointer {
                    window: self.id,
                    x: self.last_x,
                    y: self.last_y,
                    kind: PointerKind::Motion,
                    modifiers: Modifiers::default(),
                    time_ms,
                })
            }
            HostEvent::MouseButton {
                button,
                pressed,
                x,
                y,
            } => {
                self.last_x = x as f32;
                self.last_y = y as f32;
                let code = match button {
                    PointerButton::Left => BTN_LEFT,
                    PointerButton::Right => BTN_RIGHT,
                    PointerButton::Middle => BTN_MIDDLE,
                    PointerButton::Other(c) => c,
                };
                let kind = if pressed {
                    PointerKind::Down { button: code }
                } else {
                    PointerKind::Up { button: code }
                };
                Some(Event::Pointer {
                    window: self.id,
                    x: self.last_x,
                    y: self.last_y,
                    kind,
                    modifiers: Modifiers::default(),
                    time_ms,
                })
            }
            HostEvent::Wheel { delta_y } => {
                let steps_y = delta_y / 120;
                Some(Event::Pointer {
                    window: self.id,
                    x: self.last_x,
                    y: self.last_y,
                    kind: PointerKind::Axis {
                        dx: 0.0,
                        dy: -(delta_y as f32) / 4.0,
                        steps_x: 0,
                        steps_y: -steps_y,
                        finger: false,
                        stop: false,
                    },
                    modifiers: Modifiers::default(),
                    time_ms,
                })
            }
            HostEvent::Pointer {
                id,
                pressed,
                x,
                y,
            } => Some(Event::Touch {
                window: self.id,
                id: id as i32,
                x: x as f32,
                y: y as f32,
                kind: if pressed {
                    TouchKind::Down
                } else {
                    TouchKind::Up
                },
                time_ms,
            }),
        }
    }
}
