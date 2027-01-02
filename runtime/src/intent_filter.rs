// SPDX-License-Identifier: GPL-3.0-or-later
//! Android IntentFilter matching and deep link resolution.
//!
//! This module is host-side and VM-independent. It models the pieces of
//! Android intent routing that a package manager needs:
//!
//! * [`Uri`] / [`DeepLink`] parse hierarchical and opaque URIs, percent-decode
//!   path and query components, and expose query parameters (`+` as space,
//!   repeated keys preserved).
//! * [`IntentFilter`] carries actions, categories, data schemes, authorities
//!   (host, `*.` wildcard subdomain, port), paths (`path`, `pathPrefix`,
//!   `pathPattern` with regex-lite wildcards), MIME types (`type/*`, `*/*`),
//!   `priority` and `autoVerify`.
//! * [`Intent`] carries action, data, MIME type, categories, explicit
//!   component, package restriction and flags. `setData`/`setType` follow
//!   Android's mutually-exclusive semantics.
//! * [`Resolver`] resolves a best match or all matches across multiple
//!   components and multiple intent filters per component, handling explicit
//!   components, `MATCH_DEFAULT_ONLY`, disabled components, exported checks
//!   and component permissions.
//!
//! Matching semantics follow AOSP `IntentFilter.match`: an intent action must
//! be declared by the filter when present; every intent category must be in
//! the filter; data matching requires scheme (case-insensitive, `*` wildcard),
//! authority (exact or `*.` subdomain, optional port with default-port
//! fallback), path and MIME type (wildcards on subtype or both halves) when
//! declared by the filter. A filter that declares data only matches intents
//! that carry data and vice versa.
//!
//! Integration: `apk.rs` can build [`ComponentInfo`] values with
//! [`ComponentInfo::from_manifest`] (which applies Android's exported default:
//! true when the component has intent filters) and then route
//! `queryIntentActivities` / `resolveActivity` through [`Resolver`].

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

// ---------------------------------------------------------------------------
// Common actions and categories
// ---------------------------------------------------------------------------

pub const ACTION_MAIN: &str = "android.intent.action.MAIN";
pub const ACTION_VIEW: &str = "android.intent.action.VIEW";
pub const ACTION_EDIT: &str = "android.intent.action.EDIT";
pub const ACTION_SEND: &str = "android.intent.action.SEND";
pub const ACTION_SENDTO: &str = "android.intent.action.SENDTO";
pub const ACTION_DIAL: &str = "android.intent.action.DIAL";
pub const ACTION_CALL: &str = "android.intent.action.CALL";
pub const ACTION_SEARCH: &str = "android.intent.action.SEARCH";
pub const ACTION_WEB_SEARCH: &str = "android.intent.action.WEB_SEARCH";

pub const CATEGORY_DEFAULT: &str = "android.intent.category.DEFAULT";
pub const CATEGORY_LAUNCHER: &str = "android.intent.category.LAUNCHER";
pub const CATEGORY_HOME: &str = "android.intent.category.HOME";
pub const CATEGORY_BROWSABLE: &str = "android.intent.category.BROWSABLE";
pub const CATEGORY_OPENABLE: &str = "android.intent.category.OPENABLE";

// ---------------------------------------------------------------------------
// Intent flags
// ---------------------------------------------------------------------------

pub const FLAG_GRANT_READ_URI_PERMISSION: u32 = 0x0000_0001;
pub const FLAG_GRANT_WRITE_URI_PERMISSION: u32 = 0x0000_0002;
pub const FLAG_FROM_BACKGROUND: u32 = 0x0000_0004;
pub const FLAG_DEBUG_LOG_RESOLUTION: u32 = 0x0000_0008;
pub const FLAG_EXCLUDE_STOPPED_PACKAGES: u32 = 0x0000_0010;
pub const FLAG_INCLUDE_STOPPED_PACKAGES: u32 = 0x0000_0020;
pub const FLAG_GRANT_PERSISTABLE_URI_PERMISSION: u32 = 0x0000_0040;
pub const FLAG_GRANT_PREFIX_URI_PERMISSION: u32 = 0x0000_0080;
pub const FLAG_ACTIVITY_NO_HISTORY: u32 = 0x4000_0000;
pub const FLAG_ACTIVITY_SINGLE_TOP: u32 = 0x2000_0000;
pub const FLAG_ACTIVITY_NEW_TASK: u32 = 0x1000_0000;
pub const FLAG_ACTIVITY_MULTIPLE_TASK: u32 = 0x0800_0000;
pub const FLAG_ACTIVITY_CLEAR_TOP: u32 = 0x0400_0000;
pub const FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS: u32 = 0x0080_0000;
pub const FLAG_ACTIVITY_CLEAR_TASK: u32 = 0x0000_8000;
pub const FLAG_ACTIVITY_REORDER_TO_FRONT: u32 = 0x0002_0000;
pub const FLAG_ACTIVITY_NO_ANIMATION: u32 = 0x0001_0000;
pub const FLAG_RECEIVER_REGISTERED_ONLY: u32 = 0x4000_0000;
pub const FLAG_RECEIVER_FOREGROUND: u32 = 0x1000_0000;

// ---------------------------------------------------------------------------
// Package manager match flags
// ---------------------------------------------------------------------------

/// Only consider filters that declare `CATEGORY_DEFAULT`.
pub const MATCH_DEFAULT_ONLY: u32 = 0x0001_0000;
/// Include all components, including those not normally visible.
pub const MATCH_ALL: u32 = 0x0002_0000;
pub const MATCH_DISABLED_COMPONENTS: u32 = 0x0000_0200;
pub const MATCH_DISABLED_UNTIL_USED_COMPONENTS: u32 = 0x0000_8000;
pub const MATCH_DIRECT_BOOT_AWARE: u32 = 0x0004_0000;
pub const MATCH_DIRECT_BOOT_UNAWARE: u32 = 0x0008_0000;
pub const MATCH_SYSTEM_ONLY: u32 = 0x0010_0000;
pub const MATCH_INSTANT: u32 = 0x0020_0000;
pub const MATCH_UNINSTALLED_PACKAGES: u32 = 0x0000_2000;
pub const GET_META_DATA: u32 = 0x0000_0080;
pub const GET_RESOLVED_FILTER: u32 = 0x0000_0040;

const DISABLED_MATCH_FLAGS: u32 = MATCH_DISABLED_COMPONENTS | MATCH_DISABLED_UNTIL_USED_COMPONENTS;

/// AOSP `IntentFilter` match result codes.
pub const NO_MATCH_ACTION: i32 = -3;
pub const NO_MATCH_CATEGORY: i32 = -4;
pub const NO_MATCH_TYPE: i32 = -1;
pub const NO_MATCH_DATA: i32 = -2;
pub const MATCH_ADJUSTMENT_NORMAL: i32 = 0x800;

// ---------------------------------------------------------------------------
// Small text helpers
// ---------------------------------------------------------------------------

