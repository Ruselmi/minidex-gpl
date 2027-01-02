// SPDX-License-Identifier: GPL-3.0-or-later
//! Notification IPC and event log (M7.5).
//!
//! Self-contained (`std` only, no VM dependency) model for the notification
//! pipeline a stubbed Android device exposes to the framework:
//!
//! - [`Notification`]: id/title/text/channel/priority/actions/ongoing with a
//!   hand-written JSON codec (no `serde`); see [`Notification::to_json`] and
//!   [`Notification::from_json`].
//! - [`NotificationStore`]: active-notification table keyed by `id` with
//!   dedupe/update semantics and channel grouping ([`ChannelGroup`]).
//! - [`NotifyBus`]: bounded pub/sub event bus with a retained, sequence
//!   numbered history; slow subscribers see missed-event counters.
//! - [`NotificationCenter`]: wires store and bus together and answers the
//!   JSON line protocol ([`NotifyRequest`] -> [`NotifyResponse`]).
//!
//! Conventions
//! -----------
//! * A notification's dedupe key is its `id`. Posting an identical payload
//!   for an existing id is a no-op ([`PostOutcome::Unchanged`]); posting a
//!   changed payload replaces the entry and moves it to the front of the
//!   store and its channel group ([`PostOutcome::Updated`]).
//! * Store order and history order are newest first / oldest first
//!   respectively; event `seq` starts at 1 and never repeats.
//! * Priority follows Android `Notification.priority`: `-2..=2`
//!   (`min`, `low`, `default`, `high`, `max`).
//! * Unknown JSON object members are ignored so newer producers can add
//!   fields without breaking older readers.
//!
//! See `notes/m75-notify-ipc.md` for the API summary and test list.

use std::collections::VecDeque;
use std::fmt;

/// Channel used when a JSON document omits `channel`.
pub const DEFAULT_CHANNEL: &str = "default";

/// History capacity used by [`NotificationCenter::with_defaults`].
pub const DEFAULT_HISTORY_CAPACITY: usize = 64;

/// Error produced while decoding notification JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotifyError {
    /// Syntactically invalid JSON. The message carries the byte offset.
    Json(String),
    /// A required member was absent.
    MissingField(&'static str),
    /// A member was present with the wrong type, range or value.
    InvalidField {
        field: &'static str,
        message: String,
    },
}

impl fmt::Display for NotifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotifyError::Json(message) => write!(f, "invalid JSON: {message}"),
            NotifyError::MissingField(field) => write!(f, "missing required field `{field}`"),
            NotifyError::InvalidField { field, message } => {
                write!(f, "invalid field `{field}`: {message}")
            }
        }
    }
}

impl std::error::Error for NotifyError {}

fn invalid(field: &'static str, message: &str) -> NotifyError {
    NotifyError::InvalidField {
        field,
        message: message.to_string(),
    }
}

/// Android `Notification.priority` values.
///
/// Ordered `Min < Low < Default < High < Max`, so `>=` comparisons implement
/// a priority filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Min,
    Low,
    #[default]
    Default,
    High,
    Max,
}

impl Priority {
    /// Every priority, lowest first.
    pub const ALL: [Priority; 5] = [
        Priority::Min,
        Priority::Low,
        Priority::Default,
        Priority::High,
        Priority::Max,
    ];

    /// The Android integer value (`PRIORITY_MIN = -2` .. `PRIORITY_MAX = 2`).
    pub const fn as_i32(self) -> i32 {
        match self {
            Priority::Min => -2,
            Priority::Low => -1,
            Priority::Default => 0,
            Priority::High => 1,
            Priority::Max => 2,
        }
    }

    /// Map an Android integer value; out-of-range values return `None`.
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            -2 => Some(Priority::Min),
            -1 => Some(Priority::Low),
            0 => Some(Priority::Default),
            1 => Some(Priority::High),
            2 => Some(Priority::Max),
            _ => None,
        }
    }

    /// Stable lowercase name used in logs.
    pub const fn as_str(self) -> &'static str {
        match self {
            Priority::Min => "min",
            Priority::Low => "low",
            Priority::Default => "default",
            Priority::High => "high",
            Priority::Max => "max",
        }
    }

    /// Accept a priority name; `"normal"` is an alias for `"default"`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "min" => Some(Priority::Min),
            "low" => Some(Priority::Low),
            "default" | "normal" => Some(Priority::Default),
            "high" => Some(Priority::High),
            "max" => Some(Priority::Max),
            _ => None,
        }
    }
}

/// One action button attached to a notification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationAction {
    /// Button label shown in the shade.
    pub title: String,
    /// Optional drawable/icon resource name.
    pub icon: Option<String>,
    /// Optional intent action broadcast when the button is pressed.
    pub action: Option<String>,
}

impl NotificationAction {
    /// Action with only a title.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            icon: None,
            action: None,
        }
    }

    /// Set the icon resource name.
    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Set the broadcast intent action.
    pub fn with_action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }

    fn from_value(value: &JsonValue) -> Result<Self, NotifyError> {
        match value {
            JsonValue::String(title) => Ok(Self::new(title.clone())),
            JsonValue::Object(entries) => Ok(Self {
                title: optional_string(entries, "title")?.unwrap_or_default(),
                icon: optional_string(entries, "icon")?,
                action: optional_string(entries, "action")?,
            }),
            _ => Err(invalid("actions", "expected action object or string")),
        }
    }

    fn write_json(&self, out: &mut String) {
        out.push_str("{\"title\":");
        write_json_string(out, &self.title);
        if let Some(icon) = &self.icon {
            out.push_str(",\"icon\":");
            write_json_string(out, icon);
        }
        if let Some(action) = &self.action {
            out.push_str(",\"action\":");
            write_json_string(out, action);
        }
        out.push('}');
    }
}

