// SPDX-License-Identifier: GPL-3.0-or-later
//! Desktop window input -> runtime `ViewTree` bridge for M8.
//!
//! Converts window-space pointer, wheel, and keyboard events into view-space
//! gestures dispatched to `ui_canvas::ViewTree` and emitted as [`InputAction`]
//! callbacks for the launcher/app views: hit-testing, press/click/double-click/
//! long-press/drag, scroll offsets, focused text editing, focus traversal, and
//! accessibility labels.
//!
//! The bridge is device-agnostic: input events carry plain coordinates and
//! timestamps, so it can be driven from `winit` (`live_window`) or from tests
//! without a GPU or window. No extra dependencies.

use crate::ui_canvas::{Rect, ViewKind, ViewNode, ViewTree};
use std::collections::{HashMap, VecDeque};

pub const DEFAULT_LONG_PRESS_MS: u64 = 500;
pub const DEFAULT_DOUBLE_CLICK_MS: u64 = 300;
pub const DEFAULT_TOUCH_SLOP: f32 = 8.0;

// ---------------------------------------------------------------------------
// Coordinate transform
// ---------------------------------------------------------------------------

/// How the logical view canvas is fitted into the desktop window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleMode {
    /// Non-uniform scale, no letterbox (may distort).
    Stretch,
    /// Uniform scale, centered letterbox/pillarbox (default).
    Fit,
    /// Uniform scale, centered crop (view may extend outside the window).
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// Maps window coordinates (logical window units, as delivered by `winit`'s
/// `LogicalPosition`/`LogicalSize`) to view-canvas pixel coordinates and back.
///
/// `scale_factor` is the window's DPI scale (logical -> physical); pass `1.0`
/// when events already arrive in physical window pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub window_width: u32,
    pub window_height: u32,
    pub view_width: u32,
    pub view_height: u32,
    pub mode: ScaleMode,
    pub scale_factor: f32,
}

impl Viewport {
    pub fn new(window_width: u32, window_height: u32, view_width: u32, view_height: u32) -> Self {
        Self {
            window_width,
            window_height,
            view_width,
            view_height,
            mode: ScaleMode::Fit,
            scale_factor: 1.0,
        }
    }

    pub fn with_mode(mut self, mode: ScaleMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn with_scale_factor(mut self, scale_factor: f32) -> Self {
        self.scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        self
    }

    pub fn resize(&mut self, window_width: u32, window_height: u32) {
        self.window_width = window_width.max(1);
        self.window_height = window_height.max(1);
    }

    pub fn set_view_size(&mut self, view_width: u32, view_height: u32) {
        self.view_width = view_width.max(1);
        self.view_height = view_height.max(1);
    }

    fn sf(&self) -> f32 {
        if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        }
    }

    fn phys(&self) -> (f32, f32) {
        (
            self.window_width.max(1) as f32 * self.sf(),
            self.window_height.max(1) as f32 * self.sf(),
        )
    }

    /// Physical window pixels per view pixel, and the physical offset of the
    /// view canvas inside the window.
    fn axes(&self) -> (f32, f32, f32, f32) {
        let (pw, ph) = self.phys();
        let vw = self.view_width.max(1) as f32;
        let vh = self.view_height.max(1) as f32;
        match self.mode {
            ScaleMode::Stretch => (pw / vw, ph / vh, 0.0, 0.0),
            ScaleMode::Fit => {
                let s = (pw / vw).min(ph / vh);
                (s, s, (pw - vw * s) / 2.0, (ph - vh * s) / 2.0)
            }
            ScaleMode::Fill => {
                let s = (pw / vw).max(ph / vh);
                (s, s, (pw - vw * s) / 2.0, (ph - vh * s) / 2.0)
            }
        }
    }

    /// View pixels per logical window unit (x, y).
    pub fn scales(&self) -> (f32, f32) {
        let (sx, sy, _, _) = self.axes();
        (self.sf() / sx, self.sf() / sy)
    }

    /// Offset of the view canvas in physical window pixels.
    pub fn offset(&self) -> (f32, f32) {
        let (_, _, ox, oy) = self.axes();
        (ox, oy)
    }

    /// Content rectangle of the view canvas in logical window units.
    pub fn content_rect(&self) -> RectF {
        let (sx, sy, ox, oy) = self.axes();
        RectF {
            x: ox / self.sf(),
            y: oy / self.sf(),
            w: self.view_width.max(1) as f32 * sx / self.sf(),
            h: self.view_height.max(1) as f32 * sy / self.sf(),
        }
    }

    /// Logical window coordinates -> view-canvas coordinates.
    pub fn window_to_view(&self, x: f32, y: f32) -> (f32, f32) {
        let (sx, sy, ox, oy) = self.axes();
        ((x * self.sf() - ox) / sx, (y * self.sf() - oy) / sy)
    }

    /// View-canvas coordinates -> logical window coordinates.
    pub fn view_to_window(&self, vx: f32, vy: f32) -> (f32, f32) {
        let (sx, sy, ox, oy) = self.axes();
        ((vx * sx + ox) / self.sf(), (vy * sy + oy) / self.sf())
    }

    /// Logical window coordinates -> floored view pixel indices.
    pub fn window_to_view_px(&self, x: f32, y: f32) -> (i32, i32) {
        let (vx, vy) = self.window_to_view(x, y);
        (vx.floor() as i32, vy.floor() as i32)
    }

    /// True when the logical window point lies inside the visible content area.
    pub fn contains_window(&self, x: f32, y: f32) -> bool {
        let (vx, vy) = self.window_to_view(x, y);
        vx >= 0.0
            && vy >= 0.0
            && vx < self.view_width.max(1) as f32
            && vy < self.view_height.max(1) as f32
    }
}

// ---------------------------------------------------------------------------
// Events and actions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
    Cancel,
}

/// Pointer/touch event in logical window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchEvent {
    pub phase: TouchPhase,
    pub x: f32,
    pub y: f32,
    pub pointer_id: i32,
    pub timestamp_ms: u64,
}

impl TouchEvent {
    pub fn new(phase: TouchPhase, x: f32, y: f32, timestamp_ms: u64) -> Self {
        Self {
            phase,
            x,
            y,
            pointer_id: 0,
            timestamp_ms,
        }
    }

    pub fn with_pointer_id(mut self, pointer_id: i32) -> Self {
        self.pointer_id = pointer_id;
        self
    }
}