fn is_valid_scheme(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode `input`. When `plus_as_space` is set, `+` becomes a space
/// (the behaviour of Android's `Uri.getQueryParameter`).
pub fn percent_decode(input: &str, plus_as_space: bool) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b'+' if plus_as_space => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Default port for the well-known schemes Android normalizes for authority
/// matching.
pub fn default_port(scheme: &str) -> Option<u16> {
    match scheme.to_ascii_lowercase().as_str() {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        "ftp" => Some(21),
        "ftps" => Some(990),
        "ssh" => Some(22),
        _ => None,
    }
}

fn split_once_opt<'a>(s: &'a str, ch: char) -> (&'a str, Option<&'a str>) {
    match s.find(ch) {
        Some(i) => (&s[..i], Some(&s[i + ch.len_utf8()..])),
        None => (s, None),
    }
}

// ---------------------------------------------------------------------------
// Uri and DeepLink
// ---------------------------------------------------------------------------

/// Parsed URI with the components Android's intent matching uses.
///
/// Scheme and host are lowercased; the path is percent-decoded; the query
/// string is kept raw so [`Uri::query_pairs`] can decode and split it on
/// demand.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Uri {
    raw: String,
    scheme: Option<String>,
    user_info: Option<String>,
    host: Option<String>,
    port: Option<u16>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
    opaque: Option<String>,
}

fn split_host_port(authority: &str) -> (String, Option<u16>) {
    if let Some(rest) = authority.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let host = rest[..end].to_ascii_lowercase();
            let after = &rest[end + 1..];
            let port = after
                .strip_prefix(':')
                .and_then(|p| p.parse::<u16>().ok());
            return (host, port);
        }
    }
    if let Some((h, p)) = authority.rsplit_once(':') {
        if !h.contains(':') {
            if let Ok(port) = p.parse::<u16>() {
                return (h.to_ascii_lowercase(), Some(port));
            }
            return (h.to_ascii_lowercase(), None);
        }
    }
    (authority.to_ascii_lowercase(), None)
}

impl Uri {
    /// Parse an RFC 3986-style URI or an Android content URI. Infallible:
    /// malformed input yields an empty/partial URI rather than an error.
    pub fn parse(input: &str) -> Uri {
        let raw = input.to_string();
        let (no_fragment, fragment) = split_once_opt(input, '#');
        let (no_query, query) = split_once_opt(no_fragment, '?');
        let fragment = fragment.map(str::to_string);
        let query = query.map(str::to_string);

        let mut scheme = None;
        let mut rest = no_query;
        if let Some(colon) = no_query.find(':') {
            let cand = &no_query[..colon];
            if is_valid_scheme(cand) {
                scheme = Some(cand.to_ascii_lowercase());
                rest = &no_query[colon + 1..];
            }
        }

        let mut user_info = None;
        let mut host = None;
        let mut port = None;
        let mut path = String::new();
        let mut opaque = None;

        if let Some(after) = rest.strip_prefix("//") {
            let (authority, path_part) = match after.find('/') {
                Some(i) => (&after[..i], &after[i..]),
                None => (after, ""),
            };
            let host_port = if let Some(at) = authority.rfind('@') {
                user_info = Some(authority[..at].to_string());
                &authority[at + 1..]
            } else {
                authority
            };
            let (h, p) = split_host_port(host_port);
            if !h.is_empty() {
                host = Some(h);
            }
            port = p;
            path = percent_decode(path_part, false);
        } else if rest.starts_with('/') {
            path = percent_decode(rest, false);
        } else if scheme.is_some() {
            opaque = Some(rest.to_string());
        } else {
            path = percent_decode(rest, false);
        }

        Uri {
            raw,
            scheme,
            user_info,
            host,
            port,
            path,
            query,
            fragment,
            opaque,
        }
    }

    /// The original input string.
    pub fn raw(&self) -> &str {
        &self.raw
    }

    pub fn scheme(&self) -> Option<&str> {
        self.scheme.as_deref()
    }

    pub fn user_info(&self) -> Option<&str> {
        self.user_info.as_deref()
    }

    pub fn host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// Explicit port from the authority, if present.
    pub fn port(&self) -> Option<u16> {
        self.port
    }

    /// Explicit port, or the scheme's default port (http 80, https 443, ...).
    pub fn port_or_default(&self) -> Option<u16> {
        self.port
            .or_else(|| self.scheme.as_deref().and_then(default_port))
    }

    /// `host[:port]` reconstructed from the parsed authority.
    pub fn authority(&self) -> Option<String> {
        let host = self.host.as_ref()?;
        match self.port {
            Some(p) => Some(format!("{host}:{p}")),
            None => Some(host.clone()),
        }
    }

    /// Decoded path (without query or fragment).
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Raw query string without the leading `?`.
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    pub fn fragment(&self) -> Option<&str> {
        self.fragment.as_deref()
    }

    /// Scheme-specific part for opaque URIs such as `mailto:` or `tel:`.
    pub fn opaque(&self) -> Option<&str> {
        self.opaque.as_deref()
    }

    /// True when the URI has an authority or a path rather than an opaque
    /// scheme-specific part.
    pub fn is_hierarchical(&self) -> bool {
        self.opaque.is_none()
    }

    /// Path segments with the leading separator removed (`"/a/b"` → `["a",
    /// "b"]`, `"/"` → `[]`).
    pub fn path_segments(&self) -> Vec<&str> {
        self.path
            .split('/')
            .filter(|seg| !seg.is_empty())
            .collect()
    }

    /// Decoded query parameters in order, including duplicate keys. Both keys
    /// and values are percent-decoded and `+` is treated as a space.
    pub fn query_pairs(&self) -> Vec<(String, String)> {
        let Some(q) = self.query.as_deref() else {
            return Vec::new();
        };
        let mut pairs = Vec::new();
        for part in q.split('&') {
            if part.is_empty() {
                continue;
            }
            let (k, v) = split_once_opt(part, '=');
            pairs.push((
                percent_decode(k, true),
                percent_decode(v.unwrap_or(""), true),
            ));
        }
        pairs
    }

    /// First value for `key`, like Android's `Uri.getQueryParameter`.
    pub fn query_param(&self, key: &str) -> Option<String> {
        self.query_pairs()
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    /// Every value for `key`, in order.
    pub fn query_param_all(&self, key: &str) -> Vec<String> {
        self.query_pairs()
            .into_iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v)
            .collect()
    }

    pub fn has_query_param(&self, key: &str) -> bool {
        self.query_param(key).is_some()
    }

    /// Structured view of this URI as a deep link.
    pub fn deep_link(&self) -> DeepLink {
        DeepLink::from_uri(self.clone())
    }
}

impl fmt::Display for Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl From<&str> for Uri {
    fn from(s: &str) -> Uri {
        Uri::parse(s)
    }
}

impl From<String> for Uri {
    fn from(s: String) -> Uri {
        Uri::parse(&s)
    }
}