/// A posted notification.
///
/// JSON object members (serialization order): `id`, `title`, `text`,
/// `channel`, `priority`, `actions`, `ongoing`. Optional fields default to
/// `""` / [`DEFAULT_CHANNEL`] / [`Priority::Default`] / empty actions /
/// `false` when absent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: i32,
    pub title: String,
    pub text: String,
    pub channel: String,
    pub priority: Priority,
    pub actions: Vec<NotificationAction>,
    pub ongoing: bool,
}

impl Notification {
    /// Notification on the default channel, default priority, not ongoing.
    pub fn new(id: i32, title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            text: text.into(),
            channel: DEFAULT_CHANNEL.to_string(),
            priority: Priority::Default,
            actions: Vec::new(),
            ongoing: false,
        }
    }

    pub fn with_channel(mut self, channel: impl Into<String>) -> Self {
        self.channel = channel.into();
        self
    }

    pub fn with_priority(mut self, priority: Priority) -> Self {
        self.priority = priority;
        self
    }

    pub fn with_actions(mut self, actions: Vec<NotificationAction>) -> Self {
        self.actions = actions;
        self
    }

    pub fn with_ongoing(mut self, ongoing: bool) -> Self {
        self.ongoing = ongoing;
        self
    }

    /// Encode as a single-line JSON object.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out);
        out
    }

    /// Decode from a JSON object; see the type docs for defaults.
    pub fn from_json(input: &str) -> Result<Self, NotifyError> {
        let value = json::parse(input).map_err(NotifyError::Json)?;
        Self::from_value(&value)
    }

    fn from_value(value: &JsonValue) -> Result<Self, NotifyError> {
        let entries = value
            .as_object()
            .ok_or_else(|| invalid("notification", "expected object"))?;
        let id = match field(entries, "id") {
            Some(JsonValue::Int(n)) if *n >= i32::MIN as i64 && *n <= i32::MAX as i64 => {
                *n as i32
            }
            Some(_) => return Err(invalid("id", "expected 32-bit integer")),
            None => return Err(NotifyError::MissingField("id")),
        };
        let priority = match field(entries, "priority") {
            None | Some(JsonValue::Null) => Priority::Default,
            Some(JsonValue::Int(n)) => i32::try_from(*n)
                .ok()
                .and_then(Priority::from_i32)
                .ok_or_else(|| invalid("priority", "expected -2..=2 or a priority name"))?,
            Some(JsonValue::String(text)) => Priority::parse(text)
                .ok_or_else(|| invalid("priority", "unknown priority name"))?,
            Some(_) => return Err(invalid("priority", "expected integer or string")),
        };
        let actions = match field(entries, "actions") {
            None | Some(JsonValue::Null) => Vec::new(),
            Some(JsonValue::Array(items)) => items
                .iter()
                .map(NotificationAction::from_value)
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err(invalid("actions", "expected array")),
        };
        Ok(Self {
            id,
            title: optional_string(entries, "title")?.unwrap_or_default(),
            text: optional_string(entries, "text")?.unwrap_or_default(),
            channel: optional_string(entries, "channel")?
                .unwrap_or_else(|| DEFAULT_CHANNEL.to_string()),
            priority,
            actions,
            ongoing: optional_bool(entries, "ongoing")?.unwrap_or(false),
        })
    }

    fn write_json(&self, out: &mut String) {
        out.push_str("{\"id\":");
        out.push_str(&self.id.to_string());
        out.push_str(",\"title\":");
        write_json_string(out, &self.title);
        out.push_str(",\"text\":");
        write_json_string(out, &self.text);
        out.push_str(",\"channel\":");
        write_json_string(out, &self.channel);
        out.push_str(",\"priority\":");
        out.push_str(&self.priority.as_i32().to_string());
        out.push_str(",\"actions\":[");
        for (index, action) in self.actions.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            action.write_json(out);
        }
        out.push_str("],\"ongoing\":");
        out.push_str(if self.ongoing { "true" } else { "false" });
        out.push('}');
    }
}

/// Encode a notification list as a JSON array.
pub fn notifications_to_json(notifications: &[Notification]) -> String {
    let mut out = String::from("[");
    for (index, notification) in notifications.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        notification.write_json(&mut out);
    }
    out.push(']');
    out
}

/// Decode a JSON array of notifications.
pub fn notifications_from_json(input: &str) -> Result<Vec<Notification>, NotifyError> {
    let value = json::parse(input).map_err(NotifyError::Json)?;
    notifications_from_value(&value)
}

fn notifications_from_value(value: &JsonValue) -> Result<Vec<Notification>, NotifyError> {
    let items = value
        .as_array()
        .ok_or_else(|| invalid("notifications", "expected array"))?;
    items.iter().map(Notification::from_value).collect()
}

/// Minimal JSON value used internally by the notification codec.
#[derive(Clone, Debug, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    fn as_object(&self) -> Option<&[(String, JsonValue)]> {
        match self {
            JsonValue::Object(entries) => Some(entries),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(items) => Some(items),
            _ => None,
        }
    }
}

