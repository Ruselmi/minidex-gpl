// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room Binder / AIDL client layer for **real** Android system services.
//!
//! This module builds on [`crate::binder_client`] (which invokes the platform
//! `service` / `cmd` / `am` binaries) and [`crate::binder_parcel`] (the Parcel
//! codec) to expose the pieces an AIDL client needs:
//!
//! * [`ServiceManager`] — `getService`, `checkService`, `listServices` and
//!   `addService`, backed by `/system/bin/service list|check|call`.
//! * [`BinderProxy`] — an `IBinder` proxy carrying the service name, the AIDL
//!   interface descriptor and the ServiceManager handle, with
//!   `transact(code, request) -> ParcelReply`.
//! * [`RequestParcel`] / [`ParcelReply`] / [`ReplyReader`] — request builders
//!   and typed reply decoding (int, long, bool, float, double, strings,
//!   arrays, nullable Parcelables).
//! * [`PackageManager`], [`ActivityManager`], [`WindowManager`] — AIDL helpers
//!   for the common operations (ping, package path, start activity, display
//!   size/density).
//! * [`BinderError`] / [`AidlException`] — remote exception, dead-object and
//!   "platform unavailable" mapping, plus [`fallback_if_unavailable`] for
//!   hosts without a device/emulator.
//!
//! The platform `service` tool writes the interface token itself before the
//! typed arguments (`i32`, `i64`, `f`, `d`, `s16`, `null`), so [`RequestParcel`]
//! keeps both the self-contained AIDL bytes (token + arguments) and the typed
//! argument list used by the platform transport. On a non-Android host with
//! no `MINIDEX_PLATFORM_BIN` mock directory every call fails with
//! [`BinderError::Unavailable`], which callers can turn into manifest-backed
//! fallbacks.

use std::fmt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::binder_client::{self, ServiceEntry};
use crate::binder_parcel::{
    ParcelError, ParcelReader, ParcelWriter, ParcelableHeader, NULL_LENGTH,
};

/// Special transaction code that every `BBinder` answers with a liveness reply.
pub const PING_TRANSACTION: u32 = 0x5f4e_5446; // "_NTE"
/// Special transaction code that returns the remote interface descriptor.
pub const INTERFACE_TRANSACTION: u32 = 0x5f49_4e54; // "_INT"

/// ServiceManager name of the package manager.
pub const PACKAGE_SERVICE: &str = "package";
/// AIDL descriptor of the package manager.
pub const PACKAGE_DESCRIPTOR: &str = "android.content.pm.IPackageManager";
/// ServiceManager name of the activity manager.
pub const ACTIVITY_SERVICE: &str = "activity";
/// AIDL descriptor of the activity manager.
pub const ACTIVITY_DESCRIPTOR: &str = "android.app.IActivityManager";
/// ServiceManager name of the window manager.
pub const WINDOW_SERVICE: &str = "window";
/// AIDL descriptor of the window manager.
pub const WINDOW_DESCRIPTOR: &str = "android.view.IWindowManager";

/// Parcel exception status codes written by `Parcel.writeException` and read
/// by `Parcel.readException`.
pub const EX_NONE: i32 = 0;
pub const EX_SECURITY: i32 = -1;
pub const EX_BAD_PARCELABLE: i32 = -2;
pub const EX_ILLEGAL_ARGUMENT: i32 = -3;
pub const EX_NULL_POINTER: i32 = -4;
pub const EX_ILLEGAL_STATE: i32 = -5;
pub const EX_NETWORK_MAIN_THREAD: i32 = -6;
pub const EX_UNSUPPORTED_OPERATION: i32 = -7;
pub const EX_SERVICE_SPECIFIC: i32 = -8;
pub const EX_PARCELABLE: i32 = -9;
/// `DEAD_OBJECT` (`-EPIPE`) status used when the remote binder has died.
pub const EX_DEAD_OBJECT: i32 = -32;
/// `EX_TRANSACTION_FAILED` status used when a transaction could not be sent.
pub const EX_TRANSACTION_FAILED: i32 = -129;

/// Transaction codes used by the AIDL helpers below.
///
/// AIDL assigns codes in declaration order starting at 1
/// (`IBinder.FIRST_CALL_TRANSACTION`). The `IWINDOW_*` codes are part of the
/// upstream ABI (the first three are documented as fixed by AOSP); the
/// `IPACKAGE_*` and `IACTIVITY_*` codes follow the AOSP main (Android 17)
/// method order and are **version sensitive** — callers can pass an explicit
/// code to the `*_with_code` helpers when talking to another release.
pub mod codes {
    pub const PACKAGE_CHECK_PACKAGE_STARTABLE: u32 = 1;
    pub const PACKAGE_IS_PACKAGE_AVAILABLE: u32 = 2;
    pub const PACKAGE_GET_PACKAGE_INFO: u32 = 3;

    pub const ACTIVITY_START_ACTIVITY: u32 = 14;

    pub const WINDOW_START_VIEW_SERVER: u32 = 1;
    pub const WINDOW_STOP_VIEW_SERVER: u32 = 2;
    pub const WINDOW_IS_VIEW_SERVER_RUNNING: u32 = 3;
    pub const WINDOW_OPEN_SESSION: u32 = 4;
    pub const WINDOW_GET_INITIAL_DISPLAY_SIZE: u32 = 5;
    pub const WINDOW_GET_BASE_DISPLAY_SIZE: u32 = 6;
    pub const WINDOW_GET_INITIAL_DISPLAY_DENSITY: u32 = 9;
    pub const WINDOW_GET_BASE_DISPLAY_DENSITY: u32 = 10;
}

/// A remote AIDL exception mapped from a Parcel exception status code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AidlException {
    Security,
    BadParcelable,
    IllegalArgument,
    NullPointer,
    IllegalState,
    NetworkMainThread,
    UnsupportedOperation,
    ServiceSpecific,
    Parcelable,
    DeadObject,
    TransactionFailed,
    Unknown(i32),
}

