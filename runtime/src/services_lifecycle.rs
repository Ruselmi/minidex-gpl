// SPDX-License-Identifier: GPL-3.0-or-later
//! Android service/broadcast/process lifecycle host (ActivityManagerService
//! model).
//!
//! This module is a standalone (`std` only) state machine for the parts of
//! `system_server` an app's components run against:
//!
//! * **Services** — [`LifecycleHost::start_service`],
//!   [`LifecycleHost::start_foreground_service`], [`LifecycleHost::stop_service`],
//!   [`LifecycleHost::stop_self`], [`LifecycleHost::stop_self_result`],
//!   [`LifecycleHost::bind_service`] and [`LifecycleHost::unbind_service`]
//!   maintain a [`ServiceRecord`] per component with Android's `onCreate` →
//!   `onBind`/`onStartCommand` → `onUnbind` → `onDestroy` ordering and
//!   `started` plus bound-connection refcounting. `onBind` is called once per
//!   distinct binding intent (Android's `IntentBindRecord`) while at least one
//!   connection holds that intent, and `onUnbind` fires when the last one goes
//!   away; a service is only destroyed once it is neither started nor bound.
//! * **Broadcasts** — [`LifecycleHost::register_receiver`],
//!   [`LifecycleHost::unregister_receiver`], [`LifecycleHost::send_broadcast`],
//!   [`LifecycleHost::send_ordered_broadcast`],
//!   [`LifecycleHost::send_sticky_broadcast`] and friends deliver intents to
//!   receivers filtered by [`IntentFilter`] in priority order (ties keep
//!   registration order). Ordered broadcasts carry a mutable result
//!   (`result_code`/`result_data`/`result_extras`) and can be aborted by a
//!   receiver; sticky broadcasts are stored per action and returned by later
//!   `register_receiver` calls.
//! * **Main looper** — every app-side callback (`onCreate`, `onStartCommand`,
//!   `onBind`, `onUnbind`, `onDestroy`, `onServiceConnected`, `onReceive`,
//!   final broadcast result) is posted to a FIFO [`MainEvent`] queue and is
//!   only delivered when [`LifecycleHost::pump_main_looper`] runs. Nothing
//!   callback-shaped happens synchronously inside the `start*`/`bind*`/`send*`
//!   calls, mirroring Android's `ActivityThread.H` message queue.
//! * **Processes** — every package gets a [`ProcessRecord`] whose
//!   [`ProcessState`] (importance / oom_adj bucket) is recomputed from its
//!   resumed activity and running services. The Android 8+ background-service
//!   start restriction is enforced by default
//!   ([`HostConfig::enforce_background_start_limit`]).
//! * **ANR / watchdog timers** — a virtual clock
//!   ([`LifecycleHost::advance_time`]) drives the timers Android arms around
//!   service starts, foreground-service promotion, ordered broadcasts and the
//!   main-thread watchdog. Expired timers are recorded as [`AnrRecord`]s and
//!   an `Anr` event ([`AnrKind`]).
//!
//! The host never talks to the VM: it records callbacks as [`Event`]s in
//! delivery order, which the runtime bridge turns into guest method
//! invocations. Everything is deterministic and driven on a virtual clock.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

// ---------------------------------------------------------------------------
// Android constants
// ---------------------------------------------------------------------------

/// `Service.START_STICKY_COMPATIBILITY`.
pub const START_STICKY_COMPATIBILITY: i32 = 0;
/// `Service.START_STICKY`.
pub const START_STICKY: i32 = 1;
/// `Service.START_NOT_STICKY`.
pub const START_NOT_STICKY: i32 = 2;
/// `Service.START_REDELIVER_INTENT`.
pub const START_REDELIVER_INTENT: i32 = 3;

/// `Service.START_FLAG_REDELIVERY`: `onStartCommand` re-delivers a previous intent.
pub const START_FLAG_REDELIVERY: i32 = 1;
/// `Service.START_FLAG_RETRY`: the service failed to start earlier.
pub const START_FLAG_RETRY: i32 = 2;

/// `Context.BIND_AUTO_CREATE`.
pub const BIND_AUTO_CREATE: i32 = 0x0001;
/// `Context.BIND_DEBUG_UNBIND`.
pub const BIND_DEBUG_UNBIND: i32 = 0x0002;
/// `Context.BIND_NOT_FOREGROUND`.
pub const BIND_NOT_FOREGROUND: i32 = 0x0004;
/// `Context.BIND_ABOVE_CLIENT`.
pub const BIND_ABOVE_CLIENT: i32 = 0x0008;
/// `Context.BIND_ALLOW_OOM_MANAGEMENT`.
pub const BIND_ALLOW_OOM_MANAGEMENT: i32 = 0x0010;
/// `Context.BIND_WAIVE_PRIORITY`.
pub const BIND_WAIVE_PRIORITY: i32 = 0x0020;
/// `Context.BIND_IMPORTANT`.
pub const BIND_IMPORTANT: i32 = 0x0040;
/// `Context.BIND_ADJUST_WITH_ACTIVITY`.
pub const BIND_ADJUST_WITH_ACTIVITY: i32 = 0x0080;
/// `Context.BIND_NOT_PERCEPTIBLE`.
pub const BIND_NOT_PERCEPTIBLE: i32 = 0x0100;
/// `Context.BIND_INCLUDE_CAPABILITIES`.
pub const BIND_INCLUDE_CAPABILITIES: i32 = 0x1000;

/// `IntentFilter` priority bounds accepted by `registerReceiver`.
pub const MIN_RECEIVER_PRIORITY: i32 = -1000;
pub const MAX_RECEIVER_PRIORITY: i32 = 1000;

/// `ActivityManagerService.SERVICE_TIMEOUT` (foreground service start).
pub const SERVICE_START_TIMEOUT_MS: u64 = 20_000;
/// `ActivityManagerService.SERVICE_BACKGROUND_TIMEOUT`.
pub const SERVICE_BACKGROUND_TIMEOUT_MS: u64 = 200_000;
/// `ActivityManagerService.BROADCAST_FG_TIMEOUT`.
pub const BROADCAST_TIMEOUT_MS: u64 = 10_000;
/// `ActivityManagerService.BROADCAST_BG_TIMEOUT`.
pub const BROADCAST_BACKGROUND_TIMEOUT_MS: u64 = 60_000;
/// `ActiveServices` timeout for `startForegroundService()` → `startForeground()`.
pub const FOREGROUND_SERVICE_START_TIMEOUT_MS: u64 = 10_000;
/// `Watchdog` DEFAULT_TIMEOUT for the main thread (ms).
pub const WATCHDOG_TIMEOUT_MS: u64 = 60_000;

const MAX_PUMP_EVENTS: usize = 100_000;

// ---------------------------------------------------------------------------
// ComponentName
// ---------------------------------------------------------------------------

/// `android.content.ComponentName`: a package plus a fully qualified class.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentName {
    pub package: String,
    pub class: String,
}

impl ComponentName {
    /// Builds a component name, expanding a leading `.` or a bare class name
    /// against `package` the way `ComponentName(Context, String)` does.
    pub fn new(package: impl Into<String>, class: impl Into<String>) -> ComponentName {
        let package = package.into();
        let class = class.into();
        let class = if let Some(rest) = class.strip_prefix('.') {
            format!("{package}.{rest}")
        } else if !class.contains('.') {
            format!("{package}.{class}")
        } else {
            class
        };
        ComponentName { package, class }
    }

    /// Parses `"pkg/.Cls"`, `"pkg/Cls"` or `"pkg/pkgs.Cls"`.
    pub fn parse(text: &str) -> Option<ComponentName> {
        let (package, class) = text.split_once('/')?;
        if package.is_empty() || class.is_empty() {
            return None;
        }
        Some(ComponentName::new(package, class))
    }

    pub fn short_class(&self) -> String {
        match self.class.strip_prefix(&format!("{}.", self.package)) {
            Some(rest) => format!(".{rest}"),
            None => self.class.clone(),
        }
    }
}

impl fmt::Display for ComponentName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.package, self.class)
    }
}

/// Opaque handle for the binder returned by `Service.onBind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BinderHandle(pub u64);

// ---------------------------------------------------------------------------
// Intents
// ---------------------------------------------------------------------------

/// `Bundle`-like extras value; only the types the host inspects are modelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtraValue {
    Null,
    Bool(bool),
    Int(i32),
    Long(i64),
    String(String),
}

impl ExtraValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            ExtraValue::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            ExtraValue::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            ExtraValue::Bool(v) => Some(*v),
            _ => None,
        }
    }
}

/// `android.content.Intent`, reduced to the fields the lifecycle host routes on.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Intent {
    pub action: Option<String>,
    pub data: Option<String>,
    pub mime_type: Option<String>,
    pub categories: BTreeSet<String>,
    pub component: Option<ComponentName>,
    pub package: Option<String>,
    pub extras: BTreeMap<String, ExtraValue>,
    pub flags: i32,
}

impl Intent {
    pub fn new(action: &str) -> Intent {
        Intent {
            action: Some(action.to_string()),
            ..Intent::default()
        }
    }

    /// An actionless intent, used for explicit component intents.
    pub fn for_component(component: ComponentName) -> Intent {
        Intent {
            component: Some(component),
            ..Intent::default()
        }
    }

    pub fn with_data(mut self, uri: &str) -> Intent {
        self.data = Some(uri.to_string());
        self
    }

    pub fn with_type(mut self, mime: &str) -> Intent {
        self.mime_type = Some(mime.to_string());
        self
    }

    pub fn add_category(mut self, category: &str) -> Intent {
        self.categories.insert(category.to_string());
        self
    }

