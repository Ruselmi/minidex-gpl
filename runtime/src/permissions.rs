// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.5 runtime permissions and notifications.
//!
//! This module models the two pieces of Android state a running app touches
//! through `PackageManager`/`ActivityCompat` and `NotificationManager`:
//!
//! * `PermissionStore` holds per-package runtime permission grants, can be
//!   persisted as JSON and answers `checkPermission`/`checkSelfPermission`.
//!   `RequestRegistry` tracks in-flight runtime permission requests by id and
//!   delivers the user's decision back as a callback result.
//! * `NotificationManager` holds the per-app channel table and active
//!   notifications, validating channel ids/importance the way Android 8+
//!   does before posting, and exposes notifications in the order the system
//!   shades them (priority, then timestamp, then id).

use std::collections::BTreeMap;
use std::fmt;

pub const PERMISSION_GRANTED: i32 = 0;
pub const PERMISSION_DENIED: i32 = -1;

// ---------------------------------------------------------------------------
// Permission catalogue
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProtectionLevel {
    Normal,
    Dangerous,
    Signature,
    Special,
    Unknown,
}

/// Android runtime (dangerous) permissions, grouped as the platform groups
/// them for the runtime permission dialog.
pub const DANGEROUS_PERMISSIONS: &[(&str, &str)] = &[
    ("android.permission.CAMERA", "camera"),
    ("android.permission.ACCESS_FINE_LOCATION", "location"),
    ("android.permission.ACCESS_COARSE_LOCATION", "location"),
    ("android.permission.ACCESS_BACKGROUND_LOCATION", "location"),
    ("android.permission.READ_EXTERNAL_STORAGE", "storage"),
    ("android.permission.WRITE_EXTERNAL_STORAGE", "storage"),
    ("android.permission.READ_MEDIA_IMAGES", "storage"),
    ("android.permission.READ_MEDIA_VIDEO", "storage"),
    ("android.permission.READ_MEDIA_AUDIO", "storage"),
    ("android.permission.READ_MEDIA_VISUAL_USER_SELECTED", "storage"),
    ("android.permission.ACCESS_MEDIA_LOCATION", "storage"),
    ("android.permission.POST_NOTIFICATIONS", "notifications"),
    ("android.permission.READ_CONTACTS", "contacts"),
    ("android.permission.WRITE_CONTACTS", "contacts"),
    ("android.permission.GET_ACCOUNTS", "contacts"),
    ("android.permission.RECORD_AUDIO", "microphone"),
    ("android.permission.READ_CALENDAR", "calendar"),
    ("android.permission.WRITE_CALENDAR", "calendar"),
    ("android.permission.READ_CALL_LOG", "call_log"),
    ("android.permission.WRITE_CALL_LOG", "call_log"),
    ("android.permission.CALL_PHONE", "phone"),
    ("android.permission.READ_PHONE_STATE", "phone"),
    ("android.permission.READ_PHONE_NUMBERS", "phone"),
    ("android.permission.ANSWER_PHONE_CALLS", "phone"),
    ("android.permission.USE_SIP", "phone"),
    ("android.permission.ACCEPT_HANDOVER", "phone"),
    ("android.permission.ADD_VOICEMAIL", "phone"),
    ("android.permission.SEND_SMS", "sms"),
    ("android.permission.RECEIVE_SMS", "sms"),
    ("android.permission.READ_SMS", "sms"),
    ("android.permission.RECEIVE_MMS", "sms"),
    ("android.permission.RECEIVE_WAP_PUSH", "sms"),
    ("android.permission.BODY_SENSORS", "sensors"),
    ("android.permission.BODY_SENSORS_BACKGROUND", "sensors"),
    ("android.permission.ACTIVITY_RECOGNITION", "activity_recognition"),
    ("android.permission.BLUETOOTH_SCAN", "nearby_devices"),
    ("android.permission.BLUETOOTH_CONNECT", "nearby_devices"),
    ("android.permission.BLUETOOTH_ADVERTISE", "nearby_devices"),
    ("android.permission.NEARBY_WIFI_DEVICES", "nearby_devices"),
    ("android.permission.UWB_RANGING", "nearby_devices"),
];

/// Install-time (normal) permissions: granted automatically when the package
/// is installed and never shown in a runtime dialog.
pub const NORMAL_PERMISSIONS: &[&str] = &[
    "android.permission.INTERNET",
    "android.permission.ACCESS_NETWORK_STATE",
    "android.permission.ACCESS_WIFI_STATE",
    "android.permission.CHANGE_WIFI_STATE",
    "android.permission.CHANGE_NETWORK_STATE",
    "android.permission.VIBRATE",
    "android.permission.WAKE_LOCK",
    "android.permission.RECEIVE_BOOT_COMPLETED",
    "android.permission.FOREGROUND_SERVICE",
    "android.permission.SET_WALLPAPER",
    "android.permission.EXPAND_STATUS_BAR",
    "android.permission.MODIFY_AUDIO_SETTINGS",
    "android.permission.BLUETOOTH",
    "android.permission.BLUETOOTH_ADMIN",
    "android.permission.NFC",
    "android.permission.USE_BIOMETRIC",
    "android.permission.USE_FINGERPRINT",
    "android.permission.REORDER_TASKS",
    "android.permission.KILL_BACKGROUND_PROCESSES",
    "android.permission.DISABLE_KEYGUARD",
    "android.permission.READ_SYNC_SETTINGS",
    "android.permission.WRITE_SYNC_SETTINGS",
    "android.permission.AUTHENTICATE_ACCOUNTS",
    "android.permission.CHANGE_WIFI_MULTICAST_STATE",
    "android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK",
    "android.permission.FOREGROUND_SERVICE_LOCATION",
];

/// Signature/privileged permissions that may appear in a manifest but can
/// never be granted to a third-party package.
pub const SIGNATURE_PERMISSIONS: &[&str] = &[
    "android.permission.INSTALL_PACKAGES",
    "android.permission.DELETE_PACKAGES",
    "android.permission.WRITE_SECURE_SETTINGS",
    "android.permission.BIND_NOTIFICATION_LISTENER_SERVICE",
    "android.permission.BIND_ACCESSIBILITY_SERVICE",
    "android.permission.BIND_DEVICE_ADMIN",
    "android.permission.STATUS_BAR_SERVICE",
    "android.permission.SHUTDOWN",
    "android.permission.REBOOT",
];

/// AppOps-backed "special" permissions requiring a settings toggle rather
/// than a runtime dialog.
pub const SPECIAL_PERMISSIONS: &[&str] = &[
    "android.permission.MANAGE_EXTERNAL_STORAGE",
    "android.permission.SYSTEM_ALERT_WINDOW",
    "android.permission.REQUEST_INSTALL_PACKAGES",
    "android.permission.PACKAGE_USAGE_STATS",
    "android.permission.SCHEDULE_EXACT_ALARM",
    "android.permission.USE_EXACT_ALARM",
    "android.permission.WRITE_SETTINGS",
    "android.permission.ACCESS_NOTIFICATION_POLICY",
    "android.permission.QUERY_ALL_PACKAGES",
    "android.permission.MANAGE_MEDIA",
];