/// Parsed deep link: URI components plus eagerly decoded query parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLink {
    pub uri: Uri,
    pub scheme: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub fragment: Option<String>,
}

impl DeepLink {
    pub fn parse(raw: &str) -> DeepLink {
        DeepLink::from_uri(Uri::parse(raw))
    }

    pub fn from_uri(uri: Uri) -> DeepLink {
        let scheme = uri.scheme().map(str::to_string);
        let host = uri.host().map(str::to_string);
        let port = uri.port();
        let path = uri.path().to_string();
        let query = uri.query_pairs();
        let fragment = uri.fragment().map(str::to_string);
        DeepLink {
            uri,
            scheme,
            host,
            port,
            path,
            query,
            fragment,
        }
    }

    /// First value for `key`.
    pub fn param(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// All values for `key`, in order.
    pub fn params(&self, key: &str) -> Vec<&str> {
        self.query
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    pub fn has_param(&self, key: &str) -> bool {
        self.param(key).is_some()
    }

    /// Query parameters grouped by key (duplicates become a Vec).
    pub fn to_map(&self) -> BTreeMap<String, Vec<String>> {
        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (k, v) in &self.query {
            map.entry(k.clone()).or_default().push(v.clone());
        }
        map
    }

    pub fn authority(&self) -> Option<String> {
        self.uri.authority()
    }
}

// ---------------------------------------------------------------------------
// MIME types
// ---------------------------------------------------------------------------

/// A MIME type as declared in a filter or carried by an intent. `*` in either
/// half is a wildcard; parameters after `;` are ignored.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MimeType {
    pub type_: String,
    pub subtype: String,
}

impl MimeType {
    pub fn parse(raw: &str) -> Option<MimeType> {
        let base = raw.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        if base.is_empty() {
            return None;
        }
        let (t, s) = match base.split_once('/') {
            Some((t, s)) => (t, s),
            None => (base.as_str(), "*"),
        };
        if t.is_empty() || s.is_empty() {
            return None;
        }
        Some(MimeType {
            type_: t.to_string(),
            subtype: s.to_string(),
        })
    }

    /// True when the intent's MIME type satisfies this (filter) pattern.
    pub fn matches(&self, intent_type: &str) -> bool {
        let Some(other) = MimeType::parse(intent_type) else {
            return false;
        };
        (self.type_ == "*" || self.type_ == other.type_)
            && (self.subtype == "*" || self.subtype == other.subtype)
    }

    /// True when this type is a wildcard pattern (`*/*` or `type/*`).
    pub fn is_wildcard(&self) -> bool {
        self.type_ == "*" || self.subtype == "*"
    }
}

impl fmt::Display for MimeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.type_, self.subtype)
    }
}

// ---------------------------------------------------------------------------
// Path matchers (path, pathPrefix, pathPattern)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PathKind {
    /// `android:path`: exact match.
    Literal,
    /// `android:pathPrefix`: prefix match.
    Prefix,
    /// `android:pathPattern`: regex-lite glob (see [`PathMatcher::matches`]).
    Pattern,
}

/// One `<data android:path...>` entry of a filter.
///
/// `pathPattern` supports regex-lite syntax: literals, `.` (any character),
/// `*` (zero or more of the preceding atom), `+` (one or more), `?` (zero or
/// one), `[abc]` / `[a-z]` / `[^...]` character classes, and `\` escapes.
/// `.*` therefore matches any sequence (including empty), as in Android's
/// `PATTERN_SIMPLE_GLOB`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PathMatcher {
    pub kind: PathKind,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Atom {
    Any,
    Literal(char),
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quant {
    One,
    ZeroOrMore,
    OneOrMore,
    ZeroOrOne,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Token {
    atom: Atom,
    quant: Quant,
}

fn parse_class(chars: &[char], start: usize) -> Option<(Atom, usize)> {
    let mut j = start + 1;
    let mut negated = false;
    if j < chars.len() && (chars[j] == '^' || chars[j] == '!') {
        negated = true;
        j += 1;
    }
    let mut ranges = Vec::new();
    let mut first = true;
    while j < chars.len() {
        if chars[j] == ']' && !first {
            return Some((Atom::Class { negated, ranges }, j + 1));
        }
        first = false;
        let (lo, next) = if chars[j] == '\\' && j + 1 < chars.len() {
            (chars[j + 1], j + 2)
        } else {
            (chars[j], j + 1)
        };
        if next < chars.len() && chars[next] == '-' && next + 1 < chars.len() && chars[next + 1] != ']'
        {
            let (hi, after) = if chars[next + 1] == '\\' && next + 2 < chars.len() {
                (chars[next + 2], next + 3)
            } else {
                (chars[next + 1], next + 2)
            };
            ranges.push((lo, hi));
            j = after;
        } else {
            ranges.push((lo, lo));
            j = next;
        }
    }
    None
}

fn tokenize_pattern(pattern: &str) -> Vec<Token> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut toks: Vec<Token> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if matches!(c, '*' | '+' | '?') {
            if let Some(last) = toks.last_mut() {
                if last.quant == Quant::One {
                    last.quant = match c {
                        '*' => Quant::ZeroOrMore,
                        '+' => Quant::OneOrMore,
                        _ => Quant::ZeroOrOne,
                    };
                    i += 1;
                    continue;
                }
            }
            if c == '*' {
                toks.push(Token {
                    atom: Atom::Any,
                    quant: Quant::ZeroOrMore,
                });
            } else {
                toks.push(Token {
                    atom: Atom::Literal(c),
                    quant: Quant::One,
                });
            }
            i += 1;
            continue;
        }
        match c {
            '\\' => {
                if i + 1 < chars.len() {
                    toks.push(Token {
                        atom: Atom::Literal(chars[i + 1]),
                        quant: Quant::One,
                    });
                    i += 2;
                } else {
                    toks.push(Token {
                        atom: Atom::Literal('\\'),
                        quant: Quant::One,
                    });
                    i += 1;
                }
            }
            '.' => {
                toks.push(Token {
                    atom: Atom::Any,
                    quant: Quant::One,
                });
                i += 1;
            }
            '[' => {
                if let Some((atom, next)) = parse_class(&chars, i) {
                    toks.push(Token {
                        atom,
                        quant: Quant::One,
                    });
                    i = next;
                } else {
                    toks.push(Token {
                        atom: Atom::Literal('['),
                        quant: Quant::One,
                    });
                    i += 1;
                }
            }
            other => {
                toks.push(Token {
                    atom: Atom::Literal(other),
                    quant: Quant::One,
                });
                i += 1;
            }
        }
    }
    toks
}

