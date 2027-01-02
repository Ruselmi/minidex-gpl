// SPDX-License-Identifier: GPL-3.0-or-later
//! Android native service/HAL layer for M8.
//!
//! A deterministic, host-side model of the Android system services that native
//! ARM64 libraries reach through the framework bridge:
//!
//! - `PackageManagerState`: installed package records, features, permissions,
//!   component registries and intent resolution.
//! - `Intent` / `IntentFilter` + `ActivityManagerState`: explicit and implicit
//!   intent matching and a `startActivity` stub that records every launch.
//! - `BroadcastState`: dynamic receiver registration and the broadcast dispatch
//!   queue (including ordered broadcasts with result code/data and abort).
//! - `ServiceState`: `startService` / `stopService` / `bindService` /
//!   `unbindService` with the pending `onStartCommand` dispatch queue.
//! - `ClipboardState`: primary clip get/set/clear with a change sequence.
//! - `LocationState`: provider enable state, last known locations, listener
//!   registration and deterministic GPS fix simulation.
//! - `NotificationState`: posted notifications, channels and cancel state.
//!
//! # JNI-like function table and HLE hookup
//!
//! [`SERVICE_FUNCTIONS`] lists every op exposed by this layer with the
//! JNI-style class descriptor, method name and method descriptor, plus the HLE
//! symbol name (`svc::<Class>::<method>`) that routes to
//! [`NativeServicesState::dispatch`]. Calling convention matches the JNI
//! trampoline used by `jni_bridge`:
//!
//! - `x0` = `JNIEnv*` (ignored),
//! - `x1` = receiver/thiz handle (0 for static calls),
//! - `x2`.. = method arguments: integers in registers, `String` arguments as
//!   guest C-string pointers, modelled objects (`Intent`, `IntentFilter`,
//!   `ClipData`, `Location`, `Notification`, `ComponentName` handles) as the
//!   `u64` handles returned by this layer's constructors/lookup ops, and
//!   `double`/`float` arguments as their raw IEEE-754 bit patterns.
//!
//! Return values: integers sign-extended to 64 bits (so `-1` reads back as
//! `-1` when truncated to `i32`), booleans as 0/1, guest strings as freshly
//! allocated C-string pointers (0 for null), object results as handles (0 for
//! null).
//!
//! To hook the layer into `hle_thunks.rs` (not edited here):
//!
//! 1. Add `pub services: crate::native_services::NativeServicesState` to
//!    `HleRegistry` (initialise with `NativeServicesState::new()`).
//! 2. In `HleRegistry::dispatch`, right after the `jni::` fast path:
//!
//!    ```ignore
//!    if symbol.starts_with("svc::") {
//!        if let Some(ret) = self.services.dispatch(symbol, cpu, mem) {
//!            cpu.x[0] = ret;
//!            return;
//!        }
//!    }
//!    ```
//!
//! 3. Where imported symbols are bound to HLE slots (ELF loader / GOT
//!    binding), allocate a slot for every `SERVICE_FUNCTIONS` entry with
//!    `mem.allocate_hle_slot(f.symbol)` so `svc::*` imports resolve.
//!
//! See `m8/notes/native-services.md` for the full wiring notes.

use crate::arm64_jit::Arm64CpuState;
use crate::memory::GuestMemory;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Prefix for every HLE symbol routed through [`NativeServicesState::dispatch`].
pub const SVC_SYMBOL_PREFIX: &str = "svc::";

// ---------------------------------------------------------------------------
// Android constants (values mirror the public Android SDK).
// ---------------------------------------------------------------------------

pub const PERMISSION_GRANTED: i32 = 0;
pub const PERMISSION_DENIED: i32 = -1;

pub const START_ACTIVITY_OK: i32 = 0;
pub const START_ACTIVITY_NOT_FOUND: i32 = -1;

pub const MATCH_DEFAULT_ONLY: u32 = 0x0001_0000;

pub const ACTION_MAIN: &str = "android.intent.action.MAIN";
pub const ACTION_VIEW: &str = "android.intent.action.VIEW";
pub const ACTION_SEND: &str = "android.intent.action.SEND";
pub const CATEGORY_DEFAULT: &str = "android.intent.category.DEFAULT";
pub const CATEGORY_LAUNCHER: &str = "android.intent.category.LAUNCHER";

pub const GPS_PROVIDER: &str = "gps";
pub const NETWORK_PROVIDER: &str = "network";
pub const PASSIVE_PROVIDER: &str = "passive";
pub const FUSED_PROVIDER: &str = "fused";

pub const IMPORTANCE_NONE: i32 = 0;
pub const IMPORTANCE_MIN: i32 = 1;
pub const IMPORTANCE_LOW: i32 = 2;
pub const IMPORTANCE_DEFAULT: i32 = 3;
pub const IMPORTANCE_HIGH: i32 = 4;
pub const IMPORTANCE_MAX: i32 = 5;

pub const INTERRUPTION_FILTER_ALL: i32 = 1;
pub const INTERRUPTION_FILTER_PRIORITY: i32 = 2;
pub const INTERRUPTION_FILTER_NONE: i32 = 3;
pub const INTERRUPTION_FILTER_ALARMS: i32 = 4;

/// Deterministic simulated wall-clock epoch (2023-11-14T22:13:20Z) for fix
/// timestamps and notification `when` values.
pub const SIM_EPOCH_MS: u64 = 1_700_000_000_000;

/// Default package used for `checkSelfPermission`, notification ownership and
/// dynamic receiver registration unless overridden.
pub const DEFAULT_CURRENT_PACKAGE: &str = "minidex.app";

// ---------------------------------------------------------------------------
// ComponentName / Intent / IntentFilter
// ---------------------------------------------------------------------------

/// `android.content.ComponentName`: a package plus a fully-qualified class.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentName {
    pub package: String,
    pub class: String,
}

impl ComponentName {
    /// Build a component name, expanding a leading `.` (or a bare class name)
    /// against `package` the way `ComponentName` does.
    pub fn new(package: impl Into<String>, class: impl Into<String>) -> Self {
        let package = package.into();
        let raw = class.into();
        let class = if let Some(rest) = raw.strip_prefix('.') {
            format!("{package}.{rest}")
        } else if raw.contains('.') {
            raw
        } else {
            format!("{package}.{raw}")
        };
        Self { package, class }
    }

    /// `package/class` flattened form used by `ComponentName.flattenToString`.
    pub fn flatten(&self) -> String {
        format!("{}/{}", self.package, self.class)
    }

    /// Parse a flattened `package/class` (or `package/.Class`) specification.
    pub fn parse(spec: &str) -> Option<Self> {
        let (package, class) = spec.trim().split_once('/')?;
        if package.is_empty() || class.is_empty() {
            return None;
        }
        Some(Self::new(package, class))
    }
}

/// A typed Intent extra (deterministic subset of the Android types).
#[derive(Debug, Clone, PartialEq)]
pub enum IntentExtra {
    String(String),
    Int(i32),
    Long(i64),
    Bool(bool),
    Float(f32),
}

/// `android.content.Intent`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Intent {
    pub action: Option<String>,
    pub data_uri: Option<String>,
    pub mime_type: Option<String>,
    pub package: Option<String>,
    pub component: Option<ComponentName>,
    pub categories: BTreeSet<String>,
    pub flags: u32,
    pub extras: BTreeMap<String, IntentExtra>,
}

impl Intent {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_action(mut self, action: &str) -> Self {
        self.action = Some(action.to_string());
        self
    }

    pub fn with_data(mut self, uri: &str) -> Self {
        self.data_uri = Some(uri.to_string());
        self
    }

    pub fn with_type(mut self, mime_type: &str) -> Self {
        self.mime_type = Some(mime_type.to_string());
        self
    }

    pub fn with_package(mut self, package: &str) -> Self {
        self.package = Some(package.to_string());
        self
    }

    pub fn with_component(mut self, package: &str, class: &str) -> Self {
        self.component = Some(ComponentName::new(package, class));
        self
    }

    pub fn with_category(mut self, category: &str) -> Self {
        self.categories.insert(category.to_string());
        self
    }

    pub fn with_flag(mut self, flag: u32) -> Self {
        self.flags |= flag;
        self
    }

    pub fn with_extra(mut self, key: &str, value: IntentExtra) -> Self {
        self.extras.insert(key.to_string(), value);
        self
    }

    /// Scheme of `data_uri` (`"https"` for `"https://..."`), if any.
    pub fn scheme(&self) -> Option<&str> {
        self.data_uri
            .as_deref()
            .and_then(|uri| uri.split_once(':').map(|(scheme, _)| scheme))
    }
}

fn mime_matches(pattern: &str, mime: &str) -> bool {
    if pattern == "*/*" || pattern == mime {
        return true;
    }
    match (pattern.split_once('/'), mime.split_once('/')) {
        (Some(("*", _)), _) => true,
        (Some((pt, _)), Some((mt, _))) => pt == mt,
        _ => false,
    }
}

/// `android.content.IntentFilter` (action / category / data matching subset).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IntentFilter {
    pub actions: Vec<String>,
    pub categories: Vec<String>,
    pub schemes: Vec<String>,
    pub mime_types: Vec<String>,
    pub priority: i32,
}

impl IntentFilter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_action(mut self, action: &str) -> Self {
        self.actions.push(action.to_string());
        self
    }

    pub fn add_category(mut self, category: &str) -> Self {
        self.categories.push(category.to_string());
        self
    }

    pub fn add_scheme(mut self, scheme: &str) -> Self {
        self.schemes.push(scheme.to_string());
        self
    }

    pub fn add_mime_type(mut self, mime_type: &str) -> Self {
        self.mime_types.push(mime_type.to_string());
        self
    }

    pub fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    /// Match `intent` against this filter.
    ///
    /// Returns a score (higher wins during implicit resolution): filter
    /// priority dominates, exact MIME matches beat wildcards and a matching
    /// data scheme adds a small bonus. `None` means no match.
    pub fn match_score(&self, intent: &Intent) -> Option<i32> {
        match &intent.action {
            Some(action) => {
                if !self.actions.iter().any(|a| a == action) {
                    return None;
                }
            }
            None => {
                if !self.actions.is_empty() {
                    return None;
                }
            }
        }
        for category in &intent.categories {
            if !self.categories.iter().any(|c| c == category) {
                return None;
            }
        }
        let mut score = self.priority.saturating_mul(100);
        match (&intent.data_uri, &intent.mime_type) {
            (None, None) => {
                if !self.schemes.is_empty() || !self.mime_types.is_empty() {
                    return None;
                }
            }
            (uri, mime) => {
                if let Some(mime) = mime {
                    if self.mime_types.is_empty() {
                        return None;
                    }
                    let exact = self.mime_types.iter().any(|p| p == mime);
                    if !self.mime_types.iter().any(|p| mime_matches(p, mime)) {
                        return None;
                    }
                    score += if exact { 20 } else { 10 };
                }
                if let Some(uri) = uri {
                    let scheme = uri.split_once(':').map(|(s, _)| s).unwrap_or("");
                    if self.schemes.is_empty() {
                        if mime.is_none() {
                            return None;
                        }
                    } else if self.schemes.iter().any(|s| s == scheme) {
                        score += 5;
                    } else {
                        return None;
                    }
                }
            }
        }
        Some(score)
    }

    pub fn matches(&self, intent: &Intent) -> bool {
        self.match_score(intent).is_some()
    }
}

// ---------------------------------------------------------------------------
// PackageManager
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ComponentKind {
    Activity,
    Service,
    Receiver,
    Provider,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentRecord {
    /// Fully-qualified class name.
    pub name: String,
    pub kind: ComponentKind,
    pub exported: bool,
    pub filters: Vec<IntentFilter>,
}

/// A resolved component selected by intent resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedComponent {
    pub package: String,
    pub class: String,
    pub kind: ComponentKind,
}

impl ResolvedComponent {
    pub fn component_name(&self) -> ComponentName {
        ComponentName {
            package: self.package.clone(),
            class: self.class.clone(),
        }
    }

