// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room Android **Parcel** binary codec helpers.
//!
//! The Android `Parcel` wire format is a stream of little-endian 32-bit words
//! with every payload padded to a 4-byte boundary. This module implements the
//! subset used by AIDL-generated stubs and common system-service calls:
//! integers, booleans, floats, doubles, `String16` (UTF-16 with a length
//! prefix), `String8` (UTF-8 with a length prefix), byte/int arrays, the
//! interface-descriptor token, nullable-object markers and Parcelable headers.
//!
//! Everything is self-contained: no `unsafe`, no JNI, no `libbinder`, and no
//! code borrowed from another runtime.
//!
//! ```
//! use minidex_runtime::binder_parcel::{begin_service_call, ParcelReader};
//!
//! let mut call = begin_service_call("android.os.IServiceManager", 7);
//! call.write_string16("package");
//! let bytes = call.into_bytes();
//!
//! let mut reader = ParcelReader::new(&bytes);
//! let header = reader.enforce_call("android.os.IServiceManager", 7).unwrap();
//! assert_eq!(header.code, 7);
//! assert_eq!(reader.read_string16().unwrap().as_deref(), Some("package"));
//! ```

use std::fmt;

/// Every Parcel payload is padded to this many bytes.
pub const ALIGNMENT: usize = 4;
/// Length prefix used to mark a null string/array.
pub const NULL_LENGTH: i32 = -1;
/// Strict-mode policy word written by default in an interface token.
pub const DEFAULT_STRICT_MODE_POLICY: i32 = 0;

/// Errors returned by [`ParcelReader`] and the Parcelable/token helpers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParcelError {
    /// A read needed more bytes than remain in the buffer.
    UnexpectedEof {
        offset: usize,
        needed: usize,
        available: usize,
    },
    /// A length prefix was negative but not the `-1` null marker.
    InvalidLength { kind: &'static str, length: i32 },
    /// A required string/array was encoded as null (`-1` length).
    UnexpectedNull(&'static str),
    /// A `String16` payload was not valid UTF-16 (e.g. an unpaired surrogate).
    InvalidString16,
    /// A `String8` payload was not valid UTF-8.
    InvalidString8,
    /// A boolean word was neither `0` nor `1`.
    InvalidBoolean(i32),
    /// A nullable-object presence marker was neither `0` nor `1`.
    InvalidPresence(i32),
    /// `read_null` consumed a non-zero word.
    ExpectedNull(i32),
    /// The interface-descriptor token was absent (null `String16`).
    MissingInterfaceToken,
    /// The interface-descriptor token did not match the expected one.
    InterfaceMismatch {
        expected: String,
        actual: Option<String>,
    },
    /// The transaction code did not match the expected one.
    CodeMismatch { expected: u32, actual: u32 },
}

impl fmt::Display for ParcelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParcelError::UnexpectedEof {
                offset,
                needed,
                available,
            } => write!(
                f,
                "parcel underflow at offset {offset}: need {needed} bytes, {available} remain"
            ),
            ParcelError::InvalidLength { kind, length } => {
                write!(f, "invalid {kind} length prefix {length}")
            }
            ParcelError::UnexpectedNull(kind) => write!(f, "required {kind} is null"),
            ParcelError::InvalidString16 => write!(f, "string16 payload is not valid UTF-16"),
            ParcelError::InvalidString8 => write!(f, "string8 payload is not valid UTF-8"),
            ParcelError::InvalidBoolean(word) => {
                write!(f, "invalid boolean word {word} (expected 0 or 1)")
            }
            ParcelError::InvalidPresence(word) => {
                write!(f, "invalid presence marker {word} (expected 0 or 1)")
            }
            ParcelError::ExpectedNull(word) => {
                write!(f, "expected null marker 0, found {word}")
            }
            ParcelError::MissingInterfaceToken => {
                write!(f, "parcel has no interface descriptor token")
            }
            ParcelError::InterfaceMismatch { expected, actual } => match actual {
                Some(actual) => write!(
                    f,
                    "interface descriptor mismatch: expected `{expected}`, found `{actual}`"
                ),
                None => write!(f, "interface descriptor mismatch: expected `{expected}`, found null"),
            },
            ParcelError::CodeMismatch { expected, actual } => {
                write!(f, "transaction code mismatch: expected {expected}, found {actual}")
            }
        }
    }
}

