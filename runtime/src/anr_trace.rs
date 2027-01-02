// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room exception / ANR trace formatter for runtime DEX frames.
//!
//! The VM records frames as DEX method keys (`Lcom/example/Foo;->bar(I)V`) and
//! does not carry debug line tables. This module turns descriptors, method
//! names and optional line info into Java-style stack traces (`Throwable`
//! formatting with `Caused by:` / `Suppressed:` chains), Android-style thread
//! dumps, and a watchdog that detects a stalled main thread and renders an ANR
//! report. It is pure data-in/text-out: nothing here touches the VM, so the
//! hookup is a few adapter calls in `vm.rs` (see `notes/anr-trace.md`).
//!
//! Everything rendered passes through [`sanitize_text`] and can be bounded by
//! [`TraceLimits`]; [`truncate_trace`] guarantees the output is valid UTF-8 and
//! never exceeds its byte budget.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Default limits for a rendered trace.
pub const DEFAULT_MAX_FRAMES: usize = 64;
pub const DEFAULT_MAX_MESSAGE_CHARS: usize = 512;
pub const DEFAULT_MAX_BYTES: usize = 256 * 1024;

/// One DEX frame: class descriptor, method name and optional debug location.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FrameInfo {
    /// Class descriptor (`Lcom/example/Foo;`) or an already dotted name.
    pub class: String,
    /// Method name without descriptor (`bar`).
    pub method: String,
    /// Source file name, if the DEX carried one.
    pub file: Option<String>,
    /// 1-based source line; `None` or non-positive means unknown.
    pub line: Option<i32>,
    /// Whether the method was executed natively.
    pub native: bool,
}

impl FrameInfo {
    pub fn new(class: impl Into<String>, method: impl Into<String>) -> Self {
        FrameInfo {
            class: class.into(),
            method: method.into(),
            ..Default::default()
        }
    }

    /// Parse a VM method key of the form `Lclass;->method(args)ret`.
    pub fn from_method_key(key: &str) -> Self {
        let (class, rest) = key.split_once("->").unwrap_or(("", key));
        let method = rest.split('(').next().unwrap_or(rest);
        FrameInfo::new(class, method)
    }

    pub fn with_file(mut self, file: impl Into<String>) -> Self {
        self.file = Some(file.into());
        self
    }

    pub fn with_line(mut self, line: i32) -> Self {
        self.line = Some(line);
        self
    }

    pub fn with_native(mut self) -> Self {
        self.native = true;
        self
    }

    /// Dot-separated class name (`com.example.Foo`, `com.example.Foo[]`).
    pub fn class_name(&self) -> String {
        canonical_class_name(&self.class)
    }

    /// The text inside the parentheses of a stack frame.
    pub fn location(&self) -> String {
        if self.native {
            return "Native Method".into();
        }
        match (&self.file, self.line) {
            (Some(file), Some(line)) if line > 0 => {
                format!("{}:{}", escape_ident(file), line)
            }
            (Some(file), _) => escape_ident(file),
            _ => "Unknown Source".into(),
        }
    }

    /// Full frame line without the leading `\tat `.
    pub fn describe(&self) -> String {
        format!(
            "{}.{}({})",
            self.class_name(),
            escape_ident(&self.method),
            self.location()
        )
    }
}

/// Canonicalise a DEX descriptor (or dotted name) to Java notation.
pub fn canonical_class_name(desc: &str) -> String {
    let t = desc.trim();
    if let Some(rest) = t.strip_prefix('[') {
        return format!("{}[]", canonical_class_name(rest));
    }
    if t.len() >= 2 && t.starts_with('L') && t.ends_with(';') {
        return t[1..t.len() - 1].replace('/', ".");
    }
    match t {
        "V" => "void".into(),
        "Z" => "boolean".into(),
        "B" => "byte".into(),
        "C" => "char".into(),
        "S" => "short".into(),
        "I" => "int".into(),
        "J" => "long".into(),
        "F" => "float".into(),
        "D" => "double".into(),
        _ => t.replace('/', "."),
    }
}

/// Format one frame as `\tat class.method(location)` (no trailing newline).
pub fn format_frame(frame: &FrameInfo) -> String {
    format!("\tat {}", frame.describe())
}

/// Replace control characters and bound the result to `max_chars` characters.
pub fn sanitize_text(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut truncated = false;
    for ch in input.chars() {
        if count >= max_chars {
            truncated = true;
            break;
        }
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push('?'),
            c => out.push(c),
        }
        count += 1;
    }
    if truncated {
        out.push_str("...");
    }
    out
}

/// Escape characters that would break a trace token or line.
fn escape_ident(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            c if c.is_control() || c == '\u{7f}' => out.push('?'),
            c => out.push(c),
        }
    }
    out
}

