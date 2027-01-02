// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the full Binder/AIDL client layer (`binder_full`).
//!
//! Codec roundtrips and an in-process [`PlatformBridge`] mock run on every
//! host. The platform-transport tests point `MINIDEX_PLATFORM_BIN` at either a
//! nonexistent directory (error mapping) or, on Unix, shell mocks of
//! `service` / `cmd` / `am` (end-to-end bridging).

use std::cell::RefCell;
use std::ffi::OsString;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

use minidex_runtime::binder_client::{ServiceEntry, PLATFORM_BIN_ENV};
use minidex_runtime::binder_full::{
    classify_platform_error, codes, decode_display_density, decode_display_size,
    fallback_if_unavailable, parse_check_output, AidlException, BinderError, CallArgument,
    DisplaySize, ParcelReply, Parcelable, PlatformBridge, PlatformTransport, RequestParcel,
    ServiceManager,
    ACTIVITY_DESCRIPTOR, ACTIVITY_SERVICE, EX_BAD_PARCELABLE, EX_DEAD_OBJECT, EX_ILLEGAL_ARGUMENT,
    EX_ILLEGAL_STATE, EX_NETWORK_MAIN_THREAD, EX_NONE, EX_NULL_POINTER, EX_PARCELABLE,
    EX_SECURITY, EX_SERVICE_SPECIFIC, EX_TRANSACTION_FAILED, EX_UNSUPPORTED_OPERATION,
    INTERFACE_TRANSACTION, PACKAGE_DESCRIPTOR, PACKAGE_SERVICE, PING_TRANSACTION, WINDOW_DESCRIPTOR,
    WINDOW_SERVICE,
};
use minidex_runtime::binder_parcel::{ParcelError, ParcelReader, ParcelWriter, ParcelableHeader};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn lock_env() -> MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

struct EnvRestore {
    bin: Option<OsString>,
}

impl EnvRestore {
    fn capture() -> Self {
        EnvRestore {
            bin: std::env::var_os(PLATFORM_BIN_ENV),
        }
    }
}

impl Drop for EnvRestore {
    fn drop(&mut self) {
        match &self.bin {
            Some(v) => std::env::set_var(PLATFORM_BIN_ENV, v),
            None => std::env::remove_var(PLATFORM_BIN_ENV),
        }
    }
}

fn bytes_to_words(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn words_from(build: impl FnOnce(&mut ParcelWriter)) -> Vec<u32> {
    let mut writer = ParcelWriter::new();
    build(&mut writer);
    bytes_to_words(writer.as_bytes())
}

/// Simple Parcelable body used by the codec tests.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PointBody {
    x: i32,
    y: i32,
}

impl Parcelable for PointBody {
    fn read_from(reader: &mut ParcelReader<'_>) -> Result<Self, ParcelError> {
        let x = reader.read_int()?;
        let y = reader.read_int()?;
        Ok(PointBody { x, y })
    }

    fn write_to(&self, writer: &mut ParcelWriter) {
        writer.write_int(self.x);
        writer.write_int(self.y);
    }
}

// ---------------------------------------------------------------------------
// In-process bridge mock
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct RecordedCall {
    service: String,
    code: u32,
    args: Vec<CallArgument>,
}

#[derive(Debug, Default)]
struct MockState {
    entries: Vec<ServiceEntry>,
    calls: Vec<RecordedCall>,
    reply: Option<Result<Vec<u32>, BinderError>>,
    package_paths: Vec<String>,
    activity_output: String,
    added: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
struct MockBridge {
    state: Rc<RefCell<MockState>>,
}

impl MockBridge {
    fn new() -> Self {
        MockBridge::default()
    }

    fn with_service(self, code: i32, name: &str, descriptor: Option<&str>) -> Self {
        self.state.borrow_mut().entries.push(ServiceEntry {
            code,
            name: name.to_string(),
            descriptor: descriptor.map(str::to_string),
        });
        self
    }

    fn system_services() -> Self {
        Self::new()
            .with_service(1, PACKAGE_SERVICE, Some(PACKAGE_DESCRIPTOR))
            .with_service(2, ACTIVITY_SERVICE, Some(ACTIVITY_DESCRIPTOR))
            .with_service(3, WINDOW_SERVICE, Some(WINDOW_DESCRIPTOR))
    }

    fn set_reply(&self, reply: Result<Vec<u32>, BinderError>) {
        self.state.borrow_mut().reply = Some(reply);
    }

    fn take_calls(&self) -> Vec<RecordedCall> {
        std::mem::take(&mut self.state.borrow_mut().calls)
    }

    fn call_count(&self) -> usize {
        self.state.borrow().calls.len()
    }
}

impl PlatformBridge for MockBridge {
    fn list_services(&self) -> Result<Vec<ServiceEntry>, BinderError> {
        Ok(self.state.borrow().entries.clone())
    }

    fn transact(
        &self,
        service: &str,
        code: u32,
        args: &[CallArgument],
    ) -> Result<Vec<u32>, BinderError> {
        let mut state = self.state.borrow_mut();
        state.calls.push(RecordedCall {
            service: service.to_string(),
            code,
            args: args.to_vec(),
        });
        state.reply.clone().unwrap_or(Ok(vec![0]))
    }