impl AidlException {
    /// Map a non-zero Parcel exception status word to an exception.
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => None,
            EX_SECURITY => Some(AidlException::Security),
            EX_BAD_PARCELABLE => Some(AidlException::BadParcelable),
            EX_ILLEGAL_ARGUMENT => Some(AidlException::IllegalArgument),
            EX_NULL_POINTER => Some(AidlException::NullPointer),
            EX_ILLEGAL_STATE => Some(AidlException::IllegalState),
            EX_NETWORK_MAIN_THREAD => Some(AidlException::NetworkMainThread),
            EX_UNSUPPORTED_OPERATION => Some(AidlException::UnsupportedOperation),
            EX_SERVICE_SPECIFIC => Some(AidlException::ServiceSpecific),
            EX_PARCELABLE => Some(AidlException::Parcelable),
            EX_DEAD_OBJECT => Some(AidlException::DeadObject),
            EX_TRANSACTION_FAILED => Some(AidlException::TransactionFailed),
            other => Some(AidlException::Unknown(other)),
        }
    }

    /// The Parcel exception status word for this exception.
    pub fn code(self) -> i32 {
        match self {
            AidlException::Security => EX_SECURITY,
            AidlException::BadParcelable => EX_BAD_PARCELABLE,
            AidlException::IllegalArgument => EX_ILLEGAL_ARGUMENT,
            AidlException::NullPointer => EX_NULL_POINTER,
            AidlException::IllegalState => EX_ILLEGAL_STATE,
            AidlException::NetworkMainThread => EX_NETWORK_MAIN_THREAD,
            AidlException::UnsupportedOperation => EX_UNSUPPORTED_OPERATION,
            AidlException::ServiceSpecific => EX_SERVICE_SPECIFIC,
            AidlException::Parcelable => EX_PARCELABLE,
            AidlException::DeadObject => EX_DEAD_OBJECT,
            AidlException::TransactionFailed => EX_TRANSACTION_FAILED,
            AidlException::Unknown(code) => code,
        }
    }

    /// The Java exception class name used by Android for this status.
    pub fn java_name(self) -> &'static str {
        match self {
            AidlException::Security => "SecurityException",
            AidlException::BadParcelable => "BadParcelableException",
            AidlException::IllegalArgument => "IllegalArgumentException",
            AidlException::NullPointer => "NullPointerException",
            AidlException::IllegalState => "IllegalStateException",
            AidlException::NetworkMainThread => "NetworkOnMainThreadException",
            AidlException::UnsupportedOperation => "UnsupportedOperationException",
            AidlException::ServiceSpecific => "ServiceSpecificException",
            AidlException::Parcelable => "ParcelableException",
            AidlException::DeadObject => "DeadObjectException",
            AidlException::TransactionFailed => "TransactionTooLargeException",
            AidlException::Unknown(_) => "RemoteException",
        }
    }
}

/// Errors surfaced by the Binder/AIDL client layer.
#[derive(Clone, Debug, PartialEq)]
pub enum BinderError {
    /// The platform binary cannot be executed (non-Android host, no mock
    /// directory, or a missing device/emulator).
    Unavailable { program: String, detail: String },
    /// ServiceManager does not know a service by that name.
    ServiceNotFound(String),
    /// A lookup (e.g. package path) found nothing.
    NotFound(String),
    /// The remote binder is dead (`DeadObjectException`).
    DeadObject { service: String },
    /// A remote AIDL exception read from the reply Parcel.
    Remote { exception: AidlException, message: String },
    /// The platform command failed without a more specific mapping.
    Platform { service: String, message: String },
    /// The request or reply Parcel was malformed.
    Parcel(ParcelError),
    /// The reply had an unexpected shape.
    Protocol(String),
    /// The operation cannot be expressed through the platform bridge.
    Unsupported(String),
}

impl BinderError {
    /// True for "service died / handle is dead" errors.
    pub fn is_dead_object(&self) -> bool {
        match self {
            BinderError::DeadObject { .. } => true,
            BinderError::Remote { exception, .. } => *exception == AidlException::DeadObject,
            _ => false,
        }
    }

    /// True when the platform bridge itself is unavailable (host without
    /// Android and without a mock `MINIDEX_PLATFORM_BIN` directory).
    pub fn is_unavailable(&self) -> bool {
        matches!(self, BinderError::Unavailable { .. })
    }

    /// The remote exception carried by this error, if any.
    pub fn exception(&self) -> Option<AidlException> {
        match self {
            BinderError::Remote { exception, .. } => Some(*exception),
            BinderError::DeadObject { .. } => Some(AidlException::DeadObject),
            _ => None,
        }
    }

    /// The Java exception class name, if this error maps to one.
    pub fn exception_name(&self) -> Option<&'static str> {
        self.exception().map(AidlException::java_name)
    }

    /// Build a [`BinderError::Remote`] from a non-zero Parcel status word.
    pub fn remote_from_status(status: i32, message: String) -> Self {
        let exception = AidlException::from_code(status).unwrap_or(AidlException::Unknown(status));
        BinderError::Remote { exception, message }
    }
}

impl fmt::Display for BinderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BinderError::Unavailable { program, detail } => {
                write!(f, "platform bridge unavailable for `{program}`: {detail}")
            }
            BinderError::ServiceNotFound(name) => write!(f, "service `{name}` not found"),
            BinderError::NotFound(what) => write!(f, "not found: {what}"),
            BinderError::DeadObject { service } => {
                if service.is_empty() {
                    write!(f, "binder is dead (DeadObjectException)")
                } else {
                    write!(f, "service `{service}` is dead (DeadObjectException)")
                }
            }
            BinderError::Remote { exception, message } => {
                if message.is_empty() {
                    write!(f, "remote {}", exception.java_name())
                } else {
                    write!(f, "remote {}: {message}", exception.java_name())
                }
            }
            BinderError::Platform { service, message } => {
                if service.is_empty() {
                    write!(f, "platform failure: {message}")
                } else {
                    write!(f, "platform failure for `{service}`: {message}")
                }
            }
            BinderError::Parcel(err) => write!(f, "parcel error: {err}"),
            BinderError::Protocol(message) => write!(f, "protocol error: {message}"),
            BinderError::Unsupported(message) => write!(f, "unsupported: {message}"),
        }
    }
}