    pub fn flatten(&self) -> String {
        format!("{}/{}", self.package, self.class)
    }
}

/// One installed package as seen by `PackageManager`.
#[derive(Debug, Clone, PartialEq)]
pub struct PackageRecord {
    pub package_name: String,
    pub version_code: u64,
    pub version_name: String,
    pub label: String,
    pub installer: String,
    pub target_sdk: u32,
    pub min_sdk: u32,
    /// 0 lets [`PackageManagerState::install`] assign a deterministic uid.
    pub uid: i32,
    pub system: bool,
    pub requested_permissions: Vec<String>,
    pub granted_permissions: Vec<String>,
    pub components: Vec<ComponentRecord>,
    pub features: Vec<String>,
}

impl PackageRecord {
    pub fn new(package: &str, version_code: u64, version_name: &str) -> Self {
        Self {
            package_name: package.to_string(),
            version_code,
            version_name: version_name.to_string(),
            label: package.to_string(),
            installer: String::new(),
            target_sdk: 36,
            min_sdk: 24,
            uid: 0,
            system: false,
            requested_permissions: Vec::new(),
            granted_permissions: Vec::new(),
            components: Vec::new(),
            features: Vec::new(),
        }
    }

    pub fn with_label(mut self, label: &str) -> Self {
        self.label = label.to_string();
        self
    }

    pub fn with_installer(mut self, installer: &str) -> Self {
        self.installer = installer.to_string();
        self
    }

    pub fn with_target_sdk(mut self, sdk: u32) -> Self {
        self.target_sdk = sdk;
        self
    }

    pub fn with_min_sdk(mut self, sdk: u32) -> Self {
        self.min_sdk = sdk;
        self
    }

    pub fn with_uid(mut self, uid: i32) -> Self {
        self.uid = uid;
        self
    }

    pub fn with_system(mut self, system: bool) -> Self {
        self.system = system;
        self
    }

    /// Record permissions as both requested and granted (the common case for
    /// pre-granted apps); use `revoke_permission` to take one back.
    pub fn with_permissions(mut self, permissions: &[&str]) -> Self {
        for permission in permissions {
            self.requested_permissions.push(permission.to_string());
            self.granted_permissions.push(permission.to_string());
        }
        self
    }

    pub fn with_feature(mut self, feature: &str) -> Self {
        self.features.push(feature.to_string());
        self
    }

    pub fn with_activity(
        mut self,
        class: &str,
        exported: bool,
        filters: Vec<IntentFilter>,
    ) -> Self {
        self.components.push(ComponentRecord {
            name: class.to_string(),
            kind: ComponentKind::Activity,
            exported,
            filters,
        });
        self
    }

    pub fn with_service(mut self, class: &str, exported: bool, filters: Vec<IntentFilter>) -> Self {
        self.components.push(ComponentRecord {
            name: class.to_string(),
            kind: ComponentKind::Service,
            exported,
            filters,
        });
        self
    }

    pub fn with_receiver(
        mut self,
        class: &str,
        exported: bool,
        filters: Vec<IntentFilter>,
    ) -> Self {
        self.components.push(ComponentRecord {
            name: class.to_string(),
            kind: ComponentKind::Receiver,
            exported,
            filters,
        });
        self
    }

    pub fn with_provider(
        mut self,
        class: &str,
        exported: bool,
        filters: Vec<IntentFilter>,
    ) -> Self {
        self.components.push(ComponentRecord {
            name: class.to_string(),
            kind: ComponentKind::Provider,
            exported,
            filters,
        });
        self
    }

    pub fn component(&self, class: &str) -> Option<&ComponentRecord> {
        self.components.iter().find(|c| c.name == class)
    }

    pub fn components_of(&self, kind: ComponentKind) -> impl Iterator<Item = &ComponentRecord> {
        self.components.iter().filter(move |c| c.kind == kind)
    }
}

const DEFAULT_SYSTEM_FEATURES: &[&str] = &[
    "android.hardware.audio.output",
    "android.hardware.bluetooth",
    "android.hardware.camera",
    "android.hardware.location.gps",
    "android.hardware.location.network",
    "android.hardware.touchscreen",
    "android.hardware.vulkan.version",
    "android.hardware.wifi",
    "android.software.app_widgets",
];

/// Deterministic `PackageManager` state: package records, features, permission
/// grants, component registry and intent resolution.
#[derive(Debug)]
pub struct PackageManagerState {
    packages: BTreeMap<String, PackageRecord>,
    system_features: BTreeSet<String>,
    info_handles: BTreeMap<u64, PackageRecord>,
    next_info_handle: u64,
    next_uid: i32,
}

impl Default for PackageManagerState {
    fn default() -> Self {
        Self::new()
    }
}

impl PackageManagerState {
    pub fn new() -> Self {
        Self {
            packages: BTreeMap::new(),
            system_features: DEFAULT_SYSTEM_FEATURES
                .iter()
                .map(|f| f.to_string())
                .collect(),
            info_handles: BTreeMap::new(),
            next_info_handle: 0x7100_0001,
            next_uid: 10_000,
        }
    }

    /// Install or replace a package. Returns `true` when the package is new.
    pub fn install(&mut self, mut record: PackageRecord) -> bool {
        if record.uid == 0 {
            record.uid = self.next_uid;
            self.next_uid += 1;
        }
        let is_new = !self.packages.contains_key(&record.package_name);
        self.packages.insert(record.package_name.clone(), record);
        is_new
    }

    pub fn uninstall(&mut self, package: &str) -> Option<PackageRecord> {
        self.packages.remove(package)
    }

    pub fn get(&self, package: &str) -> Option<&PackageRecord> {
        self.packages.get(package)
    }

    pub fn get_mut(&mut self, package: &str) -> Option<&mut PackageRecord> {
        self.packages.get_mut(package)
    }

    pub fn contains(&self, package: &str) -> bool {
        self.packages.contains_key(package)
    }

    /// Packages in stable sorted-by-name order.
    pub fn packages(&self) -> impl Iterator<Item = &PackageRecord> {
        self.packages.values()
    }

    pub fn package_names(&self) -> Vec<String> {
        self.packages.keys().cloned().collect()
    }

    pub fn count(&self) -> usize {
        self.packages.len()
    }

    pub fn has_system_feature(&self, feature: &str) -> bool {
        self.system_features.contains(feature)
    }

    pub fn add_system_feature(&mut self, feature: &str) {
        self.system_features.insert(feature.to_string());
    }

    pub fn set_system_features(&mut self, features: &[&str]) {
        self.system_features = features.iter().map(|f| f.to_string()).collect();
    }

    pub fn check_permission(&self, permission: &str, package: &str) -> i32 {
        match self.packages.get(package) {
            Some(record) if record.granted_permissions.iter().any(|p| p == permission) => {
                PERMISSION_GRANTED
            }
            _ => PERMISSION_DENIED,
        }
    }

    /// Grant `permission` to `package`; the package must have requested it.
    pub fn grant_permission(&mut self, permission: &str, package: &str) -> bool {
        let Some(record) = self.packages.get_mut(package) else {
            return false;
        };
        if !record.requested_permissions.iter().any(|p| p == permission) {
            return false;
        }
        if !record.granted_permissions.iter().any(|p| p == permission) {
            record.granted_permissions.push(permission.to_string());
        }
        true
    }

    pub fn revoke_permission(&mut self, permission: &str, package: &str) -> bool {
        let Some(record) = self.packages.get_mut(package) else {
            return false;
        };
        let before = record.granted_permissions.len();
        record.granted_permissions.retain(|p| p != permission);
        before != record.granted_permissions.len()
    }

    /// Resolve the best component of `kind` for `intent`.
    ///
    /// Explicit intents (`intent.component`) must name an installed component
    /// of the requested kind. Implicit intents only reach exported components;
    /// highest filter match score wins, ties break on (package, class) order.
    pub fn resolve(&self, intent: &Intent, kind: ComponentKind) -> Option<ResolvedComponent> {
        self.resolve_all(intent, kind).into_iter().next()
    }

    /// All components of `kind` matching `intent`, best score first.
    pub fn resolve_all(&self, intent: &Intent, kind: ComponentKind) -> Vec<ResolvedComponent> {
        if let Some(component) = &intent.component {
            let Some(record) = self.packages.get(&component.package) else {
                return Vec::new();
            };
            let Some(record_component) = record
                .components
                .iter()
                .find(|c| c.name == component.class && c.kind == kind)
            else {
                return Vec::new();
            };
            return vec![ResolvedComponent {
                package: component.package.clone(),
                class: record_component.name.clone(),
                kind,
            }];
        }
        let match_default_only = intent.flags & MATCH_DEFAULT_ONLY != 0;
        let mut matches: Vec<(i32, ResolvedComponent)> = Vec::new();
        for package in self.packages.values() {
            if let Some(want) = &intent.package {
                if want != &package.package_name {
                    continue;
                }
            }
            for component in &package.components {
                if component.kind != kind || !component.exported {
                    continue;
                }
                let best = component
                    .filters
                    .iter()
                    .filter(|f| {
                        !match_default_only || f.categories.iter().any(|c| c == CATEGORY_DEFAULT)
                    })
                    .filter_map(|f| f.match_score(intent))
                    .max();
                if let Some(score) = best {
                    matches.push((
                        score,
                        ResolvedComponent {
                            package: package.package_name.clone(),
                            class: component.name.clone(),
                            kind,
                        },
                    ));
                }
            }
        }
        matches.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.package.cmp(&b.1.package))
                .then_with(|| a.1.class.cmp(&b.1.class))
        });
        matches.into_iter().map(|(_, c)| c).collect()
    }

    pub fn resolve_activity(&self, intent: &Intent) -> Option<ResolvedComponent> {
        self.resolve(intent, ComponentKind::Activity)
    }

    pub fn resolve_service(&self, intent: &Intent) -> Option<ResolvedComponent> {
        self.resolve(intent, ComponentKind::Service)
    }

    /// Snapshot a package record behind a lookup handle (0 if unknown).
    pub fn store_info(&mut self, record: PackageRecord) -> u64 {
        let handle = self.next_info_handle;
        self.next_info_handle += 1;
        self.info_handles.insert(handle, record);
        handle
    }

    pub fn info(&self, handle: u64) -> Option<&PackageRecord> {
        self.info_handles.get(&handle)
    }
}

// ---------------------------------------------------------------------------
// ActivityManager: intent / filter / resolvedcomponent handle store + launches
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ActivityLaunch {
    pub intent: Intent,
    pub resolved: Option<ResolvedComponent>,
    pub started: bool,
}

/// `ActivityManager` stub state: launch log plus the handle tables used by the
/// JNI-style dispatch surface.
#[derive(Debug)]
pub struct ActivityManagerState {
    launches: Vec<ActivityLaunch>,
    intents: BTreeMap<u64, Intent>,
    filters: BTreeMap<u64, IntentFilter>,
    components: BTreeMap<u64, ResolvedComponent>,
    next_intent: u64,
    next_filter: u64,
    next_component: u64,
}

impl Default for ActivityManagerState {
    fn default() -> Self {
        Self::new()
    }
}

impl ActivityManagerState {
    pub fn new() -> Self {
        Self {
            launches: Vec::new(),
            intents: BTreeMap::new(),
            filters: BTreeMap::new(),
            components: BTreeMap::new(),
            next_intent: 0x7110_0001,
            next_filter: 0x7111_0001,
            next_component: 0x7112_0001,
        }
    }

    pub fn alloc_intent(&mut self, intent: Intent) -> u64 {
        let handle = self.next_intent;
        self.next_intent += 1;
        self.intents.insert(handle, intent);
        handle
    }

    pub fn intent(&self, handle: u64) -> Option<&Intent> {
        self.intents.get(&handle)
    }

    pub fn intent_mut(&mut self, handle: u64) -> Option<&mut Intent> {
        self.intents.get_mut(&handle)
    }

    pub fn alloc_filter(&mut self, filter: IntentFilter) -> u64 {
        let handle = self.next_filter;
        self.next_filter += 1;
        self.filters.insert(handle, filter);
        handle
    }

