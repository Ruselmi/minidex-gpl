// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.4 storage and network basics for minidex.
//!
//! Four self-contained, dependency-free building blocks that a host backend
//! can call from Java natives:
//!
//! * [`SharedPreferences`] – typed key/value store with Android-style XML
//!   persistence (atomic temp-file + rename writes).
//! * [`Sandbox`] / [`AppDirs`] – sandboxed file access confined to an app
//!   directory (lexical traversal rejection plus symlink containment check).
//! * [`JsonValue`] – complete minimal JSON parser/serializer (org.json-like
//!   value tree, integers and floats kept distinct).
//! * [`HttpClient`] / [`HttpRequest`] / [`HttpResponse`] – minimal HTTP/1.1
//!   client over `std::net::TcpStream` (plain `http://` only; `https://` is
//!   rejected with a clear error because there is no TLS backend).

use std::fmt;
use std::io;

pub use files::{AppDirs, Sandbox};
pub use http::{http_get, http_post, HttpClient, HttpRequest, HttpResponse};
pub use json::{JsonError, JsonNumber, JsonValue};
pub use prefs::{PrefValue, SharedPreferences};

/// Errors produced by the storage and network helpers.
#[derive(Debug)]
pub enum StorageError {
    /// Underlying filesystem or socket I/O error.
    Io(io::Error),
    /// A path was absolute, escaped the sandbox, or used forbidden characters.
    InvalidPath(String),
    /// Malformed data (XML, JSON, header, HTTP frame, ...).
    InvalidData(String),
    /// A URL used a scheme this client cannot handle (notably `https://`).
    UnsupportedScheme(String),
    /// A URL could not be parsed.
    InvalidUrl(String),
    /// Protocol-level HTTP failure (bad status line, truncated body, ...).
    Http(String),
    /// A socket operation exceeded its configured timeout.
    Timeout(String),
}

impl StorageError {
    pub fn is_timeout(&self) -> bool {
        matches!(self, StorageError::Timeout(_))
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StorageError::Io(e) => write!(f, "io error: {e}"),
            StorageError::InvalidPath(m) => write!(f, "invalid path: {m}"),
            StorageError::InvalidData(m) => write!(f, "invalid data: {m}"),
            StorageError::UnsupportedScheme(m) => write!(f, "unsupported URL scheme: {m}"),
            StorageError::InvalidUrl(m) => write!(f, "invalid URL: {m}"),
            StorageError::Http(m) => write!(f, "http error: {m}"),
            StorageError::Timeout(m) => write!(f, "timeout: {m}"),
        }
    }
}

impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StorageError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for StorageError {
    fn from(e: io::Error) -> Self {
        StorageError::Io(e)
    }
}

/// Convenience result alias used across the module.
pub type StorageResult<T> = Result<T, StorageError>;

pub(crate) fn invalid_data(msg: impl Into<String>) -> StorageError {
    StorageError::InvalidData(msg.into())
}