/// Find the last occurrence of `name` in an object's member list.
fn field<'a>(entries: &'a [(String, JsonValue)], name: &str) -> Option<&'a JsonValue> {
    entries
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

fn optional_string(
    entries: &[(String, JsonValue)],
    name: &'static str,
) -> Result<Option<String>, NotifyError> {
    match field(entries, name) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(invalid(name, "expected string")),
    }
}

fn optional_bool(
    entries: &[(String, JsonValue)],
    name: &'static str,
) -> Result<Option<bool>, NotifyError> {
    match field(entries, name) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(invalid(name, "expected boolean")),
    }
}

fn required_i32(
    entries: &[(String, JsonValue)],
    name: &'static str,
) -> Result<i32, NotifyError> {
    match field(entries, name) {
        Some(JsonValue::Int(n)) if *n >= i32::MIN as i64 && *n <= i32::MAX as i64 => Ok(*n as i32),
        Some(_) => Err(invalid(name, "expected 32-bit integer")),
        None => Err(NotifyError::MissingField(name)),
    }
}

fn optional_u64(
    entries: &[(String, JsonValue)],
    name: &'static str,
) -> Result<Option<u64>, NotifyError> {
    match field(entries, name) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Int(n)) if *n >= 0 => Ok(Some(*n as u64)),
        Some(_) => Err(invalid(name, "expected non-negative integer")),
    }
}

/// Escape a string as a JSON string literal (including surrounding quotes).
fn write_json_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

mod json {
    use super::JsonValue;

    const MAX_DEPTH: usize = 64;

    /// Parse one complete JSON document. Errors carry a byte offset.
    pub fn parse(input: &str) -> Result<JsonValue, String> {
        let mut parser = Parser {
            bytes: input.as_bytes(),
            pos: 0,
            depth: 0,
        };
        let value = parser.parse_value()?;
        parser.skip_ws();
        if parser.pos != parser.bytes.len() {
            return Err(parser.err("trailing characters"));
        }
        Ok(value)
    }