impl std::error::Error for ParcelError {}

/// Interface-descriptor token at the start of an AIDL transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceToken {
    /// Fully-qualified AIDL descriptor, e.g. `android.content.pm.IPackageManager`.
    pub descriptor: String,
    /// Strict-mode policy word that precedes the descriptor on the wire.
    pub strict_mode_policy: i32,
}

/// Preamble of an AIDL-style service call: descriptor token plus code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceCallHeader {
    pub interface: String,
    pub strict_mode_policy: i32,
    /// Transaction code (out-of-band `transact()` argument on real Binder;
    /// encoded as the word right after the token in this self-contained form).
    pub code: u32,
}

/// Header emitted by `Parcel.writeParcelable`: class name plus flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParcelableHeader {
    pub class_name: String,
    pub flags: i32,
}

/// Growable little-endian Parcel writer. Every write keeps the buffer
/// 4-byte aligned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParcelWriter {
    buf: Vec<u8>,
}

impl ParcelWriter {
    pub fn new() -> Self {
        ParcelWriter { buf: Vec::new() }
    }

    pub fn with_capacity(capacity: usize) -> Self {
        ParcelWriter {
            buf: Vec::with_capacity(capacity),
        }
    }

    /// Bytes written so far (always a multiple of [`ALIGNMENT`]).
    pub fn position(&self) -> usize {
        self.buf.len()
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }

    fn pad_to_alignment(&mut self) {
        let rem = self.buf.len() % ALIGNMENT;
        if rem != 0 {
            self.buf.resize(self.buf.len() + (ALIGNMENT - rem), 0);
        }
    }