impl std::error::Error for BinderError {}

impl From<ParcelError> for BinderError {
    fn from(err: ParcelError) -> Self {
        BinderError::Parcel(err)
    }
}

/// One typed argument for `service call`.
#[derive(Clone, Debug, PartialEq)]
pub enum CallArgument {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    Null,
    /// A value the platform `service call` tool cannot write directly (byte
    /// arrays, Parcelables, null strings, ...); the encoded bytes are still
    /// available through [`RequestParcel::bytes`].
    Opaque(&'static str),
}

/// An AIDL request Parcel: the interface token plus typed arguments.
///
/// The encoded bytes are a self-contained AIDL buffer (strict-mode word,
/// descriptor `String16`, then the arguments) as produced by
/// [`ParcelWriter`]; the typed argument list mirrors it for transports that
/// marshal arguments themselves (the platform `service` binary).
#[derive(Clone, Debug, PartialEq)]
pub struct RequestParcel {
    descriptor: String,
    writer: ParcelWriter,
    args: Vec<CallArgument>,
}

impl RequestParcel {
    /// Start a request for `descriptor` (writes the interface token).
    pub fn new(descriptor: &str) -> Self {
        let mut writer = ParcelWriter::new();
        writer.write_interface_token(descriptor);
        RequestParcel {
            descriptor: descriptor.to_string(),
            writer,
            args: Vec::new(),
        }
    }

    pub fn descriptor(&self) -> &str {
        &self.descriptor
    }

    /// Encoded AIDL bytes (interface token followed by the arguments).
    pub fn bytes(&self) -> &[u8] {
        self.writer.as_bytes()
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.writer.into_bytes()
    }

    /// Typed arguments for the platform `service call` bridge.
    pub fn args(&self) -> &[CallArgument] {
        &self.args
    }

    pub fn write_int(mut self, value: i32) -> Self {
        self.writer.write_int(value);
        self.args.push(CallArgument::Int(value));
        self
    }

    pub fn write_long(mut self, value: i64) -> Self {
        self.writer.write_long(value);
        self.args.push(CallArgument::Long(value));
        self
    }

    pub fn write_bool(mut self, value: bool) -> Self {
        self.writer.write_bool(value);
        self.args.push(CallArgument::Int(i32::from(value)));
        self
    }

    pub fn write_float(mut self, value: f32) -> Self {
        self.writer.write_float(value);
        self.args.push(CallArgument::Float(value));
        self
    }

    pub fn write_double(mut self, value: f64) -> Self {
        self.writer.write_double(value);
        self.args.push(CallArgument::Double(value));
        self
    }

    pub fn write_string(mut self, value: &str) -> Self {
        self.writer.write_string16(value);
        self.args.push(CallArgument::String(value.to_string()));
        self
    }

    pub fn write_opt_string(mut self, value: Option<&str>) -> Self {
        match value {
            Some(value) => self.write_string(value),
            None => {
                self.writer.write_null_string16();
                self.args.push(CallArgument::Opaque("null string16"));
                self
            }
        }
    }

    /// A null binder/interface argument (`service call ... null`).
    pub fn write_null_binder(mut self) -> Self {
        self.writer.write_null();
        self.args.push(CallArgument::Null);
        self
    }

    pub fn write_int_array(mut self, values: &[i32]) -> Self {
        self.writer.write_int_array(values);
        self.args.push(CallArgument::Opaque("int array"));
        self
    }

    pub fn write_byte_array(mut self, values: &[u8]) -> Self {
        self.writer.write_byte_array(values);
        self.args.push(CallArgument::Opaque("byte array"));
        self
    }

    pub fn write_string_array(mut self, values: &[&str]) -> Self {
        self.writer.write_int(values.len() as i32);
        for value in values {
            self.writer.write_string16(value);
        }
        self.args.push(CallArgument::Opaque("string array"));
        self
    }

    /// Write a nullable Parcelable: presence word `1` followed by the body.
    pub fn write_parcelable<T: Parcelable>(mut self, value: &T) -> Self {
        self.writer.write_presence(true);
        value.write_to(&mut self.writer);
        self.args.push(CallArgument::Opaque("parcelable"));
        self
    }