fn atom_matches(atom: &Atom, c: char) -> bool {
    match atom {
        Atom::Any => true,
        Atom::Literal(lit) => *lit == c,
        Atom::Class { negated, ranges } => {
            let hit = ranges.iter().any(|(lo, hi)| c >= *lo && c <= *hi);
            if *negated {
                !hit
            } else {
                hit
            }
        }
    }
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let toks = tokenize_pattern(pattern);
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut dp = vec![false; n + 1];
    dp[0] = true;
    for tok in &toks {
        let mut next = vec![false; n + 1];
        match tok.quant {
            Quant::One => {
                for i in 1..=n {
                    if dp[i - 1] && atom_matches(&tok.atom, chars[i - 1]) {
                        next[i] = true;
                    }
                }
            }
            Quant::ZeroOrOne => {
                for i in 0..=n {
                    if dp[i] || (i > 0 && dp[i - 1] && atom_matches(&tok.atom, chars[i - 1])) {
                        next[i] = true;
                    }
                }
            }
            Quant::ZeroOrMore => {
                if dp[0] {
                    next[0] = true;
                }
                for i in 1..=n {
                    next[i] = dp[i] || (next[i - 1] && atom_matches(&tok.atom, chars[i - 1]));
                }
            }
            Quant::OneOrMore => {
                for i in 1..=n {
                    next[i] =
                        (dp[i - 1] || next[i - 1]) && atom_matches(&tok.atom, chars[i - 1]);
                }
            }
        }
        dp = next;
        if !dp.iter().any(|x| *x) {
            return false;
        }
    }
    dp[n]
}

impl PathMatcher {
    pub fn literal(value: impl Into<String>) -> PathMatcher {
        PathMatcher {
            kind: PathKind::Literal,
            value: value.into(),
        }
    }

    pub fn prefix(value: impl Into<String>) -> PathMatcher {
        PathMatcher {
            kind: PathKind::Prefix,
            value: value.into(),
        }
    }

    pub fn pattern(value: impl Into<String>) -> PathMatcher {
        PathMatcher {
            kind: PathKind::Pattern,
            value: value.into(),
        }
    }

    pub fn matches(&self, path: &str) -> bool {
        match self.kind {
            PathKind::Literal => path == self.value,
            PathKind::Prefix => path.starts_with(&self.value),
            PathKind::Pattern => glob_match(&self.value, path),
        }
    }
}

impl fmt::Display for PathMatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let attr = match self.kind {
            PathKind::Literal => "path",
            PathKind::Prefix => "pathPrefix",
            PathKind::Pattern => "pathPattern",
        };
        write!(f, "{attr}={}", self.value)
    }
}

// ---------------------------------------------------------------------------
// Data authorities (host + port)
// ---------------------------------------------------------------------------

/// One `<data android:host android:port>` entry. A host beginning with `*.`
/// matches any subdomain (but not the apex domain).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AuthorityEntry {
    /// Lowercased host without the leading `*.`.
    pub host: String,
    /// True when the declaration was `*.host`.
    pub wildcard: bool,
    /// `None` matches any port; `Some(p)` matches explicit or default port `p`.
    pub port: Option<u16>,
}

impl AuthorityEntry {
    pub fn new(host: &str, port: Option<u16>) -> AuthorityEntry {
        let lower = host.trim().to_ascii_lowercase();
        let (wildcard, base) = match lower.strip_prefix("*.") {
            Some(rest) => (true, rest.to_string()),
            None => (false, lower),
        };
        AuthorityEntry {
            host: base,
            wildcard,
            port,
        }
    }

    /// Parse a `host` or `host:port` string (brackets accepted for IPv6).
    pub fn parse(raw: &str) -> AuthorityEntry {
        let (host, port) = split_host_port(raw.trim());
        AuthorityEntry::new(&host, port)
    }

    /// Match only the host portion.
    pub fn matches_host(&self, host: &str) -> bool {
        let h = host.to_ascii_lowercase();
        if self.host.is_empty() {
            return false;
        }
        if self.wildcard {
            let suffix = format!(".{}", self.host);
            h.len() > suffix.len() && h.ends_with(&suffix)
        } else {
            h == self.host
        }
    }