    pub fn filter(&self, handle: u64) -> Option<&IntentFilter> {
        self.filters.get(&handle)
    }

    pub fn filter_mut(&mut self, handle: u64) -> Option<&mut IntentFilter> {
        self.filters.get_mut(&handle)
    }

    pub fn alloc_component(&mut self, component: ResolvedComponent) -> u64 {
        let handle = self.next_component;
        self.next_component += 1;
        self.components.insert(handle, component);
        handle
    }

    pub fn component(&self, handle: u64) -> Option<&ResolvedComponent> {
        self.components.get(&handle)
    }

    pub fn record_launch(&mut self, intent: Intent, resolved: Option<ResolvedComponent>) {
        let started = resolved.is_some();
        self.launches.push(ActivityLaunch {
            intent,
            resolved,
            started,
        });
    }

    pub fn launches(&self) -> &[ActivityLaunch] {
        &self.launches
    }

    pub fn last_launch(&self) -> Option<&ActivityLaunch> {
        self.launches.last()
    }
}

// ---------------------------------------------------------------------------
// BroadcastReceiver registration + dispatch queue
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReceiverTarget {
    Static { package: String, class: String },
    Dynamic { handle: u64, class: String },
}

impl ReceiverTarget {
    pub fn class(&self) -> &str {
        match self {
            ReceiverTarget::Static { class, .. } | ReceiverTarget::Dynamic { class, .. } => class,
        }
    }

    /// `package/class` for static receivers, the class name for dynamic ones.
    pub fn label(&self) -> String {
        match self {
            ReceiverTarget::Static { package, class } => format!("{package}/{class}"),
            ReceiverTarget::Dynamic { class, .. } => class.clone(),
        }
    }