    struct Parser<'a> {
        bytes: &'a [u8],
        pos: usize,
        depth: usize,
    }

    impl<'a> Parser<'a> {
        fn err(&self, message: &str) -> String {
            format!("{message} at byte {}", self.pos)
        }

        fn peek(&self) -> Option<u8> {
            self.bytes.get(self.pos).copied()
        }

        fn skip_ws(&mut self) {
            while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
                self.pos += 1;
            }
        }

        fn parse_value(&mut self) -> Result<JsonValue, String> {
            self.skip_ws();
            let byte = self
                .bytes
                .get(self.pos)
                .copied()
                .ok_or_else(|| self.err("unexpected end of input"))?;
            match byte {
                b'{' => self.parse_object(),
                b'[' => self.parse_array(),
                b'"' => self.parse_string().map(JsonValue::String),
                b't' => self.expect_literal("true", JsonValue::Bool(true)),
                b'f' => self.expect_literal("false", JsonValue::Bool(false)),
                b'n' => self.expect_literal("null", JsonValue::Null),
                b'-' | b'0'..=b'9' => self.parse_number(),
                _ => Err(self.err("unexpected character")),
            }
        }

        fn expect_literal(&mut self, literal: &str, value: JsonValue) -> Result<JsonValue, String> {
            if self.bytes[self.pos..].starts_with(literal.as_bytes()) {
                self.pos += literal.len();
                Ok(value)
            } else {
                Err(self.err("invalid literal"))
            }
        }

        fn enter(&mut self) -> Result<(), String> {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                Err(self.err("nesting too deep"))
            } else {
                Ok(())
            }
        }

        fn parse_object(&mut self) -> Result<JsonValue, String> {
            self.enter()?;
            self.pos += 1;
            let mut entries = Vec::new();
            self.skip_ws();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                self.depth -= 1;
                return Ok(JsonValue::Object(entries));
            }
            loop {
                self.skip_ws();
                if self.peek() != Some(b'"') {
                    return Err(self.err("expected string key"));
                }
                let key = self.parse_string()?;
                self.skip_ws();
                if self.peek() != Some(b':') {
                    return Err(self.err("expected ':'"));
                }
                self.pos += 1;
                let value = self.parse_value()?;
                entries.push((key, value));
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => {
                        self.pos += 1;
                        break;
                    }
                    _ => return Err(self.err("expected ',' or '}'")),
                }
            }
            self.depth -= 1;
            Ok(JsonValue::Object(entries))
        }

        fn parse_array(&mut self) -> Result<JsonValue, String> {
            self.enter()?;
            self.pos += 1;
            let mut items = Vec::new();
            self.skip_ws();
            if self.peek() == Some(b']') {
                self.pos += 1;
                self.depth -= 1;
                return Ok(JsonValue::Array(items));
            }
            loop {
                let value = self.parse_value()?;
                items.push(value);
                self.skip_ws();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b']') => {
                        self.pos += 1;
                        break;
                    }
                    _ => return Err(self.err("expected ',' or ']'")),
                }
            }
            self.depth -= 1;
            Ok(JsonValue::Array(items))
        }

        fn parse_string(&mut self) -> Result<String, String> {
            self.pos += 1;
            let mut out = String::new();
            loop {
                let byte = self
                    .bytes
                    .get(self.pos)
                    .copied()
                    .ok_or_else(|| self.err("unterminated string"))?;
                match byte {
                    b'"' => {
                        self.pos += 1;
                        return Ok(out);
                    }
                    b'\\' => {
                        self.pos += 1;
                        let escape = self
                            .bytes
                            .get(self.pos)
                            .copied()
                            .ok_or_else(|| self.err("unterminated escape"))?;
                        self.pos += 1;
                        match escape {
                            b'"' => out.push('"'),
                            b'\\' => out.push('\\'),
                            b'/' => out.push('/'),
                            b'b' => out.push('\u{0008}'),
                            b'f' => out.push('\u{000C}'),
                            b'n' => out.push('\n'),
                            b'r' => out.push('\r'),
                            b't' => out.push('\t'),
                            b'u' => {
                                let mut unit = self.parse_hex4()?;
                                if (0xD800..=0xDBFF).contains(&unit) {
                                    if self.bytes.get(self.pos) == Some(&b'\\')
                                        && self.bytes.get(self.pos + 1) == Some(&b'u')
                                    {
                                        self.pos += 2;
                                        let low = self.parse_hex4()?;
                                        if !(0xDC00..=0xDFFF).contains(&low) {
                                            return Err(self.err("invalid low surrogate"));
                                        }
                                        unit = 0x10000
                                            + ((unit - 0xD800) << 10)
                                            + (low - 0xDC00);
                                    } else {
                                        return Err(self.err("unpaired high surrogate"));
                                    }
                                } else if (0xDC00..=0xDFFF).contains(&unit) {
                                    return Err(self.err("unexpected low surrogate"));
                                }
                                let ch = char::from_u32(unit)
                                    .ok_or_else(|| self.err("invalid unicode escape"))?;
                                out.push(ch);
                            }
                            _ => return Err(self.err("invalid escape")),
                        }
                    }
                    b if b < 0x20 => return Err(self.err("control character in string")),
                    _ => {
                        let rest = std::str::from_utf8(&self.bytes[self.pos..])
                            .map_err(|_| self.err("invalid UTF-8"))?;
                        let ch = rest
                            .chars()
                            .next()
                            .ok_or_else(|| self.err("unexpected end of input"))?;
                        out.push(ch);
                        self.pos += ch.len_utf8();
                    }
                }
            }
        }

        fn parse_hex4(&mut self) -> Result<u32, String> {
            let mut value = 0u32;
            for _ in 0..4 {
                let byte = self
                    .bytes
                    .get(self.pos)
                    .copied()
                    .ok_or_else(|| self.err("truncated unicode escape"))?;
                let digit = match byte {
                    b'0'..=b'9' => (byte - b'0') as u32,
                    b'a'..=b'f' => (byte - b'a' + 10) as u32,
                    b'A'..=b'F' => (byte - b'A' + 10) as u32,
                    _ => return Err(self.err("invalid unicode escape")),
                };
                value = value * 16 + digit;
                self.pos += 1;
            }
            Ok(value)
        }

        fn parse_number(&mut self) -> Result<JsonValue, String> {
            let start = self.pos;
            if self.peek() == Some(b'-') {
                self.pos += 1;
            }
            let digits_start = self.pos;
            if self.peek() == Some(b'0') {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.err("invalid number"));
                }
            } else {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            if self.pos == digits_start {
                return Err(self.err("invalid number"));
            }
            let mut is_float = false;
            if self.peek() == Some(b'.') {
                is_float = true;
                self.pos += 1;
                let fraction_start = self.pos;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
                if self.pos == fraction_start {
                    return Err(self.err("invalid number"));
                }
            }
            if matches!(self.peek(), Some(b'e' | b'E')) {
                is_float = true;
                self.pos += 1;
                if matches!(self.peek(), Some(b'+' | b'-')) {
                    self.pos += 1;
                }
                let exponent_start = self.pos;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
                if self.pos == exponent_start {
                    return Err(self.err("invalid number"));
                }
            }
            let text = std::str::from_utf8(&self.bytes[start..self.pos])
                .map_err(|_| self.err("invalid number"))?;
            if is_float {
                text.parse::<f64>()
                    .map(JsonValue::Float)
                    .map_err(|_| self.err("invalid number"))
            } else {
                match text.parse::<i64>() {
                    Ok(value) => Ok(JsonValue::Int(value)),
                    Err(_) => text
                        .parse::<f64>()
                        .map(JsonValue::Float)
                        .map_err(|_| self.err("invalid number")),
                }
            }
        }
    }
}

/// Result of posting a notification into a [`NotificationStore`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostOutcome {
    /// A new id entered the store.
    Posted,
    /// An existing id was replaced with different content.
    Updated,
    /// An existing id was posted with identical content; nothing changed and
    /// no event was emitted.
    Unchanged,
}

impl PostOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            PostOutcome::Posted => "posted",
            PostOutcome::Updated => "updated",
            PostOutcome::Unchanged => "unchanged",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "posted" => Some(PostOutcome::Posted),
            "updated" => Some(PostOutcome::Updated),
            "unchanged" => Some(PostOutcome::Unchanged),
            _ => None,
        }
    }
}

/// All active notifications that share one channel id.
///
/// `notifications` is in store order (most recently posted/updated first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelGroup {
    pub channel: String,
    pub notifications: Vec<Notification>,
}

impl ChannelGroup {
    pub fn len(&self) -> usize {
        self.notifications.len()
    }

    pub fn is_empty(&self) -> bool {
        self.notifications.is_empty()
    }

    /// Number of ongoing notifications in the group.
    pub fn ongoing_count(&self) -> usize {
        self.notifications.iter().filter(|n| n.ongoing).count()
    }