    pub fn write_int(&mut self, value: i32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_uint(&mut self, value: u32) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_long(&mut self, value: i64) {
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    /// Parcel booleans are one 32-bit word (`0` or `1`).
    pub fn write_bool(&mut self, value: bool) {
        self.write_int(i32::from(value));
    }

    /// Parcel bytes are written as a full 32-bit word (as in Android).
    pub fn write_byte(&mut self, value: i8) {
        self.write_int(i32::from(value));
    }

    pub fn write_float(&mut self, value: f32) {
        self.buf.extend_from_slice(&value.to_bits().to_le_bytes());
    }

    pub fn write_double(&mut self, value: f64) {
        self.buf.extend_from_slice(&value.to_bits().to_le_bytes());
    }

    /// Write a UTF-16 string: `i32` code-unit length, the code units, a NUL
    /// terminator, then padding to a 4-byte boundary.
    pub fn write_string16(&mut self, value: &str) {
        let units: Vec<u16> = value.encode_utf16().collect();
        self.write_int(units.len() as i32);
        for unit in units {
            self.buf.extend_from_slice(&unit.to_le_bytes());
        }
        self.buf.extend_from_slice(&[0, 0]);
        self.pad_to_alignment();
    }

    /// Write a nullable `String16` (`-1` length for `None`).
    pub fn write_opt_string16(&mut self, value: Option<&str>) {
        match value {
            Some(value) => self.write_string16(value),
            None => self.write_null_string16(),
        }
    }

    pub fn write_null_string16(&mut self) {
        self.write_int(NULL_LENGTH);
    }

    /// Write a UTF-8 string: `i32` byte length, the bytes, a NUL terminator,
    /// then padding to a 4-byte boundary.
    pub fn write_string8(&mut self, value: &str) {
        let bytes = value.as_bytes();
        self.write_int(bytes.len() as i32);
        self.buf.extend_from_slice(bytes);
        self.buf.push(0);
        self.pad_to_alignment();
    }

    /// Write a nullable `String8` (`-1` length for `None`).
    pub fn write_opt_string8(&mut self, value: Option<&str>) {
        match value {
            Some(value) => self.write_string8(value),
            None => self.write_null_string8(),
        }
    }

    pub fn write_null_string8(&mut self) {
        self.write_int(NULL_LENGTH);
    }

    /// Write a byte array: `i32` length, raw bytes, then padding.
    pub fn write_byte_array(&mut self, bytes: &[u8]) {
        self.write_int(bytes.len() as i32);
        self.buf.extend_from_slice(bytes);
        self.pad_to_alignment();
    }

    /// Write a nullable byte array (`-1` length for `None`).
    pub fn write_opt_byte_array(&mut self, bytes: Option<&[u8]>) {
        match bytes {
            Some(bytes) => self.write_byte_array(bytes),
            None => self.write_null_byte_array(),
        }
    }

    pub fn write_null_byte_array(&mut self) {
        self.write_int(NULL_LENGTH);
    }

    /// Write an int array: `i32` count followed by each little-endian `i32`.
    pub fn write_int_array(&mut self, values: &[i32]) {
        self.write_int(values.len() as i32);
        for value in values {
            self.write_int(*value);
        }
    }

    /// Write a nullable int array (`-1` length for `None`).
    pub fn write_opt_int_array(&mut self, values: Option<&[i32]>) {
        match values {
            Some(values) => self.write_int_array(values),
            None => self.write_null_int_array(),
        }
    }

    pub fn write_null_int_array(&mut self) {
        self.write_int(NULL_LENGTH);
    }

    /// Write the AIDL interface token with the default strict-mode policy.
    /// On the wire this is a strict-mode policy word followed by a `String16`
    /// descriptor, matching `Parcel.writeInterfaceToken`.
    pub fn write_interface_token(&mut self, descriptor: &str) {
        self.write_interface_token_with_policy(descriptor, DEFAULT_STRICT_MODE_POLICY);
    }

    /// Write the AIDL interface token with an explicit strict-mode policy.
    pub fn write_interface_token_with_policy(&mut self, descriptor: &str, strict_mode_policy: i32) {
        self.write_int(strict_mode_policy);
        self.write_string16(descriptor);
    }

    /// Write the standard AIDL call preamble: interface token followed by the
    /// transaction code word. Real Binder passes the code out-of-band to
    /// `transact()`; encoding it here makes a request self-contained so the
    /// full header can be round-tripped and checked.
    pub fn write_call_header(&mut self, interface: &str, code: u32) {
        self.write_interface_token(interface);
        self.write_uint(code);
    }

    /// Write an AIDL nullable-object marker (`1` = present, `0` = null).
    pub fn write_presence(&mut self, present: bool) {
        self.write_int(if present { 1 } else { 0 });
    }

    /// Write a null object marker (presence word `0`).
    pub fn write_null(&mut self) {
        self.write_presence(false);
    }

    /// Write a `Parcelable` header: class-name `String16` then flags.
    pub fn write_parcelable_header(&mut self, class_name: &str, flags: i32) {
        self.write_string16(class_name);
        self.write_int(flags);
    }

    /// Write a null `Parcelable` header (null class-name `String16`, no flags).
    pub fn write_null_parcelable_header(&mut self) {
        self.write_null_string16();
    }
}

/// Bounds-checked little-endian Parcel reader.
#[derive(Clone, Debug)]
pub struct ParcelReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ParcelReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        ParcelReader { buf, pos: 0 }
    }

    /// Alias for [`ParcelReader::new`].
    pub fn from_bytes(buf: &'a [u8]) -> Self {
        Self::new(buf)
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn data_size(&self) -> usize {
        self.buf.len()
    }

    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub fn as_bytes(&self) -> &'a [u8] {
        self.buf
    }

    fn take(&mut self, needed: usize) -> Result<&'a [u8], ParcelError> {
        let available = self.remaining();
        let end = match self.pos.checked_add(needed) {
            Some(end) if end <= self.buf.len() => end,
            _ => {
                return Err(ParcelError::UnexpectedEof {
                    offset: self.pos,
                    needed,
                    available,
                })
            }
        };
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_length(&mut self, kind: &'static str) -> Result<Option<usize>, ParcelError> {
        let length = self.read_int()?;
        if length == NULL_LENGTH {
            return Ok(None);
        }
        if length < 0 {
            return Err(ParcelError::InvalidLength { kind, length });
        }
        Ok(Some(length as usize))
    }