    pub fn write_null_parcelable(mut self) -> Self {
        self.writer.write_presence(false);
        self.args.push(CallArgument::Opaque("null parcelable"));
        self
    }
}

/// A Parcelable whose body can be encoded into / decoded from a Parcel.
pub trait Parcelable: Sized {
    fn read_from(reader: &mut ParcelReader<'_>) -> Result<Self, ParcelError>;
    fn write_to(&self, writer: &mut ParcelWriter);
}

/// The reply Parcel of an `IBinder.transact` call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParcelReply {
    bytes: Vec<u8>,
}

impl ParcelReply {
    /// Build a reply from the 32-bit words printed by `service call`.
    pub fn from_words(words: &[u32]) -> Self {
        let mut bytes = Vec::with_capacity(words.len() * 4);
        for word in words {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        ParcelReply { bytes }
    }

    /// Build a reply from raw little-endian bytes (rounded down to 4 bytes).
    pub fn from_bytes(mut bytes: Vec<u8>) -> Self {
        bytes.truncate(bytes.len() - bytes.len() % 4);
        ParcelReply { bytes }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The reply as 32-bit little-endian words (`service call` view).
    pub fn words(&self) -> Vec<u32> {
        self.bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect()
    }

    /// A typed reader positioned at the first reply word.
    pub fn reader(&self) -> ReplyReader<'_> {
        ReplyReader::new(&self.bytes)
    }

    /// Read and validate the leading AIDL exception status word.
    pub fn read_exception(&self) -> Result<(), BinderError> {
        self.reader().read_exception()
    }
}

/// Typed, bounds-checked decoder for a [`ParcelReply`].
///
/// Every method returns [`BinderError`] so Parcel underflow and remote
/// exceptions surface through the same type.
pub struct ReplyReader<'a> {
    inner: ParcelReader<'a>,
}

impl<'a> ReplyReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        ReplyReader {
            inner: ParcelReader::new(bytes),
        }
    }

    pub fn position(&self) -> usize {
        self.inner.position()
    }

    pub fn remaining(&self) -> usize {
        self.inner.remaining()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.remaining() == 0
    }

    /// Read the AIDL exception status word. `0` means no exception; anything
    /// else is mapped to [`BinderError::Remote`] (or [`AidlException::DeadObject`]
    /// for `DEAD_OBJECT`) after reading the exception message.
    pub fn read_exception(&mut self) -> Result<(), BinderError> {
        let status = self.inner.read_int()?;
        if status == EX_NONE {
            return Ok(());
        }
        let message = self
            .inner
            .read_string16()
            .ok()
            .flatten()
            .unwrap_or_default();
        Err(BinderError::remote_from_status(status, message))
    }

    pub fn read_int(&mut self) -> Result<i32, BinderError> {
        Ok(self.inner.read_int()?)
    }

    pub fn read_uint(&mut self) -> Result<u32, BinderError> {
        Ok(self.inner.read_uint()?)
    }

    pub fn read_long(&mut self) -> Result<i64, BinderError> {
        Ok(self.inner.read_long()?)
    }

    pub fn read_bool(&mut self) -> Result<bool, BinderError> {
        Ok(self.inner.read_bool()?)
    }

    pub fn read_byte(&mut self) -> Result<i8, BinderError> {
        Ok(self.inner.read_byte()?)
    }

    pub fn read_float(&mut self) -> Result<f32, BinderError> {
        Ok(self.inner.read_float()?)
    }

    pub fn read_double(&mut self) -> Result<f64, BinderError> {
        Ok(self.inner.read_double()?)
    }

    pub fn read_string(&mut self) -> Result<Option<String>, BinderError> {
        Ok(self.inner.read_string16()?)
    }

    pub fn read_required_string(&mut self) -> Result<String, BinderError> {
        Ok(self.inner.read_required_string16()?)
    }

    pub fn read_int_array(&mut self) -> Result<Option<Vec<i32>>, BinderError> {
        Ok(self.inner.read_int_array()?)
    }

    pub fn read_byte_array(&mut self) -> Result<Option<Vec<u8>>, BinderError> {
        Ok(self.inner.read_byte_array()?)
    }

    pub fn read_string_array(&mut self) -> Result<Option<Vec<String>>, BinderError> {
        let count = self.inner.read_int()?;
        if count == NULL_LENGTH {
            return Ok(None);
        }
        if count < 0 {
            return Err(BinderError::Parcel(ParcelError::InvalidLength {
                kind: "string array",
                length: count,
            }));
        }
        let mut items = Vec::with_capacity(count as usize);
        for _ in 0..count {
            items.push(self.inner.read_required_string16()?);
        }
        Ok(Some(items))
    }

    pub fn read_presence(&mut self) -> Result<bool, BinderError> {
        Ok(self.inner.read_presence()?)
    }

    pub fn read_null(&mut self) -> Result<(), BinderError> {
        Ok(self.inner.read_null()?)
    }

    pub fn read_parcelable_header(&mut self) -> Result<Option<ParcelableHeader>, BinderError> {
        Ok(self.inner.read_parcelable_header()?)
    }

    /// Read a nullable Parcelable (presence word then body).
    pub fn read_nullable<T: Parcelable>(&mut self) -> Result<Option<T>, BinderError> {
        if self.inner.read_presence()? {
            Ok(Some(T::read_from(&mut self.inner)?))
        } else {
            Ok(None)
        }
    }

    /// Read a Parcelable that must be present.
    pub fn read_required<T: Parcelable>(&mut self) -> Result<T, BinderError> {
        self.read_nullable()?
            .ok_or(BinderError::Parcel(ParcelError::UnexpectedNull("parcelable")))
    }
}

/// Transport used by [`ServiceManager`] and [`BinderProxy`].
///
/// [`PlatformTransport`] shells out to the Android platform binaries; tests
/// (and alternative transports) can implement this trait in-process.
pub trait PlatformBridge {
    /// `service list` entries (handle, name, interface descriptor).
    fn list_services(&self) -> Result<Vec<ServiceEntry>, BinderError>;
    /// One `service call <service> <code> [args...]` transaction; returns the
    /// reply Parcel words.
    fn transact(
        &self,
        service: &str,
        code: u32,
        args: &[CallArgument],
    ) -> Result<Vec<u32>, BinderError>;
    /// Resolve APK paths for a package (`cmd package path`).
    fn package_paths(&self, package: &str) -> Result<Vec<String>, BinderError>;
    /// Start an activity component (`am start -n`).
    fn start_activity(&self, component: &str) -> Result<String, BinderError>;

    /// `ServiceManager.checkService`; defaults to a `listServices` lookup.
    fn check_service(&self, name: &str) -> Result<bool, BinderError> {
        Ok(self
            .list_services()?
            .iter()
            .any(|entry| entry.name == name))
    }

    /// `ServiceManager.addService`; the platform `service` binary has no such
    /// command, so the default implementation reports it as unsupported.
    fn add_service(&self, _name: &str, _descriptor: &str) -> Result<(), BinderError> {
        Err(BinderError::Unsupported(
            "ServiceManager.addService is not exposed by the platform `service` binary; \
             a Binder server has to register itself with servicemanager"
                .to_string(),
        ))
    }

    /// Whether the bridge can possibly work on this host.
    fn is_available(&self) -> bool {
        true
    }
}

/// Default transport: the Android platform binaries selected by
/// [`binder_client::platform_bin_dir`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlatformTransport;

impl PlatformTransport {
    pub fn new() -> Self {
        PlatformTransport
    }