/// SharedPreferences: typed key/value store persisted as Android-style XML.
pub mod prefs {
    use super::{invalid_data, StorageResult};
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};

    /// A single SharedPreferences value. The variant mirrors the XML element
    /// type, so `Int` and `Long` stay distinct.
    #[derive(Clone, Debug, PartialEq)]
    pub enum PrefValue {
        String(String),
        Int(i32),
        Long(i64),
        Float(f32),
        Boolean(bool),
    }

    impl PrefValue {
        pub fn type_name(&self) -> &'static str {
            match self {
                PrefValue::String(_) => "string",
                PrefValue::Int(_) => "int",
                PrefValue::Long(_) => "long",
                PrefValue::Float(_) => "float",
                PrefValue::Boolean(_) => "boolean",
            }
        }

        pub fn as_str(&self) -> Option<&str> {
            match self {
                PrefValue::String(s) => Some(s.as_str()),
                _ => None,
            }
        }

        pub fn as_i32(&self) -> Option<i32> {
            match self {
                PrefValue::Int(v) => Some(*v),
                _ => None,
            }
        }

        pub fn as_i64(&self) -> Option<i64> {
            match self {
                PrefValue::Long(v) => Some(*v),
                _ => None,
            }
        }

        pub fn as_f32(&self) -> Option<f32> {
            match self {
                PrefValue::Float(v) => Some(*v),
                _ => None,
            }
        }

        pub fn as_bool(&self) -> Option<bool> {
            match self {
                PrefValue::Boolean(v) => Some(*v),
                _ => None,
            }
        }
    }

    /// Android-compatible SharedPreferences store.
    ///
    /// With a backing file, [`SharedPreferences::open`] loads the XML if it
    /// exists and [`commit`](SharedPreferences::commit) /
    /// [`apply`](SharedPreferences::apply) persist it atomically (write to a
    /// sibling temp file, then rename over the target). Without a file the
    /// store is purely in-memory.
    #[derive(Clone, Debug, Default)]
    pub struct SharedPreferences {
        values: BTreeMap<String, PrefValue>,
        file: Option<PathBuf>,
    }

    impl SharedPreferences {
        /// Empty in-memory preferences (no file).
        pub fn in_memory() -> Self {
            Self::default()
        }

        /// Alias for [`SharedPreferences::in_memory`].
        pub fn new() -> Self {
            Self::default()
        }

        /// Open preferences at `path`, loading the XML file if it exists.
        /// A missing file yields an empty store; the file is only created on
        /// the first commit/apply.
        pub fn open(path: impl Into<PathBuf>) -> StorageResult<Self> {
            let path = path.into();
            let mut prefs = Self {
                values: BTreeMap::new(),
                file: Some(path),
            };
            prefs.reload()?;
            Ok(prefs)
        }

        /// Build in-memory preferences from XML text.
        pub fn from_xml(xml: &str) -> StorageResult<Self> {
            Ok(Self {
                values: parse_xml(xml)?,
                file: None,
            })
        }

        /// The backing file, if any.
        pub fn path(&self) -> Option<&Path> {
            self.file.as_deref()
        }

        pub fn contains(&self, key: &str) -> bool {
            self.values.contains_key(key)
        }

        pub fn get(&self, key: &str) -> Option<&PrefValue> {
            self.values.get(key)
        }

        /// All entries, sorted by key.
        pub fn get_all(&self) -> &BTreeMap<String, PrefValue> {
            &self.values
        }

        pub fn len(&self) -> usize {
            self.values.len()
        }

        pub fn is_empty(&self) -> bool {
            self.values.is_empty()
        }

        pub fn iter(&self) -> impl Iterator<Item = (&String, &PrefValue)> {
            self.values.iter()
        }

        pub fn get_string(&self, key: &str) -> Option<&str> {
            self.values.get(key).and_then(PrefValue::as_str)
        }

        pub fn get_int(&self, key: &str) -> Option<i32> {
            self.values.get(key).and_then(PrefValue::as_i32)
        }

        pub fn get_long(&self, key: &str) -> Option<i64> {
            self.values.get(key).and_then(PrefValue::as_i64)
        }

        pub fn get_float(&self, key: &str) -> Option<f32> {
            self.values.get(key).and_then(PrefValue::as_f32)
        }

        pub fn get_bool(&self, key: &str) -> Option<bool> {
            self.values.get(key).and_then(PrefValue::as_bool)
        }

        pub fn get_string_or(&self, key: &str, default: &str) -> String {
            self.get_string(key).unwrap_or(default).to_string()
        }

        pub fn get_int_or(&self, key: &str, default: i32) -> i32 {
            self.get_int(key).unwrap_or(default)
        }

        pub fn get_long_or(&self, key: &str, default: i64) -> i64 {
            self.get_long(key).unwrap_or(default)
        }

        pub fn get_float_or(&self, key: &str, default: f32) -> f32 {
            self.get_float(key).unwrap_or(default)
        }

        pub fn get_bool_or(&self, key: &str, default: bool) -> bool {
            self.get_bool(key).unwrap_or(default)
        }

        /// Insert a typed value, returning the previous value if the key
        /// was already present.
        pub fn put(&mut self, key: impl Into<String>, value: PrefValue) -> Option<PrefValue> {
            self.values.insert(key.into(), value)
        }

        pub fn put_string(&mut self, key: impl Into<String>, value: impl Into<String>) {
            self.values
                .insert(key.into(), PrefValue::String(value.into()));
        }

        pub fn put_int(&mut self, key: impl Into<String>, value: i32) {
            self.values.insert(key.into(), PrefValue::Int(value));
        }

        pub fn put_long(&mut self, key: impl Into<String>, value: i64) {
            self.values.insert(key.into(), PrefValue::Long(value));
        }

        pub fn put_float(&mut self, key: impl Into<String>, value: f32) {
            self.values.insert(key.into(), PrefValue::Float(value));
        }

        pub fn put_bool(&mut self, key: impl Into<String>, value: bool) {
            self.values.insert(key.into(), PrefValue::Boolean(value));
        }

        /// Remove one key, returning its previous value.
        pub fn remove(&mut self, key: &str) -> Option<PrefValue> {
            self.values.remove(key)
        }

        /// Remove every key.
        pub fn clear(&mut self) {
            self.values.clear();
        }

        /// Serialize the current entries as Android SharedPreferences XML.
        pub fn to_xml(&self) -> String {
            let mut out = String::new();
            out.push_str("<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n");
            out.push_str("<map>\n");
            for (key, value) in &self.values {
                match value {
                    PrefValue::String(s) => {
                        out.push_str("    <string name=\"");
                        escape_xml_attr(key, &mut out);
                        out.push_str("\">");
                        escape_xml_text(s, &mut out);
                        out.push_str("</string>\n");
                    }
                    PrefValue::Int(v) => {
                        out.push_str("    <int name=\"");
                        escape_xml_attr(key, &mut out);
                        out.push_str("\" value=\"");
                        out.push_str(&v.to_string());
                        out.push_str("\" />\n");
                    }
                    PrefValue::Long(v) => {
                        out.push_str("    <long name=\"");
                        escape_xml_attr(key, &mut out);
                        out.push_str("\" value=\"");
                        out.push_str(&v.to_string());
                        out.push_str("\" />\n");
                    }
                    PrefValue::Float(v) => {
                        out.push_str("    <float name=\"");
                        escape_xml_attr(key, &mut out);
                        out.push_str("\" value=\"");
                        out.push_str(&format_float(*v));
                        out.push_str("\" />\n");
                    }
                    PrefValue::Boolean(v) => {
                        out.push_str("    <boolean name=\"");
                        escape_xml_attr(key, &mut out);
                        out.push_str("\" value=\"");
                        out.push_str(if *v { "true" } else { "false" });
                        out.push_str("\" />\n");
                    }
                }
            }
            out.push_str("</map>\n");
            out
        }

        /// Persist the store to its backing file (no-op for in-memory
        /// stores). The write is atomic: full contents go to a sibling temp
        /// file which is then renamed over the target.
        pub fn commit(&self) -> StorageResult<()> {
            match &self.file {
                Some(path) => write_atomic(path, self.to_xml().as_bytes()),
                None => Ok(()),
            }
        }

        /// Synchronous equivalent of Android's `apply()`: persists the store
        /// immediately. Kept separate from [`commit`](Self::commit) so the
        /// host backend can keep the Android naming while tests stay
        /// deterministic.
        pub fn apply(&self) -> StorageResult<()> {
            self.commit()
        }

        /// Re-read the backing file, replacing the in-memory entries. A
        /// missing file clears the store.
        pub fn reload(&mut self) -> StorageResult<()> {
            match &self.file {
                Some(path) => {
                    match fs::read_to_string(path) {
                        Ok(text) => self.values = parse_xml(&text)?,
                        Err(e) if e.kind() == io::ErrorKind::NotFound => self.values.clear(),
                        Err(e) => return Err(e.into()),
                    }
                    Ok(())
                }
                None => Ok(()),
            }
        }
    }

    fn format_float(v: f32) -> String {
        if v.is_nan() {
            "NaN".to_string()
        } else if v.is_infinite() {
            if v.is_sign_negative() {
                "-Infinity".to_string()
            } else {
                "Infinity".to_string()
            }
        } else {
            format!("{v}")
        }
    }

    fn parse_float(text: &str) -> Option<f32> {
        match text.trim() {
            "NaN" => return Some(f32::NAN),
            "Infinity" | "+Infinity" | "inf" | "+inf" => return Some(f32::INFINITY),
            "-Infinity" | "-inf" => return Some(f32::NEG_INFINITY),
            _ => {}
        }
        text.trim().parse::<f32>().ok()
    }

    /// Atomically replace `path` with `data` via a temp file + rename.
    fn write_atomic(path: &Path, data: &[u8]) -> StorageResult<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "prefs.xml".to_string());
        let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
        let write_result = (|| -> io::Result<()> {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(data)?;
            f.sync_all()?;
            Ok(())
        })();
        if let Err(e) = write_result {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        match fs::rename(&tmp, path) {
            Ok(()) => Ok(()),
            Err(first) => {
                // Windows can refuse to replace a target that another process
                // holds open; retry once after removing the stale target.
                if path.exists() {
                    if fs::remove_file(path).is_ok() && fs::rename(&tmp, path).is_ok() {
                        return Ok(());
                    }
                }
                let _ = fs::remove_file(&tmp);
                Err(first.into())
            }
        }
    }

    fn escape_xml_text(s: &str, out: &mut String) {
        for c in s.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                c => out.push(c),
            }
        }
    }

    fn escape_xml_attr(s: &str, out: &mut String) {
        for c in s.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&apos;"),
                c => out.push(c),
            }
        }
    }

    fn decode_entities(s: &str) -> StorageResult<String> {
        if !s.contains('&') {
            return Ok(s.to_string());
        }
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(idx) = rest.find('&') {
            out.push_str(&rest[..idx]);
            let after = &rest[idx + 1..];
            let semi = after
                .find(';')
                .ok_or_else(|| invalid_data(format!("unterminated XML entity in {s:?}")))?;
            let entity = &after[..semi];
            match entity {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    let cp = u32::from_str_radix(&entity[2..], 16)
                        .map_err(|_| invalid_data(format!("invalid XML numeric entity &{entity};")))?;
                    out.push(
                        char::from_u32(cp)
                            .ok_or_else(|| invalid_data(format!("invalid XML code point &{entity};")))?,
                    );
                }
                _ if entity.starts_with('#') => {
                    let cp = entity[1..]
                        .parse::<u32>()
                        .map_err(|_| invalid_data(format!("invalid XML numeric entity &{entity};")))?;
                    out.push(
                        char::from_u32(cp)
                            .ok_or_else(|| invalid_data(format!("invalid XML code point &{entity};")))?,
                    );
                }
                _ => return Err(invalid_data(format!("unknown XML entity &{entity};"))),
            }
            rest = &after[semi + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }

    struct RawTag {
        name: String,
        attrs: BTreeMap<String, String>,
        self_closing: bool,
    }

    fn skip_ws(s: &str, pos: &mut usize) {
        let bytes = s.as_bytes();
        while *pos < bytes.len() && bytes[*pos].is_ascii_whitespace() {
            *pos += 1;
        }
    }

    fn skip_until(s: &str, start: usize, end_marker: &str) -> StorageResult<usize> {
        let rest = &s[start..];
        match rest.find(end_marker) {
            Some(i) => Ok(start + i + end_marker.len()),
            None => Err(invalid_data(format!(
                "unterminated XML markup near byte {start}"
            ))),
        }
    }

    /// Parse a start tag at `start` (which points at `<`). Returns the tag and
    /// the byte index just past its closing `>`.
    fn read_tag(s: &str, start: usize) -> StorageResult<(RawTag, usize)> {
        let bytes = s.as_bytes();
        if bytes.get(start) != Some(&b'<') {
            return Err(invalid_data(format!(
                "expected '<' at byte {start} in XML"
            )));
        }
        let mut i = start + 1;
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
            i += 1;
        }
        if i == name_start {
            return Err(invalid_data(format!("empty XML tag name at byte {start}")));
        }
        let name = s[name_start..i].to_string();
        let mut attrs = BTreeMap::new();
        loop {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                return Err(invalid_data(format!("unterminated XML tag <{name}>")));
            }
            if bytes[i] == b'>' {
                return Ok((
                    RawTag {
                        name,
                        attrs,
                        self_closing: false,
                    },
                    i + 1,
                ));
            }
            if bytes[i] == b'/' {
                if bytes.get(i + 1) == Some(&b'>') {
                    return Ok((
                        RawTag {
                            name,
                            attrs,
                            self_closing: true,
                        },
                        i + 2,
                    ));
                }
                return Err(invalid_data(format!("malformed XML tag <{name}>")));
            }
            let attr_start = i;
            while i < bytes.len()
                && bytes[i] != b'='
                && !bytes[i].is_ascii_whitespace()
                && bytes[i] != b'>'
                && bytes[i] != b'/'
            {
                i += 1;
            }
            let attr_name = s[attr_start..i].to_string();
            if attr_name.is_empty() {
                return Err(invalid_data(format!(
                    "malformed attribute in XML tag <{name}>"
                )));
            }
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if bytes.get(i) != Some(&b'=') {
                return Err(invalid_data(format!(
                    "attribute {attr_name:?} missing '=' in XML tag <{name}>"
                )));
            }
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let quote = match bytes.get(i) {
                Some(&q) if q == b'"' || q == b'\'' => q,
                _ => {
                    return Err(invalid_data(format!(
                        "attribute {attr_name:?} has no quoted value in XML tag <{name}>"
                    )))
                }
            };
            i += 1;
            let value_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            if i >= bytes.len() {
                return Err(invalid_data(format!(
                    "unterminated attribute value in XML tag <{name}>"
                )));
            }
            let value = decode_entities(&s[value_start..i])?;
            attrs.insert(attr_name, value);
            i += 1;
        }
    }

    /// Parse an end tag at `start` (`</name>`); returns the name and index
    /// just past `>`.
    fn read_end_tag(s: &str, start: usize) -> StorageResult<(String, usize)> {
        let bytes = s.as_bytes();
        if !s[start..].starts_with("</") {
            return Err(invalid_data(format!(
                "expected end tag at byte {start} in XML"
            )));
        }
        let mut i = start + 2;
        let name_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
            i += 1;
        }
        if i == name_start {
            return Err(invalid_data(format!("empty XML end tag at byte {start}")));
        }
        let name = s[name_start..i].to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) != Some(&b'>') {
            return Err(invalid_data(format!(
                "unterminated XML end tag </{name}>"
            )));
        }
        Ok((name, i + 1))
    }

    fn parse_pref_value(tag: &str, value: &str) -> StorageResult<PrefValue> {
        let trimmed = value.trim();
        match tag {
            "string" => Ok(PrefValue::String(value.to_string())),
            "int" => trimmed
                .parse::<i32>()
                .map(PrefValue::Int)
                .map_err(|_| invalid_data(format!("invalid <int> value {value:?}"))),
            "long" => trimmed
                .parse::<i64>()
                .map(PrefValue::Long)
                .map_err(|_| invalid_data(format!("invalid <long> value {value:?}"))),
            "float" => parse_float(trimmed)
                .map(PrefValue::Float)
                .ok_or_else(|| invalid_data(format!("invalid <float> value {value:?}"))),
            "boolean" => match trimmed {
                "true" => Ok(PrefValue::Boolean(true)),
                "false" => Ok(PrefValue::Boolean(false)),
                _ => Err(invalid_data(format!("invalid <boolean> value {value:?}"))),
            },
            other => Err(invalid_data(format!("unsupported preference element <{other}>"))),
        }
    }

    /// Parse Android SharedPreferences XML into a key/value map.
    fn parse_xml(xml: &str) -> StorageResult<BTreeMap<String, PrefValue>> {
        let s = xml.strip_prefix('\u{feff}').unwrap_or(xml);
        let mut pos = 0usize;
        let mut values = BTreeMap::new();
        if s.trim().is_empty() {
            return Ok(values);
        }

        // Find the <map> root.
        loop {
            skip_ws(s, &mut pos);
            if pos >= s.len() {
                return Err(invalid_data("missing <map> root element in preferences XML"));
            }
            let rest = &s[pos..];
            if rest.starts_with("<!--") {
                pos = skip_until(s, pos, "-->")?;
                continue;
            }
            if rest.starts_with("<?") {
                pos = skip_until(s, pos, "?>")?;
                continue;
            }
            if rest.starts_with("<!") {
                pos = skip_until(s, pos, ">")?;
                continue;
            }
            if rest.starts_with("</") {
                return Err(invalid_data("unexpected end tag before <map> root"));
            }
            if !rest.starts_with('<') {
                return Err(invalid_data("unexpected text before <map> root"));
            }
            let (tag, end) = read_tag(s, pos)?;
            if tag.name != "map" {
                return Err(invalid_data(format!(
                    "expected <map> root element, found <{}>",
                    tag.name
                )));
            }
            if tag.self_closing {
                return Ok(values);
            }
            pos = end;
            break;
        }

        // Read children until </map>.
        loop {
            skip_ws(s, &mut pos);
            if pos >= s.len() {
                return Err(invalid_data("unterminated <map> element in preferences XML"));
            }
            let rest = &s[pos..];
            if rest.starts_with("<!--") {
                pos = skip_until(s, pos, "-->")?;
                continue;
            }
            if rest.starts_with("</") {
                let (name, end) = read_end_tag(s, pos)?;
                if name != "map" {
                    return Err(invalid_data(format!(
                        "expected </map>, found </{name}>"
                    )));
                }
                pos = end;
                break;
            }
            if !rest.starts_with('<') {
                return Err(invalid_data(format!(
                    "unexpected text inside <map> at byte {pos}"
                )));
            }
            let (tag, end) = read_tag(s, pos)?;
            pos = end;
            let name = tag
                .attrs
                .get("name")
                .cloned()
                .ok_or_else(|| invalid_data(format!("<{}> element missing name attribute", tag.name)))?;
            if !matches!(tag.name.as_str(), "string" | "int" | "long" | "float" | "boolean") {
                // Skip unknown elements (e.g. <set>) without failing the load.
                if !tag.self_closing {
                    let close = format!("</{}>", tag.name);
                    match s[pos..].find(&close) {
                        Some(i) => pos += i + close.len(),
                        None => {
                            return Err(invalid_data(format!(
                                "unterminated <{}> element in preferences XML",
                                tag.name
                            )))
                        }
                    }
                }
                continue;
            }
            if tag.self_closing {
                let raw = tag.attrs.get("value").cloned().unwrap_or_default();
                let value = if tag.name == "string" {
                    PrefValue::String(raw)
                } else {
                    parse_pref_value(&tag.name, &raw)?
                };
                values.insert(name, value);
            } else {
                let close = format!("</{}>", tag.name);
                let idx = s[pos..]
                    .find(&close)
                    .ok_or_else(|| invalid_data(format!("unterminated <{}> element", tag.name)))?;
                let raw_text = &s[pos..pos + idx];
                pos += idx + close.len();
                let value = if tag.name == "string" {
                    PrefValue::String(decode_entities(raw_text)?)
                } else {
                    let raw = tag
                        .attrs
                        .get("value")
                        .cloned()
                        .unwrap_or_else(|| decode_entities(raw_text).unwrap_or_default());
                    parse_pref_value(&tag.name, &raw)?
                };
                values.insert(name, value);
            }
        }

        // Only whitespace/comments may follow </map>.
        skip_ws(s, &mut pos);
        while s[pos..].starts_with("<!--") {
            pos = skip_until(s, pos, "-->")?;
            skip_ws(s, &mut pos);
        }
        if pos != s.len() {
            return Err(invalid_data(format!(
                "unexpected trailing content after </map> at byte {pos}"
            )));
        }
        Ok(values)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn xml_escapes_roundtrip_through_entities() {
            let mut prefs = SharedPreferences::in_memory();
            prefs.put_string("k&<>\"'", "line <tag> & \"quoted\" 'x'");
            prefs.put_int("n", -7);
            let xml = prefs.to_xml();
            assert!(xml.contains("name=\"k&amp;&lt;&gt;&quot;&apos;\""));
            assert!(xml.contains("line &lt;tag&gt; &amp; \"quoted\" 'x'"));
            let back = SharedPreferences::from_xml(&xml).unwrap();
            assert_eq!(back.get_string("k&<>\"'"), Some("line <tag> & \"quoted\" 'x'"));
            assert_eq!(back.get_int("n"), Some(-7));
        }

        #[test]
        fn numeric_entities_decode() {
            assert_eq!(decode_entities("a&#65;&#x42;c").unwrap(), "aABc");
            assert_eq!(decode_entities("&#x1F600;").unwrap(), "\u{1F600}");
            assert!(decode_entities("&bogus;").is_err());
            assert!(decode_entities("&amp").is_err());
        }

        #[test]
        fn float_special_values_roundtrip() {
            let mut prefs = SharedPreferences::in_memory();
            prefs.put_float("nan", f32::NAN);
            prefs.put_float("inf", f32::INFINITY);
            prefs.put_float("ninf", f32::NEG_INFINITY);
            prefs.put_float("frac", -2.5);
            let back = SharedPreferences::from_xml(&prefs.to_xml()).unwrap();
            assert!(back.get_float("nan").unwrap().is_nan());
            assert_eq!(back.get_float("inf"), Some(f32::INFINITY));
            assert_eq!(back.get_float("ninf"), Some(f32::NEG_INFINITY));
            assert_eq!(back.get_float("frac"), Some(-2.5));
        }

        #[test]
        fn parser_handles_comments_and_self_closing_root() {
            let xml = "<?xml version='1.0'?>\n<!-- hi -->\n<map/>\n";
            assert!(SharedPreferences::from_xml(xml).unwrap().is_empty());
            let xml = "<map>\n<!-- c -->\n<string name=\"a\">x</string></map><!-- tail -->";
            let prefs = SharedPreferences::from_xml(xml).unwrap();
            assert_eq!(prefs.get_string("a"), Some("x"));
        }
    }
}