    fn package_paths(&self, package: &str) -> Result<Vec<String>, BinderError> {
        let state = self.state.borrow();
        if package == "com.missing" {
            return Err(BinderError::NotFound(format!(
                "no APK path found for package {package}"
            )));
        }
        if state.package_paths.is_empty() {
            Ok(vec![format!("/data/app/{package}/base.apk")])
        } else {
            Ok(state.package_paths.clone())
        }
    }

    fn start_activity(&self, component: &str) -> Result<String, BinderError> {
        let state = self.state.borrow();
        if state.activity_output.is_empty() {
            Ok(format!("Starting: Intent {{ cmp={component} }}"))
        } else {
            Ok(state.activity_output.clone())
        }
    }

    fn add_service(&self, name: &str, descriptor: &str) -> Result<(), BinderError> {
        let mut state = self.state.borrow_mut();
        state.added.push((name.to_string(), descriptor.to_string()));
        let code = state.entries.len() as i32;
        state.entries.push(ServiceEntry {
            code,
            name: name.to_string(),
            descriptor: Some(descriptor.to_string()),
        });
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Request / reply codec roundtrips
// ---------------------------------------------------------------------------

#[test]
fn request_parcel_roundtrips_primitives_and_strings() {
    let request = RequestParcel::new("android.test.IFoo")
        .write_int(-7)
        .write_long(1 << 40)
        .write_bool(true)
        .write_float(1.5)
        .write_double(2.25)
        .write_string("héllo")
        .write_null_binder();

    assert_eq!(request.descriptor(), "android.test.IFoo");
    assert_eq!(
        request.args(),
        &[
            CallArgument::Int(-7),
            CallArgument::Long(1 << 40),
            CallArgument::Int(1),
            CallArgument::Float(1.5),
            CallArgument::Double(2.25),
            CallArgument::String("héllo".to_string()),
            CallArgument::Null,
        ]
    );

    let mut reader = ParcelReader::new(request.bytes());
    let token = reader.enforce_interface("android.test.IFoo").unwrap();
    assert_eq!(token.descriptor, "android.test.IFoo");
    assert_eq!(reader.read_int().unwrap(), -7);
    assert_eq!(reader.read_long().unwrap(), 1 << 40);
    assert!(reader.read_bool().unwrap());
    assert_eq!(reader.read_float().unwrap(), 1.5);
    assert_eq!(reader.read_double().unwrap(), 2.25);
    assert_eq!(reader.read_string16().unwrap().as_deref(), Some("héllo"));
    reader.read_null().unwrap();
    assert_eq!(reader.remaining(), 0);
}

#[test]
fn request_parcel_arrays_and_parcelables_roundtrip() {
    let request = RequestParcel::new("android.test.IBar")
        .write_opt_string(None)
        .write_int_array(&[1, 2, 3])
        .write_byte_array(&[9, 8, 7])
        .write_string_array(&["a", "bb"])
        .write_parcelable(&PointBody { x: 4, y: 5 })
        .write_null_parcelable();

    assert!(request
        .args()
        .iter()
        .all(|arg| matches!(arg, CallArgument::Opaque(_))));

    let mut reader = ParcelReader::new(request.bytes());
    reader.enforce_interface("android.test.IBar").unwrap();
    assert_eq!(reader.read_string16().unwrap(), None);
    assert_eq!(reader.read_int_array().unwrap(), Some(vec![1, 2, 3]));
    assert_eq!(reader.read_byte_array().unwrap(), Some(vec![9, 8, 7]));
    assert_eq!(reader.read_int().unwrap(), 2);
    assert_eq!(reader.read_required_string16().unwrap(), "a");
    assert_eq!(reader.read_required_string16().unwrap(), "bb");
    assert!(reader.read_presence().unwrap());
    assert_eq!(reader.read_int().unwrap(), 4);
    assert_eq!(reader.read_int().unwrap(), 5);
    assert!(!reader.read_presence().unwrap());
    assert_eq!(reader.remaining(), 0);
}

#[test]
fn reply_parcel_words_and_bytes_roundtrip() {
    let bytes = words_from(|w| {
        w.write_int(7);
        w.write_string16("hi");
    });
    let reply = ParcelReply::from_words(&bytes);
    assert_eq!(reply.words(), bytes);
    assert_eq!(reply.bytes().len(), bytes.len() * 4);
    let from_bytes = ParcelReply::from_bytes(reply.bytes().to_vec());
    assert_eq!(from_bytes, reply);
    let mut reader = reply.reader();
    assert_eq!(reader.read_int().unwrap(), 7);
    assert_eq!(reader.read_required_string().unwrap(), "hi");
    assert!(reader.is_empty());
}

#[test]
fn reply_reader_decodes_all_typed_shapes() {
    let words = words_from(|w| {
        w.write_int(-42);
        w.write_long(0x0102_0304_0506_0708);
        w.write_bool(true);
        w.write_float(0.5);
        w.write_double(-12.75);
        w.write_string16("hello");
        w.write_null_string16();
        w.write_int_array(&[5, 6]);
        w.write_int(-1);
        w.write_byte_array(&[1, 2, 3]);
        w.write_int(-1);
        w.write_int(2);
        w.write_string16("x");
        w.write_string16("y");
        w.write_int(-1);
        w.write_parcelable_header("android.test.Thing", 3);
        w.write_null_parcelable_header();
        w.write_presence(true);
        w.write_int(11);
        w.write_int(12);
        w.write_presence(false);
    });
    let reply = ParcelReply::from_words(&words);
    let mut reader = reply.reader();
    assert_eq!(reader.read_int().unwrap(), -42);
    assert_eq!(reader.read_long().unwrap(), 0x0102_0304_0506_0708);
    assert!(reader.read_bool().unwrap());
    assert_eq!(reader.read_float().unwrap(), 0.5);
    assert_eq!(reader.read_double().unwrap(), -12.75);
    assert_eq!(reader.read_string().unwrap().as_deref(), Some("hello"));
    assert_eq!(reader.read_string().unwrap(), None);
    assert_eq!(reader.read_int_array().unwrap(), Some(vec![5, 6]));
    assert_eq!(reader.read_int_array().unwrap(), None);
    assert_eq!(reader.read_byte_array().unwrap(), Some(vec![1, 2, 3]));
    assert_eq!(reader.read_byte_array().unwrap(), None);
    assert_eq!(
        reader.read_string_array().unwrap(),
        Some(vec!["x".to_string(), "y".to_string()])
    );
    assert_eq!(reader.read_string_array().unwrap(), None);
    assert_eq!(
        reader.read_parcelable_header().unwrap(),
        Some(ParcelableHeader {
            class_name: "android.test.Thing".to_string(),
            flags: 3,
        })
    );
    assert_eq!(reader.read_parcelable_header().unwrap(), None);
    assert_eq!(
        reader.read_nullable::<PointBody>().unwrap(),
        Some(PointBody { x: 11, y: 12 })
    );
    assert_eq!(reader.read_nullable::<PointBody>().unwrap(), None);
    assert_eq!(reader.remaining(), 0);
}

#[test]
fn reply_reader_reports_truncation_and_null_required() {
    let reply = ParcelReply::from_words(&[1, 2]);
    let mut reader = reply.reader();
    assert_eq!(reader.read_int().unwrap(), 1);
    assert_eq!(reader.read_int().unwrap(), 2);
    match reader.read_int() {
        Err(BinderError::Parcel(ParcelError::UnexpectedEof { .. })) => {}
        other => panic!("unexpected result: {other:?}"),
    }

    let words = words_from(|w| w.write_presence(false));
    let reply = ParcelReply::from_words(&words);
    let mut reader = reply.reader();
    match reader.read_required::<PointBody>() {
        Err(BinderError::Parcel(ParcelError::UnexpectedNull("parcelable"))) => {}
        other => panic!("unexpected result: {other:?}"),
    }
}

#[test]
fn reply_exception_maps_all_status_codes() {
    let cases = [
        (EX_SECURITY, AidlException::Security, "SecurityException"),
        (EX_BAD_PARCELABLE, AidlException::BadParcelable, "BadParcelableException"),
        (EX_ILLEGAL_ARGUMENT, AidlException::IllegalArgument, "IllegalArgumentException"),
        (EX_NULL_POINTER, AidlException::NullPointer, "NullPointerException"),
        (EX_ILLEGAL_STATE, AidlException::IllegalState, "IllegalStateException"),
        (
            EX_NETWORK_MAIN_THREAD,
            AidlException::NetworkMainThread,
            "NetworkOnMainThreadException",
        ),
        (
            EX_UNSUPPORTED_OPERATION,
            AidlException::UnsupportedOperation,
            "UnsupportedOperationException",
        ),
        (EX_SERVICE_SPECIFIC, AidlException::ServiceSpecific, "ServiceSpecificException"),
        (EX_PARCELABLE, AidlException::Parcelable, "ParcelableException"),
        (EX_DEAD_OBJECT, AidlException::DeadObject, "DeadObjectException"),
        (
            EX_TRANSACTION_FAILED,
            AidlException::TransactionFailed,
            "TransactionTooLargeException",
        ),
        (-77, AidlException::Unknown(-77), "RemoteException"),
    ];
    for (code, expected, java_name) in cases {
        assert_eq!(AidlException::from_code(code), Some(expected));
        assert_eq!(expected.code(), code);
        assert_eq!(expected.java_name(), java_name);
        let words = words_from(|w| {
            w.write_int(code);
            w.write_string16("boom");
        });
        let reply = ParcelReply::from_words(&words);
        let err = reply.read_exception().unwrap_err();
        assert_eq!(
            err,
            BinderError::Remote {
                exception: expected,
                message: "boom".to_string(),
            }
        );
        assert_eq!(err.exception(), Some(expected));
        assert_eq!(err.exception_name(), Some(java_name));
        assert_eq!(err.is_dead_object(), expected == AidlException::DeadObject);
        assert!(!err.is_unavailable());
    }
    assert_eq!(AidlException::from_code(EX_NONE), None);

    let ok = ParcelReply::from_words(&words_from(|w| w.write_int(0)));
    assert_eq!(ok.read_exception(), Ok(()));

    let no_message = ParcelReply::from_words(&[EX_SECURITY as u32]);
    assert_eq!(
        no_message.read_exception().unwrap_err(),
        BinderError::Remote {
            exception: AidlException::Security,
            message: String::new(),
        }
    );
}

// ---------------------------------------------------------------------------
// ServiceManager / BinderProxy with the in-process mock
// ---------------------------------------------------------------------------

#[test]
fn service_manager_lists_gets_and_checks_services() {
    let bridge = MockBridge::system_services();
    let manager = ServiceManager::with_transport(bridge.clone());

    let entries = manager.list_services().unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec![PACKAGE_SERVICE, ACTIVITY_SERVICE, WINDOW_SERVICE]);

    let package = manager.get_service(PACKAGE_SERVICE).unwrap().expect("package");
    assert_eq!(package.service_name(), PACKAGE_SERVICE);
    assert_eq!(package.descriptor(), PACKAGE_DESCRIPTOR);
    assert_eq!(package.handle(), 1);
    assert!(package.is_alive());

    assert!(manager.get_service("nope").unwrap().is_none());
    match manager.require_service("nope") {
        Err(BinderError::ServiceNotFound(name)) => assert_eq!(name, "nope"),
        other => panic!("unexpected result: {other:?}"),
    }
    assert!(manager.check_service(PACKAGE_SERVICE).unwrap());
    assert!(!manager.check_service("nope").unwrap());

    assert!(manager.get_service("  ").is_err());
    assert!(manager.check_service(" ").is_err());
}

#[test]
fn connect_service_fills_missing_descriptor_and_add_service_registers() {
    let bridge = MockBridge::new().with_service(4, "custom", None);
    let manager = ServiceManager::with_transport(bridge.clone());
    let proxy = manager
        .connect_service("custom", "android.test.ICustom")
        .unwrap();
    assert_eq!(proxy.descriptor(), "android.test.ICustom");

    let added = manager
        .add_service("added", "android.test.IAdded")
        .unwrap();
    assert_eq!(added.service_name(), "added");
    assert_eq!(added.descriptor(), "android.test.IAdded");
    assert_eq!(
        bridge.state.borrow().added,
        vec![("added".to_string(), "android.test.IAdded".to_string())]
    );
    assert!(manager.check_service("added").unwrap());
    assert!(manager.add_service("", "x").is_err());
    assert!(manager.add_service("x", " ").is_err());
}

#[test]
fn platform_add_service_is_unsupported_without_spawning() {
    let manager = ServiceManager::new();
    match manager.add_service("added", "android.test.IAdded") {
        Err(BinderError::Unsupported(message)) => assert!(message.contains("addService"), "{message}"),
        other => panic!("unexpected result: {other:?}"),
    }
}

#[test]
fn proxy_transact_checks_descriptor_and_records_typed_args() {
    let bridge = MockBridge::system_services();
    bridge.set_reply(Ok(words_from(|w| w.write_int(31))));
    let manager = ServiceManager::with_transport(bridge.clone());
    let proxy = manager.require_service(PACKAGE_SERVICE).unwrap();

    let wrong = RequestParcel::new("android.test.Wrong").write_int(1);
    match proxy.transact(7, &wrong) {
        Err(BinderError::Parcel(ParcelError::InterfaceMismatch { expected, actual })) => {
            assert_eq!(expected, PACKAGE_DESCRIPTOR);
            assert_eq!(actual.as_deref(), Some("android.test.Wrong"));
        }
        other => panic!("unexpected result: {other:?}"),
    }
    assert_eq!(bridge.call_count(), 0);

    let request = RequestParcel::new(PACKAGE_DESCRIPTOR)
        .write_string("com.example")
        .write_long(5)
        .write_bool(false);
    let reply = proxy.transact(42, &request).unwrap();
    assert_eq!(reply.reader().read_int().unwrap(), 31);
    assert_eq!(
        bridge.take_calls(),
        vec![RecordedCall {
            service: PACKAGE_SERVICE.to_string(),
            code: 42,
            args: vec![
                CallArgument::String("com.example".to_string()),
                CallArgument::Long(5),
                CallArgument::Int(0),
            ],
        }]
    );
}

#[test]
fn dead_object_marks_proxy_dead_and_fails_fast() {
    let bridge = MockBridge::system_services();
    bridge.set_reply(Err(BinderError::DeadObject {
        service: PACKAGE_SERVICE.to_string(),
    }));
    let manager = ServiceManager::with_transport(bridge.clone());
    let proxy = manager.require_service(PACKAGE_SERVICE).unwrap();

    let request = RequestParcel::new(PACKAGE_DESCRIPTOR);
    let err = proxy.transact(1, &request).unwrap_err();
    assert!(err.is_dead_object(), "{err:?}");
    assert!(!proxy.is_alive());
    assert_eq!(bridge.call_count(), 1);

    let err = proxy.transact(1, &request).unwrap_err();
    assert_eq!(
        err,
        BinderError::DeadObject {
            service: PACKAGE_SERVICE.to_string()
        }
    );
    assert_eq!(bridge.call_count(), 1, "dead proxy must not call the bridge again");
    assert_eq!(proxy.ping(), Ok(false));

    let local = manager.require_service(ACTIVITY_SERVICE).unwrap();
    local.kill();
    assert!(!local.is_alive());
    assert_eq!(local.ping(), Ok(false));
    assert!(local.transact(1, &RequestParcel::new(ACTIVITY_DESCRIPTOR)).is_err());
}

#[test]
fn ping_and_query_descriptor_use_binder_special_codes() {
    let bridge = MockBridge::system_services();
    let manager = ServiceManager::with_transport(bridge.clone());
    let proxy = manager.require_service(PACKAGE_SERVICE).unwrap();

    bridge.set_reply(Ok(vec![0]));
    assert_eq!(proxy.ping(), Ok(true));
    let calls = bridge.take_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].code, PING_TRANSACTION);
    assert!(calls[0].args.is_empty());