    /// Match host and port. `port` is the URI's explicit port (`None` when
    /// absent); `scheme` supplies the default port when the filter pins one.
    pub fn matches(&self, host: &str, port: Option<u16>, scheme: Option<&str>) -> bool {
        if !self.matches_host(host) {
            return false;
        }
        match self.port {
            None => true,
            Some(want) => {
                let got = port.or_else(|| scheme.and_then(default_port));
                got == Some(want)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Intent
// ---------------------------------------------------------------------------

/// An intent as seen by the resolver: action, data URI, MIME type, categories,
/// explicit component, package restriction and flags.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Intent {
    pub action: Option<String>,
    pub data: Option<Uri>,
    pub mime_type: Option<String>,
    pub categories: BTreeSet<String>,
    pub component: Option<ComponentName>,
    pub package: Option<String>,
    pub flags: u32,
}

impl Intent {
    pub fn new() -> Intent {
        Intent::default()
    }

    /// `ACTION_VIEW` with a data URI (Android `Intent(ACTION_VIEW, uri)`).
    pub fn view(uri: Uri) -> Intent {
        Intent::new().with_action(ACTION_VIEW).with_data(uri)
    }

    /// `ACTION_VIEW` with a browseable/default deep link intent.
    pub fn browses(uri: Uri) -> Intent {
        Intent::view(uri)
            .with_category(CATEGORY_BROWSABLE)
            .with_category(CATEGORY_DEFAULT)
    }

    pub fn with_action(mut self, action: impl Into<String>) -> Intent {
        self.action = Some(action.into());
        self
    }

    /// Like Android's `setData`: replaces the data URI and clears the MIME
    /// type.
    pub fn with_data(mut self, uri: Uri) -> Intent {
        self.data = Some(uri);
        self.mime_type = None;
        self
    }

    /// Like Android's `setType`: replaces the MIME type and clears the data
    /// URI.
    pub fn with_type(mut self, mime_type: impl Into<String>) -> Intent {
        self.mime_type = Some(mime_type.into());
        self.data = None;
        self
    }

    /// Like Android's `setDataAndType`.
    pub fn with_data_and_type(mut self, uri: Uri, mime_type: impl Into<String>) -> Intent {
        self.data = Some(uri);
        self.mime_type = Some(mime_type.into());
        self
    }

    pub fn set_data(&mut self, uri: Uri) {
        self.data = Some(uri);
        self.mime_type = None;
    }

    pub fn set_type(&mut self, mime_type: impl Into<String>) {
        self.mime_type = Some(mime_type.into());
        self.data = None;
    }

    pub fn add_category(mut self, category: impl Into<String>) -> Intent {
        self.categories.insert(category.into());
        self
    }

    pub fn with_category(self, category: impl Into<String>) -> Intent {
        self.add_category(category)
    }

    pub fn with_component(mut self, component: ComponentName) -> Intent {
        self.component = Some(component);
        self
    }

    pub fn with_package(mut self, package: impl Into<String>) -> Intent {
        self.package = Some(package.into());
        self
    }

    pub fn with_flags(mut self, flags: u32) -> Intent {
        self.flags = flags;
        self
    }

    pub fn add_flags(&mut self, flags: u32) {
        self.flags |= flags;
    }

    pub fn has_flag(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    pub fn is_explicit(&self) -> bool {
        self.component.is_some()
    }

    pub fn data_scheme(&self) -> Option<&str> {
        self.data.as_ref().and_then(|u| u.scheme())
    }

    pub fn data_host(&self) -> Option<&str> {
        self.data.as_ref().and_then(|u| u.host())
    }
}

// ---------------------------------------------------------------------------
// Matching results
// ---------------------------------------------------------------------------

/// Data specificity of a successful filter match, ordered from least to most
/// specific (mirrors AOSP's `MATCH_CATEGORY_*` buckets).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MatchCategory {
    Empty,
    Scheme,
    Host,
    Port,
    Path,
    Type,
}

impl MatchCategory {
    pub fn score(self) -> i32 {
        match self {
            MatchCategory::Empty => 0,
            MatchCategory::Scheme => 1 << 10,
            MatchCategory::Host => 2 << 10,
            MatchCategory::Port => 3 << 10,
            MatchCategory::Path => 4 << 10,
            MatchCategory::Type => 6 << 10,
        }
    }
}

/// A successful filter match. `score` is the category score plus
/// [`MATCH_ADJUSTMENT_NORMAL`], matching Android's ranking value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilterMatch {
    pub category: MatchCategory,
    pub score: i32,
}

impl FilterMatch {
    fn new(category: MatchCategory) -> FilterMatch {
        FilterMatch {
            category,
            score: category.score() + MATCH_ADJUSTMENT_NORMAL,
        }
    }
}

/// Why a filter did not match an intent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchFailure {
    Action {
        expected: Vec<String>,
        got: Option<String>,
    },
    Category {
        missing: String,
    },
    MimeType {
        intent: Option<String>,
        expected: Vec<String>,
    },
    Scheme {
        got: Option<String>,
        expected: Vec<String>,
    },
    Authority {
        host: Option<String>,
        port: Option<u16>,
    },
    Path {
        path: String,
        expected: Vec<String>,
    },
    /// The intent carries data while the filter declares none, or the filter
    /// declares data while the intent carries none.
    Data,
}

impl fmt::Display for MatchFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MatchFailure::Action { got, expected } => write!(
                f,
                "action {:?} not in filter actions {:?}",
                got.as_deref().unwrap_or("<none>"),
                expected
            ),
            MatchFailure::Category { missing } => {
                write!(f, "intent category {missing} not declared by filter")
            }
            MatchFailure::MimeType { intent, expected } => write!(
                f,
                "mime type {:?} does not match {:?}",
                intent.as_deref().unwrap_or("<none>"),
                expected
            ),
            MatchFailure::Scheme { got, expected } => write!(
                f,
                "scheme {:?} not in {:?}",
                got.as_deref().unwrap_or("<none>"),
                expected
            ),
            MatchFailure::Authority { host, port } => match host {
                Some(h) => write!(f, "no authority matches host {h} port {port:?}"),
                None => write!(f, "intent data has no host"),
            },
            MatchFailure::Path { path, expected } => {
                write!(f, "path {path:?} does not match {:?}", expected)
            }
            MatchFailure::Data => write!(f, "intent and filter data declarations disagree"),
        }
    }
}

impl std::error::Error for MatchFailure {}

// ---------------------------------------------------------------------------
// IntentFilter
// ---------------------------------------------------------------------------

/// A parsed `<intent-filter>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntentFilter {
    pub actions: Vec<String>,
    pub categories: Vec<String>,
    pub data_schemes: Vec<String>,
    pub data_authorities: Vec<AuthorityEntry>,
    pub data_paths: Vec<PathMatcher>,
    pub data_mime_types: Vec<MimeType>,
    /// `android:priority` (default 0, higher resolves first).
    pub priority: i32,
    /// `android:autoVerify` (app link verification request).
    pub auto_verify: bool,
}

fn push_unique<T: PartialEq>(vec: &mut Vec<T>, value: T) {
    if !vec.iter().any(|v| *v == value) {
        vec.push(value);
    }
}

impl IntentFilter {
    pub fn new() -> IntentFilter {
        IntentFilter::default()
    }

    pub fn with_action(mut self, action: impl Into<String>) -> IntentFilter {
        self.add_action(action);
        self
    }

    pub fn add_action(&mut self, action: impl Into<String>) {
        push_unique(&mut self.actions, action.into());
    }

    pub fn with_category(mut self, category: impl Into<String>) -> IntentFilter {
        self.add_category(category);
        self
    }

    pub fn add_category(&mut self, category: impl Into<String>) {
        push_unique(&mut self.categories, category.into());
    }

    pub fn with_scheme(mut self, scheme: &str) -> IntentFilter {
        self.add_data_scheme(scheme);
        self
    }

    pub fn add_data_scheme(&mut self, scheme: &str) {
        let lower = scheme.trim().to_ascii_lowercase();
        push_unique(&mut self.data_schemes, lower);
    }

    pub fn with_authority(self, host: &str) -> IntentFilter {
        self.with_authority_port(host, None)
    }

    pub fn with_authority_port(mut self, host: &str, port: Option<u16>) -> IntentFilter {
        self.add_data_authority(AuthorityEntry::new(host, port));
        self
    }

    pub fn add_data_authority(&mut self, authority: AuthorityEntry) {
        push_unique(&mut self.data_authorities, authority);
    }

    pub fn with_path(mut self, path: &str) -> IntentFilter {
        self.add_data_path(PathMatcher::literal(path));
        self
    }

    pub fn with_path_prefix(mut self, path: &str) -> IntentFilter {
        self.add_data_path(PathMatcher::prefix(path));
        self
    }

    pub fn with_path_pattern(mut self, pattern: &str) -> IntentFilter {
        self.add_data_path(PathMatcher::pattern(pattern));
        self
    }

    pub fn add_data_path(&mut self, path: PathMatcher) {
        push_unique(&mut self.data_paths, path);
    }

    pub fn with_mime_type(mut self, mime_type: &str) -> IntentFilter {
        self.add_data_mime_type(mime_type);
        self
    }

    pub fn add_data_mime_type(&mut self, mime_type: &str) {
        if let Some(parsed) = MimeType::parse(mime_type) {
            push_unique(&mut self.data_mime_types, parsed);
        }
    }

    pub fn with_priority(mut self, priority: i32) -> IntentFilter {
        self.priority = priority;
        self
    }

    pub fn with_auto_verify(mut self, auto_verify: bool) -> IntentFilter {
        self.auto_verify = auto_verify;
        self
    }

    /// True when this filter declares any data constraint at all.
    pub fn has_data(&self) -> bool {
        !self.data_schemes.is_empty()
            || !self.data_authorities.is_empty()
            || !self.data_paths.is_empty()
            || !self.data_mime_types.is_empty()
    }