/// Sandboxed file access and Android-style app directory layout.
pub mod files {
    use super::{StorageError, StorageResult, SharedPreferences};
    use std::fs;
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};

    fn is_windows_reserved(component: &str) -> bool {
        let stem = component.split('.').next().unwrap_or(component);
        let stem = stem.trim_end_matches(' ').to_ascii_lowercase();
        matches!(
            stem.as_str(),
            "con" | "prn" | "aux" | "nul"
                | "com1" | "com2" | "com3" | "com4" | "com5" | "com6" | "com7" | "com8" | "com9"
                | "lpt1" | "lpt2" | "lpt3" | "lpt4" | "lpt5" | "lpt6" | "lpt7" | "lpt8" | "lpt9"
        )
    }

    /// Normalize a sandbox-relative path into a safe relative `PathBuf`.
    ///
    /// Rejects absolute paths (`/x`, `\x`, `C:\x`), `..` traversal, NUL and
    /// `:` characters, and Windows reserved device names. `.` and empty
    /// segments are dropped; both `/` and `\` act as separators. An empty
    /// result denotes the sandbox root itself.
    pub fn normalize_rel(rel: &str) -> StorageResult<PathBuf> {
        if rel.contains('\0') {
            return Err(StorageError::InvalidPath(format!(
                "{rel:?}: contains NUL"
            )));
        }
        if rel.starts_with('/') || rel.starts_with('\\') {
            return Err(StorageError::InvalidPath(format!(
                "{rel:?}: absolute paths are not allowed in the sandbox"
            )));
        }
        if rel.len() >= 2 && rel.as_bytes()[1] == b':' {
            return Err(StorageError::InvalidPath(format!(
                "{rel:?}: drive-qualified paths are not allowed in the sandbox"
            )));
        }
        let mut out = PathBuf::new();
        for part in rel.split(['/', '\\']) {
            if part.is_empty() || part == "." {
                continue;
            }
            if part == ".." {
                return Err(StorageError::InvalidPath(format!(
                    "{rel:?}: path traversal ('..') is not allowed in the sandbox"
                )));
            }
            if part.contains(':') {
                return Err(StorageError::InvalidPath(format!(
                    "{rel:?}: ':' is not allowed in sandbox paths"
                )));
            }
            if is_windows_reserved(part) {
                return Err(StorageError::InvalidPath(format!(
                    "{rel:?}: reserved device name {part:?} is not allowed"
                )));
            }
            out.push(part);
        }
        Ok(out)
    }

    /// A directory that confines all file operations beneath it.
    #[derive(Clone, Debug)]
    pub struct Sandbox {
        root: PathBuf,
    }

    impl Sandbox {
        pub fn new(root: impl Into<PathBuf>) -> Self {
            Self { root: root.into() }
        }

        pub fn root(&self) -> &Path {
            &self.root
        }

        /// Map a sandbox-relative path to an absolute path, enforcing both
        /// lexical normalization and (when the root exists) a canonicalized
        /// containment check so symlinks cannot escape the sandbox.
        pub fn resolve(&self, rel: &str) -> StorageResult<PathBuf> {
            let norm = normalize_rel(rel)?;
            let full = self.root.join(&norm);
            self.ensure_contained(&full)?;
            Ok(full)
        }

        fn ensure_contained(&self, full: &Path) -> StorageResult<()> {
            let root_real = match fs::canonicalize(&self.root) {
                Ok(p) => p,
                Err(_) => return Ok(()),
            };
            let mut probe = full;
            loop {
                if probe.exists() || fs::symlink_metadata(probe).is_ok() {
                    let real = fs::canonicalize(probe).map_err(StorageError::Io)?;
                    if !real.starts_with(&root_real) {
                        return Err(StorageError::InvalidPath(format!(
                            "{} escapes the sandbox root",
                            full.display()
                        )));
                    }
                    return Ok(());
                }
                match probe.parent() {
                    Some(parent) if parent != probe => probe = parent,
                    _ => return Ok(()),
                }
            }
        }

        pub fn read(&self, rel: &str) -> StorageResult<Vec<u8>> {
            let path = self.resolve(rel)?;
            Ok(fs::read(path)?)
        }

        pub fn read_to_string(&self, rel: &str) -> StorageResult<String> {
            let path = self.resolve(rel)?;
            Ok(fs::read_to_string(path)?)
        }

        pub fn write(&self, rel: &str, data: impl AsRef<[u8]>) -> StorageResult<()> {
            let path = self.resolve(rel)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut f = fs::File::create(&path)?;
            f.write_all(data.as_ref())?;
            Ok(())
        }

        pub fn write_string(&self, rel: &str, data: &str) -> StorageResult<()> {
            self.write(rel, data.as_bytes())
        }

        pub fn append(&self, rel: &str, data: impl AsRef<[u8]>) -> StorageResult<()> {
            let path = self.resolve(rel)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut f = fs::OpenOptions::new().create(true).append(true).open(&path)?;
            f.write_all(data.as_ref())?;
            Ok(())
        }

        /// Remove a file or directory tree. Returns `Ok(false)` when the
        /// entry does not exist; deleting the sandbox root is rejected.
        pub fn delete(&self, rel: &str) -> StorageResult<bool> {
            let norm = normalize_rel(rel)?;
            if norm.as_os_str().is_empty() {
                return Err(StorageError::InvalidPath(
                    "cannot delete the sandbox root".to_string(),
                ));
            }
            let path = self.resolve(rel)?;
            let meta = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
                Err(e) => return Err(e.into()),
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                fs::remove_file(&path)?;
            } else {
                fs::remove_dir_all(&path)?;
            }
            Ok(true)
        }

        /// Sorted entry names inside `rel` (like `File.list()`).
        pub fn list(&self, rel: &str) -> StorageResult<Vec<String>> {
            let dir = self.resolve(rel)?;
            let mut names = Vec::new();
            for entry in fs::read_dir(&dir)? {
                names.push(entry?.file_name().to_string_lossy().into_owned());
            }
            names.sort();
            Ok(names)
        }

        pub fn mkdir(&self, rel: &str) -> StorageResult<()> {
            let path = self.resolve(rel)?;
            fs::create_dir_all(path)?;
            Ok(())
        }

        pub fn exists(&self, rel: &str) -> bool {
            self.resolve(rel).map(|p| p.exists()).unwrap_or(false)
        }

        pub fn is_file(&self, rel: &str) -> bool {
            self.resolve(rel).map(|p| p.is_file()).unwrap_or(false)
        }

        pub fn is_dir(&self, rel: &str) -> bool {
            self.resolve(rel).map(|p| p.is_dir()).unwrap_or(false)
        }

        pub fn size(&self, rel: &str) -> StorageResult<u64> {
            let path = self.resolve(rel)?;
            Ok(fs::metadata(path)?.len())
        }
    }

    fn is_valid_package(package: &str) -> bool {
        !package.is_empty()
            && package != "."
            && package != ".."
            && !package.contains("..")
            && package
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    }

    /// Android-style per-app directory layout under `<base>/app_data/<pkg>/`.
    ///
    /// Mirrors `/data/data/<package>/{files,cache,code_cache,shared_prefs,
    /// databases}` so the host backend can expose the same paths to Java.
    #[derive(Clone, Debug)]
    pub struct AppDirs {
        base: PathBuf,
        package: String,
    }

    impl AppDirs {
        /// Create the layout for `package` under `base`. Package names may
        /// contain ASCII letters, digits, `.`, `_` and `-` only.
        pub fn new(base: impl Into<PathBuf>, package: impl Into<String>) -> StorageResult<Self> {
            let package = package.into();
            if !is_valid_package(&package) {
                return Err(StorageError::InvalidPath(format!(
                    "invalid Android package name {package:?}"
                )));
            }
            Ok(Self {
                base: base.into(),
                package,
            })
        }

        pub fn base(&self) -> &Path {
            &self.base
        }

        pub fn package(&self) -> &str {
            &self.package
        }

        pub fn data_dir(&self) -> PathBuf {
            self.base.join("app_data").join(&self.package)
        }

        pub fn files_dir(&self) -> PathBuf {
            self.data_dir().join("files")
        }

        pub fn cache_dir(&self) -> PathBuf {
            self.data_dir().join("cache")
        }

        pub fn code_cache_dir(&self) -> PathBuf {
            self.data_dir().join("code_cache")
        }

        pub fn shared_prefs_dir(&self) -> PathBuf {
            self.data_dir().join("shared_prefs")
        }

        pub fn databases_dir(&self) -> PathBuf {
            self.data_dir().join("databases")
        }

        /// Sandbox rooted at the app's `files/` directory.
        pub fn files(&self) -> Sandbox {
            Sandbox::new(self.files_dir())
        }

        /// Sandbox rooted at the app's `cache/` directory.
        pub fn cache(&self) -> Sandbox {
            Sandbox::new(self.cache_dir())
        }

        /// Path of the SharedPreferences XML file for `name`
        /// (`shared_prefs/<name>.xml`, adding `.xml` if absent).
        pub fn shared_prefs_path(&self, name: &str) -> StorageResult<PathBuf> {
            if name.is_empty()
                || name == "."
                || name == ".."
                || name.contains("..")
                || name.contains(['/', '\\', '\0', ':'])
            {
                return Err(StorageError::InvalidPath(format!(
                    "invalid SharedPreferences name {name:?}"
                )));
            }
            let file_name = if name.ends_with(".xml") {
                name.to_string()
            } else {
                format!("{name}.xml")
            };
            Ok(self.shared_prefs_dir().join(file_name))
        }

        /// Open (loading if present) the SharedPreferences named `name`.
        pub fn shared_prefs(&self, name: &str) -> StorageResult<SharedPreferences> {
            SharedPreferences::open(self.shared_prefs_path(name)?)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn normalize_rel_accepts_nested_relative_paths() {
            assert_eq!(
                normalize_rel("a/./b//c").unwrap(),
                PathBuf::from("a").join("b").join("c")
            );
            assert_eq!(normalize_rel("a\\b").unwrap(), PathBuf::from("a").join("b"));
            assert_eq!(normalize_rel("").unwrap(), PathBuf::new());
        }

        #[test]
        fn normalize_rel_rejects_unsafe_paths() {
            for bad in [
                "..",
                "../x",
                "a/../../x",
                "a/..\\x",
                "/etc/passwd",
                "\\windows",
                "C:\\Windows\\system32",
                "a/b:c",
                "CON",
                "aux.txt",
                "nul",
                "lpt1.log",
                "bad\0name",
            ] {
                assert!(
                    matches!(normalize_rel(bad), Err(StorageError::InvalidPath(_))),
                    "expected {bad:?} to be rejected"
                );
            }
        }
    }
}