    /// Highest priority present, or `None` for an empty group.
    pub fn highest_priority(&self) -> Option<Priority> {
        self.notifications.iter().map(|n| n.priority).max()
    }
}

/// Active notifications keyed by id, newest first.
#[derive(Clone, Debug, Default)]
pub struct NotificationStore {
    entries: Vec<Notification>,
}

impl NotificationStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Most recently posted/updated first.
    pub fn iter(&self) -> std::slice::Iter<'_, Notification> {
        self.entries.iter()
    }

    /// Snapshot of all active notifications in store order.
    pub fn notifications(&self) -> Vec<Notification> {
        self.entries.clone()
    }

    pub fn get(&self, id: i32) -> Option<&Notification> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn contains(&self, id: i32) -> bool {
        self.entries.iter().any(|entry| entry.id == id)
    }

    /// Distinct channel ids currently in use, sorted ascending.
    pub fn channel_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for entry in &self.entries {
            if !ids.contains(&entry.channel) {
                ids.push(entry.channel.clone());
            }
        }
        ids.sort();
        ids
    }

    /// Post, update or dedupe a notification.
    ///
    /// - unknown id: inserted at the front ([`PostOutcome::Posted`]);
    /// - known id with different content: replaced and moved to the front
    ///   ([`PostOutcome::Updated`]);
    /// - known id with identical content: untouched
    ///   ([`PostOutcome::Unchanged`]).
    pub fn post(&mut self, notification: Notification) -> PostOutcome {
        if let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.id == notification.id)
        {
            if self.entries[index] == notification {
                return PostOutcome::Unchanged;
            }
            self.entries.remove(index);
            self.entries.insert(0, notification);
            PostOutcome::Updated
        } else {
            self.entries.insert(0, notification);
            PostOutcome::Posted
        }
    }

    /// Remove one notification by id.
    pub fn cancel(&mut self, id: i32) -> Option<Notification> {
        let index = self.entries.iter().position(|entry| entry.id == id)?;
        Some(self.entries.remove(index))
    }

    /// Remove every notification on `channel`; returns them in store order.
    pub fn cancel_channel(&mut self, channel: &str) -> Vec<Notification> {
        let mut removed = Vec::new();
        let mut index = 0;
        while index < self.entries.len() {
            if self.entries[index].channel == channel {
                removed.push(self.entries.remove(index));
            } else {
                index += 1;
            }
        }
        removed
    }

    /// Remove every active notification; returns them in store order.
    pub fn cancel_all(&mut self) -> Vec<Notification> {
        std::mem::take(&mut self.entries)
    }

    /// Group active notifications by channel, groups sorted by channel id.
    pub fn grouped(&self) -> Vec<ChannelGroup> {
        let mut groups: Vec<ChannelGroup> = Vec::new();
        for entry in &self.entries {
            match groups.iter_mut().find(|group| group.channel == entry.channel) {
                Some(group) => group.notifications.push(entry.clone()),
                None => groups.push(ChannelGroup {
                    channel: entry.channel.clone(),
                    notifications: vec![entry.clone()],
                }),
            }
        }
        groups.sort_by(|a, b| a.channel.cmp(&b.channel));
        groups
    }

    /// Encode all active notifications as a JSON array (store order).
    pub fn to_json(&self) -> String {
        notifications_to_json(&self.entries)
    }

    /// Replace the store contents with a JSON notification array.
    pub fn from_json(input: &str) -> Result<Self, NotifyError> {
        Ok(Self {
            entries: notifications_from_json(input)?,
        })
    }
}

/// What happened on the event bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NotifyEventKind {
    Posted,
    Updated,
    Canceled,
}

impl NotifyEventKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            NotifyEventKind::Posted => "posted",
            NotifyEventKind::Updated => "updated",
            NotifyEventKind::Canceled => "canceled",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "posted" => Some(NotifyEventKind::Posted),
            "updated" => Some(NotifyEventKind::Updated),
            "canceled" => Some(NotifyEventKind::Canceled),
            _ => None,
        }
    }
}

/// Event record on the bus; `seq` starts at 1 and is strictly increasing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotifyEvent {
    pub seq: u64,
    pub kind: NotifyEventKind,
    pub notification: Notification,
}

impl NotifyEvent {
    /// Encode as `{"seq":N,"kind":"...","notification":{...}}`.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\"seq\":");
        out.push_str(&self.seq.to_string());
        out.push_str(",\"kind\":");
        write_json_string(&mut out, self.kind.as_str());
        out.push_str(",\"notification\":");
        self.notification.write_json(&mut out);
        out.push('}');
        out
    }

    pub fn from_json(input: &str) -> Result<Self, NotifyError> {
        let value = json::parse(input).map_err(NotifyError::Json)?;
        Self::from_value(&value)
    }

    fn from_value(value: &JsonValue) -> Result<Self, NotifyError> {
        let entries = value
            .as_object()
            .ok_or_else(|| invalid("event", "expected object"))?;
        let seq = match field(entries, "seq") {
            Some(JsonValue::Int(n)) if *n >= 0 => *n as u64,
            Some(_) => return Err(invalid("seq", "expected non-negative integer")),
            None => return Err(NotifyError::MissingField("seq")),
        };
        let kind = match field(entries, "kind") {
            Some(JsonValue::String(text)) => NotifyEventKind::parse(text)
                .ok_or_else(|| invalid("kind", "unknown event kind"))?,
            Some(_) => return Err(invalid("kind", "expected string")),
            None => return Err(NotifyError::MissingField("kind")),
        };
        let notification = match field(entries, "notification") {
            Some(value) => Notification::from_value(value)?,
            None => return Err(NotifyError::MissingField("notification")),
        };
        Ok(Self {
            seq,
            kind,
            notification,
        })
    }
}