    /// True when the filter declares an `http`/`https` scheme, i.e. the kind
    /// of link `autoVerify` applies to.
    pub fn has_web_scheme(&self) -> bool {
        self.data_schemes
            .iter()
            .any(|s| s == "http" || s == "https")
    }

    /// Convenience boolean form of [`IntentFilter::match_intent`].
    pub fn matches(&self, intent: &Intent) -> bool {
        self.match_intent(intent).is_ok()
    }

    /// Match `intent` with no extra package-manager flags.
    pub fn match_intent(&self, intent: &Intent) -> Result<FilterMatch, MatchFailure> {
        self.match_intent_with_flags(intent, 0)
    }

    /// Match `intent`, honouring [`MATCH_DEFAULT_ONLY`] when set in `flags`.
    pub fn match_intent_with_flags(
        &self,
        intent: &Intent,
        flags: u32,
    ) -> Result<FilterMatch, MatchFailure> {
        if let Some(action) = intent.action.as_deref() {
            if !self.actions.iter().any(|a| a == action) {
                return Err(MatchFailure::Action {
                    expected: self.actions.clone(),
                    got: Some(action.to_string()),
                });
            }
        }

        if flags & MATCH_DEFAULT_ONLY != 0
            && !self.categories.iter().any(|c| c == CATEGORY_DEFAULT)
        {
            return Err(MatchFailure::Category {
                missing: CATEGORY_DEFAULT.to_string(),
            });
        }

        for cat in &intent.categories {
            if !self.categories.iter().any(|c| c == cat) {
                return Err(MatchFailure::Category {
                    missing: cat.clone(),
                });
            }
        }

        self.match_data(intent)
    }

    fn match_data(&self, intent: &Intent) -> Result<FilterMatch, MatchFailure> {
        let intent_has_data = intent.data.is_some() || intent.mime_type.is_some();
        let filter_has_data = self.has_data();

        if !intent_has_data {
            if filter_has_data {
                return Err(MatchFailure::Data);
            }
            return Ok(FilterMatch::new(MatchCategory::Empty));
        }
        if !filter_has_data {
            return Err(MatchFailure::Data);
        }

        let mut category = MatchCategory::Empty;

        if !self.data_mime_types.is_empty() {
            let expected: Vec<String> =
                self.data_mime_types.iter().map(|m| m.to_string()).collect();
            let Some(intent_type) = intent.mime_type.as_deref() else {
                return Err(MatchFailure::MimeType {
                    intent: None,
                    expected,
                });
            };
            if !self.data_mime_types.iter().any(|m| m.matches(intent_type)) {
                return Err(MatchFailure::MimeType {
                    intent: Some(intent_type.to_string()),
                    expected,
                });
            }
            if category < MatchCategory::Type {
                category = MatchCategory::Type;
            }
        }

        let data = intent.data.as_ref();

        if !self.data_schemes.is_empty() {
            let scheme = data.and_then(|d| d.scheme());
            let matched = scheme.map_or(false, |s| {
                self.data_schemes
                    .iter()
                    .any(|f| f == "*" || f.eq_ignore_ascii_case(s))
            });
            if !matched {
                return Err(MatchFailure::Scheme {
                    got: scheme.map(str::to_string),
                    expected: self.data_schemes.clone(),
                });
            }
            if category < MatchCategory::Scheme {
                category = MatchCategory::Scheme;
            }
        }

        if !self.data_authorities.is_empty() {
            let Some(d) = data else {
                return Err(MatchFailure::Authority {
                    host: None,
                    port: None,
                });
            };
            let Some(host) = d.host() else {
                return Err(MatchFailure::Authority {
                    host: None,
                    port: d.port(),
                });
            };
            let mut matched: Option<&AuthorityEntry> = None;
            for authority in &self.data_authorities {
                if authority.matches(host, d.port(), d.scheme()) {
                    matched = Some(authority);
                    break;
                }
            }
            let Some(authority) = matched else {
                return Err(MatchFailure::Authority {
                    host: Some(host.to_string()),
                    port: d.port(),
                });
            };
            let authority_category = if authority.port.is_some() {
                MatchCategory::Port
            } else {
                MatchCategory::Host
            };
            if category < authority_category {
                category = authority_category;
            }
        }

        if !self.data_paths.is_empty() {
            let path = data.map(|d| d.path()).unwrap_or("");
            if !self.data_paths.iter().any(|p| p.matches(path)) {
                return Err(MatchFailure::Path {
                    path: path.to_string(),
                    expected: self.data_paths.iter().map(|p| p.to_string()).collect(),
                });
            }
            if category < MatchCategory::Path {
                category = MatchCategory::Path;
            }
        }

        Ok(FilterMatch::new(category))
    }
}

// ---------------------------------------------------------------------------
// Components and callers
// ---------------------------------------------------------------------------

/// Android component kinds that can declare intent filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ComponentKind {
    Activity,
    Service,
    Receiver,
    Provider,
}

impl fmt::Display for ComponentKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ComponentKind::Activity => "activity",
            ComponentKind::Service => "service",
            ComponentKind::Receiver => "receiver",
            ComponentKind::Provider => "provider",
        })
    }
}

/// `package/class` component identifier. Relative class names are expanded
/// against the package the same way Android's manifest parser does.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ComponentName {
    pub package: String,
    pub class: String,
}

impl ComponentName {
    pub fn new(package: impl Into<String>, class: impl Into<String>) -> ComponentName {
        let package = package.into();
        let raw = class.into();
        let class = if raw.starts_with('.') {
            format!("{package}{raw}")
        } else if !raw.contains('.') {
            format!("{package}.{raw}")
        } else {
            raw
        };
        ComponentName { package, class }
    }

    /// Parse a flattened ComponentName such as `com.example/.MainActivity` or
    /// `com.example/com.example.MainActivity`.
    pub fn parse(flattened: &str) -> ComponentName {
        match flattened.split_once('/') {
            Some((package, class)) => ComponentName::new(package, class),
            None => ComponentName {
                package: String::new(),
                class: flattened.to_string(),
            },
        }
    }

    pub fn flatten(&self) -> String {
        format!("{}/{}", self.package, self.class)
    }

    /// Compare two component names, expanding a relative class if needed.
    pub fn matches(&self, other: &ComponentName) -> bool {
        if self.package != other.package {
            return false;
        }
        let expanded = if other.class.starts_with('.') {
            format!("{}{}", other.package, other.class)
        } else if !other.class.contains('.') {
            format!("{}.{}", other.package, other.class)
        } else {
            other.class.clone()
        };
        self.class == expanded
    }
}

impl fmt::Display for ComponentName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.flatten())
    }
}

/// A manifest component (activity, service, receiver, provider) with its
/// filters and access-control attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentInfo {
    pub name: ComponentName,
    pub kind: ComponentKind,
    pub enabled: bool,
    /// Resolved `android:exported`. See [`ComponentInfo::from_manifest`] for
    /// Android's default when the attribute is omitted.
    pub exported: bool,
    /// `android:permission` (or the effective application-level permission).
    pub permission: Option<String>,
    pub intent_filters: Vec<IntentFilter>,
}