/// Limits applied while rendering a trace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceLimits {
    /// Maximum frames printed per throwable (excess is reported as `... N more`).
    pub max_frames: usize,
    /// Maximum characters kept from an exception message or ANR reason.
    pub max_message_chars: usize,
    /// Maximum bytes written to a trace file.
    pub max_bytes: usize,
}

impl Default for TraceLimits {
    fn default() -> Self {
        TraceLimits {
            max_frames: DEFAULT_MAX_FRAMES,
            max_message_chars: DEFAULT_MAX_MESSAGE_CHARS,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }
}

/// A throwable with frames, an optional cause and optional suppressed traces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThrowableTrace {
    /// Class descriptor (`Ljava/lang/IllegalStateException;`) or dotted name.
    pub class: String,
    pub message: Option<String>,
    pub frames: Vec<FrameInfo>,
    pub cause: Option<Box<ThrowableTrace>>,
    pub suppressed: Vec<ThrowableTrace>,
}

impl ThrowableTrace {
    pub fn new(class: impl Into<String>, message: Option<&str>) -> Self {
        ThrowableTrace {
            class: class.into(),
            message: message.map(str::to_string),
            frames: Vec::new(),
            cause: None,
            suppressed: Vec::new(),
        }
    }

    pub fn with_frames(mut self, frames: Vec<FrameInfo>) -> Self {
        self.frames = frames;
        self
    }

    pub fn with_cause(mut self, cause: ThrowableTrace) -> Self {
        self.cause = Some(Box::new(cause));
        self
    }

    pub fn with_suppressed(mut self, suppressed: ThrowableTrace) -> Self {
        self.suppressed.push(suppressed);
        self
    }

    /// `class: message` header line, sanitized and bounded.
    pub fn header_text(&self, limits: &TraceLimits) -> String {
        let class = canonical_class_name(&self.class);
        match &self.message {
            Some(message) => format!(
                "{class}: {}",
                sanitize_text(message, limits.max_message_chars)
            ),
            None => class,
        }
    }

    /// Render this throwable and its full chain at top level.
    pub fn format(&self, limits: &TraceLimits) -> String {
        let mut out = String::new();
        write_throwable(&mut out, self, "", None, None, limits);
        out
    }
}

/// Format a strace-independent throwable chain with default-style limits.
pub fn format_exception(trace: &ThrowableTrace, limits: &TraceLimits) -> String {
    trace.format(limits)
}

fn common_suffix_len(parent: &[FrameInfo], child: &[FrameInfo]) -> usize {
    let mut n = 0;
    while n < parent.len()
        && n < child.len()
        && parent[parent.len() - 1 - n] == child[child.len() - 1 - n]
    {
        n += 1;
    }
    n
}

fn write_throwable(
    out: &mut String,
    trace: &ThrowableTrace,
    frame_prefix: &str,
    label: Option<&str>,
    parent: Option<&[FrameInfo]>,
    limits: &TraceLimits,
) {
    out.push_str(frame_prefix);
    if let Some(label) = label {
        out.push_str(label);
    }
    out.push_str(&trace.header_text(limits));
    out.push('\n');

    let common = parent
        .map(|p| common_suffix_len(p, &trace.frames))
        .unwrap_or(0);
    let visible = trace.frames.len() - common;
    let shown = visible.min(limits.max_frames);
    for frame in &trace.frames[..shown] {
        out.push_str(frame_prefix);
        out.push_str(&format_frame(frame));
        out.push('\n');
    }
    if visible > shown {
        out.push_str(frame_prefix);
        out.push_str(&format!("\t... {} more\n", visible - shown));
    }
    if common > 0 {
        out.push_str(frame_prefix);
        out.push_str(&format!("\t... {common} more\n"));
    }

    if let Some(cause) = &trace.cause {
        write_throwable(
            out,
            cause,
            frame_prefix,
            Some("Caused by: "),
            Some(&trace.frames),
            limits,
        );
    }
    if !trace.suppressed.is_empty() {
        let child_prefix = format!("{frame_prefix}\t");
        for suppressed in &trace.suppressed {
            write_throwable(
                out,
                suppressed,
                &child_prefix,
                Some("Suppressed: "),
                Some(&trace.frames),
                limits,
            );
        }
    }
}

/// What a blocked thread is doing with a monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockAction {
    Locked,
    WaitingToLock,
    WaitingOn,
}

impl LockAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            LockAction::Locked => "locked",
            LockAction::WaitingToLock => "waiting to lock",
            LockAction::WaitingOn => "waiting on",
        }
    }
}

/// A monitor a thread holds or waits on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldLock {
    pub action: LockAction,
    /// Monitor identity, e.g. `0x0a1b2c3d`.
    pub monitor: String,
    /// Class of the monitor object, e.g. `java.lang.Object`.
    pub monitor_class: String,
    /// Owning thread id for wait/block actions, when known.
    pub held_by: Option<i32>,
}