    bridge.set_reply(Ok(words_from(|w| {
        w.write_string16(PACKAGE_DESCRIPTOR)
    })));
    assert_eq!(proxy.query_descriptor().unwrap(), PACKAGE_DESCRIPTOR);
    let calls = bridge.take_calls();
    assert_eq!(calls[0].code, INTERFACE_TRANSACTION);

    bridge.set_reply(Err(BinderError::DeadObject {
        service: PACKAGE_SERVICE.to_string(),
    }));
    let fresh = manager.require_service(PACKAGE_SERVICE).unwrap();
    assert_eq!(fresh.ping(), Ok(false));
    assert!(!fresh.is_alive());

    bridge.set_reply(Err(BinderError::ServiceNotFound("gone".to_string())));
    let fresh = manager.require_service(PACKAGE_SERVICE).unwrap();
    assert_eq!(fresh.ping(), Ok(false));

    bridge.set_reply(Ok(vec![0]));
    assert_eq!(manager.ping_service(PACKAGE_SERVICE).unwrap(), true);
}

// ---------------------------------------------------------------------------
// AIDL helpers
// ---------------------------------------------------------------------------

#[test]
fn package_manager_helpers_build_requests_and_decode_replies() {
    let bridge = MockBridge::system_services();
    let manager = ServiceManager::with_transport(bridge.clone());
    let pm = manager.package_manager();

    bridge.set_reply(Ok(words_from(|w| {
        w.write_int(EX_NONE);
        w.write_bool(true);
    })));
    assert!(pm.is_package_available("com.example", 0).unwrap());
    let calls = bridge.take_calls();
    assert_eq!(calls[0].service, PACKAGE_SERVICE);
    assert_eq!(calls[0].code, codes::PACKAGE_IS_PACKAGE_AVAILABLE);
    assert_eq!(
        calls[0].args,
        vec![
            CallArgument::String("com.example".to_string()),
            CallArgument::Int(0),
        ]
    );

    bridge.set_reply(Ok(words_from(|w| w.write_int(EX_NONE))));
    pm.check_package_startable("com.example", 10).unwrap();
    let calls = bridge.take_calls();
    assert_eq!(calls[0].code, codes::PACKAGE_CHECK_PACKAGE_STARTABLE);
    assert_eq!(
        calls[0].args,
        vec![
            CallArgument::String("com.example".to_string()),
            CallArgument::Int(10),
        ]
    );

    bridge.set_reply(Ok(words_from(|w| {
        w.write_int(EX_SECURITY);
        w.write_string16("not allowed");
    })));
    match pm.is_package_available("com.example", 0) {
        Err(BinderError::Remote {
            exception: AidlException::Security,
            message,
        }) => assert_eq!(message, "not allowed"),
        other => panic!("unexpected result: {other:?}"),
    }

    assert_eq!(
        pm.package_path("com.example").unwrap(),
        vec!["/data/app/com.example/base.apk".to_string()]
    );
    match pm.package_path("com.missing") {
        Err(BinderError::NotFound(message)) => assert!(message.contains("com.missing")),
        other => panic!("unexpected result: {other:?}"),
    }
    assert!(pm.package_path(" ").is_err());
    assert!(pm.is_package_available("", 0).is_err());
    assert!(pm.check_package_startable("", 0).is_err());

    bridge.take_calls();
    bridge.set_reply(Ok(vec![0]));
    assert_eq!(pm.ping(), Ok(true));
    let ping = bridge.take_calls();
    assert_eq!(ping[0].code, PING_TRANSACTION);
}