struct Subscriber {
    id: u64,
    channel: Option<String>,
    min_priority: Priority,
    cursor: u64,
    missed: u64,
}

impl Subscriber {
    fn matches(&self, event: &NotifyEvent) -> bool {
        if let Some(channel) = &self.channel {
            if event.notification.channel != *channel {
                return false;
            }
        }
        event.notification.priority >= self.min_priority
    }
}

/// Bounded pub/sub event bus with a retained history.
///
/// `capacity` bounds the retained history (`0` is valid: events are still
/// sequenced and delivered to live polls during the same call, but nothing
/// is retained between calls). Subscribers keep a cursor so `poll` returns
/// each matching event once; events evicted before a slow subscriber polls
/// are counted in [`NotifyBus::missed`].
pub struct NotifyBus {
    history: VecDeque<NotifyEvent>,
    capacity: usize,
    next_seq: u64,
    next_sub_id: u64,
    subscribers: Vec<Subscriber>,
}

impl NotifyBus {
    pub fn new(capacity: usize) -> Self {
        Self {
            history: VecDeque::new(),
            capacity,
            next_seq: 1,
            next_sub_id: 1,
            subscribers: Vec::new(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.history.len()
    }

    pub fn is_empty(&self) -> bool {
        self.history.is_empty()
    }

    /// Sequence number of the most recent event, or 0 before any event.
    pub fn latest_seq(&self) -> u64 {
        self.next_seq - 1
    }

    /// Sequence number of the oldest retained event, if any.
    pub fn oldest_seq(&self) -> Option<u64> {
        self.history.front().map(|event| event.seq)
    }

    /// Publish an event, returning the sequenced copy. When the history is at
    /// capacity the oldest retained event is dropped.
    pub fn emit(&mut self, kind: NotifyEventKind, notification: Notification) -> NotifyEvent {
        let event = NotifyEvent {
            seq: self.next_seq,
            kind,
            notification,
        };
        self.next_seq += 1;
        if self.capacity > 0 {
            self.history.push_back(event.clone());
            while self.history.len() > self.capacity {
                self.history.pop_front();
            }
        }
        event
    }

    /// Retained events, oldest first.
    pub fn history(&self) -> Vec<NotifyEvent> {
        self.history.iter().cloned().collect()
    }

    /// Retained events with `seq > since`, oldest first.
    pub fn history_since(&self, since: u64) -> Vec<NotifyEvent> {
        self.history
            .iter()
            .filter(|event| event.seq > since)
            .cloned()
            .collect()
    }

    /// Subscribe to every event from now on.
    pub fn subscribe(&mut self) -> u64 {
        self.subscribe_filter(None, Priority::Min)
    }

    /// Subscribe to events from now on on one channel.
    pub fn subscribe_channel(&mut self, channel: &str) -> u64 {
        self.subscribe_filter(Some(channel), Priority::Min)
    }

    /// Subscribe with an optional channel filter and a minimum priority.
    /// Only events emitted after this call are delivered.
    pub fn subscribe_filter(&mut self, channel: Option<&str>, min_priority: Priority) -> u64 {
        let id = self.next_sub_id;
        self.next_sub_id += 1;
        self.subscribers.push(Subscriber {
            id,
            channel: channel.map(str::to_string),
            min_priority,
            cursor: self.next_seq,
            missed: 0,
        });
        id
    }

    pub fn unsubscribe(&mut self, subscriber: u64) -> bool {
        let before = self.subscribers.len();
        self.subscribers.retain(|sub| sub.id != subscriber);
        self.subscribers.len() != before
    }

    pub fn subscriber_count(&self) -> usize {
        self.subscribers.len()
    }

    pub fn is_subscribed(&self, subscriber: u64) -> bool {
        self.subscribers.iter().any(|sub| sub.id == subscriber)
    }

    /// Events evicted before `subscriber` could poll them.
    pub fn missed(&self, subscriber: u64) -> u64 {
        self.subscribers
            .iter()
            .find(|sub| sub.id == subscriber)
            .map(|sub| sub.missed)
            .unwrap_or(0)
    }

    /// Drain matching events for `subscriber` in sequence order and advance
    /// its cursor. Unknown subscriber ids return an empty vector.
    pub fn poll(&mut self, subscriber: u64) -> Vec<NotifyEvent> {
        let Some(sub) = self
            .subscribers
            .iter_mut()
            .find(|sub| sub.id == subscriber)
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let target = self.next_seq;
        if sub.cursor >= target {
            return out;
        }
        if let Some(front) = self.history.front() {
            if sub.cursor < front.seq {
                sub.missed += front.seq - sub.cursor;
                sub.cursor = front.seq;
            }
            for event in &self.history {
                if event.seq >= sub.cursor {
                    if sub.matches(event) {
                        out.push(event.clone());
                    }
                    sub.cursor = event.seq + 1;
                }
            }
        }
        if sub.cursor < target {
            // Events in (cursor, target) were evicted (or never retained).
            sub.missed += target - sub.cursor;
            sub.cursor = target;
        }
        out
    }
}

/// JSON command accepted by [`NotificationCenter::handle`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotifyRequest {
    /// `{"op":"post","notification":{...}}`
    Post(Notification),
    /// `{"op":"cancel","id":N}`
    Cancel { id: i32 },
    /// `{"op":"cancel_channel","channel":"..."}`
    CancelChannel { channel: String },
    /// `{"op":"snapshot"}`
    Snapshot,
    /// `{"op":"history","since":N}` (`since` optional, default 0)
    History { since: u64 },
}

impl NotifyRequest {
    pub fn to_json(&self) -> String {
        match self {
            NotifyRequest::Post(notification) => {
                let mut out = String::from("{\"op\":\"post\",\"notification\":");
                notification.write_json(&mut out);
                out.push('}');
                out
            }
            NotifyRequest::Cancel { id } => format!("{{\"op\":\"cancel\",\"id\":{id}}}"),
            NotifyRequest::CancelChannel { channel } => {
                let mut out = String::from("{\"op\":\"cancel_channel\",\"channel\":");
                write_json_string(&mut out, channel);
                out.push('}');
                out
            }
            NotifyRequest::Snapshot => String::from("{\"op\":\"snapshot\"}"),
            NotifyRequest::History { since } => format!("{{\"op\":\"history\",\"since\":{since}}}"),
        }
    }