/// Mouse-wheel / trackpad scroll event in logical window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollEvent {
    pub x: f32,
    pub y: f32,
    pub delta_x: f32,
    pub delta_y: f32,
}

impl ScrollEvent {
    pub fn new(x: f32, y: f32, delta_x: f32, delta_y: f32) -> Self {
        Self {
            x,
            y,
            delta_x,
            delta_y,
        }
    }
}

/// Keyboard input translated from desktop key events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyInput {
    /// Printable text (single character or IME commit).
    Text(String),
    Backspace,
    Delete,
    Enter,
    /// Android Back / desktop Escape.
    Back,
    Tab,
    ShiftTab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
}

// ---------------------------------------------------------------------------
// Android keycodes / meta state
// ---------------------------------------------------------------------------

pub const AKEYCODE_HOME: i32 = 3;
pub const AKEYCODE_BACK: i32 = 4;
pub const AKEYCODE_0: i32 = 7;
pub const AKEYCODE_1: i32 = 8;
pub const AKEYCODE_2: i32 = 9;
pub const AKEYCODE_3: i32 = 10;
pub const AKEYCODE_4: i32 = 11;
pub const AKEYCODE_5: i32 = 12;
pub const AKEYCODE_6: i32 = 13;
pub const AKEYCODE_7: i32 = 14;
pub const AKEYCODE_8: i32 = 15;
pub const AKEYCODE_9: i32 = 16;
pub const AKEYCODE_STAR: i32 = 17;
pub const AKEYCODE_POUND: i32 = 18;
pub const AKEYCODE_DPAD_UP: i32 = 19;
pub const AKEYCODE_DPAD_DOWN: i32 = 20;
pub const AKEYCODE_DPAD_LEFT: i32 = 21;
pub const AKEYCODE_DPAD_RIGHT: i32 = 22;
pub const AKEYCODE_DPAD_CENTER: i32 = 23;
pub const AKEYCODE_A: i32 = 29;
pub const AKEYCODE_B: i32 = 30;
pub const AKEYCODE_C: i32 = 31;
pub const AKEYCODE_D: i32 = 32;
pub const AKEYCODE_E: i32 = 33;
pub const AKEYCODE_F: i32 = 34;
pub const AKEYCODE_G: i32 = 35;
pub const AKEYCODE_H: i32 = 36;
pub const AKEYCODE_I: i32 = 37;
pub const AKEYCODE_J: i32 = 38;
pub const AKEYCODE_K: i32 = 39;
pub const AKEYCODE_L: i32 = 40;
pub const AKEYCODE_M: i32 = 41;
pub const AKEYCODE_N: i32 = 42;
pub const AKEYCODE_O: i32 = 43;
pub const AKEYCODE_P: i32 = 44;
pub const AKEYCODE_Q: i32 = 45;
pub const AKEYCODE_R: i32 = 46;
pub const AKEYCODE_S: i32 = 47;
pub const AKEYCODE_T: i32 = 48;
pub const AKEYCODE_U: i32 = 49;
pub const AKEYCODE_V: i32 = 50;
pub const AKEYCODE_W: i32 = 51;
pub const AKEYCODE_X: i32 = 52;
pub const AKEYCODE_Y: i32 = 53;
pub const AKEYCODE_Z: i32 = 54;
pub const AKEYCODE_COMMA: i32 = 55;
pub const AKEYCODE_PERIOD: i32 = 56;
pub const AKEYCODE_TAB: i32 = 61;
pub const AKEYCODE_SPACE: i32 = 62;
pub const AKEYCODE_ENTER: i32 = 66;
pub const AKEYCODE_DEL: i32 = 67;
pub const AKEYCODE_GRAVE: i32 = 68;
pub const AKEYCODE_MINUS: i32 = 69;
pub const AKEYCODE_EQUALS: i32 = 70;
pub const AKEYCODE_LEFT_BRACKET: i32 = 71;
pub const AKEYCODE_RIGHT_BRACKET: i32 = 72;
pub const AKEYCODE_BACKSLASH: i32 = 73;
pub const AKEYCODE_SEMICOLON: i32 = 74;
pub const AKEYCODE_APOSTROPHE: i32 = 75;
pub const AKEYCODE_SLASH: i32 = 76;
pub const AKEYCODE_AT: i32 = 77;
pub const AKEYCODE_PLUS: i32 = 81;
pub const AKEYCODE_ESCAPE: i32 = 111;
pub const AKEYCODE_FORWARD_DEL: i32 = 112;
pub const AKEYCODE_MOVE_HOME: i32 = 122;
pub const AKEYCODE_MOVE_END: i32 = 123;

pub const AMETA_SHIFT_ON: u32 = 0x1;
pub const AMETA_ALT_ON: u32 = 0x2;
pub const AMETA_CTRL_ON: u32 = 0x1000;

/// Key event phase: Android `ACTION_DOWN` / `ACTION_UP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Down,
    Up,
}

/// Android-flavoured key event delivered to the bridge.
///
/// `keycode` is an Android `AKEYCODE_*` value. `text` carries the printable
/// text resolved by the host (winit `KeyEvent::text`), which takes precedence
/// over the keycode-derived ASCII fallback for printable keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    pub action: KeyAction,
    pub keycode: i32,
    pub meta_state: u32,
    pub repeat_count: u32,
    pub timestamp_ms: u64,
    pub text: Option<String>,
}

impl KeyEvent {
    pub fn down(keycode: i32, timestamp_ms: u64) -> Self {
        Self {
            action: KeyAction::Down,
            keycode,
            meta_state: 0,
            repeat_count: 0,
            timestamp_ms,
            text: None,
        }
    }

    pub fn up(keycode: i32, timestamp_ms: u64) -> Self {
        Self {
            action: KeyAction::Up,
            keycode,
            meta_state: 0,
            repeat_count: 0,
            timestamp_ms,
            text: None,
        }
    }

    pub fn with_meta_state(mut self, meta_state: u32) -> Self {
        self.meta_state = meta_state;
        self
    }

    pub fn with_repeat_count(mut self, repeat_count: u32) -> Self {
        self.repeat_count = repeat_count;
        self
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }
}