    pub fn is_available(&self) -> bool {
        cfg!(target_os = "android") || binder_client::platform_bin_dir().join("service").exists()
    }

    fn run(&self, program: &str, args: &[String]) -> Result<String, BinderError> {
        let path = binder_client::platform_bin_dir().join(program);
        let output = Command::new(&path).args(args).output().map_err(|e| {
            BinderError::Unavailable {
                program: program.to_string(),
                detail: format!(
                    "cannot run {}: {e} (minidex binder_full talks to Android system services; \
                     run on a device or emulator, or set {})",
                    path.display(),
                    binder_client::PLATFORM_BIN_ENV
                ),
            }
        })?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        if !output.status.success() {
            let detail = if !stderr.trim().is_empty() {
                stderr.trim().to_string()
            } else if !stdout.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                format!("{} exited with {}", path.display(), output.status)
            };
            let service = service_hint(program, args);
            return Err(classify_platform_error(service, &detail));
        }
        Ok(stdout)
    }
}

impl PlatformBridge for PlatformTransport {
    fn list_services(&self) -> Result<Vec<ServiceEntry>, BinderError> {
        let out = self.run("service", &["list".to_string()])?;
        if let Some(line) = binder_client::error_line(&out) {
            return Err(classify_platform_error("", &line));
        }
        Ok(binder_client::parse_service_list(&out))
    }

    fn transact(
        &self,
        service: &str,
        code: u32,
        args: &[CallArgument],
    ) -> Result<Vec<u32>, BinderError> {
        let service = service.trim();
        if service.is_empty() {
            return Err(BinderError::Protocol("service name is empty".to_string()));
        }
        let mut argv = vec![
            "call".to_string(),
            service.to_string(),
            code.to_string(),
        ];
        for arg in args {
            match arg {
                CallArgument::Int(value) => {
                    argv.push("i32".to_string());
                    argv.push(value.to_string());
                }
                CallArgument::Long(value) => {
                    argv.push("i64".to_string());
                    argv.push(value.to_string());
                }
                CallArgument::Float(value) => {
                    argv.push("f".to_string());
                    argv.push(value.to_string());
                }
                CallArgument::Double(value) => {
                    argv.push("d".to_string());
                    argv.push(value.to_string());
                }
                CallArgument::String(value) => {
                    argv.push("s16".to_string());
                    argv.push(value.clone());
                }
                CallArgument::Null => argv.push("null".to_string()),
                CallArgument::Opaque(kind) => {
                    return Err(BinderError::Unsupported(format!(
                        "`{kind}` arguments cannot be passed through the platform `service call` binary"
                    )))
                }
            }
        }
        let out = self.run("service", &argv)?;
        if let Some(line) = binder_client::error_line(&out) {
            return Err(classify_platform_error(service, &line));
        }
        let words = binder_client::parse_call_words(&out);
        if words.is_empty() {
            if out.to_ascii_lowercase().contains("dead") {
                return Err(BinderError::DeadObject {
                    service: service.to_string(),
                });
            }
            return Err(BinderError::Protocol(format!(
                "service call {service} {code} returned no parcel words: {}",
                out.trim()
            )));
        }
        Ok(words)
    }

    fn package_paths(&self, package: &str) -> Result<Vec<String>, BinderError> {
        let package = package.trim();
        if package.is_empty() {
            return Err(BinderError::Protocol("package name is empty".to_string()));
        }
        let out = self.run(
            "cmd",
            &[
                "package".to_string(),
                "path".to_string(),
                package.to_string(),
            ],
        )?;
        if let Some(line) = binder_client::error_line(&out) {
            return Err(classify_platform_error(package, &line));
        }
        let paths = binder_client::parse_package_paths(&out);
        if paths.is_empty() {
            return Err(BinderError::NotFound(format!(
                "no APK path found for package {package}"
            )));
        }
        Ok(paths)
    }

    fn start_activity(&self, component: &str) -> Result<String, BinderError> {
        let component = component.trim();
        if component.is_empty() {
            return Err(BinderError::Protocol(
                "activity component is empty".to_string(),
            ));
        }
        let out = self.run(
            "am",
            &[
                "start".to_string(),
                "-n".to_string(),
                component.to_string(),
            ],
        )?;
        if let Some(line) = binder_client::error_line(&out) {
            return Err(classify_platform_error(component, &line));
        }
        let trimmed = out.trim();
        if trimmed.is_empty() {
            return Err(BinderError::Protocol(format!(
                "am start {component} produced no output"
            )));
        }
        Ok(trimmed.to_string())
    }

    fn check_service(&self, name: &str) -> Result<bool, BinderError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(BinderError::Protocol("service name is empty".to_string()));
        }
        let args = vec!["check".to_string(), name.to_string()];
        match self.run("service", &args) {
            Ok(out) => {
                if let Some(line) = binder_client::error_line(&out) {
                    return Err(classify_platform_error(name, &line));
                }
                match parse_check_output(&out) {
                    Some(found) => Ok(found),
                    None => Ok(self
                        .list_services()?
                        .iter()
                        .any(|entry| entry.name == name)),
                }
            }
            Err(err) if err.is_unavailable() => Err(err),
            Err(_) => Ok(self
                .list_services()?
                .iter()
                .any(|entry| entry.name == name)),
        }
    }

    fn is_available(&self) -> bool {
        PlatformTransport::is_available(self)
    }
}

fn service_hint<'a>(program: &'a str, args: &'a [String]) -> &'a str {
    if program == "service" {
        match args.first().map(String::as_str) {
            Some("call") | Some("check") => args.get(1).map(String::as_str).unwrap_or(""),
            _ => "",
        }
    } else {
        program
    }
}

/// Parse `service check <name>` output: `Service <name>: found` or `: not found`.
pub fn parse_check_output(output: &str) -> Option<bool> {
    for line in output.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Service ") {
            if let Some((_, verdict)) = rest.rsplit_once(':') {
                match verdict.trim() {
                    "found" => return Some(true),
                    "not found" => return Some(false),
                    _ => {}
                }
            }
        }
    }
    None
}