#[test]
fn activity_manager_starts_activity_through_bridge() {
    let bridge = MockBridge::system_services();
    let manager = ServiceManager::with_transport(bridge.clone());
    let am = manager.activity_manager();

    assert_eq!(
        am.start_activity("com.example/.MainActivity").unwrap(),
        "Starting: Intent { cmp=com.example/.MainActivity }"
    );
    assert!(am.start_activity("   ").is_err());

    bridge.set_reply(Ok(vec![0]));
    assert_eq!(am.ping(), Ok(true));
    let calls = bridge.take_calls();
    assert_eq!(calls[0].service, ACTIVITY_SERVICE);
    assert_eq!(calls[0].code, PING_TRANSACTION);
}

#[test]
fn window_manager_decodes_display_size_and_density() {
    let bridge = MockBridge::system_services();
    let manager = ServiceManager::with_transport(bridge.clone());
    let wm = manager.window_manager();

    bridge.set_reply(Ok(words_from(|w| {
        w.write_int(EX_NONE);
        w.write_int(1);
        w.write_int(1080);
        w.write_int(2400);
    })));
    assert_eq!(
        wm.display_size(0).unwrap(),
        DisplaySize {
            width: 1080,
            height: 2400
        }
    );
    let calls = bridge.take_calls();
    assert_eq!(calls[0].service, WINDOW_SERVICE);
    assert_eq!(calls[0].code, codes::WINDOW_GET_BASE_DISPLAY_SIZE);
    assert_eq!(calls[0].args, vec![CallArgument::Int(0)]);

    bridge.set_reply(Ok(words_from(|w| {
        w.write_int(EX_NONE);
        w.write_int(720);
        w.write_int(1280);
    })));
    assert_eq!(
        wm.display_size(0).unwrap(),
        DisplaySize {
            width: 720,
            height: 1280
        }
    );
    bridge.take_calls();

    bridge.set_reply(Ok(words_from(|w| {
        w.write_int(EX_NONE);
        w.write_int(1);
        w.write_int(1440);
        w.write_int(3200);
    })));
    assert_eq!(
        wm.initial_display_size(2).unwrap(),
        DisplaySize {
            width: 1440,
            height: 3200
        }
    );
    let calls = bridge.take_calls();
    assert_eq!(calls[0].code, codes::WINDOW_GET_INITIAL_DISPLAY_SIZE);
    assert_eq!(calls[0].args, vec![CallArgument::Int(2)]);

    bridge.set_reply(Ok(words_from(|w| {
        w.write_int(EX_NONE);
        w.write_int(420);
    })));
    assert_eq!(wm.display_density(0).unwrap(), 420);
    let calls = bridge.take_calls();
    assert_eq!(calls[0].code, codes::WINDOW_GET_BASE_DISPLAY_DENSITY);

    assert_eq!(wm.initial_display_density(0).unwrap(), 420);
    let calls = bridge.take_calls();
    assert_eq!(calls[0].code, codes::WINDOW_GET_INITIAL_DISPLAY_DENSITY);

    bridge.set_reply(Ok(words_from(|w| {
        w.write_int(EX_NONE);
        w.write_int(1);
        w.write_int(640);
        w.write_int(480);
    })));
    assert_eq!(
        wm.display_size_with_code(99, 3).unwrap(),
        DisplaySize {
            width: 640,
            height: 480
        }
    );
    let calls = bridge.take_calls();
    assert_eq!(calls[0].code, 99);
    assert_eq!(calls[0].args, vec![CallArgument::Int(3)]);
}