impl HeldLock {
    pub fn new(action: LockAction, monitor: impl Into<String>, class: impl Into<String>) -> Self {
        HeldLock {
            action,
            monitor: monitor.into(),
            monitor_class: class.into(),
            held_by: None,
        }
    }

    pub fn held_by(mut self, tid: i32) -> Self {
        self.held_by = Some(tid);
        self
    }

    pub fn render(&self) -> String {
        let mut line = format!(
            "  - {} <{}> (a {})",
            self.action.as_str(),
            escape_ident(&self.monitor),
            escape_ident(&self.monitor_class)
        );
        if let Some(tid) = self.held_by {
            line.push_str(&format!(" held by tid {tid}"));
        }
        line
    }
}

/// Lifecycle state of a runtime thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadState {
    Runnable,
    Blocked,
    Waiting,
    TimedWaiting,
    Sleeping,
    Native,
    Terminated,
}

impl ThreadState {
    pub fn as_str(&self) -> &'static str {
        match self {
            ThreadState::Runnable => "Runnable",
            ThreadState::Blocked => "Blocked",
            ThreadState::Waiting => "Waiting",
            ThreadState::TimedWaiting => "TimedWaiting",
            ThreadState::Sleeping => "Sleeping",
            ThreadState::Native => "Native",
            ThreadState::Terminated => "Terminated",
        }
    }
}

/// One thread in a dump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadTrace {
    pub name: String,
    pub tid: i32,
    pub state: ThreadState,
    pub daemon: bool,
    pub priority: i32,
    pub frames: Vec<FrameInfo>,
    pub locks: Vec<HeldLock>,
}

impl ThreadTrace {
    pub fn new(name: impl Into<String>, tid: i32, state: ThreadState) -> Self {
        ThreadTrace {
            name: name.into(),
            tid,
            state,
            daemon: false,
            priority: 5,
            frames: Vec::new(),
            locks: Vec::new(),
        }
    }

    pub fn with_frames(mut self, frames: Vec<FrameInfo>) -> Self {
        self.frames = frames;
        self
    }

    pub fn with_lock(mut self, lock: HeldLock) -> Self {
        self.locks.push(lock);
        self
    }

    pub fn with_daemon(mut self, daemon: bool) -> Self {
        self.daemon = daemon;
        self
    }

    pub fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    /// True when the thread is monitor-blocked or waiting to lock a monitor.
    pub fn is_blocked(&self) -> bool {
        self.state == ThreadState::Blocked
            || self
                .locks
                .iter()
                .any(|l| l.action == LockAction::WaitingToLock)
    }
}

/// A full thread dump for one process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadDump {
    pub pid: i32,
    pub cmdline: String,
    /// Preformatted timestamp placed in the header, e.g. `2027-01-02 15:56:24`.
    pub timestamp: String,
    pub threads: Vec<ThreadTrace>,
}

impl ThreadDump {
    pub fn new(pid: i32, cmdline: impl Into<String>, timestamp: impl Into<String>) -> Self {
        ThreadDump {
            pid,
            cmdline: cmdline.into(),
            timestamp: timestamp.into(),
            threads: Vec::new(),
        }
    }

    pub fn with_thread(mut self, thread: ThreadTrace) -> Self {
        self.threads.push(thread);
        self
    }

    /// The main thread: tid 1 if present, else the thread named `main`.
    pub fn main_thread(&self) -> Option<&ThreadTrace> {
        self.threads
            .iter()
            .find(|t| t.tid == 1)
            .or_else(|| self.threads.iter().find(|t| t.name == "main"))
    }

    pub fn thread(&self, tid: i32) -> Option<&ThreadTrace> {
        self.threads.iter().find(|t| t.tid == tid)
    }

    /// True when the main thread is blocked (or waiting to take a lock).
    pub fn main_thread_blocked(&self) -> bool {
        self.main_thread().map(ThreadTrace::is_blocked).unwrap_or(false)
    }

    pub fn render(&self, limits: &TraceLimits) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "----- pid {} at {} -----\n",
            self.pid,
            sanitize_text(&self.timestamp, 64)
        ));
        out.push_str(&format!(
            "Cmd line: {}\n",
            sanitize_text(&self.cmdline, limits.max_message_chars)
        ));
        for thread in &self.threads {
            out.push_str(&format!(
                "\"{}\" prio={} tid={} {}\n",
                sanitize_text(&thread.name, 64),
                thread.priority,
                thread.tid,
                thread.state.as_str()
            ));
            out.push_str(&format!(
                "  | daemon={} state={}\n",
                thread.daemon,
                thread.state.as_str()
            ));
            let shown = thread.frames.len().min(limits.max_frames);
            for frame in &thread.frames[..shown] {
                out.push_str("  ");
                out.push_str(&format_frame(frame));
                out.push('\n');
            }
            if thread.frames.len() > shown {
                out.push_str(&format!("  \t... {} more\n", thread.frames.len() - shown));
            }
            for lock in &thread.locks {
                out.push_str(&lock.render());
                out.push('\n');
            }
        }
        out.push_str(&format!("----- end {} -----\n", self.pid));
        out
    }
}