/// Map a platform failure message (spawn error, stderr, `Error:` line) onto a
/// typed [`BinderError`].
pub fn classify_platform_error(service: &str, message: &str) -> BinderError {
    let lower = message.to_ascii_lowercase();
    if message.starts_with("cannot run") || lower.contains("no such file") {
        return BinderError::Unavailable {
            program: service.to_string(),
            detail: message.to_string(),
        };
    }
    if lower.contains("deadobject")
        || lower.contains("dead object")
        || lower.contains("dead_object")
        || lower.contains("deadobjectexception")
    {
        return BinderError::DeadObject {
            service: service.to_string(),
        };
    }
    if lower.contains("does not exist") && lower.contains("service") {
        return BinderError::ServiceNotFound(service.to_string());
    }
    if lower.contains("namenotfoundexception") {
        return BinderError::NotFound(message.to_string());
    }
    if lower.contains("securityexception")
        || lower.contains("permission denial")
        || lower.contains("permission denied")
    {
        return BinderError::Remote {
            exception: AidlException::Security,
            message: message.to_string(),
        };
    }
    if lower.contains("illegalargumentexception") {
        return BinderError::Remote {
            exception: AidlException::IllegalArgument,
            message: message.to_string(),
        };
    }
    if lower.contains("illegalstateexception") {
        return BinderError::Remote {
            exception: AidlException::IllegalState,
            message: message.to_string(),
        };
    }
    if lower.contains("unsupportedoperationexception") {
        return BinderError::Remote {
            exception: AidlException::UnsupportedOperation,
            message: message.to_string(),
        };
    }
    if lower.contains("not found") && (lower.contains("package") || lower.contains("activity")) {
        return BinderError::NotFound(message.to_string());
    }
    BinderError::Platform {
        service: service.to_string(),
        message: message.to_string(),
    }
}

/// An `IBinder` proxy: service name, AIDL interface descriptor, ServiceManager
/// handle and a local dead flag.
///
/// `transact` sends the request through the bridge and wraps the reply words
/// in a [`ParcelReply`]. A dead-object reply marks the proxy dead so later
/// transactions fail fast with [`BinderError::DeadObject`].
#[derive(Clone, Debug)]
pub struct BinderProxy<T: PlatformBridge = PlatformTransport> {
    service: String,
    descriptor: String,
    handle: i32,
    dead: Arc<AtomicBool>,
    transport: T,
}

impl<T: PlatformBridge + Clone> BinderProxy<T> {
    pub fn new(service: &str, descriptor: &str, handle: i32, transport: T) -> Self {
        BinderProxy {
            service: service.to_string(),
            descriptor: descriptor.to_string(),
            handle,
            dead: Arc::new(AtomicBool::new(false)),
            transport,
        }
    }

    pub fn service_name(&self) -> &str {
        &self.service
    }

    /// Cached AIDL interface descriptor (from `service list`).
    pub fn descriptor(&self) -> &str {
        &self.descriptor
    }

    /// Alias for [`BinderProxy::descriptor`].
    pub fn interface_descriptor(&self) -> &str {
        &self.descriptor
    }

    /// ServiceManager handle index reported by `service list` (or -1).
    pub fn handle(&self) -> i32 {
        self.handle
    }

    pub fn is_alive(&self) -> bool {
        !self.dead.load(Ordering::SeqCst)
    }

    /// Mark the proxy dead (as a death recipient would).
    pub fn kill(&self) {
        self.dead.store(true, Ordering::SeqCst);
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Issue `IBinder.transact(code, request, reply, 0)` through the bridge.
    pub fn transact(&self, code: u32, request: &RequestParcel) -> Result<ParcelReply, BinderError> {
        if !self.is_alive() {
            return Err(BinderError::DeadObject {
                service: self.service.clone(),
            });
        }
        if request.descriptor() != self.descriptor {
            return Err(BinderError::Parcel(ParcelError::InterfaceMismatch {
                expected: self.descriptor.clone(),
                actual: Some(request.descriptor().to_string()),
            }));
        }
        match self.transport.transact(&self.service, code, request.args()) {
            Ok(words) => Ok(ParcelReply::from_words(&words)),
            Err(err) => {
                if err.is_dead_object() {
                    self.kill();
                }
                Err(err)
            }
        }
    }

    /// `IBinder.pingBinder()`: `Ok(true)` when the remote answers, `Ok(false)`
    /// when the service is dead or missing, `Err` for transport failures.
    pub fn ping(&self) -> Result<bool, BinderError> {
        if !self.is_alive() {
            return Ok(false);
        }
        let request = RequestParcel::new(&self.descriptor);
        match self.transact(PING_TRANSACTION, &request) {
            Ok(_) => Ok(true),
            Err(err) if err.is_dead_object() => Ok(false),
            Err(BinderError::ServiceNotFound(_)) => Ok(false),
            Err(err) => Err(err),
        }
    }

    /// `IBinder.getInterfaceDescriptor()` as reported by the remote itself
    /// (`INTERFACE_TRANSACTION`). `BBinder` answers this transaction with a
    /// single `String16` and no exception header.
    pub fn query_descriptor(&self) -> Result<String, BinderError> {
        let request = RequestParcel::new(&self.descriptor);
        let reply = self.transact(INTERFACE_TRANSACTION, &request)?;
        reply.reader().read_required_string()
    }
}

/// ServiceManager client (`getService`, `checkService`, `listServices`,
/// `addService`) backed by a [`PlatformBridge`].
#[derive(Clone, Debug)]
pub struct ServiceManager<T: PlatformBridge = PlatformTransport> {
    transport: T,
}

impl ServiceManager<PlatformTransport> {
    pub fn new() -> Self {
        ServiceManager {
            transport: PlatformTransport,
        }
    }
}

impl Default for ServiceManager<PlatformTransport> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: PlatformBridge + Clone> ServiceManager<T> {
    pub fn with_transport(transport: T) -> Self {
        ServiceManager { transport }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn is_available(&self) -> bool {
        self.transport.is_available()
    }

    /// `IServiceManager.listServices()` via `service list`.
    pub fn list_services(&self) -> Result<Vec<ServiceEntry>, BinderError> {
        self.transport.list_services()
    }

    /// `IServiceManager.getService(name)`: `None` when not registered.
    pub fn get_service(&self, name: &str) -> Result<Option<BinderProxy<T>>, BinderError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(BinderError::Protocol("service name is empty".to_string()));
        }
        let entries = self.transport.list_services()?;
        Ok(entries
            .into_iter()
            .find(|entry| entry.name == name)
            .map(|entry| {
                BinderProxy::new(
                    &entry.name,
                    entry.descriptor.as_deref().unwrap_or(""),
                    entry.code,
                    self.transport.clone(),
                )
            }))
    }

