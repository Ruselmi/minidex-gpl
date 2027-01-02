// SPDX-License-Identifier: GPL-3.0-or-later
//! Gamepad support: a portable XInput-shaped model plus a Windows XInput backend.
//!
//! The portable core (`GamepadButtons`, `GamepadSample`, `GamepadState`,
//! `GamepadManager`, `GamepadMapper`) is pure Rust with no platform
//! dependencies, so enumeration, button/axis mapping, edge detection, repeat,
//! and disconnect handling are testable on Linux and Windows alike.
//!
//! On Windows, [`XInputBackend`] dynamically loads `XInputGetState` from
//! `xinput1_4.dll` (falling back to `xinput1_3.dll` and `xinput9_1_0.dll`)
//! through `libloading`, so no import library is required and the module
//! compiles unchanged on other platforms (where the backend reports
//! unavailable and emits no events).

use std::ops::{BitAnd, BitOr, BitOrAssign, Not, Sub};

/// XInput supports up to four controllers per user index (`0..4`).
pub const MAX_GAMEPADS: usize = 4;

/// XInput's built-in trigger threshold (`XINPUT_GAMEPAD_TRIGGER_THRESHOLD`).
pub const TRIGGER_THRESHOLD: u8 = 30;
/// XInput's built-in left thumbstick deadzone (`XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE`).
pub const LEFT_THUMB_DEADZONE: f32 = 7849.0;
/// XInput's built-in right thumbstick deadzone (`XINPUT_GAMEPAD_RIGHT_THUMB_DEADZONE`).
pub const RIGHT_THUMB_DEADZONE: f32 = 8689.0;

/// Normalized stick magnitude required for directional navigation.
pub const STICK_NAV_THRESHOLD: f32 = 0.5;
/// Normalized right-stick magnitude required for scrolling.
pub const STICK_SCROLL_THRESHOLD: f32 = 0.5;
/// View pixels scrolled per right-stick update at full deflection.
pub const STICK_SCROLL_SPEED: f32 = 24.0;

/// Initial delay before a held direction auto-repeats.
pub const REPEAT_DELAY_MS: u64 = 400;
/// Interval between repeated direction events while held.
pub const REPEAT_INTERVAL_MS: u64 = 120;

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

/// XInput gamepad button bitmask (`XINPUT_GAMEPAD_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GamepadButtons(u16);