impl ComponentInfo {
    /// Component with no filters, enabled, not exported.
    pub fn new(package: &str, class: &str, kind: ComponentKind) -> ComponentInfo {
        ComponentInfo {
            name: ComponentName::new(package, class),
            kind,
            enabled: true,
            exported: false,
            permission: None,
            intent_filters: Vec::new(),
        }
    }

    /// Build from manifest values, applying Android's exported default: when
    /// `android:exported` is omitted a component is exported iff it declares
    /// at least one intent filter.
    pub fn from_manifest(
        package: &str,
        class: &str,
        kind: ComponentKind,
        exported: Option<bool>,
        permission: Option<&str>,
        intent_filters: Vec<IntentFilter>,
    ) -> ComponentInfo {
        let exported = exported.unwrap_or(!intent_filters.is_empty());
        ComponentInfo {
            name: ComponentName::new(package, class),
            kind,
            enabled: true,
            exported,
            permission: permission.map(str::to_string),
            intent_filters,
        }
    }

    pub fn with_filter(mut self, filter: IntentFilter) -> ComponentInfo {
        self.intent_filters.push(filter);
        self
    }

    pub fn with_filters(mut self, filters: Vec<IntentFilter>) -> ComponentInfo {
        self.intent_filters = filters;
        self
    }

    pub fn with_exported(mut self, exported: bool) -> ComponentInfo {
        self.exported = exported;
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> ComponentInfo {
        self.enabled = enabled;
        self
    }

    pub fn with_permission(mut self, permission: impl Into<String>) -> ComponentInfo {
        self.permission = Some(permission.into());
        self
    }

    /// Best matching filter index and match for this component, if any.
    pub fn best_match(&self, intent: &Intent, flags: u32) -> Option<(usize, FilterMatch)> {
        let mut best: Option<(usize, FilterMatch)> = None;
        for (i, filter) in self.intent_filters.iter().enumerate() {
            if let Ok(m) = filter.match_intent_with_flags(intent, flags) {
                if best.map_or(true, |(_, bm)| m.score > bm.score) {
                    best = Some((i, m));
                }
            }
        }
        best
    }
}

/// The calling application: package name and the permissions it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caller {
    pub package: String,
    pub permissions: BTreeSet<String>,
    pub uid: Option<u32>,
}

impl Caller {
    pub fn new(package: impl Into<String>) -> Caller {
        Caller {
            package: package.into(),
            permissions: BTreeSet::new(),
            uid: None,
        }
    }

    pub fn with_permission(mut self, permission: impl Into<String>) -> Caller {
        self.permissions.insert(permission.into());
        self
    }

    pub fn with_uid(mut self, uid: u32) -> Caller {
        self.uid = Some(uid);
        self
    }

    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }
}

/// Why a caller may not use a component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessError {
    NotExported,
    MissingPermission(String),
}

impl fmt::Display for AccessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AccessError::NotExported => f.write_str("component is not exported"),
            AccessError::MissingPermission(p) => write!(f, "caller lacks permission {p}"),
        }
    }
}

impl std::error::Error for AccessError {}

/// Check the exported and permission gates for `component` on behalf of
/// `caller`. Same-package callers are always allowed.
pub fn check_component_access(
    component: &ComponentInfo,
    caller: &Caller,
) -> Result<(), AccessError> {
    if caller.package == component.name.package {
        return Ok(());
    }
    if !component.exported {
        return Err(AccessError::NotExported);
    }
    if let Some(permission) = &component.permission {
        if !caller.has_permission(permission) {
            return Err(AccessError::MissingPermission(permission.clone()));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Resolver
// ---------------------------------------------------------------------------

/// A resolved component: the winning filter (when an implicit match or an
/// explicit component with a matching filter exists) and ranking data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub component: ComponentName,
    pub kind: ComponentKind,
    pub filter_index: Option<usize>,
    pub filter: Option<IntentFilter>,
    pub priority: i32,
    pub auto_verify: bool,
    pub score: i32,
    pub category: MatchCategory,
}

/// Why resolution did not produce a component.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    NoMatch,
    ComponentNotFound(ComponentName),
    NotExported(ComponentName),
    MissingPermission {
        component: ComponentName,
        permission: String,
    },
    Disabled(ComponentName),
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ResolveError::NoMatch => f.write_str("no component matches the intent"),
            ResolveError::ComponentNotFound(c) => write!(f, "component {c} not found"),
            ResolveError::NotExported(c) => write!(f, "component {c} is not exported"),
            ResolveError::MissingPermission {
                component,
                permission,
            } => write!(f, "component {component} requires permission {permission}"),
            ResolveError::Disabled(c) => write!(f, "component {c} is disabled"),
        }
    }
}

impl std::error::Error for ResolveError {}

fn order_resolved(a: &Resolved, b: &Resolved) -> Ordering {
    b.priority
        .cmp(&a.priority)
        .then_with(|| b.auto_verify.cmp(&a.auto_verify))
        .then_with(|| b.score.cmp(&a.score))
        .then_with(|| a.component.flatten().cmp(&b.component.flatten()))
}

fn resolved_for(component: &ComponentInfo, best: Option<(usize, FilterMatch)>) -> Resolved {
    match best {
        Some((index, m)) => {
            let filter = &component.intent_filters[index];
            Resolved {
                component: component.name.clone(),
                kind: component.kind,
                filter_index: Some(index),
                filter: Some(filter.clone()),
                priority: filter.priority,
                auto_verify: filter.auto_verify,
                score: m.score,
                category: m.category,
            }
        }
        None => Resolved {
            component: component.name.clone(),
            kind: component.kind,
            filter_index: None,
            filter: None,
            priority: 0,
            auto_verify: false,
            score: 0,
            category: MatchCategory::Empty,
        },
    }
}

/// Intent resolver over a set of manifest components.
#[derive(Clone, Copy, Debug)]
pub struct Resolver<'a> {
    components: &'a [ComponentInfo],
}