/// Resolve an Android keycode (+ meta state) to the bridge's semantic key.
/// Returns `None` for unmapped keycodes (the raw `KeyDown`/`KeyUp` action is
/// still emitted).
pub fn key_input_for_android_keycode(keycode: i32, meta_state: u32) -> Option<KeyInput> {
    let shift = meta_state & AMETA_SHIFT_ON != 0;
    match keycode {
        AKEYCODE_BACK | AKEYCODE_ESCAPE => return Some(KeyInput::Back),
        AKEYCODE_DEL => return Some(KeyInput::Backspace),
        AKEYCODE_FORWARD_DEL => return Some(KeyInput::Delete),
        AKEYCODE_ENTER | AKEYCODE_DPAD_CENTER => return Some(KeyInput::Enter),
        AKEYCODE_TAB => {
            return Some(if shift {
                KeyInput::ShiftTab
            } else {
                KeyInput::Tab
            })
        }
        AKEYCODE_DPAD_UP => return Some(KeyInput::Up),
        AKEYCODE_DPAD_DOWN => return Some(KeyInput::Down),
        AKEYCODE_DPAD_LEFT => return Some(KeyInput::Left),
        AKEYCODE_DPAD_RIGHT => return Some(KeyInput::Right),
        AKEYCODE_MOVE_HOME => return Some(KeyInput::Home),
        AKEYCODE_MOVE_END => return Some(KeyInput::End),
        _ => {}
    }
    if meta_state & (AMETA_CTRL_ON | AMETA_ALT_ON) != 0 {
        return None;
    }
    if (AKEYCODE_A..=AKEYCODE_Z).contains(&keycode) {
        let idx = (keycode - AKEYCODE_A) as u8;
        let ch = if shift {
            b'A' + idx
        } else {
            b'a' + idx
        } as char;
        return Some(KeyInput::Text(ch.to_string()));
    }
    if (AKEYCODE_0..=AKEYCODE_9).contains(&keycode) {
        let digit = (keycode - AKEYCODE_0) as u8;
        const SHIFTED: [char; 10] = [')', '!', '@', '#', '$', '%', '^', '&', '*', '('];
        let ch = if shift {
            SHIFTED[digit as usize]
        } else {
            (b'0' + digit) as char
        };
        return Some(KeyInput::Text(ch.to_string()));
    }
    let (plain, shifted) = match keycode {
        AKEYCODE_SPACE => (' ', ' '),
        AKEYCODE_COMMA => (',', '<'),
        AKEYCODE_PERIOD => ('.', '>'),
        AKEYCODE_GRAVE => ('`', '~'),
        AKEYCODE_MINUS => ('-', '_'),
        AKEYCODE_EQUALS => ('=', '+'),
        AKEYCODE_LEFT_BRACKET => ('[', '{'),
        AKEYCODE_RIGHT_BRACKET => (']', '}'),
        AKEYCODE_BACKSLASH => ('\\', '|'),
        AKEYCODE_SEMICOLON => (';', ':'),
        AKEYCODE_APOSTROPHE => ('\'', '"'),
        AKEYCODE_SLASH => ('/', '?'),
        AKEYCODE_STAR => ('*', '+'),
        AKEYCODE_POUND => ('#', '#'),
        AKEYCODE_AT => ('@', '@'),
        AKEYCODE_PLUS => ('+', '+'),
        _ => return None,
    };
    Some(KeyInput::Text(
        if shift { shifted } else { plain }.to_string(),
    ))
}

// ---------------------------------------------------------------------------
// IME state and events
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImeVisibility {
    Hidden,
    Visible,
}

/// IME commands from the on-screen keyboard / host input connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeEvent {
    /// Show the soft keyboard.
    Show,
    /// Hide the soft keyboard (cancels an active composition first).
    Hide,
    /// `setComposingText`: replace the current composing region, or insert at
    /// the cursor when there is none.
    Compose(String),
    /// `commitText`: replace the composing region (or insert at the cursor)
    /// with final text and clear the composition.
    Commit(String),
    /// `finishComposingText` with rollback: remove composing text and restore
    /// the buffer that existed before composition.
    Cancel,
}

/// Snapshot of the active composition (character offsets, not bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Composition {
    pub view: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

#[derive(Debug, Clone)]
struct ActiveComposition {
    view: String,
    start: usize,
    end: usize,
}

/// Ordered input event for the deterministic queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AndroidInputEvent {
    Key(KeyEvent),
    Ime(ImeEvent),
}

/// Callbacks emitted by the bridge for the launcher / app views.
///
/// Coordinates are in view-canvas pixels (floored).
#[derive(Debug, Clone, PartialEq)]
pub enum InputAction {
    Press {
        view: String,
        x: i32,
        y: i32,
    },
    Click {
        view: String,
        x: i32,
        y: i32,
    },
    DoubleClick {
        view: String,
        x: i32,
        y: i32,
    },
    LongPress {
        view: String,
        x: i32,
        y: i32,
    },
    Drag {
        view: Option<String>,
        x: i32,
        y: i32,
        dx: f32,
        dy: f32,
    },
    DragEnd {
        view: Option<String>,
        x: i32,
        y: i32,
    },
    Scroll {
        view: Option<String>,
        x: i32,
        y: i32,
        dx: f32,
        dy: f32,
        offset_x: f32,
        offset_y: f32,
    },
    FocusChanged {
        from: Option<String>,
        to: Option<String>,
    },
    TextChanged {
        view: String,
        text: String,
    },
    /// Text typed while no editable view is focused.
    TextInput {
        view: Option<String>,
        text: String,
    },
    /// Enter pressed in a focused EditText.
    Submit {
        view: String,
        text: String,
    },
    /// Enter pressed with nothing activatable focused.
    Enter {
        view: Option<String>,
    },
    /// Back with no focus to clear.
    Back,
    /// Raw key-down event (emitted before any semantic text/focus action).
    KeyDown {
        keycode: i32,
        repeat_count: u32,
    },
    /// Raw key-up event.
    KeyUp {
        keycode: i32,
    },
    /// Soft keyboard visibility changed.
    ImeVisibilityChanged {
        visible: bool,
    },
    /// Composing region changed (`setComposingText`).
    CompositionChanged {
        view: String,
        text: String,
        composing: String,
        start: usize,
        end: usize,
    },
    /// Composition was replaced by final text (`commitText`).
    CompositionCommitted {
        view: String,
        text: String,
        committed: String,
    },
    /// Composition was rolled back and removed.
    CompositionCancelled {
        view: String,
        text: String,
    },
}