/// Canonicalize a permission name. Accepts the full `android.permission.X`
/// form, a bare uppercase name (`CAMERA`), a lowercase alias (`camera`) or a
/// fully-qualified custom permission (`com.example.PERM`).
pub fn normalize_permission(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    for (name, _) in DANGEROUS_PERMISSIONS {
        if name.eq_ignore_ascii_case(trimmed) || name.eq_ignore_ascii_case(&format!("android.permission.{trimmed}")) {
            return (*name).to_string();
        }
    }
    for name in NORMAL_PERMISSIONS {
        if name.eq_ignore_ascii_case(trimmed) || name.eq_ignore_ascii_case(&format!("android.permission.{trimmed}")) {
            return (*name).to_string();
        }
    }
    for name in SIGNATURE_PERMISSIONS {
        if name.eq_ignore_ascii_case(trimmed) || name.eq_ignore_ascii_case(&format!("android.permission.{trimmed}")) {
            return (*name).to_string();
        }
    }
    for name in SPECIAL_PERMISSIONS {
        if name.eq_ignore_ascii_case(trimmed) || name.eq_ignore_ascii_case(&format!("android.permission.{trimmed}")) {
            return (*name).to_string();
        }
    }
    if trimmed.contains('.') {
        trimmed.to_string()
    } else {
        format!("android.permission.{}", trimmed.to_ascii_uppercase())
    }
}

pub fn protection_level(permission: &str) -> ProtectionLevel {
    let name = normalize_permission(permission);
    if DANGEROUS_PERMISSIONS.iter().any(|(p, _)| *p == name) {
        ProtectionLevel::Dangerous
    } else if NORMAL_PERMISSIONS.contains(&name.as_str()) {
        ProtectionLevel::Normal
    } else if SIGNATURE_PERMISSIONS.contains(&name.as_str()) {
        ProtectionLevel::Signature
    } else if SPECIAL_PERMISSIONS.contains(&name.as_str()) {
        ProtectionLevel::Special
    } else {
        ProtectionLevel::Unknown
    }
}

pub fn is_dangerous_permission(permission: &str) -> bool {
    protection_level(permission) == ProtectionLevel::Dangerous
}

pub fn is_normal_permission(permission: &str) -> bool {
    protection_level(permission) == ProtectionLevel::Normal
}

/// Runtime permission group for a dangerous permission, if any.
pub fn permission_group(permission: &str) -> Option<&'static str> {
    let name = normalize_permission(permission);
    DANGEROUS_PERMISSIONS
        .iter()
        .find(|(p, _)| *p == name)
        .map(|(_, group)| *group)
}

pub fn dangerous_permissions() -> Vec<&'static str> {
    DANGEROUS_PERMISSIONS.iter().map(|(p, _)| *p).collect()
}

/// Parse the `<uses-permission>` declarations out of a manifest XML string.
/// Both `android:name` and plain `name` attributes are accepted, as are
/// `<uses-permission-sdk-23>` tags. Order is preserved and duplicates removed.
pub fn parse_manifest_permissions(xml: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if xml[i..].starts_with("<!--") {
            match xml[i + 4..].find("-->") {
                Some(end) => {
                    i = i + 4 + end + 3;
                    continue;
                }
                None => break,
            }
        }
        let rest = &xml[i + 1..];
        let tag_name_len = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        let tag_name = &rest[..tag_name_len];
        if tag_name == "uses-permission" || tag_name == "uses-permission-sdk-23" {
            let tag_end = match rest.find('>') {
                Some(e) => e,
                None => break,
            };
            let tag = &rest[..tag_end];
            if let Some(name) = extract_name_attribute(tag) {
                let normalized = normalize_permission(&name);
                if !normalized.is_empty() && !out.contains(&normalized) {
                    out.push(normalized);
                }
            }
            i = i + 1 + tag_end + 1;
            continue;
        }
        i += 1;
    }
    out
}