#[test]
fn window_manager_maps_display_errors() {
    let bridge = MockBridge::system_services();
    let manager = ServiceManager::with_transport(bridge.clone());
    let wm = manager.window_manager();

    bridge.set_reply(Ok(words_from(|w| {
        w.write_int(EX_ILLEGAL_ARGUMENT);
        w.write_string16("bad display");
    })));
    match wm.display_size(9) {
        Err(BinderError::Remote {
            exception: AidlException::IllegalArgument,
            message,
        }) => assert_eq!(message, "bad display"),
        other => panic!("unexpected result: {other:?}"),
    }

    bridge.set_reply(Ok(words_from(|w| {
        w.write_int(EX_NONE);
        w.write_int(0);
    })));
    match wm.display_size(0) {
        Err(BinderError::Protocol(message)) => assert!(message.contains("null"), "{message}"),
        other => panic!("unexpected result: {other:?}"),
    }

    bridge.set_reply(Ok(words_from(|w| w.write_int(EX_NONE))));
    match wm.display_size(0) {
        Err(BinderError::Protocol(message)) => assert!(message.contains("unexpected"), "{message}"),
        other => panic!("unexpected result: {other:?}"),
    }

    let reply = ParcelReply::from_words(&words_from(|w| {
        w.write_int(EX_NONE);
        w.write_int(320);
    }));
    assert_eq!(decode_display_density(&reply).unwrap(), 320);
    let empty = ParcelReply::from_words(&[]);
    assert!(decode_display_size(&empty).is_err());
    assert!(decode_display_density(&empty).is_err());
}