// ---------------------------------------------------------------------------
// Accessibility
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct AccessibilityNode {
    pub id: String,
    pub role: &'static str,
    pub label: String,
    pub bounds: Rect,
    pub focusable: bool,
    pub focused: bool,
    pub clickable: bool,
    pub editable: bool,
    pub value: Option<String>,
}

fn role_name(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::Container => "panel",
        ViewKind::TextView => "text",
        ViewKind::Button => "button",
        ViewKind::EditText => "text_field",
    }
}

// ---------------------------------------------------------------------------
// Bridge
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GestureConfig {
    pub long_press_ms: u64,
    pub double_click_ms: u64,
    /// Maximum pointer travel (view pixels) that still counts as a tap.
    pub touch_slop: f32,
}

impl Default for GestureConfig {
    fn default() -> Self {
        Self {
            long_press_ms: DEFAULT_LONG_PRESS_MS,
            double_click_ms: DEFAULT_DOUBLE_CLICK_MS,
            touch_slop: DEFAULT_TOUCH_SLOP,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ViewEntry {
    pub id: String,
    pub kind: ViewKind,
    pub rect: Rect,
    pub text: String,
    pub focusable: bool,
    pub label: Option<String>,
}

#[derive(Debug, Clone)]
struct TextEdit {
    text: String,
    /// Cursor position in characters (not bytes).
    cursor: usize,
}

fn byte_index(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(text.len())
}

impl TextEdit {
    fn new(text: &str) -> Self {
        let cursor = text.chars().count();
        Self {
            text: text.to_string(),
            cursor,
        }
    }

    fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    fn insert_str(&mut self, s: &str) {
        let at = byte_index(&self.text, self.cursor);
        self.text.insert_str(at, s);
        self.cursor += s.chars().count();
    }

    fn backspace(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        let end = byte_index(&self.text, self.cursor);
        let start = byte_index(&self.text, self.cursor - 1);
        self.text.replace_range(start..end, "");
        self.cursor -= 1;
        true
    }

    fn delete(&mut self) -> bool {
        if self.cursor >= self.char_len() {
            return false;
        }
        let start = byte_index(&self.text, self.cursor);
        let end = byte_index(&self.text, self.cursor + 1);
        self.text.replace_range(start..end, "");
        true
    }

    /// Replace character range `start..end` with `s`; returns the new cursor
    /// (immediately after the inserted text).
    fn replace_range(&mut self, start: usize, end: usize, s: &str) -> usize {
        let len = self.char_len();
        let start = start.min(len);
        let end = end.min(len).max(start);
        let b0 = byte_index(&self.text, start);
        let b1 = byte_index(&self.text, end);
        self.text.replace_range(b0..b1, s);
        self.cursor = start + s.chars().count();
        self.cursor
    }

    fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    fn move_right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.char_len());
    }
}

#[derive(Debug, Clone)]
struct ActivePointer {
    pointer_id: i32,
    view: Option<String>,
    down_x: f32,
    down_y: f32,
    last_x: f32,
    last_y: f32,
    down_at_ms: u64,
    dragged: bool,
    long_fired: bool,
}

/// Stateful input bridge between desktop window events and a `ViewTree`.
#[derive(Debug, Clone)]
pub struct InputBridge {
    viewport: Viewport,
    config: GestureConfig,
    views: Vec<ViewEntry>,
    scrollables: HashMap<String, (f32, f32)>,
    scroll_offsets: HashMap<String, (f32, f32)>,
    focused: Option<String>,
    edits: HashMap<String, TextEdit>,
    active: Option<ActivePointer>,
    last_click: Option<(String, u64)>,
    composition: Option<ActiveComposition>,
    ime_visible: bool,
    pressed_keys: HashMap<i32, u32>,
    queued_input: VecDeque<AndroidInputEvent>,
}

impl InputBridge {
    pub fn new(viewport: Viewport) -> Self {
        Self::with_config(viewport, GestureConfig::default())
    }

    pub fn with_config(viewport: Viewport, config: GestureConfig) -> Self {
        Self {
            viewport,
            config,
            views: Vec::new(),
            scrollables: HashMap::new(),
            scroll_offsets: HashMap::new(),
            focused: None,
            edits: HashMap::new(),
            active: None,
            last_click: None,
            composition: None,
            ime_visible: false,
            pressed_keys: HashMap::new(),
            queued_input: VecDeque::new(),
        }
    }

    pub fn viewport(&self) -> &Viewport {
        &self.viewport
    }

    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.viewport = viewport;
    }

    pub fn config(&self) -> &GestureConfig {
        &self.config
    }

    /// Register a view in both the runtime `ViewTree` and the bridge's
    /// hit-test/focus mirror. Call in back-to-front order (same as `add_view`).
    pub fn add_view(&mut self, tree: &mut ViewTree, node: ViewNode) {
        let focusable = matches!(node.kind, ViewKind::Button | ViewKind::EditText);
        self.views.push(ViewEntry {
            id: node.id.clone(),
            kind: node.kind,
            rect: node.rect,
            text: node.text.clone(),
            focusable,
            label: None,
        });
        tree.add_view(node);
    }

    pub fn views(&self) -> &[ViewEntry] {
        &self.views
    }

    pub fn set_focusable(&mut self, id: &str, focusable: bool) {
        if let Some(v) = self.views.iter_mut().find(|v| v.id == id) {
            v.focusable = focusable;
        }
    }

    /// Topmost view whose rect contains the view-space point.
    pub fn hit_test(&self, view_x: f32, view_y: f32) -> Option<&str> {
        let ix = view_x.floor() as i32;
        let iy = view_y.floor() as i32;
        self.views
            .iter()
            .rev()
            .find(|v| v.rect.contains(ix, iy))
            .map(|v| v.id.as_str())
    }

    /// Topmost view under a logical window-space point.
    pub fn view_at_window(&self, x: f32, y: f32) -> Option<&str> {
        let (vx, vy) = self.viewport.window_to_view(x, y);
        self.hit_test(vx, vy)
    }

    fn view_kind(&self, id: &str) -> Option<ViewKind> {
        self.views.iter().find(|v| v.id == id).map(|v| v.kind)
    }

    fn focused_edit_id(&self) -> Option<String> {
        let id = self.focused.clone()?;
        if self.view_kind(&id) == Some(ViewKind::EditText) {
            Some(id)
        } else {
            None
        }
    }