/// An ANR report: reason, blocked duration, any pending exception and the dump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnrReport {
    pub reason: String,
    pub main_blocked_ms: u64,
    pub exception: Option<ThrowableTrace>,
    pub dump: ThreadDump,
}

impl AnrReport {
    pub fn render(&self, limits: &TraceLimits) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "ANR in {} (pid {})\n",
            sanitize_text(&self.dump.cmdline, limits.max_message_chars),
            self.dump.pid
        ));
        out.push_str(&format!(
            "Reason: {}\n",
            sanitize_text(&self.reason, limits.max_message_chars)
        ));
        out.push_str(&format!(
            "Main thread blocked for: {} ms\n",
            self.main_blocked_ms
        ));
        if let Some(exception) = &self.exception {
            out.push_str("Pending exception:\n");
            out.push_str(&exception.format(limits));
        }
        out.push_str(&self.dump.render(limits));
        out
    }
}

/// Truncate `text` to at most `max_bytes` bytes on a UTF-8 boundary.
///
/// When the input is longer, a trailing marker records how many bytes were
/// omitted; the returned string's length never exceeds `max_bytes`.
pub fn truncate_trace(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    // Enough room for "\n... (trace truncated: N bytes omitted)\n" and digits.
    const RESERVE: usize = 80;
    if max_bytes <= RESERVE + 8 {
        let mut cut = max_bytes;
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        return text[..cut].to_string();
    }
    let mut cut = max_bytes - RESERVE;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let marker_for = |cut: usize| format!("\n... (trace truncated: {} bytes omitted)\n", text.len() - cut);
    let mut marker = marker_for(cut);
    if cut + marker.len() > max_bytes {
        let excess = cut + marker.len() - max_bytes;
        cut = cut.saturating_sub(excess);
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        marker = marker_for(cut);
    }
    let mut out = String::with_capacity(cut + marker.len());
    out.push_str(&text[..cut]);
    out.push_str(&marker);
    out
}

/// Write `text` (truncated to `max_bytes`) to `path`, creating parent dirs.
pub fn write_trace_file(path: &Path, text: &str, max_bytes: usize) -> io::Result<usize> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let rendered = truncate_trace(text, max_bytes);
    let bytes = rendered.into_bytes();
    fs::write(path, &bytes)?;
    Ok(bytes.len())
}

/// Standard trace file path: `<dir>/anr_<pid>_<timestamp_ms>.trace`.
pub fn anr_trace_path(dir: &Path, pid: i32, timestamp_ms: u64) -> PathBuf {
    dir.join(format!("anr_{pid}_{timestamp_ms}.trace"))
}

/// Render and write an ANR trace file, returning the path written.
pub fn write_anr_trace(
    dir: &Path,
    pid: i32,
    timestamp_ms: u64,
    text: &str,
    max_bytes: usize,
) -> io::Result<PathBuf> {
    let path = anr_trace_path(dir, pid, timestamp_ms);
    write_trace_file(&path, text, max_bytes)?;
    Ok(path)
}

/// Identifies why the watchdog fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnrKind {
    MainThreadBlocked,
}

/// What the watchdog reports once the main thread stalls past its timeout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnrEvent {
    pub kind: AnrKind,
    /// How long the main thread went without a heartbeat.
    pub blocked_for: Duration,
    pub timeout: Duration,
}

impl fmt::Display for AnrEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "main thread blocked for {} ms (timeout {} ms)",
            self.blocked_for.as_millis(),
            self.timeout.as_millis()
        )
    }
}

/// Deterministic ANR watchdog state machine.
///
/// The caller drives it with a monotonic clock: the main loop calls
/// [`heartbeat`](AnrWatchdog::heartbeat) after each message it processes, and
/// a supervisor calls [`poll`](AnrWatchdog::poll) periodically. Once the gap
/// exceeds the timeout, `poll` returns one [`AnrEvent`] for that stall episode
/// (further polls stay quiet until the next heartbeat starts a new episode).
#[derive(Clone, Debug)]
pub struct AnrWatchdog {
    timeout: Duration,
    started: Option<Duration>,
    last_heartbeat: Option<Duration>,
    reported: bool,
    anr_count: u32,
}