    pub fn with_component(mut self, component: ComponentName) -> Intent {
        self.component = Some(component);
        self
    }

    pub fn with_package(mut self, package: &str) -> Intent {
        self.package = Some(package.to_string());
        self
    }

    pub fn with_flags(mut self, flags: i32) -> Intent {
        self.flags = flags;
        self
    }

    pub fn put_extra(mut self, key: &str, value: ExtraValue) -> Intent {
        self.extras.insert(key.to_string(), value);
        self
    }

    pub fn get_extra(&self, key: &str) -> Option<&ExtraValue> {
        self.extras.get(key)
    }

    /// `Intent.FilterComparison` key: action, data, type, categories, package
    /// and component are compared; extras and flags are ignored.
    pub fn filter_key(&self) -> IntentKey {
        IntentKey {
            action: self.action.clone(),
            data: self.data.clone(),
            mime_type: self.mime_type.clone(),
            categories: self.categories.iter().cloned().collect(),
            package: self.package.clone(),
            component: self.component.clone(),
        }
    }
}

/// Identity of a binding intent (`Intent.FilterComparison`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IntentKey {
    pub action: Option<String>,
    pub data: Option<String>,
    pub mime_type: Option<String>,
    pub categories: Vec<String>,
    pub package: Option<String>,
    pub component: Option<ComponentName>,
}

fn scheme_of(uri: &str) -> Option<&str> {
    let idx = uri.find(':')?;
    if idx == 0 {
        return None;
    }
    Some(&uri[..idx])
}

fn mime_matches(filter_type: &str, intent_type: &str) -> bool {
    let f = filter_type.to_ascii_lowercase();
    let i = intent_type.to_ascii_lowercase();
    if f == "*/*" || f == i {
        return true;
    }
    if let Some(prefix) = f.strip_suffix("/*") {
        return i
            .split_once('/')
            .map(|(main, _)| main == prefix)
            .unwrap_or(false);
    }
    false
}

/// `android.content.IntentFilter`: the subset used for receiver routing
/// (actions, categories, data schemes, MIME types and priority).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct IntentFilter {
    pub actions: Vec<String>,
    pub categories: Vec<String>,
    pub data_schemes: Vec<String>,
    pub mime_types: Vec<String>,
    pub priority: i32,
}

impl IntentFilter {
    pub fn new(action: &str) -> IntentFilter {
        IntentFilter {
            actions: vec![action.to_string()],
            ..IntentFilter::default()
        }
    }

    pub fn add_action(mut self, action: &str) -> IntentFilter {
        self.actions.push(action.to_string());
        self
    }

    pub fn add_category(mut self, category: &str) -> IntentFilter {
        self.categories.push(category.to_string());
        self
    }

    pub fn add_data_scheme(mut self, scheme: &str) -> IntentFilter {
        self.data_schemes.push(scheme.to_string());
        self
    }

    pub fn add_mime_type(mut self, mime: &str) -> IntentFilter {
        self.mime_types.push(mime.to_string());
        self
    }

    pub fn with_priority(mut self, priority: i32) -> IntentFilter {
        self.priority = priority;
        self
    }

    /// `IntentFilter.match`: action + every intent category + data/type.
    pub fn matches(&self, intent: &Intent) -> bool {
        let Some(action) = intent.action.as_deref() else {
            return false;
        };
        if !self.actions.iter().any(|a| a == action) {
            return false;
        }
        if !intent
            .categories
            .iter()
            .all(|c| self.categories.iter().any(|f| f == c))
        {
            return false;
        }
        let intent_has_data = intent.data.is_some() || intent.mime_type.is_some();
        let filter_has_data = !self.data_schemes.is_empty() || !self.mime_types.is_empty();
        match (intent_has_data, filter_has_data) {
            (false, false) => true,
            (false, true) | (true, false) => false,
            (true, true) => {
                if let Some(uri) = intent.data.as_deref() {
                    let Some(scheme) = scheme_of(uri) else {
                        return false;
                    };
                    if !self
                        .data_schemes
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case(scheme))
                    {
                        return false;
                    }
                } else if !self.data_schemes.is_empty() {
                    return false;
                }
                if let Some(mime) = intent.mime_type.as_deref() {
                    if !self.mime_types.iter().any(|t| mime_matches(t, mime)) {
                        return false;
                    }
                } else if !self.mime_types.is_empty() {
                    return false;
                }
                true
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Service lifecycle types
// ---------------------------------------------------------------------------

/// `Service.onStartCommand` return value (restart policy after process death).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StartResult {
    #[default]
    Sticky,
    NotSticky,
    RedeliverIntent,
    StickyCompatibility,
}

impl StartResult {
    pub fn as_i32(self) -> i32 {
        match self {
            StartResult::StickyCompatibility => START_STICKY_COMPATIBILITY,
            StartResult::Sticky => START_STICKY,
            StartResult::NotSticky => START_NOT_STICKY,
            StartResult::RedeliverIntent => START_REDELIVER_INTENT,
        }
    }

    pub fn from_i32(value: i32) -> Option<StartResult> {
        match value {
            START_STICKY_COMPATIBILITY => Some(StartResult::StickyCompatibility),
            START_STICKY => Some(StartResult::Sticky),
            START_NOT_STICKY => Some(StartResult::NotSticky),
            START_REDELIVER_INTENT => Some(StartResult::RedeliverIntent),
            _ => None,
        }
    }
}

/// AMS-level state of a service instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceState {
    /// The record exists (`onCreate` queued or run) but the service is neither
    /// started nor bound.
    Created,
    /// Started via `startService`/`startForegroundService`, no connections.
    Started,
    /// Has at least one live `bindService` connection, not started.
    Bound,
    /// Started and has at least one live connection.
    StartedAndBound,
    /// The instance was destroyed (`onDestroy` delivered).
    Destroyed,
}

/// What a declared service does when the framework calls into it.
///
/// Parsed from the manifest `<service>` entry in a real system; the host
/// applies the same defaults as Android's `Service` base class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceDeclaration {
    /// Process the service runs in; defaults to the component's package.
    pub process: Option<String>,
    /// Return value of `onStartCommand` (configured by the service).
    pub start_result: StartResult,
    /// `onBind` returns `null` instead of a binder.
    pub bind_returns_null: bool,
}

impl Default for ServiceDeclaration {
    fn default() -> Self {
        ServiceDeclaration {
            process: None,
            start_result: StartResult::Sticky,
            bind_returns_null: false,
        }
    }
}

/// One `bindService` connection to a service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionRecord {
    /// Caller-supplied connection id (identifies the `ServiceConnection`).
    pub id: u64,
    /// Calling package.
    pub caller: String,
    /// Intent passed to `bindService`.
    pub intent: Intent,
    /// `Intent.FilterComparison` key of `intent`.
    pub intent_key: IntentKey,
    /// `Context.BIND_*` flags.
    pub flags: i32,
    /// Binder delivered to `onServiceConnected`, if any.
    pub binder: Option<BinderHandle>,
    /// `onServiceConnected` has been delivered.
    pub connected: bool,
    /// `onNullBinding` was delivered (the service's `onBind` returned null).
    pub null_binding: bool,
}

/// An `IntentBindRecord`: the single `onBind`/`onUnbind` lifetime shared by
/// every connection binding with the same intent key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntentBindRecord {
    pub key: IntentKey,
    /// Representative intent (first one bound with this key).
    pub intent: Intent,
    /// Binder returned by `onBind`; `None` when the service returned null or
    /// before `onBind` ran.
    pub binder: Option<BinderHandle>,
    /// `onBind` has run and `onUnbind` has not been delivered yet.
    pub bound: bool,
    /// Live connections currently holding this intent key.
    pub connections: u32,
}

/// AMS record for one service component ([`ServiceRecord`] in
/// `ActiveServices`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceRecord {
    pub component: ComponentName,
    pub process_name: String,
    pub state: ServiceState,
    /// `startService` has requested the service (and `stopService` has not).
    pub started: bool,
    /// The instance was destroyed; the record is kept for inspection until the
    /// component is started/bound again.
    pub destroyed: bool,
    /// `onCreate` has been delivered.
    pub created: bool,
    /// `onCreate` is already queued on the main looper.
    pub create_scheduled: bool,
    /// Live connections keyed by connection id.
    pub connections: BTreeMap<u64, ConnectionRecord>,
    /// Per-intent binding state (`onBind`/`onUnbind` refcounts).
    pub intent_bindings: Vec<IntentBindRecord>,
    /// Latest generated `startId`.
    pub start_id: i32,
    /// Latest `startId` delivered to `onStartCommand`.
    pub last_start_id: i32,
    /// Intent of the most recent `startService` call.
    pub last_intent: Option<Intent>,
    /// Return value reported by the last `onStartCommand`.
    pub start_result: StartResult,
    /// Service has called `startForeground`.
    pub foreground: bool,
    pub foreground_notification_id: Option<i32>,
    /// `startForegroundService` was called and `startForeground` is still due.
    pub foreground_start_pending: bool,
    /// A service-start or foreground-start timer expired for this service.
    pub anr: bool,
    /// Pending `ServiceStart` timer id.
    pub start_timer: Option<u64>,
    /// Pending `ForegroundServiceStart` timer id.
    pub fg_timer: Option<u64>,
}

impl ServiceRecord {
    fn new(component: ComponentName, process_name: String, start_result: StartResult) -> ServiceRecord {
        ServiceRecord {
            component,
            process_name,
            state: ServiceState::Created,
            started: false,
            destroyed: false,
            created: false,
            create_scheduled: false,
            connections: BTreeMap::new(),
            intent_bindings: Vec::new(),
            start_id: 0,
            last_start_id: 0,
            last_intent: None,
            start_result,
            foreground: false,
            foreground_notification_id: None,
            foreground_start_pending: false,
            anr: false,
            start_timer: None,
            fg_timer: None,
        }
    }

