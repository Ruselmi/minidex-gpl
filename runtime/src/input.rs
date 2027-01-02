// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.2 input and sensors: MotionEvent-like touch dispatch with tap,
//! long-press, drag, fling and pinch recognition; a KeyEvent mapping and
//! event/text queue; simulated accelerometer/gyroscope/magnetometer streams
//! with listener registration; and a timed/pattern vibrator.
//!
//! The module is self-contained (no VM dependency) so that `AndroidSession`
//! and the native bridge can feed it directly. See `notes/m7-input.md`.

use std::collections::VecDeque;
use std::ops::{BitAnd, BitOr};

/// Axis-aligned integer-ish rectangle used for hit testing. Coordinates are
/// treated as pixels in the same space as `MotionEvent` coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    /// Half-open containment: `left <= x < right`, `top <= y < bottom`.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// The four lifecycle actions of a touch sequence. Multi-pointer
/// down/up events (Android `ACTION_POINTER_DOWN`/`ACTION_POINTER_UP`) map
/// onto [`MotionAction::Down`]/[`MotionAction::Up`] with an explicit
/// `action_pointer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MotionAction {
    Down,
    Move,
    Up,
    Cancel,
}

impl MotionAction {
    /// Android `MotionEvent.ACTION_*` value for this action.
    pub const fn android_action(self) -> i32 {
        match self {
            MotionAction::Down => 0,
            MotionAction::Move => 2,
            MotionAction::Up => 1,
            MotionAction::Cancel => 3,
        }
    }

    /// Map an Android `MotionEvent.ACTION_*` value. Pointer actions 5/6/7
    /// map to down/up/move; unknown actions return `None`.
    pub fn from_android_action(code: i32) -> Option<Self> {
        match code {
            0 | 5 => Some(MotionAction::Down),
            1 | 6 => Some(MotionAction::Up),
            2 | 7 => Some(MotionAction::Move),
            3 => Some(MotionAction::Cancel),
            _ => None,
        }
    }
}

/// One contact point in a [`MotionEvent`] snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub id: i32,
    pub x: f32,
    pub y: f32,
}

impl Pointer {
    pub const fn new(id: i32, x: f32, y: f32) -> Self {
        Self { id, x, y }
    }
}

/// MotionEvent-like touch packet: an action, the pointer that changed, the
/// full active pointer set at that instant, and a millisecond timestamp.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionEvent {
    pub action: MotionAction,
    /// Pointer whose change triggered this event; `None` falls back to the
    /// first pointer in `pointers`.
    pub action_pointer: Option<i32>,
    pub pointers: Vec<Pointer>,
    pub timestamp_ms: u64,
}

impl MotionEvent {
    fn single(action: MotionAction, pointer_id: i32, x: f32, y: f32, timestamp_ms: u64) -> Self {
        Self {
            action,
            action_pointer: Some(pointer_id),
            pointers: vec![Pointer::new(pointer_id, x, y)],
            timestamp_ms,
        }
    }

    pub fn down(pointer_id: i32, x: f32, y: f32, timestamp_ms: u64) -> Self {
        Self::single(MotionAction::Down, pointer_id, x, y, timestamp_ms)
    }

    pub fn move_to(pointer_id: i32, x: f32, y: f32, timestamp_ms: u64) -> Self {
        Self::single(MotionAction::Move, pointer_id, x, y, timestamp_ms)
    }

    pub fn up(pointer_id: i32, x: f32, y: f32, timestamp_ms: u64) -> Self {
        Self::single(MotionAction::Up, pointer_id, x, y, timestamp_ms)
    }

    pub fn cancel(pointer_id: i32, x: f32, y: f32, timestamp_ms: u64) -> Self {
        Self::single(MotionAction::Cancel, pointer_id, x, y, timestamp_ms)
    }

    /// Cancel with no pointer snapshot.
    pub fn cancel_all(timestamp_ms: u64) -> Self {
        Self {
            action: MotionAction::Cancel,
            action_pointer: None,
            pointers: Vec::new(),
            timestamp_ms,
        }
    }

    /// Build a multi-pointer event. `pointers` is the full active set and
    /// `action_pointer` identifies the pointer that changed.
    pub fn multi(
        action: MotionAction,
        action_pointer: i32,
        pointers: Vec<Pointer>,
        timestamp_ms: u64,
    ) -> Self {
        Self {
            action,
            action_pointer: Some(action_pointer),
            pointers,
            timestamp_ms,
        }
    }

    pub fn action_pointer_id(&self) -> Option<i32> {
        self.action_pointer
            .or_else(|| self.pointers.first().map(|p| p.id))
    }

    pub fn pointer(&self, id: i32) -> Option<&Pointer> {
        self.pointers.iter().find(|p| p.id == id)
    }

    pub fn pointer_count(&self) -> usize {
        self.pointers.len()
    }

    /// The pointer that triggered this event, or the first pointer.
    pub fn action_pointer_coords(&self) -> Option<Pointer> {
        if let Some(id) = self.action_pointer {
            if let Some(p) = self.pointer(id) {
                return Some(*p);
            }
        }
        self.pointers.first().copied()
    }
}

/// Tunable gesture thresholds. All distances are in the same units as touch
/// coordinates (pixels); velocities are pixels per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchConfig {
    /// Movement beyond this distance from the down point becomes a drag.
    pub touch_slop: f32,
    /// Hold duration with movement within `touch_slop` before a long press.
    pub long_press_duration_ms: u64,
    /// Minimum lift velocity for a fling, in pixels per second.
    pub fling_min_velocity: f32,
    /// Minimum absolute change in pinch scale before emitting another pinch.
    pub pinch_slop: f32,
}

impl Default for TouchConfig {
    fn default() -> Self {
        Self {
            touch_slop: 8.0,
            long_press_duration_ms: 500,
            fling_min_velocity: 50.0,
            pinch_slop: 0.01,
        }
    }
}