impl<'a> Resolver<'a> {
    pub fn new(components: &'a [ComponentInfo]) -> Resolver<'a> {
        Resolver { components }
    }

    /// Resolve the single best component for `intent` (any component kind).
    /// `flags` are package-manager match flags such as [`MATCH_DEFAULT_ONLY`].
    pub fn resolve(
        &self,
        intent: &Intent,
        caller: &Caller,
        flags: u32,
    ) -> Result<Resolved, ResolveError> {
        let (matches, deferred) = self.collect(intent, caller, flags, None);
        let mut matches = matches;
        matches.sort_by(order_resolved);
        if let Some(best) = matches.into_iter().next() {
            return Ok(best);
        }
        Err(deferred.unwrap_or(ResolveError::NoMatch))
    }

    /// All matching components, sorted best-first. Each component appears
    /// once with its best filter.
    pub fn resolve_all(
        &self,
        intent: &Intent,
        caller: &Caller,
        flags: u32,
    ) -> Vec<Resolved> {
        let (mut matches, _) = self.collect(intent, caller, flags, None);
        matches.sort_by(order_resolved);
        matches
    }

    /// Resolve an activity the way `Context.startActivity` does: implicit
    /// intents require `CATEGORY_DEFAULT`, explicit components bypass filters.
    pub fn resolve_activity(
        &self,
        intent: &Intent,
        caller: &Caller,
    ) -> Result<Resolved, ResolveError> {
        let (matches, deferred) = self.collect(intent, caller, MATCH_DEFAULT_ONLY, Some(ComponentKind::Activity));
        let mut matches = matches;
        matches.sort_by(order_resolved);
        if let Some(best) = matches.into_iter().next() {
            return Ok(best);
        }
        Err(deferred.unwrap_or(ResolveError::NoMatch))
    }

    /// All matching activities for an implicit activity intent.
    pub fn resolve_all_activities(&self, intent: &Intent, caller: &Caller) -> Vec<Resolved> {
        let (mut matches, _) = self.collect(
            intent,
            caller,
            MATCH_DEFAULT_ONLY,
            Some(ComponentKind::Activity),
        );
        matches.sort_by(order_resolved);
        matches
    }

    /// Resolve a deep link (`ACTION_VIEW` + `CATEGORY_BROWSABLE` +
    /// `CATEGORY_DEFAULT`) to the best activity.
    pub fn resolve_deep_link(
        &self,
        uri: &Uri,
        caller: &Caller,
    ) -> Result<Resolved, ResolveError> {
        self.resolve_activity(&Intent::browses(uri.clone()), caller)
    }

    /// All activities that handle a deep link, best-first.
    pub fn resolve_all_deep_links(&self, uri: &Uri, caller: &Caller) -> Vec<Resolved> {
        self.resolve_all_activities(&Intent::browses(uri.clone()), caller)
    }

    fn collect(
        &self,
        intent: &Intent,
        caller: &Caller,
        flags: u32,
        kind: Option<ComponentKind>,
    ) -> (Vec<Resolved>, Option<ResolveError>) {
        let mut out = Vec::new();
        let mut deferred: Option<ResolveError> = None;

        if let Some(component_name) = &intent.component {
            let found = self.components.iter().position(|c| {
                c.name.matches(component_name) && kind.map_or(true, |k| c.kind == k)
            });
            let Some(index) = found else {
                return (out, Some(ResolveError::ComponentNotFound(component_name.clone())));
            };
            let component = &self.components[index];
            if !component.enabled && flags & DISABLED_MATCH_FLAGS == 0 {
                return (out, Some(ResolveError::Disabled(component.name.clone())));
            }
            match check_component_access(component, caller) {
                Ok(()) => {
                    let best = component.best_match(intent, 0);
                    out.push(resolved_for(component, best));
                    return (out, None);
                }
                Err(AccessError::NotExported) => {
                    return (out, Some(ResolveError::NotExported(component.name.clone())));
                }
                Err(AccessError::MissingPermission(permission)) => {
                    return (
                        out,
                        Some(ResolveError::MissingPermission {
                            component: component.name.clone(),
                            permission,
                        }),
                    );
                }
            }
        }

        for component in self.components {
            if kind.map_or(false, |k| component.kind != k) {
                continue;
            }
            if !component.enabled && flags & DISABLED_MATCH_FLAGS == 0 {
                continue;
            }
            if let Some(package) = &intent.package {
                if &component.name.package != package {
                    continue;
                }
            }
            match check_component_access(component, caller) {
                Ok(()) => {}
                Err(AccessError::NotExported) => continue,
                Err(AccessError::MissingPermission(permission)) => {
                    if deferred.is_none() && component.best_match(intent, flags).is_some() {
                        deferred = Some(ResolveError::MissingPermission {
                            component: component.name.clone(),
                            permission,
                        });
                    }
                    continue;
                }
            }
            if let Some(best) = component.best_match(intent, flags) {
                out.push(resolved_for(component, Some(best)));
            }
        }

        (out, deferred)
    }
}

// ---------------------------------------------------------------------------
// Convenience matching helpers
// ---------------------------------------------------------------------------

/// Match an intent against a filter and return the AOSP-style numeric score
/// (`NO_MATCH_*` on failure, otherwise a positive match score).
pub fn match_score(filter: &IntentFilter, intent: &Intent) -> i32 {
    match filter.match_intent(intent) {
        Ok(m) => m.score,
        Err(MatchFailure::Action { .. }) => NO_MATCH_ACTION,
        Err(MatchFailure::Category { .. }) => NO_MATCH_CATEGORY,
        Err(MatchFailure::MimeType { .. }) => NO_MATCH_TYPE,
        Err(_) => NO_MATCH_DATA,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decoding_handles_utf8_and_plus() {
        assert_eq!(percent_decode("a%20b", false), "a b");
        assert_eq!(percent_decode("a+b", false), "a+b");
        assert_eq!(percent_decode("a+b", true), "a b");
        assert_eq!(percent_decode("caf%C3%A9", false), "café");
        assert_eq!(percent_decode("100%", false), "100%");
        assert_eq!(percent_decode("%ZZ", false), "%ZZ");
    }

    #[test]
    fn path_pattern_unit_cases() {
        let p = PathMatcher::pattern(".*\\.html");
        assert!(p.matches("/a/b.html"));
        assert!(p.matches("/.html"));
        assert!(!p.matches("/a/b.htm"));
        let p = PathMatcher::pattern("/items/[0-9]+");
        assert!(p.matches("/items/42"));
        assert!(!p.matches("/items/"));
        assert!(!p.matches("/items/4a"));
        let p = PathMatcher::pattern("/a.c");
        assert!(p.matches("/abc"));
        assert!(!p.matches("/ac"));
        assert!(!p.matches("/abbc"));
        let p = PathMatcher::pattern("/colou?r");
        assert!(p.matches("/color"));
        assert!(p.matches("/colour"));
        assert!(!p.matches("/colouur"));
        let p = PathMatcher::pattern("/a\\.b");
        assert!(p.matches("/a.b"));
        assert!(!p.matches("/axb"));
    }

    #[test]
    fn authority_wildcard_unit_cases() {
        let a = AuthorityEntry::new("*.example.com", None);
        assert!(a.matches_host("www.example.com"));
        assert!(a.matches_host("a.b.example.com"));
        assert!(!a.matches_host("example.com"));
        assert!(!a.matches_host("badexample.com"));
        let p = AuthorityEntry::new("example.com", Some(443));
        assert!(p.matches("example.com", None, Some("https")));
        assert!(p.matches("example.com", Some(443), Some("https")));
        assert!(!p.matches("example.com", Some(8443), Some("https")));
    }
}