    pub fn refresh_state(&mut self) {
        self.state = if self.destroyed {
            ServiceState::Destroyed
        } else if self.started && !self.connections.is_empty() {
            ServiceState::StartedAndBound
        } else if self.started {
            ServiceState::Started
        } else if !self.connections.is_empty() {
            ServiceState::Bound
        } else {
            ServiceState::Created
        };
    }

    /// Service is alive and reachable (not destroyed).
    pub fn is_running(&self) -> bool {
        self.state != ServiceState::Destroyed && !self.destroyed
    }

    pub fn is_started(&self) -> bool {
        self.started && self.is_running()
    }

    pub fn is_bound(&self) -> bool {
        !self.connections.is_empty() && self.is_running()
    }

    /// Number of live `bindService` connections.
    pub fn connection_count(&self) -> usize {
        self.connections.len()
    }

    pub fn connection(&self, connection_id: u64) -> Option<&ConnectionRecord> {
        self.connections.get(&connection_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartError {
    /// Android 8+ `IllegalStateException`: `startService` from a background app.
    BackgroundStartNotAllowed,
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::BackgroundStartNotAllowed => {
                write!(f, "startService from a background process is not allowed")
            }
        }
    }
}

impl std::error::Error for StartError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindError {
    /// The binding intent has no explicit service component.
    MissingComponent,
    /// A connection with this id is already bound.
    DuplicateConnection,
    /// Service not running and `BIND_AUTO_CREATE` was not requested.
    NotRunning,
    /// No connection with this id is bound.
    UnknownConnection,
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BindError::MissingComponent => write!(f, "bindService intent has no component"),
            BindError::DuplicateConnection => write!(f, "connection id is already bound"),
            BindError::NotRunning => write!(f, "service is not running (no BIND_AUTO_CREATE)"),
            BindError::UnknownConnection => write!(f, "unknown connection id"),
        }
    }
}

impl std::error::Error for BindError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceError {
    /// The service does not exist (never created or already destroyed).
    NotRunning,
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServiceError::NotRunning => write!(f, "service is not running"),
        }
    }
}

impl std::error::Error for ServiceError {}

// ---------------------------------------------------------------------------
// Broadcast types
// ---------------------------------------------------------------------------

/// Values a receiver installs as the ordered-broadcast result.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ResultValues {
    pub code: i32,
    pub data: Option<String>,
    pub extras: BTreeMap<String, ExtraValue>,
}

impl ResultValues {
    pub fn new(code: i32) -> ResultValues {
        ResultValues {
            code,
            ..ResultValues::default()
        }
    }

    pub fn with_data(mut self, data: &str) -> ResultValues {
        self.data = Some(data.to_string());
        self
    }

    pub fn with_extra(mut self, key: &str, value: ExtraValue) -> ResultValues {
        self.extras.insert(key.to_string(), value);
        self
    }
}

/// What the receiver's `onReceive` does to an ordered broadcast. Represents
/// calls the guest makes (`setResultCode`, `setResultData`, `setResultExtras`,
/// `abortBroadcast`); ignored for unordered broadcasts.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum ReceiverBehavior {
    #[default]
    Continue,
    SetResult(ResultValues),
    Abort,
    SetResultAndAbort(ResultValues),
}

/// A registered broadcast receiver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiverRecord {
    pub id: u64,
    /// Registering package.
    pub caller: String,
    pub filter: IntentFilter,
    /// Delivery priority (`IntentFilter.getPriority()`, -1000..=1000).
    pub priority: i32,
    pub behavior: ReceiverBehavior,
}

impl ReceiverRecord {
    fn matches(&self, intent: &Intent) -> bool {
        if let Some(pkg) = intent.package.as_deref() {
            if self.caller != pkg {
                return false;
            }
        }
        self.filter.matches(intent)
    }
}

/// Result of `registerReceiver`: the new receiver id plus the matching sticky
/// intent Android returns from the same call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisterOutcome {
    pub receiver_id: u64,
    pub sticky: Option<Intent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiverError {
    /// Priority outside `IntentFilter`'s -1000..=1000 range.
    PriorityOutOfRange(i32),
    UnknownReceiver(u64),
}

impl fmt::Display for ReceiverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReceiverError::PriorityOutOfRange(p) => {
                write!(f, "receiver priority {p} outside -1000..=1000")
            }
            ReceiverError::UnknownReceiver(id) => write!(f, "unknown receiver id {id}"),
        }
    }
}

impl std::error::Error for ReceiverError {}

/// Initial result / final-receiver options for an ordered broadcast.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct BroadcastOptions {
    pub result_code: i32,
    pub result_data: Option<String>,
    pub result_extras: BTreeMap<String, ExtraValue>,
    /// Id delivered the final result after the last receiver (`resultReceiver`
    /// argument of `sendOrderedBroadcast`).
    pub result_receiver: Option<u64>,
    /// Overrides `HostConfig::broadcast_timeout_ms` for this broadcast.
    pub timeout_ms: Option<u64>,
}

/// State of one broadcast dispatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroadcastRecord {
    pub id: u64,
    pub intent: Intent,
    /// Ordered dispatch (result + abort semantics apply).
    pub ordered: bool,
    /// Sent via `sendStickyBroadcast`.
    pub sticky: bool,
    pub result_code: i32,
    pub result_data: Option<String>,
    pub result_extras: BTreeMap<String, ExtraValue>,
    pub aborted: bool,
    /// Receiver ids snapshotted at send time, in delivery order.
    pub receiver_ids: Vec<u64>,
    /// Receivers that actually ran `onReceive`.
    pub delivered: Vec<u64>,
    pub finished: bool,
    pub timed_out: bool,
    pub sent_at_ms: u64,
    pub result_receiver: Option<u64>,
    pub timer: Option<u64>,
}

/// A `sendStickyBroadcast` entry, keyed by action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickyBroadcast {
    pub action: String,
    pub intent: Intent,
    pub stored_at_ms: u64,
    pub sequence: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BroadcastError {
    /// `sendStickyBroadcast` without an action (Android throws).
    StickyRequiresAction,
}

impl fmt::Display for BroadcastError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BroadcastError::StickyRequiresAction => {
                write!(f, "sticky broadcast requires an action")
            }
        }
    }
}

impl std::error::Error for BroadcastError {}

// ---------------------------------------------------------------------------
// Processes
// ---------------------------------------------------------------------------

/// Coarse `ActivityManager.RunningAppProcessInfo.importance` bucket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessState {
    Foreground,
    ForegroundService,
    Service,
    Background,
    Cached,
}

impl ProcessState {
    /// `IMPORTANCE_*` value reported to `ActivityManager`.
    pub fn importance(self) -> i32 {
        match self {
            ProcessState::Foreground => 100,
            ProcessState::ForegroundService => 125,
            ProcessState::Service => 300,
            ProcessState::Background => 400,
            ProcessState::Cached => 400,
        }
    }

    /// `ProcessList.*_ADJ` value used by lmkd.
    pub fn oom_adj(self) -> i32 {
        match self {
            ProcessState::Foreground => 0,
            ProcessState::ForegroundService => 200,
            ProcessState::Service => 500,
            ProcessState::Background => 700,
            ProcessState::Cached => 900,
        }
    }
}

/// `ProcessRecord`: one app process tracked by the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessRecord {
    pub pid: i32,
    pub name: String,
    pub package: String,
    pub state: ProcessState,
    /// An activity of this process is resumed.
    pub foreground_activity: bool,
    /// The process has been in the foreground at least once.
    pub ever_foregrounded: bool,
    /// Service components that live in this process.
    pub services: BTreeSet<ComponentName>,
    /// An ANR is outstanding for this process.
    pub anr: bool,
    pub alive: bool,
}

// ---------------------------------------------------------------------------
// Timers, ANR records, events and the main looper
// ---------------------------------------------------------------------------

/// Timers the host keeps on the virtual clock.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TimerKind {
    /// `onStartCommand` was not delivered before `SERVICE_TIMEOUT`.
    ServiceStart { component: ComponentName },
    /// `startForegroundService()` did not call `startForeground()` in time.
    ForegroundServiceStart { component: ComponentName },
    /// An ordered broadcast did not finish within the broadcast timeout.
    Broadcast { broadcast_id: u64 },
}

/// A pending timer as exposed for inspection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTimer {
    pub kind: TimerKind,
    pub deadline_ms: u64,
    pub id: u64,
}

/// Why the host raised an ANR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnrKind {
    ServiceStartTimeout,
    ForegroundServiceTimeout,
    BroadcastTimeout,
    WatchdogTimeout,
}

/// One ANR raised when a timer expired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnrRecord {
    pub kind: AnrKind,
    /// Component or broadcast action the timer was attached to.
    pub target: String,
    pub process: Option<String>,
    pub deadline_ms: u64,
    pub fired_at_ms: u64,
}