    pub fn from_json(input: &str) -> Result<Self, NotifyError> {
        let value = json::parse(input).map_err(NotifyError::Json)?;
        let entries = value
            .as_object()
            .ok_or_else(|| invalid("request", "expected object"))?;
        let op = optional_string(entries, "op")?.ok_or(NotifyError::MissingField("op"))?;
        match op.as_str() {
            "post" => match field(entries, "notification") {
                Some(value) => Ok(NotifyRequest::Post(Notification::from_value(value)?)),
                None => Err(NotifyError::MissingField("notification")),
            },
            "cancel" => Ok(NotifyRequest::Cancel {
                id: required_i32(entries, "id")?,
            }),
            "cancel_channel" => Ok(NotifyRequest::CancelChannel {
                channel: optional_string(entries, "channel")?
                    .ok_or(NotifyError::MissingField("channel"))?,
            }),
            "snapshot" => Ok(NotifyRequest::Snapshot),
            "history" => Ok(NotifyRequest::History {
                since: optional_u64(entries, "since")?.unwrap_or(0),
            }),
            other => Err(invalid("op", &format!("unknown op `{other}`"))),
        }
    }
}

/// JSON reply produced by [`NotificationCenter::handle`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotifyResponse {
    Post { id: i32, outcome: PostOutcome },
    Cancel { id: i32, notification: Option<Notification> },
    CancelChannel { channel: String, ids: Vec<i32> },
    Snapshot { notifications: Vec<Notification> },
    History { since: u64, events: Vec<NotifyEvent> },
    Error { message: String },
}

impl NotifyResponse {
    pub fn to_json(&self) -> String {
        match self {
            NotifyResponse::Post { id, outcome } => format!(
                "{{\"ok\":true,\"result\":\"post\",\"id\":{id},\"outcome\":\"{}\"}}",
                outcome.as_str()
            ),
            NotifyResponse::Cancel { id, notification } => {
                let mut out = format!(
                    "{{\"ok\":true,\"result\":\"cancel\",\"id\":{id},\"canceled\":{}",
                    notification.is_some()
                );
                if let Some(notification) = notification {
                    out.push_str(",\"notification\":");
                    notification.write_json(&mut out);
                }
                out.push('}');
                out
            }
            NotifyResponse::CancelChannel { channel, ids } => {
                let mut out =
                    String::from("{\"ok\":true,\"result\":\"cancel_channel\",\"channel\":");
                write_json_string(&mut out, channel);
                out.push_str(",\"count\":");
                out.push_str(&ids.len().to_string());
                out.push_str(",\"ids\":[");
                for (index, id) in ids.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push_str(&id.to_string());
                }
                out.push_str("]}");
                out
            }
            NotifyResponse::Snapshot { notifications } => {
                let mut out = String::from("{\"ok\":true,\"result\":\"snapshot\",\"notifications\":");
                out.push_str(&notifications_to_json(notifications));
                out.push('}');
                out
            }
            NotifyResponse::History { since, events } => {
                let mut out = format!("{{\"ok\":true,\"result\":\"history\",\"since\":{since},\"events\":[");
                for (index, event) in events.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push_str(&event.to_json());
                }
                out.push_str("]}");
                out
            }
            NotifyResponse::Error { message } => {
                let mut out = String::from("{\"ok\":false,\"error\":");
                write_json_string(&mut out, message);
                out.push('}');
                out
            }
        }
    }

    pub fn from_json(input: &str) -> Result<Self, NotifyError> {
        let value = json::parse(input).map_err(NotifyError::Json)?;
        let entries = value
            .as_object()
            .ok_or_else(|| invalid("response", "expected object"))?;
        let ok = optional_bool(entries, "ok")?.ok_or(NotifyError::MissingField("ok"))?;
        if !ok {
            return Ok(NotifyResponse::Error {
                message: optional_string(entries, "error")?.unwrap_or_default(),
            });
        }
        let result = optional_string(entries, "result")?.ok_or(NotifyError::MissingField("result"))?;
        match result.as_str() {
            "post" => {
                let id = required_i32(entries, "id")?;
                let outcome_name = optional_string(entries, "outcome")?
                    .ok_or(NotifyError::MissingField("outcome"))?;
                let outcome = PostOutcome::parse(&outcome_name)
                    .ok_or_else(|| invalid("outcome", "unknown post outcome"))?;
                Ok(NotifyResponse::Post { id, outcome })
            }
            "cancel" => {
                let id = required_i32(entries, "id")?;
                let notification = match field(entries, "notification") {
                    None | Some(JsonValue::Null) => None,
                    Some(value) => Some(Notification::from_value(value)?),
                };
                Ok(NotifyResponse::Cancel { id, notification })
            }
            "cancel_channel" => {
                let channel = optional_string(entries, "channel")?
                    .ok_or(NotifyError::MissingField("channel"))?;
                let items = match field(entries, "ids") {
                    Some(value) => value
                        .as_array()
                        .ok_or_else(|| invalid("ids", "expected array"))?,
                    None => return Err(NotifyError::MissingField("ids")),
                };
                let mut ids = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        JsonValue::Int(n)
                            if *n >= i32::MIN as i64 && *n <= i32::MAX as i64 =>
                        {
                            ids.push(*n as i32)
                        }
                        _ => return Err(invalid("ids", "expected 32-bit integers")),
                    }
                }
                Ok(NotifyResponse::CancelChannel { channel, ids })
            }
            "snapshot" => {
                let notifications = match field(entries, "notifications") {
                    Some(value) => notifications_from_value(value)?,
                    None => return Err(NotifyError::MissingField("notifications")),
                };
                Ok(NotifyResponse::Snapshot { notifications })
            }
            "history" => {
                let since = optional_u64(entries, "since")?.unwrap_or(0);
                let items = match field(entries, "events") {
                    Some(value) => value
                        .as_array()
                        .ok_or_else(|| invalid("events", "expected array"))?,
                    None => return Err(NotifyError::MissingField("events")),
                };
                let mut events = Vec::with_capacity(items.len());
                for item in items {
                    events.push(NotifyEvent::from_value(item)?);
                }
                Ok(NotifyResponse::History { since, events })
            }
            other => Err(invalid("result", &format!("unknown result `{other}`"))),
        }
    }
}