    pub fn read_int(&mut self) -> Result<i32, ParcelError> {
        let raw = self.take(4)?;
        Ok(i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    pub fn read_uint(&mut self) -> Result<u32, ParcelError> {
        let raw = self.take(4)?;
        Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    pub fn read_long(&mut self) -> Result<i64, ParcelError> {
        let raw = self.take(8)?;
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(raw);
        Ok(i64::from_le_bytes(bytes))
    }

    pub fn read_bool(&mut self) -> Result<bool, ParcelError> {
        match self.read_int()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(ParcelError::InvalidBoolean(other)),
        }
    }

    pub fn read_byte(&mut self) -> Result<i8, ParcelError> {
        Ok(self.read_int()? as i8)
    }

    pub fn read_float(&mut self) -> Result<f32, ParcelError> {
        Ok(f32::from_bits(self.read_uint()?))
    }

    pub fn read_double(&mut self) -> Result<f64, ParcelError> {
        let raw = self.take(8)?;
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(raw);
        Ok(f64::from_bits(u64::from_le_bytes(bytes)))
    }

    fn padded(length: usize, kind: &'static str) -> Result<usize, ParcelError> {
        length
            .checked_add(ALIGNMENT - 1)
            .map(|n| n & !(ALIGNMENT - 1))
            .ok_or(ParcelError::InvalidLength {
                kind,
                length: i32::MAX,
            })
    }

    /// Read a `String16`; returns `None` for a null string (`-1` length).
    pub fn read_string16(&mut self) -> Result<Option<String>, ParcelError> {
        let kinds = "string16";
        let len = match self.read_length(kinds)? {
            Some(len) => len,
            None => return Ok(None),
        };
        let byte_len = len
            .checked_add(1)
            .and_then(|units| units.checked_mul(2))
            .ok_or(ParcelError::InvalidLength {
                kind: kinds,
                length: len as i32,
            })?;
        let padded = Self::padded(byte_len, kinds)?;
        let data = self.take(padded)?;
        let mut units = Vec::with_capacity(len);
        for chunk in data[..len * 2].chunks_exact(2) {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        String::from_utf16(&units)
            .map(Some)
            .map_err(|_| ParcelError::InvalidString16)
    }

    /// Like [`ParcelReader::read_string16`] but rejects a null string.
    pub fn read_required_string16(&mut self) -> Result<String, ParcelError> {
        self.read_string16()?
            .ok_or(ParcelError::UnexpectedNull("string16"))
    }

    /// Read a `String8`; returns `None` for a null string (`-1` length).
    pub fn read_string8(&mut self) -> Result<Option<String>, ParcelError> {
        let kinds = "string8";
        let len = match self.read_length(kinds)? {
            Some(len) => len,
            None => return Ok(None),
        };
        let total = len.checked_add(1).ok_or(ParcelError::InvalidLength {
            kind: kinds,
            length: len as i32,
        })?;
        let padded = Self::padded(total, kinds)?;
        let data = self.take(padded)?;
        let text = std::str::from_utf8(&data[..len]).map_err(|_| ParcelError::InvalidString8)?;
        Ok(Some(text.to_string()))
    }

    /// Like [`ParcelReader::read_string8`] but rejects a null string.
    pub fn read_required_string8(&mut self) -> Result<String, ParcelError> {
        self.read_string8()?
            .ok_or(ParcelError::UnexpectedNull("string8"))
    }

    /// Read a byte array; returns `None` for a null array (`-1` length).
    pub fn read_byte_array(&mut self) -> Result<Option<Vec<u8>>, ParcelError> {
        let len = match self.read_length("byte array")? {
            Some(len) => len,
            None => return Ok(None),
        };
        let padded = Self::padded(len, "byte array")?;
        let data = self.take(padded)?;
        Ok(Some(data[..len].to_vec()))
    }

    /// Read an int array; returns `None` for a null array (`-1` length).
    pub fn read_int_array(&mut self) -> Result<Option<Vec<i32>>, ParcelError> {
        let len = match self.read_length("int array")? {
            Some(len) => len,
            None => return Ok(None),
        };
        let byte_len = len.checked_mul(4).ok_or(ParcelError::InvalidLength {
            kind: "int array",
            length: len as i32,
        })?;
        let data = self.take(byte_len)?;
        let mut values = Vec::with_capacity(len);
        for chunk in data.chunks_exact(4) {
            values.push(i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        Ok(Some(values))
    }

    /// Read the interface token (strict-mode policy word + `String16`).
    pub fn read_interface_token(&mut self) -> Result<InterfaceToken, ParcelError> {
        let strict_mode_policy = self.read_int()?;
        let descriptor = self
            .read_string16()?
            .ok_or(ParcelError::MissingInterfaceToken)?;
        Ok(InterfaceToken {
            descriptor,
            strict_mode_policy,
        })
    }

    /// Read the interface token and fail unless it matches `expected`.
    pub fn enforce_interface(&mut self, expected: &str) -> Result<InterfaceToken, ParcelError> {
        let strict_mode_policy = self.read_int()?;
        let descriptor = self.read_string16()?;
        match descriptor.as_deref() {
            Some(actual) if actual == expected => Ok(InterfaceToken {
                descriptor: expected.to_string(),
                strict_mode_policy,
            }),
            other => Err(ParcelError::InterfaceMismatch {
                expected: expected.to_string(),
                actual: other.map(str::to_string),
            }),
        }
    }

    /// Read an AIDL call preamble: interface token followed by the encoded
    /// transaction code.
    pub fn read_call_header(&mut self) -> Result<ServiceCallHeader, ParcelError> {
        let token = self.read_interface_token()?;
        let code = self.read_uint()?;
        Ok(ServiceCallHeader {
            interface: token.descriptor,
            strict_mode_policy: token.strict_mode_policy,
            code,
        })
    }

    /// Read the call preamble and fail unless descriptor and code match. The
    /// descriptor is checked before the transaction code is read, like an
    /// AIDL stub that calls `enforceInterface` first.
    pub fn enforce_call(
        &mut self,
        expected_interface: &str,
        expected_code: u32,
    ) -> Result<ServiceCallHeader, ParcelError> {
        let token = self.enforce_interface(expected_interface)?;
        let code = self.read_uint()?;
        if code != expected_code {
            return Err(ParcelError::CodeMismatch {
                expected: expected_code,
                actual: code,
            });
        }
        Ok(ServiceCallHeader {
            interface: token.descriptor,
            strict_mode_policy: token.strict_mode_policy,
            code,
        })
    }

    /// Read an AIDL nullable-object marker (`1` = present, `0` = null).
    pub fn read_presence(&mut self) -> Result<bool, ParcelError> {
        match self.read_int()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(ParcelError::InvalidPresence(other)),
        }
    }

    /// Read a null marker (`0`), failing on any other word.
    pub fn read_null(&mut self) -> Result<(), ParcelError> {
        match self.read_int()? {
            0 => Ok(()),
            other => Err(ParcelError::ExpectedNull(other)),
        }
    }

    /// Read a `Parcelable` header; returns `None` for a null class name.
    pub fn read_parcelable_header(&mut self) -> Result<Option<ParcelableHeader>, ParcelError> {
        let class_name = match self.read_string16()? {
            Some(class_name) => class_name,
            None => return Ok(None),
        };
        let flags = self.read_int()?;
        Ok(Some(ParcelableHeader { class_name, flags }))
    }
}

/// Start a self-contained service-call parcel: interface token plus code.
pub fn begin_service_call(interface: &str, code: u32) -> ParcelWriter {
    let mut writer = ParcelWriter::new();
    writer.write_call_header(interface, code);
    writer
}

/// Parse a self-contained service-call buffer into its header and a reader
/// positioned at the first argument.
pub fn parse_service_call(bytes: &[u8]) -> Result<(ServiceCallHeader, ParcelReader<'_>), ParcelError> {
    let mut reader = ParcelReader::new(bytes);
    let header = reader.read_call_header()?;
    Ok((header, reader))
}