impl GamepadButtons {
    pub const NONE: Self = Self(0);
    pub const DPAD_UP: Self = Self(0x0001);
    pub const DPAD_DOWN: Self = Self(0x0002);
    pub const DPAD_LEFT: Self = Self(0x0004);
    pub const DPAD_RIGHT: Self = Self(0x0008);
    pub const START: Self = Self(0x0010);
    pub const BACK: Self = Self(0x0020);
    pub const LEFT_THUMB: Self = Self(0x0040);
    pub const RIGHT_THUMB: Self = Self(0x0080);
    pub const LEFT_SHOULDER: Self = Self(0x0100);
    pub const RIGHT_SHOULDER: Self = Self(0x0200);
    pub const A: Self = Self(0x1000);
    pub const B: Self = Self(0x2000);
    pub const X: Self = Self(0x4000);
    pub const Y: Self = Self(0x8000);

    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u16 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for GamepadButtons {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for GamepadButtons {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for GamepadButtons {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl Not for GamepadButtons {
    type Output = Self;
    fn not(self) -> Self {
        Self(!self.0)
    }
}

impl Sub for GamepadButtons {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 & !rhs.0)
    }
}

// ---------------------------------------------------------------------------
// Raw and normalized state
// ---------------------------------------------------------------------------

/// Raw XInput gamepad values; mirrors `XINPUT_GAMEPAD` field for field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GamepadSample {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub left_x: i16,
    pub left_y: i16,
    pub right_x: i16,
    pub right_y: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GamepadState {
    pub buttons: GamepadButtons,
    /// Left stick in `-1.0..=1.0` after deadzone scaling (`+y` is up).
    pub left_stick: (f32, f32),
    /// Right stick in `-1.0..=1.0` after deadzone scaling (`+y` is up).
    pub right_stick: (f32, f32),
    /// Left trigger in `0.0..=1.0` (0 at or below the XInput threshold).
    pub left_trigger: f32,
    /// Right trigger in `0.0..=1.0` (0 at or below the XInput threshold).
    pub right_trigger: f32,
}

impl GamepadSample {
    /// Apply XInput's radial deadzones and trigger threshold, returning
    /// normalized controller state.
    pub fn normalized(&self) -> GamepadState {
        let (lx, ly) = radial_deadzone(self.left_x, self.left_y, LEFT_THUMB_DEADZONE);
        let (rx, ry) = radial_deadzone(self.right_x, self.right_y, RIGHT_THUMB_DEADZONE);
        GamepadState {
            buttons: GamepadButtons::from_bits(self.buttons),
            left_stick: (lx, ly),
            right_stick: (rx, ry),
            left_trigger: trigger_norm(self.left_trigger),
            right_trigger: trigger_norm(self.right_trigger),
        }
    }
}

fn radial_deadzone(x: i16, y: i16, deadzone: f32) -> (f32, f32) {
    let fx = x as f32;
    let fy = y as f32;
    let mag = (fx * fx + fy * fy).sqrt();
    if mag <= deadzone {
        return (0.0, 0.0);
    }
    let clamped = mag.min(32767.0);
    let scale = (clamped - deadzone) / (32767.0 - deadzone);
    ((fx / mag) * scale, (fy / mag) * scale)
}

fn trigger_norm(raw: u8) -> f32 {
    if raw <= TRIGGER_THRESHOLD {
        0.0
    } else {
        (raw as f32 - TRIGGER_THRESHOLD as f32) / (255.0 - TRIGGER_THRESHOLD as f32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl GamepadState {
    /// True when no button, stick, or trigger is active.
    pub fn is_neutral(&self) -> bool {
        self.buttons.is_empty()
            && self.left_stick == (0.0, 0.0)
            && self.right_stick == (0.0, 0.0)
            && self.left_trigger == 0.0
            && self.right_trigger == 0.0
    }

    /// Direction of the D-pad or left stick. The D-pad wins when both are
    /// active; the stick's dominant axis wins when it passes the threshold.
    pub fn direction(&self) -> Option<Direction> {
        let b = self.buttons;
        if b.contains(GamepadButtons::DPAD_UP) {
            return Some(Direction::Up);
        }
        if b.contains(GamepadButtons::DPAD_DOWN) {
            return Some(Direction::Down);
        }
        if b.contains(GamepadButtons::DPAD_LEFT) {
            return Some(Direction::Left);
        }
        if b.contains(GamepadButtons::DPAD_RIGHT) {
            return Some(Direction::Right);
        }
        let (x, y) = self.left_stick;
        if x.abs() < STICK_NAV_THRESHOLD && y.abs() < STICK_NAV_THRESHOLD {
            return None;
        }
        if y.abs() >= x.abs() {
            Some(if y > 0.0 { Direction::Up } else { Direction::Down })
        } else {
            Some(if x > 0.0 { Direction::Right } else { Direction::Left })
        }
    }
}

// ---------------------------------------------------------------------------
// Manager: enumeration, polling, edge detection, disconnect handling
// ---------------------------------------------------------------------------

/// One polled controller reading (`XINPUT_STATE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GamepadReading {
    pub packet: u32,
    pub sample: GamepadSample,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GamepadEvent {
    Connected {
        slot: usize,
    },
    Disconnected {
        slot: usize,
    },
    Input {
        slot: usize,
        state: GamepadState,
        pressed: GamepadButtons,
        released: GamepadButtons,
    },
}

#[derive(Debug, Clone, Copy, Default)]
struct SlotState {
    connected: bool,
    last_packet: Option<u32>,
    state: GamepadState,
}

/// Tracks up to [`MAX_GAMEPADS`] controllers across polls, emitting connect,
/// disconnect, and change-only input events.
#[derive(Debug, Clone, Default)]
pub struct GamepadManager {
    slots: [SlotState; MAX_GAMEPADS],
}

impl GamepadManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one poll of all four XInput slots. `None` means the slot reported
    /// `ERROR_DEVICE_NOT_CONNECTED`.
    pub fn poll(
        &mut self,
        readings: &[Option<GamepadReading>; MAX_GAMEPADS],
    ) -> Vec<GamepadEvent> {
        let mut events = Vec::new();
        for (slot, slot_state) in self.slots.iter_mut().enumerate() {
            match &readings[slot] {
                None => {
                    if slot_state.connected {
                        slot_state.connected = false;
                        slot_state.last_packet = None;
                        slot_state.state = GamepadState::default();
                        events.push(GamepadEvent::Disconnected { slot });
                    }
                }
                Some(reading) => {
                    if !slot_state.connected {
                        slot_state.connected = true;
                        slot_state.last_packet = None;
                        slot_state.state = GamepadState::default();
                        events.push(GamepadEvent::Connected { slot });
                    }
                    if slot_state.last_packet == Some(reading.packet) {
                        continue;
                    }
                    slot_state.last_packet = Some(reading.packet);
                    let old = slot_state.state;
                    let new = reading.sample.normalized();
                    let pressed = new.buttons & !old.buttons;
                    let released = old.buttons & !new.buttons;
                    slot_state.state = new;
                    events.push(GamepadEvent::Input {
                        slot,
                        state: new,
                        pressed,
                        released,
                    });
                }
            }
        }
        events
    }

    pub fn is_connected(&self, slot: usize) -> bool {
        self.slots.get(slot).map(|s| s.connected).unwrap_or(false)
    }

    pub fn connected_slots(&self) -> Vec<usize> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.connected)
            .map(|(i, _)| i)
            .collect()
    }

    pub fn state(&self, slot: usize) -> Option<GamepadState> {
        self.slots
            .get(slot)
            .filter(|s| s.connected)
            .map(|s| s.state)
    }
}

// ---------------------------------------------------------------------------
// Semantic action mapping
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum GamepadAction {
    Navigate(Direction),
    Confirm,
    Back,
    PrevFocus,
    NextFocus,
    Scroll {
        dx: f32,
        dy: f32,
    },
}

/// Turns polled controller state into edge-triggered UI actions.
///
/// Held directions repeat after [`REPEAT_DELAY_MS`] and then every
/// [`REPEAT_INTERVAL_MS`] via [`GamepadMapper::tick`], because XInput's packet
/// counter does not change while a control is held steady.
#[derive(Debug, Clone, Default)]
pub struct GamepadMapper {
    held_direction: Option<Direction>,
    next_repeat_ms: u64,
    prev_left_trigger: bool,
    prev_right_trigger: bool,
}

impl GamepadMapper {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn held_direction(&self) -> Option<Direction> {
        self.held_direction
    }

    /// Process a state update with the buttons newly pressed since the last
    /// update.
    pub fn update(
        &mut self,
        state: &GamepadState,
        pressed: GamepadButtons,
        now_ms: u64,
    ) -> Vec<GamepadAction> {
        let mut out = Vec::new();

        if pressed.contains(GamepadButtons::A) {
            out.push(GamepadAction::Confirm);
        }
        if pressed.contains(GamepadButtons::B) {
            out.push(GamepadAction::Back);
        }
        if pressed.contains(GamepadButtons::LEFT_SHOULDER) {
            out.push(GamepadAction::PrevFocus);
        }
        if pressed.contains(GamepadButtons::RIGHT_SHOULDER) {
            out.push(GamepadAction::NextFocus);
        }

        let lt = state.left_trigger > 0.0;
        let rt = state.right_trigger > 0.0;
        if lt && !self.prev_left_trigger {
            out.push(GamepadAction::PrevFocus);
        }
        if rt && !self.prev_right_trigger {
            out.push(GamepadAction::NextFocus);
        }
        self.prev_left_trigger = lt;
        self.prev_right_trigger = rt;

        match state.direction() {
            Some(dir) => {
                if self.held_direction != Some(dir) {
                    self.held_direction = Some(dir);
                    self.next_repeat_ms = now_ms.saturating_add(REPEAT_DELAY_MS);
                    out.push(GamepadAction::Navigate(dir));
                } else if now_ms >= self.next_repeat_ms {
                    self.next_repeat_ms = now_ms.saturating_add(REPEAT_INTERVAL_MS);
                    out.push(GamepadAction::Navigate(dir));
                }
            }
            None => self.held_direction = None,
        }

        let (rx, ry) = state.right_stick;
        if rx.abs() >= STICK_SCROLL_THRESHOLD || ry.abs() >= STICK_SCROLL_THRESHOLD {
            out.push(GamepadAction::Scroll {
                dx: rx * STICK_SCROLL_SPEED,
                dy: -ry * STICK_SCROLL_SPEED,
            });
        }

        out
    }

    /// Repeat the held direction when its timer elapses.
    pub fn tick(&mut self, now_ms: u64) -> Vec<GamepadAction> {
        if let Some(dir) = self.held_direction {
            if now_ms >= self.next_repeat_ms {
                self.next_repeat_ms = now_ms.saturating_add(REPEAT_INTERVAL_MS);
                return vec![GamepadAction::Navigate(dir)];
            }
        }
        Vec::new()
    }
}

// ---------------------------------------------------------------------------
// Windows XInput backend
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod xinput {
    use super::*;

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub(super) struct XInputGamepad {
        pub buttons: u16,
        pub left_trigger: u8,
        pub right_trigger: u8,
        pub left_x: i16,
        pub left_y: i16,
        pub right_x: i16,
        pub right_y: i16,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub(super) struct XInputState {
        pub packet_number: u32,
        pub gamepad: XInputGamepad,
    }

    // XINPUT_GAMEPAD is 12 bytes, XINPUT_STATE is 16 bytes (4 + 12).
    const _: () = assert!(std::mem::size_of::<XInputGamepad>() == 12);
    const _: () = assert!(std::mem::size_of::<XInputState>() == 16);

    type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

    pub(super) struct XInputApi {
        _library: libloading::Library,
        get_state: XInputGetStateFn,
    }

    impl XInputApi {
        pub(super) fn load() -> Option<Self> {
            const CANDIDATES: [&str; 3] =
                ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"];
            for name in CANDIDATES {
                // SAFETY: loading a system DLL and copying one function pointer;
                // the Library is kept alive for the lifetime of the API.
                let library = match unsafe { libloading::Library::new(name) } {
                    Ok(lib) => lib,
                    Err(_) => continue,
                };
                let Ok(symbol) =
                    (unsafe { library.get::<XInputGetStateFn>(b"XInputGetState\0") })
                else {
                    continue;
                };
                let get_state = *symbol;
                return Some(Self {
                    _library: library,
                    get_state,
                });
            }
            None
        }

        pub(super) fn poll(&self) -> [Option<GamepadReading>; MAX_GAMEPADS] {
            let mut readings = [None; MAX_GAMEPADS];
            for (slot, reading) in readings.iter_mut().enumerate() {
                let mut raw = XInputState::default();
                // SAFETY: `raw` is a correctly sized XINPUT_STATE buffer and
                // `slot` is a valid user index in 0..4.
                let rc = unsafe { (self.get_state)(slot as u32, &mut raw) };
                if rc == 0 {
                    *reading = Some(GamepadReading {
                        packet: raw.packet_number,
                        sample: GamepadSample {
                            buttons: raw.gamepad.buttons,
                            left_trigger: raw.gamepad.left_trigger,
                            right_trigger: raw.gamepad.right_trigger,
                            left_x: raw.gamepad.left_x,
                            left_y: raw.gamepad.left_y,
                            right_x: raw.gamepad.right_x,
                            right_y: raw.gamepad.right_y,
                        },
                    });
                }
            }
            readings
        }
    }
}

/// Polls XInput on Windows; on other platforms it reports unavailable and
/// [`XInputBackend::poll`] always returns no events.
pub struct XInputBackend {
    manager: GamepadManager,
    #[cfg(windows)]
    api: Option<xinput::XInputApi>,
}

impl Default for XInputBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl XInputBackend {
    pub fn new() -> Self {
        Self {
            manager: GamepadManager::new(),
            #[cfg(windows)]
            api: xinput::XInputApi::load(),
        }
    }

    /// True when a usable XInput DLL was loaded (always false off Windows).
    pub fn is_available(&self) -> bool {
        #[cfg(windows)]
        {
            self.api.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub fn manager(&self) -> &GamepadManager {
        &self.manager
    }

    /// Poll all four XInput slots and advance connect/disconnect/input state.
    pub fn poll(&mut self) -> Vec<GamepadEvent> {
        #[cfg(windows)]
        {
            let readings = match &self.api {
                Some(api) => api.poll(),
                None => [None; MAX_GAMEPADS],
            };
            self.manager.poll(&readings)
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    /// Feed explicit readings through the same state machine (used by tests
    /// and by callers with an alternate input source).
    pub fn poll_readings(
        &mut self,
        readings: &[Option<GamepadReading>; MAX_GAMEPADS],
    ) -> Vec<GamepadEvent> {
        self.manager.poll(readings)
    }
}