    fn sort_key(&self) -> (u8, String, String) {
        match self {
            ReceiverTarget::Static { package, class } => (0, package.clone(), class.clone()),
            ReceiverTarget::Dynamic { handle, class } => {
                (1, format!("{handle:016x}"), class.clone())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BroadcastDelivery {
    pub receiver: ReceiverTarget,
    pub intent: Intent,
    /// Set for ordered broadcasts queued by `sendOrderedBroadcast`.
    pub ordered_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiverRegistration {
    pub handle: u64,
    pub class: String,
    pub filters: Vec<IntentFilter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderedBroadcast {
    pub id: u64,
    pub result_code: i32,
    pub result_data: Option<String>,
    pub aborted: bool,
    pub finished: bool,
    pub remaining: usize,
}

/// Broadcast dispatch state: dynamic receiver registrations, the delivery
/// queue and ordered-broadcast result state.
#[derive(Debug)]
pub struct BroadcastState {
    registrations: BTreeMap<u64, ReceiverRegistration>,
    queue: VecDeque<BroadcastDelivery>,
    ordered: BTreeMap<u64, OrderedBroadcast>,
    deliveries: BTreeMap<u64, BroadcastDelivery>,
    next_registration: u64,
    next_ordered: u64,
    next_delivery: u64,
}

impl Default for BroadcastState {
    fn default() -> Self {
        Self::new()
    }
}

impl BroadcastState {
    pub fn new() -> Self {
        Self {
            registrations: BTreeMap::new(),
            queue: VecDeque::new(),
            ordered: BTreeMap::new(),
            deliveries: BTreeMap::new(),
            next_registration: 0x7120_0001,
            next_ordered: 1,
            next_delivery: 0x7121_0001,
        }
    }

    pub fn register_receiver(&mut self, class: &str, filters: Vec<IntentFilter>) -> u64 {
        let handle = self.next_registration;
        self.next_registration += 1;
        self.registrations.insert(
            handle,
            ReceiverRegistration {
                handle,
                class: class.to_string(),
                filters,
            },
        );
        handle
    }

    pub fn unregister_receiver(&mut self, handle: u64) -> bool {
        self.registrations.remove(&handle).is_some()
    }

    pub fn registrations(&self) -> impl Iterator<Item = &ReceiverRegistration> {
        self.registrations.values()
    }

    pub fn registration(&self, handle: u64) -> Option<&ReceiverRegistration> {
        self.registrations.get(&handle)
    }

    pub fn enqueue(&mut self, delivery: BroadcastDelivery) {
        self.queue.push_back(delivery);
    }

    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    /// Pop the next deliverable broadcast, skipping deliveries belonging to
    /// aborted or finished ordered broadcasts.
    pub fn next_delivery(&mut self) -> Option<BroadcastDelivery> {
        while let Some(delivery) = self.queue.pop_front() {
            if let Some(id) = delivery.ordered_id {
                let deliverable = match self.ordered.get_mut(&id) {
                    Some(ordered) if !ordered.aborted && !ordered.finished => {
                        ordered.remaining = ordered.remaining.saturating_sub(1);
                        if ordered.remaining == 0 {
                            ordered.finished = true;
                        }
                        true
                    }
                    _ => false,
                };
                if !deliverable {
                    continue;
                }
            }
            return Some(delivery);
        }
        None
    }

    pub fn drain(&mut self) -> Vec<BroadcastDelivery> {
        let mut out = Vec::with_capacity(self.queue.len());
        while let Some(delivery) = self.next_delivery() {
            out.push(delivery);
        }
        out
    }

    /// Keep a popped delivery behind a handle for the dispatch accessors.
    pub fn store_delivery(&mut self, delivery: BroadcastDelivery) -> u64 {
        let handle = self.next_delivery;
        self.next_delivery += 1;
        self.deliveries.insert(handle, delivery);
        handle
    }

    pub fn delivery(&self, handle: u64) -> Option<&BroadcastDelivery> {
        self.deliveries.get(&handle)
    }

    pub fn alloc_ordered(&mut self, receiver_count: usize) -> u64 {
        let id = self.next_ordered;
        self.next_ordered += 1;
        self.ordered.insert(
            id,
            OrderedBroadcast {
                id,
                result_code: 0,
                result_data: None,
                aborted: false,
                finished: receiver_count == 0,
                remaining: receiver_count,
            },
        );
        id
    }

    pub fn ordered(&self, id: u64) -> Option<&OrderedBroadcast> {
        self.ordered.get(&id)
    }

    pub fn set_result(&mut self, id: u64, code: i32, data: Option<&str>) -> bool {
        match self.ordered.get_mut(&id) {
            Some(ordered) => {
                ordered.result_code = code;
                ordered.result_data = data.map(|s| s.to_string());
                true
            }
            None => false,
        }
    }

    /// Abort an ordered broadcast, dropping all of its undelivered targets.
    pub fn abort(&mut self, id: u64) -> bool {
        let Some(ordered) = self.ordered.get_mut(&id) else {
            return false;
        };
        ordered.aborted = true;
        ordered.finished = true;
        ordered.remaining = 0;
        self.queue.retain(|d| d.ordered_id != Some(id));
        true
    }

    /// Finish an ordered broadcast early, dropping undelivered targets.
    pub fn finish(&mut self, id: u64) -> bool {
        let Some(ordered) = self.ordered.get_mut(&id) else {
            return false;
        };
        ordered.finished = true;
        ordered.remaining = 0;
        self.queue.retain(|d| d.ordered_id != Some(id));
        true
    }
}

// ---------------------------------------------------------------------------
// Service registration/start/bridge state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ServiceStart {
    pub handle: u64,
    pub component: ResolvedComponent,
    pub intent: Intent,
    /// Monotonic `onStartCommand` id.
    pub start_id: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServiceBinding {
    pub handle: u64,
    pub component: ResolvedComponent,
    pub intent: Intent,
    pub active: bool,
}

/// Service lifecycle state: running services, pending start commands and
/// active bindings.
#[derive(Debug)]
pub struct ServiceState {
    running: Vec<ResolvedComponent>,
    queue: VecDeque<ServiceStart>,
    starts: BTreeMap<u64, ServiceStart>,
    bindings: BTreeMap<u64, ServiceBinding>,
    next_handle: u64,
    next_start_id: u64,
    next_binding: u64,
}

impl Default for ServiceState {
    fn default() -> Self {
        Self::new()
    }
}

impl ServiceState {
    pub fn new() -> Self {
        Self {
            running: Vec::new(),
            queue: VecDeque::new(),
            starts: BTreeMap::new(),
            bindings: BTreeMap::new(),
            next_handle: 0x7130_0001,
            next_start_id: 1,
            next_binding: 0x7131_0001,
        }
    }

    /// Queue an `onStartCommand` delivery and mark the service running.
    pub fn enqueue_start(&mut self, component: ResolvedComponent, intent: Intent) -> u64 {
        if !self.running.contains(&component) {
            self.running.push(component.clone());
        }
        let handle = self.next_handle;
        self.next_handle += 1;
        let start_id = self.next_start_id;
        self.next_start_id += 1;
        let start = ServiceStart {
            handle,
            component,
            intent,
            start_id,
        };
        self.queue.push_back(start.clone());
        self.starts.insert(handle, start);
        handle
    }

    pub fn next_start(&mut self) -> Option<ServiceStart> {
        self.queue.pop_front()
    }

    pub fn start(&self, handle: u64) -> Option<&ServiceStart> {
        self.starts.get(&handle)
    }

    pub fn pending_starts(&self) -> usize {
        self.queue.len()
    }

    pub fn running(&self) -> &[ResolvedComponent] {
        &self.running
    }

    pub fn is_running(&self, component: &ResolvedComponent) -> bool {
        self.running.contains(component)
    }

    /// Stop a service: remove it from the running set and drop any queued
    /// start commands for it. Returns whether anything was running or queued.
    pub fn stop(&mut self, component: &ResolvedComponent) -> bool {
        let before = self.running.len();
        self.running.retain(|c| c != component);
        let was_running = before != self.running.len();
        let queued: Vec<u64> = self
            .queue
            .iter()
            .filter(|s| &s.component == component)
            .map(|s| s.handle)
            .collect();
        let had_queued = !queued.is_empty();
        self.queue.retain(|s| &s.component != component);
        for handle in queued {
            self.starts.remove(&handle);
        }
        was_running || had_queued
    }

    /// Bind to a service, marking it running; returns the binding handle.
    pub fn bind(&mut self, component: ResolvedComponent, intent: Intent) -> u64 {
        if !self.running.contains(&component) {
            self.running.push(component.clone());
        }
        let handle = self.next_binding;
        self.next_binding += 1;
        self.bindings.insert(
            handle,
            ServiceBinding {
                handle,
                component,
                intent,
                active: true,
            },
        );
        handle
    }

    pub fn unbind(&mut self, handle: u64) -> bool {
        match self.bindings.get_mut(&handle) {
            Some(binding) if binding.active => {
                binding.active = false;
                true
            }
            _ => false,
        }
    }

    pub fn binding(&self, handle: u64) -> Option<&ServiceBinding> {
        self.bindings.get(&handle)
    }

    pub fn active_bindings(&self) -> usize {
        self.bindings.values().filter(|b| b.active).count()
    }
}

// ---------------------------------------------------------------------------
// ClipboardManager
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipItem {
    Text(String),
    Uri(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipData {
    pub label: String,
    pub items: Vec<ClipItem>,
}

impl ClipData {
    pub fn new(label: &str, items: Vec<ClipItem>) -> Self {
        Self {
            label: label.to_string(),
            items,
        }
    }

    pub fn text(label: &str, text: &str) -> Self {
        Self::new(label, vec![ClipItem::Text(text.to_string())])
    }

    pub fn uri(label: &str, uri: &str) -> Self {
        Self::new(label, vec![ClipItem::Uri(uri.to_string())])
    }

    pub fn first_text(&self) -> Option<&str> {
        self.items.iter().find_map(|item| match item {
            ClipItem::Text(text) => Some(text.as_str()),
            _ => None,
        })
    }

    pub fn first_uri(&self) -> Option<&str> {
        self.items.iter().find_map(|item| match item {
            ClipItem::Uri(uri) => Some(uri.as_str()),
            _ => None,
        })
    }

    pub fn mime_types(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.items.iter().any(|i| matches!(i, ClipItem::Text(_))) {
            out.push("text/plain");
        }
        if self.items.iter().any(|i| matches!(i, ClipItem::Uri(_))) {
            out.push("text/uri-list");
        }
        out
    }
}

/// `ClipboardManager` primary clip state with a monotonic change sequence.
#[derive(Debug)]
pub struct ClipboardState {
    primary: Option<ClipData>,
    sequence: u64,
    set_count: u64,
    handles: BTreeMap<u64, ClipData>,
    next_handle: u64,
}

impl Default for ClipboardState {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardState {
    pub fn new() -> Self {
        Self {
            primary: None,
            sequence: 0,
            set_count: 0,
            handles: BTreeMap::new(),
            next_handle: 0x7140_0001,
        }
    }

    pub fn set_primary_clip(&mut self, clip: ClipData) {
        self.primary = Some(clip);
        self.sequence += 1;
        self.set_count += 1;
    }

    pub fn primary_clip(&self) -> Option<&ClipData> {
        self.primary.as_ref()
    }

    pub fn primary_text(&self) -> Option<&str> {
        self.primary.as_ref().and_then(|c| c.first_text())
    }

    pub fn has_primary_clip(&self) -> bool {
        self.primary.is_some()
    }

    /// Clear the primary clip. Returns whether a clip was present; the change
    /// sequence only advances when something was cleared.
    pub fn clear_primary_clip(&mut self) -> bool {
        let had = self.primary.take().is_some();
        if had {
            self.sequence += 1;
        }
        had
    }

    /// Change counter incremented on every primary-clip mutation.
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn set_count(&self) -> u64 {
        self.set_count
    }

    /// Store a clip behind a handle for the dispatch surface.
    pub fn store_clip(&mut self, clip: ClipData) -> u64 {
        let handle = self.next_handle;
        self.next_handle += 1;
        self.handles.insert(handle, clip);
        handle
    }

    pub fn clip(&self, handle: u64) -> Option<&ClipData> {
        self.handles.get(&handle)
    }

    pub fn set_primary_clip_handle(&mut self, handle: u64) -> bool {
        let Some(clip) = self.handles.get(&handle).cloned() else {
            return false;
        };
        self.set_primary_clip(clip);
        true
    }

    /// Snapshot the primary clip into a fresh handle (0 when the clipboard is
    /// empty).
    pub fn primary_clip_handle(&mut self) -> u64 {
        match self.primary.clone() {
            Some(clip) => self.store_clip(clip),
            None => 0,
        }
    }

    pub fn clip_text(&self, handle: u64) -> Option<&str> {
        self.handles.get(&handle).and_then(|c| c.first_text())
    }
}

// ---------------------------------------------------------------------------
// LocationManager
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct LocationFix {
    pub provider: String,
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_m: f64,
    pub accuracy_m: f32,
    pub speed_mps: f32,
    pub bearing_deg: f32,
    pub time_ms: u64,
    pub elapsed_realtime_ns: u64,
}

impl LocationFix {
    pub fn new(
        provider: &str,
        latitude: f64,
        longitude: f64,
        accuracy_m: f32,
        time_ms: u64,
    ) -> Self {
        Self {
            provider: provider.to_string(),
            latitude,
            longitude,
            altitude_m: 0.0,
            accuracy_m,
            speed_mps: 0.0,
            bearing_deg: 0.0,
            time_ms,
            elapsed_realtime_ns: time_ms.saturating_mul(1_000_000),
        }
    }

    /// Great-circle distance in metres (haversine).
    pub fn distance_m(&self, other: &LocationFix) -> f64 {
        const EARTH_RADIUS_M: f64 = 6_371_000.0;
        let lat1 = self.latitude.to_radians();
        let lat2 = other.latitude.to_radians();
        let dlat = lat2 - lat1;
        let dlon = (other.longitude - self.longitude).to_radians();
        let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
        2.0 * EARTH_RADIUS_M * a.sqrt().min(1.0).asin()
    }
}

#[derive(Debug, Clone)]
struct LocationListenerState {
    handle: u64,
    provider: String,
    min_time_ms: u64,
    min_distance_m: f32,
    single_shot: bool,
    last_delivered: Option<LocationFix>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocationRequestInfo {
    pub handle: u64,
    pub provider: String,
    pub min_time_ms: u64,
    pub min_distance_m: f32,
    pub single_shot: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocationUpdate {
    pub listener: u64,
    pub fix: LocationFix,
    /// Handle of the fix in the location handle table.
    pub handle: u64,
}

/// `LocationManager` state: provider enable flags, last known locations,
/// update listeners and a deterministic GPS fix simulation.
#[derive(Debug)]
pub struct LocationState {
    providers: BTreeMap<String, bool>,
    last_known: BTreeMap<String, LocationFix>,
    listeners: BTreeMap<u64, LocationListenerState>,
    pending: VecDeque<LocationUpdate>,
    locations: BTreeMap<u64, LocationFix>,
    next_listener: u64,
    next_location: u64,
    clock_ms: u64,
}

impl Default for LocationState {
    fn default() -> Self {
        Self::new()
    }
}

impl LocationState {
    pub fn new() -> Self {
        let mut providers = BTreeMap::new();
        for name in [
            GPS_PROVIDER,
            NETWORK_PROVIDER,
            PASSIVE_PROVIDER,
            FUSED_PROVIDER,
        ] {
            providers.insert(name.to_string(), true);
        }
        Self {
            providers,
            last_known: BTreeMap::new(),
            listeners: BTreeMap::new(),
            pending: VecDeque::new(),
            locations: BTreeMap::new(),
            next_listener: 0x7150_0001,
            next_location: 0x7151_0001,
            clock_ms: SIM_EPOCH_MS,
        }
    }

    pub fn set_provider_enabled(&mut self, provider: &str, enabled: bool) -> bool {
        match self.providers.get_mut(provider) {
            Some(flag) => {
                *flag = enabled;
                true
            }
            None => false,
        }
    }

    pub fn is_provider_enabled(&self, provider: &str) -> bool {
        self.providers.get(provider).copied().unwrap_or(false)
    }

    /// Known providers in name order, optionally only enabled ones.
    pub fn providers(&self, enabled_only: bool) -> Vec<String> {
        self.providers
            .iter()
            .filter(|(_, &enabled)| !enabled_only || enabled)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Last known location for a provider; `None` when the provider is unknown
    /// or disabled (matching Android's null return for disabled providers).
    pub fn get_last_known_location(&self, provider: &str) -> Option<&LocationFix> {
        if !self.is_provider_enabled(provider) {
            return None;
        }
        self.last_known.get(provider)
    }

    /// Set the last known location without notifying listeners.
    pub fn set_last_known_location(&mut self, fix: LocationFix) {
        self.last_known.insert(fix.provider.clone(), fix);
    }

    pub fn request_location_updates(
        &mut self,
        provider: &str,
        min_time_ms: u64,
        min_distance_m: f32,
    ) -> Option<u64> {
        self.add_listener(provider, min_time_ms, min_distance_m, false)
    }

    pub fn request_single_update(&mut self, provider: &str) -> Option<u64> {
        self.add_listener(provider, 0, 0.0, true)
    }

    fn add_listener(
        &mut self,
        provider: &str,
        min_time_ms: u64,
        min_distance_m: f32,
        single_shot: bool,
    ) -> Option<u64> {
        if !self.providers.contains_key(provider) {
            return None;
        }
        let handle = self.next_listener;
        self.next_listener += 1;
        self.listeners.insert(
            handle,
            LocationListenerState {
                handle,
                provider: provider.to_string(),
                min_time_ms,
                min_distance_m,
                single_shot,
                last_delivered: None,
            },
        );
        Some(handle)
    }

    pub fn remove_updates(&mut self, handle: u64) -> bool {
        self.listeners.remove(&handle).is_some()
    }

    pub fn active_listener_count(&self) -> usize {
        self.listeners.len()
    }

    pub fn listener(&self, handle: u64) -> Option<LocationRequestInfo> {
        self.listeners.get(&handle).map(|l| LocationRequestInfo {
            handle: l.handle,
            provider: l.provider.clone(),
            min_time_ms: l.min_time_ms,
            min_distance_m: l.min_distance_m,
            single_shot: l.single_shot,
        })
    }

    /// Advance the simulated clock and return the new time.
    pub fn advance_clock(&mut self, ms: u64) -> u64 {
        self.clock_ms = self.clock_ms.saturating_add(ms);
        self.clock_ms
    }

    pub fn clock_ms(&self) -> u64 {
        self.clock_ms
    }

    /// Simulate a GPS/network fix for `provider` at the current simulated
    /// time, then advance the clock by one second. Returns how many listener
    /// deliveries were queued, or `None` when the provider is unknown/disabled.
    pub fn simulate_fix(
        &mut self,
        provider: &str,
        latitude: f64,
        longitude: f64,
        accuracy_m: f32,
    ) -> Option<usize> {
        if !self.is_provider_enabled(provider) {
            return None;
        }
        let time_ms = self.clock_ms;
        self.clock_ms = self.clock_ms.saturating_add(1000);
        let fix = LocationFix::new(provider, latitude, longitude, accuracy_m, time_ms);
        Some(self.push_fix(fix))
    }

    /// Record a fix as last known and queue deliveries to matching listeners.
    /// Returns the number of deliveries queued (0 when the provider is disabled).
    pub fn push_fix(&mut self, fix: LocationFix) -> usize {
        if !self.is_provider_enabled(&fix.provider) {
            return 0;
        }
        self.last_known.insert(fix.provider.clone(), fix.clone());
        let handles: Vec<u64> = self.listeners.keys().copied().collect();
        let mut delivered = 0;
        let mut finished = Vec::new();
        for handle in handles {
            let deliver = {
                let Some(listener) = self.listeners.get(&handle) else {
                    continue;
                };
                if listener.provider != fix.provider && listener.provider != FUSED_PROVIDER {
                    continue;
                }
                if let Some(prev) = &listener.last_delivered {
                    if listener.min_time_ms > 0
                        && fix.time_ms.saturating_sub(prev.time_ms) < listener.min_time_ms
                    {
                        continue;
                    }
                    if listener.min_distance_m > 0.0
                        && prev.distance_m(&fix) < listener.min_distance_m as f64
                    {
                        continue;
                    }
                }
                true
            };
            if !deliver {
                continue;
            }
            let location_handle = self.store_location(fix.clone());
            self.pending.push_back(LocationUpdate {
                listener: handle,
                fix: fix.clone(),
                handle: location_handle,
            });
            delivered += 1;
            let single = {
                let listener = self.listeners.get_mut(&handle).unwrap();
                listener.last_delivered = Some(fix.clone());
                listener.single_shot
            };
            if single {
                finished.push(handle);
            }
        }
        for handle in finished {
            self.listeners.remove(&handle);
        }
        delivered
    }

    pub fn next_update(&mut self) -> Option<LocationUpdate> {
        self.pending.pop_front()
    }

    pub fn pending_updates(&self) -> usize {
        self.pending.len()
    }

    /// Pop the next queued update and return its location handle (0 if none).
    pub fn next_update_handle(&mut self) -> u64 {
        match self.next_update() {
            Some(update) => update.handle,
            None => 0,
        }
    }

    pub fn store_location(&mut self, fix: LocationFix) -> u64 {
        let handle = self.next_location;
        self.next_location += 1;
        self.locations.insert(handle, fix);
        handle
    }

    pub fn location(&self, handle: u64) -> Option<&LocationFix> {
        self.locations.get(&handle)
    }
}

// ---------------------------------------------------------------------------
// NotificationManager
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub package: String,
    pub id: i32,
    pub tag: Option<String>,
    pub channel_id: Option<String>,
    pub title: String,
    pub text: String,
    pub importance: i32,
    pub ongoing: bool,
    pub auto_cancel: bool,
    pub when_ms: u64,
}

impl Notification {
    pub fn new(package: &str, id: i32, title: &str, text: &str) -> Self {
        Self {
            package: package.to_string(),
            id,
            tag: None,
            channel_id: None,
            title: title.to_string(),
            text: text.to_string(),
            importance: IMPORTANCE_DEFAULT,
            ongoing: false,
            auto_cancel: false,
            when_ms: 0,
        }
    }

    pub fn with_tag(mut self, tag: &str) -> Self {
        self.tag = Some(tag.to_string());
        self
    }

    pub fn with_channel(mut self, channel_id: &str) -> Self {
        self.channel_id = Some(channel_id.to_string());
        self
    }

    pub fn with_importance(mut self, importance: i32) -> Self {
        self.importance = importance;
        self
    }

    pub fn with_ongoing(mut self, ongoing: bool) -> Self {
        self.ongoing = ongoing;
        self
    }

    pub fn with_auto_cancel(mut self, auto_cancel: bool) -> Self {
        self.auto_cancel = auto_cancel;
        self
    }

    pub fn with_when(mut self, when_ms: u64) -> Self {
        self.when_ms = when_ms;
        self
    }

    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.package,
            self.tag.as_deref().unwrap_or("null"),
            self.id
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationChannel {
    pub id: String,
    pub name: String,
    pub importance: i32,
    pub enabled: bool,
}

/// Builder state behind a notification handle in the dispatch surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationDraft {
    pub title: String,
    pub text: String,
    pub channel_id: Option<String>,
    pub importance: i32,
    pub ongoing: bool,
    pub auto_cancel: bool,
}

/// `NotificationManager` state: active notifications, channels and the
/// enabled/interruption switches.
#[derive(Debug)]
pub struct NotificationState {
    active: Vec<Notification>,
    channels: BTreeMap<String, NotificationChannel>,
    enabled: bool,
    interruption_filter: i32,
    clock_ms: u64,
    posted_count: u64,
    cancelled_count: u64,
    drafts: BTreeMap<u64, NotificationDraft>,
    next_draft: u64,
}

impl Default for NotificationState {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationState {
    pub fn new() -> Self {
        Self {
            active: Vec::new(),
            channels: BTreeMap::new(),
            enabled: true,
            interruption_filter: INTERRUPTION_FILTER_ALL,
            clock_ms: SIM_EPOCH_MS,
            posted_count: 0,
            cancelled_count: 0,
            drafts: BTreeMap::new(),
            next_draft: 0x7160_0001,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn are_notifications_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_interruption_filter(&mut self, filter: i32) {
        self.interruption_filter = filter;
    }

    pub fn interruption_filter(&self) -> i32 {
        self.interruption_filter
    }

    pub fn create_channel(&mut self, id: &str, name: &str, importance: i32) {
        self.channels.insert(
            id.to_string(),
            NotificationChannel {
                id: id.to_string(),
                name: name.to_string(),
                importance,
                enabled: true,
            },
        );
    }

    pub fn delete_channel(&mut self, id: &str) -> bool {
        self.channels.remove(id).is_some()
    }

    pub fn channel(&self, id: &str) -> Option<&NotificationChannel> {
        self.channels.get(id)
    }

    pub fn set_channel_enabled(&mut self, id: &str, enabled: bool) -> bool {
        match self.channels.get_mut(id) {
            Some(channel) => {
                channel.enabled = enabled;
                true
            }
            None => false,
        }
    }

    pub fn channels(&self) -> impl Iterator<Item = &NotificationChannel> {
        self.channels.values()
    }

    /// Post or update a notification.
    ///
    /// Returns `false` when notifications are disabled globally or the target
    /// channel is disabled. A missing channel is created on first use with the
    /// notification's importance. A zero `when_ms` gets the simulated clock
    /// (which then advances one second).
    pub fn notify(&mut self, mut notification: Notification) -> bool {
        if !self.enabled {
            return false;
        }
        if let Some(channel_id) = notification.channel_id.clone() {
            let importance = notification.importance;
            let channel =
                self.channels
                    .entry(channel_id.clone())
                    .or_insert_with(|| NotificationChannel {
                        id: channel_id.clone(),
                        name: channel_id,
                        importance,
                        enabled: true,
                    });
            if !channel.enabled {
                return false;
            }
        }
        if notification.when_ms == 0 {
            notification.when_ms = self.clock_ms;
            self.clock_ms = self.clock_ms.saturating_add(1000);
        }
        self.posted_count += 1;
        let key = notification.key();
        match self.active.iter_mut().find(|n| n.key() == key) {
            Some(existing) => *existing = notification,
            None => self.active.push(notification),
        }
        true
    }

    pub fn cancel(&mut self, package: &str, tag: Option<&str>, id: i32) -> bool {
        let before = self.active.len();
        self.active
            .retain(|n| !(n.package == package && n.id == id && n.tag.as_deref() == tag));
        let removed = before != self.active.len();
        if removed {
            self.cancelled_count += 1;
        }
        removed
    }

    /// Cancel every notification, or every notification of one package.
    pub fn cancel_all(&mut self, package: Option<&str>) -> usize {
        let before = self.active.len();
        match package {
            Some(package) => self.active.retain(|n| n.package != package),
            None => self.active.clear(),
        }
        let removed = before - self.active.len();
        self.cancelled_count += removed as u64;
        removed
    }

    /// Active notifications in posting order.
    pub fn active(&self) -> &[Notification] {
        &self.active
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn find(&self, package: &str, tag: Option<&str>, id: i32) -> Option<&Notification> {
        self.active
            .iter()
            .find(|n| n.package == package && n.id == id && n.tag.as_deref() == tag)
    }

    pub fn posted_count(&self) -> u64 {
        self.posted_count
    }

    pub fn cancelled_count(&self) -> u64 {
        self.cancelled_count
    }

    pub fn draft_notification(&mut self, title: &str, text: &str) -> u64 {
        let handle = self.next_draft;
        self.next_draft += 1;
        self.drafts.insert(
            handle,
            NotificationDraft {
                title: title.to_string(),
                text: text.to_string(),
                channel_id: None,
                importance: IMPORTANCE_DEFAULT,
                ongoing: false,
                auto_cancel: false,
            },
        );
        handle
    }

    pub fn draft(&self, handle: u64) -> Option<&NotificationDraft> {
        self.drafts.get(&handle)
    }

    pub fn draft_mut(&mut self, handle: u64) -> Option<&mut NotificationDraft> {
        self.drafts.get_mut(&handle)
    }
}

// ---------------------------------------------------------------------------
// Composed service state
// ---------------------------------------------------------------------------

/// Everything the native service layer models, plus the orchestration that
/// spans several services (broadcast targets pull static receivers from the
/// package registry; intent starts resolve through the package registry).
#[derive(Debug)]
pub struct NativeServicesState {
    pub packages: PackageManagerState,
    pub activities: ActivityManagerState,
    pub broadcasts: BroadcastState,
    pub services: ServiceState,
    pub clipboard: ClipboardState,
    pub location: LocationState,
    pub notifications: NotificationState,
    /// Package that "owns" self-permission checks, dynamic receivers and
    /// notification posts.
    pub current_package: String,
    pub dispatch_count: u64,
}

impl Default for NativeServicesState {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeServicesState {
    pub fn new() -> Self {
        Self {
            packages: PackageManagerState::new(),
            activities: ActivityManagerState::new(),
            broadcasts: BroadcastState::new(),
            services: ServiceState::new(),
            clipboard: ClipboardState::new(),
            location: LocationState::new(),
            notifications: NotificationState::new(),
            current_package: DEFAULT_CURRENT_PACKAGE.to_string(),
            dispatch_count: 0,
        }
    }

    pub fn set_current_package(&mut self, package: &str) {
        self.current_package = package.to_string();
    }

    pub fn check_self_permission(&self, permission: &str) -> i32 {
        self.packages
            .check_permission(permission, &self.current_package)
    }

    pub fn resolve_activity(&self, intent: &Intent) -> Option<ResolvedComponent> {
        self.packages.resolve(intent, ComponentKind::Activity)
    }

    /// All activities matching `intent`, best score first.
    pub fn resolve_activity_all(&self, intent: &Intent) -> Vec<ResolvedComponent> {
        self.packages.resolve_all(intent, ComponentKind::Activity)
    }

    /// `startActivity` stub: resolve `intent`, record the launch attempt (with
    /// `started == false` when nothing resolves) and return the component.
    pub fn start_activity(&mut self, intent: Intent) -> Option<ResolvedComponent> {
        let resolved = self.resolve_activity(&intent);
        self.activities.record_launch(intent, resolved.clone());
        resolved
    }

    pub fn register_receiver(&mut self, class: &str, filters: Vec<IntentFilter>) -> u64 {
        self.broadcasts.register_receiver(class, filters)
    }

    pub fn unregister_receiver(&mut self, handle: u64) -> bool {
        self.broadcasts.unregister_receiver(handle)
    }

    /// Matching receivers for `intent` with their best filter score: static
    /// (manifest) receivers first in (package, class) order, then dynamic
    /// registrations in registration-handle order.
    fn broadcast_targets(&self, intent: &Intent) -> Vec<(ReceiverTarget, i32)> {
        let mut targets = Vec::new();
        for package in self.packages.packages() {
            if let Some(want) = &intent.package {
                if want != &package.package_name {
                    continue;
                }
            }
            for component in package.components_of(ComponentKind::Receiver) {
                let best = component
                    .filters
                    .iter()
                    .filter_map(|f| f.match_score(intent))
                    .max();
                if let Some(score) = best {
                    targets.push((
                        ReceiverTarget::Static {
                            package: package.package_name.clone(),
                            class: component.name.clone(),
                        },
                        score,
                    ));
                }
            }
        }
        targets.sort_by(|a, b| a.0.sort_key().cmp(&b.0.sort_key()));
        let mut dynamic = Vec::new();
        for registration in self.broadcasts.registrations() {
            if let Some(want) = &intent.package {
                if want != &self.current_package {
                    continue;
                }
            }
            let best = registration
                .filters
                .iter()
                .filter_map(|f| f.match_score(intent))
                .max();
            if let Some(score) = best {
                dynamic.push((
                    ReceiverTarget::Dynamic {
                        handle: registration.handle,
                        class: registration.class.clone(),
                    },
                    score,
                ));
            }
        }
        targets.extend(dynamic);
        targets
    }

    /// Queue a regular broadcast to every matching static and dynamic receiver.
    /// Returns the number of deliveries queued.
    pub fn send_broadcast(&mut self, intent: &Intent) -> usize {
        let targets = self.broadcast_targets(intent);
        let count = targets.len();
        for (receiver, _) in targets {
            self.broadcasts.enqueue(BroadcastDelivery {
                receiver,
                intent: intent.clone(),
                ordered_id: None,
            });
        }
        count
    }

    /// Queue an ordered broadcast: highest filter score first, ties broken on
    /// (package, class) order. Returns the ordered broadcast id used by
    /// `set_broadcast_result` / `abort_broadcast` / `finish_broadcast`.
    pub fn send_ordered_broadcast(&mut self, intent: &Intent) -> u64 {
        let mut targets = self.broadcast_targets(intent);
        targets.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.sort_key().cmp(&b.0.sort_key()))
        });
        let id = self.broadcasts.alloc_ordered(targets.len());
        for (receiver, _) in targets {
            self.broadcasts.enqueue(BroadcastDelivery {
                receiver,
                intent: intent.clone(),
                ordered_id: Some(id),
            });
        }
        id
    }

    pub fn set_broadcast_result(&mut self, id: u64, code: i32, data: Option<&str>) -> bool {
        self.broadcasts.set_result(id, code, data)
    }

    pub fn abort_broadcast(&mut self, id: u64) -> bool {
        self.broadcasts.abort(id)
    }

    pub fn finish_broadcast(&mut self, id: u64) -> bool {
        self.broadcasts.finish(id)
    }

    pub fn next_broadcast(&mut self) -> Option<BroadcastDelivery> {
        self.broadcasts.next_delivery()
    }

    /// `startService`: resolve and queue an `onStartCommand` delivery, marking
    /// the service running. Returns the start handle or `None` if unresolved.
    pub fn start_service(&mut self, intent: &Intent) -> Option<u64> {
        let component = self.packages.resolve(intent, ComponentKind::Service)?;
        Some(self.services.enqueue_start(component, intent.clone()))
    }

    /// `stopService`: stop the service `intent` resolves to and drop queued
    /// start commands for it.
    pub fn stop_service(&mut self, intent: &Intent) -> bool {
        let Some(component) = self.packages.resolve(intent, ComponentKind::Service) else {
            return false;
        };
        self.services.stop(&component)
    }

    /// `bindService`: resolve, mark running, and return a binding handle.
    pub fn bind_service(&mut self, intent: &Intent) -> Option<u64> {
        let component = self.packages.resolve(intent, ComponentKind::Service)?;
        Some(self.services.bind(component, intent.clone()))
    }

    pub fn unbind_service(&mut self, handle: u64) -> bool {
        self.services.unbind(handle)
    }

    pub fn next_service_start(&mut self) -> Option<ServiceStart> {
        self.services.next_start()
    }
}

// ---------------------------------------------------------------------------
// JNI-like function table
// ---------------------------------------------------------------------------

/// One callable op of the native service layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ServiceOp {
    PackageGetPackageInfo,
    PackageGetApplicationInfo,
    PackageGetApplicationLabel,
    PackageCheckPermission,
    PackageCheckSelfPermission,
    PackageHasSystemFeature,
    PackageResolveActivity,
    IntentNew,
    IntentSetAction,
    IntentSetData,
    IntentSetType,
    IntentSetComponent,
    IntentSetPackage,
    IntentAddCategory,
    IntentPutExtra,
    IntentAddFlags,
    IntentGetAction,
    IntentFilterNew,
    IntentFilterAddAction,
    IntentFilterAddCategory,
    IntentFilterAddDataScheme,
    IntentFilterAddDataType,
    IntentFilterSetPriority,
    ActivityStartActivity,
    ContextRegisterReceiver,
    ContextUnregisterReceiver,
    ContextSendBroadcast,
    ContextSendOrderedBroadcast,
    ContextStartService,
    ContextStopService,
    ContextBindService,
    ContextUnbindService,
    BroadcastQueueNextDelivery,
    BroadcastQueueDeliveryReceiver,
    BroadcastQueueDeliveryIntent,
    ServiceQueueNextStart,
    ServiceQueueStartComponent,
    ServiceQueueStartIntent,
    ComponentNameFlatten,
    ClipDataNewText,
    ClipDataNewUri,
    ClipDataGetText,
    ClipboardSetPrimaryClip,
    ClipboardGetPrimaryClip,
    ClipboardHasPrimaryClip,
    ClipboardClearPrimaryClip,
    LocationGetLastKnownLocation,
    LocationIsProviderEnabled,
    LocationRequestUpdates,
    LocationRemoveUpdates,
    LocationSimulateFix,
    LocationNextUpdate,
    LocationGetLatitude,
    LocationGetLongitude,
    LocationGetProvider,
    NotificationNew,
    NotificationSetChannelId,
    NotificationSetOngoing,
    NotificationSetAutoCancel,
    NotificationManagerNotify,
    NotificationManagerNotifyTagged,
    NotificationManagerCancel,
    NotificationManagerCancelTagged,
    NotificationManagerActiveCount,
}

/// A JNI-like function table entry: the HLE symbol routed through
/// [`NativeServicesState::dispatch`] plus the Java class/method it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceFunction {
    /// HLE symbol name (`svc::<Class>::<method>`).
    pub symbol: &'static str,
    /// JNI class descriptor of the owning Java class.
    pub class: &'static str,
    /// Java method name.
    pub method: &'static str,
    /// JNI method descriptor (guest ABI form, see module docs).
    pub descriptor: &'static str,
    /// Concrete op dispatched for this symbol.
    pub op: ServiceOp,
    /// `true` for Minidex helpers / adapted ABIs (object handles as `u64`,
    /// substituted string arguments, queue drains).
    pub synthetic: bool,
}

macro_rules! svc_fn {
    ($symbol:literal, $class:expr, $method:literal, $descriptor:literal, $op:ident, $synthetic:literal) => {
        ServiceFunction {
            symbol: $symbol,
            class: $class,
            method: $method,
            descriptor: $descriptor,
            op: ServiceOp::$op,
            synthetic: $synthetic,
        }
    };
}

const PM_CLASS: &str = "Landroid/content/pm/PackageManager;";
const INTENT_CLASS: &str = "Landroid/content/Intent;";
const FILTER_CLASS: &str = "Landroid/content/IntentFilter;";
const CONTEXT_CLASS: &str = "Landroid/content/Context;";
const CLIPDATA_CLASS: &str = "Landroid/content/ClipData;";
const CLIPBOARD_CLASS: &str = "Landroid/content/ClipboardManager;";
const LOCATION_CLASS: &str = "Landroid/location/Location;";
const LOCATION_MANAGER_CLASS: &str = "Landroid/location/LocationManager;";
const NOTIFICATION_CLASS: &str = "Landroid/app/Notification;";
const NOTIFICATION_MANAGER_CLASS: &str = "Landroid/app/NotificationManager;";
const COMPONENT_NAME_CLASS: &str = "Landroid/content/ComponentName;";
const BROADCAST_QUEUE_CLASS: &str = "Lminidex/hle/BroadcastQueue;";
const SERVICE_QUEUE_CLASS: &str = "Lminidex/hle/ServiceQueue;";

/// Complete JNI-like function table of the native service layer.
pub static SERVICE_FUNCTIONS: &[ServiceFunction] = &[
    // PackageManager
    svc_fn!(
        "svc::PackageManager::getPackageInfo",
        PM_CLASS,
        "getPackageInfo",
        "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
        PackageGetPackageInfo,
        false
    ),
    svc_fn!(
        "svc::PackageManager::getApplicationInfo",
        PM_CLASS,
        "getApplicationInfo",
        "(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;",
        PackageGetApplicationInfo,
        false
    ),
    svc_fn!(
        "svc::PackageManager::getApplicationLabel",
        PM_CLASS,
        "getApplicationLabel",
        "(Landroid/content/pm/ApplicationInfo;)Ljava/lang/CharSequence;",
        PackageGetApplicationLabel,
        false
    ),
    svc_fn!(
        "svc::PackageManager::checkPermission",
        PM_CLASS,
        "checkPermission",
        "(Ljava/lang/String;Ljava/lang/String;)I",
        PackageCheckPermission,
        false
    ),
    svc_fn!(
        "svc::PackageManager::checkSelfPermission",
        PM_CLASS,
        "checkSelfPermission",
        "(Ljava/lang/String;)I",
        PackageCheckSelfPermission,
        false
    ),
    svc_fn!(
        "svc::PackageManager::hasSystemFeature",
        PM_CLASS,
        "hasSystemFeature",
        "(Ljava/lang/String;)Z",
        PackageHasSystemFeature,
        false
    ),
    svc_fn!(
        "svc::PackageManager::resolveActivity",
        PM_CLASS,
        "resolveActivity",
        "(Landroid/content/Intent;I)Landroid/content/ComponentName;",
        PackageResolveActivity,
        true
    ),
    // Intent
    svc_fn!(
        "svc::Intent::new",
        INTENT_CLASS,
        "new",
        "()Landroid/content/Intent;",
        IntentNew,
        true
    ),
    svc_fn!(
        "svc::Intent::setAction",
        INTENT_CLASS,
        "setAction",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        IntentSetAction,
        false
    ),
    svc_fn!(
        "svc::Intent::setData",
        INTENT_CLASS,
        "setData",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        IntentSetData,
        true
    ),
    svc_fn!(
        "svc::Intent::setType",
        INTENT_CLASS,
        "setType",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        IntentSetType,
        false
    ),
    svc_fn!(
        "svc::Intent::setComponent",
        INTENT_CLASS,
        "setComponent",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
        IntentSetComponent,
        true
    ),
    svc_fn!(
        "svc::Intent::setPackage",
        INTENT_CLASS,
        "setPackage",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        IntentSetPackage,
        false
    ),
    svc_fn!(
        "svc::Intent::addCategory",
        INTENT_CLASS,
        "addCategory",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        IntentAddCategory,
        false
    ),
    svc_fn!(
        "svc::Intent::putExtra",
        INTENT_CLASS,
        "putExtra",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
        IntentPutExtra,
        false
    ),
    svc_fn!(
        "svc::Intent::addFlags",
        INTENT_CLASS,
        "addFlags",
        "(I)Landroid/content/Intent;",
        IntentAddFlags,
        false
    ),
    svc_fn!(
        "svc::Intent::getAction",
        INTENT_CLASS,
        "getAction",
        "()Ljava/lang/String;",
        IntentGetAction,
        false
    ),
    // IntentFilter
    svc_fn!(
        "svc::IntentFilter::new",
        FILTER_CLASS,
        "new",
        "()Landroid/content/IntentFilter;",
        IntentFilterNew,
        true
    ),
    svc_fn!(
        "svc::IntentFilter::addAction",
        FILTER_CLASS,
        "addAction",
        "(Ljava/lang/String;)V",
        IntentFilterAddAction,
        false
    ),
    svc_fn!(
        "svc::IntentFilter::addCategory",
        FILTER_CLASS,
        "addCategory",
        "(Ljava/lang/String;)V",
        IntentFilterAddCategory,
        false
    ),
    svc_fn!(
        "svc::IntentFilter::addDataScheme",
        FILTER_CLASS,
        "addDataScheme",
        "(Ljava/lang/String;)V",
        IntentFilterAddDataScheme,
        false
    ),
    svc_fn!(
        "svc::IntentFilter::addDataType",
        FILTER_CLASS,
        "addDataType",
        "(Ljava/lang/String;)V",
        IntentFilterAddDataType,
        false
    ),
    svc_fn!(
        "svc::IntentFilter::setPriority",
        FILTER_CLASS,
        "setPriority",
        "(I)V",
        IntentFilterSetPriority,
        false
    ),
    // ActivityManager / Context
    svc_fn!(
        "svc::ActivityManager::startActivity",
        "Landroid/app/ActivityManager;",
        "startActivity",
        "(Landroid/content/Intent;)V",
        ActivityStartActivity,
        true
    ),
    svc_fn!(
        "svc::Context::registerReceiver",
        CONTEXT_CLASS,
        "registerReceiver",
        "(Ljava/lang/String;J)J",
        ContextRegisterReceiver,
        true
    ),
    svc_fn!(
        "svc::Context::unregisterReceiver",
        CONTEXT_CLASS,
        "unregisterReceiver",
        "(J)Z",
        ContextUnregisterReceiver,
        true
    ),
    svc_fn!(
        "svc::Context::sendBroadcast",
        CONTEXT_CLASS,
        "sendBroadcast",
        "(Landroid/content/Intent;)J",
        ContextSendBroadcast,
        true
    ),
    svc_fn!(
        "svc::Context::sendOrderedBroadcast",
        CONTEXT_CLASS,
        "sendOrderedBroadcast",
        "(Landroid/content/Intent;)J",
        ContextSendOrderedBroadcast,
        true
    ),
    svc_fn!(
        "svc::Context::startService",
        CONTEXT_CLASS,
        "startService",
        "(Landroid/content/Intent;)Landroid/content/ComponentName;",
        ContextStartService,
        true
    ),
    svc_fn!(
        "svc::Context::stopService",
        CONTEXT_CLASS,
        "stopService",
        "(Landroid/content/Intent;)Z",
        ContextStopService,
        true
    ),
    svc_fn!(
        "svc::Context::bindService",
        CONTEXT_CLASS,
        "bindService",
        "(Landroid/content/Intent;)J",
        ContextBindService,
        true
    ),
    svc_fn!(
        "svc::Context::unbindService",
        CONTEXT_CLASS,
        "unbindService",
        "(J)Z",
        ContextUnbindService,
        true
    ),
    // Dispatch queue helpers
    svc_fn!(
        "svc::BroadcastQueue::nextDelivery",
        BROADCAST_QUEUE_CLASS,
        "nextDelivery",
        "()J",
        BroadcastQueueNextDelivery,
        true
    ),
    svc_fn!(
        "svc::BroadcastQueue::deliveryReceiver",
        BROADCAST_QUEUE_CLASS,
        "deliveryReceiver",
        "(J)Ljava/lang/String;",
        BroadcastQueueDeliveryReceiver,
        true
    ),
    svc_fn!(
        "svc::BroadcastQueue::deliveryIntent",
        BROADCAST_QUEUE_CLASS,
        "deliveryIntent",
        "(J)Landroid/content/Intent;",
        BroadcastQueueDeliveryIntent,
        true
    ),
    svc_fn!(
        "svc::ServiceQueue::nextStart",
        SERVICE_QUEUE_CLASS,
        "nextStart",
        "()J",
        ServiceQueueNextStart,
        true
    ),
    svc_fn!(
        "svc::ServiceQueue::startComponent",
        SERVICE_QUEUE_CLASS,
        "startComponent",
        "(J)Ljava/lang/String;",
        ServiceQueueStartComponent,
        true
    ),
    svc_fn!(
        "svc::ServiceQueue::startIntent",
        SERVICE_QUEUE_CLASS,
        "startIntent",
        "(J)Landroid/content/Intent;",
        ServiceQueueStartIntent,
        true
    ),
    svc_fn!(
        "svc::ComponentName::flatten",
        COMPONENT_NAME_CLASS,
        "flattenToString",
        "(J)Ljava/lang/String;",
        ComponentNameFlatten,
        true
    ),
    // ClipData / ClipboardManager
    svc_fn!(
        "svc::ClipData::new",
        CLIPDATA_CLASS,
        "new",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/ClipData;",
        ClipDataNewText,
        true
    ),
    svc_fn!(
        "svc::ClipData::newUri",
        CLIPDATA_CLASS,
        "newUri",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/ClipData;",
        ClipDataNewUri,
        true
    ),
    svc_fn!(
        "svc::ClipData::getText",
        CLIPDATA_CLASS,
        "getText",
        "()Ljava/lang/String;",
        ClipDataGetText,
        true
    ),
    svc_fn!(
        "svc::ClipboardManager::setPrimaryClip",
        CLIPBOARD_CLASS,
        "setPrimaryClip",
        "(Landroid/content/ClipData;)V",
        ClipboardSetPrimaryClip,
        false
    ),
    svc_fn!(
        "svc::ClipboardManager::getPrimaryClip",
        CLIPBOARD_CLASS,
        "getPrimaryClip",
        "()Landroid/content/ClipData;",
        ClipboardGetPrimaryClip,
        false
    ),
    svc_fn!(
        "svc::ClipboardManager::hasPrimaryClip",
        CLIPBOARD_CLASS,
        "hasPrimaryClip",
        "()Z",
        ClipboardHasPrimaryClip,
        false
    ),
    svc_fn!(
        "svc::ClipboardManager::clearPrimaryClip",
        CLIPBOARD_CLASS,
        "clearPrimaryClip",
        "()V",
        ClipboardClearPrimaryClip,
        false
    ),
    // LocationManager / Location
    svc_fn!(
        "svc::LocationManager::getLastKnownLocation",
        LOCATION_MANAGER_CLASS,
        "getLastKnownLocation",
        "(Ljava/lang/String;)Landroid/location/Location;",
        LocationGetLastKnownLocation,
        false
    ),
    svc_fn!(
        "svc::LocationManager::isProviderEnabled",
        LOCATION_MANAGER_CLASS,
        "isProviderEnabled",
        "(Ljava/lang/String;)Z",
        LocationIsProviderEnabled,
        false
    ),
    svc_fn!(
        "svc::LocationManager::requestLocationUpdates",
        LOCATION_MANAGER_CLASS,
        "requestLocationUpdates",
        "(Ljava/lang/String;JF)J",
        LocationRequestUpdates,
        true
    ),
    svc_fn!(
        "svc::LocationManager::removeUpdates",
        LOCATION_MANAGER_CLASS,
        "removeUpdates",
        "(J)V",
        LocationRemoveUpdates,
        true
    ),
    svc_fn!(
        "svc::LocationManager::simulateFix",
        LOCATION_MANAGER_CLASS,
        "simulateFix",
        "(Ljava/lang/String;DDF)J",
        LocationSimulateFix,
        true
    ),
    svc_fn!(
        "svc::LocationManager::nextUpdate",
        LOCATION_MANAGER_CLASS,
        "nextUpdate",
        "()J",
        LocationNextUpdate,
        true
    ),
    svc_fn!(
        "svc::Location::getLatitude",
        LOCATION_CLASS,
        "getLatitude",
        "()D",
        LocationGetLatitude,
        false
    ),
    svc_fn!(
        "svc::Location::getLongitude",
        LOCATION_CLASS,
        "getLongitude",
        "()D",
        LocationGetLongitude,
        false
    ),
    svc_fn!(
        "svc::Location::getProvider",
        LOCATION_CLASS,
        "getProvider",
        "()Ljava/lang/String;",
        LocationGetProvider,
        false
    ),
    // Notification / NotificationManager
    svc_fn!(
        "svc::Notification::new",
        NOTIFICATION_CLASS,
        "new",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/app/Notification;",
        NotificationNew,
        true
    ),
    svc_fn!(
        "svc::Notification::setChannelId",
        NOTIFICATION_CLASS,
        "setChannelId",
        "(Ljava/lang/String;)V",
        NotificationSetChannelId,
        true
    ),
    svc_fn!(
        "svc::Notification::setOngoing",
        NOTIFICATION_CLASS,
        "setOngoing",
        "(Z)V",
        NotificationSetOngoing,
        true
    ),
    svc_fn!(
        "svc::Notification::setAutoCancel",
        NOTIFICATION_CLASS,
        "setAutoCancel",
        "(Z)V",
        NotificationSetAutoCancel,
        true
    ),
    svc_fn!(
        "svc::NotificationManager::notify",
        NOTIFICATION_MANAGER_CLASS,
        "notify",
        "(ILandroid/app/Notification;)V",
        NotificationManagerNotify,
        false
    ),
    svc_fn!(
        "svc::NotificationManager::notifyTagged",
        NOTIFICATION_MANAGER_CLASS,
        "notify",
        "(Ljava/lang/String;ILandroid/app/Notification;)V",
        NotificationManagerNotifyTagged,
        false
    ),
    svc_fn!(
        "svc::NotificationManager::cancel",
        NOTIFICATION_MANAGER_CLASS,
        "cancel",
        "(I)V",
        NotificationManagerCancel,
        false
    ),
    svc_fn!(
        "svc::NotificationManager::cancelTagged",
        NOTIFICATION_MANAGER_CLASS,
        "cancel",
        "(Ljava/lang/String;I)V",
        NotificationManagerCancelTagged,
        false
    ),
    svc_fn!(
        "svc::NotificationManager::activeCount",
        NOTIFICATION_MANAGER_CLASS,
        "activeCount",
        "()I",
        NotificationManagerActiveCount,
        true
    ),
];

fn reg_str(x: &[u64; 31], idx: usize, mem: &GuestMemory) -> Option<String> {
    let va = *x.get(idx)?;
    if va == 0 {
        return None;
    }
    mem.read_cstr(va, 4096).ok()
}

fn guest_string(mem: &mut GuestMemory, s: &str) -> u64 {
    let va = mem.malloc_simple(s.len() as u64 + 1);
    let _ = mem.write_cstr(va, s);
    va
}

fn bool_u64(value: bool) -> u64 {
    value as u64
}

fn i32_u64(value: i32) -> u64 {
    value as i64 as u64
}

impl NativeServicesState {
    /// Look up a [`ServiceFunction`] table entry by HLE symbol.
    pub fn lookup_function(symbol: &str) -> Option<&'static ServiceFunction> {
        SERVICE_FUNCTIONS.iter().find(|f| f.symbol == symbol)
    }

    /// Dispatch one `svc::*` HLE call.
    ///
    /// `cpu.x[0]` is `JNIEnv*` (ignored), `cpu.x[1]` the receiver/thiz handle
    /// and `cpu.x[2..]` the method arguments. Returns the value for `cpu.x[0]`
    /// or `None` for an unknown symbol (in which case nothing is mutated).
    pub fn dispatch(
        &mut self,
        symbol: &str,
        cpu: &mut Arm64CpuState,
        mem: &mut GuestMemory,
    ) -> Option<u64> {
        let op = Self::lookup_function(symbol)?.op;
        self.dispatch_count += 1;
        let x = cpu.x;
        let ret = match op {
            ServiceOp::PackageGetPackageInfo | ServiceOp::PackageGetApplicationInfo => {
                let package = reg_str(&x, 2, mem).unwrap_or_default();
                match self.packages.get(&package).cloned() {
                    Some(record) => self.packages.store_info(record),
                    None => 0,
                }
            }
            ServiceOp::PackageGetApplicationLabel => {
                let label = self.packages.info(x[2]).map(|r| r.label.clone());
                match label {
                    Some(label) => guest_string(mem, &label),
                    None => 0,
                }
            }
            ServiceOp::PackageCheckPermission => {
                let permission = reg_str(&x, 2, mem).unwrap_or_default();
                let package = reg_str(&x, 3, mem).unwrap_or_default();
                i32_u64(self.packages.check_permission(&permission, &package))
            }
            ServiceOp::PackageCheckSelfPermission => {
                let permission = reg_str(&x, 2, mem).unwrap_or_default();
                i32_u64(self.check_self_permission(&permission))
            }
            ServiceOp::PackageHasSystemFeature => {
                let feature = reg_str(&x, 2, mem).unwrap_or_default();
                bool_u64(self.packages.has_system_feature(&feature))
            }
            ServiceOp::PackageResolveActivity => {
                let resolved = self
                    .activities
                    .intent(x[2])
                    .cloned()
                    .and_then(|mut intent| {
                        intent.flags |= x[3] as u32;
                        self.packages.resolve(&intent, ComponentKind::Activity)
                    });
                match resolved {
                    Some(component) => self.activities.alloc_component(component),
                    None => 0,
                }
            }
            ServiceOp::IntentNew => self.activities.alloc_intent(Intent::new()),
            ServiceOp::IntentSetAction => {
                let action = reg_str(&x, 2, mem);
                match self.activities.intent_mut(x[1]) {
                    Some(intent) => {
                        intent.action = action;
                        x[1]
                    }
                    None => 0,
                }
            }
            ServiceOp::IntentSetData => {
                let uri = reg_str(&x, 2, mem);
                match self.activities.intent_mut(x[1]) {
                    Some(intent) => {
                        intent.data_uri = uri;
                        x[1]
                    }
                    None => 0,
                }
            }
            ServiceOp::IntentSetType => {
                let mime = reg_str(&x, 2, mem);
                match self.activities.intent_mut(x[1]) {
                    Some(intent) => {
                        intent.mime_type = mime;
                        x[1]
                    }
                    None => 0,
                }
            }
            ServiceOp::IntentSetComponent => {
                let package = reg_str(&x, 2, mem);
                let class = reg_str(&x, 3, mem);
                match self.activities.intent_mut(x[1]) {
                    Some(intent) => {
                        intent.component = match (package, class) {
                            (Some(package), Some(class)) => {
                                Some(ComponentName::new(package, class))
                            }
                            _ => None,
                        };
                        x[1]
                    }
                    None => 0,
                }
            }
            ServiceOp::IntentSetPackage => {
                let package = reg_str(&x, 2, mem);
                match self.activities.intent_mut(x[1]) {
                    Some(intent) => {
                        intent.package = package;
                        x[1]
                    }
                    None => 0,
                }
            }
            ServiceOp::IntentAddCategory => {
                let category = reg_str(&x, 2, mem);
                match self.activities.intent_mut(x[1]) {
                    Some(intent) => {
                        if let Some(category) = category {
                            intent.categories.insert(category);
                        }
                        x[1]
                    }
                    None => 0,
                }
            }
            ServiceOp::IntentPutExtra => {
                let key = reg_str(&x, 2, mem);
                let value = reg_str(&x, 3, mem).unwrap_or_default();
                match self.activities.intent_mut(x[1]) {
                    Some(intent) => {
                        if let Some(key) = key {
                            intent.extras.insert(key, IntentExtra::String(value));
                        }
                        x[1]
                    }
                    None => 0,
                }
            }
            ServiceOp::IntentAddFlags => match self.activities.intent_mut(x[1]) {
                Some(intent) => {
                    intent.flags |= x[2] as u32;
                    x[1]
                }
                None => 0,
            },
            ServiceOp::IntentGetAction => {
                let action = self
                    .activities
                    .intent(x[1])
                    .and_then(|intent| intent.action.clone());
                match action {
                    Some(action) => guest_string(mem, &action),
                    None => 0,
                }
            }
            ServiceOp::IntentFilterNew => self.activities.alloc_filter(IntentFilter::new()),
            ServiceOp::IntentFilterAddAction => {
                if let (Some(filter), Some(value)) =
                    (self.activities.filter_mut(x[1]), reg_str(&x, 2, mem))
                {
                    filter.actions.push(value);
                }
                0
            }
            ServiceOp::IntentFilterAddCategory => {
                if let (Some(filter), Some(value)) =
                    (self.activities.filter_mut(x[1]), reg_str(&x, 2, mem))
                {
                    filter.categories.push(value);
                }
                0
            }
            ServiceOp::IntentFilterAddDataScheme => {
                if let (Some(filter), Some(value)) =
                    (self.activities.filter_mut(x[1]), reg_str(&x, 2, mem))
                {
                    filter.schemes.push(value);
                }
                0
            }
            ServiceOp::IntentFilterAddDataType => {
                if let (Some(filter), Some(value)) =
                    (self.activities.filter_mut(x[1]), reg_str(&x, 2, mem))
                {
                    filter.mime_types.push(value);
                }
                0
            }
            ServiceOp::IntentFilterSetPriority => {
                if let Some(filter) = self.activities.filter_mut(x[1]) {
                    filter.priority = x[2] as i32;
                }
                0
            }
            ServiceOp::ActivityStartActivity => match self.activities.intent(x[2]).cloned() {
                Some(intent) => {
                    let resolved = self.start_activity(intent);
                    i32_u64(if resolved.is_some() {
                        START_ACTIVITY_OK
                    } else {
                        START_ACTIVITY_NOT_FOUND
                    })
                }
                None => i32_u64(START_ACTIVITY_NOT_FOUND),
            },
            ServiceOp::ContextRegisterReceiver => {
                let class = reg_str(&x, 2, mem).unwrap_or_default();
                if class.is_empty() {
                    0
                } else {
                    let filter = self.activities.filter(x[3]).cloned().unwrap_or_default();
                    self.broadcasts.register_receiver(&class, vec![filter])
                }
            }
            ServiceOp::ContextUnregisterReceiver => {
                bool_u64(self.broadcasts.unregister_receiver(x[2]))
            }
            ServiceOp::ContextSendBroadcast => match self.activities.intent(x[2]).cloned() {
                Some(intent) => self.send_broadcast(&intent) as u64,
                None => 0,
            },
            ServiceOp::ContextSendOrderedBroadcast => match self.activities.intent(x[2]).cloned() {
                Some(intent) => self.send_ordered_broadcast(&intent),
                None => 0,
            },
            ServiceOp::ContextStartService => match self.activities.intent(x[2]).cloned() {
                Some(intent) => match self.packages.resolve(&intent, ComponentKind::Service) {
                    Some(component) => {
                        self.services.enqueue_start(component.clone(), intent);
                        self.activities.alloc_component(component)
                    }
                    None => 0,
                },
                None => 0,
            },
            ServiceOp::ContextStopService => match self.activities.intent(x[2]).cloned() {
                Some(intent) => bool_u64(self.stop_service(&intent)),
                None => 0,
            },
            ServiceOp::ContextBindService => {
                match self
                    .activities
                    .intent(x[2])
                    .cloned()
                    .and_then(|i| self.bind_service(&i))
                {
                    Some(handle) => handle,
                    None => 0,
                }
            }
            ServiceOp::ContextUnbindService => bool_u64(self.unbind_service(x[2])),
            ServiceOp::BroadcastQueueNextDelivery => match self.broadcasts.next_delivery() {
                Some(delivery) => self.broadcasts.store_delivery(delivery),
                None => 0,
            },
            ServiceOp::BroadcastQueueDeliveryReceiver => {
                let class = self
                    .broadcasts
                    .delivery(x[1])
                    .map(|d| d.receiver.class().to_string());
                match class {
                    Some(class) => guest_string(mem, &class),
                    None => 0,
                }
            }
            ServiceOp::BroadcastQueueDeliveryIntent => {
                let intent = self.broadcasts.delivery(x[1]).map(|d| d.intent.clone());
                match intent {
                    Some(intent) => self.activities.alloc_intent(intent),
                    None => 0,
                }
            }
            ServiceOp::ServiceQueueNextStart => match self.services.next_start() {
                Some(start) => start.handle,
                None => 0,
            },
            ServiceOp::ServiceQueueStartComponent => {
                let name = self.services.start(x[1]).map(|s| s.component.flatten());
                match name {
                    Some(name) => guest_string(mem, &name),
                    None => 0,
                }
            }
            ServiceOp::ServiceQueueStartIntent => {
                let intent = self.services.start(x[1]).map(|s| s.intent.clone());
                match intent {
                    Some(intent) => self.activities.alloc_intent(intent),
                    None => 0,
                }
            }
            ServiceOp::ComponentNameFlatten => {
                let name = self.activities.component(x[1]).map(|c| c.flatten());
                match name {
                    Some(name) => guest_string(mem, &name),
                    None => 0,
                }
            }
            ServiceOp::ClipDataNewText => {
                let label = reg_str(&x, 2, mem).unwrap_or_default();
                let text = reg_str(&x, 3, mem).unwrap_or_default();
                self.clipboard.store_clip(ClipData::text(&label, &text))
            }
            ServiceOp::ClipDataNewUri => {
                let label = reg_str(&x, 2, mem).unwrap_or_default();
                let uri = reg_str(&x, 3, mem).unwrap_or_default();
                self.clipboard.store_clip(ClipData::uri(&label, &uri))
            }
            ServiceOp::ClipDataGetText => {
                let text = self.clipboard.clip_text(x[1]).map(|text| text.to_string());
                match text {
                    Some(text) => guest_string(mem, &text),
                    None => 0,
                }
            }
            ServiceOp::ClipboardSetPrimaryClip => {
                bool_u64(self.clipboard.set_primary_clip_handle(x[2]))
            }
            ServiceOp::ClipboardGetPrimaryClip => self.clipboard.primary_clip_handle(),
            ServiceOp::ClipboardHasPrimaryClip => bool_u64(self.clipboard.has_primary_clip()),
            ServiceOp::ClipboardClearPrimaryClip => {
                self.clipboard.clear_primary_clip();
                0
            }
            ServiceOp::LocationGetLastKnownLocation => {
                let provider = reg_str(&x, 2, mem).unwrap_or_default();
                let fix = self.location.get_last_known_location(&provider).cloned();
                match fix {
                    Some(fix) => self.location.store_location(fix),
                    None => 0,
                }
            }
            ServiceOp::LocationIsProviderEnabled => {
                let provider = reg_str(&x, 2, mem).unwrap_or_default();
                bool_u64(self.location.is_provider_enabled(&provider))
            }
            ServiceOp::LocationRequestUpdates => {
                let provider = reg_str(&x, 2, mem).unwrap_or_default();
                let min_time_ms = x[3];
                let min_distance_m = f32::from_bits(x[4] as u32);
                self.location
                    .request_location_updates(&provider, min_time_ms, min_distance_m)
                    .unwrap_or(0)
            }
            ServiceOp::LocationRemoveUpdates => bool_u64(self.location.remove_updates(x[2])),
            ServiceOp::LocationSimulateFix => {
                let provider = reg_str(&x, 2, mem).unwrap_or_default();
                let latitude = f64::from_bits(x[3]);
                let longitude = f64::from_bits(x[4]);
                let accuracy_m = f32::from_bits(x[5] as u32);
                self.location
                    .simulate_fix(&provider, latitude, longitude, accuracy_m)
                    .unwrap_or(0) as u64
            }
            ServiceOp::LocationNextUpdate => self.location.next_update_handle(),
            ServiceOp::LocationGetLatitude => match self.location.location(x[1]) {
                Some(fix) => fix.latitude.to_bits(),
                None => 0,
            },
            ServiceOp::LocationGetLongitude => match self.location.location(x[1]) {
                Some(fix) => fix.longitude.to_bits(),
                None => 0,
            },
            ServiceOp::LocationGetProvider => {
                let provider = self.location.location(x[1]).map(|f| f.provider.clone());
                match provider {
                    Some(provider) => guest_string(mem, &provider),
                    None => 0,
                }
            }
            ServiceOp::NotificationNew => {
                let title = reg_str(&x, 2, mem).unwrap_or_default();
                let text = reg_str(&x, 3, mem).unwrap_or_default();
                self.notifications.draft_notification(&title, &text)
            }
            ServiceOp::NotificationSetChannelId => {
                let channel = reg_str(&x, 2, mem);
                match self.notifications.draft_mut(x[1]) {
                    Some(draft) => {
                        draft.channel_id = channel;
                        1
                    }
                    None => 0,
                }
            }
            ServiceOp::NotificationSetOngoing => match self.notifications.draft_mut(x[1]) {
                Some(draft) => {
                    draft.ongoing = x[2] != 0;
                    1
                }
                None => 0,
            },
            ServiceOp::NotificationSetAutoCancel => match self.notifications.draft_mut(x[1]) {
                Some(draft) => {
                    draft.auto_cancel = x[2] != 0;
                    1
                }
                None => 0,
            },
            ServiceOp::NotificationManagerNotify => {
                let draft = self.notifications.draft(x[3]).cloned();
                let posted = match draft {
                    Some(draft) => {
                        let notification = Notification {
                            package: self.current_package.clone(),
                            id: x[2] as i32,
                            tag: None,
                            channel_id: draft.channel_id,
                            title: draft.title,
                            text: draft.text,
                            importance: draft.importance,
                            ongoing: draft.ongoing,
                            auto_cancel: draft.auto_cancel,
                            when_ms: 0,
                        };
                        self.notifications.notify(notification)
                    }
                    None => false,
                };
                bool_u64(posted)
            }
            ServiceOp::NotificationManagerNotifyTagged => {
                let tag = reg_str(&x, 2, mem);
                let id = x[3] as i32;
                let draft = self.notifications.draft(x[4]).cloned();
                let posted = match draft {
                    Some(draft) => {
                        let notification = Notification {
                            package: self.current_package.clone(),
                            id,
                            tag,
                            channel_id: draft.channel_id,
                            title: draft.title,
                            text: draft.text,
                            importance: draft.importance,
                            ongoing: draft.ongoing,
                            auto_cancel: draft.auto_cancel,
                            when_ms: 0,
                        };
                        self.notifications.notify(notification)
                    }
                    None => false,
                };
                bool_u64(posted)
            }
            ServiceOp::NotificationManagerCancel => {
                let package = self.current_package.clone();
                bool_u64(self.notifications.cancel(&package, None, x[2] as i32))
            }
            ServiceOp::NotificationManagerCancelTagged => {
                let tag = reg_str(&x, 2, mem);
                let package = self.current_package.clone();
                bool_u64(
                    self.notifications
                        .cancel(&package, tag.as_deref(), x[3] as i32),
                )
            }
            ServiceOp::NotificationManagerActiveCount => self.notifications.active_count() as u64,
        };
        Some(ret)
    }
}