// ---------------------------------------------------------------------------
// Error mapping / fallback
// ---------------------------------------------------------------------------

#[test]
fn platform_error_classification_maps_service_death_and_exceptions() {
    match classify_platform_error("package", "cannot run /system/bin/service: No such file") {
        BinderError::Unavailable { program, .. } => assert_eq!(program, "package"),
        other => panic!("unexpected: {other:?}"),
    }
    match classify_platform_error("window", "android.os.DeadObjectException: binder is dead") {
        err @ BinderError::DeadObject { .. } => assert!(err.is_dead_object()),
        other => panic!("unexpected: {other:?}"),
    }
    match classify_platform_error("nope", "service: Service nope does not exist") {
        BinderError::ServiceNotFound(name) => assert_eq!(name, "nope"),
        other => panic!("unexpected: {other:?}"),
    }
    match classify_platform_error("package", "Error: java.lang.SecurityException: denied") {
        BinderError::Remote {
            exception: AidlException::Security,
            ..
        } => {}
        other => panic!("unexpected: {other:?}"),
    }
    match classify_platform_error("package", "Permission Denial: not allowed") {
        BinderError::Remote {
            exception: AidlException::Security,
            ..
        } => {}
        other => panic!("unexpected: {other:?}"),
    }
    match classify_platform_error("package", "Error: package com.x not found") {
        BinderError::NotFound(message) => assert!(message.contains("com.x")),
        other => panic!("unexpected: {other:?}"),
    }
    match classify_platform_error("package", "java.lang.IllegalArgumentException: bad") {
        BinderError::Remote {
            exception: AidlException::IllegalArgument,
            ..
        } => {}
        other => panic!("unexpected: {other:?}"),
    }
    match classify_platform_error("package", "something odd happened") {
        BinderError::Platform { service, .. } => assert_eq!(service, "package"),
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn check_output_parser_reads_found_and_not_found() {
    assert_eq!(parse_check_output("Service package: found\n"), Some(true));
    assert_eq!(parse_check_output("Service package: not found\n"), Some(false));
    assert_eq!(parse_check_output("garbage\n"), None);
    assert_eq!(parse_check_output(""), None);
}

#[test]
fn fallback_is_used_only_when_platform_is_unavailable() {
    let unavailable: Result<u32, BinderError> = Err(BinderError::Unavailable {
        program: "service".to_string(),
        detail: "cannot run".to_string(),
    });
    assert_eq!(fallback_if_unavailable(unavailable, || 7), Ok(7));

    let dead: Result<u32, BinderError> = Err(BinderError::DeadObject {
        service: "package".to_string(),
    });
    assert!(fallback_if_unavailable(dead, || 7).unwrap_err().is_dead_object());

    let remote: Result<u32, BinderError> = Err(BinderError::Remote {
        exception: AidlException::Security,
        message: "no".to_string(),
    });
    assert!(fallback_if_unavailable(remote, || 7).is_err());

    assert_eq!(fallback_if_unavailable(Ok(9), || 7), Ok(9));
}

#[test]
fn unavailable_host_reports_typed_errors_without_spawning() {
    let _lock = lock_env();
    let _env = EnvRestore::capture();
    let missing = std::env::temp_dir().join(format!(
        "minidex-binder-full-missing-{}",
        std::process::id()
    ));
    std::env::set_var(PLATFORM_BIN_ENV, &missing);

    let manager = ServiceManager::new();
    assert!(!manager.is_available());
    let err = manager.list_services().unwrap_err();
    assert!(err.is_unavailable(), "{err:?}");
    assert!(manager.check_service("package").unwrap_err().is_unavailable());
    assert!(manager.get_service("package").unwrap_err().is_unavailable());

    let err = manager.package_manager().package_path("com.example").unwrap_err();
    assert!(err.is_unavailable(), "{err:?}");
    let err = manager
        .activity_manager()
        .start_activity("com.example/.Main")
        .unwrap_err();
    assert!(err.is_unavailable(), "{err:?}");
    let err = manager.window_manager().display_size(0).unwrap_err();
    assert!(err.is_unavailable(), "{err:?}");

    let transport = PlatformTransport::new();
    let err = transport.transact("package", 1, &[CallArgument::Int(0)]).unwrap_err();
    assert!(err.is_unavailable(), "{err:?}");
    // Opaque arguments are rejected before any process is spawned.
    let err = transport
        .transact("package", 1, &[CallArgument::Opaque("parcelable")])
        .unwrap_err();
    match err {
        BinderError::Unsupported(message) => assert!(message.contains("parcelable"), "{message}"),
        other => panic!("unexpected: {other:?}"),
    }

    // The helper falls back cleanly on such a host.
    assert_eq!(
        fallback_if_unavailable(manager.window_manager().display_size(0), || DisplaySize {
            width: 1,
            height: 2
        })
        .unwrap(),
        DisplaySize {
            width: 1,
            height: 2
        }
    );
}

// ---------------------------------------------------------------------------
// End-to-end mock platform binaries (Unix)
// ---------------------------------------------------------------------------

#[cfg(unix)]
mod unix_mocks {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    fn mock_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "minidex-binder-full-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create mock bin dir");
        dir
    }

    fn write_script(dir: &Path, name: &str, body: &str) {
        let path = dir.join(name);
        std::fs::write(&path, body).expect("write mock script");
        let mut perms = std::fs::metadata(&path).expect("stat").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).expect("chmod mock script");
    }

    fn install_mocks(tag: &str) -> PathBuf {
        let dir = mock_dir(tag);
        write_script(
            &dir,
            "service",
            "#!/bin/sh\n\
             case \"$1\" in\n\
               list)\n\
                 printf 'Found 3 services:\\n'\n\
                 printf '1\\tpackage: [android.content.pm.IPackageManager]\\n'\n\
                 printf '2\\tactivity: [android.app.IActivityManager]\\n'\n\
                 printf '3\\twindow: [android.view.IWindowManager]\\n'\n\
                 ;;\n\
               check)\n\
                 case \"$2\" in\n\
                   package|activity|window) printf 'Service %s: found\\n' \"$2\" ;;\n\
                   *) printf 'Service %s: not found\\n' \"$2\" ;;\n\
                 esac\n\
                 ;;\n\
               call)\n\
                 case \"$2\" in\n\
                   package)\n\
                     case \"$3\" in\n\
                       2) printf 'Result: Parcel(00000000 00000001 '\\''........'\\'')\\n' ;;\n\
                       1) printf 'Result: Parcel(00000000 '\\''....'\\'')\\n' ;;\n\
                       1600412230) printf 'Result: Parcel(00000000 '\\''....'\\'')\\n' ;;\n\
                       *) printf 'Result: Parcel(00000000 '\\''....'\\'')\\n' ;;\n\
                     esac\n\
                     ;;\n\
                   window)\n\
                     case \"$3\" in\n\
                       6)\n\
                         if [ \"$5\" = \"1\" ]; then\n\
                           printf 'Error: DeadObjectException: binder is dead\\n'\n\
                         else\n\
                           printf 'Result: Parcel(00000000 00000001 00000438 00000960 '\\''................'\\'')\\n'\n\
                         fi\n\
                         ;;\n\
                       5) printf 'Result: Parcel(00000000 00000001 000002d0 00000500 '\\''................'\\'')\\n' ;;\n\
                       10) printf 'Result: Parcel(00000000 000001a4 '\\''........'\\'')\\n' ;;\n\
                       9) printf 'Result: Parcel(00000000 000001a4 '\\''........'\\'')\\n' ;;\n\
                     1600412230) printf 'Result: Parcel(00000000 '\\''....'\\'')\\n' ;;\n\
                       *) printf 'Result: Parcel(00000000 '\\''....'\\'')\\n' ;;\n\
                     esac\n\
                     ;;\n\
                   nosuch)\n\
                     printf 'service: Service nosuch does not exist\\n' >&2\n\
                     exit 10\n\
                     ;;\n\
                   *)\n\
                     printf 'Result: Parcel(00000000 '\\''....'\\'')\\n' ;;\n\
                     ;;\n\
                 esac\n\
                 ;;\n\
               *)\n\
                 printf 'service: Unknown command\\n' >&2\n\
                 exit 10\n\
                 ;;\n\
             esac\n",
        );
        write_script(
            &dir,
            "cmd",
            "#!/bin/sh\n\
             if [ \"$1 $2\" = \"package path\" ] && [ \"$3\" = \"com.fake.pkg\" ]; then\n\
               printf 'package:/data/app/com.fake.pkg/base.apk\\n'\n\
               printf 'package:/data/app/com.fake.pkg/split_config.apk\\n'\n\
             else\n\
               printf 'Error: package %s not found\\n' \"$3\"\n\
             fi\n",
        );
        write_script(
            &dir,
            "am",
            "#!/bin/sh\n\
             printf 'Starting: Intent { cmp=%s }\\n' \"$3\"\n",
        );
        dir
    }

    #[test]
    fn mock_service_binary_drives_full_client_layer() {
        let _lock = lock_env();
        let _env = EnvRestore::capture();
        let dir = install_mocks("platform");
        std::env::set_var(PLATFORM_BIN_ENV, &dir);

        let manager = ServiceManager::new();
        assert!(manager.is_available());
        let entries = manager.list_services().unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec![PACKAGE_SERVICE, ACTIVITY_SERVICE, WINDOW_SERVICE]);
        assert_eq!(
            entries[0].descriptor.as_deref(),
            Some(PACKAGE_DESCRIPTOR)
        );

        assert!(manager.check_service(PACKAGE_SERVICE).unwrap());
        assert!(!manager.check_service("nope").unwrap());
        let package = manager.get_service(PACKAGE_SERVICE).unwrap().unwrap();
        assert_eq!(package.descriptor(), PACKAGE_DESCRIPTOR);
        assert_eq!(package.handle(), 1);

        let pm = manager.package_manager();
        assert!(pm.is_package_available("com.fake.pkg", 0).unwrap());
        pm.check_package_startable("com.fake.pkg", 0).unwrap();
        assert_eq!(
            pm.package_path("com.fake.pkg").unwrap(),
            vec![
                "/data/app/com.fake.pkg/base.apk".to_string(),
                "/data/app/com.fake.pkg/split_config.apk".to_string(),
            ]
        );
        match pm.package_path("com.other.pkg") {
            Err(BinderError::NotFound(message)) => assert!(message.contains("com.other.pkg")),
            other => panic!("unexpected result: {other:?}"),
        }
        assert_eq!(pm.ping(), Ok(true));

        let am = manager.activity_manager();
        assert_eq!(
            am.start_activity("com.fake.pkg/.MainActivity").unwrap(),
            "Starting: Intent { cmp=com.fake.pkg/.MainActivity }"
        );

        let wm = manager.window_manager();
        assert_eq!(
            wm.display_size(0).unwrap(),
            DisplaySize {
                width: 1080,
                height: 2400
            }
        );
        assert_eq!(
            wm.initial_display_size(0).unwrap(),
            DisplaySize {
                width: 720,
                height: 1280
            }
        );
        assert_eq!(wm.display_density(0).unwrap(), 420);
        assert_eq!(wm.initial_display_density(0).unwrap(), 420);
        let dead = wm.display_size(1).unwrap_err();
        assert!(dead.is_dead_object(), "{dead:?}");
        assert_eq!(wm.ping(), Ok(true));

        let transport = PlatformTransport::new();
        match transport.transact("nosuch", 1, &[]) {
            Err(BinderError::ServiceNotFound(name)) => assert_eq!(name, "nosuch"),
            other => panic!("unexpected result: {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