/// Every app-visible callback the host delivered, in execution order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    ServiceOnCreate {
        component: ComponentName,
    },
    ServiceOnStartCommand {
        component: ComponentName,
        intent: Option<Intent>,
        flags: i32,
        start_id: i32,
        result: StartResult,
    },
    ServiceOnBind {
        component: ComponentName,
        intent: Intent,
        binder: Option<BinderHandle>,
    },
    ServiceOnUnbind {
        component: ComponentName,
        intent: Intent,
    },
    ServiceOnDestroy {
        component: ComponentName,
    },
    ServiceStartedForeground {
        component: ComponentName,
        notification_id: i32,
    },
    ServiceStoppedForeground {
        component: ComponentName,
        remove_notification: bool,
    },
    ConnectionOnServiceConnected {
        connection_id: u64,
        component: ComponentName,
        binder: BinderHandle,
    },
    ConnectionOnNullBinding {
        connection_id: u64,
        component: ComponentName,
    },
    ConnectionOnServiceDisconnected {
        connection_id: u64,
        component: ComponentName,
    },
    ReceiverOnReceive {
        broadcast_id: u64,
        receiver_id: u64,
        caller: String,
        intent: Intent,
        ordered: bool,
        /// Result code as seen on entry to `onReceive`.
        result_code: i32,
        /// Result data as seen on entry to `onReceive`.
        result_data: Option<String>,
    },
    BroadcastFinished {
        broadcast_id: u64,
        action: Option<String>,
        result_code: i32,
        result_data: Option<String>,
        result_extras: BTreeMap<String, ExtraValue>,
        aborted: bool,
    },
    BroadcastResultDelivered {
        broadcast_id: u64,
        receiver_id: u64,
        result_code: i32,
        result_data: Option<String>,
        result_extras: BTreeMap<String, ExtraValue>,
        aborted: bool,
    },
    ProcessStateChanged {
        process: String,
        pid: i32,
        from: ProcessState,
        to: ProcessState,
        importance: i32,
        oom_adj: i32,
    },
    ProcessDied {
        process: String,
        pid: i32,
        reason: String,
    },
    Anr(AnrRecord),
}

/// Work queued on the app's main looper (`ActivityThread.H` message model).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MainEvent {
    CreateService {
        component: ComponentName,
    },
    StartCommand {
        component: ComponentName,
        intent: Option<Intent>,
        flags: i32,
        start_id: i32,
    },
    BindService {
        component: ComponentName,
        connection_id: u64,
    },
    UnbindIntent {
        component: ComponentName,
        key: IntentKey,
    },
    DestroyService {
        component: ComponentName,
    },
    DeliverBroadcast {
        broadcast_id: u64,
        receiver_id: u64,
    },
    FinishBroadcast {
        broadcast_id: u64,
    },
}

impl MainEvent {
    fn target_component(&self) -> Option<&ComponentName> {
        match self {
            MainEvent::CreateService { component }
            | MainEvent::StartCommand { component, .. }
            | MainEvent::BindService { component, .. }
            | MainEvent::UnbindIntent { component, .. }
            | MainEvent::DestroyService { component } => Some(component),
            MainEvent::DeliverBroadcast { .. } | MainEvent::FinishBroadcast { .. } => None,
        }
    }