    fn ensure_edit(&mut self, id: &str) {
        if !self.edits.contains_key(id) {
            let initial = self
                .views
                .iter()
                .find(|v| v.id == id)
                .map(|v| v.text.clone())
                .unwrap_or_default();
            self.edits.insert(id.to_string(), TextEdit::new(&initial));
        }
    }

    // -- pointer / gestures -------------------------------------------------

    pub fn handle_touch(&mut self, tree: &mut ViewTree, ev: TouchEvent) -> Vec<InputAction> {
        let mut actions = Vec::new();
        let (vx, vy) = self.viewport.window_to_view(ev.x, ev.y);
        let (ix, iy) = (vx.floor() as i32, vy.floor() as i32);
        let now = ev.timestamp_ms;

        match ev.phase {
            TouchPhase::Down => {
                if let Some(a) = &self.active {
                    if a.pointer_id != ev.pointer_id {
                        return actions;
                    }
                }
                let target = self.hit_test(vx, vy).map(str::to_owned);
                self.active = Some(ActivePointer {
                    pointer_id: ev.pointer_id,
                    view: target.clone(),
                    down_x: vx,
                    down_y: vy,
                    last_x: vx,
                    last_y: vy,
                    down_at_ms: now,
                    dragged: false,
                    long_fired: false,
                });
                if let Some(view) = target {
                    actions.push(InputAction::Press { view, x: ix, y: iy });
                }
            }
            TouchPhase::Move => {
                let slop = self.config.touch_slop;
                let long_ms = self.config.long_press_ms;
                if let Some(a) = self.active.as_mut() {
                    if a.pointer_id != ev.pointer_id {
                        return actions;
                    }
                    if !a.dragged {
                        let ddx = vx - a.down_x;
                        let ddy = vy - a.down_y;
                        if (ddx * ddx + ddy * ddy).sqrt() > slop {
                            a.dragged = true;
                        }
                    }
                    let (dx, dy) = (vx - a.last_x, vy - a.last_y);
                    a.last_x = vx;
                    a.last_y = vy;
                    if a.dragged {
                        actions.push(InputAction::Drag {
                            view: a.view.clone(),
                            x: ix,
                            y: iy,
                            dx,
                            dy,
                        });
                    } else if !a.long_fired && now.saturating_sub(a.down_at_ms) >= long_ms {
                        if let Some(view) = a.view.clone() {
                            a.long_fired = true;
                            actions.push(InputAction::LongPress { view, x: ix, y: iy });
                        }
                    }
                }
            }
            TouchPhase::Up => {
                let Some(a) = self.active.take() else {
                    return actions;
                };
                if a.pointer_id != ev.pointer_id {
                    self.active = Some(a);
                    return actions;
                }
                let mut long_fired = a.long_fired;
                if !long_fired
                    && !a.dragged
                    && now.saturating_sub(a.down_at_ms) >= self.config.long_press_ms
                {
                    if let Some(view) = a.view.clone() {
                        long_fired = true;
                        actions.push(InputAction::LongPress { view, x: ix, y: iy });
                    }
                }
                if a.dragged {
                    actions.push(InputAction::DragEnd {
                        view: a.view,
                        x: ix,
                        y: iy,
                    });
                    return actions;
                }
                if long_fired {
                    return actions;
                }
                let Some(press_view) = a.view.clone() else {
                    return actions;
                };
                let ddx = vx - a.down_x;
                let ddy = vy - a.down_y;
                if (ddx * ddx + ddy * ddy).sqrt() > self.config.touch_slop {
                    return actions;
                }
                if self.hit_test(vx, vy) != Some(press_view.as_str()) {
                    return actions;
                }

                match self.view_kind(&press_view) {
                    Some(ViewKind::EditText) => {
                        actions.extend(self.set_focus(Some(press_view.clone())));
                    }
                    _ => {
                        if self.focused.is_some() {
                            actions.extend(self.set_focus(None));
                        }
                    }
                }

                let down_ix = a.down_x.floor() as i32;
                let down_iy = a.down_y.floor() as i32;
                let clicked = tree
                    .dispatch_click(down_ix, down_iy)
                    .unwrap_or_else(|| press_view.clone());
                actions.push(InputAction::Click {
                    view: clicked.clone(),
                    x: ix,
                    y: iy,
                });

                let is_double = match &self.last_click {
                    Some((id, t)) => {
                        *id == clicked
                            && now >= *t
                            && now.saturating_sub(*t) <= self.config.double_click_ms
                    }
                    None => false,
                };
                if is_double {
                    self.last_click = None;
                    actions.push(InputAction::DoubleClick {
                        view: clicked,
                        x: ix,
                        y: iy,
                    });
                } else {
                    self.last_click = Some((clicked, now));
                }
            }
            TouchPhase::Cancel => {
                if let Some(a) = self.active.take() {
                    if a.dragged {
                        actions.push(InputAction::DragEnd {
                            view: a.view,
                            x: ix,
                            y: iy,
                        });
                    }
                }
            }
        }
        actions
    }

    /// Advance timers; emits `LongPress` while the pointer is still held.
    pub fn tick(&mut self, timestamp_ms: u64) -> Vec<InputAction> {
        let mut actions = Vec::new();
        let long_ms = self.config.long_press_ms;
        if let Some(a) = self.active.as_mut() {
            if !a.long_fired && !a.dragged && timestamp_ms.saturating_sub(a.down_at_ms) >= long_ms {
                if let Some(view) = a.view.clone() {
                    a.long_fired = true;
                    actions.push(InputAction::LongPress {
                        view,
                        x: a.down_x.floor() as i32,
                        y: a.down_y.floor() as i32,
                    });
                }
            }
        }
        actions
    }

    // -- scroll -------------------------------------------------------------

    /// Register a scrollable view (`content_*` is the full scrollable content
    /// size in view pixels; the view's own rect is the visible window).
    pub fn register_scrollable(&mut self, id: &str, content_width: f32, content_height: f32) {
        self.scrollables
            .insert(id.to_string(), (content_width.max(0.0), content_height.max(0.0)));
    }

    pub fn scroll_offset(&self, id: &str) -> (f32, f32) {
        self.scroll_offsets.get(id).copied().unwrap_or((0.0, 0.0))
    }