    /// Like [`ServiceManager::get_service`] but errors with
    /// [`BinderError::ServiceNotFound`] instead of returning `None`.
    pub fn require_service(&self, name: &str) -> Result<BinderProxy<T>, BinderError> {
        let name = name.trim();
        self.get_service(name)?
            .ok_or_else(|| BinderError::ServiceNotFound(name.to_string()))
    }

    /// Like [`ServiceManager::require_service`] but fills in `fallback_descriptor`
    /// when `service list` reported no descriptor.
    pub fn connect_service(
        &self,
        name: &str,
        fallback_descriptor: &str,
    ) -> Result<BinderProxy<T>, BinderError> {
        let mut proxy = self.require_service(name)?;
        if proxy.descriptor.is_empty() {
            proxy.descriptor = fallback_descriptor.to_string();
        }
        Ok(proxy)
    }

    /// `IServiceManager.checkService(name)` via `service check` (falling back
    /// to a `service list` lookup).
    pub fn check_service(&self, name: &str) -> Result<bool, BinderError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(BinderError::Protocol("service name is empty".to_string()));
        }
        self.transport.check_service(name)
    }

    /// `IServiceManager.addService(name, binder)`. The platform `service`
    /// binary cannot register services, so [`PlatformTransport`] reports
    /// [`BinderError::Unsupported`]; custom bridges can implement it.
    pub fn add_service(&self, name: &str, descriptor: &str) -> Result<BinderProxy<T>, BinderError> {
        let name = name.trim();
        let descriptor = descriptor.trim();
        if name.is_empty() {
            return Err(BinderError::Protocol("service name is empty".to_string()));
        }
        if descriptor.is_empty() {
            return Err(BinderError::Protocol(
                "interface descriptor is empty".to_string(),
            ));
        }
        self.transport.add_service(name, descriptor)?;
        Ok(BinderProxy::new(name, descriptor, -1, self.transport.clone()))
    }

    /// Ping a registered service (`IBinder.pingBinder()`).
    pub fn ping_service(&self, name: &str) -> Result<bool, BinderError> {
        self.require_service(name)?.ping()
    }

    pub fn package_manager(&self) -> PackageManager<T> {
        PackageManager {
            transport: self.transport.clone(),
        }
    }

    pub fn activity_manager(&self) -> ActivityManager<T> {
        ActivityManager {
            transport: self.transport.clone(),
        }
    }

    pub fn window_manager(&self) -> WindowManager<T> {
        WindowManager {
            transport: self.transport.clone(),
        }
    }
}

/// `IPackageManager` helpers.
#[derive(Clone, Debug)]
pub struct PackageManager<T: PlatformBridge = PlatformTransport> {
    transport: T,
}

impl PackageManager<PlatformTransport> {
    pub fn new() -> Self {
        PackageManager {
            transport: PlatformTransport,
        }
    }
}

impl Default for PackageManager<PlatformTransport> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: PlatformBridge + Clone> PackageManager<T> {
    /// Resolve a proxy for the `package` service.
    pub fn connect(&self) -> Result<BinderProxy<T>, BinderError> {
        ServiceManager::with_transport(self.transport.clone())
            .connect_service(PACKAGE_SERVICE, PACKAGE_DESCRIPTOR)
    }

    pub fn ping(&self) -> Result<bool, BinderError> {
        self.connect()?.ping()
    }

    /// APK path(s) for `package` (split APKs in device order), resolved with
    /// the stable `cmd package path` bridge, which calls
    /// `IPackageManager.getPackageInfo`.
    pub fn package_path(&self, package: &str) -> Result<Vec<String>, BinderError> {
        let package = package.trim();
        if package.is_empty() {
            return Err(BinderError::Protocol("package name is empty".to_string()));
        }
        self.transport.package_paths(package)
    }

    /// `IPackageManager.checkPackageStartable(String, int)`: `Ok(())` when the
    /// package is startable, `Err(Remote)` when the service rejects it.
    pub fn check_package_startable(&self, package: &str, user_id: i32) -> Result<(), BinderError> {
        let package = package.trim();
        if package.is_empty() {
            return Err(BinderError::Protocol("package name is empty".to_string()));
        }
        let proxy = self.connect()?;
        let request = RequestParcel::new(proxy.descriptor())
            .write_string(package)
            .write_int(user_id);
        let reply = proxy.transact(codes::PACKAGE_CHECK_PACKAGE_STARTABLE, &request)?;
        reply.reader().read_exception()
    }

    /// `IPackageManager.isPackageAvailable(String, int)`.
    pub fn is_package_available(&self, package: &str, user_id: i32) -> Result<bool, BinderError> {
        let package = package.trim();
        if package.is_empty() {
            return Err(BinderError::Protocol("package name is empty".to_string()));
        }
        let proxy = self.connect()?;
        let request = RequestParcel::new(proxy.descriptor())
            .write_string(package)
            .write_int(user_id);
        let reply = proxy.transact(codes::PACKAGE_IS_PACKAGE_AVAILABLE, &request)?;
        let mut reader = reply.reader();
        reader.read_exception()?;
        reader.read_bool()
    }
}