/// Recognized gesture kinds emitted by [`TouchDispatcher`].
#[derive(Clone, Debug, PartialEq)]
pub enum GestureKind {
    /// Press and release within `touch_slop` and before the long-press timeout.
    Tap { x: f32, y: f32 },
    /// Held in place for at least `long_press_duration_ms`.
    LongPress {
        x: f32,
        y: f32,
        duration_ms: u64,
    },
    /// Emitted for every move while the pointer is beyond `touch_slop`.
    /// `dx`/`dy` are offsets from the down point.
    Drag {
        start_x: f32,
        start_y: f32,
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    /// Lift after a drag whose velocity reached `fling_min_velocity`.
    Fling {
        x: f32,
        y: f32,
        velocity_x: f32,
        velocity_y: f32,
    },
    /// Two-finger scale gesture; `scale` is relative to the span when the
    /// second finger went down.
    Pinch {
        focus_x: f32,
        focus_y: f32,
        scale: f32,
        span: f32,
        initial_span: f32,
    },
}

impl GestureKind {
    pub fn name(&self) -> &'static str {
        match self {
            GestureKind::Tap { .. } => "tap",
            GestureKind::LongPress { .. } => "long_press",
            GestureKind::Drag { .. } => "drag",
            GestureKind::Fling { .. } => "fling",
            GestureKind::Pinch { .. } => "pinch",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GestureEvent {
    /// Hit-test target captured on the initial down, if any.
    pub target: Option<u32>,
    pub pointer_id: i32,
    pub timestamp_ms: u64,
    pub kind: GestureKind,
}

/// Result of feeding one [`MotionEvent`] to the dispatcher: the raw event
/// tagged with its sequence target plus any gestures recognized on it.
#[derive(Clone, Debug, PartialEq)]
pub struct DispatchResult {
    pub target: Option<u32>,
    pub event: MotionEvent,
    pub gestures: Vec<GestureEvent>,
}

#[derive(Clone, Debug)]
struct ActivePointer {
    id: i32,
    start_x: f32,
    start_y: f32,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    last_time: u64,
}

impl ActivePointer {
    fn new(id: i32, x: f32, y: f32, time: u64) -> Self {
        Self {
            id,
            start_x: x,
            start_y: y,
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            last_time: time,
        }
    }

    fn update(&mut self, x: f32, y: f32, time: u64) {
        let dt = time.saturating_sub(self.last_time);
        if dt > 0 {
            let dt_s = dt as f32 / 1000.0;
            self.vx = (x - self.x) / dt_s;
            self.vy = (y - self.y) / dt_s;
            self.last_time = time;
        }
        self.x = x;
        self.y = y;
    }

    fn start_distance(&self) -> f32 {
        ((self.x - self.start_x).powi(2) + (self.y - self.start_y).powi(2)).sqrt()
    }

    fn speed(&self) -> f32 {
        (self.vx * self.vx + self.vy * self.vy).sqrt()
    }
}

#[derive(Clone, Debug)]
struct Sequence {
    target: Option<u32>,
    pointers: Vec<ActivePointer>,
    start_time: u64,
    long_press_fired: bool,
    dragging: bool,
    moved_beyond_slop: bool,
    multi_touch: bool,
    pinch_active: bool,
    pinch_initial_span: f32,
    pinch_last_scale: f32,
}

impl Sequence {
    fn new(target: Option<u32>, p: &Pointer, time: u64) -> Self {
        Self {
            target,
            pointers: vec![ActivePointer::new(p.id, p.x, p.y, time)],
            start_time: time,
            long_press_fired: false,
            dragging: false,
            moved_beyond_slop: false,
            multi_touch: false,
            pinch_active: false,
            pinch_initial_span: 0.0,
            pinch_last_scale: 1.0,
        }
    }

    fn upsert_pointer(&mut self, p: &Pointer, time: u64) {
        if let Some(ap) = self.pointers.iter_mut().find(|ap| ap.id == p.id) {
            ap.update(p.x, p.y, time);
        } else {
            self.pointers.push(ActivePointer::new(p.id, p.x, p.y, time));
        }
    }

    fn update_existing(&mut self, p: &Pointer, time: u64) {
        if let Some(ap) = self.pointers.iter_mut().find(|ap| ap.id == p.id) {
            ap.update(p.x, p.y, time);
        }
    }

    fn two_pointer_span_focus(&self) -> Option<(f32, f32, f32)> {
        if self.pointers.len() < 2 {
            return None;
        }
        let a = &self.pointers[0];
        let b = &self.pointers[1];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let span = (dx * dx + dy * dy).sqrt();
        Some((span, (a.x + b.x) * 0.5, (a.y + b.y) * 0.5))
    }

    fn reset_pinch(&mut self) {
        self.pinch_active = false;
        self.pinch_initial_span = 0.0;
        self.pinch_last_scale = 1.0;
    }
}

/// Recognizes touch gestures and routes raw [`MotionEvent`]s to a hit-test
/// target. Target lookup uses either a custom callback or the ordered region
/// list (last added region wins, matching topmost z-order).
pub struct TouchDispatcher {
    config: TouchConfig,
    regions: Vec<(u32, Rect)>,
    hit_test_cb: Option<Box<dyn Fn(f32, f32) -> Option<u32>>>,
    seq: Option<Sequence>,
}

impl Default for TouchDispatcher {
    fn default() -> Self {
        Self::new(TouchConfig::default())
    }
}

impl TouchDispatcher {
    pub fn new(config: TouchConfig) -> Self {
        Self {
            config,
            regions: Vec::new(),
            hit_test_cb: None,
            seq: None,
        }
    }

    pub fn config(&self) -> TouchConfig {
        self.config
    }

    pub fn set_config(&mut self, config: TouchConfig) {
        self.config = config;
    }

    /// Add a hit-test region. Later regions are checked first.
    pub fn add_region(&mut self, target: u32, rect: Rect) {
        self.regions.push((target, rect));
    }

    pub fn set_regions(&mut self, regions: Vec<(u32, Rect)>) {
        self.regions = regions;
    }

    pub fn clear_regions(&mut self) {
        self.regions.clear();
    }

    /// Install a hit-test callback. It takes precedence over the rect list.
    pub fn set_hit_test(&mut self, callback: impl Fn(f32, f32) -> Option<u32> + 'static) {
        self.hit_test_cb = Some(Box::new(callback));
    }

    pub fn clear_hit_test(&mut self) {
        self.hit_test_cb = None;
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<u32> {
        if let Some(cb) = &self.hit_test_cb {
            return cb(x, y);
        }
        // Reverse iteration so the topmost (last added) region wins.
        for (target, rect) in self.regions.iter().rev() {
            if rect.contains(x, y) {
                return Some(*target);
            }
        }
        None
    }

    pub fn is_active(&self) -> bool {
        self.seq.is_some()
    }

    pub fn active_target(&self) -> Option<u32> {
        self.seq.as_ref().and_then(|s| s.target)
    }

    pub fn active_pointer_count(&self) -> usize {
        self.seq.as_ref().map(|s| s.pointers.len()).unwrap_or(0)
    }

    /// Forget any in-progress sequence without emitting gestures.
    pub fn cancel_sequence(&mut self) {
        self.seq = None;
    }

    /// Feed one event. Raw routing information and any recognized gestures
    /// are returned; target is the sequence target captured on down.
    pub fn dispatch(&mut self, event: MotionEvent) -> DispatchResult {
        let mut gestures = Vec::new();
        let target;

        match event.action {
            MotionAction::Down => {
                let ap = event.action_pointer_coords();
                match ap {
                    Some(p) => {
                        if let Some(seq) = self.seq.as_mut() {
                            // Additional pointer joining an active sequence.
                            for ptr in &event.pointers {
                                seq.upsert_pointer(ptr, event.timestamp_ms);
                            }
                            if seq.pointers.len() >= 2 {
                                seq.multi_touch = true;
                                seq.reset_pinch();
                                if let Some((span, _, _)) = seq.two_pointer_span_focus() {
                                    seq.pinch_active = true;
                                    seq.pinch_initial_span = span;
                                    seq.pinch_last_scale = 1.0;
                                } else {
                                    seq.pinch_active = true;
                                    seq.pinch_initial_span = 0.0;
                                    seq.pinch_last_scale = 1.0;
                                }
                            }
                            target = seq.target;
                        } else {
                            let hit = self.hit_test(p.x, p.y);
                            let mut seq = Sequence::new(hit, &p, event.timestamp_ms);
                            for ptr in &event.pointers {
                                seq.upsert_pointer(ptr, event.timestamp_ms);
                            }
                            target = seq.target;
                            self.seq = Some(seq);
                        }
                    }
                    None => {
                        target = self.seq.as_ref().and_then(|s| s.target);
                    }
                }
            }
            MotionAction::Move => {
                if let Some(seq) = self.seq.as_mut() {
                    for ptr in &event.pointers {
                        seq.update_existing(ptr, event.timestamp_ms);
                    }
                    let ts = event.timestamp_ms;
                    let cfg = self.config;
                    let action_pid = event
                        .action_pointer_id()
                        .unwrap_or_else(|| seq.pointers.first().map(|p| p.id).unwrap_or(-1));
                    let gesture_target = seq.target;

                    if seq.pointers.len() >= 2 {
                        seq.multi_touch = true;
                        if let Some((span, focus_x, focus_y)) = seq.two_pointer_span_focus() {
                            if !seq.pinch_active {
                                seq.pinch_active = true;
                                seq.pinch_initial_span = span;
                                seq.pinch_last_scale = 1.0;
                            }
                            let scale = if seq.pinch_initial_span > 0.0 {
                                span / seq.pinch_initial_span
                            } else {
                                1.0
                            };
                            if (scale - seq.pinch_last_scale).abs() >= cfg.pinch_slop {
                                seq.pinch_last_scale = scale;
                                gestures.push(GestureEvent {
                                    target: gesture_target,
                                    pointer_id: action_pid,
                                    timestamp_ms: ts,
                                    kind: GestureKind::Pinch {
                                        focus_x,
                                        focus_y,
                                        scale,
                                        span,
                                        initial_span: seq.pinch_initial_span,
                                    },
                                });
                            }
                        }
                    } else if let Some(p) = seq.pointers.first_mut() {
                        let dist = p.start_distance();
                        let elapsed = ts.saturating_sub(seq.start_time);
                        if dist > cfg.touch_slop {
                            seq.moved_beyond_slop = true;
                            seq.dragging = true;
                            let kind = GestureKind::Drag {
                                start_x: p.start_x,
                                start_y: p.start_y,
                                x: p.x,
                                y: p.y,
                                dx: p.x - p.start_x,
                                dy: p.y - p.start_y,
                            };
                            let pid = p.id;
                            gestures.push(GestureEvent {
                                target: gesture_target,
                                pointer_id: pid,
                                timestamp_ms: ts,
                                kind,
                            });
                        } else if !seq.long_press_fired && elapsed >= cfg.long_press_duration_ms {
                            seq.long_press_fired = true;
                            let pid = p.id;
                            let kind = GestureKind::LongPress {
                                x: p.x,
                                y: p.y,
                                duration_ms: elapsed,
                            };
                            gestures.push(GestureEvent {
                                target: gesture_target,
                                pointer_id: pid,
                                timestamp_ms: ts,
                                kind,
                            });
                        }
                    }
                    target = gesture_target;
                } else {
                    target = None;
                }
            }
            MotionAction::Up => {
                let mut finished_target = None;
                if let Some(mut seq) = self.seq.take() {
                    finished_target = seq.target;
                    for ptr in &event.pointers {
                        seq.update_existing(ptr, event.timestamp_ms);
                    }
                    let pid = event
                        .action_pointer_id()
                        .or_else(|| seq.pointers.first().map(|p| p.id))
                        .unwrap_or(-1);
                    let before = seq.pointers.len();
                    if before <= 1 {
                        gestures.extend(self.finish_sequence(&seq, pid, event.timestamp_ms));
                    } else {
                        seq.pointers.retain(|p| p.id != pid);
                        if seq.pointers.is_empty() {
                            seq.multi_touch = true;
                            gestures.extend(self.finish_sequence(&seq, pid, event.timestamp_ms));
                        } else {
                            seq.multi_touch = true;
                            seq.reset_pinch();
                            // Re-anchor remaining pointers so subsequent moves
                            // do not jump; they continue as a drag/pinch
                            // sequence.
                            for p in seq.pointers.iter_mut() {
                                p.start_x = p.x;
                                p.start_y = p.y;
                                p.vx = 0.0;
                                p.vy = 0.0;
                            }
                            self.seq = Some(seq);
                        }
                    }
                }
                target = finished_target;
            }
            MotionAction::Cancel => {
                target = self.seq.take().and_then(|s| s.target);
            }
        }

        DispatchResult {
            target,
            event,
            gestures,
        }
    }

    fn finish_sequence(&self, seq: &Sequence, pid: i32, timestamp_ms: u64) -> Vec<GestureEvent> {
        let mut out = Vec::new();
        let Some(p) = seq.pointers.first() else {
            return out;
        };
        let cfg = self.config;
        let elapsed = timestamp_ms.saturating_sub(seq.start_time);
        let moved = seq.moved_beyond_slop || p.start_distance() > cfg.touch_slop;

        if seq.multi_touch {
            return out;
        }

        if !moved {
            if seq.long_press_fired {
                return out;
            }
            if elapsed >= cfg.long_press_duration_ms {
                out.push(GestureEvent {
                    target: seq.target,
                    pointer_id: p.id,
                    timestamp_ms,
                    kind: GestureKind::LongPress {
                        x: p.x,
                        y: p.y,
                        duration_ms: elapsed,
                    },
                });
            } else {
                out.push(GestureEvent {
                    target: seq.target,
                    pointer_id: p.id,
                    timestamp_ms,
                    kind: GestureKind::Tap { x: p.x, y: p.y },
                });
            }
        } else if seq.dragging {
            if p.speed() >= cfg.fling_min_velocity {
                out.push(GestureEvent {
                    target: seq.target,
                    pointer_id: if pid >= 0 { pid } else { p.id },
                    timestamp_ms,
                    kind: GestureKind::Fling {
                        x: p.x,
                        y: p.y,
                        velocity_x: p.vx,
                        velocity_y: p.vy,
                    },
                });
            }
        }
        out
    }

    /// Advance the gesture clock without a new motion event. Emits a
    /// long-press if a stationary pointer has now been held long enough.
    /// `AndroidSession` can call this periodically so long-press works even
    /// when no move events arrive.
    pub fn advance(&mut self, timestamp_ms: u64) -> Vec<GestureEvent> {
        let mut out = Vec::new();
        if let Some(seq) = self.seq.as_mut() {
            if seq.pointers.len() == 1
                && !seq.long_press_fired
                && !seq.moved_beyond_slop
                && !seq.multi_touch
            {
                let elapsed = timestamp_ms.saturating_sub(seq.start_time);
                if elapsed >= self.config.long_press_duration_ms {
                    let p = &seq.pointers[0];
                    seq.long_press_fired = true;
                    out.push(GestureEvent {
                        target: seq.target,
                        pointer_id: p.id,
                        timestamp_ms,
                        kind: GestureKind::LongPress {
                            x: p.x,
                            y: p.y,
                            duration_ms: elapsed,
                        },
                    });
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Keyboard
// ---------------------------------------------------------------------------

/// Android-compatible key codes covered by the M7.2 input stub.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum KeyCode {
    Back = 4,
    Zero = 7,
    One = 8,
    Two = 9,
    Three = 10,
    Four = 11,
    Five = 12,
    Six = 13,
    Seven = 14,
    Eight = 15,
    Nine = 16,
    DpadUp = 19,
    DpadDown = 20,
    DpadLeft = 21,
    DpadRight = 22,
    A = 29,
    B = 30,
    C = 31,
    D = 32,
    E = 33,
    F = 34,
    G = 35,
    H = 36,
    I = 37,
    J = 38,
    K = 39,
    L = 40,
    M = 41,
    N = 42,
    O = 43,
    P = 44,
    Q = 45,
    R = 46,
    S = 47,
    T = 48,
    U = 49,
    V = 50,
    W = 51,
    X = 52,
    Y = 53,
    Z = 54,
    AltLeft = 57,
    AltRight = 58,
    ShiftLeft = 59,
    ShiftRight = 60,
    Tab = 61,
    Space = 62,
    Enter = 66,
    Del = 67,
    Escape = 111,
    ForwardDel = 112,
    CtrlLeft = 113,
    CtrlRight = 114,
}

impl KeyCode {
    pub const fn android_code(self) -> i32 {
        self as i32
    }

    pub fn from_android(code: i32) -> Option<Self> {
        use KeyCode::*;
        Some(match code {
            4 => Back,
            7 => Zero,
            8 => One,
            9 => Two,
            10 => Three,
            11 => Four,
            12 => Five,
            13 => Six,
            14 => Seven,
            15 => Eight,
            16 => Nine,
            19 => DpadUp,
            20 => DpadDown,
            21 => DpadLeft,
            22 => DpadRight,
            29 => A,
            30 => B,
            31 => C,
            32 => D,
            33 => E,
            34 => F,
            35 => G,
            36 => H,
            37 => I,
            38 => J,
            39 => K,
            40 => L,
            41 => M,
            42 => N,
            43 => O,
            44 => P,
            45 => Q,
            46 => R,
            47 => S,
            48 => T,
            49 => U,
            50 => V,
            51 => W,
            52 => X,
            53 => Y,
            54 => Z,
            57 => AltLeft,
            58 => AltRight,
            59 => ShiftLeft,
            60 => ShiftRight,
            61 => Tab,
            62 => Space,
            66 => Enter,
            67 => Del,
            111 => Escape,
            112 => ForwardDel,
            113 => CtrlLeft,
            114 => CtrlRight,
            _ => return None,
        })
    }

    pub fn is_modifier(self) -> bool {
        matches!(
            self,
            KeyCode::ShiftLeft
                | KeyCode::ShiftRight
                | KeyCode::CtrlLeft
                | KeyCode::CtrlRight
                | KeyCode::AltLeft
                | KeyCode::AltRight
        )
    }

    pub fn is_shift(self) -> bool {
        matches!(self, KeyCode::ShiftLeft | KeyCode::ShiftRight)
    }

    pub fn is_ctrl(self) -> bool {
        matches!(self, KeyCode::CtrlLeft | KeyCode::CtrlRight)
    }

    pub fn is_alt(self) -> bool {
        matches!(self, KeyCode::AltLeft | KeyCode::AltRight)
    }
}

/// Android `KeyEvent.META_*` bit set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct MetaState(pub u32);

impl MetaState {
    pub const NONE: MetaState = MetaState(0);
    pub const SHIFT_ON: MetaState = MetaState(0x0000_0001);
    pub const ALT_ON: MetaState = MetaState(0x0000_0002);
    pub const ALT_LEFT_ON: MetaState = MetaState(0x0000_0010);
    pub const ALT_RIGHT_ON: MetaState = MetaState(0x0000_0020);
    pub const SHIFT_LEFT_ON: MetaState = MetaState(0x0000_0040);
    pub const SHIFT_RIGHT_ON: MetaState = MetaState(0x0000_0080);
    pub const CTRL_ON: MetaState = MetaState(0x0000_1000);
    pub const CTRL_LEFT_ON: MetaState = MetaState(0x0000_2000);
    pub const CTRL_RIGHT_ON: MetaState = MetaState(0x0000_4000);

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn from_bits(bits: u32) -> Self {
        MetaState(bits)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: MetaState) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn insert(&mut self, bits: MetaState) {
        self.0 |= bits.0;
    }

    pub fn remove(&mut self, bits: MetaState) {
        self.0 &= !bits.0;
    }

    pub const fn with(self, bits: MetaState) -> Self {
        MetaState(self.0 | bits.0)
    }

    pub const fn is_shift(self) -> bool {
        self.0 & (Self::SHIFT_ON.0 | Self::SHIFT_LEFT_ON.0 | Self::SHIFT_RIGHT_ON.0) != 0
    }

    pub const fn is_ctrl(self) -> bool {
        self.0 & (Self::CTRL_ON.0 | Self::CTRL_LEFT_ON.0 | Self::CTRL_RIGHT_ON.0) != 0
    }

    pub const fn is_alt(self) -> bool {
        self.0 & (Self::ALT_ON.0 | Self::ALT_LEFT_ON.0 | Self::ALT_RIGHT_ON.0) != 0
    }
}

impl BitOr for MetaState {
    type Output = MetaState;
    fn bitor(self, rhs: MetaState) -> MetaState {
        MetaState(self.0 | rhs.0)
    }
}

impl BitAnd for MetaState {
    type Output = MetaState;
    fn bitand(self, rhs: MetaState) -> MetaState {
        MetaState(self.0 & rhs.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyAction {
    Down,
    Up,
}

/// A key event with Android-style code, meta state, repeat count and
/// millisecond timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub action: KeyAction,
    pub key_code: KeyCode,
    pub meta_state: MetaState,
    pub timestamp_ms: u64,
    pub repeat: u32,
}

impl KeyEvent {
    pub fn down(key_code: KeyCode, meta_state: MetaState, timestamp_ms: u64) -> Self {
        Self {
            action: KeyAction::Down,
            key_code,
            meta_state,
            timestamp_ms,
            repeat: 0,
        }
    }

    pub fn up(key_code: KeyCode, meta_state: MetaState, timestamp_ms: u64) -> Self {
        Self {
            action: KeyAction::Up,
            key_code,
            meta_state,
            timestamp_ms,
            repeat: 0,
        }
    }

    pub fn with_repeat(mut self, repeat: u32) -> Self {
        self.repeat = repeat;
        self
    }

    /// Text character this event would produce (ignoring editor state).
    pub fn unicode_char(&self) -> Option<char> {
        key_to_char(self.key_code, self.meta_state)
    }
}

/// Map a key code plus meta state to the character it commits. Letters are
/// lower-case without SHIFT and upper-case with SHIFT; shifted digits produce
/// US keyboard symbols; ENTER commits `'\n'`, TAB `'\t'`, SPACE `' '`.
/// CTRL/ALT suppress character output; DEL and DPAD arrows return `None`.
pub fn key_to_char(code: KeyCode, meta: MetaState) -> Option<char> {
    if meta.is_ctrl() || meta.is_alt() {
        return None;
    }
    use KeyCode::*;
    let shift = meta.is_shift();
    let ch = match code {
        A => if shift { 'A' } else { 'a' },
        B => if shift { 'B' } else { 'b' },
        C => if shift { 'C' } else { 'c' },
        D => if shift { 'D' } else { 'd' },
        E => if shift { 'E' } else { 'e' },
        F => if shift { 'F' } else { 'f' },
        G => if shift { 'G' } else { 'g' },
        H => if shift { 'H' } else { 'h' },
        I => if shift { 'I' } else { 'i' },
        J => if shift { 'J' } else { 'j' },
        K => if shift { 'K' } else { 'k' },
        L => if shift { 'L' } else { 'l' },
        M => if shift { 'M' } else { 'm' },
        N => if shift { 'N' } else { 'n' },
        O => if shift { 'O' } else { 'o' },
        P => if shift { 'P' } else { 'p' },
        Q => if shift { 'Q' } else { 'q' },
        R => if shift { 'R' } else { 'r' },
        S => if shift { 'S' } else { 's' },
        T => if shift { 'T' } else { 't' },
        U => if shift { 'U' } else { 'u' },
        V => if shift { 'V' } else { 'v' },
        W => if shift { 'W' } else { 'w' },
        X => if shift { 'X' } else { 'x' },
        Y => if shift { 'Y' } else { 'y' },
        Z => if shift { 'Z' } else { 'z' },
        Zero => if shift { ')' } else { '0' },
        One => if shift { '!' } else { '1' },
        Two => if shift { '@' } else { '2' },
        Three => if shift { '#' } else { '3' },
        Four => if shift { '$' } else { '4' },
        Five => if shift { '%' } else { '5' },
        Six => if shift { '^' } else { '6' },
        Seven => if shift { '&' } else { '7' },
        Eight => if shift { '*' } else { '8' },
        Nine => if shift { '(' } else { '9' },
        Space => ' ',
        Enter => '\n',
        Tab => '\t',
        _ => return None,
    };
    Some(ch)
}

/// Unified queued input event.
#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    Key(KeyEvent),
    Text(String),
    Motion(MotionEvent),
}

/// FIFO queue of key, text-commit and motion events.
#[derive(Clone, Debug, Default)]
pub struct InputQueue {
    events: VecDeque<InputEvent>,
}

impl InputQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&mut self, event: InputEvent) {
        self.events.push_back(event);
    }

    pub fn enqueue_key(&mut self, event: KeyEvent) {
        self.events.push_back(InputEvent::Key(event));
    }

    pub fn enqueue_motion(&mut self, event: MotionEvent) {
        self.events.push_back(InputEvent::Motion(event));
    }

    /// Commit text into the event stream.
    pub fn commit_text(&mut self, text: impl Into<String>) {
        self.events.push_back(InputEvent::Text(text.into()));
    }

    pub fn push_text(&mut self, text: impl Into<String>) {
        self.commit_text(text);
    }

    pub fn pop(&mut self) -> Option<InputEvent> {
        self.events.pop_front()
    }

    pub fn peek(&self) -> Option<&InputEvent> {
        self.events.front()
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }

    pub fn drain(&mut self) -> Vec<InputEvent> {
        self.events.drain(..).collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &InputEvent> {
        self.events.iter()
    }
}

/// Outcome of feeding one key event to [`Keyboard`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyOutcome {
    pub event: KeyEvent,
    /// Text committed by this key (single character or newline), if any.
    pub text: Option<String>,
    pub handled: bool,
}

/// Keyboard state: tracks sticky SHIFT/CTRL/ALT meta state, queues key and
/// committed text events, and maintains a small editable text buffer with a
/// cursor so DEL and DPAD arrows have observable effect.
#[derive(Clone, Debug, Default)]
pub struct Keyboard {
    meta_state: MetaState,
    queue: InputQueue,
    text: String,
    cursor: usize,
}

impl Keyboard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_meta_state(meta_state: MetaState) -> Self {
        Self {
            meta_state,
            ..Self::default()
        }
    }

    pub fn meta_state(&self) -> MetaState {
        self.meta_state
    }

    pub fn set_meta_state(&mut self, meta: MetaState) {
        self.meta_state = meta;
    }

    pub fn queue(&self) -> &InputQueue {
        &self.queue
    }

    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    pub fn pop_event(&mut self) -> Option<InputEvent> {
        self.queue.pop()
    }

    /// Editable text buffer accumulated from handled keys and commits.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Cursor position in characters (not bytes).
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set_cursor(&mut self, index: usize) {
        let char_count = self.text.chars().count();
        self.cursor = index.min(char_count);
    }

    pub fn clear_text(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// Take the accumulated text buffer, clearing it and the cursor.
    pub fn take_text(&mut self) -> String {
        let out = std::mem::take(&mut self.text);
        self.cursor = 0;
        out
    }

    /// Apply a key event: update modifier state, queue the key, and commit
    /// text for printable keys/ENTER. DEL removes the character before the
    /// cursor; DPAD left/right move the cursor.
    pub fn handle_key(&mut self, event: KeyEvent) -> KeyOutcome {
        let down = event.action == KeyAction::Down;
        self.update_modifier(event.key_code, down);
        self.queue.enqueue_key(event.clone());
        let effective = self.meta_state | event.meta_state;
        let mut text = None;
        let mut handled = false;

        if down {
            match event.key_code {
                KeyCode::Enter => {
                    if !effective.is_ctrl() && !effective.is_alt() {
                        let s = "\n".to_string();
                        self.insert_str(&s);
                        self.queue.push_text(&s);
                        text = Some(s);
                    }
                    handled = true;
                }
                KeyCode::Del | KeyCode::ForwardDel => {
                    self.backspace();
                    handled = true;
                }
                KeyCode::DpadLeft => {
                    if self.cursor > 0 {
                        self.cursor -= 1;
                    }
                    handled = true;
                }
                KeyCode::DpadRight => {
                    let n = self.text.chars().count();
                    if self.cursor < n {
                        self.cursor += 1;
                    }
                    handled = true;
                }
                KeyCode::DpadUp | KeyCode::DpadDown => {
                    handled = true;
                }
                KeyCode::ShiftLeft
                | KeyCode::ShiftRight
                | KeyCode::CtrlLeft
                | KeyCode::CtrlRight
                | KeyCode::AltLeft
                | KeyCode::AltRight => {
                    handled = true;
                }
                _ => {
                    if let Some(ch) = key_to_char(event.key_code, effective) {
                        let s = ch.to_string();
                        self.insert_str(&s);
                        self.queue.push_text(&s);
                        text = Some(s);
                        handled = true;
                    } else if matches!(event.key_code, KeyCode::Back | KeyCode::Escape) {
                        handled = true;
                    }
                }
            }
        } else {
            handled = event.key_code.is_modifier()
                || key_to_char(event.key_code, effective).is_some()
                || matches!(
                    event.key_code,
                    KeyCode::Del
                        | KeyCode::ForwardDel
                        | KeyCode::DpadLeft
                        | KeyCode::DpadRight
                        | KeyCode::DpadUp
                        | KeyCode::DpadDown
                        | KeyCode::Enter
                        | KeyCode::Back
                        | KeyCode::Escape
                );
        }

        KeyOutcome {
            event,
            text,
            handled,
        }
    }

    /// Commit a string into the text buffer at the cursor and queue a
    /// [`InputEvent::Text`] event (matches `InputConnection.commitText`).
    pub fn commit_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.insert_str(text);
        self.queue.push_text(text);
    }

    fn update_modifier(&mut self, code: KeyCode, down: bool) {
        let bits = match code {
            KeyCode::ShiftLeft => MetaState::SHIFT_ON | MetaState::SHIFT_LEFT_ON,
            KeyCode::ShiftRight => MetaState::SHIFT_ON | MetaState::SHIFT_RIGHT_ON,
            KeyCode::CtrlLeft => MetaState::CTRL_ON | MetaState::CTRL_LEFT_ON,
            KeyCode::CtrlRight => MetaState::CTRL_ON | MetaState::CTRL_RIGHT_ON,
            KeyCode::AltLeft => MetaState::ALT_ON | MetaState::ALT_LEFT_ON,
            KeyCode::AltRight => MetaState::ALT_ON | MetaState::ALT_RIGHT_ON,
            _ => return,
        };
        if down {
            self.meta_state.insert(bits);
        } else {
            self.meta_state.remove(bits);
        }
    }

    fn insert_str(&mut self, s: &str) {
        let mut chars: Vec<char> = self.text.chars().collect();
        let pos = self.cursor.min(chars.len());
        for (i, ch) in s.chars().enumerate() {
            chars.insert(pos + i, ch);
        }
        self.cursor = pos + s.chars().count();
        self.text = chars.into_iter().collect();
    }

    fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let mut chars: Vec<char> = self.text.chars().collect();
        let pos = self.cursor.min(chars.len());
        if pos > 0 {
            chars.remove(pos - 1);
            self.cursor = pos - 1;
            self.text = chars.into_iter().collect();
        }
    }
}

// ---------------------------------------------------------------------------
// Sensors
// ---------------------------------------------------------------------------

/// Simulated sensor channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensorType {
    Accelerometer,
    Gyroscope,
    Magnetometer,
}

impl SensorType {
    pub const ALL: [SensorType; 3] = [
        SensorType::Accelerometer,
        SensorType::Gyroscope,
        SensorType::Magnetometer,
    ];

    pub fn index(self) -> usize {
        match self {
            SensorType::Accelerometer => 0,
            SensorType::Gyroscope => 1,
            SensorType::Magnetometer => 2,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SensorType::Accelerometer => "accelerometer",
            SensorType::Gyroscope => "gyroscope",
            SensorType::Magnetometer => "magnetometer",
        }
    }

    /// Default sampling interval used when a listener registers with 0 ms.
    pub fn default_interval_ms(self) -> u64 {
        match self {
            SensorType::Accelerometer => 20,
            SensorType::Gyroscope => 20,
            SensorType::Magnetometer => 40,
        }
    }

    /// Default simulated reading. The accelerometer reports static gravity
    /// on +z (device flat on a table); the gyroscope is at rest; the
    /// magnetometer reports a static Earth field.
    pub fn default_value(self) -> [f32; 3] {
        match self {
            SensorType::Accelerometer => [0.0, 0.0, 9.81],
            SensorType::Gyroscope => [0.0, 0.0, 0.0],
            SensorType::Magnetometer => [0.0, 30.0, -40.0],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SensorSample {
    pub sensor: SensorType,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub timestamp_ms: u64,
}

impl SensorSample {
    pub fn values(&self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    pub fn magnitude(&self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ListenerId(pub u32);

struct SensorListener {
    id: ListenerId,
    sensor: SensorType,
    interval_ms: u64,
    next_sample_ms: u64,
    callback: Box<dyn FnMut(&SensorSample)>,
}

/// Minimal simulated sensor manager: static per-sensor readings advanced by
/// a millisecond clock, a listener registry with per-listener sampling
/// intervals, callbacks, and a bounded sample queue for polling consumers.
pub struct SensorManager {
    values: [[f32; 3]; 3],
    listeners: Vec<SensorListener>,
    next_id: u32,
    now_ms: u64,
    samples: VecDeque<SensorSample>,
}

impl Default for SensorManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SensorManager {
    pub fn new() -> Self {
        Self {
            values: [
                SensorType::Accelerometer.default_value(),
                SensorType::Gyroscope.default_value(),
                SensorType::Magnetometer.default_value(),
            ],
            listeners: Vec::new(),
            next_id: 1,
            now_ms: 0,
            samples: VecDeque::new(),
        }
    }

    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    /// Register a listener for `sensor`, called every `interval_ms` while the
    /// clock advances. A zero interval selects the sensor default.
    pub fn register_listener<F>(
        &mut self,
        sensor: SensorType,
        interval_ms: u64,
        callback: F,
    ) -> ListenerId
    where
        F: FnMut(&SensorSample) + 'static,
    {
        let interval = if interval_ms == 0 {
            sensor.default_interval_ms()
        } else {
            interval_ms
        };
        let id = ListenerId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.listeners.push(SensorListener {
            id,
            sensor,
            interval_ms: interval,
            next_sample_ms: self.now_ms.saturating_add(interval),
            callback: Box::new(callback),
        });
        id
    }

    pub fn unregister_listener(&mut self, id: ListenerId) -> bool {
        let before = self.listeners.len();
        self.listeners.retain(|l| l.id != id);
        self.listeners.len() != before
    }

    pub fn listener_count(&self) -> usize {
        self.listeners.len()
    }

    pub fn listener_interval(&self, id: ListenerId) -> Option<u64> {
        self.listeners
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.interval_ms)
    }

    /// Change a registered listener's sampling interval. The next sample is
    /// scheduled one new interval from the current clock.
    pub fn set_listener_interval(&mut self, id: ListenerId, interval_ms: u64) -> bool {
        if let Some(l) = self.listeners.iter_mut().find(|l| l.id == id) {
            let interval = if interval_ms == 0 {
                l.sensor.default_interval_ms()
            } else {
                interval_ms
            };
            l.interval_ms = interval;
            l.next_sample_ms = self.now_ms.saturating_add(interval);
            true
        } else {
            false
        }
    }

    pub fn set_sensor_value(&mut self, sensor: SensorType, values: [f32; 3]) {
        self.values[sensor.index()] = values;
    }

    pub fn set_sample(&mut self, sensor: SensorType, x: f32, y: f32, z: f32) {
        self.values[sensor.index()] = [x, y, z];
    }

    pub fn sensor_value(&self, sensor: SensorType) -> [f32; 3] {
        self.values[sensor.index()]
    }

    /// Advance the sensor clock by `delta_ms` and deliver all due samples in
    /// timestamp order per listener. Returns the samples produced.
    pub fn advance(&mut self, delta_ms: u64) -> Vec<SensorSample> {
        self.now_ms = self.now_ms.saturating_add(delta_ms);
        self.collect_due()
    }

    /// Advance to an absolute timestamp; no-op for timestamps in the past.
    pub fn advance_to(&mut self, timestamp_ms: u64) -> Vec<SensorSample> {
        if timestamp_ms > self.now_ms {
            self.now_ms = timestamp_ms;
            self.collect_due()
        } else {
            Vec::new()
        }
    }

    fn collect_due(&mut self) -> Vec<SensorSample> {
        let now = self.now_ms;
        let values = self.values;
        let mut out = Vec::new();
        for listener in self.listeners.iter_mut() {
            let v = values[listener.sensor.index()];
            let mut budget = 1000usize;
            while listener.next_sample_ms <= now && budget > 0 {
                let sample = SensorSample {
                    sensor: listener.sensor,
                    x: v[0],
                    y: v[1],
                    z: v[2],
                    timestamp_ms: listener.next_sample_ms,
                };
                listener.next_sample_ms = listener.next_sample_ms.saturating_add(listener.interval_ms);
                out.push(sample);
                if self.samples.len() >= 4096 {
                    self.samples.pop_front();
                }
                self.samples.push_back(sample);
                (listener.callback)(&sample);
                budget -= 1;
            }
        }
        out
    }

    pub fn poll_sample(&mut self) -> Option<SensorSample> {
        self.samples.pop_front()
    }

    pub fn pending_samples(&self) -> usize {
        self.samples.len()
    }

    pub fn drain_samples(&mut self) -> Vec<SensorSample> {
        self.samples.drain(..).collect()
    }
}

// ---------------------------------------------------------------------------
// Vibrator
// ---------------------------------------------------------------------------

/// Vibrator state machine supporting one-shot durations, Android-style
/// on/off patterns (first entry is the initial off delay), and repeat.
pub struct Vibrator {
    has_vibrator: bool,
    active: bool,
    on: bool,
    timed: bool,
    pattern: Vec<u64>,
    pattern_index: usize,
    remaining_ms: u64,
    repeat: i32,
}

impl Default for Vibrator {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Vibrator {
    pub fn new(has_vibrator: bool) -> Self {
        Self {
            has_vibrator,
            active: false,
            on: false,
            timed: false,
            pattern: Vec::new(),
            pattern_index: 0,
            remaining_ms: 0,
            repeat: -1,
        }
    }

    pub fn has_vibrator(&self) -> bool {
        self.has_vibrator
    }

    pub fn set_has_vibrator(&mut self, has: bool) {
        self.has_vibrator = has;
        if !has {
            self.cancel();
        }
    }

    /// True while the motor is currently on.
    pub fn is_vibrating(&self) -> bool {
        self.on
    }

    /// True while a duration or pattern is still running (including off gaps).
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn remaining_ms(&self) -> u64 {
        if self.active {
            self.remaining_ms
        } else {
            0
        }
    }

    pub fn pattern_index(&self) -> Option<usize> {
        if self.active && !self.timed {
            Some(self.pattern_index)
        } else {
            None
        }
    }

    /// Start a one-shot vibration for `duration_ms`.
    pub fn vibrate(&mut self, duration_ms: u64) -> bool {
        if !self.has_vibrator || duration_ms == 0 {
            self.cancel();
            return false;
        }
        self.active = true;
        self.on = true;
        self.timed = true;
        self.pattern.clear();
        self.pattern_index = 0;
        self.remaining_ms = duration_ms;
        self.repeat = -1;
        true
    }

    /// Start an alternating off/on pattern. Index 0 is the initial off delay,
    /// index 1 the first on segment, and so on. `repeat` is `-1` for a single
    /// pass or a pattern index to restart from when the end is reached.
    pub fn vibrate_pattern(&mut self, pattern: &[u64], repeat: i32) -> bool {
        if !self.has_vibrator || pattern.is_empty() || pattern.iter().all(|&v| v == 0) {
            self.cancel();
            return false;
        }
        self.active = true;
        self.timed = false;
        self.pattern = pattern.to_vec();
        self.pattern_index = 0;
        self.repeat = repeat;
        self.remaining_ms = 0;
        self.on = false;
        self.enter_pattern_segment();
        self.active
    }

    pub fn cancel(&mut self) {
        self.active = false;
        self.on = false;
        self.timed = false;
        self.pattern.clear();
        self.pattern_index = 0;
        self.remaining_ms = 0;
        self.repeat = -1;
    }

    /// Advance the vibrator clock, transitioning through pattern segments or
    /// ending a one-shot duration.
    pub fn advance(&mut self, mut delta_ms: u64) {
        if !self.active {
            return;
        }
        let mut guard = 0u32;
        while self.active {
            guard += 1;
            if guard > 10_000 {
                self.cancel();
                break;
            }
            if delta_ms < self.remaining_ms {
                self.remaining_ms -= delta_ms;
                break;
            }
            delta_ms -= self.remaining_ms;
            self.remaining_ms = 0;
            self.next_segment();
            if delta_ms == 0 {
                break;
            }
        }
    }

    fn next_segment(&mut self) {
        if self.timed {
            self.cancel();
            return;
        }
        self.pattern_index += 1;
        self.enter_pattern_segment();
    }

    fn enter_pattern_segment(&mut self) {
        let len = self.pattern.len();
        if len == 0 {
            self.cancel();
            return;
        }
        let mut steps = 0usize;
        loop {
            if self.pattern_index >= len {
                if self.repeat < 0 {
                    self.cancel();
                    return;
                }
                self.pattern_index = (self.repeat as usize).min(len - 1);
            }
            self.on = self.pattern_index % 2 == 1;
            self.remaining_ms = self.pattern[self.pattern_index];
            if self.remaining_ms > 0 {
                return;
            }
            self.pattern_index += 1;
            steps += 1;
            if steps > len * 2 + 2 {
                self.cancel();
                return;
            }
        }
    }
}