    pub fn handle_scroll(&mut self, ev: ScrollEvent) -> Vec<InputAction> {
        let (vx, vy) = self.viewport.window_to_view(ev.x, ev.y);
        let (ix, iy) = (vx.floor() as i32, vy.floor() as i32);
        let Some(target) = self.hit_test(vx, vy).map(str::to_owned) else {
            return Vec::new();
        };
        let scrollable = self
            .views
            .iter()
            .rev()
            .find(|v| v.rect.contains(ix, iy) && self.scrollables.contains_key(&v.id))
            .map(|v| (v.id.clone(), v.rect));
        let Some((id, rect)) = scrollable else {
            return vec![InputAction::Scroll {
                view: Some(target),
                x: ix,
                y: iy,
                dx: 0.0,
                dy: 0.0,
                offset_x: 0.0,
                offset_y: 0.0,
            }];
        };
        let (content_w, content_h) = self.scrollables[&id];
        let max_x = (content_w - rect.w as f32).max(0.0);
        let max_y = (content_h - rect.h as f32).max(0.0);
        let entry = self
            .scroll_offsets
            .entry(id.clone())
            .or_insert((0.0, 0.0));
        let old = *entry;
        entry.0 = (entry.0 + ev.delta_x).clamp(0.0, max_x);
        entry.1 = (entry.1 + ev.delta_y).clamp(0.0, max_y);
        let new = *entry;
        vec![InputAction::Scroll {
            view: Some(id),
            x: ix,
            y: iy,
            dx: new.0 - old.0,
            dy: new.1 - old.1,
            offset_x: new.0,
            offset_y: new.1,
        }]
    }

    // -- focus --------------------------------------------------------------

    pub fn focused(&self) -> Option<&str> {
        self.focused.as_deref()
    }

    fn set_focus(&mut self, to: Option<String>) -> Vec<InputAction> {
        if self.focused == to {
            return Vec::new();
        }
        let mut actions = self.cancel_composition();
        let from = self.focused.clone();
        if let Some(id) = &to {
            if self.view_kind(id) == Some(ViewKind::EditText) {
                self.ensure_edit(id);
            }
        }
        self.focused = to.clone();
        actions.push(InputAction::FocusChanged { from, to });
        actions
    }

    /// Focus a view by id (must be registered; EditText/Button are focusable
    /// by default, others via `set_focusable`).
    pub fn request_focus(&mut self, id: &str) -> Vec<InputAction> {
        let focusable = self
            .views
            .iter()
            .find(|v| v.id == id)
            .map(|v| v.focusable)
            .unwrap_or(false);
        if !focusable {
            return Vec::new();
        }
        self.set_focus(Some(id.to_string()))
    }

    pub fn clear_focus(&mut self) -> Vec<InputAction> {
        self.set_focus(None)
    }

    fn focusable_ids(&self) -> Vec<String> {
        self.views
            .iter()
            .filter(|v| v.focusable)
            .map(|v| v.id.clone())
            .collect()
    }

    fn cycle_focus(&mut self, forward: bool) -> Vec<InputAction> {
        let ids = self.focusable_ids();
        if ids.is_empty() {
            return Vec::new();
        }
        let current = self
            .focused
            .as_ref()
            .and_then(|f| ids.iter().position(|id| id == f));
        let next = match (current, forward) {
            (Some(i), true) => (i + 1) % ids.len(),
            (Some(i), false) => (i + ids.len() - 1) % ids.len(),
            (None, true) => 0,
            (None, false) => ids.len() - 1,
        };
        let to = ids[next].clone();
        self.set_focus(Some(to))
    }

    fn spatial_focus(&mut self, dx: f32, dy: f32) -> Vec<InputAction> {
        let Some(cur) = self.focused.clone() else {
            return self.cycle_focus(true);
        };
        let Some(rect) = self.views.iter().find(|v| v.id == cur).map(|v| v.rect) else {
            return self.cycle_focus(true);
        };
        let cx = rect.x as f32 + rect.w as f32 / 2.0;
        let cy = rect.y as f32 + rect.h as f32 / 2.0;
        let mut best: Option<(f32, String)> = None;
        for v in self.views.iter().filter(|v| v.focusable && v.id != cur) {
            let vx = v.rect.x as f32 + v.rect.w as f32 / 2.0;
            let vy = v.rect.y as f32 + v.rect.h as f32 / 2.0;
            let ddx = vx - cx;
            let ddy = vy - cy;
            let primary = ddx * dx + ddy * dy;
            if primary <= 1.0 {
                continue;
            }
            let secondary = (ddx * dy - ddy * dx).abs();
            let score = primary + secondary * 2.0;
            if best.as_ref().map(|(s, _)| score < *s).unwrap_or(true) {
                best = Some((score, v.id.clone()));
            }
        }
        match best {
            Some((_, id)) => self.set_focus(Some(id)),
            None => Vec::new(),
        }
    }

    // -- keyboard / text ----------------------------------------------------

    /// Current text of a view: the live edit buffer for edited views, else the
    /// text registered with the view.
    pub fn text(&self, id: &str) -> Option<&str> {
        if let Some(e) = self.edits.get(id) {
            return Some(e.text.as_str());
        }
        self.views
            .iter()
            .find(|v| v.id == id)
            .map(|v| v.text.as_str())
    }

    /// Cursor position (in characters) of a view's edit buffer.
    pub fn cursor(&self, id: &str) -> usize {
        self.edits.get(id).map(|e| e.cursor).unwrap_or(0)
    }

    /// Replace the edit buffer of a view (used to prefill an EditText).
    pub fn set_text(&mut self, id: &str, text: &str) {
        if self
            .composition
            .as_ref()
            .map(|c| c.view.as_str())
            == Some(id)
        {
            self.composition = None;
        }
        self.edits
            .insert(id.to_string(), TextEdit::new(text));
    }

    pub fn handle_key(&mut self, tree: &mut ViewTree, key: KeyInput) -> Vec<InputAction> {
        let mut actions = self.finalize_composition();
        actions.extend(self.handle_key_inner(tree, key));
        actions
    }