/// `IActivityManager` helpers.
#[derive(Clone, Debug)]
pub struct ActivityManager<T: PlatformBridge = PlatformTransport> {
    transport: T,
}

impl ActivityManager<PlatformTransport> {
    pub fn new() -> Self {
        ActivityManager {
            transport: PlatformTransport,
        }
    }
}

impl Default for ActivityManager<PlatformTransport> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: PlatformBridge + Clone> ActivityManager<T> {
    /// Resolve a proxy for the `activity` service.
    pub fn connect(&self) -> Result<BinderProxy<T>, BinderError> {
        ServiceManager::with_transport(self.transport.clone())
            .connect_service(ACTIVITY_SERVICE, ACTIVITY_DESCRIPTOR)
    }

    pub fn ping(&self) -> Result<bool, BinderError> {
        self.connect()?.ping()
    }

    /// Start an activity component (`pkg/.Activity` or `pkg/full.Class`) via
    /// the stable `am start -n <component>` bridge (which issues
    /// `IActivityManager.startActivity`). Returns the trimmed `am` output.
    pub fn start_activity(&self, component: &str) -> Result<String, BinderError> {
        let component = component.trim();
        if component.is_empty() {
            return Err(BinderError::Protocol(
                "activity component is empty".to_string(),
            ));
        }
        self.transport.start_activity(component)
    }
}

/// A decoded `Point` reply from `IWindowManager` (display width/height).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplaySize {
    pub width: i32,
    pub height: i32,
}

/// Decode the reply of `IWindowManager.get{Initial,Base}DisplaySize`: the
/// exception word then a `Point`. Generated stubs write a typed-object
/// presence word (`1`) before the two coordinates; older stubs write the two
/// coordinates directly, so both layouts are accepted.
pub fn decode_display_size(reply: &ParcelReply) -> Result<DisplaySize, BinderError> {
    let mut reader = reply.reader();
    reader.read_exception()?;
    let mut words = Vec::new();
    while reader.remaining() >= 4 {
        words.push(reader.read_int()?);
    }
    match words.as_slice() {
        [x, y] => Ok(DisplaySize {
            width: *x,
            height: *y,
        }),
        [presence, x, y] if *presence == 1 => Ok(DisplaySize {
            width: *x,
            height: *y,
        }),
        [presence, ..] if *presence == 0 => Err(BinderError::Protocol(
            "display size reply is null".to_string(),
        )),
        _ => Err(BinderError::Protocol(format!(
            "unexpected display size reply ({} words)",
            words.len()
        ))),
    }
}

/// Decode the reply of `IWindowManager.get{Initial,Base}DisplayDensity`: the
/// exception word then the density int.
pub fn decode_display_density(reply: &ParcelReply) -> Result<i32, BinderError> {
    let mut reader = reply.reader();
    reader.read_exception()?;
    reader.read_int()
}

/// `IWindowManager` helpers.
#[derive(Clone, Debug)]
pub struct WindowManager<T: PlatformBridge = PlatformTransport> {
    transport: T,
}

impl WindowManager<PlatformTransport> {
    pub fn new() -> Self {
        WindowManager {
            transport: PlatformTransport,
        }
    }
}

impl Default for WindowManager<PlatformTransport> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: PlatformBridge + Clone> WindowManager<T> {
    /// Resolve a proxy for the `window` service.
    pub fn connect(&self) -> Result<BinderProxy<T>, BinderError> {
        ServiceManager::with_transport(self.transport.clone())
            .connect_service(WINDOW_SERVICE, WINDOW_DESCRIPTOR)
    }

    pub fn ping(&self) -> Result<bool, BinderError> {
        self.connect()?.ping()
    }

    /// Base display size (`getBaseDisplaySize`, code 6).
    pub fn display_size(&self, display_id: i32) -> Result<DisplaySize, BinderError> {
        self.display_size_with_code(codes::WINDOW_GET_BASE_DISPLAY_SIZE, display_id)
    }

    /// Initial display size (`getInitialDisplaySize`, code 5).
    pub fn initial_display_size(&self, display_id: i32) -> Result<DisplaySize, BinderError> {
        self.display_size_with_code(codes::WINDOW_GET_INITIAL_DISPLAY_SIZE, display_id)
    }

    /// Display size using an explicit transaction code (for other releases).
    pub fn display_size_with_code(
        &self,
        code: u32,
        display_id: i32,
    ) -> Result<DisplaySize, BinderError> {
        let proxy = self.connect()?;
        let request = RequestParcel::new(proxy.descriptor()).write_int(display_id);
        let reply = proxy.transact(code, &request)?;
        decode_display_size(&reply)
    }

    /// Base display density (`getBaseDisplayDensity`, code 10).
    pub fn display_density(&self, display_id: i32) -> Result<i32, BinderError> {
        self.display_density_with_code(codes::WINDOW_GET_BASE_DISPLAY_DENSITY, display_id)
    }

    /// Initial display density (`getInitialDisplayDensity`, code 9).
    pub fn initial_display_density(&self, display_id: i32) -> Result<i32, BinderError> {
        self.display_density_with_code(codes::WINDOW_GET_INITIAL_DISPLAY_DENSITY, display_id)
    }

    /// Display density using an explicit transaction code.
    pub fn display_density_with_code(
        &self,
        code: u32,
        display_id: i32,
    ) -> Result<i32, BinderError> {
        let proxy = self.connect()?;
        let request = RequestParcel::new(proxy.descriptor()).write_int(display_id);
        let reply = proxy.transact(code, &request)?;
        decode_display_density(&reply)
    }
}

/// Use `fallback` only when the platform bridge is unavailable (no Android
/// device/emulator and no mock `MINIDEX_PLATFORM_BIN`). Remote failures such
/// as a dead object, a missing service or a remote exception are propagated.
pub fn fallback_if_unavailable<T>(
    result: Result<T, BinderError>,
    fallback: impl FnOnce() -> T,
) -> Result<T, BinderError> {
    match result {
        Err(err) if err.is_unavailable() => Ok(fallback()),
        other => other,
    }
}