    /// Short human-readable description (debugging / logs).
    pub fn describe(&self) -> String {
        match self {
            MainEvent::CreateService { component } => format!("create {component}"),
            MainEvent::StartCommand {
                component,
                start_id,
                ..
            } => format!("start-command {component} #{start_id}"),
            MainEvent::BindService {
                component,
                connection_id,
            } => format!("bind {component} conn={connection_id}"),
            MainEvent::UnbindIntent { component, .. } => format!("unbind-intent {component}"),
            MainEvent::DestroyService { component } => format!("destroy {component}"),
            MainEvent::DeliverBroadcast {
                broadcast_id,
                receiver_id,
            } => format!("deliver broadcast={broadcast_id} receiver={receiver_id}"),
            MainEvent::FinishBroadcast { broadcast_id } => {
                format!("finish-broadcast {broadcast_id}")
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Host configuration
// ---------------------------------------------------------------------------

/// Timeouts and policy toggles for [`LifecycleHost`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostConfig {
    pub service_start_timeout_ms: u64,
    pub broadcast_timeout_ms: u64,
    pub foreground_service_timeout_ms: u64,
    pub watchdog_timeout_ms: u64,
    /// Enforce Android 8+'s `IllegalStateException` for `startService` called
    /// from a background process. `startForegroundService` is always allowed.
    pub enforce_background_start_limit: bool,
}

impl Default for HostConfig {
    fn default() -> Self {
        HostConfig {
            service_start_timeout_ms: SERVICE_START_TIMEOUT_MS,
            broadcast_timeout_ms: BROADCAST_TIMEOUT_MS,
            foreground_service_timeout_ms: FOREGROUND_SERVICE_START_TIMEOUT_MS,
            watchdog_timeout_ms: WATCHDOG_TIMEOUT_MS,
            enforce_background_start_limit: true,
        }
    }
}

fn apply_result_values(
    result_code: &mut i32,
    result_data: &mut Option<String>,
    result_extras: &mut BTreeMap<String, ExtraValue>,
    values: ResultValues,
) {
    *result_code = values.code;
    if values.data.is_some() {
        *result_data = values.data;
    }
    for (key, value) in values.extras {
        result_extras.insert(key, value);
    }
}

// ---------------------------------------------------------------------------
// The host
// ---------------------------------------------------------------------------

/// Service/broadcast/process lifecycle host (`system_server` model).
#[derive(Clone, Debug)]
pub struct LifecycleHost {
    config: HostConfig,
    now_ms: u64,
    next_binder: u64,
    next_broadcast_id: u64,
    next_receiver_id: u64,
    next_timer_id: u64,
    next_sticky_seq: u64,
    next_pid: i32,
    services: BTreeMap<ComponentName, ServiceRecord>,
    declarations: BTreeMap<ComponentName, ServiceDeclaration>,
    broadcasts: BTreeMap<u64, BroadcastRecord>,
    receivers: BTreeMap<u64, ReceiverRecord>,
    sticky: Vec<StickyBroadcast>,
    processes: BTreeMap<String, ProcessRecord>,
    main_queue: VecDeque<MainEvent>,
    timers: BTreeMap<(u64, u64), TimerKind>,
    watchdog_deadline: Option<u64>,
    anrs: Vec<AnrRecord>,
    events: Vec<Event>,
}

impl Default for LifecycleHost {
    fn default() -> Self {
        LifecycleHost::new()
    }
}

impl LifecycleHost {
    pub fn new() -> LifecycleHost {
        LifecycleHost::with_config(HostConfig::default())
    }

    pub fn with_config(config: HostConfig) -> LifecycleHost {
        LifecycleHost {
            config,
            now_ms: 0,
            next_binder: 0,
            next_broadcast_id: 0,
            next_receiver_id: 0,
            next_timer_id: 0,
            next_sticky_seq: 0,
            next_pid: 1000,
            services: BTreeMap::new(),
            declarations: BTreeMap::new(),
            broadcasts: BTreeMap::new(),
            receivers: BTreeMap::new(),
            sticky: Vec::new(),
            processes: BTreeMap::new(),
            main_queue: VecDeque::new(),
            timers: BTreeMap::new(),
            watchdog_deadline: None,
            anrs: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn config(&self) -> &HostConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut HostConfig {
        &mut self.config
    }

    /// Virtual clock in milliseconds.
    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    // -- inspection ------------------------------------------------------

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn clear_events(&mut self) {
        self.events.clear();
    }

    pub fn service(&self, component: &ComponentName) -> Option<&ServiceRecord> {
        self.services.get(component)
    }

    pub fn services(&self) -> impl Iterator<Item = &ServiceRecord> {
        self.services.values()
    }

    /// Finds a bound connection by id anywhere in the host.
    pub fn connection(&self, connection_id: u64) -> Option<&ConnectionRecord> {
        self.services
            .values()
            .find_map(|rec| rec.connections.get(&connection_id))
    }

    pub fn broadcast(&self, broadcast_id: u64) -> Option<&BroadcastRecord> {
        self.broadcasts.get(&broadcast_id)
    }

    pub fn receiver(&self, receiver_id: u64) -> Option<&ReceiverRecord> {
        self.receivers.get(&receiver_id)
    }

    pub fn receivers(&self) -> impl Iterator<Item = &ReceiverRecord> {
        self.receivers.values()
    }

    pub fn sticky_broadcasts(&self) -> &[StickyBroadcast] {
        &self.sticky
    }

    /// Latest sticky intent for `action`.
    pub fn sticky_broadcast(&self, action: &str) -> Option<&Intent> {
        self.sticky
            .iter()
            .rev()
            .find(|s| s.action == action)
            .map(|s| &s.intent)
    }

    pub fn process(&self, name: &str) -> Option<&ProcessRecord> {
        self.processes.get(name)
    }

    pub fn processes(&self) -> impl Iterator<Item = &ProcessRecord> {
        self.processes.values()
    }

    pub fn anrs(&self) -> &[AnrRecord] {
        &self.anrs
    }

    pub fn last_anr(&self) -> Option<&AnrRecord> {
        self.anrs.last()
    }

    /// Pending timers sorted by deadline.
    pub fn pending_timers(&self) -> Vec<PendingTimer> {
        let mut out: Vec<PendingTimer> = self
            .timers
            .iter()
            .map(|((deadline_ms, id), kind)| PendingTimer {
                kind: kind.clone(),
                deadline_ms: *deadline_ms,
                id: *id,
            })
            .collect();
        out.sort_by_key(|t| (t.deadline_ms, t.id));
        out
    }

    /// Deadline of the main-thread watchdog, if the looper has pending work.
    pub fn watchdog_deadline_ms(&self) -> Option<u64> {
        self.watchdog_deadline
    }

    pub fn main_looper_depth(&self) -> usize {
        self.main_queue.len()
    }

    pub fn main_looper_idle(&self) -> bool {
        self.main_queue.is_empty()
    }

    /// Snapshot of queued main-looper work in execution order.
    pub fn pending_main_events(&self) -> Vec<MainEvent> {
        self.main_queue.iter().cloned().collect()
    }

    // -- declarations ----------------------------------------------------

    /// Registers a service's behaviour (like parsing a manifest `<service>`).
    /// Applies to services created afterwards and updates the start result of
    /// an existing record.
    pub fn declare_service(&mut self, component: &ComponentName, declaration: ServiceDeclaration) {
        if let Some(rec) = self.services.get_mut(component) {
            rec.start_result = declaration.start_result;
            if let Some(process) = &declaration.process {
                rec.process_name = process.clone();
            }
        }
        self.declarations.insert(component.clone(), declaration);
    }

    fn declaration(&self, component: &ComponentName) -> ServiceDeclaration {
        self.declarations.get(component).cloned().unwrap_or_default()
    }

    fn service_process_name(&self, component: &ComponentName) -> String {
        self.declarations
            .get(component)
            .and_then(|d| d.process.clone())
            .unwrap_or_else(|| component.package.clone())
    }

    fn service_bind_returns_null(&self, component: &ComponentName) -> bool {
        self.declarations
            .get(component)
            .map(|d| d.bind_returns_null)
            .unwrap_or(false)
    }

    // -- main looper -----------------------------------------------------

    fn push_main(&mut self, event: MainEvent) {
        if self.main_queue.is_empty() {
            self.watchdog_deadline = Some(self.now_ms.saturating_add(self.config.watchdog_timeout_ms));
        }
        self.main_queue.push_back(event);
    }

    fn push_event(&mut self, event: Event) {
        self.events.push(event);
    }

    /// Runs queued main-looper work until the queue is empty. Returns the
    /// number of queue items executed.
    pub fn pump_main_looper(&mut self) -> usize {
        let mut processed = 0usize;
        while let Some(event) = self.main_queue.pop_front() {
            if self.main_queue.is_empty() {
                self.watchdog_deadline = None;
            }
            self.execute_main_event(event);
            processed += 1;
            if processed >= MAX_PUMP_EVENTS {
                break;
            }
        }
        if self.main_queue.is_empty() {
            self.watchdog_deadline = None;
        }
        processed
    }

    /// Executes one queued main-looper item.
    pub fn pump_main_looper_step(&mut self) -> Option<MainEvent> {
        let event = self.main_queue.pop_front()?;
        if self.main_queue.is_empty() {
            self.watchdog_deadline = None;
        }
        self.execute_main_event(event.clone());
        Some(event)
    }

    fn execute_main_event(&mut self, event: MainEvent) {
        match event {
            MainEvent::CreateService { component } => self.run_create_service(component),
            MainEvent::StartCommand {
                component,
                intent,
                flags,
                start_id,
            } => self.run_start_command(component, intent, flags, start_id),
            MainEvent::BindService {
                component,
                connection_id,
            } => self.run_bind_service(component, connection_id),
            MainEvent::UnbindIntent { component, key } => self.run_unbind_intent(component, key),
            MainEvent::DestroyService { component } => self.run_destroy_service(component),
            MainEvent::DeliverBroadcast {
                broadcast_id,
                receiver_id,
            } => self.run_deliver_broadcast(broadcast_id, receiver_id),
            MainEvent::FinishBroadcast { broadcast_id } => self.run_finish_broadcast(broadcast_id),
        }
    }

    fn run_create_service(&mut self, component: ComponentName) {
        let mut emit = false;
        if let Some(rec) = self.services.get_mut(&component) {
            if rec.destroyed {
                rec.create_scheduled = false;
                return;
            }
            if !rec.created {
                rec.created = true;
                rec.create_scheduled = false;
                rec.refresh_state();
                emit = true;
            } else {
                rec.create_scheduled = false;
            }
        }
        if emit {
            self.push_event(Event::ServiceOnCreate { component });
        }
    }

    fn run_start_command(
        &mut self,
        component: ComponentName,
        intent: Option<Intent>,
        flags: i32,
        start_id: i32,
    ) {
        let mut timer = None;
        let mut result = StartResult::Sticky;
        let mut skip = true;
        let declared_result = self.declaration(&component).start_result;
        if let Some(rec) = self.services.get_mut(&component) {
            if !rec.destroyed {
                skip = false;
                rec.last_start_id = start_id;
                rec.start_result = declared_result;
                result = rec.start_result;
                timer = rec.start_timer.take();
            }
        }
        if skip {
            return;
        }
        if let Some(id) = timer {
            self.cancel_timer(id);
        }
        self.push_event(Event::ServiceOnStartCommand {
            component,
            intent,
            flags,
            start_id,
            result,
        });
    }

    fn run_bind_service(&mut self, component: ComponentName, connection_id: u64) {
        let returns_null = self.service_bind_returns_null(&component);
        let fresh_binder = if returns_null {
            None
        } else {
            self.next_binder += 1;
            Some(BinderHandle(self.next_binder))
        };
        let Some(rec) = self.services.get_mut(&component) else {
            return;
        };
        if rec.destroyed {
            return;
        }
        let Some(conn) = rec.connections.get(&connection_id) else {
            return;
        };
        if conn.connected || conn.null_binding {
            return;
        }
        let key = conn.intent_key.clone();
        let intent = conn.intent.clone();
        let binding_index = match rec.intent_bindings.iter().position(|b| b.key == key) {
            Some(index) => index,
            None => {
                let live = rec
                    .connections
                    .values()
                    .filter(|c| c.intent_key == key)
                    .count() as u32;
                rec.intent_bindings.push(IntentBindRecord {
                    key,
                    intent: intent.clone(),
                    binder: None,
                    bound: false,
                    connections: live,
                });
                rec.intent_bindings.len() - 1
            }
        };
        let mut bind_event = None;
        if !rec.intent_bindings[binding_index].bound {
            rec.intent_bindings[binding_index].bound = true;
            rec.intent_bindings[binding_index].binder = fresh_binder;
            bind_event = Some(Event::ServiceOnBind {
                component: component.clone(),
                intent: intent.clone(),
                binder: fresh_binder,
            });
        }
        let binder = rec.intent_bindings[binding_index].binder;
        let mut connect_event = None;
        if let Some(conn) = rec.connections.get_mut(&connection_id) {
            match binder {
                Some(handle) => {
                    conn.connected = true;
                    conn.null_binding = false;
                    conn.binder = Some(handle);
                    connect_event = Some(Event::ConnectionOnServiceConnected {
                        connection_id,
                        component: component.clone(),
                        binder: handle,
                    });
                }
                None => {
                    conn.connected = false;
                    conn.null_binding = true;
                    conn.binder = None;
                    connect_event = Some(Event::ConnectionOnNullBinding {
                        connection_id,
                        component: component.clone(),
                    });
                }
            }
        }
        if let Some(event) = bind_event {
            self.push_event(event);
        }
        if let Some(event) = connect_event {
            self.push_event(event);
        }
    }

    fn run_unbind_intent(&mut self, component: ComponentName, key: IntentKey) {
        let Some(rec) = self.services.get_mut(&component) else {
            return;
        };
        let Some(index) = rec.intent_bindings.iter().position(|b| b.key == key) else {
            return;
        };
        let binding = &mut rec.intent_bindings[index];
        if binding.connections > 0 {
            return;
        }
        if binding.bound {
            binding.bound = false;
            binding.binder = None;
            let intent = binding.intent.clone();
            rec.intent_bindings.remove(index);
            self.push_event(Event::ServiceOnUnbind { component, intent });
        } else {
            rec.intent_bindings.remove(index);
        }
    }

    fn run_destroy_service(&mut self, component: ComponentName) {
        let Some(rec) = self.services.get(&component) else {
            return;
        };
        if rec.destroyed || rec.started || !rec.connections.is_empty() {
            return;
        }
        let process_name = rec.process_name.clone();
        self.cancel_component_timers(&component);
        if let Some(rec) = self.services.get_mut(&component) {
            rec.created = false;
            rec.create_scheduled = false;
            rec.destroyed = true;
            rec.foreground = false;
            rec.foreground_notification_id = None;
            rec.foreground_start_pending = false;
            rec.anr = false;
            rec.intent_bindings.clear();
            rec.refresh_state();
        }
        self.push_event(Event::ServiceOnDestroy { component: component.clone() });
        if let Some(process) = self.processes.get_mut(&process_name) {
            process.services.remove(&component);
        }
        self.recompute_process(&process_name);
    }

    fn run_deliver_broadcast(&mut self, broadcast_id: u64, receiver_id: u64) {
        let Some(broadcast) = self.broadcasts.get(&broadcast_id) else {
            return;
        };
        if broadcast.finished {
            return;
        }
        if broadcast.ordered && broadcast.aborted {
            return;
        }
        let ordered = broadcast.ordered;
        let entry_code = broadcast.result_code;
        let entry_data = broadcast.result_data.clone();
        let Some(receiver) = self.receivers.get(&receiver_id).cloned() else {
            return;
        };
        let intent = broadcast.intent.clone();
        if let Some(broadcast) = self.broadcasts.get_mut(&broadcast_id) {
            broadcast.delivered.push(receiver_id);
        }
        self.push_event(Event::ReceiverOnReceive {
            broadcast_id,
            receiver_id,
            caller: receiver.caller.clone(),
            intent,
            ordered,
            result_code: entry_code,
            result_data: entry_data,
        });
        if !ordered {
            return;
        }
        let mut abort = false;
        let mut values = None;
        match receiver.behavior {
            ReceiverBehavior::Continue => {}
            ReceiverBehavior::SetResult(v) => values = Some(v),
            ReceiverBehavior::Abort => abort = true,
            ReceiverBehavior::SetResultAndAbort(v) => {
                values = Some(v);
                abort = true;
            }
        }
        if let Some(broadcast) = self.broadcasts.get_mut(&broadcast_id) {
            if let Some(values) = values {
                apply_result_values(
                    &mut broadcast.result_code,
                    &mut broadcast.result_data,
                    &mut broadcast.result_extras,
                    values,
                );
            }
            if abort {
                broadcast.aborted = true;
            }
        }
    }

    fn run_finish_broadcast(&mut self, broadcast_id: u64) {
        let Some(broadcast) = self.broadcasts.get(&broadcast_id) else {
            return;
        };
        if broadcast.finished {
            return;
        }
        let timer = broadcast.timer;
        let finished = Event::BroadcastFinished {
            broadcast_id,
            action: broadcast.intent.action.clone(),
            result_code: broadcast.result_code,
            result_data: broadcast.result_data.clone(),
            result_extras: broadcast.result_extras.clone(),
            aborted: broadcast.aborted,
        };
        let result_event = broadcast.result_receiver.map(|receiver_id| Event::BroadcastResultDelivered {
            broadcast_id,
            receiver_id,
            result_code: broadcast.result_code,
            result_data: broadcast.result_data.clone(),
            result_extras: broadcast.result_extras.clone(),
            aborted: broadcast.aborted,
        });
        if let Some(broadcast) = self.broadcasts.get_mut(&broadcast_id) {
            broadcast.finished = true;
            broadcast.timer = None;
        }
        if let Some(id) = timer {
            self.cancel_timer(id);
        }
        self.push_event(finished);
        if let Some(event) = result_event {
            self.push_event(event);
        }
    }

    // -- services --------------------------------------------------------

    fn start_service_inner(
        &mut self,
        component: &ComponentName,
        intent: Option<Intent>,
        foreground_service: bool,
    ) {
        let process_name = self.service_process_name(component);
        self.ensure_process(&component.package);
        self.ensure_process(&process_name);

        let fresh = match self.services.get(component) {
            None => true,
            Some(rec) => rec.destroyed || rec.state == ServiceState::Destroyed,
        };
        if fresh {
            let declaration = self.declaration(component);
            let mut rec = ServiceRecord::new(component.clone(), process_name.clone(), declaration.start_result);
            rec.create_scheduled = true;
            self.services.insert(component.clone(), rec);
            self.push_main(MainEvent::CreateService {
                component: component.clone(),
            });
        } else {
            let need_create = {
                let rec = self.services.get_mut(component).unwrap();
                if !rec.created && !rec.create_scheduled {
                    rec.create_scheduled = true;
                    true
                } else {
                    false
                }
            };
            if need_create {
                self.push_main(MainEvent::CreateService {
                    component: component.clone(),
                });
            }
        }

        let old_start = self.services.get_mut(component).unwrap().start_timer.take();
        if let Some(id) = old_start {
            self.cancel_timer(id);
        }
        if foreground_service {
            let old_fg = self.services.get_mut(component).unwrap().fg_timer.take();
            if let Some(id) = old_fg {
                self.cancel_timer(id);
            }
        }

        let start_id = {
            let rec = self.services.get_mut(component).unwrap();
            rec.started = true;
            rec.start_id += 1;
            rec.last_intent = intent.clone();
            if foreground_service {
                rec.foreground_start_pending = true;
            }
            rec.refresh_state();
            rec.start_id
        };

        self.push_main(MainEvent::StartCommand {
            component: component.clone(),
            intent,
            flags: 0,
            start_id,
        });
        let deadline = self.now_ms.saturating_add(self.config.service_start_timeout_ms);
        let timer_id = self.arm_timer(
            TimerKind::ServiceStart {
                component: component.clone(),
            },
            deadline,
        );
        self.services.get_mut(component).unwrap().start_timer = Some(timer_id);

        if foreground_service {
            let deadline = self
                .now_ms
                .saturating_add(self.config.foreground_service_timeout_ms);
            let timer_id = self.arm_timer(
                TimerKind::ForegroundServiceStart {
                    component: component.clone(),
                },
                deadline,
            );
            self.services.get_mut(component).unwrap().fg_timer = Some(timer_id);
        }

        if let Some(process) = self.processes.get_mut(&process_name) {
            process.services.insert(component.clone());
        }
        self.recompute_process(&process_name);
    }

    /// `Context.startService(Intent)` / `startService(Intent)` on a resolved
    /// component. Returns the component like `Context.startService` does; the
    /// `onCreate`/`onStartCommand` callbacks arrive after
    /// [`LifecycleHost::pump_main_looper`].
    pub fn start_service(
        &mut self,
        component: &ComponentName,
        intent: Option<Intent>,
    ) -> Result<ComponentName, StartError> {
        let caller = self.ensure_process(&component.package);
        if self.config.enforce_background_start_limit && !self.process_allows_start(&caller) {
            return Err(StartError::BackgroundStartNotAllowed);
        }
        self.start_service_inner(component, intent, false);
        Ok(component.clone())
    }

    /// `Context.startForegroundService(Intent)`: allowed from the background,
    /// but the service must call [`LifecycleHost::start_foreground`] before
    /// the foreground-service timeout expires.
    pub fn start_foreground_service(
        &mut self,
        component: &ComponentName,
        intent: Option<Intent>,
    ) -> ComponentName {
        self.start_service_inner(component, intent, true);
        component.clone()
    }

    /// `Context.stopService(Intent)` / `stopService(Intent)`: returns `true`
    /// when the service was started. A bound service stays alive (state
    /// `Bound`) until its last connection is removed.
    pub fn stop_service(&mut self, component: &ComponentName) -> bool {
        self.stop_service_inner(component)
    }

    /// `Service.stopSelf()`: stops the service regardless of pending start ids.
    pub fn stop_self(&mut self, component: &ComponentName) -> bool {
        self.stop_service_inner(component)
    }

    /// `Service.stopSelfResult(int startId)`: stops only when `start_id` is the
    /// latest start id requested and delivered. Returns `true` when the
    /// service was stopped as a result of this call.
    pub fn stop_self_result(&mut self, component: &ComponentName, start_id: i32) -> bool {
        let Some(rec) = self.services.get(component) else {
            return false;
        };
        if !rec.is_running() || !rec.started {
            return false;
        }
        if rec.start_id != start_id || rec.last_start_id != start_id {
            return false;
        }
        self.stop_service_inner(component)
    }

    fn stop_service_inner(&mut self, component: &ComponentName) -> bool {
        let Some(rec) = self.services.get_mut(component) else {
            return false;
        };
        if rec.destroyed || !rec.started {
            return false;
        }
        rec.started = false;
        let start_timer = rec.start_timer.take();
        let fg_timer = rec.fg_timer.take();
        rec.foreground_start_pending = false;
        rec.refresh_state();
        let should_destroy = rec.connections.is_empty();
        let process_name = rec.process_name.clone();
        if let Some(id) = start_timer {
            self.cancel_timer(id);
        }
        if let Some(id) = fg_timer {
            self.cancel_timer(id);
        }
        if should_destroy {
            self.push_main(MainEvent::DestroyService {
                component: component.clone(),
            });
        }
        self.recompute_process(&process_name);
        true
    }

    /// `Service.startForeground(int id, Notification)`. Cancels the
    /// foreground-service start timer.
    pub fn start_foreground(
        &mut self,
        component: &ComponentName,
        notification_id: i32,
    ) -> Result<(), ServiceError> {
        let Some(rec) = self.services.get_mut(component) else {
            return Err(ServiceError::NotRunning);
        };
        if rec.destroyed {
            return Err(ServiceError::NotRunning);
        }
        rec.foreground = true;
        rec.foreground_notification_id = Some(notification_id);
        rec.foreground_start_pending = false;
        let timer = rec.fg_timer.take();
        let process_name = rec.process_name.clone();
        if let Some(id) = timer {
            self.cancel_timer(id);
        }
        self.push_event(Event::ServiceStartedForeground {
            component: component.clone(),
            notification_id,
        });
        self.recompute_process(&process_name);
        Ok(())
    }

    /// `Service.stopForeground(boolean removeNotification)`.
    pub fn stop_foreground(
        &mut self,
        component: &ComponentName,
        remove_notification: bool,
    ) -> Result<(), ServiceError> {
        let Some(rec) = self.services.get_mut(component) else {
            return Err(ServiceError::NotRunning);
        };
        if rec.destroyed {
            return Err(ServiceError::NotRunning);
        }
        rec.foreground = false;
        rec.foreground_notification_id = None;
        let process_name = rec.process_name.clone();
        self.push_event(Event::ServiceStoppedForeground {
            component: component.clone(),
            remove_notification,
        });
        self.recompute_process(&process_name);
        Ok(())
    }

    // -- binding ---------------------------------------------------------

    /// `Context.bindService(Intent, ServiceConnection, int flags)`.
    ///
    /// `connection_id` identifies the caller's `ServiceConnection`. The
    /// `onServiceConnected`/`onNullBinding` callback is queued on the main
    /// looper; inspect the connection with [`LifecycleHost::connection`] or
    /// wait for [`Event::ConnectionOnServiceConnected`].
    pub fn bind_service(
        &mut self,
        caller: &str,
        connection_id: u64,
        intent: Intent,
        flags: i32,
    ) -> Result<(), BindError> {
        let Some(component) = intent.component.clone() else {
            return Err(BindError::MissingComponent);
        };
        if self.connection(connection_id).is_some() {
            return Err(BindError::DuplicateConnection);
        }
        let existing = self
            .services
            .get(&component)
            .map(|rec| rec.is_running())
            .unwrap_or(false);
        if !existing && (flags & BIND_AUTO_CREATE) == 0 {
            return Err(BindError::NotRunning);
        }
        self.ensure_process(caller);
        let process_name = self.service_process_name(&component);
        self.ensure_process(&process_name);

        if !existing {
            let declaration = self.declaration(&component);
            let mut rec = ServiceRecord::new(component.clone(), process_name.clone(), declaration.start_result);
            rec.create_scheduled = true;
            self.services.insert(component.clone(), rec);
            self.push_main(MainEvent::CreateService {
                component: component.clone(),
            });
        }

        let key = intent.filter_key();
        let rec = self.services.get_mut(&component).unwrap();
        rec.connections.insert(
            connection_id,
            ConnectionRecord {
                id: connection_id,
                caller: caller.to_string(),
                intent: intent.clone(),
                intent_key: key.clone(),
                flags,
                binder: None,
                connected: false,
                null_binding: false,
            },
        );
        match rec.intent_bindings.iter_mut().find(|b| b.key == key) {
            Some(binding) => binding.connections += 1,
            None => rec.intent_bindings.push(IntentBindRecord {
                key,
                intent,
                binder: None,
                bound: false,
                connections: 1,
            }),
        }
        rec.refresh_state();
        self.push_main(MainEvent::BindService {
            component: component.clone(),
            connection_id,
        });
        if let Some(process) = self.processes.get_mut(&process_name) {
            process.services.insert(component.clone());
        }
        self.recompute_process(&process_name);
        Ok(())
    }

    /// `Context.unbindService(ServiceConnection)`. Removes the connection;
    /// `onUnbind` (per intent) and `onDestroy` (when the last binding goes and
    /// the service is not started) are queued on the main looper.
    pub fn unbind_service(&mut self, connection_id: u64) -> Result<ComponentName, BindError> {
        let found = self.services.iter().find_map(|(component, rec)| {
            rec.connections
                .get(&connection_id)
                .map(|conn| (component.clone(), conn.intent_key.clone()))
        });
        let Some((component, key)) = found else {
            return Err(BindError::UnknownConnection);
        };
        let (process_name, should_unbind_intent, should_destroy) = {
            let rec = self.services.get_mut(&component).unwrap();
            rec.connections.remove(&connection_id);
            let mut last_for_intent = false;
            if let Some(binding) = rec.intent_bindings.iter_mut().find(|b| b.key == key) {
                binding.connections = binding.connections.saturating_sub(1);
                last_for_intent = binding.connections == 0;
            }
            rec.refresh_state();
            let should_destroy = !rec.started && rec.connections.is_empty();
            (rec.process_name.clone(), last_for_intent, should_destroy)
        };
        if should_unbind_intent {
            self.push_main(MainEvent::UnbindIntent {
                component: component.clone(),
                key,
            });
        }
        if should_destroy {
            self.push_main(MainEvent::DestroyService {
                component: component.clone(),
            });
        }
        self.recompute_process(&process_name);
        Ok(component)
    }

    /// Binder for `onBind`; allocates a fresh handle for every `onBind` call.
    // -- broadcasts ------------------------------------------------------

    /// `Context.registerReceiver`: returns the new receiver id and the latest
    /// matching sticky intent, if any.
    pub fn register_receiver(
        &mut self,
        caller: &str,
        filter: IntentFilter,
        behavior: ReceiverBehavior,
    ) -> Result<RegisterOutcome, ReceiverError> {
        if filter.priority < MIN_RECEIVER_PRIORITY || filter.priority > MAX_RECEIVER_PRIORITY {
            return Err(ReceiverError::PriorityOutOfRange(filter.priority));
        }
        self.next_receiver_id += 1;
        let receiver_id = self.next_receiver_id;
        let priority = filter.priority;
        let sticky = self
            .sticky
            .iter()
            .rev()
            .find(|s| filter.matches(&s.intent))
            .map(|s| s.intent.clone());
        self.receivers.insert(
            receiver_id,
            ReceiverRecord {
                id: receiver_id,
                caller: caller.to_string(),
                filter,
                priority,
                behavior,
            },
        );
        Ok(RegisterOutcome { receiver_id, sticky })
    }

    /// `Context.unregisterReceiver`: pending deliveries for the receiver are
    /// skipped when the main looper reaches them.
    pub fn unregister_receiver(&mut self, receiver_id: u64) -> Result<(), ReceiverError> {
        if self.receivers.remove(&receiver_id).is_none() {
            return Err(ReceiverError::UnknownReceiver(receiver_id));
        }
        Ok(())
    }

    /// `Context.sendBroadcast`: unordered delivery in priority order; result
    /// mutations and `abortBroadcast` are ignored.
    pub fn send_broadcast(&mut self, intent: Intent) -> u64 {
        self.dispatch_broadcast(intent, false, false, BroadcastOptions::default())
    }

    /// `Context.sendOrderedBroadcast`: receivers run one at a time in priority
    /// order, may update the result and abort further delivery.
    pub fn send_ordered_broadcast(&mut self, intent: Intent, options: BroadcastOptions) -> u64 {
        self.dispatch_broadcast(intent, true, false, options)
    }

    /// `Context.sendStickyBroadcast`: like `sendBroadcast` plus the intent is
    /// kept (replacing any previous sticky with the same action) for
    /// `registerReceiver`.
    pub fn send_sticky_broadcast(&mut self, intent: Intent) -> Result<u64, BroadcastError> {
        let Some(action) = intent.action.clone() else {
            return Err(BroadcastError::StickyRequiresAction);
        };
        self.sticky.retain(|s| s.action != action);
        self.next_sticky_seq += 1;
        self.sticky.push(StickyBroadcast {
            action,
            intent: intent.clone(),
            stored_at_ms: self.now_ms,
            sequence: self.next_sticky_seq,
        });
        Ok(self.dispatch_broadcast(intent, false, true, BroadcastOptions::default()))
    }

    /// `Context.removeStickyBroadcast`: returns whether a sticky intent for
    /// `action` was stored.
    pub fn remove_sticky_broadcast(&mut self, action: &str) -> bool {
        let before = self.sticky.len();
        self.sticky.retain(|s| s.action != action);
        self.sticky.len() != before
    }

    fn dispatch_broadcast(
        &mut self,
        intent: Intent,
        ordered: bool,
        sticky: bool,
        options: BroadcastOptions,
    ) -> u64 {
        self.next_broadcast_id += 1;
        let broadcast_id = self.next_broadcast_id;
        let mut targets: Vec<(i32, u64)> = self
            .receivers
            .values()
            .filter(|r| r.matches(&intent))
            .map(|r| (r.priority, r.id))
            .collect();
        targets.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let receiver_ids: Vec<u64> = targets.into_iter().map(|(_, id)| id).collect();
        let mut record = BroadcastRecord {
            id: broadcast_id,
            intent: intent.clone(),
            ordered,
            sticky,
            result_code: options.result_code,
            result_data: options.result_data.clone(),
            result_extras: options.result_extras.clone(),
            aborted: false,
            receiver_ids: receiver_ids.clone(),
            delivered: Vec::new(),
            finished: false,
            timed_out: false,
            sent_at_ms: self.now_ms,
            result_receiver: options.result_receiver,
            timer: None,
        };
        if ordered {
            let timeout = options
                .timeout_ms
                .unwrap_or(self.config.broadcast_timeout_ms);
            let timer = self.arm_timer(
                TimerKind::Broadcast { broadcast_id },
                self.now_ms.saturating_add(timeout),
            );
            record.timer = Some(timer);
        }
        self.broadcasts.insert(broadcast_id, record);
        for receiver_id in receiver_ids {
            self.push_main(MainEvent::DeliverBroadcast {
                broadcast_id,
                receiver_id,
            });
        }
        self.push_main(MainEvent::FinishBroadcast { broadcast_id });
        broadcast_id
    }

    // -- processes -------------------------------------------------------

    /// Creates (or returns) the process record for `package`.
    pub fn ensure_process(&mut self, package: &str) -> String {
        if !self.processes.contains_key(package) {
            let pid = self.next_pid;
            self.next_pid += 1;
            self.processes.insert(
                package.to_string(),
                ProcessRecord {
                    pid,
                    name: package.to_string(),
                    package: package.to_string(),
                    state: ProcessState::Background,
                    foreground_activity: false,
                    ever_foregrounded: false,
                    services: BTreeSet::new(),
                    anr: false,
                    alive: true,
                },
            );
        }
        package.to_string()
    }

    /// An activity of `package` was resumed (`Activity.onResume` visible to
    /// AMS): the process becomes `Foreground`.
    pub fn activity_resumed(&mut self, package: &str) {
        let name = self.ensure_process(package);
        if let Some(process) = self.processes.get_mut(&name) {
            process.foreground_activity = true;
            process.ever_foregrounded = true;
            process.alive = true;
        }
        self.recompute_process(&name);
    }

    /// The last resumed activity of `package` was stopped.
    pub fn activity_stopped(&mut self, package: &str) {
        let name = self.ensure_process(package);
        if let Some(process) = self.processes.get_mut(&name) {
            process.foreground_activity = false;
        }
        self.recompute_process(&name);
    }

    fn process_allows_start(&self, process_name: &str) -> bool {
        matches!(
            self.processes.get(process_name).map(|p| p.state),
            Some(ProcessState::Foreground) | Some(ProcessState::ForegroundService)
        )
    }

    fn desired_process_state(&self, process: &ProcessRecord) -> ProcessState {
        if process.foreground_activity {
            return ProcessState::Foreground;
        }
        let mut any_running = false;
        let mut any_foreground = false;
        for component in &process.services {
            if let Some(rec) = self.services.get(component) {
                if rec.is_running() {
                    any_running = true;
                    if rec.foreground {
                        any_foreground = true;
                    }
                }
            }
        }
        if any_foreground {
            ProcessState::ForegroundService
        } else if any_running {
            ProcessState::Service
        } else if process.ever_foregrounded {
            ProcessState::Cached
        } else {
            ProcessState::Background
        }
    }

    fn recompute_process(&mut self, process_name: &str) {
        let Some(process) = self.processes.get(process_name) else {
            return;
        };
        let from = process.state;
        let to = self.desired_process_state(process);
        if from == to {
            return;
        }
        let pid = process.pid;
        let process = self.processes.get_mut(process_name).unwrap();
        process.state = to;
        self.push_event(Event::ProcessStateChanged {
            process: process_name.to_string(),
            pid,
            from,
            to,
            importance: to.importance(),
            oom_adj: to.oom_adj(),
        });
    }

    /// Simulates the kernel killing a process (low memory / crash).
    ///
    /// Connected clients get `onServiceDisconnected`. Started services are
    /// restarted according to their `onStartCommand` result (`START_STICKY`
    /// with a null intent, `START_REDELIVER_INTENT` with
    /// `START_FLAG_REDELIVERY` and the last intent); services with
    /// `BIND_AUTO_CREATE` connections are recreated and re-bound. Pending
    /// main-looper work for the dead process is dropped.
    pub fn kill_process(&mut self, process_name: &str, reason: &str) -> bool {
        let Some(process) = self.processes.get(process_name) else {
            return false;
        };
        if !process.alive {
            return false;
        }
        let pid = process.pid;
        let components: Vec<ComponentName> = process.services.iter().cloned().collect();
        if let Some(process) = self.processes.get_mut(process_name) {
            process.alive = false;
            process.foreground_activity = false;
            process.services.clear();
            process.anr = false;
        }
        self.push_event(Event::ProcessDied {
            process: process_name.to_string(),
            pid,
            reason: reason.to_string(),
        });
        self.main_queue.retain(|event| match event.target_component() {
            Some(component) => !components.contains(component),
            None => true,
        });
        if self.main_queue.is_empty() {
            self.watchdog_deadline = None;
        }

        let mut restarted: Vec<ComponentName> = Vec::new();
        for component in &components {
            let Some(rec) = self.services.get(component) else {
                continue;
            };
            if rec.destroyed {
                continue;
            }
            let was_started = rec.started;
            let start_result = rec.start_result;
            let last_intent = rec.last_intent.clone();
            let connections: Vec<ConnectionRecord> = rec.connections.values().cloned().collect();
            let connected_ids: Vec<u64> = connections
                .iter()
                .filter(|c| c.connected || c.null_binding)
                .map(|c| c.id)
                .collect();
            let auto_create = connections
                .iter()
                .any(|c| (c.flags & BIND_AUTO_CREATE) != 0);
            let sticky = was_started
                && matches!(
                    start_result,
                    StartResult::Sticky | StartResult::StickyCompatibility
                );
            let redeliver = was_started && start_result == StartResult::RedeliverIntent;
            let restart_for_start = sticky || redeliver;
            let restart = restart_for_start || auto_create;

            self.cancel_component_timers(component);
            for connection_id in &connected_ids {
                self.push_event(Event::ConnectionOnServiceDisconnected {
                    connection_id: *connection_id,
                    component: component.clone(),
                });
            }
            if let Some(rec) = self.services.get_mut(component) {
                rec.created = false;
                rec.create_scheduled = false;
                rec.destroyed = false;
                rec.intent_bindings.clear();
                rec.foreground = false;
                rec.foreground_notification_id = None;
                rec.foreground_start_pending = false;
                rec.anr = false;
                rec.start_timer = None;
                rec.fg_timer = None;
                rec.started = false;
                for conn in rec.connections.values_mut() {
                    conn.connected = false;
                    conn.binder = None;
                    conn.null_binding = false;
                }
                if !restart {
                    rec.destroyed = true;
                    rec.start_id = 0;
                    rec.last_start_id = 0;
                }
                rec.refresh_state();
            }
            if !restart {
                continue;
            }
            restarted.push(component.clone());
            {
                let rec = self.services.get_mut(component).unwrap();
                rec.create_scheduled = true;
                rec.refresh_state();
            }
            self.push_main(MainEvent::CreateService {
                component: component.clone(),
            });
            for conn in &connections {
                self.push_main(MainEvent::BindService {
                    component: component.clone(),
                    connection_id: conn.id,
                });
            }
            if restart_for_start {
                let (start_id, flags, intent) = {
                    let rec = self.services.get_mut(component).unwrap();
                    rec.started = true;
                    rec.start_id += 1;
                    let flags = if redeliver { START_FLAG_REDELIVERY } else { 0 };
                    let intent = if redeliver { last_intent.clone() } else { None };
                    rec.last_intent = intent.clone();
                    rec.refresh_state();
                    (rec.start_id, flags, intent)
                };
                self.push_main(MainEvent::StartCommand {
                    component: component.clone(),
                    intent,
                    flags,
                    start_id,
                });
                let deadline = self.now_ms.saturating_add(self.config.service_start_timeout_ms);
                let timer_id = self.arm_timer(
                    TimerKind::ServiceStart {
                        component: component.clone(),
                    },
                    deadline,
                );
                self.services.get_mut(component).unwrap().start_timer = Some(timer_id);
            }
        }

        if !restarted.is_empty() {
            let new_pid = self.next_pid;
            self.next_pid += 1;
            if let Some(process) = self.processes.get_mut(process_name) {
                process.pid = new_pid;
                process.alive = true;
                for component in &restarted {
                    process.services.insert(component.clone());
                }
            }
        }
        self.recompute_process(process_name);
        true
    }

    // -- timers ----------------------------------------------------------

    fn arm_timer(&mut self, kind: TimerKind, deadline_ms: u64) -> u64 {
        self.next_timer_id += 1;
        let id = self.next_timer_id;
        self.timers.insert((deadline_ms, id), kind);
        id
    }

    fn cancel_timer(&mut self, timer_id: u64) {
        self.timers.retain(|(_, id), _| *id != timer_id);
    }

    fn cancel_component_timers(&mut self, component: &ComponentName) {
        self.timers.retain(|_, kind| match kind {
            TimerKind::ServiceStart { component: c }
            | TimerKind::ForegroundServiceStart { component: c } => c != component,
            TimerKind::Broadcast { .. } => true,
        });
    }

    /// Advances the virtual clock by `ms`, firing every expired timer as an
    /// [`AnrRecord`] (and `Anr` event). Returns the ANRs raised by this call.
    pub fn advance_time(&mut self, ms: u64) -> Vec<AnrRecord> {
        self.now_ms = self.now_ms.saturating_add(ms);
        let mut fired = Vec::new();
        loop {
            let next = self
                .timers
                .iter()
                .next()
                .map(|((deadline, id), kind)| (*deadline, *id, kind.clone()));
            let Some((deadline, id, kind)) = next else {
                break;
            };
            if deadline > self.now_ms {
                break;
            }
            self.timers.remove(&(deadline, id));
            if let Some(record) = self.fire_timer(kind, deadline) {
                self.anrs.push(record.clone());
                self.push_event(Event::Anr(record.clone()));
                fired.push(record);
            }
        }
        if let Some(deadline) = self.watchdog_deadline {
            if self.main_queue.is_empty() {
                self.watchdog_deadline = None;
            } else if deadline <= self.now_ms {
                self.watchdog_deadline = None;
                let record = AnrRecord {
                    kind: AnrKind::WatchdogTimeout,
                    target: "main".to_string(),
                    process: None,
                    deadline_ms: deadline,
                    fired_at_ms: self.now_ms,
                };
                self.anrs.push(record.clone());
                self.push_event(Event::Anr(record.clone()));
                fired.push(record);
            }
        }
        fired
    }

    fn fire_timer(&mut self, kind: TimerKind, deadline_ms: u64) -> Option<AnrRecord> {
        let fired_at_ms = self.now_ms;
        match kind {
            TimerKind::ServiceStart { component } => {
                let process_name = {
                    let rec = self.services.get_mut(&component)?;
                    if rec.destroyed || rec.state == ServiceState::Destroyed {
                        return None;
                    }
                    rec.anr = true;
                    rec.start_timer = None;
                    rec.process_name.clone()
                };
                if let Some(process) = self.processes.get_mut(&process_name) {
                    process.anr = true;
                }
                Some(AnrRecord {
                    kind: AnrKind::ServiceStartTimeout,
                    target: component.to_string(),
                    process: Some(process_name),
                    deadline_ms,
                    fired_at_ms,
                })
            }
            TimerKind::ForegroundServiceStart { component } => {
                let process_name = {
                    let rec = self.services.get_mut(&component)?;
                    if rec.destroyed || rec.state == ServiceState::Destroyed {
                        return None;
                    }
                    rec.anr = true;
                    rec.fg_timer = None;
                    rec.process_name.clone()
                };
                if let Some(process) = self.processes.get_mut(&process_name) {
                    process.anr = true;
                }
                Some(AnrRecord {
                    kind: AnrKind::ForegroundServiceTimeout,
                    target: component.to_string(),
                    process: Some(process_name),
                    deadline_ms,
                    fired_at_ms,
                })
            }
            TimerKind::Broadcast { broadcast_id } => {
                let broadcast = self.broadcasts.get_mut(&broadcast_id)?;
                if broadcast.finished {
                    return None;
                }
                broadcast.timed_out = true;
                broadcast.timer = None;
                Some(AnrRecord {
                    kind: AnrKind::BroadcastTimeout,
                    target: broadcast
                        .intent
                        .action
                        .clone()
                        .unwrap_or_else(|| "main".to_string()),
                    process: None,
                    deadline_ms,
                    fired_at_ms,
                })
            }
        }
    }
}