    fn handle_key_inner(&mut self, tree: &mut ViewTree, key: KeyInput) -> Vec<InputAction> {
        match key {
            KeyInput::Text(s) => self.type_text(&s),
            KeyInput::Backspace => {
                if let Some(id) = self.focused_edit_id() {
                    self.ensure_edit(&id);
                    if let Some(edit) = self.edits.get_mut(&id) {
                        if edit.backspace() {
                            return vec![InputAction::TextChanged {
                                view: id,
                                text: edit.text.clone(),
                            }];
                        }
                    }
                    return vec![InputAction::Back];
                }
                vec![InputAction::Back]
            }
            KeyInput::Delete => {
                if let Some(id) = self.focused_edit_id() {
                    self.ensure_edit(&id);
                    if let Some(edit) = self.edits.get_mut(&id) {
                        if edit.delete() {
                            return vec![InputAction::TextChanged {
                                view: id,
                                text: edit.text.clone(),
                            }];
                        }
                    }
                }
                Vec::new()
            }
            KeyInput::Enter => {
                if let Some(id) = self.focused_edit_id() {
                    self.ensure_edit(&id);
                    let text = self
                        .edits
                        .get(&id)
                        .map(|e| e.text.clone())
                        .unwrap_or_default();
                    return vec![InputAction::Submit { view: id, text }];
                }
                if let Some(id) = self.focused.clone() {
                    let rect = self.views.iter().find(|v| v.id == id).map(|v| v.rect);
                    if let Some(rect) = rect {
                        let (cx, cy) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
                        if tree.dispatch_click(cx, cy).is_some() {
                            return vec![InputAction::Click {
                                view: id,
                                x: cx,
                                y: cy,
                            }];
                        }
                    }
                }
                vec![InputAction::Enter {
                    view: self.focused.clone(),
                }]
            }
            KeyInput::Back => {
                if self.focused.is_some() {
                    self.set_focus(None)
                } else {
                    vec![InputAction::Back]
                }
            }
            KeyInput::Tab => self.cycle_focus(true),
            KeyInput::ShiftTab => self.cycle_focus(false),
            KeyInput::Up => self.spatial_focus(0.0, -1.0),
            KeyInput::Down => self.spatial_focus(0.0, 1.0),
            KeyInput::Left => {
                if let Some(id) = self.focused_edit_id() {
                    self.ensure_edit(&id);
                    if let Some(edit) = self.edits.get_mut(&id) {
                        edit.move_left();
                    }
                    Vec::new()
                } else {
                    self.spatial_focus(-1.0, 0.0)
                }
            }
            KeyInput::Right => {
                if let Some(id) = self.focused_edit_id() {
                    self.ensure_edit(&id);
                    if let Some(edit) = self.edits.get_mut(&id) {
                        edit.move_right();
                    }
                    Vec::new()
                } else {
                    self.spatial_focus(1.0, 0.0)
                }
            }
            KeyInput::Home => {
                if let Some(id) = self.focused_edit_id() {
                    self.ensure_edit(&id);
                    if let Some(edit) = self.edits.get_mut(&id) {
                        edit.cursor = 0;
                    }
                }
                Vec::new()
            }
            KeyInput::End => {
                if let Some(id) = self.focused_edit_id() {
                    self.ensure_edit(&id);
                    if let Some(edit) = self.edits.get_mut(&id) {
                        edit.cursor = edit.char_len();
                    }
                }
                Vec::new()
            }
        }
    }

    // -- IME and Android key events -----------------------------------------

    pub fn ime_visibility(&self) -> ImeVisibility {
        if self.ime_visible {
            ImeVisibility::Visible
        } else {
            ImeVisibility::Hidden
        }
    }

    pub fn ime_visible(&self) -> bool {
        self.ime_visible
    }

    /// Active composition snapshot, if any.
    pub fn composition(&self) -> Option<Composition> {
        let c = self.composition.as_ref()?;
        let full = self.edits.get(&c.view)?.text.as_str();
        let text: String = full
            .chars()
            .skip(c.start)
            .take(c.end.saturating_sub(c.start))
            .collect();
        Some(Composition {
            view: c.view.clone(),
            start: c.start,
            end: c.end,
            text,
        })
    }

    /// Apply an IME command (compose / commit / cancel / show / hide).
    pub fn handle_ime(&mut self, ev: ImeEvent) -> Vec<InputAction> {
        match ev {
            ImeEvent::Show => {
                if self.ime_visible {
                    return Vec::new();
                }
                self.ime_visible = true;
                vec![InputAction::ImeVisibilityChanged { visible: true }]
            }
            ImeEvent::Hide => {
                let was_visible = self.ime_visible;
                let mut actions = self.cancel_composition();
                if was_visible {
                    self.ime_visible = false;
                    actions.push(InputAction::ImeVisibilityChanged { visible: false });
                }
                actions
            }
            ImeEvent::Compose(text) => self.apply_composition(&text),
            ImeEvent::Commit(text) => self.commit_text(&text),
            ImeEvent::Cancel => self.cancel_composition(),
        }
    }

    /// Apply a key down/up event. `Down` emits `KeyDown` first, then the
    /// semantic actions for the mapped key; `Up` emits only `KeyUp`.
    pub fn handle_key_event(&mut self, tree: &mut ViewTree, ev: KeyEvent) -> Vec<InputAction> {
        match ev.action {
            KeyAction::Down => {
                let prev = self.pressed_keys.get(&ev.keycode).copied().unwrap_or(0);
                let repeat = if ev.repeat_count > 0 {
                    ev.repeat_count
                } else {
                    prev
                };
                self.pressed_keys.insert(ev.keycode, prev.saturating_add(1));
                let mut actions = vec![InputAction::KeyDown {
                    keycode: ev.keycode,
                    repeat_count: repeat,
                }];
                let mapped = key_input_for_android_keycode(ev.keycode, ev.meta_state);
                let resolved = match mapped {
                    Some(KeyInput::Text(default)) => Some(KeyInput::Text(
                        ev.text
                            .clone()
                            .filter(|t| !t.is_empty())
                            .unwrap_or(default),
                    )),
                    Some(k) => Some(k),
                    None => ev
                        .text
                        .clone()
                        .filter(|t| !t.is_empty())
                        .map(KeyInput::Text),
                };
                if let Some(key) = resolved {
                    actions.extend(self.handle_key(tree, key));
                }
                actions
            }
            KeyAction::Up => {
                self.pressed_keys.remove(&ev.keycode);
                vec![InputAction::KeyUp {
                    keycode: ev.keycode,
                }]
            }
        }
    }