impl AnrWatchdog {
    pub fn new(timeout: Duration) -> Self {
        AnrWatchdog {
            timeout,
            started: None,
            last_heartbeat: None,
            reported: false,
            anr_count: 0,
        }
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    pub fn is_running(&self) -> bool {
        self.started.is_some()
    }

    pub fn anr_count(&self) -> u32 {
        self.anr_count
    }

    /// Begin monitoring; the first heartbeat is `now`. No-op when already running.
    pub fn start(&mut self, now: Duration) {
        if self.started.is_none() {
            self.started = Some(now);
            self.last_heartbeat = Some(now);
            self.reported = false;
        }
    }

    /// Stop monitoring, keeping the ANR counter.
    pub fn stop(&mut self) {
        self.started = None;
        self.last_heartbeat = None;
        self.reported = false;
    }

    /// Main thread made progress: restart the stall window.
    pub fn heartbeat(&mut self, now: Duration) {
        if self.started.is_some() {
            self.last_heartbeat = Some(now);
            self.reported = false;
        }
    }

    /// Clear the current stall report without moving the heartbeat.
    pub fn reset(&mut self, now: Duration) {
        if self.started.is_some() {
            self.last_heartbeat = Some(now);
            self.reported = false;
        }
    }

    /// Time since the last main-thread heartbeat, or zero when not started.
    pub fn blocked_for(&self, now: Duration) -> Duration {
        match self.last_heartbeat {
            Some(last) => now.saturating_sub(last),
            None => Duration::ZERO,
        }
    }

    /// True while the main thread is past its timeout and not yet reported.
    pub fn is_blocked(&self, now: Duration) -> bool {
        self.started.is_some() && !self.reported && self.blocked_for(now) > self.timeout
    }

    /// Returns an [`AnrEvent`] exactly once per stall episode.
    pub fn poll(&mut self, now: Duration) -> Option<AnrEvent> {
        if self.started.is_none() || self.reported {
            return None;
        }
        let elapsed = self.blocked_for(now);
        if elapsed > self.timeout {
            self.reported = true;
            self.anr_count = self.anr_count.saturating_add(1);
            Some(AnrEvent {
                kind: AnrKind::MainThreadBlocked,
                blocked_for: elapsed,
                timeout: self.timeout,
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(class: &str, method: &str) -> FrameInfo {
        FrameInfo::new(class, method)
    }

    fn limits(max_frames: usize) -> TraceLimits {
        TraceLimits {
            max_frames,
            ..TraceLimits::default()
        }
    }

    #[test]
    fn canonical_class_names() {
        assert_eq!(canonical_class_name("Ljava/lang/Object;"), "java.lang.Object");
        assert_eq!(
            canonical_class_name("Lcom/example/Outer$Inner;"),
            "com.example.Outer$Inner"
        );
        assert_eq!(canonical_class_name("[Lcom/example/Foo;"), "com.example.Foo[]");
        assert_eq!(canonical_class_name("[[I"), "int[][]");
        assert_eq!(canonical_class_name("I"), "int");
        assert_eq!(canonical_class_name("V"), "void");
        assert_eq!(canonical_class_name("com/example/Bar"), "com.example.Bar");
    }

    #[test]
    fn frame_from_method_key() {
        let f = FrameInfo::from_method_key("Lcom/example/Foo;->bar(I)V");
        assert_eq!(f.class, "Lcom/example/Foo;");
        assert_eq!(f.method, "bar");
        assert_eq!(f.class_name(), "com.example.Foo");
        assert_eq!(f.location(), "Unknown Source");
        assert_eq!(
            format_frame(&f),
            "\tat com.example.Foo.bar(Unknown Source)"
        );
    }

    #[test]
    fn frame_locations() {
        let unknown = frame("Lcom/example/Foo;", "a");
        assert_eq!(unknown.describe(), "com.example.Foo.a(Unknown Source)");
        let no_line = frame("Lcom/example/Foo;", "a").with_file("Foo.java");
        assert_eq!(no_line.describe(), "com.example.Foo.a(Foo.java)");
        let with_line = frame("Lcom/example/Foo;", "a").with_file("Foo.java").with_line(42);
        assert_eq!(with_line.describe(), "com.example.Foo.a(Foo.java:42)");
        let non_positive = frame("Lcom/example/Foo;", "a").with_file("Foo.java").with_line(-1);
        assert_eq!(non_positive.describe(), "com.example.Foo.a(Foo.java)");
        let native = frame("Lcom/example/Foo;", "n").with_native();
        assert_eq!(native.describe(), "com.example.Foo.n(Native Method)");
    }

    #[test]
    fn throwable_without_message() {
        let t = ThrowableTrace::new("Lcom/example/Boom;", None)
            .with_frames(vec![frame("Lcom/example/App;", "main")
                .with_file("App.java")
                .with_line(10)]);
        let text = t.format(&TraceLimits::default());
        assert_eq!(
            text,
            "com.example.Boom\n\tat com.example.App.main(App.java:10)\n"
        );
    }

    #[test]
    fn throwable_with_message_and_sanitization() {
        let t = ThrowableTrace::new(
            "Ljava/lang/IllegalStateException;",
            Some("line1\nline2\tbad\u{0007}"),
        );
        let text = t.format(&TraceLimits::default());
        assert_eq!(text, "java.lang.IllegalStateException: line1\\nline2\\tbad?\n");
    }

    #[test]
    fn message_truncation() {
        let long = "x".repeat(200);
        let t = ThrowableTrace::new("Ljava/lang/Exception;", Some(&long));
        let lim = TraceLimits {
            max_message_chars: 16,
            ..TraceLimits::default()
        };
        let text = t.format(&lim);
        assert_eq!(text, format!("java.lang.Exception: {}...\n", "x".repeat(16)));
    }

    #[test]
    fn frame_limit_elides_tail() {
        let frames: Vec<FrameInfo> = (0..10)
            .map(|i| frame("Lcom/example/Foo;", &format!("m{i}")))
            .collect();
        let t = ThrowableTrace::new("Ljava/lang/Exception;", None).with_frames(frames);
        let text = t.format(&limits(3));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "java.lang.Exception");
        assert_eq!(lines[1], "\tat com.example.Foo.m0(Unknown Source)");
        assert_eq!(lines[2], "\tat com.example.Foo.m1(Unknown Source)");
        assert_eq!(lines[3], "\tat com.example.Foo.m2(Unknown Source)");
        assert_eq!(lines[4], "\t... 7 more");
        assert_eq!(lines.len(), 5);
    }

    #[test]
    fn cause_chain_elides_common_frames() {
        let common = vec![
            frame("Lcom/example/A;", "c").with_file("A.java").with_line(3),
            frame("Lcom/example/App;", "main").with_file("App.java").with_line(9),
        ];
        let mut outer_frames = vec![frame("Lcom/example/B;", "b")
            .with_file("B.java")
            .with_line(2)];
        outer_frames.extend(common.clone());
        let mut inner_frames = vec![frame("Lcom/example/A;", "c0")
            .with_file("A.java")
            .with_line(1)];
        inner_frames.extend(common.clone());

        let cause = ThrowableTrace::new("Lcom/example/Root;", Some("root"))
            .with_frames(inner_frames);
        let top = ThrowableTrace::new("Ljava/lang/RuntimeException;", Some("wrap"))
            .with_frames(outer_frames)
            .with_cause(cause);

        let text = top.format(&TraceLimits::default());
        assert_eq!(
            text,
            concat!(
                "java.lang.RuntimeException: wrap\n",
                "\tat com.example.B.b(B.java:2)\n",
                "\tat com.example.A.c(A.java:3)\n",
                "\tat com.example.App.main(App.java:9)\n",
                "Caused by: com.example.Root: root\n",
                "\tat com.example.A.c0(A.java:1)\n",
                "\t... 2 more\n",
            )
        );
    }

    #[test]
    fn cause_chain_without_common_frames() {
        let cause = ThrowableTrace::new("Ljava/io/IOException;", None)
            .with_frames(vec![frame("Lcom/example/Net;", "get")]);
        let top = ThrowableTrace::new("Ljava/lang/RuntimeException;", Some("io"))
            .with_frames(vec![frame("Lcom/example/App;", "run")])
            .with_cause(cause);
        let text = top.format(&TraceLimits::default());
        assert!(text.contains("Caused by: java.io.IOException\n"));
        assert!(text.contains("\tat com.example.Net.get(Unknown Source)\n"));
        assert!(!text.contains("more"));
    }

    #[test]
    fn suppressed_is_nested() {
        let suppressed = ThrowableTrace::new("Ljava/lang/IllegalStateException;", Some("sup"))
            .with_frames(vec![frame("Lcom/example/Foo;", "close")]);
        let top = ThrowableTrace::new("Ljava/lang/RuntimeException;", Some("top"))
            .with_frames(vec![frame("Lcom/example/Foo;", "run")])
            .with_suppressed(suppressed);
        let text = top.format(&TraceLimits::default());
        assert!(text.contains("\tSuppressed: java.lang.IllegalStateException: sup\n"));
        assert!(text.contains("\t\tat com.example.Foo.close(Unknown Source)\n"));
    }

    #[test]
    fn thread_dump_render() {
        let dump = ThreadDump::new(4242, "com.example.app", "2027-01-02 15:56:24")
            .with_thread(
                ThreadTrace::new("main", 1, ThreadState::Blocked)
                    .with_frames(vec![frame("Lcom/example/Foo;", "bar")
                        .with_file("Foo.java")
                        .with_line(7)])
                    .with_lock(HeldLock::new(
                        LockAction::WaitingToLock,
                        "0x0a1b2c",
                        "java.lang.Object",
                    )
                    .held_by(2)),
            )
            .with_thread(
                ThreadTrace::new("worker", 2, ThreadState::Runnable)
                    .with_daemon(true)
                    .with_priority(3)
                    .with_lock(HeldLock::new(
                        LockAction::Locked,
                        "0x0a1b2c",
                        "java.lang.Object",
                    )),
            );
        let text = dump.render(&TraceLimits::default());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "----- pid 4242 at 2027-01-02 15:56:24 -----");
        assert_eq!(lines[1], "Cmd line: com.example.app");
        assert_eq!(lines[2], "\"main\" prio=5 tid=1 Blocked");
        assert_eq!(lines[3], "  | daemon=false state=Blocked");
        assert_eq!(lines[4], "  \tat com.example.Foo.bar(Foo.java:7)");
        assert_eq!(
            lines[5],
            "  - waiting to lock <0x0a1b2c> (a java.lang.Object) held by tid 2"
        );
        assert_eq!(lines[6], "\"worker\" prio=3 tid=2 Runnable");
        assert_eq!(lines[7], "  | daemon=true state=Runnable");
        assert_eq!(lines[8], "  - locked <0x0a1b2c> (a java.lang.Object)");
        assert_eq!(lines[9], "----- end 4242 -----");
        assert!(dump.main_thread_blocked());
        assert_eq!(dump.main_thread().unwrap().tid, 1);
        assert_eq!(dump.thread(2).unwrap().name, "worker");
        assert!(dump.thread(99).is_none());
    }

    #[test]
    fn main_thread_falls_back_to_name() {
        let dump = ThreadDump::new(1, "app", "t")
            .with_thread(ThreadTrace::new("main", 9, ThreadState::Runnable));
        assert_eq!(dump.main_thread().unwrap().tid, 9);
        assert!(!dump.main_thread_blocked());
        assert!(!ThreadDump::new(1, "app", "t").main_thread_blocked());
    }

    #[test]
    fn thread_dump_frame_limit() {
        let frames: Vec<FrameInfo> = (0..5)
            .map(|i| frame("Lcom/example/Foo;", &format!("m{i}")))
            .collect();
        let dump =
            ThreadDump::new(1, "app", "t").with_thread(ThreadTrace::new("main", 1, ThreadState::Runnable).with_frames(frames));
        let text = dump.render(&limits(2));
        assert!(text.contains("\tat com.example.Foo.m1(Unknown Source)\n"));
        assert!(!text.contains("m2"));
        assert!(text.contains("\t... 3 more\n"));
    }

    #[test]
    fn anr_report_render() {
        let dump = ThreadDump::new(77, "com.example.app", "2027-01-02 15:56:24")
            .with_thread(ThreadTrace::new("main", 1, ThreadState::Blocked));
        let report = AnrReport {
            reason: "Input dispatching timed out\nwhile tapping".into(),
            main_blocked_ms: 5000,
            exception: Some(
                ThrowableTrace::new("Lcom/example/Boom;", Some("stuck"))
                    .with_frames(vec![frame("Lcom/example/App;", "onCreate")]),
            ),
            dump,
        };
        let text = report.render(&TraceLimits::default());
        assert!(text.starts_with("ANR in com.example.app (pid 77)\n"));
        assert!(text.contains("Reason: Input dispatching timed out\\nwhile tapping\n"));
        assert!(text.contains("Main thread blocked for: 5000 ms\n"));
        assert!(text.contains("Pending exception:\ncom.example.Boom: stuck\n"));
        assert!(text.contains("----- pid 77 at 2027-01-02 15:56:24 -----\n"));
    }

    #[test]
    fn truncate_trace_short_input_unchanged() {
        assert_eq!(truncate_trace("hello", 100), "hello");
        assert_eq!(truncate_trace("hello", 5), "hello");
    }

    #[test]
    fn truncate_trace_bounds_length() {
        let text = "a".repeat(1000);
        for budget in [0usize, 1, 7, 40, 87, 88, 89, 100, 500, 999] {
            let out = truncate_trace(&text, budget);
            assert!(out.len() <= budget, "budget {budget}: got {}", out.len());
            assert!(out.is_ascii());
        }
        let out = truncate_trace(&text, 200);
        assert!(out.contains("trace truncated:"));
        assert!(out.ends_with("bytes omitted)\n"));
    }

    #[test]
    fn truncate_trace_respects_utf8_boundaries() {
        let text = "é".repeat(300); // two bytes each
        for budget in [10usize, 50, 81, 88, 90, 101, 200, 599] {
            let out = truncate_trace(&text, budget);
            assert!(out.len() <= budget, "budget {budget}: got {}", out.len());
            assert!(std::str::from_utf8(out.as_bytes()).is_ok());
        }
    }

    #[test]
    fn watchdog_basic_stall_episode() {
        let mut wd = AnrWatchdog::new(Duration::from_millis(100));
        wd.start(Duration::from_millis(10));
        assert!(wd.is_running());
        assert!(!wd.is_blocked(Duration::from_millis(50)));
        assert_eq!(wd.poll(Duration::from_millis(50)), None);
        assert_eq!(wd.poll(Duration::from_millis(110)), None); // exactly at timeout: not yet
        let event = wd
            .poll(Duration::from_millis(111))
            .expect("expected ANR event");
        assert_eq!(event.kind, AnrKind::MainThreadBlocked);
        assert_eq!(event.blocked_for, Duration::from_millis(101));
        assert_eq!(event.timeout, Duration::from_millis(100));
        assert_eq!(wd.anr_count(), 1);
        assert!(wd.is_blocked(Duration::from_millis(111)) == false);
        // Same episode: no duplicate event.
        assert_eq!(wd.poll(Duration::from_millis(500)), None);
        assert_eq!(wd.anr_count(), 1);
        assert!(!wd.is_blocked(Duration::from_millis(500)));
    }

    #[test]
    fn watchdog_heartbeat_resets_and_arms_next_episode() {
        let mut wd = AnrWatchdog::new(Duration::from_millis(100));
        wd.start(Duration::from_millis(0));
        assert_eq!(wd.poll(Duration::from_millis(150)), Some(AnrEvent {
            kind: AnrKind::MainThreadBlocked,
            blocked_for: Duration::from_millis(150),
            timeout: Duration::from_millis(100),
        }));
        wd.heartbeat(Duration::from_millis(200));
        assert_eq!(wd.blocked_for(Duration::from_millis(250)), Duration::from_millis(50));
        assert_eq!(wd.poll(Duration::from_millis(250)), None);
        let second = wd.poll(Duration::from_millis(301)).expect("second ANR");
        assert_eq!(second.blocked_for, Duration::from_millis(101));
        assert_eq!(wd.anr_count(), 2);
    }

    #[test]
    fn watchdog_not_started_and_stopped() {
        let mut wd = AnrWatchdog::new(Duration::from_millis(10));
        assert!(!wd.is_running());
        assert_eq!(wd.poll(Duration::from_millis(1000)), None);
        assert!(!wd.is_blocked(Duration::from_millis(1000)));
        assert_eq!(wd.blocked_for(Duration::from_millis(1000)), Duration::ZERO);
        wd.heartbeat(Duration::from_millis(1000)); // ignored before start

        wd.start(Duration::from_millis(0));
        let _ = wd.poll(Duration::from_millis(50));
        assert_eq!(wd.anr_count(), 1);
        wd.stop();
        assert!(!wd.is_running());
        assert_eq!(wd.poll(Duration::from_millis(1000)), None);
        assert_eq!(wd.anr_count(), 1);

        wd.start(Duration::from_millis(2000)); // restart re-arms
        assert_eq!(wd.poll(Duration::from_millis(2001)), None);
        assert!(wd.poll(Duration::from_millis(2101)).is_some());
    }

    #[test]
    fn watchdog_reset_clears_stall() {
        let mut wd = AnrWatchdog::new(Duration::from_millis(100));
        wd.start(Duration::from_millis(0));
        let _ = wd.poll(Duration::from_millis(150));
        wd.reset(Duration::from_millis(160));
        assert_eq!(wd.blocked_for(Duration::from_millis(200)), Duration::from_millis(40));
        assert_eq!(wd.poll(Duration::from_millis(200)), None);
        assert!(wd.poll(Duration::from_millis(261)).is_some());
        assert_eq!(wd.anr_count(), 2);
    }

    #[test]
    fn event_display() {
        let e = AnrEvent {
            kind: AnrKind::MainThreadBlocked,
            blocked_for: Duration::from_millis(5000),
            timeout: Duration::from_millis(4000),
        };
        assert_eq!(e.to_string(), "main thread blocked for 5000 ms (timeout 4000 ms)");
    }

    #[test]
    fn writer_writes_and_truncates() {
        let dir = std::env::temp_dir().join(format!(
            "anr_trace_unit_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(!dir.exists());
        let path = dir.join("nested").join("trace.txt");
        let big = "y".repeat(500);
        let written = write_trace_file(&path, &big, 200).unwrap();
        let data = std::fs::read_to_string(&path).unwrap();
        assert_eq!(data.len(), written);
        assert!(written <= 200);
        assert!(data.contains("trace truncated:"));

        let anr_path = write_anr_trace(&dir, 123, 1700000000123, "short trace", 4096).unwrap();
        assert_eq!(anr_path, dir.join("anr_123_1700000000123.trace"));
        assert_eq!(std::fs::read_to_string(&anr_path).unwrap(), "short trace");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