/// Notification store plus event bus and the JSON line IPC handler.
pub struct NotificationCenter {
    store: NotificationStore,
    bus: NotifyBus,
}

impl NotificationCenter {
    /// Center with a bus history of `history_capacity` events.
    pub fn new(history_capacity: usize) -> Self {
        Self {
            store: NotificationStore::new(),
            bus: NotifyBus::new(history_capacity),
        }
    }

    /// Center with [`DEFAULT_HISTORY_CAPACITY`].
    pub fn with_defaults() -> Self {
        Self::new(DEFAULT_HISTORY_CAPACITY)
    }

    pub fn store(&self) -> &NotificationStore {
        &self.store
    }

    pub fn bus(&self) -> &NotifyBus {
        &self.bus
    }

    pub fn bus_mut(&mut self) -> &mut NotifyBus {
        &mut self.bus
    }

    /// Post a notification: dedupes/updates the store and emits `Posted` or
    /// `Updated` on the bus. An identical repost emits nothing.
    pub fn post(&mut self, notification: Notification) -> PostOutcome {
        let outcome = self.store.post(notification.clone());
        match outcome {
            PostOutcome::Posted => {
                self.bus.emit(NotifyEventKind::Posted, notification);
            }
            PostOutcome::Updated => {
                self.bus.emit(NotifyEventKind::Updated, notification);
            }
            PostOutcome::Unchanged => {}
        }
        outcome
    }

    /// Cancel one notification and emit `Canceled` when it existed.
    pub fn cancel(&mut self, id: i32) -> Option<Notification> {
        let removed = self.store.cancel(id)?;
        self.bus
            .emit(NotifyEventKind::Canceled, removed.clone());
        Some(removed)
    }

    /// Cancel every notification on `channel`, emitting one `Canceled` event
    /// per removed notification in store order.
    pub fn cancel_channel(&mut self, channel: &str) -> Vec<Notification> {
        let removed = self.store.cancel_channel(channel);
        for notification in &removed {
            self.bus
                .emit(NotifyEventKind::Canceled, notification.clone());
        }
        removed
    }

    /// Execute one IPC request against the center.
    pub fn handle(&mut self, request: NotifyRequest) -> NotifyResponse {
        match request {
            NotifyRequest::Post(notification) => {
                let id = notification.id;
                let outcome = self.post(notification);
                NotifyResponse::Post { id, outcome }
            }
            NotifyRequest::Cancel { id } => NotifyResponse::Cancel {
                id,
                notification: self.cancel(id),
            },
            NotifyRequest::CancelChannel { channel } => {
                let removed = self.cancel_channel(&channel);
                NotifyResponse::CancelChannel {
                    channel,
                    ids: removed.iter().map(|n| n.id).collect(),
                }
            }
            NotifyRequest::Snapshot => NotifyResponse::Snapshot {
                notifications: self.store.notifications(),
            },
            NotifyRequest::History { since } => NotifyResponse::History {
                since,
                events: self.bus.history_since(since),
            },
        }
    }

    /// Parse one JSON request line, execute it, and encode the JSON reply.
    /// Malformed requests never panic: they reply with `{"ok":false,...}`.
    pub fn handle_json(&mut self, line: &str) -> String {
        match NotifyRequest::from_json(line) {
            Ok(request) => self.handle(request).to_json(),
            Err(error) => NotifyResponse::Error {
                message: error.to_string(),
            }
            .to_json(),
        }
    }
}