    /// Process one ordered Android text/key event.
    pub fn handle_input_event(
        &mut self,
        tree: &mut ViewTree,
        ev: AndroidInputEvent,
    ) -> Vec<InputAction> {
        match ev {
            AndroidInputEvent::Key(k) => self.handle_key_event(tree, k),
            AndroidInputEvent::Ime(i) => self.handle_ime(i),
        }
    }

    /// Queue an event for deterministic FIFO delivery via `flush_input`.
    pub fn enqueue_input(&mut self, ev: AndroidInputEvent) {
        self.queued_input.push_back(ev);
    }

    pub fn queued_input_len(&self) -> usize {
        self.queued_input.len()
    }

    /// Drain queued events in strict FIFO order, concatenating their actions in
    /// the same order.
    pub fn flush_input(&mut self, tree: &mut ViewTree) -> Vec<InputAction> {
        let mut actions = Vec::new();
        while let Some(ev) = self.queued_input.pop_front() {
            actions.extend(self.handle_input_event(tree, ev));
        }
        actions
    }

    fn apply_composition(&mut self, text: &str) -> Vec<InputAction> {
        let Some(view) = self.focused_edit_id() else {
            return Vec::new();
        };
        self.ensure_edit(&view);
        let (start, old_end) = match &self.composition {
            Some(c) if c.view == view => (c.start, c.end),
            _ => {
                let cursor = self.edits.get(&view).map(|e| e.cursor).unwrap_or(0);
                (cursor, cursor)
            }
        };
        let end = self
            .edits
            .get_mut(&view)
            .map(|e| e.replace_range(start, old_end, text))
            .unwrap_or(start);
        self.composition = Some(ActiveComposition {
            view: view.clone(),
            start,
            end,
        });
        let full = self
            .edits
            .get(&view)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        vec![
            InputAction::TextChanged {
                view: view.clone(),
                text: full.clone(),
            },
            InputAction::CompositionChanged {
                view,
                text: full,
                composing: text.to_string(),
                start,
                end,
            },
        ]
    }

    fn commit_text(&mut self, text: &str) -> Vec<InputAction> {
        let Some(view) = self.focused_edit_id() else {
            return Vec::new();
        };
        self.ensure_edit(&view);
        let active = self.composition.take().filter(|c| c.view == view);
        if active.is_none() && text.is_empty() {
            return Vec::new();
        }
        let (start, end) = match active {
            Some(c) => (c.start, c.end),
            None => {
                let cursor = self.edits.get(&view).map(|e| e.cursor).unwrap_or(0);
                (cursor, cursor)
            }
        };
        if let Some(edit) = self.edits.get_mut(&view) {
            edit.replace_range(start, end, text);
        }
        let full = self
            .edits
            .get(&view)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        vec![
            InputAction::TextChanged {
                view: view.clone(),
                text: full.clone(),
            },
            InputAction::CompositionCommitted {
                view,
                text: full,
                committed: text.to_string(),
            },
        ]
    }

    fn cancel_composition(&mut self) -> Vec<InputAction> {
        let Some(comp) = self.composition.take() else {
            return Vec::new();
        };
        if let Some(edit) = self.edits.get_mut(&comp.view) {
            edit.replace_range(comp.start, comp.end, "");
        }
        let full = self
            .edits
            .get(&comp.view)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        vec![
            InputAction::TextChanged {
                view: comp.view.clone(),
                text: full.clone(),
            },
            InputAction::CompositionCancelled {
                view: comp.view,
                text: full,
            },
        ]
    }

    /// Finish an active composition before a direct key is applied: the
    /// composed text stays in the buffer and the composition is cleared.
    fn finalize_composition(&mut self) -> Vec<InputAction> {
        let Some(comp) = self.composition.take() else {
            return Vec::new();
        };
        let full = self
            .edits
            .get(&comp.view)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        let composed: String = full
            .chars()
            .skip(comp.start)
            .take(comp.end.saturating_sub(comp.start))
            .collect();
        vec![InputAction::CompositionCommitted {
            view: comp.view,
            text: full,
            committed: composed,
        }]
    }

    fn type_text(&mut self, text: &str) -> Vec<InputAction> {
        if text.is_empty() {
            return Vec::new();
        }
        if let Some(id) = self.focused_edit_id() {
            self.ensure_edit(&id);
            if let Some(edit) = self.edits.get_mut(&id) {
                edit.insert_str(text);
                return vec![InputAction::TextChanged {
                    view: id,
                    text: edit.text.clone(),
                }];
            }
        }
        vec![InputAction::TextInput {
            view: self.focused.clone(),
            text: text.to_string(),
        }]
    }

    // -- accessibility ------------------------------------------------------

    pub fn set_label(&mut self, id: &str, label: impl Into<String>) {
        if let Some(v) = self.views.iter_mut().find(|v| v.id == id) {
            v.label = Some(label.into());
        }
    }

    pub fn clear_label(&mut self, id: &str) {
        if let Some(v) = self.views.iter_mut().find(|v| v.id == id) {
            v.label = None;
        }
    }

    /// Content description if set, else the live text, else the view id.
    pub fn accessibility_label(&self, id: &str) -> Option<String> {
        let v = self.views.iter().find(|v| v.id == id)?;
        if let Some(l) = &v.label {
            if !l.is_empty() {
                return Some(l.clone());
            }
        }
        let text = self
            .edits
            .get(id)
            .map(|e| e.text.as_str())
            .unwrap_or(v.text.as_str());
        if !text.is_empty() {
            return Some(text.to_string());
        }
        Some(v.id.clone())
    }

    pub fn accessibility_node(&self, id: &str) -> Option<AccessibilityNode> {
        let v = self.views.iter().find(|v| v.id == id)?;
        let value = self
            .edits
            .get(id)
            .map(|e| e.text.clone())
            .unwrap_or_else(|| v.text.clone());
        Some(AccessibilityNode {
            id: v.id.clone(),
            role: role_name(v.kind),
            label: self.accessibility_label(id).unwrap_or_default(),
            bounds: v.rect,
            focusable: v.focusable,
            focused: self.focused.as_deref() == Some(id),
            clickable: matches!(v.kind, ViewKind::Button | ViewKind::EditText),
            editable: v.kind == ViewKind::EditText,
            value: if value.is_empty() { None } else { Some(value) },
        })
    }

    pub fn accessibility_nodes(&self) -> Vec<AccessibilityNode> {
        self.views
            .iter()
            .filter_map(|v| self.accessibility_node(&v.id))
            .collect()
    }
}