/// Minimal complete JSON value tree, parser, and serializer.
pub mod json {
    use std::fmt;
    use std::str::FromStr;

    /// Maximum nesting depth accepted by the parser.
    pub const MAX_DEPTH: usize = 256;

    /// JSON number: integer literals keep exact `i64` precision, anything
    /// with a fraction or exponent becomes an `f64`.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum JsonNumber {
        Int(i64),
        Float(f64),
    }

    impl JsonNumber {
        pub fn as_f64(&self) -> f64 {
            match *self {
                JsonNumber::Int(v) => v as f64,
                JsonNumber::Float(v) => v,
            }
        }

        /// Integral value as `i64`; floats only convert when finite, integral
        /// and in range.
        pub fn as_i64(&self) -> Option<i64> {
            match *self {
                JsonNumber::Int(v) => Some(v),
                JsonNumber::Float(v) => {
                    if v.is_finite()
                        && v.fract() == 0.0
                        && v >= i64::MIN as f64
                        && v <= i64::MAX as f64
                    {
                        Some(v as i64)
                    } else {
                        None
                    }
                }
            }
        }
    }

    /// A JSON value. Objects keep insertion order; duplicate keys parsed from
    /// input keep the last value (org.json semantics).
    #[derive(Clone, Debug, PartialEq)]
    pub enum JsonValue {
        Null,
        Bool(bool),
        Number(JsonNumber),
        String(String),
        Array(Vec<JsonValue>),
        Object(Vec<(String, JsonValue)>),
    }

    impl JsonValue {
        pub fn int(v: i64) -> Self {
            JsonValue::Number(JsonNumber::Int(v))
        }

        pub fn float(v: f64) -> Self {
            JsonValue::Number(JsonNumber::Float(v))
        }

        pub fn string(v: impl Into<String>) -> Self {
            JsonValue::String(v.into())
        }

        pub fn array(values: Vec<JsonValue>) -> Self {
            JsonValue::Array(values)
        }

        pub fn object(entries: Vec<(String, JsonValue)>) -> Self {
            JsonValue::Object(entries)
        }

        pub fn is_null(&self) -> bool {
            matches!(self, JsonValue::Null)
        }

        pub fn as_bool(&self) -> Option<bool> {
            match self {
                JsonValue::Bool(b) => Some(*b),
                _ => None,
            }
        }

        pub fn as_str(&self) -> Option<&str> {
            match self {
                JsonValue::String(s) => Some(s.as_str()),
                _ => None,
            }
        }

        pub fn as_i64(&self) -> Option<i64> {
            match self {
                JsonValue::Number(n) => n.as_i64(),
                _ => None,
            }
        }

        pub fn as_f64(&self) -> Option<f64> {
            match self {
                JsonValue::Number(n) => Some(n.as_f64()),
                _ => None,
            }
        }

        pub fn as_array(&self) -> Option<&[JsonValue]> {
            match self {
                JsonValue::Array(items) => Some(items),
                _ => None,
            }
        }

        pub fn as_array_mut(&mut self) -> Option<&mut Vec<JsonValue>> {
            match self {
                JsonValue::Array(items) => Some(items),
                _ => None,
            }
        }

        pub fn as_object(&self) -> Option<&[(String, JsonValue)]> {
            match self {
                JsonValue::Object(entries) => Some(entries),
                _ => None,
            }
        }

        pub fn as_object_mut(&mut self) -> Option<&mut Vec<(String, JsonValue)>> {
            match self {
                JsonValue::Object(entries) => Some(entries),
                _ => None,
            }
        }

        /// Look up a key when this value is an object.
        pub fn get(&self, key: &str) -> Option<&JsonValue> {
            match self {
                JsonValue::Object(entries) => entries
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v),
                _ => None,
            }
        }

        pub fn get_mut(&mut self, key: &str) -> Option<&mut JsonValue> {
            match self {
                JsonValue::Object(entries) => entries
                    .iter_mut()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v),
                _ => None,
            }
        }

        pub fn get_str(&self, key: &str) -> Option<&str> {
            self.get(key).and_then(JsonValue::as_str)
        }

        pub fn get_i64(&self, key: &str) -> Option<i64> {
            self.get(key).and_then(JsonValue::as_i64)
        }

        pub fn get_f64(&self, key: &str) -> Option<f64> {
            self.get(key).and_then(JsonValue::as_f64)
        }

        pub fn get_bool(&self, key: &str) -> Option<bool> {
            self.get(key).and_then(JsonValue::as_bool)
        }

        pub fn get_array(&self, key: &str) -> Option<&[JsonValue]> {
            self.get(key).and_then(JsonValue::as_array)
        }

        pub fn get_object(&self, key: &str) -> Option<&[(String, JsonValue)]> {
            self.get(key).and_then(JsonValue::as_object)
        }

        /// Index into an array.
        pub fn index(&self, i: usize) -> Option<&JsonValue> {
            self.as_array().and_then(|items| items.get(i))
        }

        /// Insert or replace an object entry. Returns `false` when `self` is
        /// not an object.
        pub fn set(&mut self, key: impl Into<String>, value: JsonValue) -> bool {
            let JsonValue::Object(entries) = self else {
                return false;
            };
            let key = key.into();
            if let Some(slot) = entries.iter_mut().find(|(k, _)| *k == key) {
                slot.1 = value;
            } else {
                entries.push((key, value));
            }
            true
        }

        /// Append to an array. Returns `false` when `self` is not an array.
        pub fn push(&mut self, value: JsonValue) -> bool {
            match self {
                JsonValue::Array(items) => {
                    items.push(value);
                    true
                }
                _ => false,
            }
        }

        /// Remove an object key, returning the old value.
        pub fn remove(&mut self, key: &str) -> Option<JsonValue> {
            let JsonValue::Object(entries) = self else {
                return None;
            };
            let idx = entries.iter().position(|(k, _)| k == key)?;
            Some(entries.remove(idx).1)
        }

        /// Number of array elements, object entries, or string bytes;
        /// zero for scalars.
        pub fn len(&self) -> usize {
            match self {
                JsonValue::Array(items) => items.len(),
                JsonValue::Object(entries) => entries.len(),
                JsonValue::String(s) => s.len(),
                _ => 0,
            }
        }

        pub fn is_empty(&self) -> bool {
            self.len() == 0
        }

        /// Parse a complete JSON document.
        pub fn parse(input: &str) -> Result<JsonValue, JsonError> {
            let input = input.strip_prefix('\u{feff}').unwrap_or(input);
            let mut parser = Parser {
                input,
                pos: 0,
                depth: 0,
            };
            parser.skip_ws();
            let value = parser.parse_value()?;
            parser.skip_ws();
            if parser.pos != parser.input.len() {
                return Err(JsonError::at(parser.pos, "unexpected trailing characters"));
            }
            Ok(value)
        }

        /// Parse a JSON document from UTF-8 bytes.
        pub fn parse_bytes(bytes: &[u8]) -> Result<JsonValue, JsonError> {
            match std::str::from_utf8(bytes) {
                Ok(s) => JsonValue::parse(s),
                Err(e) => Err(JsonError::at(e.valid_up_to(), "invalid UTF-8 in JSON input")),
            }
        }

        /// Serialize to compact JSON.
        pub fn to_json_string(&self) -> String {
            let mut out = String::new();
            self.write_json(&mut out);
            out
        }

        pub fn write_json(&self, out: &mut String) {
            match self {
                JsonValue::Null => out.push_str("null"),
                JsonValue::Bool(true) => out.push_str("true"),
                JsonValue::Bool(false) => out.push_str("false"),
                JsonValue::Number(JsonNumber::Int(v)) => out.push_str(&v.to_string()),
                JsonValue::Number(JsonNumber::Float(v)) => {
                    if v.is_finite() {
                        out.push_str(&format!("{v:?}"));
                    } else {
                        out.push_str("null");
                    }
                }
                JsonValue::String(s) => escape_json_string(s, out),
                JsonValue::Array(items) => {
                    out.push('[');
                    for (i, item) in items.iter().enumerate() {
                        if i > 0 {
                            out.push(',');
                        }
                        item.write_json(out);
                    }
                    out.push(']');
                }
                JsonValue::Object(entries) => {
                    out.push('{');
                    for (i, (key, value)) in entries.iter().enumerate() {
                        if i > 0 {
                            out.push(',');
                        }
                        escape_json_string(key, out);
                        out.push(':');
                        value.write_json(out);
                    }
                    out.push('}');
                }
            }
        }
    }

    impl fmt::Display for JsonValue {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.to_json_string())
        }
    }

    impl FromStr for JsonValue {
        type Err = JsonError;

        fn from_str(s: &str) -> Result<Self, JsonError> {
            JsonValue::parse(s)
        }
    }

    fn escape_json_string(s: &str, out: &mut String) {
        out.push('"');
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\u{0008}' => out.push_str("\\b"),
                '\u{000C}' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
    }

    /// JSON parse error with a byte offset.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct JsonError {
        pub pos: usize,
        pub message: String,
    }

    impl JsonError {
        fn at(pos: usize, message: impl Into<String>) -> Self {
            Self {
                pos,
                message: message.into(),
            }
        }
    }

    impl fmt::Display for JsonError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "JSON error at byte {}: {}", self.pos, self.message)
        }
    }

    impl std::error::Error for JsonError {}

    struct Parser<'a> {
        input: &'a str,
        pos: usize,
        depth: usize,
    }

    impl<'a> Parser<'a> {
        fn err<T>(&self, message: impl Into<String>) -> Result<T, JsonError> {
            Err(JsonError::at(self.pos, message))
        }

        fn peek(&self) -> Option<u8> {
            self.input.as_bytes().get(self.pos).copied()
        }

        fn skip_ws(&mut self) {
            while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
                self.pos += 1;
            }
        }

        fn enter(&mut self) -> Result<(), JsonError> {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return self.err("nesting too deep");
            }
            Ok(())
        }

        fn leave(&mut self) {
            self.depth -= 1;
        }

        fn expect_literal(&mut self, lit: &str) -> Result<(), JsonError> {
            if self.input[self.pos..].starts_with(lit) {
                self.pos += lit.len();
                Ok(())
            } else {
                self.err(format!("expected '{lit}'"))
            }
        }

        fn parse_value(&mut self) -> Result<JsonValue, JsonError> {
            match self.peek() {
                None => self.err("unexpected end of input"),
                Some(b'n') => {
                    self.expect_literal("null")?;
                    Ok(JsonValue::Null)
                }
                Some(b't') => {
                    self.expect_literal("true")?;
                    Ok(JsonValue::Bool(true))
                }
                Some(b'f') => {
                    self.expect_literal("false")?;
                    Ok(JsonValue::Bool(false))
                }
                Some(b'"') => Ok(JsonValue::String(self.parse_string()?)),
                Some(b'[') => self.parse_array(),
                Some(b'{') => self.parse_object(),
                Some(b'-' | b'0'..=b'9') => self.parse_number(),
                Some(_) => self.err("unexpected character"),
            }
        }

        fn parse_array(&mut self) -> Result<JsonValue, JsonError> {
            self.enter()?;
            self.pos += 1;
            let mut items = Vec::new();
            self.skip_ws();
            if self.peek() == Some(b']') {
                self.pos += 1;
                self.leave();
                return Ok(JsonValue::Array(items));
            }
            loop {
                self.skip_ws();
                let value = self.parse_value()?;
                items.push(value);
                self.skip_ws();
                match self.peek() {
                    Some(b',') => {
                        self.pos += 1;
                        self.skip_ws();
                        if self.peek() == Some(b']') {
                            return self.err("trailing comma in array");
                        }
                    }
                    Some(b']') => {
                        self.pos += 1;
                        break;
                    }
                    Some(_) => return self.err("expected ',' or ']' in array"),
                    None => return self.err("unterminated array"),
                }
            }
            self.leave();
            Ok(JsonValue::Array(items))
        }

        fn parse_object(&mut self) -> Result<JsonValue, JsonError> {
            self.enter()?;
            self.pos += 1;
            let mut entries: Vec<(String, JsonValue)> = Vec::new();
            self.skip_ws();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                self.leave();
                return Ok(JsonValue::Object(entries));
            }
            loop {
                self.skip_ws();
                if self.peek() != Some(b'"') {
                    return self.err("expected string key in object");
                }
                let key = self.parse_string()?;
                self.skip_ws();
                if self.peek() != Some(b':') {
                    return self.err("expected ':' after object key");
                }
                self.pos += 1;
                self.skip_ws();
                let value = self.parse_value()?;
                if let Some(slot) = entries.iter_mut().find(|(k, _)| *k == key) {
                    slot.1 = value;
                } else {
                    entries.push((key, value));
                }
                self.skip_ws();
                match self.peek() {
                    Some(b',') => {
                        self.pos += 1;
                        self.skip_ws();
                        if self.peek() == Some(b'}') {
                            return self.err("trailing comma in object");
                        }
                    }
                    Some(b'}') => {
                        self.pos += 1;
                        break;
                    }
                    Some(_) => return self.err("expected ',' or '}' in object"),
                    None => return self.err("unterminated object"),
                }
            }
            self.leave();
            Ok(JsonValue::Object(entries))
        }

        fn parse_string(&mut self) -> Result<String, JsonError> {
            self.pos += 1; // opening quote
            let bytes = self.input.as_bytes();
            let mut out = String::new();
            let mut chunk_start = self.pos;
            loop {
                if self.pos >= bytes.len() {
                    return Err(JsonError::at(self.pos, "unterminated string"));
                }
                match bytes[self.pos] {
                    b'"' => {
                        out.push_str(&self.input[chunk_start..self.pos]);
                        self.pos += 1;
                        return Ok(out);
                    }
                    b'\\' => {
                        out.push_str(&self.input[chunk_start..self.pos]);
                        self.pos += 1;
                        let esc = match bytes.get(self.pos).copied() {
                            Some(b) => b,
                            None => return Err(JsonError::at(self.pos, "unterminated escape")),
                        };
                        let esc_pos = self.pos;
                        self.pos += 1;
                        match esc {
                            b'"' => out.push('"'),
                            b'\\' => out.push('\\'),
                            b'/' => out.push('/'),
                            b'b' => out.push('\u{0008}'),
                            b'f' => out.push('\u{000C}'),
                            b'n' => out.push('\n'),
                            b'r' => out.push('\r'),
                            b't' => out.push('\t'),
                            b'u' => {
                                let c = self.parse_unicode_escape()?;
                                out.push(c);
                            }
                            other => {
                                return Err(JsonError::at(
                                    esc_pos,
                                    format!("invalid escape '\\{}'", other as char),
                                ))
                            }
                        }
                        chunk_start = self.pos;
                    }
                    0x00..=0x1F => {
                        return Err(JsonError::at(
                            self.pos,
                            "unescaped control character in string",
                        ))
                    }
                    _ => self.pos += 1,
                }
            }
        }

        fn parse_unicode_escape(&mut self) -> Result<char, JsonError> {
            let hi = self.read_hex4()?;
            if (0xD800..=0xDBFF).contains(&hi) {
                let bytes = self.input.as_bytes();
                if bytes.get(self.pos) == Some(&b'\\') && bytes.get(self.pos + 1) == Some(&b'u') {
                    self.pos += 2;
                    let lo = self.read_hex4()?;
                    if (0xDC00..=0xDFFF).contains(&lo) {
                        let cp =
                            0x10000 + (((hi as u32) - 0xD800) << 10) + ((lo as u32) - 0xDC00);
                        return char::from_u32(cp)
                            .ok_or_else(|| JsonError::at(self.pos, "invalid unicode escape"));
                    }
                    return Err(JsonError::at(
                        self.pos,
                        "invalid low surrogate in unicode escape",
                    ));
                }
                return Err(JsonError::at(
                    self.pos,
                    "unpaired high surrogate in unicode escape",
                ));
            }
            if (0xDC00..=0xDFFF).contains(&hi) {
                return Err(JsonError::at(
                    self.pos,
                    "unpaired low surrogate in unicode escape",
                ));
            }
            char::from_u32(hi as u32)
                .ok_or_else(|| JsonError::at(self.pos, "invalid unicode escape"))
        }

        fn read_hex4(&mut self) -> Result<u16, JsonError> {
            let bytes = self.input.as_bytes();
            if self.pos + 4 > bytes.len() {
                return Err(JsonError::at(self.pos, "truncated unicode escape"));
            }
            let mut value: u16 = 0;
            for i in 0..4 {
                let b = bytes[self.pos + i];
                let digit = match b {
                    b'0'..=b'9' => b - b'0',
                    b'a'..=b'f' => b - b'a' + 10,
                    b'A'..=b'F' => b - b'A' + 10,
                    _ => {
                        return Err(JsonError::at(
                            self.pos + i,
                            "invalid hex digit in unicode escape",
                        ))
                    }
                };
                value = (value << 4) | digit as u16;
            }
            self.pos += 4;
            Ok(value)
        }

        fn parse_number(&mut self) -> Result<JsonValue, JsonError> {
            let start = self.pos;
            let bytes = self.input.as_bytes();
            if bytes.get(self.pos) == Some(&b'-') {
                self.pos += 1;
            }
            match bytes.get(self.pos).copied() {
                Some(b'0') => {
                    self.pos += 1;
                    if matches!(bytes.get(self.pos), Some(b'0'..=b'9')) {
                        return Err(JsonError::at(self.pos, "leading zeros are not allowed"));
                    }
                }
                Some(b'1'..=b'9') => {
                    while matches!(bytes.get(self.pos), Some(b'0'..=b'9')) {
                        self.pos += 1;
                    }
                }
                _ => return Err(JsonError::at(self.pos, "invalid number")),
            }
            let mut is_float = false;
            if bytes.get(self.pos) == Some(&b'.') {
                is_float = true;
                self.pos += 1;
                if !matches!(bytes.get(self.pos), Some(b'0'..=b'9')) {
                    return Err(JsonError::at(
                        self.pos,
                        "expected digit after decimal point",
                    ));
                }
                while matches!(bytes.get(self.pos), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            if matches!(bytes.get(self.pos), Some(b'e' | b'E')) {
                is_float = true;
                self.pos += 1;
                if matches!(bytes.get(self.pos), Some(b'+' | b'-')) {
                    self.pos += 1;
                }
                if !matches!(bytes.get(self.pos), Some(b'0'..=b'9')) {
                    return Err(JsonError::at(self.pos, "expected digit in exponent"));
                }
                while matches!(bytes.get(self.pos), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            let text = &self.input[start..self.pos];
            if !is_float {
                if let Ok(v) = text.parse::<i64>() {
                    return Ok(JsonValue::Number(JsonNumber::Int(v)));
                }
            }
            match text.parse::<f64>() {
                Ok(f) if f.is_finite() => Ok(JsonValue::Number(JsonNumber::Float(f))),
                _ => Err(JsonError::at(start, "number out of range")),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn number_kinds_are_distinct() {
            assert_eq!(JsonValue::parse("1").unwrap(), JsonValue::int(1));
            assert_eq!(JsonValue::parse("1.0").unwrap(), JsonValue::float(1.0));
            assert_eq!(JsonValue::parse("1e3").unwrap(), JsonValue::float(1000.0));
            assert_eq!(
                JsonValue::parse("9223372036854775807").unwrap(),
                JsonValue::int(i64::MAX)
            );
            assert!(matches!(
                JsonValue::parse("9223372036854775808").unwrap(),
                JsonValue::Number(JsonNumber::Float(_))
            ));
        }

        #[test]
        fn depth_limit_is_enforced() {
            let deep = "[".repeat(MAX_DEPTH + 1) + &"]".repeat(MAX_DEPTH + 1);
            let err = JsonValue::parse(&deep).unwrap_err();
            assert!(err.message.contains("nesting too deep"));
            let ok = "[".repeat(MAX_DEPTH) + &"]".repeat(MAX_DEPTH);
            assert!(JsonValue::parse(&ok).is_ok());
        }

        #[test]
        fn serialize_escapes_control_characters() {
            let v = JsonValue::string("a\u{0001}\n\t\"\\");
            assert_eq!(v.to_json_string(), "\"a\\u0001\\n\\t\\\"\\\\\"");
        }
    }
}

/// Minimal HTTP/1.1 client over `std::net::TcpStream` (plain `http://` only).
pub mod http {
    use super::json::{JsonError, JsonValue};
    use super::{StorageError, StorageResult};
    use std::io::{self, BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
    use std::time::Duration;

    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
    pub const DEFAULT_MAX_BODY: usize = 64 * 1024 * 1024;
    const MAX_HEAD_BYTES: usize = 256 * 1024;

    /// A single HTTP request. Build with [`HttpRequest::get`] (or `post`,
    /// `put`, `delete`), chain [`header`](HttpRequest::header) /
    /// [`body`](HttpRequest::body) / [`timeout`](HttpRequest::timeout), then
    /// call [`send`](HttpRequest::send).
    #[derive(Clone, Debug)]
    pub struct HttpRequest {
        pub method: String,
        pub url: String,
        pub headers: Vec<(String, String)>,
        pub body: Option<Vec<u8>>,
        pub timeout: Option<Duration>,
        pub max_body: Option<usize>,
    }

    impl HttpRequest {
        pub fn new(method: &str, url: &str) -> Self {
            Self {
                method: method.trim().to_ascii_uppercase(),
                url: url.to_string(),
                headers: Vec::new(),
                body: None,
                timeout: None,
                max_body: None,
            }
        }

        pub fn get(url: &str) -> Self {
            Self::new("GET", url)
        }

        pub fn post(url: &str, body: impl Into<Vec<u8>>) -> Self {
            let mut req = Self::new("POST", url);
            req.body = Some(body.into());
            req
        }

        pub fn put(url: &str, body: impl Into<Vec<u8>>) -> Self {
            let mut req = Self::new("PUT", url);
            req.body = Some(body.into());
            req
        }

        pub fn delete(url: &str) -> Self {
            Self::new("DELETE", url)
        }

        pub fn header(mut self, name: &str, value: &str) -> Self {
            self.headers.push((name.to_string(), value.to_string()));
            self
        }

        pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
            self.body = Some(body.into());
            self
        }

        pub fn timeout(mut self, timeout: Duration) -> Self {
            self.timeout = Some(timeout);
            self
        }

        pub fn max_body(mut self, max: usize) -> Self {
            self.max_body = Some(max);
            self
        }

        /// Execute with default timeout/body limits.
        pub fn send(&self) -> StorageResult<HttpResponse> {
            HttpClient::new().send(self)
        }
    }

    /// Response returned by the HTTP client.
    #[derive(Clone, Debug)]
    pub struct HttpResponse {
        pub version: String,
        pub status: u16,
        pub reason: String,
        pub headers: Vec<(String, String)>,
        pub body: Vec<u8>,
    }

    impl HttpResponse {
        /// First header value with this name (case-insensitive).
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }

        /// Every value for this header name (case-insensitive).
        pub fn headers_all(&self, name: &str) -> Vec<&str> {
            self.headers
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
                .collect()
        }

        /// Body decoded as UTF-8 (lossy).
        pub fn text(&self) -> String {
            String::from_utf8_lossy(&self.body).into_owned()
        }

        /// Parse the body as JSON.
        pub fn json(&self) -> Result<JsonValue, JsonError> {
            JsonValue::parse_bytes(&self.body)
        }

        pub fn is_success(&self) -> bool {
            (200..300).contains(&self.status)
        }
    }

    /// Reusable HTTP client configuration.
    #[derive(Clone, Debug)]
    pub struct HttpClient {
        pub timeout: Duration,
        pub max_body: usize,
    }

    impl Default for HttpClient {
        fn default() -> Self {
            Self::new()
        }
    }

    impl HttpClient {
        pub fn new() -> Self {
            Self {
                timeout: DEFAULT_TIMEOUT,
                max_body: DEFAULT_MAX_BODY,
            }
        }

        pub fn with_timeout(timeout: Duration) -> Self {
            Self {
                timeout,
                ..Self::new()
            }
        }

        pub fn with_max_body(max_body: usize) -> Self {
            Self {
                max_body,
                ..Self::new()
            }
        }

        /// Send a request. Per-request timeout/max_body override the client
        /// defaults when set.
        pub fn send(&self, req: &HttpRequest) -> StorageResult<HttpResponse> {
            let method = req.method.trim().to_ascii_uppercase();
            if method.is_empty() || !method.bytes().all(is_token_char) {
                return Err(StorageError::InvalidData(format!(
                    "invalid HTTP method {:?}",
                    req.method
                )));
            }
            let url = parse_url(&req.url)?;
            let timeout = req.timeout.unwrap_or(self.timeout);
            let max_body = req.max_body.unwrap_or(self.max_body);
            for (name, value) in &req.headers {
                if name.is_empty()
                    || name.bytes().any(|b| {
                        b == b'\r'
                            || b == b'\n'
                            || b == b':'
                            || b == b' '
                            || b == b'\t'
                            || b <= 0x20
                            || b == 0x7f
                    })
                {
                    return Err(StorageError::InvalidData(format!(
                        "invalid HTTP header name {name:?}"
                    )));
                }
                if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
                    return Err(StorageError::InvalidData(format!(
                        "invalid HTTP header value for {name:?}: contains CR, LF or NUL"
                    )));
                }
            }
            let has_header = |name: &str| {
                req.headers
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case(name))
            };
            let body = req.body.as_deref().unwrap_or(&[]);
            let mut head = String::new();
            head.push_str(&method);
            head.push(' ');
            head.push_str(&url.path);
            head.push_str(" HTTP/1.1\r\n");
            if !has_header("host") {
                head.push_str(&format!("Host: {}\r\n", url.host_header));
            }
            if !has_header("user-agent") {
                head.push_str("User-Agent: minidex-http/0.1\r\n");
            }
            if !has_header("accept") {
                head.push_str("Accept: */*\r\n");
            }
            for (name, value) in &req.headers {
                head.push_str(name);
                head.push_str(": ");
                head.push_str(value);
                head.push_str("\r\n");
            }
            if !has_header("content-length")
                && !has_header("transfer-encoding")
                && (req.body.is_some() || matches!(method.as_str(), "POST" | "PUT" | "PATCH"))
            {
                head.push_str(&format!("Content-Length: {}\r\n", body.len()));
            }
            if !has_header("connection") {
                head.push_str("Connection: close\r\n");
            }
            head.push_str("\r\n");

            let mut stream = connect(&url, timeout)?;
            stream.set_read_timeout(Some(timeout)).map_err(StorageError::Io)?;
            stream.set_write_timeout(Some(timeout)).map_err(StorageError::Io)?;
            let _ = stream.set_nodelay(true);
            let write_result = stream
                .write_all(head.as_bytes())
                .and_then(|_| stream.write_all(body))
                .and_then(|_| stream.flush());
            if let Err(e) = write_result {
                return Err(map_io(e, "sending request"));
            }

            // Read response head up to the blank line.
            let mut buf: Vec<u8> = Vec::with_capacity(4096);
            let mut tmp = [0u8; 4096];
            let mut search_from = 0usize;
            let (head_len, sep_len) = loop {
                if let Some(found) = find_head_end(&buf, search_from) {
                    break found;
                }
                if buf.len() > MAX_HEAD_BYTES {
                    return Err(StorageError::Http(format!(
                        "response headers exceed {MAX_HEAD_BYTES} bytes"
                    )));
                }
                let n = match stream.read(&mut tmp) {
                    Ok(n) => n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(map_io(e, "reading response")),
                };
                if n == 0 {
                    return Err(StorageError::Http(
                        "connection closed before response headers were complete".to_string(),
                    ));
                }
                let prev_len = buf.len();
                buf.extend_from_slice(&tmp[..n]);
                search_from = prev_len.saturating_sub(3);
            };
            let head_text = String::from_utf8_lossy(&buf[..head_len]).into_owned();
            let initial = buf[head_len + sep_len..].to_vec();

            let mut lines = head_text.split('\n');
            let status_line = lines.next().unwrap_or("").trim_end_matches('\r');
            let mut parts = status_line.splitn(3, ' ');
            let version = parts.next().unwrap_or("").to_string();
            if !version.starts_with("HTTP/") {
                return Err(StorageError::Http(format!(
                    "malformed HTTP status line: {status_line:?}"
                )));
            }
            let status_str = parts.next().ok_or_else(|| {
                StorageError::Http(format!("malformed HTTP status line: {status_line:?}"))
            })?;
            if status_str.len() != 3 || !status_str.bytes().all(|b| b.is_ascii_digit()) {
                return Err(StorageError::Http(format!(
                    "malformed HTTP status code: {status_str:?}"
                )));
            }
            let status: u16 = status_str
                .parse()
                .map_err(|_| StorageError::Http(format!("malformed HTTP status code: {status_str:?}")))?;
            let reason = parts.next().unwrap_or("").trim_end_matches('\r').to_string();
            let mut headers = Vec::new();
            for line in lines {
                let line = line.trim_end_matches('\r');
                if line.is_empty() {
                    continue;
                }
                let (name, value) = line.split_once(':').ok_or_else(|| {
                    StorageError::Http(format!("malformed HTTP header line: {line:?}"))
                })?;
                if name.trim().is_empty() {
                    return Err(StorageError::Http(format!(
                        "malformed HTTP header line: {line:?}"
                    )));
                }
                headers.push((name.trim().to_string(), value.trim().to_string()));
            }

            let no_body =
                method == "HEAD" || status == 204 || status == 304 || (100..200).contains(&status);
            let body_bytes = if no_body {
                Vec::new()
            } else {
                let chunked = headers
                    .iter()
                    .filter(|(k, _)| k.eq_ignore_ascii_case("transfer-encoding"))
                    .any(|(_, v)| {
                        v.to_ascii_lowercase()
                            .split(',')
                            .any(|token| token.trim() == "chunked")
                    });
                if chunked {
                    let reader = io::Cursor::new(initial).chain(&mut stream);
                    let mut buffered = BufReader::new(reader);
                    read_chunked(&mut buffered, max_body)?
                } else if let Some(cl) = headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                    .map(|(_, v)| v.as_str())
                {
                    let len: usize = cl.trim().parse().map_err(|_| {
                        StorageError::Http(format!("invalid Content-Length {cl:?}"))
                    })?;
                    if len > max_body {
                        return Err(StorageError::Http(format!(
                            "response body of {len} bytes exceeds limit of {max_body} bytes"
                        )));
                    }
                    let mut body = vec![0u8; len];
                    let have = initial.len().min(len);
                    body[..have].copy_from_slice(&initial[..have]);
                    read_exact_from(&mut stream, &mut body[have..], "reading response body")?;
                    body
                } else {
                    let mut body = initial;
                    read_to_end_limited(&mut stream, &mut body, max_body)?;
                    body
                }
            };

            Ok(HttpResponse {
                version,
                status,
                reason,
                headers,
                body: body_bytes,
            })
        }

        pub fn get(&self, url: &str) -> StorageResult<HttpResponse> {
            self.send(&HttpRequest::get(url))
        }

        pub fn post(
            &self,
            url: &str,
            content_type: &str,
            body: &[u8],
        ) -> StorageResult<HttpResponse> {
            self.send(
                &HttpRequest::post(url, body.to_vec()).header("Content-Type", content_type),
            )
        }

        pub fn put(
            &self,
            url: &str,
            content_type: &str,
            body: &[u8],
        ) -> StorageResult<HttpResponse> {
            self.send(&HttpRequest::put(url, body.to_vec()).header("Content-Type", content_type))
        }

        pub fn delete(&self, url: &str) -> StorageResult<HttpResponse> {
            self.send(&HttpRequest::delete(url))
        }
    }

    /// One-shot GET with default settings.
    pub fn http_get(url: &str) -> StorageResult<HttpResponse> {
        HttpClient::new().get(url)
    }

    /// One-shot POST with the given content type.
    pub fn http_post(url: &str, content_type: &str, body: &[u8]) -> StorageResult<HttpResponse> {
        HttpClient::new().post(url, content_type, body)
    }

    #[derive(Debug)]
    struct ParsedUrl {
        host: String,
        port: u16,
        host_header: String,
        path: String,
    }

    fn is_token_char(b: u8) -> bool {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.' | b'^' | b'_'
                    | b'`' | b'|' | b'~'
            )
    }

    fn parse_port(text: &str, raw: &str) -> StorageResult<u16> {
        let port: u16 = text
            .parse()
            .map_err(|_| StorageError::InvalidUrl(format!("invalid port in URL {raw:?}")))?;
        if port == 0 {
            return Err(StorageError::InvalidUrl(format!(
                "invalid port 0 in URL {raw:?}"
            )));
        }
        Ok(port)
    }

    fn parse_url(raw: &str) -> StorageResult<ParsedUrl> {
        let url = raw.trim();
        if url.bytes().any(|b| b <= 0x20 || b == 0x7f) {
            return Err(StorageError::InvalidUrl(format!(
                "URL contains whitespace or control characters: {raw:?}"
            )));
        }
        let (scheme, rest) = url.split_once("://").ok_or_else(|| {
            StorageError::InvalidUrl(format!("URL is missing a scheme: {raw:?}"))
        })?;
        match scheme.to_ascii_lowercase().as_str() {
            "http" => {}
            "https" => {
                return Err(StorageError::UnsupportedScheme(
                    "https is not supported: this client has no TLS backend; use http:// or terminate TLS in the host"
                        .to_string(),
                ))
            }
            other => {
                return Err(StorageError::UnsupportedScheme(format!(
                    "scheme '{other}' is not supported: only http:// is supported"
                )))
            }
        }
        let rest = rest.split('#').next().unwrap_or("");
        let (authority, suffix) = match rest.find(['/', '?']) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        if authority.is_empty() {
            return Err(StorageError::InvalidUrl(format!(
                "URL has no host: {raw:?}"
            )));
        }
        if authority.contains('@') {
            return Err(StorageError::InvalidUrl(
                "URL userinfo (user:pass@host) is not supported".to_string(),
            ));
        }
        let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
            let end = after_bracket.find(']').ok_or_else(|| {
                StorageError::InvalidUrl(format!("unterminated IPv6 host in URL {raw:?}"))
            })?;
            let host = after_bracket[..end].to_string();
            let after = &after_bracket[end + 1..];
            let port = if after.is_empty() {
                80
            } else {
                let p = after.strip_prefix(':').ok_or_else(|| {
                    StorageError::InvalidUrl(format!("invalid authority in URL {raw:?}"))
                })?;
                parse_port(p, raw)?
            };
            if host.is_empty() {
                return Err(StorageError::InvalidUrl(format!(
                    "URL has no host: {raw:?}"
                )));
            }
            (host, port)
        } else if let Some((h, p)) = authority.rsplit_once(':') {
            if h.contains(':') {
                return Err(StorageError::InvalidUrl(format!(
                    "invalid host in URL {raw:?}"
                )));
            }
            (h.to_string(), parse_port(p, raw)?)
        } else {
            (authority.to_string(), 80)
        };
        if host.is_empty() || host.contains(['/', '?', '[', ']']) {
            return Err(StorageError::InvalidUrl(format!(
                "invalid host in URL {raw:?}"
            )));
        }
        let host_header = if host.contains(':') {
            if port == 80 {
                format!("[{host}]")
            } else {
                format!("[{host}]:{port}")
            }
        } else if port == 80 {
            host.clone()
        } else {
            format!("{host}:{port}")
        };
        let path = if suffix.is_empty() {
            "/".to_string()
        } else if suffix.starts_with('?') {
            format!("/{suffix}")
        } else {
            suffix.to_string()
        };
        Ok(ParsedUrl {
            host,
            port,
            host_header,
            path,
        })
    }

    fn connect(url: &ParsedUrl, timeout: Duration) -> StorageResult<TcpStream> {
        let addrs: Vec<SocketAddr> = (url.host.as_str(), url.port)
            .to_socket_addrs()
            .map_err(|e| {
                StorageError::Http(format!("cannot resolve host '{}': {e}", url.host))
            })?
            .collect();
        if addrs.is_empty() {
            return Err(StorageError::Http(format!(
                "cannot resolve host '{}': no addresses",
                url.host
            )));
        }
        let mut last_err: Option<io::Error> = None;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(stream) => return Ok(stream),
                Err(e) => {
                    let timed = matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    );
                    last_err = Some(e);
                    if timed {
                        break;
                    }
                }
            }
        }
        let err = last_err.unwrap_or_else(|| io::Error::other("connection failed"));
        if matches!(
            err.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ) {
            Err(StorageError::Timeout(format!(
                "connecting to {}:{} timed out",
                url.host, url.port
            )))
        } else {
            Err(StorageError::Io(err))
        }
    }

    fn map_io(e: io::Error, what: &str) -> StorageError {
        match e.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
                StorageError::Timeout(format!("{what}: timed out ({e})"))
            }
            _ => StorageError::Io(e),
        }
    }

    fn find_head_end(buf: &[u8], from: usize) -> Option<(usize, usize)> {
        let mut i = from;
        while i < buf.len() {
            if buf[i] == b'\r' && buf[i..].starts_with(b"\r\n\r\n") {
                return Some((i, 4));
            }
            if buf[i] == b'\n' && buf[i..].starts_with(b"\n\n") {
                return Some((i, 2));
            }
            i += 1;
        }
        None
    }

    fn read_exact_from<R: Read>(r: &mut R, buf: &mut [u8], what: &str) -> StorageResult<()> {
        let mut filled = 0;
        while filled < buf.len() {
            match r.read(&mut buf[filled..]) {
                Ok(0) => {
                    return Err(StorageError::Http(format!("unexpected EOF while {what}")));
                }
                Ok(n) => filled += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(map_io(e, what)),
            }
        }
        Ok(())
    }

    fn read_to_end_limited<R: Read>(r: &mut R, out: &mut Vec<u8>, max: usize) -> StorageResult<()> {
        let mut tmp = [0u8; 8192];
        loop {
            if out.len() > max {
                return Err(StorageError::Http(format!(
                    "response body exceeds limit of {max} bytes"
                )));
            }
            match r.read(&mut tmp) {
                Ok(0) => return Ok(()),
                Ok(n) => {
                    out.extend_from_slice(&tmp[..n]);
                    if out.len() > max {
                        return Err(StorageError::Http(format!(
                            "response body exceeds limit of {max} bytes"
                        )));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(map_io(e, "reading response body")),
            }
        }
    }

    fn read_chunked<R: BufRead>(reader: &mut R, max_body: usize) -> StorageResult<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            let mut line = Vec::new();
            let n = reader
                .read_until(b'\n', &mut line)
                .map_err(|e| map_io(e, "reading chunk header"))?;
            if n == 0 {
                return Err(StorageError::Http(
                    "unexpected EOF in chunked response".to_string(),
                ));
            }
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            let line_str = std::str::from_utf8(&line)
                .map_err(|_| StorageError::Http("invalid chunk size line".to_string()))?;
            let size_part = line_str.split(';').next().unwrap_or("").trim();
            if size_part.is_empty() {
                return Err(StorageError::Http("empty chunk size line".to_string()));
            }
            let size = usize::from_str_radix(size_part, 16)
                .map_err(|_| StorageError::Http(format!("invalid chunk size {size_part:?}")))?;
            if size == 0 {
                // Consume optional trailers up to the terminating blank line.
                loop {
                    let mut trailer = Vec::new();
                    let n = reader
                        .read_until(b'\n', &mut trailer)
                        .map_err(|e| map_io(e, "reading chunk trailer"))?;
                    if n == 0 {
                        break;
                    }
                    if trailer.iter().all(|b| matches!(b, b'\r' | b'\n')) {
                        break;
                    }
                }
                break;
            }
            if out.len().saturating_add(size) > max_body {
                return Err(StorageError::Http(format!(
                    "response body exceeds limit of {max_body} bytes"
                )));
            }
            let start = out.len();
            out.resize(start + size, 0);
            reader
                .read_exact(&mut out[start..])
                .map_err(|e| map_exact(e, "reading chunk data"))?;
            let mut crlf = [0u8; 2];
            reader
                .read_exact(&mut crlf)
                .map_err(|e| map_exact(e, "reading chunk terminator"))?;
            if &crlf != b"\r\n" {
                return Err(StorageError::Http(
                    "malformed chunk terminator in chunked response".to_string(),
                ));
            }
        }
        Ok(out)
    }

    fn map_exact(e: io::Error, what: &str) -> StorageError {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            StorageError::Http(format!("unexpected EOF while {what}"))
        } else {
            map_io(e, what)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn url_parser_handles_paths_queries_ports_and_ipv6() {
            let u = parse_url("http://example.com").unwrap();
            assert_eq!((u.host.as_str(), u.port, u.path.as_str()), ("example.com", 80, "/"));
            assert_eq!(u.host_header, "example.com");

            let u = parse_url("http://example.com:8080/a/b?c=d#frag").unwrap();
            assert_eq!(u.port, 8080);
            assert_eq!(u.path, "/a/b?c=d");
            assert_eq!(u.host_header, "example.com:8080");

            let u = parse_url("http://example.com?x=1").unwrap();
            assert_eq!(u.path, "/?x=1");

            let u = parse_url("http://[::1]:8081/health").unwrap();
            assert_eq!((u.host.as_str(), u.port), ("::1", 8081));
            assert_eq!(u.host_header, "[::1]:8081");
            assert_eq!(u.path, "/health");
        }

        #[test]
        fn url_parser_rejects_https_and_bad_urls() {
            match parse_url("https://example.com/") {
                Err(StorageError::UnsupportedScheme(m)) => {
                    assert!(m.contains("https"));
                    assert!(m.contains("TLS"));
                }
                other => panic!("unexpected result: {other:?}"),
            }
            for bad in [
                "ftp://example.com/",
                "example.com/path",
                "http://",
                "http://host:0/",
                "http://host:abc/",
                "http://user:pw@host/",
                "http://host/a b",
                "http://[::1/",
            ] {
                assert!(
                    matches!(
                        parse_url(bad),
                        Err(StorageError::InvalidUrl(_) | StorageError::UnsupportedScheme(_))
                    ),
                    "expected {bad:?} to be rejected"
                );
            }
        }
    }
}