fn extract_name_attribute(tag: &str) -> Option<String> {
    let b = tag.as_bytes();
    let mut i = 0usize;
    while i + 5 <= b.len() {
        if &tag[i..i + 5] == "name=" {
            let boundary_ok = i == 0 || !b[i - 1].is_ascii_alphanumeric() && b[i - 1] != b'_';
            if boundary_ok {
                let mut start = i + 5;
                while start < b.len() && b[start].is_ascii_whitespace() {
                    start += 1;
                }
                if start < b.len() && (b[start] == b'"' || b[start] == b'\'') {
                    let quote = b[start] as char;
                    if let Some(end) = tag[start + 1..].find(quote) {
                        return Some(tag[start + 1..start + 1 + end].trim().to_string());
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Permissions requested by a manifest, split by protection level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManifestPermissions {
    pub uses_permissions: Vec<String>,
}

impl ManifestPermissions {
    pub fn parse(xml: &str) -> Self {
        ManifestPermissions {
            uses_permissions: parse_manifest_permissions(xml),
        }
    }

    pub fn from_permissions(perms: &[&str]) -> Self {
        let mut uses_permissions: Vec<String> = Vec::new();
        for p in perms {
            let n = normalize_permission(p);
            if !n.is_empty() && !uses_permissions.contains(&n) {
                uses_permissions.push(n);
            }
        }
        ManifestPermissions { uses_permissions }
    }

    pub fn requested(&self) -> &[String] {
        &self.uses_permissions
    }

    pub fn is_declared(&self, permission: &str) -> bool {
        let name = normalize_permission(permission);
        self.uses_permissions.iter().any(|p| *p == name)
    }

    pub fn dangerous(&self) -> Vec<String> {
        self.uses_permissions
            .iter()
            .filter(|p| is_dangerous_permission(p))
            .cloned()
            .collect()
    }

    pub fn normal(&self) -> Vec<String> {
        self.uses_permissions
            .iter()
            .filter(|p| is_normal_permission(p))
            .cloned()
            .collect()
    }

    /// True when the permission has to be requested at runtime (declared and
    /// dangerous).
    pub fn requires_runtime_grant(&self, permission: &str) -> bool {
        self.is_declared(permission) && is_dangerous_permission(permission)
    }
}

// ---------------------------------------------------------------------------
// Permission state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionRecord {
    pub granted: bool,
    /// The runtime dialog has been shown at least once.
    pub requested: bool,
    /// How many times the user denied a request.
    pub denial_count: u32,
    /// The user picked "don't ask again" (or denied twice).
    pub permanently_denied: bool,
    /// The state was changed explicitly by the user/settings, not auto-granted.
    pub user_set: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionError {
    EmptyRequest,
    NotDeclared(String),
    NotRequestable(String),
    UnknownRequest(u64),
    DecisionLen { expected: usize, got: usize },
    InvalidJson(String),
}

impl fmt::Display for PermissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PermissionError::EmptyRequest => write!(f, "permission request is empty"),
            PermissionError::NotDeclared(p) => write!(f, "permission not declared in manifest: {p}"),
            PermissionError::NotRequestable(p) => write!(f, "permission is not a runtime permission: {p}"),
            PermissionError::UnknownRequest(id) => write!(f, "unknown permission request id {id}"),
            PermissionError::DecisionLen { expected, got } => {
                write!(f, "decision has {got} entries, expected {expected}")
            }
            PermissionError::InvalidJson(msg) => write!(f, "invalid permission store JSON: {msg}"),
        }
    }
}

impl std::error::Error for PermissionError {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionStore {
    packages: BTreeMap<String, BTreeMap<String, PermissionRecord>>,
}

impl PermissionStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn record_mut(&mut self, package: &str, permission: &str) -> &mut PermissionRecord {
        self.packages
            .entry(package.to_string())
            .or_default()
            .entry(normalize_permission(permission))
            .or_default()
    }

    pub fn record(&self, package: &str, permission: &str) -> Option<&PermissionRecord> {
        self.packages
            .get(package)
            .and_then(|perms| perms.get(&normalize_permission(permission)))
    }

    /// Grant a permission as an explicit user/system action.
    pub fn grant(&mut self, package: &str, permission: &str) {
        let key = normalize_permission(permission);
        if key.is_empty() {
            return;
        }
        let rec = self.record_mut(package, &key);
        rec.granted = true;
        rec.requested = true;
        rec.denial_count = 0;
        rec.permanently_denied = false;
        rec.user_set = true;
    }

    /// Auto-grant an install-time permission while installing a package.
    pub fn grant_install_time(&mut self, package: &str, permission: &str) {
        let key = normalize_permission(permission);
        if key.is_empty() {
            return;
        }
        let rec = self.record_mut(package, &key);
        rec.granted = true;
        rec.permanently_denied = false;
    }

    /// Revoke a previously granted permission (user revoked it in settings).
    pub fn revoke(&mut self, package: &str, permission: &str) {
        let key = normalize_permission(permission);
        if key.is_empty() {
            return;
        }
        let rec = self.record_mut(package, &key);
        rec.granted = false;
        rec.requested = true;
        rec.permanently_denied = false;
        rec.user_set = true;
    }

    /// Record a denied runtime request. Second denial counts as "don't ask
    /// again" (the Android behaviour for the second denial).
    pub fn record_denial(&mut self, package: &str, permission: &str) {
        let key = normalize_permission(permission);
        if key.is_empty() {
            return;
        }
        let rec = self.record_mut(package, &key);
        rec.granted = false;
        rec.requested = true;
        rec.user_set = true;
        rec.denial_count = rec.denial_count.saturating_add(1);
        if rec.denial_count >= 2 {
            rec.permanently_denied = true;
        }
    }

    /// `PackageManager.checkPermission` / `Context.checkSelfPermission`
    /// semantics: `PERMISSION_GRANTED` (0) or `PERMISSION_DENIED` (-1).
    pub fn check(&self, package: &str, permission: &str) -> i32 {
        if self.is_granted(package, permission) {
            PERMISSION_GRANTED
        } else {
            PERMISSION_DENIED
        }
    }

    pub fn is_granted(&self, package: &str, permission: &str) -> bool {
        self.record(package, permission).map(|r| r.granted).unwrap_or(false)
    }

    /// Approximate `Activity.shouldShowRequestPermissionRationale`: true only
    /// after a first denial of a runtime permission, before the "don't ask
    /// again" state is reached.
    pub fn should_show_rationale(&self, package: &str, permission: &str) -> bool {
        if !is_dangerous_permission(permission) {
            return false;
        }
        match self.record(package, permission) {
            Some(rec) => {
                rec.requested && !rec.granted && !rec.permanently_denied && rec.denial_count < 2
            }
            None => false,
        }
    }

    /// Install a package from its manifest. Normal permissions are granted at
    /// install time; dangerous permissions stay denied unless a previous
    /// record (persisted across reboot) already grants them.
    pub fn install_package(&mut self, package: &str, manifest: &ManifestPermissions) {
        for perm in manifest.normal() {
            self.grant_install_time(package, &perm);
        }
        self.packages.entry(package.to_string()).or_default();
    }

    pub fn uninstall_package(&mut self, package: &str) -> bool {
        self.packages.remove(package).is_some()
    }

    pub fn packages(&self) -> Vec<&str> {
        self.packages.keys().map(|s| s.as_str()).collect()
    }

    pub fn package_permissions(&self, package: &str) -> Vec<(String, PermissionRecord)> {
        self.packages
            .get(package)
            .map(|perms| {
                perms
                    .iter()
                    .map(|(name, rec)| (name.clone(), rec.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn clear(&mut self) {
        self.packages.clear();
    }

    // -- persistence -------------------------------------------------------

    pub fn to_json(&self) -> String {
        let mut out = String::new();
        out.push_str("{\"version\":1,\"packages\":{");
        let mut first_pkg = true;
        for (package, perms) in &self.packages {
            if !first_pkg {
                out.push(',');
            }
            first_pkg = false;
            out.push('"');
            out.push_str(&json_escape(package));
            out.push_str("\":{");
            let mut first_perm = true;
            for (perm, rec) in perms {
                if !first_perm {
                    out.push(',');
                }
                first_perm = false;
                out.push('"');
                out.push_str(&json_escape(perm));
                out.push_str("\":{");
                out.push_str(&format!(
                    "\"granted\":{},\"requested\":{},\"denial_count\":{},\"permanently_denied\":{},\"user_set\":{}",
                    rec.granted, rec.requested, rec.denial_count, rec.permanently_denied, rec.user_set
                ));
                out.push('}');
            }
            out.push('}');
        }
        out.push_str("}}");
        out
    }

    pub fn from_json(json: &str) -> Result<Self, PermissionError> {
        let value = JsonParser::new(json)
            .parse_value()
            .map_err(PermissionError::InvalidJson)?;
        let root = value
            .as_obj()
            .ok_or_else(|| PermissionError::InvalidJson("root is not an object".into()))?;
        if let Some(version) = root.get("version") {
            match version.as_u32() {
                Some(1) => {}
                _ => return Err(PermissionError::InvalidJson("unsupported version".into())),
            }
        }
        let packages = root
            .get("packages")
            .and_then(|v| v.as_obj())
            .ok_or_else(|| PermissionError::InvalidJson("missing packages".into()))?;
        let mut store = PermissionStore::new();
        for (package, perms_value) in packages {
            let perms = perms_value
                .as_obj()
                .ok_or_else(|| PermissionError::InvalidJson("package entry is not an object".into()))?;
            for (perm, rec_value) in perms {
                let rec_obj = rec_value
                    .as_obj()
                    .ok_or_else(|| PermissionError::InvalidJson("permission entry is not an object".into()))?;
                let mut rec = PermissionRecord::default();
                if let Some(v) = rec_obj.get("granted") {
                    rec.granted = v
                        .as_bool()
                        .ok_or_else(|| PermissionError::InvalidJson("granted not a bool".into()))?;
                }
                if let Some(v) = rec_obj.get("requested") {
                    rec.requested = v
                        .as_bool()
                        .ok_or_else(|| PermissionError::InvalidJson("requested not a bool".into()))?;
                }
                if let Some(v) = rec_obj.get("denial_count") {
                    rec.denial_count = v
                        .as_u32()
                        .ok_or_else(|| PermissionError::InvalidJson("denial_count not a number".into()))?;
                }
                if let Some(v) = rec_obj.get("permanently_denied") {
                    rec.permanently_denied = v
                        .as_bool()
                        .ok_or_else(|| PermissionError::InvalidJson("permanently_denied not a bool".into()))?;
                }
                if let Some(v) = rec_obj.get("user_set") {
                    rec.user_set = v
                        .as_bool()
                        .ok_or_else(|| PermissionError::InvalidJson("user_set not a bool".into()))?;
                }
                store
                    .packages
                    .entry(package.clone())
                    .or_default()
                    .insert(normalize_permission(perm), rec);
            }
        }
        Ok(store)
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Minimal JSON reader (the crate has no serde dependency)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonValue>),
    Obj(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    fn as_obj(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            JsonValue::Obj(map) => Some(map),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_u32(&self) -> Option<u32> {
        match self {
            JsonValue::Num(n) if *n >= 0.0 && n.fract() == 0.0 && *n <= u32::MAX as f64 => {
                Some(*n as u32)
            }
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
        JsonParser {
            src,
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonValue, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => Ok(JsonValue::Str(self.parse_string()?)),
            Some(b't') => self.literal("true", JsonValue::Bool(true)),
            Some(b'f') => self.literal("false", JsonValue::Bool(false)),
            Some(b'n') => self.literal("null", JsonValue::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.parse_number(),
            Some(c) => Err(format!("unexpected byte '{}' at {}", c as char, self.pos)),
            None => Err("unexpected end of input".into()),
        }
    }

    fn literal(&mut self, word: &str, value: JsonValue) -> Result<JsonValue, String> {
        if self.src[self.pos..].starts_with(word) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(format!("invalid literal at {}", self.pos))
        }
    }

    fn parse_number(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-') {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.src[start..self.pos]
            .parse::<f64>()
            .map(JsonValue::Num)
            .map_err(|_| format!("invalid number at {start}"))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("expected string at {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return Err("unterminated string".into()),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    match self.peek() {
                        Some(b'"') => out.push('"'),
                        Some(b'\\') => out.push('\\'),
                        Some(b'/') => out.push('/'),
                        Some(b'n') => out.push('\n'),
                        Some(b'r') => out.push('\r'),
                        Some(b't') => out.push('\t'),
                        Some(b'b') => out.push('\u{0008}'),
                        Some(b'f') => out.push('\u{000c}'),
                        Some(b'u') => {
                            self.pos += 1;
                            if self.pos + 4 > self.bytes.len() {
                                return Err("short unicode escape".into());
                            }
                            let hex = &self.src[self.pos..self.pos + 4];
                            let code = u32::from_str_radix(hex, 16)
                                .map_err(|_| "invalid unicode escape".to_string())?;
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                            self.pos += 4;
                            continue;
                        }
                        _ => return Err("invalid escape".into()),
                    }
                    self.pos += 1;
                }
                Some(c) if c < 0x20 => return Err("control character in string".into()),
                Some(_) => {
                    let ch = self.src[self.pos..].chars().next().unwrap();
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    fn parse_array(&mut self) -> Result<JsonValue, String> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Arr(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Arr(items));
                }
                _ => return Err(format!("expected ',' or ']' at {}", self.pos)),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, String> {
        self.pos += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Obj(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("expected ':' at {}", self.pos));
            }
            self.pos += 1;
            let value = self.parse_value()?;
            map.insert(key, value);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Obj(map));
                }
                _ => return Err(format!("expected ',' or '}}' at {}", self.pos)),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Runtime permission requests
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRequest {
    pub request_id: u64,
    pub package: String,
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionRequestResult {
    pub request_id: u64,
    pub package: String,
    /// One entry per requested permission in request order: `(permission,
    /// PERMISSION_GRANTED | PERMISSION_DENIED)`.
    pub results: Vec<(String, i32)>,
}

impl PermissionRequestResult {
    pub fn granted(&self, permission: &str) -> bool {
        let name = normalize_permission(permission);
        self.results
            .iter()
            .find(|(p, _)| *p == name)
            .map(|(_, code)| *code == PERMISSION_GRANTED)
            .unwrap_or(false)
    }

    pub fn all_granted(&self) -> bool {
        self.results.iter().all(|(_, code)| *code == PERMISSION_GRANTED)
    }
}

#[derive(Clone, Debug, Default)]
pub struct RequestRegistry {
    next_id: u64,
    pending: BTreeMap<u64, PendingRequest>,
    completed: BTreeMap<u64, PermissionRequestResult>,
}

impl RequestRegistry {
    pub fn new() -> Self {
        RequestRegistry {
            next_id: 1,
            pending: BTreeMap::new(),
            completed: BTreeMap::new(),
        }
    }

    /// Register a runtime permission request. Every permission must be
    /// declared in the manifest and be a dangerous permission, matching the
    /// platform's behaviour of throwing for non-runtime permissions.
    pub fn create_request(
        &mut self,
        package: &str,
        permissions: &[String],
        manifest: &ManifestPermissions,
    ) -> Result<PendingRequest, PermissionError> {
        let mut normalized: Vec<String> = Vec::new();
        for perm in permissions {
            let name = normalize_permission(perm);
            if name.is_empty() {
                continue;
            }
            if !manifest.is_declared(&name) {
                return Err(PermissionError::NotDeclared(name));
            }
            if !is_dangerous_permission(&name) {
                return Err(PermissionError::NotRequestable(name));
            }
            if !normalized.contains(&name) {
                normalized.push(name);
            }
        }
        if normalized.is_empty() {
            return Err(PermissionError::EmptyRequest);
        }
        let request_id = self.next_id;
        self.next_id += 1;
        let request = PendingRequest {
            request_id,
            package: package.to_string(),
            permissions: normalized,
        };
        self.pending.insert(request_id, request.clone());
        Ok(request)
    }

    pub fn pending(&self, request_id: u64) -> Option<&PendingRequest> {
        self.pending.get(&request_id)
    }

    pub fn pending_requests(&self) -> Vec<PendingRequest> {
        self.pending.values().cloned().collect()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Deliver the user's decision for a pending request, updating the store
    /// and moving the request into the completed-result table.
    pub fn deliver_decision(
        &mut self,
        store: &mut PermissionStore,
        request_id: u64,
        grants: &[bool],
    ) -> Result<PermissionRequestResult, PermissionError> {
        let request = self
            .pending
            .get(&request_id)
            .cloned()
            .ok_or(PermissionError::UnknownRequest(request_id))?;
        if grants.len() != request.permissions.len() {
            return Err(PermissionError::DecisionLen {
                expected: request.permissions.len(),
                got: grants.len(),
            });
        }
        self.pending.remove(&request_id);
        let mut results = Vec::with_capacity(request.permissions.len());
        for (perm, granted) in request.permissions.iter().zip(grants.iter()) {
            if *granted {
                store.grant(&request.package, perm);
                results.push((perm.clone(), PERMISSION_GRANTED));
            } else {
                store.record_denial(&request.package, perm);
                results.push((perm.clone(), PERMISSION_DENIED));
            }
        }
        let result = PermissionRequestResult {
            request_id,
            package: request.package,
            results,
        };
        self.completed.insert(request_id, result.clone());
        Ok(result)
    }

    /// Pop the callback result for a finished request (what the runtime
    /// delivers to `onRequestPermissionsResult`).
    pub fn take_result(&mut self, request_id: u64) -> Option<PermissionRequestResult> {
        self.completed.remove(&request_id)
    }

    pub fn peek_result(&self, request_id: u64) -> Option<&PermissionRequestResult> {
        self.completed.get(&request_id)
    }

    pub fn cancel(&mut self, request_id: u64) -> Option<PendingRequest> {
        self.pending.remove(&request_id)
    }

    pub fn cancel_all(&mut self) -> usize {
        let n = self.pending.len();
        self.pending.clear();
        n
    }
}

/// Convenience facade combining the permission store and request registry —
/// the state a VM keeps per process to back `PackageManager`/`Context`
/// permission natives.
#[derive(Clone, Debug)]
pub struct PermissionController {
    pub store: PermissionStore,
    pub requests: RequestRegistry,
    pub self_package: String,
}

impl Default for PermissionController {
    fn default() -> Self {
        Self::new()
    }
}

impl PermissionController {
    pub fn new() -> Self {
        PermissionController {
            store: PermissionStore::new(),
            requests: RequestRegistry::new(),
            self_package: String::new(),
        }
    }

    pub fn for_package(package: &str) -> Self {
        PermissionController {
            store: PermissionStore::new(),
            requests: RequestRegistry::new(),
            self_package: package.to_string(),
        }
    }

    pub fn set_self_package(&mut self, package: &str) {
        self.self_package = package.to_string();
    }

    pub fn install_package(&mut self, package: &str, manifest: &ManifestPermissions) {
        self.store.install_package(package, manifest);
    }

    /// `PackageManager.checkPermission(permission, package)`.
    pub fn check_permission(&self, package: &str, permission: &str) -> i32 {
        self.store.check(package, permission)
    }

    /// `Context.checkSelfPermission(permission)` for the current app.
    pub fn check_self_permission(&self, permission: &str) -> i32 {
        self.store.check(&self.self_package, permission)
    }

    pub fn grant(&mut self, package: &str, permission: &str) {
        self.store.grant(package, permission);
    }

    pub fn revoke(&mut self, package: &str, permission: &str) {
        self.store.revoke(package, permission);
    }

    pub fn start_request(
        &mut self,
        package: &str,
        permissions: &[String],
        manifest: &ManifestPermissions,
    ) -> Result<PendingRequest, PermissionError> {
        self.requests.create_request(package, permissions, manifest)
    }

    pub fn deliver_decision(
        &mut self,
        request_id: u64,
        grants: &[bool],
    ) -> Result<PermissionRequestResult, PermissionError> {
        self.requests
            .deliver_decision(&mut self.store, request_id, grants)
    }

    pub fn take_result(&mut self, request_id: u64) -> Option<PermissionRequestResult> {
        self.requests.take_result(request_id)
    }

    pub fn should_show_request_permission_rationale(&self, package: &str, permission: &str) -> bool {
        self.store.should_show_rationale(package, permission)
    }
}

// ---------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------

pub const IMPORTANCE_NONE: i32 = 0;
pub const IMPORTANCE_MIN: i32 = 1;
pub const IMPORTANCE_LOW: i32 = 2;
pub const IMPORTANCE_DEFAULT: i32 = 3;
pub const IMPORTANCE_HIGH: i32 = 4;
pub const IMPORTANCE_MAX: i32 = 5;

pub const PRIORITY_MIN: i32 = -2;
pub const PRIORITY_LOW: i32 = -1;
pub const PRIORITY_DEFAULT: i32 = 0;
pub const PRIORITY_HIGH: i32 = 1;
pub const PRIORITY_MAX: i32 = 2;

pub const VISIBILITY_SECRET: i32 = -1;
pub const VISIBILITY_PRIVATE: i32 = 0;
pub const VISIBILITY_PUBLIC: i32 = 1;

pub const MAX_CHANNEL_ID_LEN: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelError {
    EmptyId,
    IdTooLong,
    EmptyName,
    InvalidImportance(i32),
    InvalidVisibility(i32),
}

impl fmt::Display for ChannelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChannelError::EmptyId => write!(f, "notification channel id is empty"),
            ChannelError::IdTooLong => write!(f, "notification channel id is longer than {MAX_CHANNEL_ID_LEN}"),
            ChannelError::EmptyName => write!(f, "notification channel name is empty"),
            ChannelError::InvalidImportance(i) => write!(f, "invalid channel importance {i}"),
            ChannelError::InvalidVisibility(v) => write!(f, "invalid lockscreen visibility {v}"),
        }
    }
}

impl std::error::Error for ChannelError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationChannel {
    pub id: String,
    pub name: String,
    pub description: String,
    pub importance: i32,
    pub sound: Option<String>,
    pub vibration_pattern: Vec<u64>,
    pub show_badge: bool,
    pub lockscreen_visibility: i32,
}

impl NotificationChannel {
    pub fn new(id: &str, name: &str, importance: i32) -> Result<Self, ChannelError> {
        let channel = NotificationChannel {
            id: id.to_string(),
            name: name.to_string(),
            description: String::new(),
            importance,
            sound: None,
            vibration_pattern: Vec::new(),
            show_badge: true,
            lockscreen_visibility: VISIBILITY_PRIVATE,
        };
        channel.validate()?;
        Ok(channel)
    }

    pub fn with_description(mut self, description: &str) -> Self {
        self.description = description.to_string();
        self
    }

    pub fn with_sound(mut self, sound: Option<&str>) -> Self {
        self.sound = sound.map(|s| s.to_string());
        self
    }

    pub fn with_vibration(mut self, pattern: &[u64]) -> Self {
        self.vibration_pattern = pattern.to_vec();
        self
    }

    pub fn with_badge(mut self, show: bool) -> Self {
        self.show_badge = show;
        self
    }

    pub fn with_lockscreen_visibility(mut self, visibility: i32) -> Self {
        self.lockscreen_visibility = visibility;
        self
    }

    pub fn validate(&self) -> Result<(), ChannelError> {
        if self.id.is_empty() {
            return Err(ChannelError::EmptyId);
        }
        if self.id.len() > MAX_CHANNEL_ID_LEN {
            return Err(ChannelError::IdTooLong);
        }
        if self.name.trim().is_empty() {
            return Err(ChannelError::EmptyName);
        }
        if !(IMPORTANCE_NONE..=IMPORTANCE_MAX).contains(&self.importance) {
            return Err(ChannelError::InvalidImportance(self.importance));
        }
        if !(VISIBILITY_SECRET..=VISIBILITY_PUBLIC).contains(&self.lockscreen_visibility) {
            return Err(ChannelError::InvalidVisibility(self.lockscreen_visibility));
        }
        Ok(())
    }

    pub fn are_notifications_enabled(&self) -> bool {
        self.importance != IMPORTANCE_NONE
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationAction {
    pub title: String,
    pub action: String,
}

impl NotificationAction {
    pub fn new(title: &str, action: &str) -> Self {
        NotificationAction {
            title: title.to_string(),
            action: action.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationError {
    MissingChannel(String),
    BlockedChannel(String),
    NotificationsDisabled,
    Invalid(String),
}

impl fmt::Display for NotificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotificationError::MissingChannel(c) => write!(f, "notification channel does not exist: {c}"),
            NotificationError::BlockedChannel(c) => {
                write!(f, "notification channel has importance NONE: {c}")
            }
            NotificationError::NotificationsDisabled => write!(f, "notifications are disabled for this app"),
            NotificationError::Invalid(msg) => write!(f, "invalid notification: {msg}"),
        }
    }
}

impl std::error::Error for NotificationError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: u32,
    pub channel: String,
    pub title: String,
    pub text: String,
    pub priority: i32,
    pub small_icon: Option<String>,
    pub actions: Vec<NotificationAction>,
    pub ongoing: bool,
    pub auto_cancel: bool,
    pub when: u64,
}

impl Notification {
    pub fn new(id: u32, channel: &str, title: &str, text: &str) -> Self {
        Notification {
            id,
            channel: channel.to_string(),
            title: title.to_string(),
            text: text.to_string(),
            priority: PRIORITY_DEFAULT,
            small_icon: None,
            actions: Vec::new(),
            ongoing: false,
            auto_cancel: false,
            when: 0,
        }
    }

    pub fn builder(channel: &str) -> NotificationBuilder {
        NotificationBuilder::new(channel)
    }

    pub fn validate(&self) -> Result<(), NotificationError> {
        if self.channel.trim().is_empty() {
            return Err(NotificationError::Invalid("channel id is empty".into()));
        }
        if self.title.trim().is_empty() {
            return Err(NotificationError::Invalid("title is empty".into()));
        }
        if !(PRIORITY_MIN..=PRIORITY_MAX).contains(&self.priority) {
            return Err(NotificationError::Invalid(format!("priority out of range: {}", self.priority)));
        }
        if let Some(icon) = &self.small_icon {
            if !is_valid_resource_name(icon) {
                return Err(NotificationError::Invalid(format!("bad small icon resource name: {icon}")));
            }
        }
        for action in &self.actions {
            if action.title.trim().is_empty() {
                return Err(NotificationError::Invalid("action title is empty".into()));
            }
            if action.action.trim().is_empty() {
                return Err(NotificationError::Invalid("action intent is empty".into()));
            }
        }
        Ok(())
    }
}

fn is_valid_resource_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

#[derive(Clone, Debug)]
pub struct NotificationBuilder {
    id: u32,
    channel: String,
    title: String,
    text: String,
    priority: i32,
    small_icon: Option<String>,
    actions: Vec<NotificationAction>,
    ongoing: bool,
    auto_cancel: bool,
    when: u64,
}

impl NotificationBuilder {
    pub fn new(channel: &str) -> Self {
        NotificationBuilder {
            id: 0,
            channel: channel.to_string(),
            title: String::new(),
            text: String::new(),
            priority: PRIORITY_DEFAULT,
            small_icon: None,
            actions: Vec::new(),
            ongoing: false,
            auto_cancel: false,
            when: 0,
        }
    }

    pub fn id(mut self, id: u32) -> Self {
        self.id = id;
        self
    }

    pub fn title(mut self, title: &str) -> Self {
        self.title = title.to_string();
        self
    }

    pub fn text(mut self, text: &str) -> Self {
        self.text = text.to_string();
        self
    }

    pub fn priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    pub fn small_icon(mut self, icon: &str) -> Self {
        self.small_icon = Some(icon.to_string());
        self
    }

    pub fn action(mut self, title: &str, action: &str) -> Self {
        self.actions.push(NotificationAction::new(title, action));
        self
    }

    pub fn ongoing(mut self, ongoing: bool) -> Self {
        self.ongoing = ongoing;
        self
    }

    pub fn auto_cancel(mut self, auto_cancel: bool) -> Self {
        self.auto_cancel = auto_cancel;
        self
    }

    pub fn when(mut self, when: u64) -> Self {
        self.when = when;
        self
    }

    pub fn build(self) -> Result<Notification, NotificationError> {
        let notification = Notification {
            id: self.id,
            channel: self.channel,
            title: self.title,
            text: self.text,
            priority: self.priority,
            small_icon: self.small_icon,
            actions: self.actions,
            ongoing: self.ongoing,
            auto_cancel: self.auto_cancel,
            when: self.when,
        };
        notification.validate()?;
        Ok(notification)
    }
}

/// Per-app `NotificationManager` state.
#[derive(Clone, Debug)]
pub struct NotificationManager {
    package: String,
    channels: BTreeMap<String, NotificationChannel>,
    active: BTreeMap<u32, Notification>,
    notifications_enabled: bool,
}

impl NotificationManager {
    pub fn new(package: &str) -> Self {
        NotificationManager {
            package: package.to_string(),
            channels: BTreeMap::new(),
            active: BTreeMap::new(),
            notifications_enabled: true,
        }
    }

    pub fn package(&self) -> &str {
        &self.package
    }

    /// `createNotificationChannel`: creating an existing id replaces its
    /// settings, as on Android.
    pub fn create_notification_channel(&mut self, channel: NotificationChannel) -> Result<(), ChannelError> {
        channel.validate()?;
        self.channels.insert(channel.id.clone(), channel);
        Ok(())
    }

    /// `deleteNotificationChannel`: also drops active notifications posted on
    /// the deleted channel.
    pub fn delete_notification_channel(&mut self, channel_id: &str) -> bool {
        let existed = self.channels.remove(channel_id).is_some();
        if existed {
            self.active.retain(|_, n| n.channel != channel_id);
        }
        existed
    }

    pub fn get_notification_channel(&self, channel_id: &str) -> Option<&NotificationChannel> {
        self.channels.get(channel_id)
    }

    pub fn notification_channels(&self) -> Vec<NotificationChannel> {
        self.channels.values().cloned().collect()
    }

    pub fn set_notifications_enabled(&mut self, enabled: bool) {
        self.notifications_enabled = enabled;
    }

    pub fn notifications_enabled(&self) -> bool {
        self.notifications_enabled
    }

    /// Post (or update, for a duplicate id) a notification. The channel must
    /// exist and not have importance NONE.
    pub fn notify(&mut self, notification: Notification) -> Result<(), NotificationError> {
        notification.validate()?;
        if !self.notifications_enabled {
            return Err(NotificationError::NotificationsDisabled);
        }
        let channel = self
            .channels
            .get(&notification.channel)
            .ok_or_else(|| NotificationError::MissingChannel(notification.channel.clone()))?;
        if !channel.are_notifications_enabled() {
            return Err(NotificationError::BlockedChannel(notification.channel.clone()));
        }
        self.active.insert(notification.id, notification);
        Ok(())
    }

    pub fn cancel(&mut self, id: u32) -> bool {
        self.active.remove(&id).is_some()
    }

    pub fn cancel_all(&mut self) -> usize {
        let n = self.active.len();
        self.active.clear();
        n
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn get_active_notification(&self, id: u32) -> Option<&Notification> {
        self.active.get(&id)
    }

    /// Active notifications in shade order: higher priority first, then newer
    /// timestamp, then lower id.
    pub fn get_active_notifications(&self) -> Vec<&Notification> {
        let mut list: Vec<&Notification> = self.active.values().collect();
        list.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| b.when.cmp(&a.when))
                .then_with(|| a.id.cmp(&b.id))
        });
        list
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_permission_names() {
        assert_eq!(normalize_permission("CAMERA"), "android.permission.CAMERA");
        assert_eq!(normalize_permission("camera"), "android.permission.CAMERA");
        assert_eq!(normalize_permission("android.permission.camera"), "android.permission.CAMERA");
        assert_eq!(normalize_permission("  INTERNET "), "android.permission.INTERNET");
        assert_eq!(normalize_permission("com.example.CUSTOM"), "com.example.CUSTOM");
        assert_eq!(normalize_permission(""), "");
    }

    #[test]
    fn classifies_dangerous_vs_normal() {
        for p in [
            "CAMERA",
            "ACCESS_FINE_LOCATION",
            "READ_EXTERNAL_STORAGE",
            "POST_NOTIFICATIONS",
            "RECORD_AUDIO",
            "READ_CONTACTS",
            "SEND_SMS",
        ] {
            assert!(is_dangerous_permission(p), "{p} should be dangerous");
            assert_eq!(protection_level(p), ProtectionLevel::Dangerous);
        }
        for p in ["INTERNET", "ACCESS_NETWORK_STATE", "VIBRATE", "WAKE_LOCK"] {
            assert!(is_normal_permission(p), "{p} should be normal");
            assert!(!is_dangerous_permission(p));
        }
        assert_eq!(protection_level("INSTALL_PACKAGES"), ProtectionLevel::Signature);
        assert_eq!(protection_level("SYSTEM_ALERT_WINDOW"), ProtectionLevel::Special);
        assert_eq!(protection_level("com.example.NOPE"), ProtectionLevel::Unknown);
        assert_eq!(permission_group("CAMERA"), Some("camera"));
        assert_eq!(permission_group("RECORD_AUDIO"), Some("microphone"));
        assert_eq!(permission_group("INTERNET"), None);
    }

    #[test]
    fn parses_manifest_uses_permission() {
        let xml = r#"
            <manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.app">
                <!-- <uses-permission android:name="android.permission.READ_SMS"/> -->
                <uses-permission android:name="android.permission.INTERNET" />
                <uses-permission android:name='android.permission.CAMERA'/>
                <uses-permission android:name="android.permission.INTERNET"/>
                <uses-permission-sdk-23 android:name="android.permission.POST_NOTIFICATIONS"/>
                <application android:name=".App">
                    <activity android:name=".MainActivity"/>
                </application>
            </manifest>"#;
        let perms = parse_manifest_permissions(xml);
        assert_eq!(
            perms,
            vec![
                "android.permission.INTERNET",
                "android.permission.CAMERA",
                "android.permission.POST_NOTIFICATIONS"
            ]
        );
        let m = ManifestPermissions::parse(xml);
        assert_eq!(m.normal(), vec!["android.permission.INTERNET"]);
        assert_eq!(
            m.dangerous(),
            vec!["android.permission.CAMERA", "android.permission.POST_NOTIFICATIONS"]
        );
        assert!(m.requires_runtime_grant("CAMERA"));
        assert!(!m.requires_runtime_grant("INTERNET"));
        assert!(!m.requires_runtime_grant("RECORD_AUDIO"));
    }

    #[test]
    fn grant_revoke_and_check() {
        let mut store = PermissionStore::new();
        assert_eq!(store.check("com.a", "CAMERA"), PERMISSION_DENIED);
        store.grant("com.a", "CAMERA");
        assert_eq!(store.check("com.a", "CAMERA"), PERMISSION_GRANTED);
        assert_eq!(store.check("com.b", "CAMERA"), PERMISSION_DENIED);
        store.revoke("com.a", "CAMERA");
        assert_eq!(store.check("com.a", "CAMERA"), PERMISSION_DENIED);
        assert!(!store.is_granted("com.a", "android.permission.CAMERA"));
    }

    #[test]
    fn install_auto_grants_only_normal_permissions() {
        let mut ctrl = PermissionController::for_package("com.a");
        let manifest = ManifestPermissions::from_permissions(&["INTERNET", "CAMERA", "POST_NOTIFICATIONS"]);
        ctrl.install_package("com.a", &manifest);
        assert_eq!(ctrl.check_self_permission("INTERNET"), PERMISSION_GRANTED);
        assert_eq!(ctrl.check_self_permission("CAMERA"), PERMISSION_DENIED);
        assert_eq!(ctrl.check_self_permission("POST_NOTIFICATIONS"), PERMISSION_DENIED);
        assert_eq!(ctrl.check_permission("com.a", "INTERNET"), PERMISSION_GRANTED);
        assert_eq!(ctrl.check_permission("com.other", "INTERNET"), PERMISSION_DENIED);
    }

    #[test]
    fn request_flow_grant_and_deny_with_rationale() {
        let mut ctrl = PermissionController::for_package("com.a");
        let manifest = ManifestPermissions::from_permissions(&["CAMERA", "RECORD_AUDIO", "INTERNET"]);
        ctrl.install_package("com.a", &manifest);

        assert!(matches!(
            ctrl.start_request("com.a", &["CAMERA".to_string(), "INTERNET".to_string()], &manifest),
            Err(PermissionError::NotRequestable(_))
        ));
        assert!(matches!(
            ctrl.start_request("com.a", &["READ_SMS".to_string()], &manifest),
            Err(PermissionError::NotDeclared(_))
        ));
        assert!(matches!(
            ctrl.start_request("com.a", &[], &manifest),
            Err(PermissionError::EmptyRequest)
        ));

        let req = ctrl
            .start_request("com.a", &["CAMERA".to_string(), "RECORD_AUDIO".to_string()], &manifest)
            .unwrap();
        assert_eq!(req.request_id, 1);
        assert_eq!(req.permissions, vec!["android.permission.CAMERA", "android.permission.RECORD_AUDIO"]);
        assert_eq!(ctrl.requests.pending_count(), 1);
        assert!(!ctrl.should_show_request_permission_rationale("com.a", "CAMERA"));

        assert!(matches!(
            ctrl.deliver_decision(req.request_id, &[true]),
            Err(PermissionError::DecisionLen { expected: 2, got: 1 })
        ));
        assert_eq!(ctrl.requests.pending_count(), 1);

        let result = ctrl.deliver_decision(req.request_id, &[true, false]).unwrap();
        assert!(result.granted("CAMERA"));
        assert!(!result.granted("RECORD_AUDIO"));
        assert!(!result.all_granted());
        assert_eq!(ctrl.check_self_permission("CAMERA"), PERMISSION_GRANTED);
        assert_eq!(ctrl.check_self_permission("RECORD_AUDIO"), PERMISSION_DENIED);

        // User asked "why" after the first denial.
        assert!(ctrl.should_show_request_permission_rationale("com.a", "RECORD_AUDIO"));
        assert!(!ctrl.should_show_request_permission_rationale("com.a", "CAMERA"));
        assert!(!ctrl.should_show_request_permission_rationale("com.a", "READ_SMS"));

        // Callback result is delivered once via take_result.
        let taken = ctrl.take_result(req.request_id).unwrap();
        assert_eq!(taken.results.len(), 2);
        assert!(ctrl.take_result(req.request_id).is_none());

        // Second denial => don't ask again, rationale disappears.
        let req2 = ctrl
            .start_request("com.a", &["RECORD_AUDIO".to_string()], &manifest)
            .unwrap();
        assert_eq!(req2.request_id, 2);
        let res2 = ctrl.deliver_decision(req2.request_id, &[false]).unwrap();
        assert_eq!(res2.results, vec![("android.permission.RECORD_AUDIO".to_string(), PERMISSION_DENIED)]);
        assert!(!ctrl.should_show_request_permission_rationale("com.a", "RECORD_AUDIO"));
        let rec = ctrl.store.record("com.a", "RECORD_AUDIO").unwrap();
        assert_eq!(rec.denial_count, 2);
        assert!(rec.permanently_denied);

        // Unknown request id.
        assert!(matches!(
            ctrl.deliver_decision(99, &[true]),
            Err(PermissionError::UnknownRequest(99))
        ));
    }

    #[test]
    fn request_cancel_and_cancel_all() {
        let mut ctrl = PermissionController::new();
        let manifest = ManifestPermissions::from_permissions(&["CAMERA", "RECORD_AUDIO"]);
        let a = ctrl.start_request("com.a", &["CAMERA".to_string()], &manifest).unwrap();
        let b = ctrl.start_request("com.a", &["RECORD_AUDIO".to_string()], &manifest).unwrap();
        assert_eq!(a.request_id, 1);
        assert_eq!(b.request_id, 2);
        assert!(ctrl.requests.cancel(a.request_id).is_some());
        assert!(ctrl.requests.cancel(a.request_id).is_none());
        assert_eq!(ctrl.requests.cancel_all(), 1);
        assert_eq!(ctrl.requests.pending_count(), 0);
    }

    #[test]
    fn store_persistence_roundtrip() {
        let mut store = PermissionStore::new();
        store.grant("com.a", "CAMERA");
        store.record_denial("com.a", "RECORD_AUDIO");
        store.grant_install_time("com.a", "INTERNET");
        let json = store.to_json();
        let parsed = PermissionStore::from_json(&json).unwrap();
        assert_eq!(parsed, store);
        assert_eq!(parsed.check("com.a", "CAMERA"), PERMISSION_GRANTED);
        assert_eq!(parsed.record("com.a", "RECORD_AUDIO").unwrap().denial_count, 1);
        assert_eq!(PermissionStore::from_json(&parsed.to_json()).unwrap(), store);
    }

    #[test]
    fn persistence_survives_reboot_and_rejects_garbage() {
        let manifest = ManifestPermissions::from_permissions(&["CAMERA", "INTERNET"]);
        let mut ctrl = PermissionController::for_package("com.a");
        ctrl.install_package("com.a", &manifest);
        let req = ctrl.start_request("com.a", &["CAMERA".to_string()], &manifest).unwrap();
        ctrl.deliver_decision(req.request_id, &[true]).unwrap();

        let saved = ctrl.store.to_json();
        let mut rebooted = PermissionController::for_package("com.a");
        rebooted.store = PermissionStore::from_json(&saved).unwrap();
        rebooted.install_package("com.a", &manifest);
        assert_eq!(rebooted.check_self_permission("CAMERA"), PERMISSION_GRANTED);
        assert_eq!(rebooted.check_self_permission("INTERNET"), PERMISSION_GRANTED);

        assert!(PermissionStore::from_json("not json").is_err());
        assert!(PermissionStore::from_json("{\"version\":9,\"packages\":{}}").is_err());
        assert!(PermissionStore::from_json("{\"version\":1}").is_err());
        assert!(PermissionStore::from_json(&format!("{{\"version\":1,\"packages\":{{\"com.\"q\":{{}}}}}}")).is_err());
    }

    #[test]
    fn json_escapes_special_characters_in_package_names() {
        let mut store = PermissionStore::new();
        store.grant("com.\"weird\"\\pkg", "CAMERA");
        let json = store.to_json();
        let parsed = PermissionStore::from_json(&json).unwrap();
        assert_eq!(parsed.check("com.\"weird\"\\pkg", "CAMERA"), PERMISSION_GRANTED);
    }

    #[test]
    fn notification_channel_validation() {
        assert!(NotificationChannel::new("", "Name", IMPORTANCE_DEFAULT).is_err());
        assert!(NotificationChannel::new("id", "  ", IMPORTANCE_DEFAULT).is_err());
        assert!(NotificationChannel::new("id", "Name", -1).is_err());
        assert!(NotificationChannel::new("id", "Name", 6).is_err());
        let long_id = "x".repeat(MAX_CHANNEL_ID_LEN + 1);
        assert_eq!(NotificationChannel::new(&long_id, "Name", IMPORTANCE_DEFAULT), Err(ChannelError::IdTooLong));
        let ch = NotificationChannel::new("default", "General", IMPORTANCE_DEFAULT)
            .unwrap()
            .with_description("Default channel")
            .with_vibration(&[100, 200])
            .with_badge(false)
            .with_lockscreen_visibility(VISIBILITY_PUBLIC);
        assert_eq!(ch.validate(), Ok(()));
        assert!(ch.are_notifications_enabled());
        assert!(NotificationChannel::new("bad", "Name", IMPORTANCE_DEFAULT)
            .unwrap()
            .with_lockscreen_visibility(5)
            .validate()
            .is_err());
        assert!(!NotificationChannel::new("silent", "Silent", IMPORTANCE_NONE)
            .unwrap()
            .are_notifications_enabled());
    }

    #[test]
    fn notification_builder_and_validation() {
        let n = Notification::builder("messages")
            .id(7)
            .title("Alice")
            .text("Hello")
            .priority(PRIORITY_HIGH)
            .small_icon("ic_stat_message")
            .action("Reply", "com.a.REPLY")
            .ongoing(true)
            .when(500)
            .build()
            .unwrap();
        assert_eq!(n.id, 7);
        assert_eq!(n.channel, "messages");
        assert_eq!(n.priority, PRIORITY_HIGH);
        assert_eq!(n.small_icon.as_deref(), Some("ic_stat_message"));
        assert_eq!(n.actions.len(), 1);
        assert!(n.ongoing);

        assert!(Notification::builder("messages").title("").build().is_err());
        assert!(Notification::builder("").title("T").build().is_err());
        assert!(Notification::builder("messages")
            .title("T")
            .priority(PRIORITY_MAX + 1)
            .build()
            .is_err());
        assert!(Notification::builder("messages")
            .title("T")
            .small_icon("bad/icon")
            .build()
            .is_err());
        assert!(Notification::builder("messages").title("T").action("", "x").build().is_err());
        assert!(Notification::builder("messages").title("T").action("Go", "").build().is_err());
    }

    #[test]
    fn notification_lifecycle() {
        let mut mgr = NotificationManager::new("com.a");
        assert_eq!(mgr.package(), "com.a");
        let channel = NotificationChannel::new("messages", "Messages", IMPORTANCE_HIGH).unwrap();
        mgr.create_notification_channel(channel.clone()).unwrap();
        assert_eq!(mgr.get_notification_channel("messages"), Some(&channel));
        assert_eq!(mgr.notification_channels().len(), 1);

        let n1 = Notification::builder("messages").id(1).title("One").text("first").when(10).build().unwrap();
        mgr.notify(n1.clone()).unwrap();
        assert_eq!(mgr.active_count(), 1);
        assert_eq!(mgr.get_active_notification(1), Some(&n1));

        // Updating an existing id replaces in place rather than duplicating.
        let n1b = Notification::builder("messages").id(1).title("One").text("updated").when(20).build().unwrap();
        mgr.notify(n1b.clone()).unwrap();
        assert_eq!(mgr.active_count(), 1);
        assert_eq!(mgr.get_active_notification(1), Some(&n1b));

        assert!(mgr.cancel(1));
        assert!(!mgr.cancel(1));
        mgr.notify(n1b).unwrap();
        assert_eq!(mgr.cancel_all(), 1);
        assert_eq!(mgr.active_count(), 0);
    }

    #[test]
    fn notification_channel_checks() {
        let mut mgr = NotificationManager::new("com.a");
        let n = Notification::builder("missing").id(1).title("T").build().unwrap();
        assert_eq!(mgr.notify(n.clone()), Err(NotificationError::MissingChannel("missing".into())));

        mgr.create_notification_channel(NotificationChannel::new("quiet", "Quiet", IMPORTANCE_NONE).unwrap())
            .unwrap();
        let quiet = Notification::builder("quiet").id(2).title("T").build().unwrap();
        assert_eq!(mgr.notify(quiet), Err(NotificationError::BlockedChannel("quiet".into())));

        mgr.create_notification_channel(NotificationChannel::new("ok", "OK", IMPORTANCE_DEFAULT).unwrap())
            .unwrap();
        let ok = Notification::builder("ok").id(3).title("T").build().unwrap();
        mgr.notify(ok.clone()).unwrap();
        assert_eq!(mgr.active_count(), 1);

        // Creating a channel with the same id replaces its settings.
        mgr.create_notification_channel(NotificationChannel::new("ok", "Renamed", IMPORTANCE_LOW).unwrap())
            .unwrap();
        assert_eq!(mgr.get_notification_channel("ok").unwrap().name, "Renamed");
        assert_eq!(mgr.notification_channels().len(), 2);

        // Deleting a channel removes its active notifications.
        assert!(mgr.delete_notification_channel("ok"));
        assert!(mgr.get_active_notification(3).is_none());
        assert!(!mgr.delete_notification_channel("ok"));
        assert!(mgr.notify(ok).is_err());

        // App-level notifications switch.
        mgr.create_notification_channel(NotificationChannel::new("ok", "OK", IMPORTANCE_DEFAULT).unwrap())
            .unwrap();
        mgr.set_notifications_enabled(false);
        let n = Notification::builder("ok").id(4).title("T").build().unwrap();
        assert_eq!(mgr.notify(n.clone()), Err(NotificationError::NotificationsDisabled));
        mgr.set_notifications_enabled(true);
        mgr.notify(n).unwrap();
        assert_eq!(mgr.active_count(), 1);
    }

    #[test]
    fn notifications_sort_by_priority_then_time_then_id() {
        let mut mgr = NotificationManager::new("com.a");
        mgr.create_notification_channel(NotificationChannel::new("c", "C", IMPORTANCE_DEFAULT).unwrap())
            .unwrap();
        let low = Notification::builder("c").id(1).title("low").priority(PRIORITY_LOW).when(100).build().unwrap();
        let high = Notification::builder("c").id(2).title("high").priority(PRIORITY_HIGH).when(50).build().unwrap();
        let default_old = Notification::builder("c").id(3).title("old").priority(PRIORITY_DEFAULT).when(10).build().unwrap();
        let default_new = Notification::builder("c").id(4).title("new").priority(PRIORITY_DEFAULT).when(30).build().unwrap();
        let default_new2 = Notification::builder("c").id(5).title("new2").priority(PRIORITY_DEFAULT).when(30).build().unwrap();
        for n in [low, high, default_old, default_new, default_new2] {
            mgr.notify(n).unwrap();
        }
        let ids: Vec<u32> = mgr.get_active_notifications().iter().map(|n| n.id).collect();
        assert_eq!(ids, vec![2, 4, 5, 3, 1]);
    }
}
