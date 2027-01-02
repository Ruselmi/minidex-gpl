// SPDX-License-Identifier: GPL-3.0-or-later
//! M1 interpreter: DEX v041 code, exceptions, class init, basic Java library
//! shims (`String`, `StringBuilder`, `System.out`), virtual dispatch,
//! invoke-custom for `StringConcatFactory`, and cooperative green threads.

use crate::apk::{Apk, ComponentKind, Manifest};
use crate::binder_client::{AndroidServices, PLATFORM_BIN_ENV};
use crate::dex::{CodeItem, Dex, EncodedValue, MethodHandleItem};
use crate::res::Resources;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

const JAVA_LANG_OBJECT: &str = "Ljava/lang/Object;";

/// Host display geometry reported by the host-backed `WindowManager` /
/// `Display` natives: a 1280x720 mdpi screen (density 1.0, 160 dpi).
const HOST_DISPLAY_WIDTH: i32 = 1280;
const HOST_DISPLAY_HEIGHT: i32 = 720;
const HOST_DISPLAY_DENSITY_DPI: i32 = 160;
/// Host `ActivityManager.MemoryInfo` values: 4 GiB total, 2 GiB available and
/// a 256 MiB low-memory threshold.
const HOST_TOTAL_MEM: i64 = 4_294_967_296;
const HOST_AVAIL_MEM: i64 = 2_147_483_648;
const HOST_MEM_THRESHOLD: i64 = 268_435_456;

/// Opt-in for real Android system-service calls through `binder_client`.
/// Set to `1`/`true`/`yes`/`on` to enable; off by default so host tests and
/// manifest-backed service answers stay unchanged.
pub const PLATFORM_SERVICES_ENV: &str = "MINIDEX_PLATFORM_SERVICES";

#[derive(Clone, Debug, PartialEq)]
pub enum Native {
    PrintStream,
}

#[derive(Clone, Debug)]
pub struct LambdaState {
    pub dex_idx: usize,
    pub impl_method_idx: u32,
    pub impl_kind: u16,
    pub captured: Vec<Value>,
    pub sam_name: String,
    pub sam_proto: String,
    pub func_class: String,
}

#[derive(Clone, Debug)]
pub(crate) struct ReflectMethodMeta {
    pub name: String,
    pub proto: String,
    pub is_static: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ReflectFieldMeta {
    pub name: String,
    pub ftype: String,
    pub is_static: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Object {
    pub class: String,
    pub fields: HashMap<String, Value>,
    pub array: Option<Vec<Value>>,
    pub string: Option<String>,
    pub native: Option<Native>,
    pub lambda: Option<LambdaState>,
    pub monitor_owner: Option<usize>,
}

#[derive(Clone, Debug)]
pub enum Value {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Null,
    Object(Rc<RefCell<Object>>),
}

impl Value {
    fn as_int(&self) -> VRes<i32> {
        match self {
            Value::Int(v) => Ok(*v),
            Value::Long(v) => Ok(*v as i32),
            _ => Err(format!("expected int, got {self:?}").into()),
        }
    }
    fn as_i64(&self) -> VRes<i64> {
        match self {
            Value::Int(v) => Ok(*v as i64),
            Value::Long(v) => Ok(*v),
            _ => Err(format!("expected long, got {self:?}").into()),
        }
    }
}

#[derive(Debug)]
pub enum Fault {
    Exc(Value),
    Err(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fault::Exc(v) => write!(f, "uncaught exception {}", value_desc(v)),
            Fault::Err(e) => write!(f, "{e}"),
        }
    }
}

impl From<String> for Fault {
    fn from(s: String) -> Self {
        Fault::Err(s)
    }
}
impl From<&str> for Fault {
    fn from(s: &str) -> Self {
        Fault::Err(s.to_string())
    }
}

pub type VRes<T> = Result<T, Fault>;

thread_local! {
    static OBJECTS: RefCell<Vec<Weak<RefCell<Object>>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn alloc_obj(obj: Object) -> Value {
    let rc = Rc::new(RefCell::new(obj));
    OBJECTS.with(|g| g.borrow_mut().push(Rc::downgrade(&rc)));
    Value::Object(rc)
}

pub fn live_objects() -> usize {
    OBJECTS.with(|g| g.borrow().iter().filter(|w| w.upgrade().is_some()).count())
}

fn string_value(s: String) -> Value {
    alloc_obj(Object {
        class: "Ljava/lang/String;".into(),
        string: Some(s),
        ..Default::default()
    })
}

fn value_desc(v: &Value) -> String {
    match v {
        Value::Int(i) => format!("Int({i})"),
        Value::Long(l) => format!("Long({l})"),
        Value::Float(f) => format!("Float({f})"),
        Value::Double(d) => format!("Double({d})"),
        Value::Null => "Null".into(),
        Value::Object(o) => {
            if let Some(s) = &o.borrow().string {
                format!("String({s:?})")
            } else {
                format!("Object({})", o.borrow().class)
            }
        }
    }
}

fn object_value(class: &str) -> Value {
    alloc_obj(Object {
        class: class.into(),
        ..Default::default()
    })
}

fn throwable(class: &str) -> Value {
    alloc_obj(Object {
        class: class.into(),
        ..Default::default()
    })
}

fn throwable_with(class: &str, msg: &str) -> Value {
    let v = throwable(class);
    if let Value::Object(o) = &v {
        o.borrow_mut()
            .fields
            .insert("detailMessage".into(), string_value(msg.to_string()));
    }
    v
}

fn sign_extend(v: u32, bits: u32) -> i32 {
    let shift = 32 - bits;
    ((v << shift) as i32) >> shift
}

/// A `TYPE_DIMENSION` fixed-point value converted to pixels, assuming mdpi
/// display metrics (density 1.0, scaled density 1.0, xdpi 160).
fn dimension_to_px(data: u32) -> f32 {
    const RADIX_MULTS: [f32; 4] = [0.00390625, 3.051758e-5, 1.192093e-7, 4.656613e-10];
    const DENSITY: f32 = 1.0;
    const SCALED_DENSITY: f32 = 1.0;
    const XDPI: f32 = 160.0;
    let mantissa = (data & 0xffff_ff00) as i32;
    let value = mantissa as f32 * RADIX_MULTS[((data >> 4) & 0x3) as usize];
    match data & 0xf {
        0 => value,
        1 => value * DENSITY,
        2 => value * SCALED_DENSITY,
        3 => value * XDPI * (1.0 / 72.0),
        4 => value * XDPI,
        5 => value * XDPI * (1.0 / 25.4),
        _ => value,
    }
}

/// `TypedValue.complexToDimensionPixelSize`: round half away from zero, but
/// never collapse a non-zero dimension to zero.
fn dimension_to_pixel_size(data: u32) -> i32 {
    let value = dimension_to_px(data);
    let res = if value >= 0.0 {
        (value + 0.5) as i32
    } else {
        (value - 0.5) as i32
    };
    if res != 0 {
        res
    } else if value == 0.0 {
        0
    } else if value > 0.0 {
        1
    } else {
        -1
    }
}

enum RawArg {
    MethodType(String),
    MethodHandle(u32),
    String(String),
    Int(i64),
}

struct RawCallSite {
    handle: MethodHandleItem,
    name: String,
    proto: String,
    extra: Vec<RawArg>,
}

fn raw_uleb(d: &[u8], mut o: usize) -> (u32, usize) {
    let mut v = 0u32;
    let mut shift = 0;
    loop {
        let b = d[o];
        o += 1;
        v |= ((b & 0x7f) as u32) << shift;
        if b < 0x80 {
            return (v, o);
        }
        shift += 7;
    }
}

fn raw_read_int(d: &[u8], p: &mut usize, n: usize) -> i64 {
    let mut v = 0i64;
    for i in 0..n {
        v |= (d[*p + i] as i64) << (8 * i);
    }
    *p += n;
    if n < 8 && (v & (1i64 << (8 * n - 1))) != 0 {
        v |= -1i64 << (8 * n);
    }
    v
}

fn raw_encoded_value(dex: &Dex, o: usize) -> (RawArg, usize) {
    let d = &dex.data;
    let b = d[o];
    let arg = (b >> 5) as usize;
    let t = b & 0x1f;
    let mut p = o + 1;
    let v = match t {
        0x15 => {
            let idx = raw_read_int(d, &mut p, arg + 1) as u32;
            RawArg::MethodType(dex.proto_descriptor(idx))
        }
        0x16 => {
            let idx = raw_read_int(d, &mut p, arg + 1) as u32;
            RawArg::MethodHandle(idx)
        }
        0x17 => {
            let idx = raw_read_int(d, &mut p, arg + 1) as u32;
            RawArg::String(dex.string(idx))
        }
        _ => RawArg::Int(raw_read_int(d, &mut p, arg + 1)),
    };
    (v, p)
}

fn dex_hdr_u32(data: &[u8], field: usize) -> u32 {
    let n = data.len();
    let base = if n >= 0x78 + 8 && &data[n - 8..] == b"MDXLOC41" {
        n - 8 - 0x78
    } else {
        0
    };
    let o = base + field;
    u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]])
}

fn dex_map_entry(data: &[u8], kind: u16) -> Option<(u32, u32)> {
    let map_off = dex_hdr_u32(data, 0x34) as usize;
    if map_off == 0 || map_off + 4 > data.len() {
        return None;
    }
    let n = u32::from_le_bytes([
        data[map_off],
        data[map_off + 1],
        data[map_off + 2],
        data[map_off + 3],
    ]);
    for i in 0..n as usize {
        let p = map_off + 4 + 12 * i;
        if p + 12 > data.len() {
            break;
        }
        let k = u16::from_le_bytes([data[p], data[p + 1]]);
        if k == kind {
            let size = u32::from_le_bytes([data[p + 4], data[p + 5], data[p + 6], data[p + 7]]);
            let off =
                u32::from_le_bytes([data[p + 8], data[p + 9], data[p + 10], data[p + 11]]);
            return Some((size, off));
        }
    }
    None
}

fn is_null_ref(v: &Value) -> bool {
    matches!(v, Value::Null | Value::Int(0))
}

fn ref_values_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => Rc::ptr_eq(x, y),
        (Value::Object(_), _) | (_, Value::Object(_)) => false,
        _ => is_null_ref(a) && is_null_ref(b),
    }
}

fn is_reference_value(v: &Value) -> bool {
    matches!(v, Value::Object(_) | Value::Null)
}

fn java_interfaces(name: &str) -> &'static [&'static str] {
    match name {
        "Ljava/lang/String;" => &[
            "Ljava/lang/CharSequence;",
            "Ljava/lang/Comparable;",
            "Ljava/io/Serializable;",
        ],
        "Ljava/lang/StringBuilder;" | "Ljava/lang/StringBuffer;" => &[
            "Ljava/lang/CharSequence;",
            "Ljava/lang/Appendable;",
            "Ljava/io/Serializable;",
        ],
        "Ljava/lang/Byte;" | "Ljava/lang/Short;" | "Ljava/lang/Integer;"
        | "Ljava/lang/Long;" | "Ljava/lang/Float;" | "Ljava/lang/Double;"
        | "Ljava/lang/Character;" | "Ljava/lang/Boolean;" | "Ljava/lang/Enum;" => {
            &["Ljava/lang/Comparable;", "Ljava/io/Serializable;"]
        }
        "Ljava/lang/Number;" | "Ljava/lang/Throwable;" => &["Ljava/io/Serializable;"],
        "Ljava/util/List;" | "Ljava/util/Set;" | "Ljava/util/Queue;" => {
            &["Ljava/util/Collection;"]
        }
        "Ljava/util/Collection;" => &["Ljava/lang/Iterable;"],
        "Ljava/util/Deque;" => &["Ljava/util/Queue;"],
        "Ljava/util/SortedSet;" => &["Ljava/util/Set;"],
        "Ljava/util/NavigableSet;" => &["Ljava/util/SortedSet;"],
        "Ljava/util/SortedMap;" => &["Ljava/util/Map;"],
        "Ljava/util/NavigableMap;" => &["Ljava/util/SortedMap;"],
        "Ljava/util/ArrayList;" | "Ljava/util/LinkedList;" => &[
            "Ljava/util/List;",
            "Ljava/lang/Cloneable;",
            "Ljava/io/Serializable;",
        ],
        "Ljava/util/HashSet;" | "Ljava/util/LinkedHashSet;" => &[
            "Ljava/util/Set;",
            "Ljava/lang/Cloneable;",
            "Ljava/io/Serializable;",
        ],
        "Ljava/util/HashMap;" | "Ljava/util/LinkedHashMap;" => &[
            "Ljava/util/Map;",
            "Ljava/lang/Cloneable;",
            "Ljava/io/Serializable;",
        ],
        "Ljava/util/TreeSet;" => &[
            "Ljava/util/NavigableSet;",
            "Ljava/lang/Cloneable;",
            "Ljava/io/Serializable;",
        ],
        "Ljava/util/TreeMap;" => &[
            "Ljava/util/NavigableMap;",
            "Ljava/lang/Cloneable;",
            "Ljava/io/Serializable;",
        ],
        "Ljava/util/RandomAccess;" => &[],
        _ => &[],
    }
}

fn java_super(name: &str) -> Option<&'static str> {
    match name {
        "Ljava/lang/IllegalArgumentException;"
        | "Ljava/lang/IllegalStateException;"
        | "Ljava/lang/NullPointerException;"
        | "Ljava/lang/ArithmeticException;"
        | "Ljava/lang/IndexOutOfBoundsException;"
        | "Ljava/lang/ClassCastException;"
        | "Ljava/lang/ArrayStoreException;"
        | "Ljava/lang/UnsupportedOperationException;" => Some("Ljava/lang/RuntimeException;"),
        "Ljava/lang/Byte;" | "Ljava/lang/Short;" | "Ljava/lang/Integer;" | "Ljava/lang/Long;"
        | "Ljava/lang/Float;" | "Ljava/lang/Double;" => Some("Ljava/lang/Number;"),
        "Ljava/util/ArrayList;" | "Ljava/util/LinkedList;" => Some("Ljava/lang/Object;"),
        "Ljava/lang/NumberFormatException;" => Some("Ljava/lang/IllegalArgumentException;"),
        "Landroid/content/res/Resources$NotFoundException;" => {
            Some("Ljava/lang/RuntimeException;")
        }
        "Ljava/lang/ArrayIndexOutOfBoundsException;"
        | "Ljava/lang/StringIndexOutOfBoundsException;" => {
            Some("Ljava/lang/IndexOutOfBoundsException;")
        }
        "Ljava/lang/ClassNotFoundException;" | "Ljava/lang/ReflectiveOperationException;" => {
            Some("Ljava/lang/Exception;")
        }
        "Ljava/lang/NoSuchMethodException;"
        | "Ljava/lang/NoSuchFieldException;"
        | "Ljava/lang/IllegalAccessException;"
        | "Ljava/lang/InstantiationException;"
        | "Ljava/lang/InvocationTargetException;" => {
            Some("Ljava/lang/ReflectiveOperationException;")
        }
        "Ljava/lang/RuntimeException;" => Some("Ljava/lang/Exception;"),
        "Ljava/lang/Error;" => Some("Ljava/lang/Throwable;"),
        "Ljava/lang/Exception;" => Some("Ljava/lang/Throwable;"),
        "Ljava/lang/Throwable;" => Some(JAVA_LANG_OBJECT),
        _ => None,
    }
}

struct Frame {
    dex_idx: usize,
    method_key: String,
    code: CodeItem,
    regs: Vec<Value>,
    pc: usize,
    last_result: Option<Value>,
    pending_exception: Option<Value>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum ThreadStatus {
    Runnable,
    Sleeping(u64),
    Joining(usize),
    WaitingMonitor(usize),
    WaitingObject(usize, Option<u64>),
    Dead,
}

struct ThreadState {
    frames: Vec<Frame>,
    status: ThreadStatus,
    thread_obj: Option<Value>,
    uncaught: Option<Fault>,
    name: String,
    ret: Option<Value>,
    wait_return: Option<usize>,
}

impl ThreadState {
    fn new(name: &str) -> Self {
        ThreadState {
            frames: Vec::new(),
            status: ThreadStatus::Runnable,
            thread_obj: None,
            uncaught: None,
            name: name.to_string(),
            ret: None,
            wait_return: None,
        }
    }
}

enum Step {
    Next,
    Yield,
    Return(Option<Value>),
}

enum InvokeOutcome {
    Done(Option<Value>),
    Call(usize, u32, u32),
    CallArgs(usize, u32, u32, Vec<Value>),
    YieldAdvance,
    YieldSame,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub class_hits: u64,
    pub class_misses: u64,
    pub method_hits: u64,
    pub method_misses: u64,
    pub field_hits: u64,
    pub field_misses: u64,
}

type ClassCacheEntry = Option<(usize, crate::dex::ClassInfo)>;
type MethodCacheKey = (String, String, String);
type MethodCacheEntry = Option<(usize, u32, u32, String)>;
type FieldCacheKey = (String, String, String, bool);

#[derive(Clone, Debug)]
enum M7PrefOp {
    PutString(String, Option<String>),
    PutInt(String, i32),
    PutLong(String, i64),
    PutFloat(String, f32),
    PutBoolean(String, bool),
    Remove(String),
    Clear,
}

#[derive(Clone)]
struct M7Editor {
    package: String,
    name: String,
    ops: Vec<M7PrefOp>,
}

#[derive(Default)]
struct M7Host {
    controller: Option<crate::permissions::PermissionController>,
    manifest: Option<crate::permissions::ManifestPermissions>,
    declared_override: Option<crate::permissions::ManifestPermissions>,
    request_codes: HashMap<i32, u64>,
    pending_receivers: HashMap<i32, Value>,
    permission_results: HashMap<i32, Vec<(String, i32)>>,
    notifications: HashMap<String, crate::permissions::NotificationManager>,
    prefs: HashMap<(String, String), crate::storage::SharedPreferences>,
    pref_listeners: HashMap<(String, String), Vec<Value>>,
    pref_objects: HashMap<(String, String), Value>,
    editors: HashMap<usize, M7Editor>,
    data_dir: Option<PathBuf>,
    json: HashMap<usize, crate::storage::JsonValue>,
    clipboard: Option<String>,
}

pub struct Vm<'w> {
    dexs: Vec<Dex>,
    out: &'w mut dyn Write,
    statics: HashMap<String, Value>,
    initialized: HashSet<String>,
    interned: HashMap<String, Weak<RefCell<Object>>>,
    threads: Vec<Option<ThreadState>>,
    thread_objects: HashMap<usize, usize>,
    roots: Vec<Value>,
    steps: u64,
    max_steps: u64,
    apk: Option<Apk>,
    resources: Option<Resources>,
    manifest: Option<Manifest>,
    platform_services: Option<AndroidServices>,
    jni_libs: Vec<(String, crate::jni::HostLibrary)>,
    jni_registry: crate::jni::NativeRegistry,
    jni_load_error: Option<String>,
    #[cfg(feature = "m8-native")]
    m8_bridge: Option<crate::m8_bridge::M8VmBridge>,
    class_cache: RefCell<HashMap<String, ClassCacheEntry>>,
    method_cache: RefCell<HashMap<MethodCacheKey, MethodCacheEntry>>,
    field_cache: RefCell<HashMap<FieldCacheKey, (String, String)>>,
    class_hits: Cell<u64>,
    class_misses: Cell<u64>,
    method_hits: Cell<u64>,
    method_misses: Cell<u64>,
    field_hits: Cell<u64>,
    field_misses: Cell<u64>,
    m7: M7Host,
    pending_launch: Option<Value>,
}

impl<'w> Vm<'w> {
    pub fn new(dexs: Vec<Dex>, out: &'w mut dyn Write) -> Self {
        Vm {
            dexs,
            out,
            statics: HashMap::new(),
            initialized: HashSet::new(),
            interned: HashMap::new(),
            threads: Vec::new(),
            thread_objects: HashMap::new(),
            roots: Vec::new(),
            steps: 0,
            max_steps: 50_000_000,
            apk: None,
            resources: None,
            manifest: None,
            platform_services: if env_flag(PLATFORM_SERVICES_ENV) {
                Some(AndroidServices::new())
            } else {
                None
            },
            jni_libs: Vec::new(),
            jni_registry: crate::jni::new_native_registry(),
            jni_load_error: None,
            #[cfg(feature = "m8-native")]
            m8_bridge: None,
            class_cache: RefCell::new(HashMap::new()),
            method_cache: RefCell::new(HashMap::new()),
            field_cache: RefCell::new(HashMap::new()),
            class_hits: Cell::new(0),
            class_misses: Cell::new(0),
            method_hits: Cell::new(0),
            method_misses: Cell::new(0),
            field_hits: Cell::new(0),
            field_misses: Cell::new(0),
            m7: M7Host::default(),
            pending_launch: None,
        }
    }

    pub fn cache_stats(&self) -> CacheStats {
        CacheStats {
            class_hits: self.class_hits.get(),
            class_misses: self.class_misses.get(),
            method_hits: self.method_hits.get(),
            method_misses: self.method_misses.get(),
            field_hits: self.field_hits.get(),
            field_misses: self.field_misses.get(),
        }
    }

    /// Attach the APK currently being run so native code can read its entries
    /// (layouts, resources.arsc) on demand.
    pub fn attach_apk(&mut self, apk: Apk) {
        self.apk = Some(apk);
    }

    pub fn attach_resources(&mut self, resources: Resources) {
        self.resources = Some(resources);
    }

    /// Attach the parsed manifest of the APK being run. The host-backed
    /// PackageManager/ActivityManager/Display natives answer from it; without
    /// a manifest they stay inert and the bundled Java stubs keep charge.
    pub fn attach_manifest(&mut self, manifest: Manifest) {
        self.manifest = Some(manifest);
    }

    /// True when a class descriptor is present in any loaded DEX.
    pub fn has_class(&self, desc: &str) -> bool {
        self.find_class_any(desc).is_some()
    }

    /// Pop an explicit in-app `startActivity(Intent)` recorded by the host
    /// native. Returns the target class name and the originating Intent.
    pub fn take_pending_launch(&mut self) -> Option<(String, Value)> {
        let intent = self.pending_launch.take()?;
        let Some(component) = self.explicit_intent_component(&intent) else {
            let _ = writeln!(
                self.out,
                "W/MINIDEX: pending launch intent has no explicit component"
            );
            return None;
        };
        let (_, cls) = component.split_once('/')?;
        Some((cls.to_string(), intent))
    }

    /// Formatted `Class.method(Unknown Source)` frames captured when an
    /// exception was thrown (empty when it was never thrown).
    pub fn exception_stack_frames(&self, exc: &Value) -> Vec<String> {
        let Value::Object(o) = exc else {
            return Vec::new();
        };
        let frames = {
            let ob = o.borrow();
            match ob.fields.get("stackTrace") {
                Some(Value::Object(arr)) => arr.borrow().array.clone().unwrap_or_default(),
                _ => Vec::new(),
            }
        };
        frames
            .iter()
            .map(|f| self.stack_trace_element_text(f))
            .collect()
    }

    pub fn apk(&self) -> Option<&Apk> {
        self.apk.as_ref()
    }

    pub fn resources(&self) -> Option<&Resources> {
        self.resources.as_ref()
    }

    pub fn manifest(&self) -> Option<&Manifest> {
        self.manifest.as_ref()
    }

    /// Opt in or out of real Android system-service calls (`binder_client`).
    /// Off by default; also enabled by `MINIDEX_PLATFORM_SERVICES=1`. The
    /// platform path only runs on Android or when `MINIDEX_PLATFORM_BIN` names
    /// an override directory, and any platform failure falls back to the
    /// manifest-backed service answers.
    pub fn set_platform_services(&mut self, enabled: bool) {
        self.platform_services = if enabled {
            Some(AndroidServices::new())
        } else {
            None
        };
    }

    pub fn platform_services_enabled(&self) -> bool {
        self.platform_services.is_some()
    }

    fn platform_services_active(&self) -> bool {
        self.platform_services.is_some()
            && (cfg!(target_os = "android") || std::env::var_os(PLATFORM_BIN_ENV).is_some())
    }

    pub fn run_main(&mut self, class_descriptor: &str) -> VRes<()> {
        let desc = normalize_desc(class_descriptor);
        let mut main = None;
        for (di, dex) in self.dexs.iter().enumerate() {
            if let Some(class) = dex.find_class(&desc) {
                if let Some(m) = dex.find_method_in(&class, "main", "([Ljava/lang/String;)V") {
                    main = Some((di, m.method_idx, m.code_off));
                    break;
                }
            }
        }
        let (dex_idx, midx, code_off) =
            main.ok_or_else(|| format!("no main([Ljava/lang/String;)V in {desc}"))?;
        self.init_class(&desc)?;
        let args = alloc_obj(Object {
            class: "[Ljava/lang/String;".into(),
            array: Some(Vec::new()),
            ..Default::default()
        });
        let mut th = ThreadState::new("main");
        self.push_call_frame(&mut th, dex_idx, midx, code_off, &[args])?;
        self.threads.push(Some(th));
        self.run_scheduler()
    }

    pub fn new_object(&mut self, class_desc: &str) -> VRes<Value> {
        let desc = normalize_desc(class_desc);
        self.init_class(&desc)?;
        Ok(alloc_obj(Object {
            class: desc,
            ..Default::default()
        }))
    }

    pub fn add_root(&mut self, v: &Value) {
        self.roots.push(v.clone());
    }

    pub fn call_method(
        &mut self,
        class_desc: &str,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Value>> {
        let desc = normalize_desc(class_desc);
        self.init_class(&desc)?;
        if let Some(r) = self.try_m7_host_native(&desc, name, proto, args)? {
            return Ok(r);
        }
        if let Some(r) = self.try_services_native(&desc, name, proto, args)? {
            return Ok(r);
        }
        if let Some(r) = self.try_resources_native(&desc, name, proto, args)? {
            return Ok(r);
        }
        if let Some((di, mid, code_off, _)) = self.resolve_method(&desc, name, proto) {
            let mut th = ThreadState::new("host");
            self.push_call_frame(&mut th, di, mid, code_off, args)?;
            let tid = self.threads.len();
            self.threads.push(None);
            let res = self.run_host_thread(&mut th, tid);
            self.threads[tid] = None;
            res?;
            Ok(th.ret)
        } else if let Some(r) = self.try_native(&format!("{desc}->{name}{proto}"), args)? {
            self.jni_after_system_load(&format!("{desc}->{name}{proto}"), args);
            Ok(r)
        } else if let Some(r) = self.try_jni_native(&desc, name, proto, args)? {
            Ok(r)
        } else {
            Err(format!("unresolved method: {desc}->{name}{proto}").into())
        }
    }

    fn has_live_thread(&self, except: usize) -> bool {
        self.threads.iter().enumerate().any(|(i, t)| {
            i != except
                && matches!(
                    t,
                    Some(th) if th.status != ThreadStatus::Dead && !th.frames.is_empty()
                )
        })
    }

    fn run_host_thread(&mut self, th: &mut ThreadState, tid: usize) -> VRes<()> {
        loop {
            if th.frames.is_empty() {
                break;
            }
            match self.step_one(th, tid) {
                Ok(Step::Next) => {}
                Ok(Step::Return(val)) => {
                    th.frames.pop();
                    if let Some(caller) = th.frames.last_mut() {
                        caller.last_result = val;
                        caller.pc += 3;
                    } else {
                        th.ret = val;
                    }
                }
                Ok(Step::Yield) => {
                    if th.status == ThreadStatus::Runnable {
                        continue;
                    }
                    let parked = std::mem::replace(th, ThreadState::new("host"));
                    self.threads[tid] = Some(parked);
                    let r = self.run_scheduler();
                    if let Some(restored) = self.threads[tid].take() {
                        *th = restored;
                    }
                    r?;
                    if th.frames.is_empty() {
                        break;
                    }
                    if th.status != ThreadStatus::Runnable {
                        return Err(format!(
                            "thread blocked with no runnable thread: {:?}",
                            th.status
                        )
                        .into());
                    }
                }
                Err(Fault::Exc(exc)) => {
                    if !self.unwind(th, exc.clone()) {
                        return Err(Fault::Exc(exc));
                    }
                }
                Err(e) => return Err(e),
            }
        }
        if th.uncaught.is_some() {
            return Err(th.uncaught.take().unwrap());
        }
        if self.has_live_thread(tid) {
            let done = std::mem::replace(th, ThreadState::new("host"));
            self.threads[tid] = Some(done);
            let r = self.run_scheduler();
            if let Some(restored) = self.threads[tid].take() {
                *th = restored;
            }
            r?;
        }
        Ok(())
    }

    pub fn set_string_field(&mut self, obj: &Value, name: &str, val: &str) {
        if let Value::Object(o) = obj {
            o.borrow_mut()
                .fields
                .insert(name.to_string(), string_value(val.to_string()));
        }
    }

    pub fn value_text(&self, v: &Value) -> String {
        self.as_text(v)
    }

    fn caller_param_slots(&self, frame: &Frame) -> usize {
        let key = &frame.method_key;
        let (class_desc, rest) = key.split_once("->").unwrap_or(("", key));
        let name = rest.split('(').next().unwrap_or("");
        let proto = rest.strip_prefix(name).unwrap_or("");
        let mut words = 0usize;
        if let Some(inner) = proto
            .strip_prefix('(')
            .and_then(|p| p.split(')').next())
        {
            let mut chars = inner.chars();
            while let Some(c) = chars.next() {
                match c {
                    '[' | ';' => {}
                    'J' | 'D' => words += 2,
                    'L' => {
                        for x in chars.by_ref() {
                            if x == ';' {
                                break;
                            }
                        }
                        words += 1;
                    }
                    _ => words += 1,
                }
            }
        }
        let dex = &self.dexs[frame.dex_idx];
        let is_static = dex
            .find_class(class_desc)
            .and_then(|c| dex.find_method_in(&c, name, proto))
            .map(|m| m.access_flags & 0x8 != 0)
            .unwrap_or(true);
        words + if is_static { 0 } else { 1 }
    }

    fn npe_local_name(&self, frame: &Frame, reg: usize) -> String {
        format!("<local{}>", reg + self.caller_param_slots(frame))
    }

    fn npe_invoke_message(&self, th: &ThreadState, decl_class: &str, name: &str, proto: &str) -> String {
        let sig = format!(
            "{}.{}{}",
            simple_class_name(decl_class),
            name,
            proto_simple(proto)
        );
        let mut who = "receiver".to_string();
        if let Some(fr) = th.frames.last() {
            if let Some(&w0) = fr.code.insns.get(fr.pc) {
                let op = (w0 & 0xff) as u8;
                let reg = if (0x6e..=0x72).contains(&op) {
                    fr.code
                        .insns
                        .get(fr.pc + 2)
                        .map(|w| (*w as u32 & 0xf) as usize)
                } else if (0x74..=0x78).contains(&op) {
                    fr.code.insns.get(fr.pc + 2).map(|w| *w as usize)
                } else {
                    None
                };
                if let Some(r) = reg {
                    who = self.npe_local_name(fr, r);
                }
            }
        }
        format!("Cannot invoke \"{sig}\" because \"{who}\" is null")
    }

    pub fn get_object_field(&self, obj: &Value, name: &str) -> Option<Value> {
        if let Value::Object(o) = obj {
            return o.borrow().fields.get(name).cloned();
        }
        None
    }

    pub(crate) fn make_string(&self, s: String) -> Value {
        string_value(s)
    }

    /// Allocate a Java `String` value for host-side tests and tooling.
    pub fn new_string(&self, s: &str) -> Value {
        string_value(s.to_string())
    }

    pub(crate) fn make_exception(&self, class: &str) -> Fault {
        Fault::Exc(throwable(class))
    }

    pub(crate) fn field_get(&self, obj: &Value, name: &str) -> Option<Value> {
        self.get_object_field(obj, name)
    }

    pub(crate) fn field_set(&self, obj: &Value, name: &str, v: Value) {
        if let Value::Object(o) = obj {
            o.borrow_mut().fields.insert(name.to_string(), v);
        }
    }

    pub(crate) fn int_of(&self, v: &Value) -> Option<i32> {
        match v {
            Value::Int(i) => Some(*i),
            Value::Long(l) => Some(*l as i32),
            _ => None,
        }
    }

    pub fn get_string_field(&self, obj: &Value, name: &str) -> Option<String> {
        if let Value::Object(o) = obj {
            if let Some(v) = o.borrow().fields.get(name) {
                return Some(self.as_text(v));
            }
        }
        None
    }

    fn intern_string(&mut self, s: String) -> Value {
        if let Some(weak) = self.interned.get(&s) {
            if let Some(rc) = weak.upgrade() {
                return Value::Object(rc);
            }
        }
        let v = string_value(s.clone());
        if let Value::Object(rc) = &v {
            self.interned.insert(s, Rc::downgrade(rc));
        }
        v
    }

    fn find_class_any(&self, desc: &str) -> Option<(usize, crate::dex::ClassInfo)> {
        let cached = self.class_cache.borrow().get(desc).cloned();
        if let Some(entry) = cached {
            self.class_hits.set(self.class_hits.get() + 1);
            return entry;
        }
        self.class_misses.set(self.class_misses.get() + 1);
        let mut found = None;
        for (i, dex) in self.dexs.iter().enumerate() {
            if let Some(c) = dex.find_class(desc) {
                found = Some((i, c));
                break;
            }
        }
        self.class_cache
            .borrow_mut()
            .insert(desc.to_string(), found.clone());
        found
    }

    fn find_class(&self, desc: &str) -> VRes<(usize, crate::dex::ClassInfo)> {
        self.find_class_any(desc)
            .ok_or_else(|| format!("class not found: {desc}").into())
    }

    fn init_class(&mut self, desc: &str) -> VRes<()> {
        if self.initialized.contains(desc) {
            return Ok(());
        }
        self.initialized.insert(desc.to_string());
        let (di, class) = match self.find_class_any(desc) {
            Some(x) => x,
            None => return Ok(()),
        };
        if desc != JAVA_LANG_OBJECT {
            if let Some(sup) = class.superclass.clone() {
                if sup != desc && sup != JAVA_LANG_OBJECT {
                    if let Err(e) = self.init_class(&sup) {
                        self.initialized.remove(desc);
                        return Err(e);
                    }
                }
            }
        }
        let vals = self.dexs[di].static_values(&class);
        for (i, (fid, _flags)) in class.data.static_fields.iter().enumerate() {
            let key = self.dexs[di].field_key(*fid);
            let ftype = self.dexs[di].field_type(*fid);
            let v = match vals.get(i) {
                Some(ev) => self.encoded_to_value(ev),
                None => default_for_type(&ftype),
            };
            self.statics.insert(key, v);
        }
        if let Some(cl) = self.dexs[di].find_method_in(&class, "<clinit>", "()V") {
            if cl.code_off != 0 {
                let mut ts = ThreadState::new("clinit");
                self.push_call_frame(&mut ts, di, cl.method_idx, cl.code_off, &[])?;
                if let Err(e) = self.run_thread_to_completion(&mut ts, usize::MAX) {
                    self.initialized.remove(desc);
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    fn resolve_field(
        &self,
        decl_class: &str,
        name: &str,
        ftype: &str,
        is_static: bool,
    ) -> (String, String) {
        let key = (
            decl_class.to_string(),
            name.to_string(),
            ftype.to_string(),
            is_static,
        );
        if let Some(found) = self.field_cache.borrow().get(&key) {
            self.field_hits.set(self.field_hits.get() + 1);
            return found.clone();
        }
        self.field_misses.set(self.field_misses.get() + 1);
        let result = self.resolve_field_uncached(decl_class, name, ftype, is_static);
        self.field_cache.borrow_mut().insert(key, result.clone());
        result
    }

    fn resolve_field_uncached(
        &self,
        decl_class: &str,
        name: &str,
        ftype: &str,
        is_static: bool,
    ) -> (String, String) {
        let mut cur = Some(decl_class.to_string());
        for _ in 0..64 {
            let Some(c) = cur else { break };
            let Some((di, class)) = self.find_class_any(&c) else {
                break;
            };
            let dex = &self.dexs[di];
            let list = if is_static {
                &class.data.static_fields
            } else {
                &class.data.instance_fields
            };
            let found = list
                .iter()
                .map(|(fid, _)| *fid)
                .find(|fid| dex.field_name(*fid) == name && dex.field_type(*fid) == ftype);
            if let Some(fid) = found {
                return (c, dex.field_key(fid));
            }
            cur = class.superclass;
        }
        (
            decl_class.to_string(),
            format!("{decl_class}->{name}:{ftype}"),
        )
    }

    fn resolve_static_field(
        &self,
        decl_class: &str,
        name: &str,
        ftype: &str,
    ) -> (String, String) {
        self.resolve_field(decl_class, name, ftype, true)
    }

    fn resolve_instance_field(
        &self,
        decl_class: &str,
        name: &str,
        ftype: &str,
    ) -> (String, String) {
        self.resolve_field(decl_class, name, ftype, false)
    }

    fn encoded_to_value(&self, ev: &EncodedValue) -> Value {
        match ev {
            EncodedValue::Byte(b) => Value::Int(*b as i32),
            EncodedValue::Short(s) => Value::Int(*s as i32),
            EncodedValue::Char(c) => Value::Int(*c as i32),
            EncodedValue::Int(i) => Value::Int(*i),
            EncodedValue::Long(l) => Value::Long(*l),
            EncodedValue::Float(f) => Value::Float(*f),
            EncodedValue::Double(d) => Value::Double(*d),
            EncodedValue::String(s) => string_value(s.clone()),
            EncodedValue::Null => Value::Null,
            EncodedValue::Boolean(b) => Value::Int(*b as i32),
            _ => Value::Null,
        }
    }

    fn resolve_method(
        &self,
        class_desc: &str,
        name: &str,
        proto: &str,
    ) -> Option<(usize, u32, u32, String)> {
        let key = (
            class_desc.to_string(),
            name.to_string(),
            proto.to_string(),
        );
        if let Some(found) = self.method_cache.borrow().get(&key) {
            self.method_hits.set(self.method_hits.get() + 1);
            return found.clone();
        }
        self.method_misses.set(self.method_misses.get() + 1);
        let result = self.resolve_method_uncached(class_desc, name, proto);
        self.method_cache.borrow_mut().insert(key, result.clone());
        result
    }

    fn resolve_method_uncached(
        &self,
        class_desc: &str,
        name: &str,
        proto: &str,
    ) -> Option<(usize, u32, u32, String)> {
        let mut cur = Some(class_desc.to_string());
        let mut guard = 0;
        while let Some(c) = cur {
            guard += 1;
            if guard > 64 {
                break;
            }
            let mut found = None;
            let mut next = None;
            if let Some((di, info)) = self.find_class_any(&c) {
                if let Some(m) = self.dexs[di].find_method_in(&info, name, proto) {
                    if m.code_off != 0 {
                        found = Some((di, m.method_idx, m.code_off, c.clone()));
                    }
                }
                next = info.superclass;
            }
            if found.is_some() {
                return found;
            }
            cur = next;
        }
        let mut cur = Some(class_desc.to_string());
        let mut guard = 0;
        while let Some(c) = cur {
            guard += 1;
            if guard > 64 {
                break;
            }
            let mut seen = Vec::new();
            for iface in self.class_interfaces(&c) {
                if let Some(found) = self.resolve_interface_method(&iface, name, proto, &mut seen, 0)
                {
                    return Some(found);
                }
            }
            cur = self.super_of(&c);
        }
        None
    }

    fn resolve_interface_method(
        &self,
        iface: &str,
        name: &str,
        proto: &str,
        seen: &mut Vec<String>,
        depth: usize,
    ) -> Option<(usize, u32, u32, String)> {
        if depth > 64 || seen.iter().any(|s| s == iface) {
            return None;
        }
        seen.push(iface.to_string());
        if let Some((di, info)) = self.find_class_any(iface) {
            if let Some(m) = self.dexs[di].find_method_in(&info, name, proto) {
                if m.code_off != 0 {
                    return Some((di, m.method_idx, m.code_off, iface.to_string()));
                }
            }
        }
        for sup in self.class_interfaces(iface) {
            if let Some(found) = self.resolve_interface_method(&sup, name, proto, seen, depth + 1) {
                return Some(found);
            }
        }
        None
    }

    fn class_interfaces(&self, desc: &str) -> Vec<String> {
        for dex in &self.dexs {
            let d = &dex.data;
            if d.len() < 0x70 {
                continue;
            }
            let local_hdr = if d.len() >= 0x80 && &d[d.len() - 8..] == b"MDXLOC41" {
                d.len() - 0x80
            } else {
                0
            };
            let r32 = |o: usize| -> u32 {
                if o + 4 <= d.len() {
                    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
                } else {
                    0
                }
            };
            let r16 = |o: usize| -> u16 {
                if o + 2 <= d.len() {
                    u16::from_le_bytes([d[o], d[o + 1]])
                } else {
                    0
                }
            };
            let defs_off = r32(local_hdr + 0x64) as usize;
            let base = if local_hdr != 0 {
                r32(0x64).saturating_sub(defs_off as u32) as usize
            } else {
                0
            };
            for i in 0..dex.class_def_count() as usize {
                let o = defs_off + 32 * i;
                let class_idx = r32(o);
                if dex.type_name(class_idx) != desc {
                    continue;
                }
                let mut io = r32(o + 12) as usize;
                if io == 0 {
                    return Vec::new();
                }
                if base != 0 && io >= base {
                    io -= base;
                }
                let count = r32(io) as usize;
                let mut out = Vec::with_capacity(count);
                for j in 0..count {
                    let t = r16(io + 4 + 2 * j) as u32;
                    out.push(dex.type_name(t));
                }
                return out;
            }
        }
        Vec::new()
    }

    fn super_of(&self, class: &str) -> Option<String> {
        match self.find_class_any(class) {
            Some((_, c)) => c.superclass,
            None => java_super(class).map(|s| s.to_string()),
        }
    }

    fn is_assignable(&self, sub: &str, sup: &str) -> bool {
        if sub == sup || sup == JAVA_LANG_OBJECT {
            return true;
        }
        if let (Some(a), Some(b)) = (sub.strip_prefix('['), sup.strip_prefix('[')) {
            if a.starts_with('[') || b.starts_with('[') {
                if !(a.starts_with('[') && b.starts_with('[')) {
                    return false;
                }
                return self.is_assignable(a, b);
            }
            if a.starts_with('L') && b.starts_with('L') {
                return self.is_assignable(a, b);
            }
            return a == b;
        }
        if sub.starts_with('[') {
            if sup == "Ljava/lang/Cloneable;" || sup == "Ljava/io/Serializable;" {
                return true;
            }
            return false;
        }
        if sup.starts_with('[') {
            return false;
        }
        let mut seen = Vec::new();
        self.is_assignable_seen(sub, sup, &mut seen, 0)
    }

    fn is_assignable_seen(
        &self,
        sub: &str,
        sup: &str,
        seen: &mut Vec<String>,
        depth: usize,
    ) -> bool {
        if sub == sup || sup == JAVA_LANG_OBJECT {
            return true;
        }
        if depth > 64 || seen.iter().any(|s| s == sub) {
            return false;
        }
        seen.push(sub.to_string());
        if let Some(n) = self.super_of(sub) {
            if self.is_assignable_seen(&n, sup, seen, depth + 1) {
                return true;
            }
        }
        for iface in self.class_interfaces(sub) {
            if self.is_assignable_seen(&iface, sup, seen, depth + 1) {
                return true;
            }
        }
        for iface in java_interfaces(sub) {
            if self.is_assignable_seen(iface, sup, seen, depth + 1) {
                return true;
            }
        }
        false
    }

    pub(crate) fn reflect_class_exists(&self, desc: &str) -> bool {
        self.find_class_any(desc).is_some()
    }

    pub(crate) fn reflect_superclass(&self, desc: &str) -> Option<String> {
        self.find_class_any(desc).and_then(|(_, c)| c.superclass)
    }

    pub(crate) fn reflect_declared_methods(&self, desc: &str) -> Vec<ReflectMethodMeta> {
        let Some((di, class)) = self.find_class_any(desc) else {
            return Vec::new();
        };
        let dex = &self.dexs[di];
        class
            .data
            .all_methods()
            .filter_map(|m| {
                let name = dex.method_name(m.method_idx);
                if name == "<init>" || name == "<clinit>" {
                    return None;
                }
                Some(ReflectMethodMeta {
                    name,
                    proto: dex.method_proto(m.method_idx),
                    is_static: (m.access_flags & 0x0008) != 0,
                })
            })
            .collect()
    }

    pub(crate) fn reflect_declared_constructors(&self, desc: &str) -> Vec<String> {
        let Some((di, class)) = self.find_class_any(desc) else {
            return Vec::new();
        };
        let dex = &self.dexs[di];
        class
            .data
            .all_methods()
            .filter(|m| dex.method_name(m.method_idx) == "<init>")
            .map(|m| dex.method_proto(m.method_idx))
            .collect()
    }

    pub(crate) fn reflect_declared_fields(&self, desc: &str) -> Vec<ReflectFieldMeta> {
        let Some((di, class)) = self.find_class_any(desc) else {
            return Vec::new();
        };
        let dex = &self.dexs[di];
        let mut out = Vec::new();
        for (fid, flags) in class.data.static_fields.iter() {
            out.push(ReflectFieldMeta {
                name: dex.field_name(*fid),
                ftype: dex.field_type(*fid),
                is_static: (*flags & 0x0008) != 0,
            });
        }
        for (fid, flags) in class.data.instance_fields.iter() {
            out.push(ReflectFieldMeta {
                name: dex.field_name(*fid),
                ftype: dex.field_type(*fid),
                is_static: (*flags & 0x0008) != 0,
            });
        }
        out
    }

    pub(crate) fn reflect_get_static(
        &mut self,
        decl: &str,
        name: &str,
        ftype: &str,
    ) -> VRes<Value> {
        let (owner, key) = self.resolve_static_field(decl, name, ftype);
        self.init_class(&owner)?;
        Ok(self
            .statics
            .get(&key)
            .cloned()
            .unwrap_or_else(|| default_for_type(ftype)))
    }

    pub(crate) fn reflect_set_static(
        &mut self,
        decl: &str,
        name: &str,
        ftype: &str,
        v: Value,
    ) -> VRes<()> {
        let (owner, key) = self.resolve_static_field(decl, name, ftype);
        self.init_class(&owner)?;
        self.statics.insert(key, v);
        Ok(())
    }

    pub(crate) fn reflect_has_method(&self, desc: &str, name: &str, proto: &str) -> bool {
        self.resolve_method(desc, name, proto).is_some()
    }

    fn find_handler(
        &self,
        dex_idx: usize,
        code: &CodeItem,
        pc: u32,
        exc: &Value,
    ) -> Option<usize> {
        for t in &code.tries {
            if pc >= t.start_pc && pc < t.end_pc {
                for (ty, addr) in &t.handlers {
                    match ty {
                        None => return Some(*addr as usize),
                        Some(tidx) => {
                            let d = self.dexs[dex_idx].type_name(*tidx);
                            if d == "Ljava/lang/Throwable;" || self.exc_matches(exc, &d) {
                                return Some(*addr as usize);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn exc_matches(&self, exc: &Value, target: &str) -> bool {
        if let Value::Object(o) = exc {
            let cls = o.borrow().class.clone();
            self.is_assignable(&cls, target)
        } else {
            false
        }
    }

    pub fn collect_garbage(&self) {
        let mut work: Vec<Rc<RefCell<Object>>> = Vec::new();
        let mut seen: HashSet<usize> = HashSet::new();
        {
            let mut push = |v: &Value,
                            work: &mut Vec<Rc<RefCell<Object>>>,
                            seen: &mut HashSet<usize>| {
                if let Value::Object(o) = v {
                    let p = Rc::as_ptr(o) as usize;
                    if seen.insert(p) {
                        work.push(o.clone());
                    }
                }
            };
            for v in self.statics.values() {
                push(v, &mut work, &mut seen);
            }
            for v in &self.roots {
                push(v, &mut work, &mut seen);
            }
            for th in self.threads.iter().flatten() {
                if let Some(v) = &th.thread_obj {
                    push(v, &mut work, &mut seen);
                }
                for f in &th.frames {
                    for v in &f.regs {
                        push(v, &mut work, &mut seen);
                    }
                    if let Some(v) = &f.last_result {
                        push(v, &mut work, &mut seen);
                    }
                    if let Some(v) = &f.pending_exception {
                        push(v, &mut work, &mut seen);
                    }
                }
            }
            while let Some(o) = work.pop() {
                let ob = o.borrow();
                for v in ob.fields.values() {
                    push(v, &mut work, &mut seen);
                }
                if let Some(arr) = &ob.array {
                    for v in arr {
                        push(v, &mut work, &mut seen);
                    }
                }
                if let Some(lam) = &ob.lambda {
                    for v in &lam.captured {
                        push(v, &mut work, &mut seen);
                    }
                }
            }
        }
        OBJECTS.with(|g| {
            let mut list = g.borrow_mut();
            let mut live = Vec::with_capacity(list.len());
            for w in list.drain(..) {
                if let Some(rc) = w.upgrade() {
                    let p = Rc::as_ptr(&rc) as usize;
                    if seen.contains(&p) {
                        live.push(w);
                    } else {
                        let mut ob = rc.borrow_mut();
                        ob.fields.clear();
                        ob.array = None;
                        ob.string = None;
                        ob.native = None;
                        ob.lambda = None;
                        ob.monitor_owner = None;
                    }
                }
            }
            *list = live;
        });
    }

    fn push_call_frame(
        &mut self,
        th: &mut ThreadState,
        dex_idx: usize,
        method_idx: u32,
        code_off: u32,
        args: &[Value],
    ) -> VRes<()> {
        let dex = &self.dexs[dex_idx];
        let code = dex
            .code(code_off)
            .ok_or_else(|| format!("missing code item for method@{}", method_idx))?;
        let key = dex.method_key(method_idx);
        let n = code.registers_size as usize;
        let ins = code.ins_size as usize;
        let mut regs = vec![Value::Int(0); n];
        for (i, a) in args.iter().enumerate() {
            if ins > 0 && i < ins {
                regs[n - ins + i] = a.clone();
            }
        }
        th.frames.push(Frame {
            dex_idx,
            method_key: key,
            code,
            regs,
            pc: 0,
            last_result: None,
            pending_exception: None,
        });
        Ok(())
    }

    fn unwind(&self, th: &mut ThreadState, exc: Value) -> bool {
        self.capture_trace(th, &exc);
        loop {
            let Some(f) = th.frames.last_mut() else {
                return false;
            };
            if let Some(hp) = self.find_handler(f.dex_idx, &f.code, f.pc as u32, &exc) {
                f.pending_exception = Some(exc);
                f.last_result = None;
                f.pc = hp;
                return true;
            }
            th.frames.pop();
        }
    }

    fn run_thread_slice(&mut self, th: &mut ThreadState, tid: usize) {
        let mut budget = 5000u32;
        while !th.frames.is_empty() && th.status == ThreadStatus::Runnable && budget > 0 {
            budget -= 1;
            match self.step_one(th, tid) {
                Ok(Step::Next) => {}
                Ok(Step::Yield) => break,
                Ok(Step::Return(val)) => {
                    th.frames.pop();
                    if let Some(caller) = th.frames.last_mut() {
                        caller.last_result = val;
                        caller.pc += 3;
                    } else {
                        th.ret = val;
                    }
                }
                Err(Fault::Exc(exc)) => {
                    if !self.unwind(th, exc.clone()) {
                        th.uncaught = Some(Fault::Exc(exc));
                        th.status = ThreadStatus::Dead;
                        th.frames.clear();
                        break;
                    }
                }
                Err(e) => {
                    th.uncaught = Some(e);
                    th.status = ThreadStatus::Dead;
                    th.frames.clear();
                    break;
                }
            }
        }
        if th.frames.is_empty() && th.status != ThreadStatus::Dead {
            th.status = ThreadStatus::Dead;
        }
    }

    fn run_thread_to_completion(&mut self, th: &mut ThreadState, tid: usize) -> VRes<()> {
        loop {
            if th.frames.is_empty() {
                return Ok(());
            }
            match self.step_one(th, tid) {
                Ok(Step::Next) => {}
                Ok(Step::Yield) => {
                    if th.status != ThreadStatus::Runnable {
                        return Err(format!(
                            "thread blocked with no scheduler: {:?}",
                            th.status
                        )
                        .into());
                    }
                }
                Ok(Step::Return(val)) => {
                    th.frames.pop();
                    if let Some(caller) = th.frames.last_mut() {
                        caller.last_result = val;
                        caller.pc += 3;
                    } else {
                        th.ret = val;
                    }
                }
                Err(Fault::Exc(exc)) => {
                    if !self.unwind(th, exc.clone()) {
                        return Err(Fault::Exc(exc));
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn run_scheduler(&mut self) -> VRes<()> {
        loop {
            for st in self.threads.iter_mut().flatten() {
                match st.status {
                    ThreadStatus::Sleeping(n) => {
                        st.status = if n <= 1 {
                            ThreadStatus::Runnable
                        } else {
                            ThreadStatus::Sleeping(n - 1)
                        };
                    }
                    ThreadStatus::WaitingObject(ptr, Some(n)) => {
                        if n <= 1 {
                            st.wait_return = Some(ptr);
                            st.status = ThreadStatus::Runnable;
                        } else {
                            st.status = ThreadStatus::WaitingObject(ptr, Some(n - 1));
                        }
                    }
                    _ => {}
                }
            }
            let mut ran = false;
            let count = self.threads.len();
            for tid in 0..count {
                let should_run = matches!(
                    self.threads.get(tid).and_then(|t| t.as_ref()),
                    Some(t) if t.status == ThreadStatus::Runnable && !t.frames.is_empty()
                );
                if !should_run {
                    continue;
                }
                ran = true;
                let mut th = self.threads[tid].take().unwrap();
                self.run_thread_slice(&mut th, tid);
                self.threads[tid] = Some(th);
            }
            let dead: HashSet<usize> = self
                .threads
                .iter()
                .enumerate()
                .filter_map(|(i, t)| match t {
                    Some(th) if th.status == ThreadStatus::Dead => Some(i),
                    _ => None,
                })
                .collect();
            for st in self.threads.iter_mut().flatten() {
                if let ThreadStatus::Joining(t) = st.status {
                    if dead.contains(&t) {
                        st.status = ThreadStatus::Runnable;
                    }
                }
            }
            self.collect_garbage();
            let alive = self
                .threads
                .iter()
                .flatten()
                .any(|t| !t.frames.is_empty());
            if !alive {
                break;
            }
            if !ran {
                let sleeping = self.threads.iter().flatten().any(|t| {
                    matches!(
                        t.status,
                        ThreadStatus::Sleeping(_) | ThreadStatus::WaitingObject(_, Some(_))
                    )
                });
                if !sleeping {
                    break;
                }
            }
        }
        if let Some(Some(main)) = self.threads.get_mut(0) {
            if let Some(f) = main.uncaught.take() {
                return Err(f);
            }
        }
        Ok(())
    }

    fn step_one(&mut self, th: &mut ThreadState, tid: usize) -> VRes<Step> {
        let (w0, op) = {
            let f = th.frames.last().ok_or_else(|| "no frame".to_string())?;
            let w = *f
                .code
                .insns
                .get(f.pc)
                .ok_or_else(|| format!("{}: pc {} out of bounds", f.method_key, f.pc))?
                as u32;
            (w, (w & 0xff) as u8)
        };
        self.steps += 1;
        if self.steps > self.max_steps {
            return Err("step limit exceeded".into());
        }
        match op {
            0x0e => Ok(Step::Return(None)),
            0x0f | 0x10 | 0x11 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let v = th.frames.last().unwrap().regs[a].clone();
                Ok(Step::Return(Some(v)))
            }
            0x27 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let exc = th.frames.last().unwrap().regs[a].clone();
                match exc {
                    Value::Object(_) => Err(Fault::Exc(exc)),
                    Value::Null | Value::Int(0) => {
                        Err(Fault::Exc(throwable("Ljava/lang/NullPointerException;")))
                    }
                    other => Err(format!("throw on non-reference {}", value_desc(&other)).into()),
                }
            }
            0x1d => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let obj = match &th.frames.last().unwrap().regs[a] {
                    Value::Object(o) => o.clone(),
                    _ => return Err("monitor-enter on non-object".into()),
                };
                let ptr = Rc::as_ptr(&obj) as usize;
                let free = {
                    let b = obj.borrow();
                    b.monitor_owner.is_none() || b.monitor_owner == Some(tid)
                };
                if free {
                    obj.borrow_mut().monitor_owner = Some(tid);
                    th.frames.last_mut().unwrap().pc += 1;
                    Ok(Step::Next)
                } else {
                    th.status = ThreadStatus::WaitingMonitor(ptr);
                    Ok(Step::Yield)
                }
            }
            0x1e => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let obj = match &th.frames.last().unwrap().regs[a] {
                    Value::Object(o) => o.clone(),
                    _ => return Err("monitor-exit on non-object".into()),
                };
                let ptr = Rc::as_ptr(&obj) as usize;
                obj.borrow_mut().monitor_owner = None;
                self.wake_monitor_waiters(ptr);
                th.frames.last_mut().unwrap().pc += 1;
                Ok(Step::Next)
            }
            0x6e..=0x72 => {
                let kind = op - 0x6e;
                let count = ((w0 >> 12) & 0xf) as usize;
                let g = ((w0 >> 8) & 0xf) as usize;
                let mid = unit_at(th, 1)?;
                let w2 = unit_at(th, 2)?;
                let c = (w2 & 0xf) as usize;
                let d = ((w2 >> 4) & 0xf) as usize;
                let e = ((w2 >> 8) & 0xf) as usize;
                let f = ((w2 >> 12) & 0xf) as usize;
                let list = [c, d, e, f, g];
                let mut argv = Vec::with_capacity(count);
                {
                    let fr = th.frames.last().unwrap();
                    for &r in list.iter().take(count) {
                        argv.push(fr.regs[r].clone());
                    }
                }
                let caller_dex = th.frames.last().unwrap().dex_idx;
                let outcome =
                    self.invoke_dispatch(th, tid, caller_dex, mid, kind, &argv)?;
                self.apply_invoke(th, outcome, &argv, tid)
            }
            0x74..=0x78 => {
                let kind = op - 0x74;
                let count = ((w0 >> 8) & 0xff) as usize;
                let mid = unit_at(th, 1)?;
                let first = unit_at(th, 2)? as usize;
                let mut argv = Vec::with_capacity(count);
                {
                    let fr = th.frames.last().unwrap();
                    for i in 0..count {
                        argv.push(fr.regs[first + i].clone());
                    }
                }
                let caller_dex = th.frames.last().unwrap().dex_idx;
                let outcome =
                    self.invoke_dispatch(th, tid, caller_dex, mid, kind, &argv)?;
                self.apply_invoke(th, outcome, &argv, tid)
            }
            0xfc | 0xfd => {
                let (cs_idx, argv) = if op == 0xfc {
                    let count = ((w0 >> 12) & 0xf) as usize;
                    let g = ((w0 >> 8) & 0xf) as usize;
                    let idx = unit_at(th, 1)?;
                    let w2 = unit_at(th, 2)?;
                    let c = (w2 & 0xf) as usize;
                    let d = ((w2 >> 4) & 0xf) as usize;
                    let e = ((w2 >> 8) & 0xf) as usize;
                    let f = ((w2 >> 12) & 0xf) as usize;
                    let list = [c, d, e, f, g];
                    let fr = th.frames.last().unwrap();
                    let mut argv = Vec::with_capacity(count);
                    for &r in list.iter().take(count) {
                        argv.push(fr.regs[r].clone());
                    }
                    (idx, argv)
                } else {
                    let count = ((w0 >> 8) & 0xff) as usize;
                    let idx = unit_at(th, 1)?;
                    let first = unit_at(th, 2)? as usize;
                    let fr = th.frames.last().unwrap();
                    let mut argv = Vec::with_capacity(count);
                    for i in 0..count {
                        argv.push(fr.regs[first + i].clone());
                    }
                    (idx, argv)
                };
                let caller_dex = th.frames.last().unwrap().dex_idx;
                let res = self.invoke_custom(caller_dex, cs_idx, &argv)?;
                let fr = th.frames.last_mut().unwrap();
                fr.last_result = res;
                fr.pc += 3;
                Ok(Step::Next)
            }
            _ => {
                let frame = th.frames.last_mut().unwrap();
                self.exec_simple(frame)?;
                Ok(Step::Next)
            }
        }
    }

    fn exec_simple(&mut self, frame: &mut Frame) -> VRes<()> {
        let method_key = frame.method_key.clone();
        macro_rules! unit {
            ($i:expr) => {{
                *frame
                    .code
                    .insns
                    .get(frame.pc + $i)
                    .ok_or_else(|| format!("{method_key}: pc {} out of bounds", frame.pc))?
                    as u32
            }};
        }
        let w0 = unit!(0);
        let op = (w0 & 0xff) as u8;
        match op {
            0x00 => frame.pc += 1,
            0x01 | 0x04 | 0x07 => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                frame.regs[a] = frame.regs[b].clone();
                frame.pc += 1;
            }
            0x02 | 0x05 | 0x08 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let b = unit!(1) as usize;
                frame.regs[a] = frame.regs[b].clone();
                frame.pc += 2;
            }
            0x03 | 0x06 | 0x09 => {
                let a = unit!(1) as usize;
                let b = unit!(2) as usize;
                frame.regs[a] = frame.regs[b].clone();
                frame.pc += 3;
            }
            0x0a | 0x0b | 0x0c => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let fallback = if op == 0x0c { Value::Null } else { Value::Int(0) };
                frame.regs[a] = frame.last_result.take().unwrap_or(fallback);
                frame.pc += 1;
            }
            0x0d => {
                let a = ((w0 >> 8) & 0xff) as usize;
                frame.regs[a] = frame.pending_exception.take().unwrap_or(Value::Null);
                frame.pc += 1;
            }
            0x12 => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let lit = sign_extend((w0 >> 12) & 0xf, 4);
                frame.regs[a] = Value::Int(lit);
                frame.pc += 1;
            }
            0x13 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                frame.regs[a] = Value::Int(unit!(1) as i16 as i32);
                frame.pc += 2;
            }
            0x14 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let lit = (unit!(1) | (unit!(2) << 16)) as i32;
                frame.regs[a] = Value::Int(lit);
                frame.pc += 3;
            }
            0x15 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                frame.regs[a] = Value::Int((unit!(1) as i32) << 16);
                frame.pc += 2;
            }
            0x16 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                frame.regs[a] = Value::Long(unit!(1) as i16 as i64);
                frame.pc += 2;
            }
            0x17 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let lit = (unit!(1) | (unit!(2) << 16)) as i32 as i64;
                frame.regs[a] = Value::Long(lit);
                frame.pc += 3;
            }
            0x18 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let lo = unit!(1) as u64 | (unit!(2) as u64) << 16;
                let hi = unit!(3) as u64 | (unit!(4) as u64) << 16;
                frame.regs[a] = Value::Long((lo | hi << 32) as i64);
                frame.pc += 5;
            }
            0x19 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                frame.regs[a] = Value::Long((unit!(1) as u64 as i64) << 48);
                frame.pc += 2;
            }
            0x1a => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let s = self.dexs[frame.dex_idx].string(unit!(1));
                frame.regs[a] = self.intern_string(s);
                frame.pc += 2;
            }
            0x1b => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let idx = unit!(1) | (unit!(2) << 16);
                let s = self.dexs[frame.dex_idx].string(idx);
                frame.regs[a] = self.intern_string(s);
                frame.pc += 3;
            }
            0x1c => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let desc = self.dexs[frame.dex_idx].type_name(unit!(1));
                frame.regs[a] = alloc_obj(Object {
                    class: "Ljava/lang/Class;".into(),
                    string: Some(desc),
                    ..Default::default()
                });
                frame.pc += 2;
            }
            0x1f => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let want = self.dexs[frame.dex_idx].type_name(unit!(1));
                let ok = match &frame.regs[a] {
                    Value::Object(o) => {
                        let cls = o.borrow().class.clone();
                        self.is_assignable(&cls, &want)
                    }
                    Value::Null => true,
                    _ => true,
                };
                if !ok {
                    return Err(Fault::Exc(throwable("Ljava/lang/ClassCastException;")));
                }
                frame.pc += 2;
            }
            0x20 => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                let want = self.dexs[frame.dex_idx].type_name(unit!(1));
                let hit = match &frame.regs[b] {
                    Value::Object(o) => {
                        let cls = o.borrow().class.clone();
                        self.is_assignable(&cls, &want)
                    }
                    _ => false,
                };
                frame.regs[a] = Value::Int(hit as i32);
                frame.pc += 2;
            }
            0x21 => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                let len = match &frame.regs[b] {
                    Value::Object(o) => o
                        .borrow()
                        .array
                        .as_ref()
                        .map(|v| v.len() as i32)
                        .ok_or_else(|| "array-length on non-array".to_string())?,
                    Value::Null | Value::Int(0) => {
                        let msg = format!(
                            "Cannot read the array length because \"{}\" is null",
                            self.npe_local_name(frame, b)
                        );
                        return Err(Fault::Exc(throwable_with(
                            "Ljava/lang/NullPointerException;",
                            &msg,
                        )));
                    }
                    _ => return Err("array-length on non-object".into()),
                };
                frame.regs[a] = Value::Int(len);
                frame.pc += 1;
            }
            0x22 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let desc = self.dexs[frame.dex_idx].type_name(unit!(1));
                self.init_class(&desc)?;
                frame.regs[a] = object_value(&desc);
                frame.pc += 2;
            }
            0x23 => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                let desc = self.dexs[frame.dex_idx].type_name(unit!(1));
                let count = frame.regs[b].as_int()?;
                if count < 0 {
                    return Err("new-array with negative length".into());
                }
                let default = default_for_type(&desc[1..]);
                frame.regs[a] = alloc_obj(Object {
                    class: desc,
                    array: Some(vec![default; count as usize]),
                    ..Default::default()
                });
                frame.pc += 2;
            }
            0x24 | 0x25 => {
                let (type_idx, argv) = if op == 0x24 {
                    let count = ((w0 >> 12) & 0xf) as usize;
                    let g = ((w0 >> 8) & 0xf) as usize;
                    let tidx = unit!(1) as u32;
                    let w2 = unit!(2);
                    let c = (w2 & 0xf) as usize;
                    let d = ((w2 >> 4) & 0xf) as usize;
                    let e = ((w2 >> 8) & 0xf) as usize;
                    let f = ((w2 >> 12) & 0xf) as usize;
                    let list = [c, d, e, f, g];
                    let mut argv = Vec::with_capacity(count);
                    for &r in list.iter().take(count) {
                        argv.push(frame.regs[r].clone());
                    }
                    (tidx, argv)
                } else {
                    let count = ((w0 >> 8) & 0xff) as usize;
                    let tidx = unit!(1) as u32;
                    let first = unit!(2) as usize;
                    let mut argv = Vec::with_capacity(count);
                    for i in 0..count {
                        argv.push(frame.regs[first + i].clone());
                    }
                    (tidx, argv)
                };
                let desc = self.dexs[frame.dex_idx].type_name(type_idx);
                frame.last_result = Some(alloc_obj(Object {
                    class: desc,
                    array: Some(argv),
                    ..Default::default()
                }));
                frame.pc += 3;
            }
            0x26 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let off = (unit!(1) | (unit!(2) << 16)) as i32;
                let payload = (frame.pc as i32 + off) as usize;
                let insns = &frame.code.insns;
                let read = |i: usize| -> VRes<u32> {
                    insns
                        .get(i)
                        .map(|&v| v as u32)
                        .ok_or_else(|| format!("{method_key}: fill-array-data payload out of bounds").into())
                };
                if read(payload)? != 0x0300 {
                    return Err(format!("{method_key}: bad fill-array-data payload").into());
                }
                let width = read(payload + 1)? as usize;
                let count = (read(payload + 2)? | (read(payload + 3)? << 16)) as usize;
                let byte_at = |i: usize| -> VRes<u8> {
                    Ok(((read(payload + 4 + i / 2)? >> (8 * (i % 2))) & 0xff) as u8)
                };
                let desc = match &frame.regs[a] {
                    Value::Object(o) => o.borrow().class.clone(),
                    _ => return Err("fill-array-data on non-object".into()),
                };
                let mut values = Vec::with_capacity(count);
                for j in 0..count {
                    let mut raw: u64 = 0;
                    for k in 0..width {
                        raw |= (byte_at(j * width + k)? as u64) << (8 * k);
                    }
                    values.push(match (desc.as_str(), width) {
                        ("[Z", _) => Value::Int((raw != 0) as i32),
                        ("[B", _) => Value::Int(raw as i8 as i32),
                        ("[C", _) => Value::Int(raw as u16 as i32),
                        ("[S", _) => Value::Int(raw as i16 as i32),
                        ("[F", _) => Value::Float(f32::from_bits(raw as u32)),
                        ("[D", _) => Value::Double(f64::from_bits(raw)),
                        (_, 8) => Value::Long(raw as i64),
                        (_, 4) => Value::Int(raw as i32),
                        _ => Value::Int(raw as i32),
                    });
                }
                match &frame.regs[a] {
                    Value::Object(o) => {
                        let mut ob = o.borrow_mut();
                        let arr = ob.array.as_mut().ok_or("fill-array-data target not array")?;
                        if arr.len() < values.len() {
                            return Err("fill-array-data array too small".into());
                        }
                        for (i, v) in values.into_iter().enumerate() {
                            arr[i] = v;
                        }
                    }
                    _ => return Err("fill-array-data on non-object".into()),
                }
                frame.pc += 3;
            }
            0x28 => {
                let off = ((w0 >> 8) & 0xff) as u8 as i8 as i32;
                frame.pc = (frame.pc as i32 + off) as usize;
            }
            0x29 => {
                let off = unit!(1) as i16 as i32;
                frame.pc = (frame.pc as i32 + off) as usize;
            }
            0x2a => {
                let off = (unit!(1) | (unit!(2) << 16)) as i32;
                frame.pc = (frame.pc as i32 + off) as usize;
            }
            0x2b | 0x2c => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let off = (unit!(1) | (unit!(2) << 16)) as i32;
                let payload = (frame.pc as i32 + off) as usize;
                let insns = &frame.code.insns;
                let read = |i: usize| -> VRes<u32> {
                    insns
                        .get(i)
                        .map(|&v| v as u32)
                        .ok_or_else(|| format!("{method_key}: switch payload out of bounds").into())
                };
                let read_i32 = |i: usize| -> VRes<i32> { Ok((read(i)? | (read(i + 1)? << 16)) as i32) };
                let value = frame.regs[a].as_int()? as i64;
                let size = read(payload + 1)? as usize;
                let mut target = None;
                if op == 0x2b {
                    if read(payload)? != 0x0100 {
                        return Err(format!("{method_key}: bad packed-switch payload").into());
                    }
                    let first_key = read_i32(payload + 2)? as i64;
                    let idx = value - first_key;
                    if idx >= 0 && (idx as usize) < size {
                        target = Some(read_i32(payload + 4 + 2 * idx as usize)?);
                    }
                } else {
                    if read(payload)? != 0x0200 {
                        return Err(format!("{method_key}: bad sparse-switch payload").into());
                    }
                    let mut keys = Vec::with_capacity(size);
                    for i in 0..size {
                        keys.push(read_i32(payload + 2 + 2 * i)? as i64);
                    }
                    if let Ok(idx) = keys.binary_search(&value) {
                        target = Some(read_i32(payload + 2 + 2 * size + 2 * idx)?);
                    }
                }
                match target {
                    Some(t) => frame.pc = (frame.pc as i32 + t) as usize,
                    None => frame.pc += 3,
                }
            }
            0x2d..=0x31 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let b = (unit!(1) & 0xff) as usize;
                let c = ((unit!(1) >> 8) & 0xff) as usize;
                let r = if op == 0x31 {
                    let x = frame.regs[b].as_i64()?;
                    let y = frame.regs[c].as_i64()?;
                    if x > y {
                        1
                    } else if x == y {
                        0
                    } else {
                        -1
                    }
                } else if op <= 0x2e {
                    let x = as_f32(&frame.regs[b])?;
                    let y = as_f32(&frame.regs[c])?;
                    if x.is_nan() || y.is_nan() {
                        if op == 0x2d { -1 } else { 1 }
                    } else if x > y {
                        1
                    } else if x == y {
                        0
                    } else {
                        -1
                    }
                } else {
                    let x = as_f64(&frame.regs[b])?;
                    let y = as_f64(&frame.regs[c])?;
                    if x.is_nan() || y.is_nan() {
                        if op == 0x2f { -1 } else { 1 }
                    } else if x > y {
                        1
                    } else if x == y {
                        0
                    } else {
                        -1
                    }
                };
                frame.regs[a] = Value::Int(r);
                frame.pc += 2;
            }
            0x32..=0x37 => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                let lhs = &frame.regs[a];
                let rhs = &frame.regs[b];
                let take = if op == 0x32 || op == 0x33 {
                    let eq = if is_reference_value(lhs)
                        || is_reference_value(rhs)
                        || is_null_ref(lhs)
                        || is_null_ref(rhs)
                    {
                        ref_values_eq(lhs, rhs)
                    } else {
                        lhs.as_int()? == rhs.as_int()?
                    };
                    if op == 0x32 {
                        eq
                    } else {
                        !eq
                    }
                } else {
                    let x = lhs.as_int()?;
                    let y = rhs.as_int()?;
                    match op {
                        0x34 => x < y,
                        0x35 => x >= y,
                        0x36 => x > y,
                        _ => x <= y,
                    }
                };
                if take {
                    frame.pc = (frame.pc as i32 + unit!(1) as i16 as i32) as usize;
                } else {
                    frame.pc += 2;
                }
            }
            0x38..=0x3d => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let take = match &frame.regs[a] {
                    Value::Object(o) => {
                        if op == 0x38 || op == 0x39 {
                            op == 0x39
                        } else {
                            return Err(format!("if-test on object {}", o.borrow().class).into());
                        }
                    }
                    Value::Null => matches!(op, 0x38 | 0x3b | 0x3d),
                    Value::Int(x) => match op {
                        0x38 => *x == 0,
                        0x39 => *x != 0,
                        0x3a => *x < 0,
                        0x3b => *x >= 0,
                        0x3c => *x > 0,
                        _ => *x <= 0,
                    },
                    Value::Long(x) => match op {
                        0x38 => *x == 0,
                        0x39 => *x != 0,
                        0x3a => *x < 0,
                        0x3b => *x >= 0,
                        0x3c => *x > 0,
                        _ => *x <= 0,
                    },
                    other => {
                        return Err(format!("if-test on {}", value_desc(other)).into())
                    }
                };
                if take {
                    frame.pc = (frame.pc as i32 + unit!(1) as i16 as i32) as usize;
                } else {
                    frame.pc += 2;
                }
            }
            0x44..=0x51 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let b = (unit!(1) & 0xff) as usize;
                let c = ((unit!(1) >> 8) & 0xff) as usize;
                let idx = frame.regs[c].as_int()?;
                if op <= 0x4a {
                    let v = match &frame.regs[b] {
                        Value::Object(o) => {
                            let ob = o.borrow();
                            let arr = ob.array.as_ref().ok_or("aget on non-array")?;
                            if idx < 0 || idx as usize >= arr.len() {
                                return Err(Fault::Exc(throwable_with(
                                    "Ljava/lang/ArrayIndexOutOfBoundsException;",
                                    &format!("Index {idx} out of bounds for length {}", arr.len()),
                                )));
                            }
                            arr[idx as usize].clone()
                        }
                        Value::Null | Value::Int(0) => {
                            let msg = format!(
                                "Cannot load from array because \"{}\" is null",
                                self.npe_local_name(frame, b)
                            );
                            return Err(Fault::Exc(throwable_with(
                                "Ljava/lang/NullPointerException;",
                                &msg,
                            )));
                        }
                        _ => return Err("aget on non-object".into()),
                    };
                    frame.regs[a] = mask_aget(op, v);
                } else {
                    let val = mask_aget(op - 7, frame.regs[a].clone());
                    match &frame.regs[b] {
                        Value::Object(o) => {
                            let mut ob = o.borrow_mut();
                            let arr = ob.array.as_mut().ok_or("aput on non-array")?;
                            if idx < 0 || idx as usize >= arr.len() {
                                return Err(Fault::Exc(throwable_with(
                                    "Ljava/lang/ArrayIndexOutOfBoundsException;",
                                    &format!("Index {idx} out of bounds for length {}", arr.len()),
                                )));
                            }
                            arr[idx as usize] = val;
                        }
                        Value::Null | Value::Int(0) => {
                            let msg = format!(
                                "Cannot store to array because \"{}\" is null",
                                self.npe_local_name(frame, b)
                            );
                            return Err(Fault::Exc(throwable_with(
                                "Ljava/lang/NullPointerException;",
                                &msg,
                            )));
                        }
                        _ => return Err("aput on non-object".into()),
                    }
                }
                frame.pc += 2;
            }
            0x52..=0x5f => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                let fid = unit!(1);
                let (decl_class, fname, ftype) = {
                    let dex = &self.dexs[frame.dex_idx];
                    (dex.field_class(fid), dex.field_name(fid), dex.field_type(fid))
                };
                let (_owner, key) = self.resolve_instance_field(&decl_class, &fname, &ftype);
                let is_put = op >= 0x59;
                if is_put {
                    let val = frame.regs[a].clone();
                    match &frame.regs[b] {
                        Value::Object(o) => {
                            o.borrow_mut().fields.insert(key, val);
                        }
                        Value::Null | Value::Int(0) => {
                            let msg = format!(
                                "Cannot assign field \"{fname}\" because \"{}\" is null",
                                self.npe_local_name(frame, b)
                            );
                            return Err(Fault::Exc(throwable_with(
                                "Ljava/lang/NullPointerException;",
                                &msg,
                            )));
                        }
                        _ => return Err("iput on non-object".into()),
                    }
                } else {
                    let v = match &frame.regs[b] {
                        Value::Object(o) => o.borrow().fields.get(&key).cloned(),
                        Value::Null | Value::Int(0) => {
                            let msg = format!(
                                "Cannot read field \"{fname}\" because \"{}\" is null",
                                self.npe_local_name(frame, b)
                            );
                            return Err(Fault::Exc(throwable_with(
                                "Ljava/lang/NullPointerException;",
                                &msg,
                            )));
                        }
                        _ => return Err("iget on non-object".into()),
                    };
                    frame.regs[a] = v.unwrap_or_else(|| default_for_type(&ftype));
                }
                frame.pc += 2;
            }
            0x60..=0x6d => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let fid = unit!(1);
                let (decl_class, fname, ftype) = {
                    let dex = &self.dexs[frame.dex_idx];
                    (dex.field_class(fid), dex.field_name(fid), dex.field_type(fid))
                };
                let (owner, key) = self.resolve_static_field(&decl_class, &fname, &ftype);
                self.init_class(&owner)?;
                let is_put = op >= 0x67;
                if is_put {
                    self.statics.insert(key, frame.regs[a].clone());
                } else if key == "Ljava/lang/System;->out:Ljava/io/PrintStream;"
                    || key == "Ljava/lang/System;->err:Ljava/io/PrintStream;"
                {
                    frame.regs[a] = alloc_obj(Object {
                        class: "Ljava/io/PrintStream;".into(),
                        native: Some(Native::PrintStream),
                        ..Default::default()
                    });
                } else if let Some(v) = crate::natives_java::static_field(&key) {
                    frame.regs[a] = v;
                } else {
                    frame.regs[a] = self
                        .statics
                        .get(&key)
                        .cloned()
                        .unwrap_or_else(|| default_for_type(&ftype));
                }
                frame.pc += 2;
            }
            0x7b..=0x80 => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                let v = frame.regs[b].clone();
                frame.regs[a] = match op {
                    0x7b => Value::Int(v.as_int()?.wrapping_neg()),
                    0x7c => Value::Int(!v.as_int()?),
                    0x7d => Value::Long(v.as_i64()?.wrapping_neg()),
                    0x7e => Value::Long(!v.as_i64()?),
                    0x7f => Value::Float(-as_f32(&v)?),
                    _ => Value::Double(-as_f64(&v)?),
                };
                frame.pc += 1;
            }
            0x81..=0x8f => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                let v = frame.regs[b].clone();
                frame.regs[a] = match op {
                    0x81 => Value::Long(v.as_i64()?),
                    0x82 => Value::Float(v.as_int()? as f32),
                    0x83 => Value::Double(v.as_int()? as f64),
                    0x84 => Value::Int(v.as_i64()? as i32),
                    0x85 => Value::Float(v.as_i64()? as f32),
                    0x86 => Value::Double(v.as_i64()? as f64),
                    0x87 => Value::Int(as_f32(&v)? as i32),
                    0x88 => Value::Long(as_f32(&v)? as i64),
                    0x89 => Value::Double(as_f32(&v)? as f64),
                    0x8a => Value::Int(as_f64(&v)? as i32),
                    0x8b => Value::Long(as_f64(&v)? as i64),
                    0x8c => Value::Float(as_f64(&v)? as f32),
                    0x8d => Value::Int(v.as_int()? as i8 as i32),
                    0x8e => Value::Int(v.as_int()? as u16 as i32),
                    0x8f => Value::Int(v.as_int()? as i16 as i32),
                    _ => unreachable!(),
                };
                frame.pc += 1;
            }
            0x90..=0xaf => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let b = (unit!(1) & 0xff) as usize;
                let c = ((unit!(1) >> 8) & 0xff) as usize;
                frame.regs[a] = typed_binop(op, &frame.regs[b], &frame.regs[c])?;
                frame.pc += 2;
            }
            0xb0..=0xcf => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                frame.regs[a] = typed_binop(op, &frame.regs[a], &frame.regs[b])?;
                frame.pc += 1;
            }
            0xd0..=0xd7 => {
                let a = ((w0 >> 8) & 0xf) as usize;
                let b = ((w0 >> 12) & 0xf) as usize;
                let lit = unit!(1) as i16 as i32;
                let x = frame.regs[b].as_int()?;
                let kind = op - 0xd0;
                if kind == 1 {
                    frame.regs[a] = Value::Int(lit.wrapping_sub(x));
                } else {
                    let opidx = match kind {
                        0 => 0,
                        2 => 2,
                        3 => 3,
                        4 => 4,
                        5 => 5,
                        6 => 6,
                        _ => 7,
                    };
                    frame.regs[a] = int_binop(opidx, x, lit)?;
                }
                frame.pc += 2;
            }
            0xd8..=0xe2 => {
                let a = ((w0 >> 8) & 0xff) as usize;
                let b = (unit!(1) & 0xff) as usize;
                let lit = ((unit!(1) >> 8) & 0xff) as u8 as i8 as i32;
                let x = frame.regs[b].as_int()?;
                let kind = op - 0xd8;
                if kind == 1 {
                    frame.regs[a] = Value::Int(lit.wrapping_sub(x));
                } else {
                    let opidx = match kind {
                        0 => 0,
                        2 => 2,
                        3 => 3,
                        4 => 4,
                        5 => 5,
                        6 => 6,
                        7 => 7,
                        8 => 8,
                        9 => 9,
                        _ => 10,
                    };
                    frame.regs[a] = int_binop(opidx, x, lit)?;
                }
                frame.pc += 2;
            }
            _ => {
                return Err(format!(
                    "{method_key}: unimplemented opcode 0x{op:02x} at pc {}",
                    frame.pc
                )
                .into())
            }
        }
        Ok(())
    }

    fn apply_invoke(
        &mut self,
        th: &mut ThreadState,
        outcome: InvokeOutcome,
        argv: &[Value],
        _tid: usize,
    ) -> VRes<Step> {
        match outcome {
            InvokeOutcome::Done(val) => {
                let f = th.frames.last_mut().unwrap();
                f.last_result = val;
                f.pc += 3;
                Ok(Step::Next)
            }
            InvokeOutcome::Call(dex_idx, midx, codeoff) => {
                self.push_call_frame(th, dex_idx, midx, codeoff, argv)?;
                Ok(Step::Next)
            }
            InvokeOutcome::CallArgs(dex_idx, midx, codeoff, call_args) => {
                self.push_call_frame(th, dex_idx, midx, codeoff, &call_args)?;
                Ok(Step::Next)
            }
            InvokeOutcome::YieldAdvance => {
                th.frames.last_mut().unwrap().pc += 3;
                Ok(Step::Yield)
            }
            InvokeOutcome::YieldSame => Ok(Step::Yield),
        }
    }

    fn raw_call_site(&self, dex_idx: usize, idx: u32) -> Option<RawCallSite> {
        let dex = &self.dexs[dex_idx];
        let data = &dex.data;
        let (size, off) = dex_map_entry(data, 0x0007)?;
        if idx >= size {
            return None;
        }
        let o = off as usize + 4 * idx as usize;
        if o + 4 > data.len() {
            return None;
        }
        let site_off =
            u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as usize;
        let (n, mut p) = raw_uleb(data, site_off);
        let mut vals = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let (v, q) = raw_encoded_value(dex, p);
            p = q;
            vals.push(v);
        }
        let mut it = vals.into_iter();
        let handle_idx = match it.next() {
            Some(RawArg::MethodHandle(i)) => i,
            _ => return None,
        };
        let handle = dex.method_handle(handle_idx)?;
        let name = match it.next() {
            Some(RawArg::String(s)) => s,
            _ => String::new(),
        };
        let proto = match it.next() {
            Some(RawArg::MethodType(s)) => s,
            _ => String::new(),
        };
        Some(RawCallSite {
            handle,
            name,
            proto,
            extra: it.collect(),
        })
    }

    fn invoke_custom(
        &mut self,
        caller_dex: usize,
        cs_idx: u32,
        args: &[Value],
    ) -> VRes<Option<Value>> {
        let site = self
            .raw_call_site(caller_dex, cs_idx)
            .ok_or_else(|| format!("bad call site {cs_idx}"))?;
        let handle_key = self.dexs[caller_dex].method_key(site.handle.method_idx);
        if handle_key.starts_with("Ljava/lang/invoke/StringConcatFactory;->makeConcat") {
            let mut out = String::new();
            let params = proto_params(&site.proto);
            if handle_key.contains("makeConcatWithConstants") {
                let recipe = match site.extra.first() {
                    Some(RawArg::String(s)) => s.clone(),
                    _ => String::new(),
                };
                let mut arg_i = 0usize;
                let mut const_i = 1usize;
                for ch in recipe.chars() {
                    if ch == '\u{1}' {
                        if let Some(v) = args.get(arg_i) {
                            let desc = params
                                .get(arg_i)
                                .map(String::as_str)
                                .unwrap_or("Ljava/lang/Object;");
                            out.push_str(&self.concat_arg_text(v, desc));
                        }
                        arg_i += 1;
                    } else if ch == '\u{2}' {
                        if let Some(ev) = site.extra.get(const_i) {
                            let v = match ev {
                                RawArg::String(s) => string_value(s.clone()),
                                RawArg::Int(i) => Value::Int(*i as i32),
                                _ => Value::Null,
                            };
                            out.push_str(&self.object_to_string(&v));
                        }
                        const_i += 1;
                    } else {
                        out.push(ch);
                    }
                }
            } else {
                for (i, v) in args.iter().enumerate() {
                    let desc = params
                        .get(i)
                        .map(String::as_str)
                        .unwrap_or("Ljava/lang/Object;");
                    out.push_str(&self.concat_arg_text(v, desc));
                }
            }
            return Ok(Some(string_value(out)));
        }
        if handle_key.starts_with("Ljava/lang/invoke/LambdaMetafactory;->metafactory")
            || handle_key.starts_with("Ljava/lang/invoke/LambdaMetafactory;->altMetafactory")
        {
            let (sam_proto, impl_handle) = match (site.extra.first(), site.extra.get(1)) {
                (Some(RawArg::MethodType(sam)), Some(RawArg::MethodHandle(h))) => {
                    let mh = self.dexs[caller_dex]
                        .method_handle(*h)
                        .ok_or_else(|| format!("bad lambda impl handle {h}"))?;
                    (sam.clone(), mh)
                }
                _ => return Err(format!("bad LambdaMetafactory arguments: {handle_key}").into()),
            };
            let func_class = match site.proto.rsplit_once(')') {
                Some((_, r)) if !r.is_empty() => r.to_string(),
                _ => return Err("bad lambda invoked type".into()),
            };
            let obj = alloc_obj(Object {
                class: func_class.clone(),
                lambda: Some(LambdaState {
                    dex_idx: caller_dex,
                    impl_method_idx: impl_handle.method_idx,
                    impl_kind: impl_handle.kind,
                    captured: args.to_vec(),
                    sam_name: site.name.clone(),
                    sam_proto,
                    func_class,
                }),
                ..Default::default()
            });
            return Ok(Some(obj));
        }
        Err(format!("unimplemented invoke-custom bootstrap: {handle_key}").into())
    }

    fn invoke_lambda(&mut self, lam: &LambdaState, args: &[Value]) -> VRes<InvokeOutcome> {
        let call_args = if args.is_empty() { &args[..] } else { &args[1..] };
        let mut full: Vec<Value> = Vec::with_capacity(lam.captured.len() + call_args.len());
        full.extend_from_slice(&lam.captured);
        full.extend_from_slice(call_args);
        let (mclass, mname, mproto) = {
            let dex = &self.dexs[lam.dex_idx];
            (
                dex.method_class(lam.impl_method_idx),
                dex.method_name(lam.impl_method_idx),
                dex.method_proto(lam.impl_method_idx),
            )
        };
        let key = format!("{mclass}->{mname}{mproto}");
        match lam.impl_kind {
            0x04 | 0x07 => {
                self.init_class(&mclass)?;
                if let Some((cdi, tmid, code_off, _)) =
                    self.resolve_method(&mclass, &mname, &mproto)
                {
                    return Ok(InvokeOutcome::CallArgs(cdi, tmid, code_off, full));
                }
                if let Some(r) = self.try_native(&key, &full)? {
                    return Ok(InvokeOutcome::Done(r));
                }
            }
            0x05 | 0x08 => {
                let search = if lam.impl_kind == 0x08 {
                    mclass.clone()
                } else {
                    match full.first() {
                        Some(Value::Object(o)) => o.borrow().class.clone(),
                        _ => {
                            return Err(Fault::Exc(throwable("Ljava/lang/NullPointerException;")));
                        }
                    }
                };
                if let Some((cdi, tmid, code_off, declaring)) =
                    self.resolve_method(&search, &mname, &mproto)
                {
                    if declaring != mclass {
                        self.init_class(&declaring)?;
                    }
                    return Ok(InvokeOutcome::CallArgs(cdi, tmid, code_off, full));
                }
                if let Some(Value::Object(o)) = full.first() {
                    let rc = o.borrow().class.clone();
                    let mut cur = Some(rc);
                    while let Some(c) = cur {
                        let k = format!("{c}->{mname}{mproto}");
                        if let Some(r) = self.try_native(&k, &full)? {
                            return Ok(InvokeOutcome::Done(r));
                        }
                        cur = self.super_of(&c);
                    }
                }
                if let Some(r) = self.try_native(&key, &full)? {
                    return Ok(InvokeOutcome::Done(r));
                }
            }
            0x06 => {
                self.init_class(&mclass)?;
                let obj = alloc_obj(Object {
                    class: mclass.clone(),
                    ..Default::default()
                });
                full.insert(0, obj.clone());
                let ctor_key = format!("{mclass}-><init>{mproto}");
                if let Some((cdi, tmid, code_off, _)) =
                    self.resolve_method(&mclass, "<init>", &mproto)
                {
                    let mut th = ThreadState::new("ctor");
                    self.push_call_frame(&mut th, cdi, tmid, code_off, &full)?;
                    self.run_thread_to_completion(&mut th, usize::MAX)?;
                } else if self.try_native(&ctor_key, &full)?.is_none() {
                    return Err(format!("unresolved constructor ref: {ctor_key}").into());
                }
                return Ok(InvokeOutcome::Done(Some(obj)));
            }
            k => return Err(format!("unsupported lambda impl handle kind {k} for {key}").into()),
        }
        Err(format!("unresolved lambda target: {key}").into())
    }

    fn invoke_dispatch(
        &mut self,
        th: &mut ThreadState,
        tid: usize,
        caller_dex: usize,
        mid: u32,
        kind: u8,
        args: &[Value],
    ) -> VRes<InvokeOutcome> {
        let decl_class = self.dexs[caller_dex].method_class(mid);
        let name = self.dexs[caller_dex].method_name(mid);
        let proto = self.dexs[caller_dex].method_proto(mid);
        let decl_key = format!("{decl_class}->{name}{proto}");
        let is_static = kind == 3;

        if is_static {
            if let Some(r) = self.try_services_native(&decl_class, &name, &proto, args)? {
                return Ok(InvokeOutcome::Done(r));
            }
        } else {
            if let Some(r) = self.try_services_native(&decl_class, &name, &proto, args)? {
                return Ok(InvokeOutcome::Done(r));
            }
            if let Some(r) = self.try_resources_native(&decl_class, &name, &proto, args)? {
                return Ok(InvokeOutcome::Done(r));
            }
        }

        let receiver_class = if is_static {
            self.init_class(&decl_class)?;
            None
        } else {
            match args.first() {
                Some(Value::Object(o)) => Some(o.borrow().class.clone()),
                Some(Value::Null) | Some(Value::Int(0)) | None => {
                    let msg = self.npe_invoke_message(th, &decl_class, &name, &proto);
                    return Err(Fault::Exc(throwable_with(
                        "Ljava/lang/NullPointerException;",
                        &msg,
                    )));
                }
                _ => {
                    if let Some(r) = self.try_native(&decl_key, args)? {
                        return Ok(InvokeOutcome::Done(r));
                    }
                    return Err(format!("receiver is not an object for {decl_key}").into());
                }
            }
        };

        if let Some(r) = self.try_m7_host_native(&decl_class, &name, &proto, args)? {
            return Ok(InvokeOutcome::Done(r));
        }
        if let Some(outcome) = self.monitor_native(th, tid, &decl_key, args)? {
            return Ok(outcome);
        }
        if let Some(outcome) = self.thread_native(th, tid, &decl_key, args)? {
            return Ok(outcome);
        }

        if !is_static {
            if let Some(Value::Object(o)) = args.first() {
                let lam = o.borrow().lambda.clone();
                if let Some(lam) = lam {
                    if name == lam.sam_name && proto == lam.sam_proto {
                        return self.invoke_lambda(&lam, args);
                    }
                }
            }
        }

        if !is_static && name == "inflate" && is_layout_inflate_proto(&proto) {
            if let Some(rc) = &receiver_class {
                if self.is_assignable(rc, "Landroid/view/LayoutInflater;") {
                    let k = format!("Landroid/view/LayoutInflater;->inflate{proto}");
                    if let Some(r) = self.try_native_android(&k, args)? {
                        return Ok(InvokeOutcome::Done(r));
                    }
                }
            }
        }

        let search_class = if kind == 0 || kind == 4 {
            receiver_class.clone().unwrap_or_else(|| decl_class.clone())
        } else {
            decl_class.clone()
        };
        if let Some((cdi, tmid, code_off, declaring)) =
            self.resolve_method(&search_class, &name, &proto)
        {
            if declaring != decl_class {
                self.init_class(&declaring)?;
            }
            return Ok(InvokeOutcome::Call(cdi, tmid, code_off));
        }

        if let Some(rc) = &receiver_class {
            let mut cur = Some(rc.clone());
            while let Some(c) = cur {
                let k = format!("{c}->{name}{proto}");
                if let Some(r) = self.try_native(&k, args)? {
                    return Ok(InvokeOutcome::Done(r));
                }
                cur = self.super_of(&c);
            }
        }
        if let Some(r) = self.try_native(&decl_key, args)? {
            self.jni_after_system_load(&decl_key, args);
            return Ok(InvokeOutcome::Done(r));
        }
        if let Some(r) = self.try_jni_native(&decl_class, &name, &proto, args)? {
            return Ok(InvokeOutcome::Done(r));
        }
        if let Some(rc) = &receiver_class {
            let mut cur = Some(rc.clone());
            while let Some(c) = cur {
                if let Some(r) = self.try_jni_native(&c, &name, &proto, args)? {
                    return Ok(InvokeOutcome::Done(r));
                }
                cur = self.super_of(&c);
            }
        }
        Err(format!("unresolved method: {decl_key}").into())
    }

    fn wake_monitor_waiters(&mut self, ptr: usize) {
        for other in self.threads.iter_mut().flatten() {
            if other.status == ThreadStatus::WaitingMonitor(ptr) {
                other.status = ThreadStatus::Runnable;
            }
        }
    }

    fn monitor_native(
        &mut self,
        th: &mut ThreadState,
        tid: usize,
        key: &str,
        args: &[Value],
    ) -> VRes<Option<InvokeOutcome>> {
        let kind = match key {
            "Ljava/lang/Object;->wait()V" => 0u8,
            "Ljava/lang/Object;->wait(J)V" => 1,
            "Ljava/lang/Object;->wait(JI)V" => 2,
            "Ljava/lang/Object;->notify()V" => 3,
            "Ljava/lang/Object;->notifyAll()V" => 4,
            _ => return Ok(None),
        };
        let obj = match args.first() {
            Some(Value::Object(o)) => o.clone(),
            _ => return Err(Fault::Exc(throwable("Ljava/lang/NullPointerException;"))),
        };
        let ptr = Rc::as_ptr(&obj) as usize;
        if kind <= 2 {
            if th.wait_return == Some(ptr) {
                let free = {
                    let b = obj.borrow();
                    b.monitor_owner.is_none() || b.monitor_owner == Some(tid)
                };
                if free {
                    obj.borrow_mut().monitor_owner = Some(tid);
                    th.wait_return = None;
                    return Ok(Some(InvokeOutcome::Done(None)));
                }
                th.status = ThreadStatus::WaitingMonitor(ptr);
                return Ok(Some(InvokeOutcome::YieldSame));
            }
            if obj.borrow().monitor_owner != Some(tid) {
                return Err(Fault::Exc(throwable(
                    "Ljava/lang/IllegalMonitorStateException;",
                )));
            }
            let ticks = match kind {
                1 | 2 => {
                    let ms = args.get(1).map(|v| v.as_i64()).transpose()?.unwrap_or(0);
                    let ns = if kind == 2 {
                        args.get(2).map(|v| v.as_int()).transpose()?.unwrap_or(0)
                    } else {
                        0
                    };
                    if ms > 0 || ns > 0 {
                        let total = ms.max(0) as u64 + if ns > 0 { 1 } else { 0 };
                        Some(total / 10 + 1)
                    } else {
                        None
                    }
                }
                _ => None,
            };
            obj.borrow_mut().monitor_owner = None;
            self.wake_monitor_waiters(ptr);
            th.status = ThreadStatus::WaitingObject(ptr, ticks);
            return Ok(Some(InvokeOutcome::YieldSame));
        }
        if obj.borrow().monitor_owner != Some(tid) {
            return Err(Fault::Exc(throwable(
                "Ljava/lang/IllegalMonitorStateException;",
            )));
        }
        for other in self.threads.iter_mut().flatten() {
            if matches!(other.status, ThreadStatus::WaitingObject(p, _) if p == ptr) {
                other.wait_return = Some(ptr);
                other.status = ThreadStatus::WaitingMonitor(ptr);
                if kind == 3 {
                    break;
                }
            }
        }
        Ok(Some(InvokeOutcome::Done(None)))
    }

    fn frame_elements(&self, th: &ThreadState) -> Vec<Value> {
        th.frames
            .iter()
            .rev()
            .map(|f| stack_trace_element_from_key(&f.method_key))
            .collect()
    }

    fn capture_trace(&self, th: &ThreadState, exc: &Value) {
        let Value::Object(o) = exc else {
            return;
        };
        if o.borrow().fields.contains_key("stackTrace") {
            return;
        }
        let arr = alloc_obj(Object {
            class: "[Ljava/lang/StackTraceElement;".into(),
            array: Some(self.frame_elements(th)),
            ..Default::default()
        });
        o.borrow_mut().fields.insert("stackTrace".into(), arr);
    }

    fn atomic_stack_trace(&self, th: &ThreadState) -> Value {
        alloc_obj(Object {
            class: "[Ljava/lang/StackTraceElement;".into(),
            array: Some(self.frame_elements(th)),
            ..Default::default()
        })
    }

    fn throwable_header(&self, v: &Value) -> String {
        match v {
            Value::Object(o) => {
                let ob = o.borrow();
                let cls = descriptor_to_canonical(&ob.class);
                let msg = ob
                    .fields
                    .get("detailMessage")
                    .map(|m| self.value_to_string(m))
                    .unwrap_or_default();
                if msg.is_empty() {
                    cls
                } else {
                    format!("{cls}: {msg}")
                }
            }
            _ => self.value_to_string(v),
        }
    }

    fn stack_trace_element_text(&self, v: &Value) -> String {
        let Value::Object(o) = v else {
            return self.value_to_string(v);
        };
        let ob = o.borrow();
        let cls = ob
            .fields
            .get("className")
            .map(|x| self.value_to_string(x))
            .unwrap_or_else(|| "<unknown>".into());
        let method = ob
            .fields
            .get("methodName")
            .map(|x| self.value_to_string(x))
            .unwrap_or_else(|| "<unknown>".into());
        let file = ob.fields.get("fileName").cloned().unwrap_or(Value::Null);
        let line = match ob.fields.get("lineNumber") {
            Some(Value::Int(i)) => *i,
            _ => -1,
        };
        let location = if matches!(file, Value::Null) {
            "Unknown Source".to_string()
        } else {
            let f = self.value_to_string(&file);
            if line >= 0 {
                format!("{f}:{line}")
            } else {
                f
            }
        };
        format!("{cls}.{method}({location})")
    }

    fn exception_trace_text(&self, exc: Option<&Value>) -> String {
        let mut text = String::new();
        let mut cur = exc.cloned();
        let mut depth = 0;
        let mut seen = Vec::new();
        while let Some(v) = cur {
            if depth > 0 {
                text.push_str("Caused by: ");
            }
            text.push_str(&self.throwable_header(&v));
            text.push('\n');
            let Value::Object(o) = &v else {
                break;
            };
            let ptr = Rc::as_ptr(o) as usize;
            if seen.contains(&ptr) {
                break;
            }
            seen.push(ptr);
            let (frames, cause) = {
                let ob = o.borrow();
                let frames = match ob.fields.get("stackTrace") {
                    Some(Value::Object(arr)) => arr.borrow().array.clone().unwrap_or_default(),
                    _ => Vec::new(),
                };
                let cause = ob
                    .fields
                    .get("cause")
                    .cloned()
                    .filter(|c| !matches!(c, Value::Null));
                (frames, cause)
            };
            for item in &frames {
                text.push_str("\tat ");
                text.push_str(&self.stack_trace_element_text(item));
                text.push('\n');
            }
            cur = cause;
            depth += 1;
            if depth > 8 {
                break;
            }
        }
        text
    }

    fn thread_native(
        &mut self,
        th: &mut ThreadState,
        tid: usize,
        key: &str,
        args: &[Value],
    ) -> VRes<Option<InvokeOutcome>> {
        if !key.starts_with("Ljava/lang/Thread;->") {
            return Ok(None);
        }
        match key {
            "Ljava/lang/Thread;->getStackTrace()[Ljava/lang/StackTraceElement;" => {
                let arr = self.atomic_stack_trace(th);
                return Ok(Some(InvokeOutcome::Done(Some(arr))));
            }
            "Ljava/lang/Thread;-><init>()V" => return Ok(Some(InvokeOutcome::Done(None))),
            "Ljava/lang/Thread;-><init>(Ljava/lang/Runnable;)V" => {
                if let (Some(Value::Object(o)), Some(target)) = (args.first(), args.get(1)) {
                    o.borrow_mut().fields.insert("target".into(), target.clone());
                }
                return Ok(Some(InvokeOutcome::Done(None)));
            }
            "Ljava/lang/Thread;-><init>(Ljava/lang/String;)V" => {
                if let (Some(Value::Object(o)), Some(name)) = (args.first(), args.get(1)) {
                    let v = string_value(self.value_to_string(name));
                    o.borrow_mut().fields.insert("name".into(), v);
                }
                return Ok(Some(InvokeOutcome::Done(None)));
            }
            "Ljava/lang/Thread;->start()V" => {
                let obj = args.first().cloned().unwrap_or(Value::Null);
                let rc = match &obj {
                    Value::Object(o) => o.clone(),
                    _ => return Err("Thread.start on non-object".into()),
                };
                let cls = rc.borrow().class.clone();
                let new_tid = self.threads.len();
                let mut new_th = ThreadState::new(&format!("Thread-{new_tid}"));
                if let Some((rdi, rmid, rcode, _)) = self.resolve_method(&cls, "run", "()V") {
                    self.push_call_frame(&mut new_th, rdi, rmid, rcode, &[obj.clone()])?;
                } else if let Some(target) = rc.borrow().fields.get("target").cloned() {
                    if let Value::Object(tob) = &target {
                        let tcls = tob.borrow().class.clone();
                        if let Some((rdi, rmid, rcode, _)) =
                            self.resolve_method(&tcls, "run", "()V")
                        {
                            self.push_call_frame(&mut new_th, rdi, rmid, rcode, &[target.clone()])?;
                        }
                    }
                }
                new_th.thread_obj = Some(obj.clone());
                self.threads.push(Some(new_th));
                self.thread_objects
                    .insert(Rc::as_ptr(&rc) as usize, new_tid);
                return Ok(Some(InvokeOutcome::Done(None)));
            }
            "Ljava/lang/Thread;->join()V" | "Ljava/lang/Thread;->join(J)V" => {
                let ptr = match args.first() {
                    Some(Value::Object(o)) => Rc::as_ptr(o) as usize,
                    _ => return Ok(Some(InvokeOutcome::Done(None))),
                };
                if let Some(&target) = self.thread_objects.get(&ptr) {
                    if target != tid {
                        let alive = self
                            .threads
                            .get(target)
                            .and_then(|x| x.as_ref())
                            .map(|t| t.status != ThreadStatus::Dead && !t.frames.is_empty())
                            .unwrap_or(false);
                        if alive {
                            th.status = ThreadStatus::Joining(target);
                            return Ok(Some(InvokeOutcome::YieldSame));
                        }
                    }
                }
                return Ok(Some(InvokeOutcome::Done(None)));
            }
            "Ljava/lang/Thread;->yield()V" => {
                return Ok(Some(InvokeOutcome::YieldAdvance));
            }
            "Ljava/lang/Thread;->sleep(J)V" | "Ljava/lang/Thread;->sleep(JI)V" => {
                let ms = args.first().map(|v| v.as_i64()).transpose()?.unwrap_or(0);
                let ticks = (ms / 10).max(0) as u64 + 1;
                th.status = ThreadStatus::Sleeping(ticks);
                return Ok(Some(InvokeOutcome::YieldAdvance));
            }
            "Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;" => {
                if th.thread_obj.is_none() {
                    let obj = alloc_obj(Object {
                        class: "Ljava/lang/Thread;".into(),
                        ..Default::default()
                    });
                    if let Value::Object(o) = &obj {
                        let name = string_value(th.name.clone());
                        o.borrow_mut().fields.insert("name".into(), name);
                    }
                    th.thread_obj = Some(obj);
                }
                return Ok(Some(InvokeOutcome::Done(th.thread_obj.clone())));
            }
            "Ljava/lang/Thread;->getName()Ljava/lang/String;" => {
                let name = match args.first() {
                    Some(Value::Object(o)) => o
                        .borrow()
                        .fields
                        .get("name")
                        .cloned()
                        .map(|v| string_value(self.value_to_string(&v))),
                    _ => None,
                };
                let v = name.unwrap_or_else(|| string_value(th.name.clone()));
                return Ok(Some(InvokeOutcome::Done(Some(v))));
            }
            "Ljava/lang/Thread;->setName(Ljava/lang/String;)V" => {
                if let (Some(Value::Object(o)), Some(name)) = (args.first(), args.get(1)) {
                    let v = string_value(self.value_to_string(name));
                    o.borrow_mut().fields.insert("name".into(), v);
                }
                return Ok(Some(InvokeOutcome::Done(None)));
            }
            "Ljava/lang/Thread;->isAlive()Z" => {
                let alive = match args.first() {
                    Some(Value::Object(o)) => self
                        .thread_objects
                        .get(&(Rc::as_ptr(o) as usize))
                        .and_then(|&t| self.threads.get(t))
                        .and_then(|x| x.as_ref())
                        .map(|th| th.status != ThreadStatus::Dead && !th.frames.is_empty())
                        .unwrap_or(false),
                    _ => false,
                };
                return Ok(Some(InvokeOutcome::Done(Some(Value::Int(alive as i32)))));
            }
            "Ljava/lang/Thread;->interrupted()Z" => {
                return Ok(Some(InvokeOutcome::Done(Some(Value::Int(0)))));
            }
            _ => {}
        }
        Ok(None)
    }

    fn none_if_unhandled(&self, handled: bool) -> VRes<Option<Option<Value>>> {
        Ok(if handled { Some(None) } else { None })
    }

    /// Last host library load failure, for diagnostics.
    pub fn jni_load_error(&self) -> Option<&str> {
        self.jni_load_error.as_deref()
    }

    /// Libraries loaded on the host through this VM, in load order.
    pub fn jni_loaded_libs(&self) -> Vec<String> {
        self.jni_libs.iter().map(|(name, _)| name.clone()).collect()
    }

    #[cfg(feature = "m8-native")]
    pub fn attach_m8_bridge(&mut self, with_angle: bool) -> Result<(), String> {
        if self.m8_bridge.is_none() {
            self.m8_bridge = Some(crate::m8_bridge::M8VmBridge::new(with_angle)?);
        }
        Ok(())
    }

    #[cfg(feature = "m8-native")]
    pub fn m8_bridge(&self) -> Option<&crate::m8_bridge::M8VmBridge> {
        self.m8_bridge.as_ref()
    }

    #[cfg(feature = "m8-native")]
    fn m8_after_system_load(&mut self, name: &str) {
        if let Some(apk) = self.apk.take() {
            if crate::m8_bridge::M8VmBridge::has_arm64_lib(&apk, name) {
                if self.m8_bridge.is_none() {
                    if let Ok(bridge) = crate::m8_bridge::M8VmBridge::new(true) {
                        self.m8_bridge = Some(bridge);
                    }
                }
                if let Some(bridge) = self.m8_bridge.as_mut() {
                    if let Err(e) = bridge.load_from_apk(&apk, name) {
                        self.jni_load_error = Some(e);
                    }
                }
            }
            self.apk = Some(apk);
        }
    }

    /// Walk `class_desc` and its superclasses looking for a DEX method with
    /// no code and `ACC_NATIVE`. Returns the declaring class and whether it
    /// is static.
    fn jni_native_decl(&self, class_desc: &str, name: &str, proto: &str) -> Option<(String, bool)> {
        let mut cur = Some(class_desc.to_string());
        let mut guard = 0;
        while let Some(c) = cur {
            guard += 1;
            if guard > 64 {
                break;
            }
            if let Some((di, info)) = self.find_class_any(&c) {
                if let Some(m) = self.dexs[di].find_method_in(&info, name, proto) {
                    if m.code_off != 0 || m.access_flags & 0x0100 == 0 {
                        return None;
                    }
                    return Some((c, m.access_flags & 0x0008 != 0));
                }
                cur = info.superclass;
            } else {
                cur = java_super(&c).map(|s| s.to_string());
            }
        }
        None
    }

    #[cfg(unix)]
    fn jni_after_system_load(&mut self, key: &str, args: &[Value]) {
        match key {
            "Ljava/lang/System;->loadLibrary(Ljava/lang/String;)V" => {
                let name = args.first().map(|v| self.as_text(v)).unwrap_or_default();
                if !name.is_empty()
                    && !name.contains('/')
                    && !name.contains('\\')
                    && !name.contains('\0')
                {
                    #[cfg(feature = "m8-native")]
                    self.m8_after_system_load(&name);
                    self.jni_host_load(&name, None);
                }
            }
            "Ljava/lang/System;->load(Ljava/lang/String;)V" => {
                let path = args.first().map(|v| self.as_text(v)).unwrap_or_default();
                if !path.is_empty() && !path.contains('\0') {
                    let key = path.clone();
                    self.jni_host_load(&key, Some(&path));
                }
            }
            _ => {}
        }
    }

    #[cfg(not(unix))]
    fn jni_after_system_load(&mut self, key: &str, args: &[Value]) {
        #[cfg(feature = "m8-native")]
        if key == "Ljava/lang/System;->loadLibrary(Ljava/lang/String;)V" {
            let name = args.first().map(|v| self.as_text(v)).unwrap_or_default();
            if !name.is_empty()
                && !name.contains('/')
                && !name.contains('\\')
                && !name.contains('\0')
            {
                self.m8_after_system_load(&name);
            }
        }
        #[cfg(not(feature = "m8-native"))]
        let _ = (key, args);
    }

    #[cfg(unix)]
    fn jni_find_library(&self, name: &str) -> Option<std::path::PathBuf> {
        let file = format!("lib{name}.so");
        if let Some(apk) = &self.apk {
            let abi = host_jni_abi();
            let found = apk
                .native_libs()
                .into_iter()
                .find(|(a, p)| a == abi && p.rsplit('/').next() == Some(file.as_str()))
                .map(|(a, _)| a);
            if let Some(abi) = found {
                let dir = std::env::temp_dir()
                    .join(format!("minidex-jni-{}", std::process::id()));
                if let Ok(out) = apk.extract_native_lib(&abi, &file, &dir) {
                    return Some(out);
                }
            }
        }
        if let Ok(dir) = std::env::var("MINIDEX_JNI_LIB_DIR") {
            if !dir.is_empty() {
                let p = std::path::Path::new(&dir).join(&file);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        let p = std::path::Path::new(&file);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
        None
    }

    #[cfg(unix)]
    fn jni_host_load(&mut self, key: &str, explicit_path: Option<&str>) {
        if self.jni_libs.iter().any(|(k, _)| k == key) {
            return;
        }
        let path = match explicit_path {
            Some(p) => std::path::PathBuf::from(p),
            None => match self.jni_find_library(key) {
                Some(p) => p,
                None => {
                    self.jni_load_error = Some(format!("no host library found for {key}"));
                    return;
                }
            },
        };
        let lib = match crate::jni::HostLibrary::load(&path.to_string_lossy()) {
            Ok(lib) => lib,
            Err(e) => {
                self.jni_load_error = Some(e);
                return;
            }
        };
        let vm_ptr = crate::jni::java_vm_pointer();
        match lib.call_onload_with_vm(vm_ptr) {
            Ok(code) if code < 0 => {
                self.jni_load_error = Some(format!("JNI_OnLoad failed for {key}: {code}"));
                return;
            }
            Err(e) if !e.contains("symbol not found") => {
                self.jni_load_error = Some(e);
                return;
            }
            _ => {}
        }
        self.jni_libs.push((key.to_string(), lib));
    }

    #[cfg(unix)]
    fn try_jni_native(
        &mut self,
        class: &str,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        let Some((decl, is_static)) = self.jni_native_decl(class, name, proto) else {
            return Ok(None);
        };
        let Some((params, ret)) = split_jni_proto(proto) else {
            return Err(format!("bad proto for JNI native {decl}->{name}{proto}").into());
        };
        #[cfg(feature = "m8-native")]
        {
            if let Some(mut bridge) = self.m8_bridge.take() {
                let res = bridge.try_call_native(
                    &decl,
                    is_static,
                    name,
                    proto,
                    &params,
                    &ret,
                    args,
                    &|v| self.as_text(v),
                );
                self.m8_bridge = Some(bridge);
                match res {
                    Ok(Some(v)) => return Ok(Some(Some(v))),
                    Ok(None) => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
        if ret == "F"
            || ret == "D"
            || params.iter().any(|p| p == "F" || p == "D")
        {
            return Err(format!(
                "JNI native {decl}->{name}{proto}: float/double parameters are not supported by the host JNI bridge"
            )
            .into());
        }
        if params.len() > 6 {
            return Err(format!(
                "JNI native {decl}->{name}{proto}: more than 6 parameters are not supported"
            )
            .into());
        }
        let registered = self
            .jni_registry
            .borrow()
            .get(&(decl.clone(), name.to_string(), proto.to_string()))
            .copied();
        let addr = match registered {
            Some(a) => a,
            None => {
                let candidates = crate::jni::jni_symbol_candidates(&decl, name, proto);
                let mut found = None;
                'libs: for (_, lib) in &self.jni_libs {
                    for cand in &candidates {
                        if let Some(a) = lib.symbol_address(cand) {
                            found = Some(a);
                            break 'libs;
                        }
                    }
                }
                match found {
                    Some(a) => a,
                    None => return Ok(None),
                }
            }
        };
        let call = crate::jni::JniCall::new(self.jni_registry.clone());
        let thiz = if is_static {
            call.push_class(&decl)
        } else {
            match args.first() {
                Some(Value::Object(o)) => call.push_object(Value::Object(o.clone())),
                _ => std::ptr::null_mut(),
            }
        };
        let param_args: &[Value] = if is_static {
            args
        } else {
            args.get(1..).unwrap_or(&[])
        };
        let mut words = [0u64; 6];
        for (i, v) in param_args.iter().take(params.len()).enumerate() {
            words[i] = match v {
                Value::Int(x) => *x as i64 as u64,
                Value::Long(x) => *x as u64,
                Value::Null => 0,
                Value::Object(_) => call.push_object(v.clone()) as usize as u64,
                Value::Float(f) => f.to_bits() as u64,
                Value::Double(d) => d.to_bits(),
            };
        }
        let raw = crate::jni::with_jni_env(&call, |env| unsafe {
            crate::jni::call_jni_symbol(addr, env, thiz, &words)
        });
        let result = if ret == "V" {
            Value::Null
        } else if ret == "Z" {
            Value::Int(if raw as u8 != 0 { 1 } else { 0 })
        } else if ret == "B" || ret == "C" || ret == "S" || ret == "I" {
            Value::Int(raw as u32 as i32)
        } else if ret == "J" {
            Value::Long(raw as i64)
        } else if ret.starts_with('L') || ret.starts_with('[') {
            let ptr = raw as usize as *mut std::ffi::c_void;
            if ptr.is_null() {
                Value::Null
            } else if let Some(v) = call.lookup_object(ptr) {
                v
            } else {
                return Err(format!(
                    "JNI native {decl}->{name}{proto} returned an unknown jobject"
                )
                .into());
            }
        } else {
            return Err(format!(
                "JNI native {decl}->{name}{proto}: unsupported return type {ret}"
            )
            .into());
        };
        Ok(Some(Some(result)))
    }

    #[cfg(not(unix))]
    fn try_jni_native(
        &mut self,
        class: &str,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        #[cfg(feature = "m8-native")]
        {
            if let Some((decl, is_static)) = self.jni_native_decl(class, name, proto) {
                if let Some((params, ret)) = split_jni_proto(proto) {
                    if let Some(mut bridge) = self.m8_bridge.take() {
                        let res = bridge.try_call_native(
                            &decl,
                            is_static,
                            name,
                            proto,
                            &params,
                            &ret,
                            args,
                            &|v| self.as_text(v),
                        );
                        self.m8_bridge = Some(bridge);
                        match res {
                            Ok(Some(v)) => return Ok(Some(Some(v))),
                            Ok(None) => {}
                            Err(e) => return Err(e.into()),
                        }
                    }
                }
            }
        }
        #[cfg(not(feature = "m8-native"))]
        let _ = (class, name, proto, args);
        Ok(None)
    }

    fn try_native(&mut self, key: &str, args: &[Value]) -> VRes<Option<Option<Value>>> {
        match key {
            "Ljava/lang/Object;-><init>()V" => return self.none_if_unhandled(true),
            "Ljava/lang/Throwable;-><init>(Ljava/lang/String;)V"
            | "Ljava/lang/Exception;-><init>(Ljava/lang/String;)V"
            | "Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;)V"
            | "Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V"
            | "Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V" => {
                if let (Some(Value::Object(o)), Some(msg)) = (args.first(), args.get(1)) {
                    let v = string_value(self.value_to_string(msg));
                    o.borrow_mut().fields.insert("detailMessage".into(), v);
                }
                return self.none_if_unhandled(true);
            }
            "Ljava/lang/Throwable;-><init>()V"
            | "Ljava/lang/Exception;-><init>()V"
            | "Ljava/lang/RuntimeException;-><init>()V"
            | "Ljava/lang/IllegalArgumentException;-><init>()V"
            | "Ljava/lang/IllegalStateException;-><init>()V" => {
                return self.none_if_unhandled(true);
            }
            "Ljava/lang/Throwable;->getMessage()Ljava/lang/String;" => {
                if let Some(Value::Object(o)) = args.first() {
                    let v = o
                        .borrow()
                        .fields
                        .get("detailMessage")
                        .cloned()
                        .unwrap_or(Value::Null);
                    return Ok(Some(Some(v)));
                }
                return Ok(Some(Some(Value::Null)));
            }
            "Ljava/lang/Throwable;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V"
            | "Ljava/lang/Exception;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V"
            | "Ljava/lang/RuntimeException;-><init>(Ljava/lang/String;Ljava/lang/Throwable;)V" => {
                if let Some(Value::Object(o)) = args.first() {
                    let mut ob = o.borrow_mut();
                    if let Some(msg) = args.get(1) {
                        if !matches!(msg, Value::Null) {
                            let v = string_value(self.value_to_string(msg));
                            ob.fields.insert("detailMessage".into(), v);
                        }
                    }
                    if let Some(cause) = args.get(2) {
                        if !matches!(cause, Value::Null) {
                            ob.fields.insert("cause".into(), cause.clone());
                        }
                    }
                }
                return self.none_if_unhandled(true);
            }
            "Ljava/lang/Throwable;-><init>(Ljava/lang/Throwable;)V"
            | "Ljava/lang/Exception;-><init>(Ljava/lang/Throwable;)V"
            | "Ljava/lang/RuntimeException;-><init>(Ljava/lang/Throwable;)V" => {
                if let Some(Value::Object(o)) = args.first() {
                    let mut ob = o.borrow_mut();
                    if let Some(cause) = args.get(1) {
                        if !matches!(cause, Value::Null) {
                            let text = self.value_to_string(cause);
                            ob.fields
                                .insert("detailMessage".into(), string_value(text));
                            ob.fields.insert("cause".into(), cause.clone());
                        }
                    }
                }
                return self.none_if_unhandled(true);
            }
            "Ljava/lang/Throwable;->getStackTrace()[Ljava/lang/StackTraceElement;" => {
                let items = match args.first() {
                    Some(Value::Object(o)) => match o.borrow().fields.get("stackTrace") {
                        Some(Value::Object(arr)) => {
                            arr.borrow().array.clone().unwrap_or_default()
                        }
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                return Ok(Some(Some(alloc_obj(Object {
                    class: "[Ljava/lang/StackTraceElement;".into(),
                    array: Some(items),
                    ..Default::default()
                }))));
            }
            "Ljava/lang/Throwable;->getSuppressed()[Ljava/lang/Throwable;" => {
                return Ok(Some(Some(alloc_obj(Object {
                    class: "[Ljava/lang/Throwable;".into(),
                    array: Some(Vec::new()),
                    ..Default::default()
                }))));
            }
            "Ljava/lang/Throwable;->getCause()Ljava/lang/Throwable;" => {
                if let Some(Value::Object(o)) = args.first() {
                    let cause = o.borrow().fields.get("cause").cloned().unwrap_or(Value::Null);
                    return Ok(Some(Some(cause)));
                }
                return Ok(Some(Some(Value::Null)));
            }
            "Ljava/lang/Throwable;->initCause(Ljava/lang/Throwable;)Ljava/lang/Throwable;" => {
                if let (Some(Value::Object(o)), Some(cause)) = (args.first(), args.get(1)) {
                    if !matches!(cause, Value::Null) {
                        o.borrow_mut().fields.insert("cause".into(), cause.clone());
                    }
                }
                return Ok(Some(Some(args.first().cloned().unwrap_or(Value::Null))));
            }
            "Ljava/lang/Throwable;->printStackTrace()V"
            | "Ljava/lang/Throwable;->printStackTrace(Ljava/io/PrintStream;)V" => {
                let text = self.exception_trace_text(args.first());
                write!(self.out, "{text}").map_err(|e| e.to_string())?;
                return self.none_if_unhandled(true);
            }
            "Ljava/lang/Throwable;->addSuppressed(Ljava/lang/Throwable;)V" => {
                return self.none_if_unhandled(true);
            }
            "Ljava/lang/Throwable;->setStackTrace([Ljava/lang/StackTraceElement;)V" => {
                if let (Some(Value::Object(o)), Some(trace)) = (args.first(), args.get(1)) {
                    o.borrow_mut().fields.insert("stackTrace".into(), trace.clone());
                }
                return self.none_if_unhandled(true);
            }
            "Ljava/lang/StackTraceElement;-><init>(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)V" => {
                if let Some(Value::Object(o)) = args.first() {
                    let mut ob = o.borrow_mut();
                    if let Some(v) = args.get(1) {
                        ob.fields.insert("className".into(), v.clone());
                    }
                    if let Some(v) = args.get(2) {
                        ob.fields.insert("methodName".into(), v.clone());
                    }
                    if let Some(v) = args.get(3) {
                        ob.fields.insert("fileName".into(), v.clone());
                    }
                    if let Some(v) = args.get(4) {
                        ob.fields.insert("lineNumber".into(), v.clone());
                    }
                }
                return self.none_if_unhandled(true);
            }
            "Ljava/lang/StackTraceElement;->getClassName()Ljava/lang/String;"
            | "Ljava/lang/StackTraceElement;->getMethodName()Ljava/lang/String;"
            | "Ljava/lang/StackTraceElement;->getFileName()Ljava/lang/String;" => {
                let field = match key {
                    "Ljava/lang/StackTraceElement;->getClassName()Ljava/lang/String;" => "className",
                    "Ljava/lang/StackTraceElement;->getMethodName()Ljava/lang/String;" => "methodName",
                    _ => "fileName",
                };
                let v = match args.first() {
                    Some(Value::Object(o)) => o
                        .borrow()
                        .fields
                        .get(field)
                        .cloned()
                        .unwrap_or(Value::Null),
                    _ => Value::Null,
                };
                return Ok(Some(Some(v)));
            }
            "Ljava/lang/StackTraceElement;->getLineNumber()I" => {
                let n = match args.first() {
                    Some(Value::Object(o)) => match o.borrow().fields.get("lineNumber") {
                        Some(Value::Int(i)) => *i,
                        _ => -1,
                    },
                    _ => -1,
                };
                return Ok(Some(Some(Value::Int(n))));
            }
            "Ljava/lang/StackTraceElement;->isNativeMethod()Z" => {
                return Ok(Some(Some(Value::Int(0))));
            }
            "Ljava/lang/StackTraceElement;->toString()Ljava/lang/String;" => {
                let text = match args.first() {
                    Some(v) => self.stack_trace_element_text(v),
                    None => String::new(),
                };
                return Ok(Some(Some(string_value(text))));
            }
            "Ljava/lang/Throwable;->fillInStackTrace()Ljava/lang/Throwable;" => {
                return Ok(Some(Some(args.first().cloned().unwrap_or(Value::Null))));
            }
            "Ljava/lang/Throwable;->toString()Ljava/lang/String;" => {
                if let Some(Value::Object(o)) = args.first() {
                    let ob = o.borrow();
                    let cls = descriptor_to_canonical(&ob.class);
                    let msg = ob
                        .fields
                        .get("detailMessage")
                        .map(|v| self.value_to_string(v))
                        .unwrap_or_default();
                    let text = if msg.is_empty() {
                        cls
                    } else {
                        format!("{cls}: {msg}")
                    };
                    return Ok(Some(Some(string_value(text))));
                }
                return Ok(Some(Some(string_value("Throwable".into()))));
            }
            "Ljava/lang/Float;->toString()Ljava/lang/String;" => {
                let f = boxed_f32(args.first());
                return Ok(Some(Some(string_value(java_float_text_f32(f)))));
            }
            "Ljava/lang/Float;->toString(F)Ljava/lang/String;" => {
                let f = args.first().map(as_f32).transpose()?.unwrap_or(0.0);
                return Ok(Some(Some(string_value(java_float_text_f32(f)))));
            }
            "Ljava/lang/Double;->toString()Ljava/lang/String;" => {
                let d = boxed_f64(args.first());
                return Ok(Some(Some(string_value(java_float_text_f64(d)))));
            }
            "Ljava/lang/Double;->toString(D)Ljava/lang/String;" => {
                let d = args.first().map(as_f64).transpose()?.unwrap_or(0.0);
                return Ok(Some(Some(string_value(java_float_text_f64(d)))));
            }
            "Ljava/lang/Object;->toString()Ljava/lang/String;" => {
                if let Some(Value::Object(o)) = args.first() {
                    let ob = o.borrow();
                    if let Some(s) = &ob.string {
                        return Ok(Some(Some(string_value(s.clone()))));
                    }
                    return Ok(Some(Some(string_value(format!(
                        "{}@{:x}",
                        class_display_name(&ob.class),
                        Rc::as_ptr(o) as usize
                    )))));
                }
                return Ok(Some(Some(string_value("null".into()))));
            }
            "Ljava/lang/Object;->equals(Ljava/lang/Object;)Z" => {
                let same = match (args.first(), args.get(1)) {
                    (Some(Value::Object(a)), Some(Value::Object(b))) => Rc::ptr_eq(a, b),
                    _ => false,
                };
                return Ok(Some(Some(Value::Int(same as i32))));
            }
            "Ljava/lang/Object;->hashCode()I" => {
                let h = match args.first() {
                    Some(Value::Object(o)) => Rc::as_ptr(o) as usize as i32,
                    _ => 0,
                };
                return Ok(Some(Some(Value::Int(h))));
            }
            _ => {}
        }

        if let Some(r) = self.try_native_class(key, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.try_native_string(key, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.try_native_string_builder(key, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.try_native_printstream(key, args)? {
            return Ok(Some(r));
        }
        if key == "Ljava/lang/System;->currentTimeMillis()J" {
            return Ok(Some(Some(Value::Long(0))));
        }
        if let Some(r) = crate::natives_java::try_native(self, key, args)? {
            return Ok(Some(r));
        }
        if let Some(r) = self.try_native_android(key, args)? {
            return Ok(Some(r));
        }
        if key == "Ljava/lang/System;->arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V" {
            let is_null = |v: Option<&Value>| match v {
                Some(Value::Null) | Some(Value::Int(0)) | None => true,
                _ => false,
            };
            if is_null(args.first()) || is_null(args.get(2)) {
                return Err(Fault::Exc(throwable("Ljava/lang/NullPointerException;")));
            }
            let (Some(Value::Object(src)), Some(Value::Object(dst))) =
                (args.first(), args.get(2))
            else {
                return Err(Fault::Exc(throwable("Ljava/lang/ArrayStoreException;")));
            };
            let src_pos = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0);
            let dst_pos = args.get(3).map(|v| v.as_int()).transpose()?.unwrap_or(0);
            let len = args.get(4).map(|v| v.as_int()).transpose()?.unwrap_or(0);
            let oob = || Fault::Exc(throwable("Ljava/lang/ArrayIndexOutOfBoundsException;"));
            if src_pos < 0 || dst_pos < 0 || len < 0 {
                return Err(oob());
            }
            let (sp, dp, n) = (src_pos as usize, dst_pos as usize, len as usize);
            let vals: Vec<Value> = {
                let s = src.borrow();
                let arr = s.array.as_ref().ok_or("arraycopy src not array")?;
                if n > arr.len().saturating_sub(sp) {
                    return Err(oob());
                }
                arr[sp..sp + n].to_vec()
            };
            let mut d = dst.borrow_mut();
            let arr = d.array.as_mut().ok_or("arraycopy dst not array")?;
            if n > arr.len().saturating_sub(dp) {
                return Err(oob());
            }
            for (i, v) in vals.into_iter().enumerate() {
                arr[dp + i] = v;
            }
            return self.none_if_unhandled(true);
        }
        Ok(None)
    }

    // ---- M7 host services: permissions, notifications, SharedPreferences, JSON ----

    /// Declare the app's `uses-permission` entries directly (equivalent to
    /// parsing the APK manifest). Resets the permission controller so the
    /// next check installs the new manifest on top of persisted grants.
    pub fn set_manifest_permissions(&mut self, permissions: &[&str]) {
        self.m7.declared_override = Some(
            crate::permissions::ManifestPermissions::from_permissions(permissions),
        );
        self.m7.controller = None;
        self.m7.manifest = None;
    }

    /// Declare permissions from an XML manifest snippet.
    pub fn set_manifest_permission_xml(&mut self, xml: &str) {
        self.m7.declared_override = Some(crate::permissions::ManifestPermissions::parse(xml));
        self.m7.controller = None;
        self.m7.manifest = None;
    }

    /// Override the base directory under which app data (`shared_prefs/`,
    /// `permissions.json`) is persisted. Defaults to `MINIDEX_DATA_DIR` when
    /// set, otherwise `<temp>/minidex-data`.
    pub fn set_host_data_dir(&mut self, dir: impl Into<PathBuf>) {
        self.m7.data_dir = Some(dir.into());
        self.m7.prefs.clear();
        self.m7.editors.clear();
        self.m7.notifications.clear();
        self.m7.controller = None;
        self.m7.manifest = None;
    }

    /// Result recorded for the last `requestPermissions` with `request_code`
    /// (normalized permission name, 0/-1 grant code), consumed once.
    pub fn take_permission_result(&mut self, request_code: i32) -> Option<Vec<(String, i32)>> {
        self.m7.permission_results.remove(&request_code)
    }

    /// Active host-posted notification count for `package`.
    pub fn host_notification_count(&self, package: &str) -> usize {
        self.m7
            .notifications
            .get(package)
            .map(|m| m.active_count())
            .unwrap_or(0)
    }

    /// Deliver a host-side user decision for a pending `requestPermissions`
    /// call, invoking `onRequestPermissionsResult` when the requesting
    /// Activity is still known.
    pub fn deliver_permission_decision(
        &mut self,
        request_code: i32,
        decisions: &[bool],
    ) -> VRes<Option<Vec<i32>>> {
        let Some(request_id) = self.m7.request_codes.remove(&request_code) else {
            return Ok(None);
        };
        let package = self
            .m7
            .controller
            .as_ref()
            .map(|c| c.self_package.clone())
            .unwrap_or_default();
        let mut results: Vec<(String, i32)> = Vec::new();
        if let Some(ctrl) = self.m7.controller.as_mut() {
            if let Ok(res) = ctrl.deliver_decision(request_id, decisions) {
                results = res.results.clone();
            }
            let _ = ctrl.take_result(request_id);
        }
        if results.is_empty() {
            return Ok(None);
        }
        self.m7_save_permissions(&package);
        let codes: Vec<i32> = results.iter().map(|(_, c)| *c).collect();
        self.m7.permission_results.insert(request_code, results.clone());
        if let Some(receiver) = self.m7.pending_receivers.remove(&request_code) {
            self.m7_invoke_permission_callback(&receiver, request_code, &results);
        }
        Ok(Some(codes))
    }

    fn m7_data_base(&self) -> PathBuf {
        if let Some(dir) = &self.m7.data_dir {
            return dir.clone();
        }
        std::env::var_os("MINIDEX_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("minidex-data"))
    }

    fn m7_dirs(&self, package: &str) -> Option<crate::storage::AppDirs> {
        crate::storage::AppDirs::new(self.m7_data_base(), package).ok()
    }

    fn m7_field(&self, obj: &Value, name: &str) -> Option<Value> {
        if let Value::Object(o) = obj {
            let b = o.borrow();
            if let Some(v) = b.fields.get(name) {
                return Some(v.clone());
            }
            for (k, v) in b.fields.iter() {
                if let Some(rest) = k.rsplit("->").next() {
                    if rest.split(':').next() == Some(name) {
                        return Some(v.clone());
                    }
                }
            }
        }
        None
    }

    fn m7_field_str(&self, obj: &Value, name: &str) -> Option<String> {
        let v = self.m7_field(obj, name)?;
        match v {
            Value::Null => None,
            _ => Some(self.as_text(&v)),
        }
    }

    fn m7_field_i32(&self, obj: &Value, name: &str) -> Option<i32> {
        match self.m7_field(obj, name)? {
            Value::Int(i) => Some(i),
            Value::Long(l) => Some(l as i32),
            _ => None,
        }
    }

    fn m7_field_i64(&self, obj: &Value, name: &str) -> Option<i64> {
        match self.m7_field(obj, name)? {
            Value::Int(i) => Some(i as i64),
            Value::Long(l) => Some(l),
            _ => None,
        }
    }

    fn m7_field_bool(&self, obj: &Value, name: &str) -> Option<bool> {
        match self.m7_field(obj, name)? {
            Value::Int(i) => Some(i != 0),
            Value::Long(l) => Some(l != 0),
            _ => None,
        }
    }

    fn m7_package(&self, receiver: Option<&Value>) -> String {
        if let Some(m) = &self.manifest {
            if !m.package.is_empty() {
                return m.package.clone();
            }
        }
        if let Some(v) = receiver {
            if let Some(p) = self.m7_field_str(v, "packageName") {
                if !p.is_empty() {
                    return p;
                }
            }
        }
        "minidex.app".to_string()
    }

    fn m7_declared_permissions(&self) -> crate::permissions::ManifestPermissions {
        if let Some(m) = &self.m7.declared_override {
            return m.clone();
        }
        if let Some(apk) = &self.apk {
            if let Ok(bytes) = apk.read("AndroidManifest.xml") {
                let perms = axml_uses_permissions(&bytes);
                if !perms.is_empty() {
                    let refs: Vec<&str> = perms.iter().map(|s| s.as_str()).collect();
                    return crate::permissions::ManifestPermissions::from_permissions(&refs);
                }
            }
        }
        crate::permissions::ManifestPermissions::from_permissions(&[])
    }

    fn m7_ensure_permissions(&mut self, package: &str) {
        let matches = self
            .m7
            .controller
            .as_ref()
            .map(|c| c.self_package == package)
            .unwrap_or(false);
        if matches {
            return;
        }
        let manifest = self.m7_declared_permissions();
        let mut ctrl = crate::permissions::PermissionController::for_package(package);
        if let Some(dirs) = self.m7_dirs(package) {
            let path = dirs.data_dir().join("permissions.json");
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(store) = crate::permissions::PermissionStore::from_json(&text) {
                    ctrl.store = store;
                }
            }
        }
        ctrl.install_package(package, &manifest);
        self.m7.controller = Some(ctrl);
        self.m7.manifest = Some(manifest);
    }

    fn m7_save_permissions(&self, package: &str) {
        let Some(ctrl) = &self.m7.controller else {
            return;
        };
        let Some(dirs) = self.m7_dirs(package) else {
            return;
        };
        let path = dirs.data_dir().join("permissions.json");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, ctrl.store.to_json());
    }

    fn m7_check_permission(&mut self, package: &str, permission: &str, self_ctx: bool) -> i32 {
        let normalized = crate::permissions::normalize_permission(permission);
        if normalized.is_empty() {
            return crate::permissions::PERMISSION_DENIED;
        }
        if crate::permissions::is_normal_permission(&normalized) {
            return crate::permissions::PERMISSION_GRANTED;
        }
        self.m7_ensure_permissions(package);
        self.m7
            .controller
            .as_ref()
            .map(|c| {
                if self_ctx {
                    c.check_self_permission(&normalized)
                } else {
                    c.check_permission(package, &normalized)
                }
            })
            .unwrap_or(crate::permissions::PERMISSION_DENIED)
    }

    fn m7_array_strings(&self, v: Option<&Value>) -> Vec<String> {
        if let Some(Value::Object(o)) = v {
            if let Some(arr) = &o.borrow().array {
                return arr
                    .iter()
                    .filter_map(|x| match x {
                        Value::Null => None,
                        _ => Some(self.as_text(x)),
                    })
                    .collect();
            }
        }
        Vec::new()
    }

    fn m7_invoke_permission_callback(
        &mut self,
        receiver: &Value,
        request_code: i32,
        results: &[(String, i32)],
    ) {
        let perm_vals: Vec<Value> = results
            .iter()
            .map(|(p, _)| self.make_string(p.clone()))
            .collect();
        let perm_arr = alloc_obj(Object {
            class: "[Ljava/lang/String;".into(),
            array: Some(perm_vals),
            ..Default::default()
        });
        let res_vals: Vec<Value> = results.iter().map(|(_, r)| Value::Int(*r)).collect();
        let res_arr = alloc_obj(Object {
            class: "[I".into(),
            array: Some(res_vals),
            ..Default::default()
        });
        let cls = match receiver {
            Value::Object(o) => o.borrow().class.clone(),
            _ => return,
        };
        let call = self.call_method(
            &cls,
            "onRequestPermissionsResult",
            "(I[Ljava/lang/String;[I)V",
            &[
                receiver.clone(),
                Value::Int(request_code),
                perm_arr,
                res_arr,
            ],
        );
        match call {
            Ok(_) => {
                let _ = writeln!(
                    self.out,
                    "I/Permissions: onRequestPermissionsResult requestCode={request_code}"
                );
            }
            Err(e) => {
                let _ = writeln!(
                    self.out,
                    "W/Permissions: onRequestPermissionsResult failed: {e}"
                );
            }
        }
    }

    fn m7_request_permissions(
        &mut self,
        receiver: &Value,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        let package = self.m7_package(Some(receiver));
        self.m7_ensure_permissions(&package);
        let request_code = m7_arg_i32(args, 2);
        let perms = self.m7_array_strings(args.get(1));
        let declared = self.m7.manifest.clone().unwrap_or_default();
        let manifest = if declared.requested().is_empty() {
            let refs: Vec<&str> = perms.iter().map(|p| p.as_str()).collect();
            crate::permissions::ManifestPermissions::from_permissions(&refs)
        } else {
            declared
        };
        let started = self
            .m7
            .controller
            .as_mut()
            .map(|c| c.start_request(&package, &perms, &manifest));
        let pending = match started {
            Some(Ok(p)) => p,
            Some(Err(e)) => {
                let _ = writeln!(self.out, "W/Permissions: request rejected: {e}");
                let denied: Vec<(String, i32)> = perms
                    .iter()
                    .map(|p| {
                        (
                            crate::permissions::normalize_permission(p),
                            crate::permissions::PERMISSION_DENIED,
                        )
                    })
                    .collect();
                self.m7
                    .permission_results
                    .insert(request_code, denied.clone());
                self.m7
                    .pending_receivers
                    .insert(request_code, receiver.clone());
                self.add_root(receiver);
                self.m7_invoke_permission_callback(receiver, request_code, &denied);
                return Ok(Some(Some(Value::Null)));
            }
            None => return Ok(Some(Some(Value::Null))),
        };
        let request_id = pending.request_id;
        let perm_names = pending.permissions.clone();
        self.m7.request_codes.insert(request_code, request_id);
        let decisions: Vec<bool> = vec![true; perm_names.len()];
        let mut results: Vec<(String, i32)> = Vec::new();
        if let Some(ctrl) = self.m7.controller.as_mut() {
            if let Ok(res) = ctrl.deliver_decision(request_id, &decisions) {
                results = res.results.clone();
            }
            let _ = ctrl.take_result(request_id);
        }
        if results.is_empty() {
            results = perm_names
                .iter()
                .map(|p| (p.clone(), crate::permissions::PERMISSION_DENIED))
                .collect();
        }
        self.m7_save_permissions(&package);
        for (p, r) in &results {
            let _ = writeln!(
                self.out,
                "I/Permissions: requestCode={request_code} {p}={r}"
            );
        }
        self.m7
            .permission_results
            .insert(request_code, results.clone());
        self.m7
            .pending_receivers
            .insert(request_code, receiver.clone());
        self.add_root(receiver);
        self.m7_invoke_permission_callback(receiver, request_code, &results);
        Ok(Some(Some(Value::Null)))
    }

    fn m7_prefs_get(&mut self, package: &str, name: &str) {
        let key = (package.to_string(), name.to_string());
        if self.m7.prefs.contains_key(&key) {
            return;
        }
        let prefs = self
            .m7_dirs(package)
            .and_then(|d| d.shared_prefs(name).ok())
            .unwrap_or_else(crate::storage::SharedPreferences::in_memory);
        self.m7.prefs.insert(key, prefs);
    }

    fn m7_pref_target(&self, receiver: &Value) -> Option<(String, String)> {
        let pkg = self.get_string_field(receiver, "_m7_pkg")?;
        let name = self.get_string_field(receiver, "_m7_name")?;
        Some((pkg, name))
    }

    fn m7_context_shared_prefs(
        &mut self,
        receiver: &Value,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        let mut name = self.arg_text(args, 1);
        if name.is_empty() {
            name = "default".to_string();
        }
        let package = self.m7_package(Some(receiver));
        if let Some(existing) = self.m7.pref_objects.get(&(package.clone(), name.clone())) {
            return Ok(Some(Some(existing.clone())));
        }
        let obj = alloc_obj(Object {
            class: "Landroid/content/SharedPreferencesImpl;".into(),
            ..Default::default()
        });
        let pkg_val = self.make_string(package.clone());
        let name_val = self.make_string(name.clone());
        self.field_set(&obj, "_m7_pkg", pkg_val);
        self.field_set(&obj, "_m7_name", name_val);
        self.m7
            .pref_objects
            .insert((package, name), obj.clone());
        Ok(Some(Some(obj)))
    }

    fn m7_shared_pref_native(
        &mut self,
        receiver: &Value,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        let Some((pkg, pref_name)) = self.m7_pref_target(receiver) else {
            return Ok(None);
        };
        match (name, proto) {
            ("getString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                self.m7_prefs_get(&pkg, &pref_name);
                let key = self.arg_text(args, 1);
                let value = self
                    .m7
                    .prefs
                    .get(&(pkg, pref_name))
                    .and_then(|p| p.get_string(&key).map(|s| s.to_string()));
                Ok(Some(Some(match value {
                    Some(s) => self.make_string(s),
                    None => args.get(2).cloned().unwrap_or(Value::Null),
                })))
            }
            ("getInt", "(Ljava/lang/String;I)I") => {
                self.m7_prefs_get(&pkg, &pref_name);
                let key = self.arg_text(args, 1);
                let value = self
                    .m7
                    .prefs
                    .get(&(pkg, pref_name))
                    .and_then(|p| p.get_int(&key));
                Ok(Some(Some(Value::Int(
                    value.unwrap_or_else(|| m7_arg_i32(args, 2)),
                ))))
            }
            ("getLong", "(Ljava/lang/String;J)J") => {
                self.m7_prefs_get(&pkg, &pref_name);
                let key = self.arg_text(args, 1);
                let value = self
                    .m7
                    .prefs
                    .get(&(pkg, pref_name))
                    .and_then(|p| p.get_long(&key));
                Ok(Some(Some(Value::Long(
                    value.unwrap_or_else(|| m7_arg_i64(args, 2)),
                ))))
            }
            ("getFloat", "(Ljava/lang/String;F)F") => {
                self.m7_prefs_get(&pkg, &pref_name);
                let key = self.arg_text(args, 1);
                let value = self
                    .m7
                    .prefs
                    .get(&(pkg, pref_name))
                    .and_then(|p| p.get_float(&key));
                Ok(Some(Some(Value::Float(
                    value.unwrap_or_else(|| m7_arg_f32(args, 2)),
                ))))
            }
            ("getBoolean", "(Ljava/lang/String;Z)Z") => {
                self.m7_prefs_get(&pkg, &pref_name);
                let key = self.arg_text(args, 1);
                let value = self
                    .m7
                    .prefs
                    .get(&(pkg, pref_name))
                    .and_then(|p| p.get_bool(&key));
                let default = m7_arg_i32(args, 2) != 0;
                Ok(Some(Some(Value::Int(
                    value.unwrap_or(default) as i32,
                ))))
            }
            ("contains", "(Ljava/lang/String;)Z") => {
                self.m7_prefs_get(&pkg, &pref_name);
                let key = self.arg_text(args, 1);
                let found = self
                    .m7
                    .prefs
                    .get(&(pkg, pref_name))
                    .map(|p| p.contains(&key))
                    .unwrap_or(false);
                Ok(Some(Some(Value::Int(found as i32))))
            }
            ("edit", "()Landroid/content/SharedPreferences$Editor;") => {
                let obj = alloc_obj(Object {
                    class: "Landroid/content/SharedPreferencesImpl$EditorImpl;".into(),
                    ..Default::default()
                });
                let pkg_val = self.make_string(pkg.clone());
                let name_val = self.make_string(pref_name.clone());
                self.field_set(&obj, "_m7_pkg", pkg_val);
                self.field_set(&obj, "_m7_name", name_val);
                if let Value::Object(o) = &obj {
                    let ptr = Rc::as_ptr(o) as usize;
                    self.m7.editors.insert(
                        ptr,
                        M7Editor {
                            package: pkg,
                            name: pref_name,
                            ops: Vec::new(),
                        },
                    );
                }
                Ok(Some(Some(obj)))
            }
            ("getAll", "()Ljava/util/Map;") => {
                self.m7_prefs_get(&pkg, &pref_name);
                let entries: Vec<(String, crate::storage::PrefValue)> = self
                    .m7
                    .prefs
                    .get(&(pkg, pref_name))
                    .map(|p| {
                        p.get_all()
                            .iter()
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                let map = self.new_service_instance("Ljava/util/HashMap;", "()V", &[])?;
                for (k, v) in entries {
                    let jv = match v {
                        crate::storage::PrefValue::String(s) => {
                            crate::storage::JsonValue::string(s)
                        }
                        crate::storage::PrefValue::Int(i) => {
                            crate::storage::JsonValue::int(i as i64)
                        }
                        crate::storage::PrefValue::Long(l) => {
                            crate::storage::JsonValue::int(l)
                        }
                        crate::storage::PrefValue::Float(f) => {
                            crate::storage::JsonValue::float(f as f64)
                        }
                        crate::storage::PrefValue::Boolean(b) => {
                            crate::storage::JsonValue::Bool(b)
                        }
                    };
                    let val = self.m7_json_to_java_value(&jv)?;
                    let ks = self.make_string(k);
                    self.call_method(
                        "Ljava/util/HashMap;",
                        "put",
                        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                        &[map.clone(), ks, val],
                    )?;
                }
                Ok(Some(Some(map)))
            }
            ("registerOnSharedPreferenceChangeListener", _)
            | ("unregisterOnSharedPreferenceChangeListener", _) => {
                let key = (pkg.clone(), pref_name.clone());
                if name.starts_with("register") {
                    if let Some(listener @ Value::Object(_)) = args.get(1) {
                        let list = self.m7.pref_listeners.entry(key).or_default();
                        let ptr = match listener {
                            Value::Object(o) => Rc::as_ptr(o) as usize,
                            _ => 0,
                        };
                        let exists = list.iter().any(|v| match v {
                            Value::Object(o) => Rc::as_ptr(o) as usize == ptr,
                            _ => false,
                        });
                        if !exists {
                            list.push(listener.clone());
                        }
                    }
                } else if let Some(listener @ Value::Object(_)) = args.get(1) {
                    let ptr = match listener {
                        Value::Object(o) => Rc::as_ptr(o) as usize,
                        _ => 0,
                    };
                    if let Some(list) = self.m7.pref_listeners.get_mut(&key) {
                        list.retain(|v| match v {
                            Value::Object(o) => Rc::as_ptr(o) as usize != ptr,
                            _ => true,
                        });
                    }
                }
                Ok(Some(Some(Value::Null)))
            }
            _ => Ok(None),
        }
    }

    fn m7_editor_native(
        &mut self,
        receiver: &Value,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        let Value::Object(o) = receiver else {
            return Ok(None);
        };
        let ptr = Rc::as_ptr(o) as usize;
        if !self.m7.editors.contains_key(&ptr) {
            return Ok(None);
        }
        let key = self.arg_text(args, 1);
        let editor_proto = "(Ljava/lang/String;";
        match (name, proto) {
            ("putString", p)
                if p == "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;" =>
            {
                let val = match args.get(2) {
                    Some(v) if !matches!(v, Value::Null) => Some(self.as_text(v)),
                    _ => None,
                };
                self.m7
                    .editors
                    .get_mut(&ptr)
                    .unwrap()
                    .ops
                    .push(M7PrefOp::PutString(key, val));
                Ok(Some(Some(receiver.clone())))
            }
            ("putInt", p) if p == "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;" => {
                let v = m7_arg_i32(args, 2);
                self.m7
                    .editors
                    .get_mut(&ptr)
                    .unwrap()
                    .ops
                    .push(M7PrefOp::PutInt(key, v));
                Ok(Some(Some(receiver.clone())))
            }
            ("putLong", p)
                if p == "(Ljava/lang/String;J)Landroid/content/SharedPreferences$Editor;" =>
            {
                let v = m7_arg_i64(args, 2);
                self.m7
                    .editors
                    .get_mut(&ptr)
                    .unwrap()
                    .ops
                    .push(M7PrefOp::PutLong(key, v));
                Ok(Some(Some(receiver.clone())))
            }
            ("putFloat", p)
                if p == "(Ljava/lang/String;F)Landroid/content/SharedPreferences$Editor;" =>
            {
                let v = m7_arg_f32(args, 2);
                self.m7
                    .editors
                    .get_mut(&ptr)
                    .unwrap()
                    .ops
                    .push(M7PrefOp::PutFloat(key, v));
                Ok(Some(Some(receiver.clone())))
            }
            ("putBoolean", p)
                if p == "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;" =>
            {
                let v = m7_arg_i32(args, 2) != 0;
                self.m7
                    .editors
                    .get_mut(&ptr)
                    .unwrap()
                    .ops
                    .push(M7PrefOp::PutBoolean(key, v));
                Ok(Some(Some(receiver.clone())))
            }
            ("remove", p)
                if p == "(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;" =>
            {
                self.m7
                    .editors
                    .get_mut(&ptr)
                    .unwrap()
                    .ops
                    .push(M7PrefOp::Remove(key));
                Ok(Some(Some(receiver.clone())))
            }
            ("clear", "()Landroid/content/SharedPreferences$Editor;") => {
                self.m7
                    .editors
                    .get_mut(&ptr)
                    .unwrap()
                    .ops
                    .push(M7PrefOp::Clear);
                Ok(Some(Some(receiver.clone())))
            }
            ("commit", "()Z") => {
                self.m7_apply_editor(receiver);
                Ok(Some(Some(Value::Int(1))))
            }
            ("apply", "()V") => {
                self.m7_apply_editor(receiver);
                Ok(Some(Some(Value::Null)))
            }
            _ => {
                let _ = editor_proto;
                Ok(None)
            }
        }
    }

    fn m7_apply_editor(&mut self, receiver: &Value) {
        let Value::Object(o) = receiver else {
            return;
        };
        let ptr = Rc::as_ptr(o) as usize;
        let Some(ed) = self.m7.editors.get(&ptr).cloned() else {
            return;
        };
        let (pkg, pref_name) = (ed.package.clone(), ed.name.clone());
        self.m7_prefs_get(&pkg, &pref_name);
        if let Some(prefs) = self.m7.prefs.get_mut(&(pkg.clone(), pref_name.clone())) {
            for op in &ed.ops {
                match op {
                    M7PrefOp::PutString(k, Some(v)) => prefs.put_string(k, v),
                    M7PrefOp::PutString(k, None) => {
                        prefs.remove(k);
                    }
                    M7PrefOp::PutInt(k, v) => prefs.put_int(k, *v),
                    M7PrefOp::PutLong(k, v) => prefs.put_long(k, *v),
                    M7PrefOp::PutFloat(k, v) => prefs.put_float(k, *v),
                    M7PrefOp::PutBoolean(k, v) => prefs.put_bool(k, *v),
                    M7PrefOp::Remove(k) => {
                        prefs.remove(k);
                    }
                    M7PrefOp::Clear => prefs.clear(),
                }
            }
            if let Err(e) = prefs.commit() {
                let _ = writeln!(self.out, "W/SharedPreferences: save failed: {e}");
            }
        }
        let listeners = self
            .m7
            .pref_listeners
            .get(&(pkg.clone(), pref_name.clone()))
            .cloned()
            .unwrap_or_default();
        if !listeners.is_empty() {
            let sp = alloc_obj(Object {
                class: "Landroid/content/SharedPreferencesImpl;".into(),
                ..Default::default()
            });
            let pkg_val = self.make_string(pkg.clone());
            let name_val = self.make_string(pref_name.clone());
            self.field_set(&sp, "_m7_pkg", pkg_val);
            self.field_set(&sp, "_m7_name", name_val);
            for op in &ed.ops {
                let key = match op {
                    M7PrefOp::PutString(k, _)
                    | M7PrefOp::PutInt(k, _)
                    | M7PrefOp::PutLong(k, _)
                    | M7PrefOp::PutFloat(k, _)
                    | M7PrefOp::PutBoolean(k, _)
                    | M7PrefOp::Remove(k) => Some(k.clone()),
                    M7PrefOp::Clear => None,
                };
                let key_val = match &key {
                    Some(k) => self.make_string(k.clone()),
                    None => Value::Null,
                };
                for l in &listeners {
                    let lclass = match l {
                        Value::Object(o) => o.borrow().class.clone(),
                        _ => continue,
                    };
                    let _ = self.call_method(
                        &lclass,
                        "onSharedPreferenceChanged",
                        "(Landroid/content/SharedPreferences;Ljava/lang/String;)V",
                        &[l.clone(), sp.clone(), key_val.clone()],
                    );
                }
            }
        }
        if let Some(ed_mut) = self.m7.editors.get_mut(&ptr) {
            ed_mut.ops.clear();
        }
    }

    fn m7_notification_package(&self, receiver: &Value) -> String {
        self.m7_field_str(receiver, "packageName")
            .unwrap_or_else(|| self.m7_package(None))
    }

    fn m7_java_channel(&self, ch: &Value) -> Option<crate::permissions::NotificationChannel> {
        let id = self.m7_field_str(ch, "id")?;
        if id.is_empty() {
            return None;
        }
        let name = self
            .m7_field_str(ch, "name")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| id.clone());
        let importance = self.m7_field_i32(ch, "importance").unwrap_or(3);
        let mut channel = crate::permissions::NotificationChannel::new(&id, &name, importance).ok()?;
        if let Some(desc) = self.m7_field_str(ch, "description") {
            if !desc.is_empty() {
                channel = channel.with_description(&desc);
            }
        }
        if let Some(badge) = self.m7_field_bool(ch, "showBadge") {
            channel = channel.with_badge(badge);
        }
        Some(channel)
    }

    fn m7_java_notification(
        &self,
        id: i32,
        notif: &Value,
    ) -> Option<crate::permissions::Notification> {
        let channel = self.m7_field_str(notif, "channelId")?;
        if channel.is_empty() {
            return None;
        }
        let title = self.m7_field_str(notif, "contentTitle").unwrap_or_default();
        let text = self.m7_field_str(notif, "contentText").unwrap_or_default();
        let priority = self.m7_field_i32(notif, "priority").unwrap_or(0);
        let when = self.m7_field_i64(notif, "when").unwrap_or(0).max(0) as u64;
        let ongoing = self.m7_field_bool(notif, "ongoing").unwrap_or(false);
        let auto_cancel = self.m7_field_bool(notif, "autoCancel").unwrap_or(false);
        let builder = crate::permissions::Notification::builder(&channel)
            .id(id.max(0) as u32)
            .title(&title)
            .text(&text)
            .priority(priority)
            .when(when)
            .ongoing(ongoing)
            .auto_cancel(auto_cancel);
        builder.build().ok()
    }

    fn m7_notification_native(
        &mut self,
        receiver: &Value,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        let package = self.m7_notification_package(receiver);
        if !self.m7.notifications.contains_key(&package) {
            self.m7.notifications.insert(
                package.clone(),
                crate::permissions::NotificationManager::new(&package),
            );
        }
        match (name, proto) {
            ("createNotificationChannel", "(Landroid/app/NotificationChannel;)V") => {
                let Some(ch_val) = args.get(1) else {
                    return Ok(None);
                };
                let Some(channel) = self.m7_java_channel(ch_val) else {
                    return Ok(None);
                };
                let id = channel.id.clone();
                let res = self
                    .m7
                    .notifications
                    .get_mut(&package)
                    .unwrap()
                    .create_notification_channel(channel);
                match res {
                    Ok(()) => {
                        let _ = writeln!(self.out, "I/NotificationManager: channel {id}");
                        Ok(Some(Some(Value::Null)))
                    }
                    Err(e) => {
                        let _ = writeln!(self.out, "W/NotificationManager: channel {id}: {e}");
                        Ok(None)
                    }
                }
            }
            ("notify", "(ILandroid/app/Notification;)V")
            | ("notify", "(Ljava/lang/String;ILandroid/app/Notification;)V") => {
                let (tag, id, notif_val) = if proto.starts_with("(I") {
                    (String::new(), m7_arg_i32(args, 1), args.get(2))
                } else {
                    (
                        self.arg_text(args, 1),
                        m7_arg_i32(args, 2),
                        args.get(3),
                    )
                };
                let Some(notif_val) = notif_val else {
                    return Ok(None);
                };
                let Some(notification) = self.m7_java_notification(id, notif_val) else {
                    return Ok(None);
                };
                let channel = notification.channel.clone();
                match self.m7.notifications.get_mut(&package).unwrap().notify(notification) {
                    Ok(()) => {
                        let _ = writeln!(
                            self.out,
                            "I/NotificationManager: notify id={id} tag={tag:?} channel={channel}"
                        );
                        Ok(Some(Some(Value::Null)))
                    }
                    Err(e) => {
                        let _ = writeln!(self.out, "W/NotificationManager: notify id={id}: {e}");
                        Ok(None)
                    }
                }
            }
            ("cancel", "(I)V") | ("cancel", "(Ljava/lang/String;I)V") => {
                let id = if proto == "(I)V" {
                    m7_arg_i32(args, 1)
                } else {
                    m7_arg_i32(args, 2)
                };
                let removed = self
                    .m7
                    .notifications
                    .get_mut(&package)
                    .unwrap()
                    .cancel(id.max(0) as u32);
                let _ = writeln!(self.out, "I/NotificationManager: cancel id={id} removed={removed}");
                Ok(Some(Some(Value::Null)))
            }
            ("cancelAll", "()V") => {
                let n = self.m7.notifications.get_mut(&package).unwrap().cancel_all();
                let _ = writeln!(self.out, "I/NotificationManager: cancelAll removed={n}");
                Ok(Some(Some(Value::Null)))
            }
            ("deleteNotificationChannel", "(Ljava/lang/String;)V") => {
                let id = self.arg_text(args, 1);
                let removed = self
                    .m7
                    .notifications
                    .get_mut(&package)
                    .unwrap()
                    .delete_notification_channel(&id);
                let _ = writeln!(
                    self.out,
                    "I/NotificationManager: deleteChannel {id} removed={removed}"
                );
                Ok(Some(Some(Value::Null)))
            }
            ("areNotificationsEnabled", "()Z") => {
                let enabled = self
                    .m7
                    .notifications
                    .get(&package)
                    .map(|m| m.notifications_enabled())
                    .unwrap_or(true);
                Ok(Some(Some(Value::Int(enabled as i32))))
            }
            ("setNotificationsEnabled", "(Z)V") => {
                let enabled = m7_arg_i32(args, 1) != 0;
                self.m7
                    .notifications
                    .get_mut(&package)
                    .unwrap()
                    .set_notifications_enabled(enabled);
                Ok(Some(Some(Value::Null)))
            }
            ("getActiveNotificationCount", "()I") => {
                let n = self
                    .m7
                    .notifications
                    .get(&package)
                    .map(|m| m.active_count() as i32)
                    .unwrap_or(0);
                Ok(Some(Some(Value::Int(n))))
            }
            _ => Ok(None),
        }
    }

    fn m7_json_obj(&mut self, value: crate::storage::JsonValue) -> Value {
        let class = if matches!(value, crate::storage::JsonValue::Array(_)) {
            "Lorg/json/JSONArray;"
        } else {
            "Lorg/json/JSONObject;"
        };
        let obj = alloc_obj(Object {
            class: class.into(),
            ..Default::default()
        });
        if let Value::Object(o) = &obj {
            self.m7.json.insert(Rc::as_ptr(o) as usize, value);
        }
        obj
    }

    fn m7_json_from_java(&self, v: &Value) -> crate::storage::JsonValue {
        use crate::storage::JsonValue as J;
        match v {
            Value::Null => J::Null,
            Value::Int(i) => J::int(*i as i64),
            Value::Long(l) => J::int(*l),
            Value::Float(f) => J::float(*f as f64),
            Value::Double(d) => J::float(*d),
            Value::Object(o) => {
                let b = o.borrow();
                if let Some(s) = &b.string {
                    return J::string(s.clone());
                }
                let ptr = Rc::as_ptr(o) as usize;
                if let Some(j) = self.m7.json.get(&ptr) {
                    return j.clone();
                }
                let raw = b.fields.get("value").cloned();
                match b.class.as_str() {
                    "Ljava/lang/Boolean;" => J::Bool(match raw {
                        Some(Value::Int(i)) => i != 0,
                        _ => false,
                    }),
                    "Ljava/lang/Integer;" | "Ljava/lang/Long;" => J::int(match raw {
                        Some(Value::Int(i)) => i as i64,
                        Some(Value::Long(l)) => l,
                        _ => 0,
                    }),
                    "Ljava/lang/Float;" | "Ljava/lang/Double;" => J::float(match raw {
                        Some(Value::Float(f)) => f as f64,
                        Some(Value::Double(d)) => d,
                        Some(Value::Int(i)) => i as f64,
                        Some(Value::Long(l)) => l as f64,
                        _ => 0.0,
                    }),
                    _ => J::Null,
                }
            }
        }
    }

    fn m7_json_to_java_value(&mut self, v: &crate::storage::JsonValue) -> VRes<Value> {
        use crate::storage::JsonValue as J;
        match v {
            J::Null => Ok(Value::Null),
            J::Bool(b) => {
                let obj = self.new_object("Ljava/lang/Boolean;")?;
                self.field_set(&obj, "value", Value::Int(*b as i32));
                Ok(obj)
            }
            J::Number(crate::storage::JsonNumber::Int(i)) => {
                let obj = self.new_object("Ljava/lang/Integer;")?;
                self.field_set(&obj, "value", Value::Int(*i as i32));
                Ok(obj)
            }
            J::Number(crate::storage::JsonNumber::Float(f)) => {
                let obj = self.new_object("Ljava/lang/Double;")?;
                self.field_set(&obj, "value", Value::Double(*f));
                Ok(obj)
            }
            J::String(s) => Ok(self.make_string(s.clone())),
            J::Array(_) | J::Object(_) => Ok(self.m7_json_obj(v.clone())),
        }
    }

    fn m7_json_exception(&self, message: &str) -> Fault {
        Fault::Exc(throwable_with("Lorg/json/JSONException;", message))
    }

    fn m7_json_native(
        &mut self,
        receiver: &Value,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        use crate::storage::JsonValue as J;
        let Value::Object(o) = receiver else {
            return Ok(None);
        };
        let ptr = Rc::as_ptr(o) as usize;
        let class = o.borrow().class.clone();
        let is_object = class == "Lorg/json/JSONObject;";
        let is_array = class == "Lorg/json/JSONArray;";
        if !is_object && !is_array {
            return Ok(None);
        }
        if name == "<init>" {
            let state = match proto {
                "()V" => {
                    if is_object {
                        J::Object(Vec::new())
                    } else {
                        J::Array(Vec::new())
                    }
                }
                "(Ljava/lang/String;)V" => {
                    let text = self.arg_text(args, 1);
                    match J::parse(&text) {
                        Ok(v) => {
                            if is_array && !matches!(v, J::Array(_)) {
                                return Err(self.m7_json_exception("Not a JSONArray"));
                            }
                            if is_object && !matches!(v, J::Object(_)) {
                                return Err(self.m7_json_exception("Not a JSONObject"));
                            }
                            v
                        }
                        Err(e) => return Err(self.m7_json_exception(&e.message)),
                    }
                }
                _ => return Ok(None),
            };
            self.m7.json.insert(ptr, state);
            return Ok(Some(Some(Value::Null)));
        }
        if !self.m7.json.contains_key(&ptr) {
            return Ok(None);
        }

        if is_object {
            let key = self.arg_text(args, 1);
            match name {
                "put" if proto.starts_with("(Ljava/lang/String;") => {
                    let rest = proto.trim_start_matches("(Ljava/lang/String;");
                    let arg = args.get(2).unwrap_or(&Value::Null);
                    let val = if rest.starts_with('Z') {
                        J::Bool(matches!(arg, Value::Int(i) if *i != 0))
                    } else if rest.starts_with('I') || rest.starts_with('J') {
                        J::int(match arg {
                            Value::Int(i) => *i as i64,
                            Value::Long(l) => *l,
                            Value::Float(f) => *f as i64,
                            Value::Double(d) => *d as i64,
                            _ => 0,
                        })
                    } else if rest.starts_with('F') || rest.starts_with('D') {
                        J::float(match arg {
                            Value::Int(i) => *i as f64,
                            Value::Long(l) => *l as f64,
                            Value::Float(f) => *f as f64,
                            Value::Double(d) => *d,
                            _ => 0.0,
                        })
                    } else {
                        self.m7_json_from_java(arg)
                    };
                    if let Some(J::Object(entries)) = self.m7.json.get_mut(&ptr) {
                        if let Some(slot) = entries.iter_mut().find(|(k, _)| *k == key) {
                            slot.1 = val;
                        } else {
                            entries.push((key, val));
                        }
                    }
                    return Ok(Some(Some(receiver.clone())));
                }
                "keys" if proto == "()Ljava/util/Iterator;" => {
                    let keys: Vec<String> = self
                        .m7
                        .json
                        .get(&ptr)
                        .and_then(|j| match j {
                            J::Object(entries) => {
                                Some(entries.iter().map(|(k, _)| k.clone()).collect())
                            }
                            _ => None,
                        })
                        .unwrap_or_default();
                    let list = self.new_service_instance("Ljava/util/ArrayList;", "()V", &[])?;
                    for k in keys {
                        let ks = self.make_string(k);
                        self.call_method(
                            "Ljava/util/ArrayList;",
                            "add",
                            "(Ljava/lang/Object;)Z",
                            &[list.clone(), ks],
                        )?;
                    }
                    let it = self
                        .call_method(
                            "Ljava/util/ArrayList;",
                            "iterator",
                            "()Ljava/util/Iterator;",
                            &[list],
                        )?
                        .unwrap_or(Value::Null);
                    return Ok(Some(Some(it)));
                }
                "get" | "opt" if proto == "(Ljava/lang/String;)Ljava/lang/Object;" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.get(&key).cloned());
                    let v = match found {
                        Some(v) => self.m7_json_to_java_value(&v)?,
                        None if name == "get" => {
                            return Err(self.m7_json_exception(&format!("No value for {key}")))
                        }
                        None => Value::Null,
                    };
                    return Ok(Some(Some(v)));
                }
                "getString" if proto == "(Ljava/lang/String;)Ljava/lang/String;" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.get(&key).cloned());
                    return match found {
                        Some(J::String(s)) => Ok(Some(Some(self.make_string(s)))),
                        Some(J::Null) | None => {
                            Err(self.m7_json_exception(&format!("No value for {key}")))
                        }
                        _ => Err(self.m7_json_exception(&format!("Value for {key} is not a String"))),
                    };
                }
                "optString" if proto == "(Ljava/lang/String;)Ljava/lang/String;"
                    || proto == "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;" =>
                {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.get(&key).cloned());
                    let fallback = if proto.contains(';') && args.len() > 2 {
                        args.get(2).cloned().unwrap_or(Value::Null)
                    } else {
                        self.make_string(String::new())
                    };
                    return Ok(Some(Some(match found {
                        Some(J::String(s)) => self.make_string(s),
                        Some(J::Number(crate::storage::JsonNumber::Int(i))) => {
                            self.make_string(i.to_string())
                        }
                        Some(J::Number(crate::storage::JsonNumber::Float(f))) => {
                            self.make_string(f.to_string())
                        }
                        Some(J::Bool(b)) => self.make_string(b.to_string()),
                        _ => fallback,
                    })));
                }
                "getInt" | "optInt" | "getLong" | "optLong" | "getDouble" | "optDouble" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.get(&key).cloned());
                    let is_opt = name.starts_with("opt");
                    let v = match found {
                        Some(J::Number(n)) => n,
                        Some(J::String(s)) => {
                            if name.contains("Double") {
                                match s.trim().parse::<f64>() {
                                    Ok(f) => crate::storage::JsonNumber::Float(f),
                                    Err(_) => return Err(self.m7_json_exception("not a number")),
                                }
                            } else {
                                match s.trim().parse::<i64>() {
                                    Ok(i) => crate::storage::JsonNumber::Int(i),
                                    Err(_) => return Err(self.m7_json_exception("not a number")),
                                }
                            }
                        }
                        Some(J::Bool(b)) => crate::storage::JsonNumber::Int(b as i64),
                        None if is_opt => {
                            let default = match args.get(2) {
                                Some(v) => self.m7_json_from_java(v),
                                None => J::Null,
                            };
                            return Ok(Some(Some(match name {
                                "optInt" => Value::Int(
                                    default.as_i64().unwrap_or(0) as i32,
                                ),
                                "optLong" => Value::Long(default.as_i64().unwrap_or(0)),
                                "optDouble" => {
                                    Value::Double(default.as_f64().unwrap_or(0.0))
                                }
                                _ => Value::Int(0),
                            })));
                        }
                        _ => return Err(self.m7_json_exception(&format!("No value for {key}"))),
                    };
                    let out = match name {
                        "getInt" => Value::Int(v.as_i64().unwrap_or(0) as i32),
                        "optInt" => Value::Int(v.as_i64().unwrap_or(0) as i32),
                        "getLong" => Value::Long(v.as_i64().unwrap_or(0)),
                        "optLong" => Value::Long(v.as_i64().unwrap_or(0)),
                        _ => Value::Double(v.as_f64()),
                    };
                    return Ok(Some(Some(out)));
                }
                "getBoolean" | "optBoolean" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.get(&key).cloned());
                    let value = match found {
                        Some(J::Bool(b)) => Some(b),
                        Some(J::String(s)) => Some(s.eq_ignore_ascii_case("true")),
                        Some(J::Number(n)) => Some(n.as_f64() != 0.0),
                        _ => None,
                    };
                    return Ok(Some(Some(Value::Int(match value {
                        Some(b) => b as i32,
                        None if name == "optBoolean" => {
                            if proto.contains(';') && args.len() > 2 {
                                m7_arg_i32(args, 2)
                            } else {
                                0
                            }
                        }
                        None => return Err(self.m7_json_exception(&format!("No value for {key}"))),
                    }))));
                }
                "getJSONObject" | "optJSONObject" | "getJSONArray" | "optJSONArray" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.get(&key).cloned());
                    return match found {
                        Some(v @ J::Object(_)) if name.ends_with("JSONObject") => {
                            Ok(Some(Some(self.m7_json_obj(v))))
                        }
                        Some(v @ J::Array(_)) if name.ends_with("JSONArray") => {
                            Ok(Some(Some(self.m7_json_obj(v))))
                        }
                        _ if name.starts_with("opt") => Ok(Some(Some(Value::Null))),
                        _ => Err(self.m7_json_exception(&format!("No value for {key}"))),
                    };
                }
                "has" if proto == "(Ljava/lang/String;)Z" => {
                    let has = self.m7.json.get(&ptr).and_then(|j| j.get(&key)).is_some();
                    return Ok(Some(Some(Value::Int(has as i32))));
                }
                "isNull" if proto == "(Ljava/lang/String;)Z" => {
                    let is_null = matches!(
                        self.m7.json.get(&ptr).and_then(|j| j.get(&key)),
                        None | Some(J::Null)
                    );
                    return Ok(Some(Some(Value::Int(is_null as i32))));
                }
                "remove" if proto == "(Ljava/lang/String;)Ljava/lang/Object;" => {
                    let old = match self.m7.json.get_mut(&ptr) {
                        Some(J::Object(entries)) => entries
                            .iter()
                            .position(|(k, _)| *k == key)
                            .map(|idx| entries.remove(idx).1),
                        _ => None,
                    };
                    let v = match old {
                        Some(v) => self.m7_json_to_java_value(&v)?,
                        None => Value::Null,
                    };
                    return Ok(Some(Some(v)));
                }
                "length" if proto == "()I" => {
                    let n = self.m7.json.get(&ptr).map(|j| j.len()).unwrap_or(0) as i32;
                    return Ok(Some(Some(Value::Int(n))));
                }
                "toString" if proto == "()Ljava/lang/String;" => {
                    let text = self
                        .m7
                        .json
                        .get(&ptr)
                        .map(|j| j.to_json_string())
                        .unwrap_or_else(|| "{}".to_string());
                    return Ok(Some(Some(self.make_string(text))));
                }
                _ => {}
            }
        } else {
            let index = m7_arg_i32(args, 1).max(0) as usize;
            match name {
                "put" if proto == "(ILjava/lang/Object;)Lorg/json/JSONArray;" => {
                    let val = self.m7_json_from_java(args.get(2).unwrap_or(&Value::Null));
                    if let Some(J::Array(items)) = self.m7.json.get_mut(&ptr) {
                        if index < items.len() {
                            items[index] = val;
                        } else {
                            items.push(val);
                        }
                    }
                    return Ok(Some(Some(receiver.clone())));
                }
                "put" => {
                    let val = self.m7_json_from_java(args.get(1).unwrap_or(&Value::Null));
                    if let Some(J::Array(items)) = self.m7.json.get_mut(&ptr) {
                        items.push(val);
                    }
                    return Ok(Some(Some(receiver.clone())));
                }
                "get" | "opt" if proto == "(I)Ljava/lang/Object;" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.index(index)).cloned();
                    let v = match found {
                        Some(v) => self.m7_json_to_java_value(&v)?,
                        None if name == "get" => {
                            return Err(self.m7_json_exception(&format!("Index {index} out of range")))
                        }
                        None => Value::Null,
                    };
                    return Ok(Some(Some(v)));
                }
                "getString" if proto == "(I)Ljava/lang/String;" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.index(index)).cloned();
                    return match found {
                        Some(J::String(s)) => Ok(Some(Some(self.make_string(s)))),
                        _ => Err(self.m7_json_exception(&format!("No value for index {index}"))),
                    };
                }
                "optString" if proto == "(I)Ljava/lang/String;"
                    || proto == "(ILjava/lang/String;)Ljava/lang/String;" =>
                {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.index(index)).cloned();
                    let fallback = if args.len() > 2 {
                        args.get(2).cloned().unwrap_or(Value::Null)
                    } else {
                        Value::Null
                    };
                    return Ok(Some(Some(match found {
                        Some(J::String(s)) => self.make_string(s),
                        Some(J::Number(n)) => self.make_string(n.as_f64().to_string()),
                        Some(J::Bool(b)) => self.make_string(b.to_string()),
                        _ => fallback,
                    })));
                }
                "getInt" | "optInt" | "getLong" | "optLong" | "getDouble" | "optDouble" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.index(index)).cloned();
                    let v = match found {
                        Some(J::Number(n)) => n,
                        Some(J::String(s)) => {
                            if name.contains("Double") {
                                s.trim()
                                    .parse::<f64>()
                                    .map(crate::storage::JsonNumber::Float)
                                    .unwrap_or(crate::storage::JsonNumber::Float(0.0))
                            } else {
                                s.trim()
                                    .parse::<i64>()
                                    .map(crate::storage::JsonNumber::Int)
                                    .unwrap_or(crate::storage::JsonNumber::Int(0))
                            }
                        }
                        Some(J::Bool(b)) => crate::storage::JsonNumber::Int(b as i64),
                        None if name.starts_with("opt") => crate::storage::JsonNumber::Int(0),
                        _ => return Err(self.m7_json_exception(&format!("No value for index {index}"))),
                    };
                    let out = match name {
                        "getInt" | "optInt" => Value::Int(v.as_i64().unwrap_or(0) as i32),
                        "getLong" | "optLong" => Value::Long(v.as_i64().unwrap_or(0)),
                        _ => Value::Double(v.as_f64()),
                    };
                    return Ok(Some(Some(out)));
                }
                "getBoolean" | "optBoolean" | "isNull" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.index(index)).cloned();
                    let out = match name {
                        "isNull" => Value::Int(matches!(found, None | Some(J::Null)) as i32),
                        _ => Value::Int(match found {
                            Some(J::Bool(b)) => b as i32,
                            Some(J::String(s)) => s.eq_ignore_ascii_case("true") as i32,
                            Some(J::Number(n)) => (n.as_f64() != 0.0) as i32,
                            _ => 0,
                        }),
                    };
                    return Ok(Some(Some(out)));
                }
                "getJSONObject" | "optJSONObject" | "getJSONArray" | "optJSONArray" => {
                    let found = self.m7.json.get(&ptr).and_then(|j| j.index(index)).cloned();
                    return match found {
                        Some(v @ J::Object(_)) if name.ends_with("JSONObject") => {
                            Ok(Some(Some(self.m7_json_obj(v))))
                        }
                        Some(v @ J::Array(_)) if name.ends_with("JSONArray") => {
                            Ok(Some(Some(self.m7_json_obj(v))))
                        }
                        _ if name.starts_with("opt") => Ok(Some(Some(Value::Null))),
                        _ => Err(self.m7_json_exception(&format!("No value for index {index}"))),
                    };
                }
                "length" if proto == "()I" => {
                    let n = self.m7.json.get(&ptr).map(|j| j.len()).unwrap_or(0) as i32;
                    return Ok(Some(Some(Value::Int(n))));
                }
                "toString" if proto == "()Ljava/lang/String;" => {
                    let text = self
                        .m7
                        .json
                        .get(&ptr)
                        .map(|j| j.to_json_string())
                        .unwrap_or_else(|| "[]".to_string());
                    return Ok(Some(Some(self.make_string(text))));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    /// M7 host-backed Android methods: permissions, notifications,
    /// SharedPreferences, and org.json. Runs before Java stub resolution so
    /// real framework behaviour replaces the bundled stubs; returns `None`
    /// for anything unrecognized so the stub body stays in charge.
    fn try_m7_host_native(
        &mut self,
        decl_class: &str,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        let receiver = match args.first() {
            Some(Value::Object(o)) => {
                let rc = o.borrow().class.clone();
                let _ = decl_class;
                rc
            }
            _ => return Ok(None),
        };
        if receiver == "Lorg/json/JSONObject;" || receiver == "Lorg/json/JSONArray;" {
            return self.m7_json_native(&args[0], name, proto, args);
        }
        if self.is_assignable(&receiver, "Landroid/app/Activity;")
            && name == "findViewById"
            && proto == "(I)Landroid/view/View;"
        {
            let id = match args.get(1) {
                Some(Value::Int(i)) => *i,
                Some(Value::Long(l)) => *l as i32,
                _ => return Ok(None),
            };
            let content = self
                .get_object_field(
                    &args[0],
                    "Landroid/app/Activity;->contentView:Landroid/view/View;",
                )
                .unwrap_or(Value::Null);
            if id as u32 == 0x0102_0002 {
                return Ok(Some(Some(content)));
            }
            let found = match &content {
                Value::Object(o) => {
                    let cls = o.borrow().class.clone();
                    self.call_method(
                        &cls,
                        "findViewById",
                        "(I)Landroid/view/View;",
                        &[content.clone(), Value::Int(id)],
                    )?
                    .unwrap_or(Value::Null)
                }
                _ => Value::Null,
            };
            if matches!(found, Value::Null) {
                let _ = writeln!(
                    self.out,
                    "W/MINIDEX: Activity.findViewById(0x{:08x}) -> null",
                    id as u32
                );
            }
            return Ok(Some(Some(found)));
        }
        if self.is_assignable(&receiver, "Landroid/app/Dialog;") {
            match (name, proto) {
                ("setContentView", "(I)V") => {
                    self.native_dialog_set_content_view(args)?;
                    return Ok(Some(Some(Value::Null)));
                }
                ("findViewById", "(I)Landroid/view/View;") => {
                    let id = match args.get(1) {
                        Some(Value::Int(i)) => *i,
                        Some(Value::Long(l)) => *l as i32,
                        _ => return Ok(None),
                    };
                    let content = self
                        .get_object_field(
                            &args[0],
                            "Landroid/app/Dialog;->contentView:Landroid/view/View;",
                        )
                        .unwrap_or(Value::Null);
                    let found = match &content {
                        Value::Object(o) => {
                            let cls = o.borrow().class.clone();
                            self.call_method(
                                &cls,
                                "findViewById",
                                "(I)Landroid/view/View;",
                                &[content.clone(), Value::Int(id)],
                            )?
                            .unwrap_or(Value::Null)
                        }
                        _ => Value::Null,
                    };
                    if matches!(found, Value::Null) {
                        let _ = writeln!(
                            self.out,
                            "W/MINIDEX: Dialog.findViewById(0x{:08x}) -> null",
                            id as u32
                        );
                    }
                    return Ok(Some(Some(found)));
                }
                _ => {}
            }
        }
        if self.is_assignable(&receiver, "Landroid/content/ClipboardManager;")
            || self.is_assignable(&receiver, "Landroid/text/ClipboardManager;")
        {
            match (name, proto) {
                ("getText", "()Ljava/lang/CharSequence;") => {
                    let text = match &self.m7.clipboard {
                        Some(s) => string_value(s.clone()),
                        None => Value::Null,
                    };
                    return Ok(Some(Some(text)));
                }
                ("setText", "(Ljava/lang/CharSequence;)V") => {
                    let s = args.get(1).map(|v| self.as_text(v)).unwrap_or_default();
                    self.m7.clipboard = Some(s);
                    return Ok(Some(Some(Value::Null)));
                }
                ("getPrimaryClip", "()Landroid/content/ClipData;") => {
                    return Ok(Some(Some(Value::Null)));
                }
                ("setPrimaryClip", "(Landroid/content/ClipData;)V") => {
                    return Ok(Some(Some(Value::Null)));
                }
                ("clearPrimaryClip", "()V") => {
                    self.m7.clipboard = None;
                    return Ok(Some(Some(Value::Null)));
                }
                _ => {}
            }
        }
        if receiver == "Landroid/content/SharedPreferencesImpl;" {
            return self.m7_shared_pref_native(&args[0], name, proto, args);
        }
        if receiver == "Landroid/content/SharedPreferencesImpl$EditorImpl;"
            || receiver == "Landroid/content/SharedPreferences$Editor;"
        {
            return self.m7_editor_native(&args[0], name, proto, args);
        }
        if self.is_assignable(&receiver, "Landroid/app/NotificationManager;") {
            return self.m7_notification_native(&args[0], name, proto, args);
        }
        if self.is_assignable(&receiver, "Landroid/content/Context;") {
            match (name, proto) {
                ("getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;") => {
                    if self.arg_text(args, 1) == "power" {
                        let pm = self.new_object("Landroid/os/PowerManager;")?;
                        return Ok(Some(Some(pm)));
                    }
                }
                ("checkSelfPermission", "(Ljava/lang/String;)I")
                | ("checkCallingOrSelfPermission", "(Ljava/lang/String;)I") => {
                    let pkg = self.m7_package(Some(&args[0]));
                    let perm = self.arg_text(args, 1);
                    let code = self.m7_check_permission(&pkg, &perm, true);
                    let _ = writeln!(self.out, "I/Permissions: checkSelfPermission {perm} -> {code}");
                    return Ok(Some(Some(Value::Int(code))));
                }
                ("checkPermission", "(Ljava/lang/String;II)I") => {
                    let pkg = self.m7_package(Some(&args[0]));
                    let perm = self.arg_text(args, 1);
                    let code = self.m7_check_permission(&pkg, &perm, true);
                    let _ = writeln!(self.out, "I/Permissions: checkPermission {perm} -> {code}");
                    return Ok(Some(Some(Value::Int(code))));
                }
                (
                    "getSharedPreferences",
                    "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
                ) => {
                    return self.m7_context_shared_prefs(&args[0], args);
                }
                (
                    "requestPermissions",
                    "([Ljava/lang/String;I)V",
                ) if self.is_assignable(&receiver, "Landroid/app/Activity;") => {
                    return self.m7_request_permissions(&args[0], args);
                }
                ("shouldShowRequestPermissionRationale", "(Ljava/lang/String;)Z")
                    if self.is_assignable(&receiver, "Landroid/app/Activity;") =>
                {
                    let pkg = self.m7_package(Some(&args[0]));
                    self.m7_ensure_permissions(&pkg);
                    let perm = self.arg_text(args, 1);
                    let norm = crate::permissions::normalize_permission(&perm);
                    let show = self
                        .m7
                        .controller
                        .as_ref()
                        .map(|c| c.should_show_request_permission_rationale(&pkg, &norm))
                        .unwrap_or(false);
                    return Ok(Some(Some(Value::Int(show as i32))));
                }
                _ => {}
            }
        }
        if self.is_assignable(&receiver, "Landroid/content/pm/PackageManager;") {
            match (name, proto) {
                ("checkPermission", "(Ljava/lang/String;Ljava/lang/String;)I") => {
                    let perm = self.arg_text(args, 1);
                    let pkg = self.arg_text(args, 2);
                    let pkg = if pkg.is_empty() {
                        self.m7_package(Some(&args[0]))
                    } else {
                        pkg
                    };
                    let code = self.m7_check_permission(&pkg, &perm, false);
                    let _ = writeln!(
                        self.out,
                        "I/Permissions: PackageManager.checkPermission {pkg} {perm} -> {code}"
                    );
                    return Ok(Some(Some(Value::Int(code))));
                }
                ("checkSelfPermission", "(Ljava/lang/String;)I") => {
                    let pkg = self.m7_package(Some(&args[0]));
                    let perm = self.arg_text(args, 1);
                    let code = self.m7_check_permission(&pkg, &perm, true);
                    let _ = writeln!(
                        self.out,
                        "I/Permissions: PackageManager.checkSelfPermission {perm} -> {code}"
                    );
                    return Ok(Some(Some(Value::Int(code))));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    /// Host-backed Android service stubs (`PackageManager`, `ActivityManager`,
    /// `WindowManager`/`Display`). They answer from the manifest attached via
    /// [`Vm::attach_manifest`]; without one they return `Ok(None)` so bare-DEX
    /// runs keep the bundled Java stub behaviour.
    fn try_services_native(
        &mut self,
        class: &str,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        if let Some(r) = self.try_platform_services_native(class, name, proto, args)? {
            return Ok(Some(r));
        }
        if self.manifest.is_none() {
            return Ok(None);
        }
        if name == "startActivity"
            && (proto == "(Landroid/content/Intent;)V"
                || proto == "(Landroid/content/Intent;Landroid/os/Bundle;)V")
        {
            if self.service_receiver_ok(class, args, "Landroid/content/Context;") {
                if let Some(intent) = args.get(1) {
                    if let Some(component) = self.explicit_intent_component(intent) {
                        let target_pkg =
                            component.split('/').next().unwrap_or_default().to_string();
                        let class_name =
                            component.split_once('/').map(|(_, c)| c).unwrap_or("");
                        let class_desc = format!("L{};", class_name.replace('.', "/"));
                        if target_pkg == self.manifest_package() || self.has_class(&class_desc) {
                            let _ = writeln!(self.out, "I/MINIDEX: startActivity {component}");
                            self.pending_launch = Some(intent.clone());
                            return Ok(Some(Some(Value::Null)));
                        }
                    }
                }
            }
            return Ok(None);
        }
        match (name, proto) {
            (
                "getPackageInfo",
                "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
            )
            | (
                "getPackageInfo",
                "(Ljava/lang/String;Landroid/content/pm/PackageManager$PackageInfoFlags;)Landroid/content/pm/PackageInfo;",
            ) => {
                if !self.service_receiver_ok(class, args, "Landroid/content/pm/PackageManager;") {
                    return Ok(None);
                }
                let pkg = self.arg_text(args, 1);
                if pkg != self.manifest_package() {
                    return Err(self.name_not_found(&pkg));
                }
                let info = self.build_package_info()?;
                Ok(Some(Some(info)))
            }
            (
                "getApplicationInfo",
                "(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;",
            )
            | (
                "getApplicationInfo",
                "(Ljava/lang/String;Landroid/content/pm/PackageManager$ApplicationInfoFlags;)Landroid/content/pm/ApplicationInfo;",
            ) => {
                if !self.service_receiver_ok(class, args, "Landroid/content/pm/PackageManager;") {
                    return Ok(None);
                }
                let pkg = self.arg_text(args, 1);
                if pkg != self.manifest_package() {
                    return Err(self.name_not_found(&pkg));
                }
                let info = self.build_application_info()?;
                Ok(Some(Some(info)))
            }
            (
                "getApplicationLabel",
                "(Landroid/content/pm/ApplicationInfo;)Ljava/lang/CharSequence;",
            ) => {
                if !self.service_receiver_ok(class, args, "Landroid/content/pm/PackageManager;") {
                    return Ok(None);
                }
                if !matches!(args.get(1), Some(Value::Object(_))) {
                    return Err(Fault::Exc(throwable("Ljava/lang/NullPointerException;")));
                }
                let label = self.application_label();
                Ok(Some(Some(self.make_string(label))))
            }
            (
                "getLaunchIntentForPackage",
                "(Ljava/lang/String;)Landroid/content/Intent;",
            ) => {
                if !self.service_receiver_ok(class, args, "Landroid/content/pm/PackageManager;") {
                    return Ok(None);
                }
                let pkg = self.arg_text(args, 1);
                if pkg != self.manifest_package() {
                    return Ok(Some(Some(Value::Null)));
                }
                let Some(activity) = self
                    .manifest
                    .as_ref()
                    .and_then(|m| m.main_activity.clone())
                else {
                    return Ok(Some(Some(Value::Null)));
                };
                let intent = self.build_launch_intent(&pkg, &activity)?;
                Ok(Some(Some(intent)))
            }
            ("hasSystemFeature", "(Ljava/lang/String;)Z") => {
                if !self.service_receiver_ok(class, args, "Landroid/content/pm/PackageManager;") {
                    return Ok(None);
                }
                let feature = self.arg_text(args, 1);
                let supported = matches!(feature.as_str(), "android.hardware.touchscreen");
                Ok(Some(Some(Value::Int(if supported { 1 } else { 0 }))))
            }
            ("isLowRamDevice", "()Z") => {
                if !self.service_receiver_ok(class, args, "Landroid/app/ActivityManager;") {
                    return Ok(None);
                }
                Ok(Some(Some(Value::Int(0))))
            }
            ("getMemoryInfo", "(Landroid/app/ActivityManager$MemoryInfo;)V") => {
                if !self.service_receiver_ok(class, args, "Landroid/app/ActivityManager;") {
                    return Ok(None);
                }
                if let Some(info @ Value::Object(_)) = args.get(1) {
                    let cls = "Landroid/app/ActivityManager$MemoryInfo;";
                    self.fw_put(info, cls, "totalMem", "J", Value::Long(HOST_TOTAL_MEM));
                    self.fw_put(info, cls, "availMem", "J", Value::Long(HOST_AVAIL_MEM));
                    self.fw_put(info, cls, "threshold", "J", Value::Long(HOST_MEM_THRESHOLD));
                    self.fw_put(info, cls, "lowMemory", "Z", Value::Int(0));
                }
                Ok(Some(Some(Value::Null)))
            }
            ("getRunningAppProcesses", "()Ljava/util/List;") => {
                if !self.service_receiver_ok(class, args, "Landroid/app/ActivityManager;") {
                    return Ok(None);
                }
                let pkg = self.make_string(self.manifest_package());
                let proc = self.new_service_instance(
                    "Landroid/app/ActivityManager$RunningAppProcessInfo;",
                    "(Ljava/lang/String;II)V",
                    &[pkg, Value::Int(1), Value::Int(10068)],
                )?;
                let list = self.new_service_instance("Ljava/util/ArrayList;", "()V", &[])?;
                self.call_method(
                    "Ljava/util/ArrayList;",
                    "add",
                    "(Ljava/lang/Object;)Z",
                    &[list.clone(), proc],
                )?;
                Ok(Some(Some(list)))
            }
            ("getDeviceConfigurationInfo", "()Landroid/content/pm/ConfigurationInfo;") => {
                if !self.service_receiver_ok(class, args, "Landroid/app/ActivityManager;") {
                    return Ok(None);
                }
                let ci = self.new_service_instance(
                    "Landroid/content/pm/ConfigurationInfo;",
                    "()V",
                    &[],
                )?;
                let cls = "Landroid/content/pm/ConfigurationInfo;";
                self.fw_put(&ci, cls, "reqGlEsVersion", "I", Value::Int(0x0003_0002));
                self.fw_put(&ci, cls, "reqTouchScreen", "I", Value::Int(3));
                self.fw_put(&ci, cls, "reqKeyboardType", "I", Value::Int(1));
                self.fw_put(&ci, cls, "reqNavigation", "I", Value::Int(1));
                self.fw_put(&ci, cls, "reqInputFeatures", "I", Value::Int(0));
                Ok(Some(Some(ci)))
            }
            ("getDefaultDisplay", "()Landroid/view/Display;") => {
                if !self.service_receiver_ok(class, args, "Landroid/view/WindowManager;") {
                    return Ok(None);
                }
                let display = self.new_service_instance("Landroid/view/Display;", "()V", &[])?;
                Ok(Some(Some(display)))
            }
            ("getMetrics", "(Landroid/util/DisplayMetrics;)V")
            | ("getRealMetrics", "(Landroid/util/DisplayMetrics;)V") => {
                if !self.service_receiver_ok(class, args, "Landroid/view/Display;") {
                    return Ok(None);
                }
                if let Some(dm @ Value::Object(_)) = args.get(1) {
                    let cls = "Landroid/util/DisplayMetrics;";
                    let density = HOST_DISPLAY_DENSITY_DPI as f32 / 160.0;
                    self.fw_put(dm, cls, "widthPixels", "I", Value::Int(HOST_DISPLAY_WIDTH));
                    self.fw_put(dm, cls, "heightPixels", "I", Value::Int(HOST_DISPLAY_HEIGHT));
                    self.fw_put(dm, cls, "density", "F", Value::Float(density));
                    self.fw_put(dm, cls, "densityDpi", "I", Value::Int(HOST_DISPLAY_DENSITY_DPI));
                    self.fw_put(dm, cls, "scaledDensity", "F", Value::Float(density));
                    self.fw_put(dm, cls, "xdpi", "F", Value::Float(HOST_DISPLAY_DENSITY_DPI as f32));
                    self.fw_put(dm, cls, "ydpi", "F", Value::Float(HOST_DISPLAY_DENSITY_DPI as f32));
                }
                Ok(Some(Some(Value::Null)))
            }
            ("getWidth", "()I") => {
                if !self.service_receiver_ok(class, args, "Landroid/view/Display;") {
                    return Ok(None);
                }
                Ok(Some(Some(Value::Int(HOST_DISPLAY_WIDTH))))
            }
            ("getHeight", "()I") => {
                if !self.service_receiver_ok(class, args, "Landroid/view/Display;") {
                    return Ok(None);
                }
                Ok(Some(Some(Value::Int(HOST_DISPLAY_HEIGHT))))
            }
            ("getSize", "(Landroid/graphics/Point;)V")
            | ("getRealSize", "(Landroid/graphics/Point;)V") => {
                if !self.service_receiver_ok(class, args, "Landroid/view/Display;") {
                    return Ok(None);
                }
                if let Some(point @ Value::Object(_)) = args.get(1) {
                    let cls = "Landroid/graphics/Point;";
                    self.fw_put(point, cls, "x", "I", Value::Int(HOST_DISPLAY_WIDTH));
                    self.fw_put(point, cls, "y", "I", Value::Int(HOST_DISPLAY_HEIGHT));
                }
                Ok(Some(Some(Value::Null)))
            }
            _ => Ok(None),
        }
    }

    /// Platform-backed service calls layered ahead of the manifest answers.
    /// Only runs when the opt-in flag is set and the platform is reachable
    /// (Android, or `MINIDEX_PLATFORM_BIN` pointing at a mock dir); every
    /// failure falls back to the manifest arm or the Java stub.
    fn try_platform_services_native(
        &mut self,
        class: &str,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        if !self.platform_services_active() {
            return Ok(None);
        }
        let services = match self.platform_services {
            Some(s) => s,
            None => return Ok(None),
        };
        match (name, proto) {
            (
                "getPackageInfo",
                "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
            )
            | (
                "getPackageInfo",
                "(Ljava/lang/String;Landroid/content/pm/PackageManager$PackageInfoFlags;)Landroid/content/pm/PackageInfo;",
            ) => {
                if !self.service_receiver_ok(class, args, "Landroid/content/pm/PackageManager;") {
                    return Ok(None);
                }
                let pkg = self.arg_text(args, 1);
                if pkg.is_empty() || pkg == self.manifest_package() {
                    return Ok(None);
                }
                match services.package_path(&pkg) {
                    Ok(paths) => {
                        let base = paths.lines().next().unwrap_or_default().to_string();
                        let info = self.build_platform_package_info(&pkg, &base)?;
                        Ok(Some(Some(info)))
                    }
                    Err(_) => Err(self.name_not_found(&pkg)),
                }
            }
            (
                "getApplicationInfo",
                "(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;",
            )
            | (
                "getApplicationInfo",
                "(Ljava/lang/String;Landroid/content/pm/PackageManager$ApplicationInfoFlags;)Landroid/content/pm/ApplicationInfo;",
            ) => {
                if !self.service_receiver_ok(class, args, "Landroid/content/pm/PackageManager;") {
                    return Ok(None);
                }
                let pkg = self.arg_text(args, 1);
                if pkg.is_empty() || pkg == self.manifest_package() {
                    return Ok(None);
                }
                match services.package_path(&pkg) {
                    Ok(paths) => {
                        let base = paths.lines().next().unwrap_or_default().to_string();
                        let info = self.build_platform_application_info(&pkg, &base)?;
                        Ok(Some(Some(info)))
                    }
                    Err(_) => Err(self.name_not_found(&pkg)),
                }
            }
            ("getInstalledPackages", "(I)Ljava/util/List;")
            | (
                "getInstalledPackages",
                "(Landroid/content/pm/PackageManager$PackageInfoFlags;)Ljava/util/List;",
            ) => {
                if !self.service_receiver_ok(class, args, "Landroid/content/pm/PackageManager;") {
                    return Ok(None);
                }
                let names = match services.package_list("") {
                    Ok(names) => names,
                    Err(_) => return Ok(None),
                };
                let list = self.new_service_instance("Ljava/util/ArrayList;", "()V", &[])?;
                for pkg in names {
                    let info = self.build_platform_package_info(&pkg, "")?;
                    self.call_method(
                        "Ljava/util/ArrayList;",
                        "add",
                        "(Ljava/lang/Object;)Z",
                        &[list.clone(), info],
                    )?;
                }
                Ok(Some(Some(list)))
            }
            ("getInstalledApplications", "(I)Ljava/util/List;") => {
                if !self.service_receiver_ok(class, args, "Landroid/content/pm/PackageManager;") {
                    return Ok(None);
                }
                let names = match services.package_list("") {
                    Ok(names) => names,
                    Err(_) => return Ok(None),
                };
                let list = self.new_service_instance("Ljava/util/ArrayList;", "()V", &[])?;
                for pkg in names {
                    let info = self.build_platform_application_info(&pkg, "")?;
                    self.call_method(
                        "Ljava/util/ArrayList;",
                        "add",
                        "(Ljava/lang/Object;)Z",
                        &[list.clone(), info],
                    )?;
                }
                Ok(Some(Some(list)))
            }
            (
                "startActivity",
                "(Landroid/content/Intent;)V",
            )
            | (
                "startActivity",
                "(Landroid/content/Intent;Landroid/os/Bundle;)V",
            ) => {
                if !self.service_receiver_ok(class, args, "Landroid/content/Context;") {
                    return Ok(None);
                }
                let Some(intent) = args.get(1) else {
                    return Ok(None);
                };
                let Some(component) = self.explicit_intent_component(intent) else {
                    return Ok(None);
                };
                if let Err(e) = services.start_activity(&component) {
                    let _ = writeln!(
                        self.out,
                        "W/MINIDEX: startActivity {component}: {e}; using stub no-op"
                    );
                }
                Ok(Some(Some(Value::Null)))
            }
            ("get", "(Ljava/lang/String;)Ljava/lang/String;")
            | ("get", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;")
                if self.is_assignable(class, "Landroid/os/SystemProperties;") =>
            {
                let prop = self.arg_text(args, 0);
                let fallback = args.get(1).map(|v| self.as_text(v)).unwrap_or_default();
                let value = services.getprop(&prop).unwrap_or_else(|e| {
                    let _ = writeln!(self.out, "W/MINIDEX: SystemProperties.get({prop}): {e}");
                    fallback
                });
                Ok(Some(Some(self.make_string(value))))
            }
            ("listServices", "()[Ljava/lang/String;")
            | ("listServices", "(I)[Ljava/lang/String;")
                if self.is_assignable(class, "Landroid/os/ServiceManager;") =>
            {
                let names = match services.service_list() {
                    Ok(names) => names,
                    Err(e) => {
                        let _ = writeln!(
                            self.out,
                            "W/MINIDEX: ServiceManager.listServices: {e}; using stub"
                        );
                        return Ok(None);
                    }
                };
                let items: Vec<Value> = names
                    .into_iter()
                    .map(|n| self.make_string(n))
                    .collect();
                let arr = alloc_obj(Object {
                    class: "[Ljava/lang/String;".into(),
                    array: Some(items),
                    ..Default::default()
                });
                Ok(Some(Some(arr)))
            }
            _ => Ok(None),
        }
    }

    /// Start component string (`pkg/cls`) for an Intent with an explicit
    /// non-null `ComponentName`; `None` keeps the host stub's no-op behavior.
    fn explicit_intent_component(&self, intent: &Value) -> Option<String> {
        let comp = self.get_object_field(
            intent,
            "Landroid/content/Intent;->component:Landroid/content/ComponentName;",
        )?;
        if !matches!(comp, Value::Object(_)) {
            return None;
        }
        let pkg = self.get_string_field(
            &comp,
            "Landroid/content/ComponentName;->packageName:Ljava/lang/String;",
        )?;
        let cls = self.get_string_field(
            &comp,
            "Landroid/content/ComponentName;->className:Ljava/lang/String;",
        )?;
        if pkg.is_empty() || cls.is_empty() {
            return None;
        }
        Some(format!("{pkg}/{cls}"))
    }

    fn build_platform_application_info(&mut self, pkg: &str, path: &str) -> VRes<Value> {
        let cls = "Landroid/content/pm/ApplicationInfo;";
        let pkg_val = self.make_string(pkg.to_string());
        let app = self.new_service_instance(cls, "(Ljava/lang/String;)V", &[pkg_val])?;
        let pkg_val = self.make_string(pkg.to_string());
        self.fw_put(&app, cls, "packageName", "Ljava/lang/String;", pkg_val);
        self.fw_put(&app, cls, "name", "Ljava/lang/String;", self.make_string(pkg.to_string()));
        self.fw_put(
            &app,
            cls,
            "processName",
            "Ljava/lang/String;",
            self.make_string(pkg.to_string()),
        );
        self.fw_put(
            &app,
            cls,
            "dataDir",
            "Ljava/lang/String;",
            self.make_string(format!("/data/data/{pkg}")),
        );
        self.fw_put(&app, cls, "versionCode", "I", Value::Int(0));
        if !path.is_empty() {
            let path_val = self.make_string(path.to_string());
            self.fw_put(&app, cls, "sourceDir", "Ljava/lang/String;", path_val.clone());
            self.fw_put(&app, cls, "publicSourceDir", "Ljava/lang/String;", path_val);
        }
        Ok(app)
    }

    fn build_platform_package_info(&mut self, pkg: &str, path: &str) -> VRes<Value> {
        let cls = "Landroid/content/pm/PackageInfo;";
        let app = self.build_platform_application_info(pkg, path)?;
        let pkg_val = self.make_string(pkg.to_string());
        let info = self.new_service_instance(cls, "(Ljava/lang/String;)V", &[pkg_val])?;
        let pkg_val = self.make_string(pkg.to_string());
        let version_name = self.make_string("0".to_string());
        self.fw_put(&info, cls, "packageName", "Ljava/lang/String;", pkg_val);
        self.fw_put(&info, cls, "versionCode", "I", Value::Int(0));
        self.fw_put(&info, cls, "longVersionCode", "J", Value::Long(0));
        self.fw_put(&info, cls, "versionName", "Ljava/lang/String;", version_name);
        self.fw_put(
            &info,
            cls,
            "applicationInfo",
            "Landroid/content/pm/ApplicationInfo;",
            app,
        );
        Ok(info)
    }

    fn manifest_package(&self) -> String {
        self.manifest
            .as_ref()
            .map(|m| m.package.clone())
            .unwrap_or_default()
    }

    fn application_label(&self) -> String {
        match self.manifest.as_ref() {
            Some(m) => m
                .application_label
                .clone()
                .unwrap_or_else(|| m.package.clone()),
            None => String::new(),
        }
    }

    fn arg_text(&self, args: &[Value], idx: usize) -> String {
        args.get(idx).map(|v| self.as_text(v)).unwrap_or_default()
    }

    /// `class` (the method reference's declaring class) and the receiver must
    /// both be assignable to `target` (the framework service class).
    fn service_receiver_ok(&self, class: &str, args: &[Value], target: &str) -> bool {
        if !self.is_assignable(class, target) {
            return false;
        }
        match args.first() {
            Some(Value::Object(o)) => {
                let rc = o.borrow().class.clone();
                self.is_assignable(&rc, target)
            }
            _ => false,
        }
    }

    /// Write a framework field by its resolved full key
    /// (`Lclass;->name:type`), so guest `iget`/`iput` bytecode sees it.
    fn fw_put(&self, obj: &Value, class: &str, name: &str, ftype: &str, v: Value) {
        let (_, key) = self.resolve_instance_field(class, name, ftype);
        self.field_set(obj, &key, v);
    }

    /// Allocate `class` and run its Java constructor so stub field defaults
    /// and constructor bodies apply before the host overwrites fields.
    fn new_service_instance(
        &mut self,
        class: &str,
        ctor_proto: &str,
        args: &[Value],
    ) -> VRes<Value> {
        let obj = self.new_object(class)?;
        let mut full = Vec::with_capacity(args.len() + 1);
        full.push(obj.clone());
        full.extend_from_slice(args);
        self.call_method(class, "<init>", ctor_proto, &full)?;
        Ok(obj)
    }

    fn name_not_found(&self, name: &str) -> Fault {
        Fault::Exc(throwable_with(
            "Landroid/content/pm/PackageManager$NameNotFoundException;",
            name,
        ))
    }

    fn build_application_info(&mut self) -> VRes<Value> {
        let m = self
            .manifest
            .clone()
            .ok_or_else(|| "no manifest attached to the VM".to_string())?;
        let cls = "Landroid/content/pm/ApplicationInfo;";
        let pkg = self.make_string(m.package.clone());
        let app = self.new_service_instance(cls, "(Ljava/lang/String;)V", &[pkg])?;
        let version_code = m.version_code.unwrap_or(1) as i32;
        let version_name = m.version_name.clone().unwrap_or_else(|| "1.0".to_string());
        let min_sdk = m.min_sdk.unwrap_or(1) as i32;
        let target_sdk = m.target_sdk.or(m.min_sdk).unwrap_or(1) as i32;
        let pkg_val = self.make_string(m.package.clone());
        let label_val = self.make_string(self.application_label());
        let vn_val = self.make_string(version_name);
        let proc_val = self.make_string(m.package.clone());
        let dir_val = self.make_string(format!("/data/data/{}", m.package));
        self.fw_put(&app, cls, "packageName", "Ljava/lang/String;", pkg_val);
        self.fw_put(&app, cls, "name", "Ljava/lang/String;", self.make_string(m.package.clone()));
        self.fw_put(&app, cls, "nonLocalizedLabel", "Ljava/lang/CharSequence;", label_val);
        self.fw_put(&app, cls, "versionCode", "I", Value::Int(version_code));
        self.fw_put(&app, cls, "versionName", "Ljava/lang/String;", vn_val);
        self.fw_put(&app, cls, "minSdkVersion", "I", Value::Int(min_sdk));
        self.fw_put(&app, cls, "targetSdkVersion", "I", Value::Int(target_sdk));
        self.fw_put(&app, cls, "processName", "Ljava/lang/String;", proc_val);
        self.fw_put(&app, cls, "dataDir", "Ljava/lang/String;", dir_val);
        if let Some(path) = self.apk.as_ref().map(|a| a.path.clone()) {
            let val = self.make_string(path);
            self.fw_put(&app, cls, "sourceDir", "Ljava/lang/String;", val.clone());
            self.fw_put(&app, cls, "publicSourceDir", "Ljava/lang/String;", val);
        }
        Ok(app)
    }

    fn build_package_info(&mut self) -> VRes<Value> {
        let m = self
            .manifest
            .clone()
            .ok_or_else(|| "no manifest attached to the VM".to_string())?;
        let cls = "Landroid/content/pm/PackageInfo;";
        let app = self.build_application_info()?;
        let pkg = self.make_string(m.package.clone());
        let info = self.new_service_instance(cls, "(Ljava/lang/String;)V", &[pkg])?;
        let version_code = m.version_code.unwrap_or(1) as i32;
        let version_name = m.version_name.clone().unwrap_or_else(|| "1.0".to_string());
        let min_sdk = m.min_sdk.unwrap_or(1) as i32;
        let target_sdk = m.target_sdk.or(m.min_sdk).unwrap_or(1) as i32;
        let pkg_val = self.make_string(m.package.clone());
        let vn_val = self.make_string(version_name);
        self.fw_put(&info, cls, "packageName", "Ljava/lang/String;", pkg_val);
        self.fw_put(&info, cls, "versionCode", "I", Value::Int(version_code));
        self.fw_put(&info, cls, "longVersionCode", "J", Value::Long(version_code as i64));
        self.fw_put(&info, cls, "versionName", "Ljava/lang/String;", vn_val);
        self.fw_put(&info, cls, "minSdkVersion", "I", Value::Int(min_sdk));
        self.fw_put(&info, cls, "targetSdkVersion", "I", Value::Int(target_sdk));
        self.fw_put(&info, cls, "applicationInfo", "Landroid/content/pm/ApplicationInfo;", app.clone());

        let mut activities = Vec::new();
        let mut services = Vec::new();
        let mut receivers = Vec::new();
        let mut providers = Vec::new();
        for c in &m.components {
            let info_cls = match c.kind {
                ComponentKind::Activity
                | ComponentKind::ActivityAlias
                | ComponentKind::Receiver => "Landroid/content/pm/ActivityInfo;",
                ComponentKind::Service => "Landroid/content/pm/ServiceInfo;",
                ComponentKind::Provider => "Landroid/content/pm/ProviderInfo;",
            };
            let ci = self.new_service_instance(info_cls, "()V", &[])?;
            self.fw_put(&ci, info_cls, "name", "Ljava/lang/String;", self.make_string(c.name.clone()));
            self.fw_put(&ci, info_cls, "packageName", "Ljava/lang/String;", self.make_string(m.package.clone()));
            self.fw_put(&ci, info_cls, "applicationInfo", "Landroid/content/pm/ApplicationInfo;", app.clone());
            if let Some(exported) = c.exported {
                self.fw_put(&ci, info_cls, "exported", "Z", Value::Int(if exported { 1 } else { 0 }));
            }
            match c.kind {
                ComponentKind::Activity | ComponentKind::ActivityAlias => activities.push(ci),
                ComponentKind::Service => services.push(ci),
                ComponentKind::Receiver => receivers.push(ci),
                ComponentKind::Provider => providers.push(ci),
            }
        }
        let arrays = [
            ("activities", "[Landroid/content/pm/ActivityInfo;", activities),
            ("receivers", "[Landroid/content/pm/ActivityInfo;", receivers),
            ("services", "[Landroid/content/pm/ServiceInfo;", services),
            ("providers", "[Landroid/content/pm/ProviderInfo;", providers),
        ];
        for (field, arr_cls, items) in arrays {
            let arr = alloc_obj(Object {
                class: arr_cls.into(),
                array: Some(items),
                ..Default::default()
            });
            self.fw_put(&info, cls, field, arr_cls, arr);
        }
        Ok(info)
    }

    fn build_launch_intent(&mut self, package: &str, activity: &str) -> VRes<Value> {
        let cls = "Landroid/content/Intent;";
        let intent = self.new_service_instance(cls, "()V", &[])?;
        let pkg = self.make_string(package.to_string());
        let act = self.make_string(activity.to_string());
        self.call_method(
            cls,
            "setClassName",
            "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
            &[intent.clone(), pkg, act],
        )?;
        let action = self.make_string("android.intent.action.MAIN".to_string());
        self.call_method(
            cls,
            "setAction",
            "(Ljava/lang/String;)Landroid/content/Intent;",
            &[intent.clone(), action],
        )?;
        let category = self.make_string("android.intent.category.LAUNCHER".to_string());
        self.call_method(
            cls,
            "addCategory",
            "(Ljava/lang/String;)Landroid/content/Intent;",
            &[intent.clone(), category],
        )?;
        self.call_method(
            cls,
            "setFlags",
            "(I)Landroid/content/Intent;",
            &[intent.clone(), Value::Int(0x1000_0000)],
        )?;
        Ok(intent)
    }

    fn try_resources_native(
        &mut self,
        class: &str,
        name: &str,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        let kind = match (name, proto) {
            ("getString", "(I)Ljava/lang/String;")
            | ("getText", "(I)Ljava/lang/CharSequence;") => 0u8,
            ("getInteger", "(I)I") => 1,
            ("getBoolean", "(I)Z") => 2,
            ("getLayout", "(I)I") => 3,
            ("getStringArray", "(I)[Ljava/lang/String;") => 4,
            ("getIntArray", "(I)[I") => 5,
            ("getColor", "(I)I") => 6,
            ("getDimension", "(I)F") => 7,
            ("getDimensionPixelSize", "(I)I") => 8,
            ("getDimensionPixelOffset", "(I)I") => 9,
            _ => return Ok(None),
        };
        let applicable = self.is_assignable(class, "Landroid/content/res/Resources;")
            || self.is_assignable(class, "Landroid/content/Context;");
        if !applicable {
            return Ok(None);
        }
        let receiver_ok = match args.first() {
            Some(Value::Object(o)) => {
                let rc = o.borrow().class.clone();
                self.is_assignable(&rc, "Landroid/content/res/Resources;")
                    || self.is_assignable(&rc, "Landroid/content/Context;")
            }
            _ => false,
        };
        if !receiver_ok || self.resources.is_none() {
            return Ok(None);
        }
        let id = match args.get(1) {
            Some(Value::Int(i)) => *i,
            Some(Value::Long(l)) => *l as i32,
            _ => return Ok(None),
        };
        let uid = id as u32;
        match kind {
            0 => {
                let s = self.resources.as_ref().and_then(|r| r.string(uid));
                match s {
                    Some(s) => Ok(Some(Some(string_value(s)))),
                    None => Err(self.not_found(uid)),
                }
            }
            1 => {
                let i = self.resources.as_ref().and_then(|r| r.int(uid));
                match i {
                    Some(i) => Ok(Some(Some(Value::Int(i)))),
                    None => Err(self.not_found(uid)),
                }
            }
            2 => {
                let b = self.resources.as_ref().and_then(|r| r.bool(uid));
                match b {
                    Some(b) => Ok(Some(Some(Value::Int(if b { 1 } else { 0 })))),
                    None => Err(self.not_found(uid)),
                }
            }
            4 => {
                let items = self.resources.as_ref().and_then(|r| r.string_array(uid));
                match items {
                    Some(items) => {
                        let values = items.into_iter().map(string_value).collect();
                        Ok(Some(Some(alloc_obj(Object {
                            class: "[Ljava/lang/String;".into(),
                            array: Some(values),
                            ..Default::default()
                        }))))
                    }
                    None => Err(self.not_found(uid)),
                }
            }
            5 => {
                let items = self.resources.as_ref().and_then(|r| r.int_array(uid));
                match items {
                    Some(items) => {
                        let values = items.into_iter().map(Value::Int).collect();
                        Ok(Some(Some(alloc_obj(Object {
                            class: "[I".into(),
                            array: Some(values),
                            ..Default::default()
                        }))))
                    }
                    None => Err(self.not_found(uid)),
                }
            }
            6 => {
                let color = self.color_raw(uid);
                match color {
                    Some(data) => Ok(Some(Some(Value::Int(data as i32)))),
                    None => Err(self.not_found(uid)),
                }
            }
            7 => {
                let data = self.resources.as_ref().and_then(|r| r.dimension_raw(uid));
                match data {
                    Some(data) => Ok(Some(Some(Value::Float(dimension_to_px(data))))),
                    None => Err(self.not_found(uid)),
                }
            }
            8 | 9 => {
                let data = self.resources.as_ref().and_then(|r| r.dimension_raw(uid));
                match data {
                    Some(data) => {
                        let px = if kind == 8 {
                            dimension_to_pixel_size(data)
                        } else {
                            dimension_to_px(data) as i32
                        };
                        Ok(Some(Some(Value::Int(px))))
                    }
                    None => Err(self.not_found(uid)),
                }
            }
            _ => {
                let is_layout = self
                    .resources
                    .as_ref()
                    .map_or(false, |r| r.layout_path(uid).is_some());
                Ok(Some(Some(Value::Int(if is_layout { id } else { 0 }))))
            }
        }
    }

    /// Raw color value of a `color` resource id (TYPE_INT_COLOR_* data).
    fn color_raw(&self, uid: u32) -> Option<u32> {
        let (dt, data) = self.resources.as_ref()?.raw(uid)?;
        if (0x1c..=0x1f).contains(&dt) {
            Some(data)
        } else {
            None
        }
    }

    fn not_found(&self, id: u32) -> Fault {
        let exc = throwable("Landroid/content/res/Resources$NotFoundException;");
        if let Value::Object(o) = &exc {
            o.borrow_mut().fields.insert(
                "detailMessage".into(),
                string_value(format!("Resource ID #0x{id:08x} not found")),
            );
        }
        Fault::Exc(exc)
    }

    /// Native fallbacks for framework methods that the bundled stubs omit
    /// and real open-source APKs call during launch. Only reached after the
    /// stub Java resolution fails, so real stubs always take precedence.
    fn try_apk_corpus_native(
        &mut self,
        key: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        match key {
            "Landroid/view/View;->setKeepScreenOn(Z)V"
            | "Landroid/view/View;->onSizeChanged(IIII)V"
            | "Landroid/widget/FrameLayout;->setForegroundGravity(I)V"
            | "Landroid/widget/TextView;->setWidth(I)V"
            | "Landroid/widget/TextView;->setHint(Ljava/lang/CharSequence;)V"
            | "Landroid/content/IntentFilter;->addDataScheme(Ljava/lang/String;)V" => {
                return Ok(Some(Some(Value::Null)));
            }
            "Landroid/widget/TextView;->getText()Ljava/lang/CharSequence;" => {
                let recv = args.first().cloned().unwrap_or(Value::Null);
                let text = self.text_view_string(&recv)?;
                return Ok(Some(Some(text)));
            }
            "Landroid/widget/EditText;->getText()Landroid/text/Editable;"
            | "Landroid/widget/TextView;->getEditableText()Landroid/text/Editable;" => {
                let recv = args.first().cloned().unwrap_or(Value::Null);
                let text = self.text_view_string(&recv)?;
                let editable = self.new_object("Landroid/text/Editable;")?;
                self.call_method(
                    "Landroid/text/Editable;",
                    "<init>",
                    "(Ljava/lang/String;)V",
                    &[editable.clone(), text],
                )?;
                return Ok(Some(Some(editable)));
            }
            "Landroid/graphics/Rect;->intersects(Landroid/graphics/Rect;Landroid/graphics/Rect;)Z" => {
                let a = args.first().cloned().unwrap_or(Value::Null);
                let b = args.get(1).cloned().unwrap_or(Value::Null);
                let field = |vm: &Vm, obj: &Value, name: &str| -> i32 {
                    let (_, key) =
                        vm.resolve_instance_field("Landroid/graphics/Rect;", name, "I");
                    vm.field_get(obj, &key)
                        .and_then(|v| vm.int_of(&v))
                        .unwrap_or(0)
                };
                let hit = field(self, &a, "left") < field(self, &b, "right")
                    && field(self, &b, "left") < field(self, &a, "right")
                    && field(self, &a, "top") < field(self, &b, "bottom")
                    && field(self, &b, "top") < field(self, &a, "bottom");
                return Ok(Some(Some(Value::Int(hit as i32))));
            }
            "Landroid/content/res/Resources$Theme;->resolveAttribute(ILandroid/util/TypedValue;Z)Z" => {
                return Ok(Some(Some(Value::Int(0))));
            }
            "Landroid/app/Activity;->onOptionsItemSelected(Landroid/view/MenuItem;)Z" => {
                return Ok(Some(Some(Value::Int(0))));
            }
            "Landroid/view/GestureDetector;-><init>(Landroid/view/GestureDetector$OnGestureListener;)V"
            | "Landroid/view/GestureDetector;-><init>(Landroid/content/Context;Landroid/view/GestureDetector$OnGestureListener;)V"
            | "Landroid/view/GestureDetector$SimpleOnGestureListener;-><init>()V" => {
                if let (Some(Value::Object(recv)), Some(listener)) = (args.first(), args.last()) {
                    if key.contains("$OnGestureListener;)V") && !key.contains("SimpleOnGesture") {
                        recv.borrow_mut()
                            .fields
                            .insert("listener".into(), listener.clone());
                    }
                }
                return Ok(Some(Some(Value::Null)));
            }
            "Landroid/view/GestureDetector;->onTouchEvent(Landroid/view/MotionEvent;)Z"
            | "Landroid/view/GestureDetector;->onDown(Landroid/view/MotionEvent;)Z"
            | "Landroid/view/GestureDetector;->onSingleTapUp(Landroid/view/MotionEvent;)Z" => {
                return Ok(Some(Some(Value::Int(0))));
            }
            "Landroid/os/Environment;->isExternalStorageManager()Z" => {
                return Ok(Some(Some(Value::Int(1))));
            }
            "Landroid/widget/ListView;->getCheckedItemPositions()Landroid/util/SparseBooleanArray;" => {
                let arr = alloc_obj(Object {
                    class: "Landroid/util/SparseBooleanArray;".into(),
                    ..Default::default()
                });
                return Ok(Some(Some(arr)));
            }
            "Landroid/content/ClipData;->newRawUri(Ljava/lang/CharSequence;Landroid/net/Uri;)Landroid/content/ClipData;"
            | "Landroid/content/ClipData;->newPlainText(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;" => {
                let text = args.get(1).map(|v| self.as_text(v)).unwrap_or_default();
                let clip = self.new_object("Landroid/content/ClipData;")?;
                self.field_set(&clip, "text", string_value(text));
                return Ok(Some(Some(clip)));
            }
            "Landroid/content/ClipData$Item;->getText()Ljava/lang/CharSequence;"
            | "Landroid/content/ClipData;->getText()Ljava/lang/CharSequence;" => {
                let text = args
                    .first()
                    .and_then(|v| self.get_object_field(v, "text"))
                    .unwrap_or(Value::Null);
                return Ok(Some(Some(text)));
            }
            _ => {}
        }
        Ok(None)
    }

    fn text_view_string(&mut self, recv: &Value) -> VRes<Value> {
        if let Ok(Some(v)) = self.call_method(
            "Landroid/widget/TextView;",
            "getText",
            "()Ljava/lang/String;",
            &[recv.clone()],
        ) {
            return Ok(v);
        }
        let (_, key) =
            self.resolve_instance_field("Landroid/widget/TextView;", "text", "Ljava/lang/String;");
        Ok(self.field_get(recv, &key).unwrap_or(Value::Null))
    }

    fn try_native_android(&mut self, key: &str, args: &[Value]) -> VRes<Option<Option<Value>>> {
        if key == "Landroid/app/Activity;->setContentView(I)V" {
            self.native_set_content_view(args)?;
            return Ok(Some(Some(Value::Null)));
        }
        if let Some((cls, proto)) = key.split_once("->inflate") {
            if is_layout_inflate_proto(proto) && self.is_assignable(cls, "Landroid/view/LayoutInflater;")
            {
                return self.native_layout_inflate(proto, args);
            }
        }
        if let Some(r) = self.try_apk_corpus_native(key, args)? {
            return Ok(Some(r));
        }
        let level = match key {
            "Landroid/util/Log;->v(Ljava/lang/String;Ljava/lang/String;)I" => "V",
            "Landroid/util/Log;->d(Ljava/lang/String;Ljava/lang/String;)I" => "D",
            "Landroid/util/Log;->i(Ljava/lang/String;Ljava/lang/String;)I" => "I",
            "Landroid/util/Log;->w(Ljava/lang/String;Ljava/lang/String;)I" => "W",
            "Landroid/util/Log;->e(Ljava/lang/String;Ljava/lang/String;)I" => "E",
            _ => return Ok(None),
        };
        let tag = args.first().map(|v| self.as_text(v)).unwrap_or_default();
        let msg = args.get(1).map(|v| self.as_text(v)).unwrap_or_default();
        let _ = writeln!(self.out, "{level}/{tag}: {msg}");
        Ok(Some(Some(Value::Int(msg.len() as i32))))
    }

    fn inflate_layout_resource(
        &mut self,
        context: &Value,
        layout_id: i32,
    ) -> VRes<Value> {
        let path = match self
            .resources
            .as_ref()
            .and_then(|r| r.layout_path(layout_id as u32))
        {
            Some(p) => p,
            None => {
                return Err(
                    format!("setContentView: no layout resource for id 0x{layout_id:08x}").into(),
                )
            }
        };
        let bytes = match self.apk.as_ref() {
            Some(apk) => apk
                .read(&path)
                .map_err(|e| format!("setContentView: cannot read {path}: {e}"))?,
            None => return Err("setContentView: no APK attached to the VM".into()),
        };
        let node = crate::layout_xml::parse_layout(&bytes)
            .map_err(|e| format!("setContentView: invalid layout {path}: {e}"))?;
        let root = crate::inflater::inflate(self, context, &node)
            .map_err(|e| format!("setContentView: inflate {path}: {e}"))?;
        self.add_root(&root);
        Ok(root)
    }

    fn native_set_content_view(&mut self, args: &[Value]) -> VRes<()> {
        let activity = args.first().cloned().unwrap_or(Value::Null);
        let layout_id = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0);
        let root = self.inflate_layout_resource(&activity, layout_id)?;
        self.field_set(
            &activity,
            "Landroid/app/Activity;->contentView:Landroid/view/View;",
            root,
        );
        Ok(())
    }

    fn native_dialog_set_content_view(&mut self, args: &[Value]) -> VRes<()> {
        let dialog = args.first().cloned().unwrap_or(Value::Null);
        let layout_id = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0);
        let context = self
            .get_object_field(
                &dialog,
                "Landroid/app/Dialog;->context:Landroid/content/Context;",
            )
            .unwrap_or_else(|| dialog.clone());
        let root = self.inflate_layout_resource(&context, layout_id)?;
        self.field_set(
            &dialog,
            "Landroid/app/Dialog;->contentView:Landroid/view/View;",
            root,
        );
        Ok(())
    }

    /// Inflates a layout resource for a `LayoutInflater.inflate` call. Returns
    /// `Ok(None)` when the id has no layout payload so the stub Java body (or an
    /// unresolved-method fault) stays in charge.
    fn native_layout_inflate(
        &mut self,
        proto: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        let is_null = |v: Option<&Value>| matches!(v, None | Some(Value::Null));
        let (layout_id, root_idx, attach) = match proto {
            "(ILandroid/view/ViewGroup;)Landroid/view/View;" => {
                let id = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0);
                (id, 2usize, !is_null(args.get(2)))
            }
            "(ILandroid/view/ViewGroup;Z)Landroid/view/View;" => {
                let id = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0);
                let attach = args.get(3).map(|v| v.as_int()).transpose()?.unwrap_or(0) != 0;
                (id, 2usize, attach)
            }
            _ => return Ok(None),
        };
        let path = match self
            .resources
            .as_ref()
            .and_then(|r| r.layout_path(layout_id as u32))
        {
            Some(p) => p,
            None => {
                return Ok(None);
            }
        };
        let bytes = match self.apk.as_ref().map(|apk| apk.read(&path)) {
            Some(Ok(bytes)) => bytes,
            Some(Err(e)) => {
                let _ = writeln!(
                    self.out,
                    "W/LayoutInflater: cannot read {path}: {e}; falling back to stub view"
                );
                return Ok(None);
            }
            None => return Ok(None),
        };
        let node = crate::layout_xml::parse_layout(&bytes)
            .map_err(|e| format!("LayoutInflater.inflate: invalid layout {path}: {e}"))?;
        let this = args.first().cloned().unwrap_or(Value::Null);
        let context = self
            .field_get(
                &this,
                "Landroid/view/LayoutInflater;->context:Landroid/content/Context;",
            )
            .unwrap_or(Value::Null);
        let view = crate::inflater::inflate(self, &context, &node)
            .map_err(|e| format!("LayoutInflater.inflate: inflate {path}: {e}"))?;
        let parent = match args.get(root_idx) {
            Some(v @ Value::Object(_)) if attach => Some(v.clone()),
            _ => None,
        };
        if let Some(parent) = parent {
            let cls = match &parent {
                Value::Object(o) => o.borrow().class.clone(),
                _ => unreachable!(),
            };
            self.call_method(
                &cls,
                "addView",
                "(Landroid/view/View;)V",
                &[parent.clone(), view],
            )
            .map_err(|e| format!("LayoutInflater.inflate: addView: {e}"))?;
            self.add_root(&parent);
            return Ok(Some(Some(parent)));
        }
        self.add_root(&view);
        Ok(Some(Some(view)))
    }

    fn string_arg(&self, v: Option<&Value>) -> VRes<String> {
        match v {
            Some(Value::Object(o)) => match &o.borrow().string {
                Some(s) => Ok(s.clone()),
                None => Err(Fault::Exc(throwable("Ljava/lang/NullPointerException;"))),
            },
            _ => Err(Fault::Exc(throwable("Ljava/lang/NullPointerException;"))),
        }
    }

    fn as_text(&self, v: &Value) -> String {
        match v {
            Value::Object(o) => {
                if let Some(s) = &o.borrow().string {
                    return s.clone();
                }
                self.value_to_string(v)
            }
            _ => self.value_to_string(v),
        }
    }

    fn concat_arg_text(&mut self, v: &Value, desc: &str) -> String {
        let is_ref = desc.starts_with('L') || desc.starts_with('[');
        if is_ref {
            if is_null_ref(v) {
                return "null".into();
            }
            return self.object_to_string(v);
        }
        self.object_to_string(v)
    }

    fn try_native_class(&mut self, key: &str, args: &[Value]) -> VRes<Option<Option<Value>>> {
        let desc_of = |args: &[Value]| -> Option<String> {
            match args.first() {
                Some(Value::Object(o)) => o.borrow().string.clone(),
                _ => None,
            }
        };
        match key {
            "Ljava/lang/Class;->getCanonicalName()Ljava/lang/String;"
            | "Ljava/lang/Class;->getTypeName()Ljava/lang/String;" => {
                let name = desc_of(args)
                    .map(|d| descriptor_to_canonical(&d))
                    .unwrap_or_default();
                return Ok(Some(Some(string_value(name))));
            }
            "Ljava/lang/Class;->toString()Ljava/lang/String;" => {
                let d = desc_of(args).unwrap_or_default();
                let text = if d.starts_with('L') || d.starts_with('[') {
                    format!("class {}", descriptor_to_canonical(&d))
                } else {
                    descriptor_to_canonical(&d)
                };
                return Ok(Some(Some(string_value(text))));
            }
            "Ljava/lang/Class;->getSuperclass()Ljava/lang/Class;" => {
                let sup = desc_of(args)
                    .and_then(|d| self.find_class_any(&d))
                    .and_then(|(_, c)| c.superclass);
                return Ok(Some(Some(match sup {
                    Some(d) => alloc_obj(Object {
                        class: "Ljava/lang/Class;".into(),
                        string: Some(d),
                        ..Default::default()
                    }),
                    None => Value::Null,
                })));
            }
            "Ljava/lang/Class;->getInterfaces()[Ljava/lang/Class;" => {
                return Ok(Some(Some(alloc_obj(Object {
                    class: "[Ljava/lang/Class;".into(),
                    array: Some(Vec::new()),
                    ..Default::default()
                }))));
            }
            "Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;" => {
                return Ok(Some(Some(Value::Null)));
            }
            "Ljava/lang/Class;->isInterface()Z"
            | "Ljava/lang/Class;->isEnum()Z"
            | "Ljava/lang/Class;->isAnnotation()Z" => {
                return Ok(Some(Some(Value::Int(0))));
            }
            "Ljava/lang/Class;->getEnumConstants()[Ljava/lang/Object;" => {
                return Ok(Some(Some(Value::Null)));
            }
            "Ljava/lang/Class;->getPackage()Ljava/lang/Package;" => {
                let pkg = desc_of(args)
                    .map(|d| {
                        let inner = d
                            .strip_prefix('L')
                            .and_then(|x| x.strip_suffix(';'))
                            .unwrap_or(&d);
                        match inner.rfind('/') {
                            Some(i) => inner[..i].replace('/', "."),
                            None => String::new(),
                        }
                    })
                    .unwrap_or_default();
                let obj = alloc_obj(Object {
                    class: "Ljava/lang/Package;".into(),
                    ..Default::default()
                });
                if let Value::Object(o) = &obj {
                    let mut ob = o.borrow_mut();
                    ob.fields
                        .insert("Ljava/lang/Package;->name:Ljava/lang/String;".into(), string_value(pkg.clone()));
                    ob.fields.insert("name".into(), string_value(pkg));
                }
                return Ok(Some(Some(obj)));
            }
            "Ljava/lang/Class;->getResourceAsStream(Ljava/lang/String;)Ljava/io/InputStream;"
            | "Ljava/lang/Class;->getResource(Ljava/lang/String;)Ljava/net/URL;" => {
                return Ok(Some(Some(Value::Null)));
            }
            "Ljava/lang/Class;->isAssignableFrom(Ljava/lang/Class;)Z" => {
                let sup = desc_of(args).unwrap_or_default();
                let sub = match args.get(1) {
                    Some(Value::Object(o)) => o.borrow().string.clone().unwrap_or_default(),
                    _ => String::new(),
                };
                return Ok(Some(Some(Value::Int(
                    (!sub.is_empty() && self.is_assignable(&sub, &sup)) as i32,
                ))));
            }
            "Ljava/lang/Class;->isInstance(Ljava/lang/Object;)Z" => {
                let sup = desc_of(args).unwrap_or_default();
                let sub = match args.get(1) {
                    Some(Value::Object(o)) => o.borrow().class.clone(),
                    _ => String::new(),
                };
                return Ok(Some(Some(Value::Int(
                    (!sub.is_empty() && self.is_assignable(&sub, &sup)) as i32,
                ))));
            }
            "Ljava/lang/Class;->cast(Ljava/lang/Object;)Ljava/lang/Object;" => {
                return Ok(Some(Some(args.get(1).cloned().unwrap_or(Value::Null))));
            }
            "Ljava/lang/Class;->getModifiers()I"
            | "Ljava/lang/Class;->desiredAssertionStatus()Z" => {
                return Ok(Some(Some(Value::Int(0))));
            }
            "Ljava/lang/Class;->getDeclaringClass()Ljava/lang/Class;"
            | "Ljava/lang/Class;->getEnclosingClass()Ljava/lang/Class;"
            | "Ljava/lang/Class;->getGenericSuperclass()Ljava/lang/reflect/Type;" => {
                return Ok(Some(Some(Value::Null)));
            }
            "Ljava/lang/Class;->getSimpleName()Ljava/lang/String;" => {
                return Ok(None);
            }
            "Ljava/lang/Class;->getComponentTypeType()Ljava/lang/Class;" => {}
            _ => {}
        }
        Ok(None)
    }

    fn try_native_string(&mut self, key: &str, args: &[Value]) -> VRes<Option<Option<Value>>> {
        match key {
            "Ljava/lang/String;-><init>()V" => {
                if let Some(Value::Object(o)) = args.first() {
                    o.borrow_mut().string = Some(String::new());
                }
                return Ok(Some(None));
            }
            "Ljava/lang/String;-><init>(Ljava/lang/String;)V" => {
                let s = self.as_text(args.get(1).unwrap_or(&Value::Null));
                if let Some(Value::Object(o)) = args.first() {
                    o.borrow_mut().string = Some(s);
                }
                return Ok(Some(None));
            }
            "Ljava/lang/String;->length()I" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                Ok(Some(Some(Value::Int(s.encode_utf16().count() as i32))))
            }
            "Ljava/lang/String;->isEmpty()Z" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                Ok(Some(Some(Value::Int(s.is_empty() as i32))))
            }
            "Ljava/lang/String;->charAt(I)C" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                let idx = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0) as usize;
                let units: Vec<u16> = s.encode_utf16().collect();
                if idx >= units.len() {
                    return Err(Fault::Exc(throwable("Ljava/lang/StringIndexOutOfBoundsException;")));
                }
                Ok(Some(Some(Value::Int(units[idx] as i32))))
            }
            "Ljava/lang/String;->hashCode()I" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                let mut h: i32 = 0;
                for u in s.encode_utf16() {
                    h = h.wrapping_mul(31).wrapping_add(u as i32);
                }
                Ok(Some(Some(Value::Int(h))))
            }
            "Ljava/lang/String;->equals(Ljava/lang/Object;)Z" => {
                let a = self.as_text(args.first().unwrap_or(&Value::Null));
                let b = match args.get(1) {
                    Some(Value::Object(o)) => {
                        let ob = o.borrow();
                        if ob.class == "Ljava/lang/String;" {
                            ob.string.clone()
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                Ok(Some(Some(Value::Int(
                    (b.as_deref() == Some(a.as_str())) as i32,
                ))))
            }
            "Ljava/lang/String;->substring(I)Ljava/lang/String;" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                let start = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0) as usize;
                let units: Vec<u16> = s.encode_utf16().collect();
                if start > units.len() {
                    return Err(Fault::Exc(throwable("Ljava/lang/StringIndexOutOfBoundsException;")));
                }
                Ok(Some(Some(string_value(String::from_utf16_lossy(&units[start..])))))
            }
            "Ljava/lang/String;->substring(II)Ljava/lang/String;" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                let start = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0) as usize;
                let end = args.get(2).map(|v| v.as_int()).transpose()?.unwrap_or(0) as usize;
                let units: Vec<u16> = s.encode_utf16().collect();
                if start > end || end > units.len() {
                    return Err(Fault::Exc(throwable("Ljava/lang/StringIndexOutOfBoundsException;")));
                }
                Ok(Some(Some(string_value(String::from_utf16_lossy(&units[start..end])))))
            }
            "Ljava/lang/String;->toString()Ljava/lang/String;" => {
                Ok(Some(Some(args.first().cloned().unwrap_or(Value::Null))))
            }
            "Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;" => {
                let mut s = self.as_text(args.first().unwrap_or(&Value::Null));
                let arg = args.get(1).unwrap_or(&Value::Null);
                if is_null_ref(arg) {
                    s.push_str("null");
                } else {
                    s.push_str(&self.as_text(arg));
                }
                Ok(Some(Some(string_value(s))))
            }
            "Ljava/lang/String;->startsWith(Ljava/lang/String;)Z" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                let p = self.as_text(args.get(1).unwrap_or(&Value::Null));
                Ok(Some(Some(Value::Int(s.starts_with(&p) as i32))))
            }
            "Ljava/lang/String;->indexOf(Ljava/lang/String;)I" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                let p = self.string_arg(args.get(1))?;
                let hay = utf16_units(&s);
                let needle = utf16_units(&p);
                Ok(Some(Some(Value::Int(java_index_of(&hay, &needle, 0)))))
            }
            "Ljava/lang/String;->indexOf(Ljava/lang/String;I)I" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                let p = self.string_arg(args.get(1))?;
                let from = args.get(2).map(|v| v.as_int()).transpose()?.unwrap_or(0);
                let hay = utf16_units(&s);
                let needle = utf16_units(&p);
                Ok(Some(Some(Value::Int(java_index_of(&hay, &needle, from)))))
            }
            "Ljava/lang/String;->lastIndexOf(Ljava/lang/String;)I" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                let p = self.string_arg(args.get(1))?;
                let hay = utf16_units(&s);
                let needle = utf16_units(&p);
                let from = hay.len() as i32;
                Ok(Some(Some(Value::Int(java_last_index_of(&hay, &needle, from)))))
            }
            "Ljava/lang/String;->lastIndexOf(Ljava/lang/String;I)I" => {
                let s = self.as_text(args.first().unwrap_or(&Value::Null));
                let p = self.string_arg(args.get(1))?;
                let from = args.get(2).map(|v| v.as_int()).transpose()?.unwrap_or(0);
                let hay = utf16_units(&s);
                let needle = utf16_units(&p);
                Ok(Some(Some(Value::Int(java_last_index_of(&hay, &needle, from)))))
            }
            "Ljava/lang/String;->valueOf(I)Ljava/lang/String;" => {
                let v = args.first().map(|v| v.as_int()).transpose()?.unwrap_or(0);
                Ok(Some(Some(string_value(v.to_string()))))
            }
            "Ljava/lang/String;->valueOf(J)Ljava/lang/String;" => {
                let v = args.first().map(|v| v.as_i64()).transpose()?.unwrap_or(0);
                Ok(Some(Some(string_value(v.to_string()))))
            }
            "Ljava/lang/String;->valueOf(Z)Ljava/lang/String;" => {
                let v = args.first().map(|v| v.as_int()).transpose()?.unwrap_or(0) != 0;
                Ok(Some(Some(string_value(v.to_string()))))
            }
            "Ljava/lang/String;->valueOf(C)Ljava/lang/String;" => {
                let v = args.first().map(|v| v.as_int()).transpose()?.unwrap_or(0) as u16;
                Ok(Some(Some(string_value(String::from_utf16_lossy(&[v])))))
            }
            "Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;" => {
                let arg = args.first().unwrap_or(&Value::Null);
                let s = if is_null_ref(arg) {
                    "null".to_string()
                } else {
                    self.object_to_string(arg)
                };
                Ok(Some(Some(string_value(s))))
            }
            "Ljava/lang/String;->valueOf(F)Ljava/lang/String;" => {
                let f = args.first().map(as_f32).transpose()?.unwrap_or(0.0);
                Ok(Some(Some(string_value(java_float_text_f32(f)))))
            }
            "Ljava/lang/String;->valueOf(D)Ljava/lang/String;" => {
                let d = args.first().map(as_f64).transpose()?.unwrap_or(0.0);
                Ok(Some(Some(string_value(java_float_text_f64(d)))))
            }
            _ => Ok(None),
        }
    }

    fn try_native_string_builder(
        &mut self,
        key: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        if !key.starts_with("Ljava/lang/StringBuilder;->") {
            return Ok(None);
        }
        let this = match args.first() {
            Some(Value::Object(o)) => o.clone(),
            _ => return Err("StringBuilder call without receiver".into()),
        };
        match key {
            "Ljava/lang/StringBuilder;-><init>()V" => {
                this.borrow_mut().string = Some(String::new());
                Ok(Some(None))
            }
            "Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V" => {
                let s = self.as_text(args.get(1).unwrap_or(&Value::Null));
                this.borrow_mut().string = Some(s);
                Ok(Some(None))
            }
            "Ljava/lang/StringBuilder;->toString()Ljava/lang/String;" => {
                let s = this.borrow().string.clone().unwrap_or_default();
                Ok(Some(Some(string_value(s))))
            }
            "Ljava/lang/StringBuilder;->length()I" => {
                let s = this.borrow().string.clone().unwrap_or_default();
                Ok(Some(Some(Value::Int(s.encode_utf16().count() as i32))))
            }
            "Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;"
            | "Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;" => {
                let add = match args.get(1) {
                    None | Some(Value::Null) => "null".to_string(),
                    Some(v) if is_null_ref(v) => "null".to_string(),
                    Some(v) => self.object_to_string(v),
                };
                let mut b = this.borrow_mut();
                let s = b.string.get_or_insert_with(String::new);
                s.push_str(&add);
                drop(b);
                Ok(Some(Some(args[0].clone())))
            }
            "Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;" => {
                let n = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0);
                let mut b = this.borrow_mut();
                let s = b.string.get_or_insert_with(String::new);
                s.push_str(&n.to_string());
                drop(b);
                Ok(Some(Some(args[0].clone())))
            }
            "Ljava/lang/StringBuilder;->append(J)Ljava/lang/StringBuilder;" => {
                let n = args.get(1).map(|v| v.as_i64()).transpose()?.unwrap_or(0);
                let mut b = this.borrow_mut();
                let s = b.string.get_or_insert_with(String::new);
                s.push_str(&n.to_string());
                drop(b);
                Ok(Some(Some(args[0].clone())))
            }
            "Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;" => {
                let c = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0) as u16;
                let mut b = this.borrow_mut();
                let s = b.string.get_or_insert_with(String::new);
                s.push_str(&String::from_utf16_lossy(&[c]));
                drop(b);
                Ok(Some(Some(args[0].clone())))
            }
            "Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;" => {
                let z = args.get(1).map(|v| v.as_int()).transpose()?.unwrap_or(0) != 0;
                let mut b = this.borrow_mut();
                let s = b.string.get_or_insert_with(String::new);
                s.push_str(if z { "true" } else { "false" });
                drop(b);
                Ok(Some(Some(args[0].clone())))
            }
            _ => Ok(None),
        }
    }

    fn try_native_printstream(
        &mut self,
        key: &str,
        args: &[Value],
    ) -> VRes<Option<Option<Value>>> {
        if !key.starts_with("Ljava/io/PrintStream;->") {
            return Ok(None);
        }
        let name = key
            .trim_start_matches("Ljava/io/PrintStream;->")
            .split('(')
            .next()
            .unwrap_or("");
        if name != "println" && name != "print" {
            return Ok(None);
        }
        let params = key
            .split_once('(')
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(p, _)| p)
            .unwrap_or("");
        let value = if key.starts_with("Ljava/io/PrintStream;->println()V") {
            String::new()
        } else {
            let arg = args.get(1).ok_or("print missing argument")?;
            if key.ends_with("(C)V") {
                let c = arg.as_int()? as u16;
                String::from_utf16_lossy(&[c])
            } else if key.ends_with("(Z)V") {
                if arg.as_int()? != 0 { "true" } else { "false" }.to_string()
            } else if key.ends_with("(F)V") {
                let f = as_f32(arg)?;
                java_float_text_f32(f)
            } else if key.ends_with("(D)V") {
                let d = as_f64(arg)?;
                java_float_text_f64(d)
            } else if params.starts_with('L') && is_null_ref(arg) {
                "null".to_string()
            } else {
                self.object_to_string(arg)
            }
        };
        if name == "println" {
            writeln!(self.out, "{value}").map_err(|e| e.to_string())?;
        } else {
            write!(self.out, "{value}").map_err(|e| e.to_string())?;
        }
        Ok(Some(None))
    }

    fn value_to_string(&self, v: &Value) -> String {
        match v {
            Value::Int(i) => i.to_string(),
            Value::Long(l) => l.to_string(),
            Value::Float(f) => java_float_text_f32(*f),
            Value::Double(d) => java_float_text_f64(*d),
            Value::Null => "null".into(),
            Value::Object(o) => {
                let ob = o.borrow();
                if let Some(s) = &ob.string {
                    return s.clone();
                }
                match &ob.native {
                    Some(Native::PrintStream) => "PrintStream".into(),
                    None => format!("[{}]", ob.class),
                }
            }
        }
    }

    fn default_object_text(&self, v: &Value) -> String {
        match v {
            Value::Object(o) => {
                let ob = o.borrow();
                if let Some(s) = &ob.string {
                    return s.clone();
                }
                format!(
                    "{}@{:x}",
                    class_display_name(&ob.class),
                    Rc::as_ptr(o) as usize
                )
            }
            other => self.value_to_string(other),
        }
    }

    /// Java-level object-to-String conversion: virtual-dispatches `toString()`
    /// on the runtime class (DEX override, then native toString along the
    /// superclass chain), falling back to `Object.toString()` formatting.
    pub(crate) fn object_to_string(&mut self, v: &Value) -> String {
        let Value::Object(o) = v else {
            return self.value_to_string(v);
        };
        let (class, is_string, is_print, is_array, is_lambda) = {
            let ob = o.borrow();
            (
                ob.class.clone(),
                ob.string.is_some(),
                matches!(ob.native, Some(Native::PrintStream)),
                ob.array.is_some(),
                ob.lambda.is_some(),
            )
        };
        if is_string {
            return o.borrow().string.clone().unwrap_or_default();
        }
        if is_print {
            return "PrintStream".into();
        }
        if !is_array && !is_lambda {
            if let Ok(Some(s)) = self.try_object_tostring(v, &class) {
                return s;
            }
        }
        self.default_object_text(v)
    }

    fn try_object_tostring(&mut self, v: &Value, class: &str) -> VRes<Option<String>> {
        if let Some((_, _, _, declaring)) =
            self.resolve_method(class, "toString", "()Ljava/lang/String;")
        {
            self.init_class(&declaring)?;
            let ret = self.call_method(
                &declaring,
                "toString",
                "()Ljava/lang/String;",
                std::slice::from_ref(v),
            )?;
            let s = match ret {
                Some(Value::Object(o)) => match o.borrow().string.clone() {
                    Some(s) => s,
                    None => self.default_object_text(&Value::Object(o.clone())),
                },
                Some(Value::Null) | None => "null".into(),
                Some(other) => self.value_to_string(&other),
            };
            return Ok(Some(s));
        }
        let mut cur = Some(class.to_string());
        let mut guard = 0;
        while let Some(c) = cur {
            guard += 1;
            if guard > 64 {
                break;
            }
            let key = format!("{c}->toString()Ljava/lang/String;");
            if let Some(r) = self.try_native(&key, std::slice::from_ref(v))? {
                if let Some(val) = r {
                    let s = match &val {
                        Value::Object(s) => match s.borrow().string.clone() {
                            Some(text) => text,
                            None => self.default_object_text(&val),
                        },
                        other => self.value_to_string(other),
                    };
                    return Ok(Some(s));
                }
            }
            cur = self.super_of(&c);
        }
        Ok(None)
    }

}

fn class_display_name(desc: &str) -> String {
    if desc.starts_with('[') {
        desc.to_string()
    } else {
        descriptor_to_canonical(desc)
    }
}

fn simple_class_name(desc: &str) -> String {
    let canon = descriptor_to_canonical(desc);
    canon.rsplit('.').next().unwrap_or(&canon).to_string()
}

fn proto_params(proto: &str) -> Vec<String> {
    let inner = proto
        .strip_prefix('(')
        .and_then(|p| p.split(')').next())
        .unwrap_or("");
    let mut params = Vec::new();
    let mut i = 0usize;
    let bytes = inner.as_bytes();
    while i < bytes.len() {
        let start = i;
        while i < bytes.len() && bytes[i] == b'[' {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'L' {
            while i < bytes.len() && bytes[i] != b';' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
        } else if i < bytes.len() {
            i += 1;
        }
        params.push(inner[start..i].to_string());
    }
    params
}

fn split_jni_proto(proto: &str) -> Option<(Vec<String>, String)> {
    let rest = proto.strip_prefix('(')?;
    let (_, ret) = rest.split_once(')')?;
    if ret.is_empty() {
        return None;
    }
    Some((proto_params(proto), ret.to_string()))
}

#[cfg(unix)]
fn host_jni_abi() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        "x86_64"
    }
    #[cfg(target_arch = "aarch64")]
    {
        "arm64-v8a"
    }
    #[cfg(target_arch = "arm")]
    {
        "armeabi-v7a"
    }
    #[cfg(target_arch = "x86")]
    {
        "x86"
    }
    #[cfg(not(any(
        target_arch = "x86_64",
        target_arch = "aarch64",
        target_arch = "arm",
        target_arch = "x86"
    )))]
    {
        ""
    }
}

fn proto_simple(proto: &str) -> String {
    let inner = proto
        .strip_prefix('(')
        .and_then(|p| p.split(')').next())
        .unwrap_or("");
    let mut params = Vec::new();
    let mut i = 0usize;
    let bytes = inner.as_bytes();
    while i < bytes.len() {
        let start = i;
        while i < bytes.len() && bytes[i] == b'[' {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'L' {
            while i < bytes.len() && bytes[i] != b';' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
        } else if i < bytes.len() {
            i += 1;
        }
        params.push(simple_class_name(&inner[start..i]));
    }
    format!("({})", params.join(", "))
}

fn java_float_body(digits: &str, exp: i32) -> String {
    if (-3..=6).contains(&exp) {
        if exp >= 0 {
            let int_len = exp as usize + 1;
            if digits.len() <= int_len {
                let mut s = digits.to_string();
                s.push_str(&"0".repeat(int_len - digits.len()));
                s.push_str(".0");
                s
            } else {
                format!("{}.{}", &digits[..int_len], &digits[int_len..])
            }
        } else {
            let zeros = "0".repeat((-exp - 1) as usize);
            format!("0.{zeros}{digits}")
        }
    } else {
        let frac = if digits.len() > 1 { &digits[1..] } else { "0" };
        format!("{}.{}E{}", &digits[..1], frac, exp)
    }
}

pub(crate) fn java_float_text_f32(v: f32) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let neg = v.is_sign_negative();
    let a = v.abs();
    if a == 0.0 {
        return if neg { "-0.0".into() } else { "0.0".into() };
    }
    let sci = format!("{:e}", a);
    let (mant, exp_s) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp_s.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let body = java_float_body(&digits, exp);
    if neg {
        format!("-{body}")
    } else {
        body
    }
}

fn boxed_f32(v: Option<&Value>) -> f32 {
    match v {
        Some(Value::Object(o)) => match o.borrow().fields.get("value") {
            Some(Value::Float(f)) => *f,
            Some(Value::Double(d)) => *d as f32,
            Some(Value::Int(bits)) => f32::from_bits(*bits as u32),
            Some(Value::Long(l)) => *l as f32,
            _ => 0.0,
        },
        Some(Value::Float(f)) => *f,
        Some(Value::Double(d)) => *d as f32,
        _ => 0.0,
    }
}

fn boxed_f64(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Object(o)) => match o.borrow().fields.get("value") {
            Some(Value::Double(d)) => *d,
            Some(Value::Float(f)) => *f as f64,
            Some(Value::Int(i)) => *i as f64,
            Some(Value::Long(l)) => *l as f64,
            _ => 0.0,
        },
        Some(Value::Double(d)) => *d,
        Some(Value::Float(f)) => *f as f64,
        _ => 0.0,
    }
}

pub(crate) fn java_float_text_f64(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let neg = v.is_sign_negative();
    let a = v.abs();
    if a == 0.0 {
        return if neg { "-0.0".into() } else { "0.0".into() };
    }
    let sci = format!("{:e}", a);
    let (mant, exp_s) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp_s.parse().unwrap_or(0);
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let body = java_float_body(&digits, exp);
    if neg {
        format!("-{body}")
    } else {
        body
    }
}

fn stack_trace_element_from_key(key: &str) -> Value {
    let (class_desc, rest) = key.split_once("->").unwrap_or(("", key));
    let method = rest.split('(').next().unwrap_or(rest);
    let mut ob = Object {
        class: "Ljava/lang/StackTraceElement;".into(),
        ..Default::default()
    };
    ob.fields.insert(
        "className".into(),
        string_value(descriptor_to_canonical(class_desc)),
    );
    ob.fields
        .insert("methodName".into(), string_value(method.to_string()));
    ob.fields.insert("fileName".into(), Value::Null);
    ob.fields.insert("lineNumber".into(), Value::Int(-1));
    alloc_obj(ob)
}

fn descriptor_to_canonical(desc: &str) -> String {
    if let Some(rest) = desc.strip_prefix('[') {
        return format!("{}[]", descriptor_to_canonical(rest));
    }
    match desc {
        "V" => "void".into(),
        "Z" => "boolean".into(),
        "B" => "byte".into(),
        "C" => "char".into(),
        "S" => "short".into(),
        "I" => "int".into(),
        "J" => "long".into(),
        "F" => "float".into(),
        "D" => "double".into(),
        _ => {
            let inner = desc
                .strip_prefix('L')
                .and_then(|d| d.strip_suffix(';'))
                .unwrap_or(desc);
            inner.replace('/', ".")
        }
    }
}

fn is_layout_inflate_proto(proto: &str) -> bool {
    matches!(
        proto,
        "(ILandroid/view/ViewGroup;)Landroid/view/View;"
            | "(ILandroid/view/ViewGroup;Z)Landroid/view/View;"
            | "(Lorg/xmlpull/v1/XmlPullParser;Landroid/view/ViewGroup;)Landroid/view/View;"
            | "(Lorg/xmlpull/v1/XmlPullParser;Landroid/view/ViewGroup;Z)Landroid/view/View;"
    )
}

fn normalize_desc(name: &str) -> String {
    if name.starts_with('L') && name.ends_with(';') {
        name.to_string()
    } else {
        format!("L{};", name.replace('.', "/"))
    }
}

fn default_for_type(desc: &str) -> Value {
    match desc.as_bytes().first() {
        Some(b'L') | Some(b'[') => Value::Null,
        Some(b'J') => Value::Long(0),
        Some(b'F') => Value::Float(0.0),
        Some(b'D') => Value::Double(0.0),
        _ => Value::Int(0),
    }
}

fn utf16_units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn java_index_of(hay: &[u16], needle: &[u16], from_in: i32) -> i32 {
    let from = from_in.max(0) as usize;
    if needle.is_empty() {
        return from.min(hay.len()) as i32;
    }
    if needle.len() > hay.len() || from > hay.len() - needle.len() {
        return -1;
    }
    for i in from..=hay.len() - needle.len() {
        if hay[i..i + needle.len()] == *needle {
            return i as i32;
        }
    }
    -1
}

fn java_last_index_of(hay: &[u16], needle: &[u16], from_in: i32) -> i32 {
    if from_in < 0 {
        return -1;
    }
    let from = (from_in as usize).min(hay.len());
    if needle.is_empty() {
        return from as i32;
    }
    if needle.len() > hay.len() {
        return -1;
    }
    let max = from.min(hay.len() - needle.len());
    for i in (0..=max).rev() {
        if hay[i..i + needle.len()] == *needle {
            return i as i32;
        }
    }
    -1
}

fn mask_aget(op: u8, v: Value) -> Value {
    match op {
        0x47 => Value::Int((v.as_int().unwrap_or(0) != 0) as i32),
        0x48 => Value::Int(v.as_int().unwrap_or(0) as i8 as i32),
        0x49 => Value::Int(v.as_int().unwrap_or(0) as u16 as i32),
        0x4a => Value::Int(v.as_int().unwrap_or(0) as i16 as i32),
        _ => v,
    }
}

fn as_f32(v: &Value) -> VRes<f32> {
    match v {
        Value::Float(x) => Ok(*x),
        Value::Double(x) => Ok(*x as f32),
        Value::Int(bits) => Ok(f32::from_bits(*bits as u32)),
        _ => Err(format!("expected float, got {v:?}").into()),
    }
}

fn as_f64(v: &Value) -> VRes<f64> {
    match v {
        Value::Double(x) => Ok(*x),
        Value::Float(x) => Ok(*x as f64),
        Value::Long(bits) => Ok(f64::from_bits(*bits as u64)),
        Value::Int(bits) => Ok(f32::from_bits(*bits as u32) as f64),
        _ => Err(format!("expected double, got {v:?}").into()),
    }
}

fn float_binop(op: u8, x: f32, y: f32) -> f32 {
    match op {
        0 => x + y,
        1 => x - y,
        2 => x * y,
        3 => x / y,
        _ => x % y,
    }
}

fn double_binop(op: u8, x: f64, y: f64) -> f64 {
    match op {
        0 => x + y,
        1 => x - y,
        2 => x * y,
        3 => x / y,
        _ => x % y,
    }
}

fn typed_binop(op: u8, a: &Value, b: &Value) -> VRes<Value> {
    if op <= 0xaf {
        match op {
            0x90..=0x9a => int_binop(op - 0x90, a.as_int()?, b.as_int()?),
            0x9b..=0xa5 => long_binop(op - 0x9b, a.as_i64()?, b.as_i64()?),
            0xa6..=0xaa => Ok(Value::Float(float_binop(op - 0xa6, as_f32(a)?, as_f32(b)?))),
            _ => Ok(Value::Double(double_binop(op - 0xab, as_f64(a)?, as_f64(b)?))),
        }
    } else {
        let k = op - 0xb0;
        if k < 11 {
            int_binop(k, a.as_int()?, b.as_int()?)
        } else if k < 22 {
            long_binop(k - 11, a.as_i64()?, b.as_i64()?)
        } else if k < 27 {
            Ok(Value::Float(float_binop(k - 22, as_f32(a)?, as_f32(b)?)))
        } else {
            Ok(Value::Double(double_binop(k - 27, as_f64(a)?, as_f64(b)?)))
        }
    }
}

fn int_binop(op: u8, x: i32, y: i32) -> VRes<Value> {
    let r = match op {
        0 => x.wrapping_add(y),
        1 => x.wrapping_sub(y),
        2 => x.wrapping_mul(y),
        3 => {
            if y == 0 {
                return Err(Fault::Exc(throwable_with(
                    "Ljava/lang/ArithmeticException;",
                    "/ by zero",
                )));
            }
            x.wrapping_div(y)
        }
        4 => {
            if y == 0 {
                return Err(Fault::Exc(throwable_with(
                    "Ljava/lang/ArithmeticException;",
                    "/ by zero",
                )));
            }
            x.wrapping_rem(y)
        }
        5 => x & y,
        6 => x | y,
        7 => x ^ y,
        8 => x.wrapping_shl(y as u32),
        9 => x >> (y & 31),
        _ => ((x as u32) >> (y & 31)) as i32,
    };
    Ok(Value::Int(r))
}

fn long_binop(op: u8, x: i64, y: i64) -> VRes<Value> {
    let r = match op {
        0 => x.wrapping_add(y),
        1 => x.wrapping_sub(y),
        2 => x.wrapping_mul(y),
        3 => {
            if y == 0 {
                return Err(Fault::Exc(throwable_with(
                    "Ljava/lang/ArithmeticException;",
                    "/ by zero",
                )));
            }
            x.wrapping_div(y)
        }
        4 => {
            if y == 0 {
                return Err(Fault::Exc(throwable_with(
                    "Ljava/lang/ArithmeticException;",
                    "/ by zero",
                )));
            }
            x.wrapping_rem(y)
        }
        5 => x & y,
        6 => x | y,
        7 => x ^ y,
        8 => x.wrapping_shl(y as u32),
        9 => x >> (y & 63),
        _ => ((x as u64) >> (y & 63)) as i64,
    };
    Ok(Value::Long(r))
}

fn unit_at(th: &ThreadState, off: usize) -> VRes<u32> {
    let f = th.frames.last().ok_or_else(|| "no frame".to_string())?;
    Ok(*f
        .code
        .insns
        .get(f.pc + off)
        .ok_or_else(|| format!("{}: pc {} out of bounds", f.method_key, f.pc))? as u32)
}

fn m7_arg_i32(args: &[Value], idx: usize) -> i32 {
    match args.get(idx) {
        Some(Value::Int(i)) => *i,
        Some(Value::Long(l)) => *l as i32,
        _ => 0,
    }
}

fn m7_arg_i64(args: &[Value], idx: usize) -> i64 {
    match args.get(idx) {
        Some(Value::Long(l)) => *l,
        Some(Value::Int(i)) => *i as i64,
        _ => 0,
    }
}

fn m7_arg_f32(args: &[Value], idx: usize) -> f32 {
    match args.get(idx) {
        Some(Value::Float(f)) => *f,
        Some(Value::Double(d)) => *d as f32,
        Some(Value::Int(bits)) => f32::from_bits(*bits as u32),
        _ => 0.0,
    }
}

fn m7_rd16(d: &[u8], o: usize) -> Option<u16> {
    let end = o.checked_add(2)?;
    let b = d.get(o..end)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn m7_rd32(d: &[u8], o: usize) -> Option<u32> {
    let end = o.checked_add(4)?;
    let b = d.get(o..end)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn m7_utf8_len(d: &[u8], p: usize) -> Option<(usize, usize)> {
    let b0 = *d.get(p)? as usize;
    if b0 & 0x80 != 0 {
        let b1 = *d.get(p.checked_add(1)?)? as usize;
        Some((((b0 & 0x7f) << 8) | b1, p + 2))
    } else {
        Some((b0, p + 1))
    }
}

fn m7_pool_strings(d: &[u8], start: usize, hsize: usize, size: usize) -> Vec<String> {
    let pool_end = start.saturating_add(size);
    if pool_end > d.len() || hsize < 28 || hsize > size {
        return Vec::new();
    }
    let count = m7_rd32(d, start + 8).unwrap_or(0) as usize;
    let flags = m7_rd32(d, start + 16).unwrap_or(0);
    let strings_start = m7_rd32(d, start + 20).unwrap_or(0) as usize;
    let offsets_at = start + hsize;
    let utf8 = flags & 0x100 != 0;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let Some(rel) = m7_rd32(d, offsets_at + 4 * i) else {
            break;
        };
        let p = start.saturating_add(strings_start).saturating_add(rel as usize);
        if p >= pool_end {
            continue;
        }
        if utf8 {
            let Some((_, q)) = m7_utf8_len(d, p) else {
                continue;
            };
            let Some((byte_len, q)) = m7_utf8_len(d, q) else {
                continue;
            };
            let end = q.saturating_add(byte_len);
            if end > pool_end {
                continue;
            }
            if let Ok(s) = std::str::from_utf8(&d[q..end]) {
                out.push(s.to_string());
            } else {
                out.push(String::new());
            }
        } else {
            let Some(mut len) = m7_rd16(d, p).map(|v| v as usize) else {
                continue;
            };
            let mut q = p + 2;
            if len & 0x8000 != 0 {
                let Some(hi) = m7_rd16(d, q).map(|v| v as usize) else {
                    continue;
                };
                len = ((len & 0x7fff) << 16) | hi;
                q += 2;
            }
            let bytes = len.saturating_mul(2);
            if q.saturating_add(bytes) > pool_end {
                continue;
            }
            let mut units = Vec::with_capacity(len);
            for j in 0..len {
                units.push(m7_rd16(d, q + 2 * j).unwrap_or(0));
            }
            out.push(String::from_utf16_lossy(&units));
        }
    }
    out
}

/// Scan Android binary XML for `<uses-permission>` / `<uses-permission-sdk-23>`
/// `android:name` string attributes.
fn axml_uses_permissions(d: &[u8]) -> Vec<String> {
    if d.len() < 8 || m7_rd16(d, 0) != Some(0x0003) {
        return Vec::new();
    }
    let total = (m7_rd32(d, 4).unwrap_or(0) as usize).min(d.len());
    let mut strings: Vec<String> = Vec::new();
    let mut out: Vec<String> = Vec::new();
    let mut off = 8usize;
    while off + 8 <= total {
        let ty = m7_rd16(d, off).unwrap_or(0);
        let hs = m7_rd16(d, off + 2).unwrap_or(0) as usize;
        let sz = m7_rd32(d, off + 4).unwrap_or(0) as usize;
        if sz < 8 || hs < 8 || hs > sz || off.saturating_add(sz) > total {
            break;
        }
        let chunk_end = off + sz;
        match ty {
            0x0001 => {
                strings = m7_pool_strings(d, off, hs, sz);
            }
            0x0102 => {
                if off + 36 <= chunk_end {
                    let name_idx = m7_rd32(d, off + 20).unwrap_or(u32::MAX) as usize;
                    let raw_name = strings.get(name_idx).cloned().unwrap_or_default();
                    let local = raw_name.rsplit(':').next().unwrap_or(&raw_name);
                    if local == "uses-permission" || local == "uses-permission-sdk-23" {
                        let attr_start = m7_rd16(d, off + 24).unwrap_or(0) as usize;
                        let attr_size = m7_rd16(d, off + 26).unwrap_or(0) as usize;
                        let attr_count = m7_rd16(d, off + 28).unwrap_or(0) as usize;
                        if attr_size >= 20 {
                            let base = off + 16 + attr_start;
                            for i in 0..attr_count {
                                let a = base + i * attr_size;
                                if a + 20 > chunk_end {
                                    break;
                                }
                                let aname_idx = m7_rd32(d, a + 4).unwrap_or(u32::MAX) as usize;
                                let aname_raw =
                                    strings.get(aname_idx).cloned().unwrap_or_default();
                                let aname = aname_raw.rsplit(':').next().unwrap_or(&aname_raw);
                                if aname != "name" {
                                    continue;
                                }
                                let raw = m7_rd32(d, a + 8).unwrap_or(u32::MAX);
                                let data_type = *d.get(a + 15).unwrap_or(&0);
                                let data = m7_rd32(d, a + 16).unwrap_or(0);
                                let idx = if data_type == 0x03 {
                                    if raw != u32::MAX {
                                        raw
                                    } else {
                                        data
                                    }
                                } else if raw != u32::MAX {
                                    raw
                                } else {
                                    continue;
                                };
                                if let Some(perm) = strings.get(idx as usize) {
                                    let norm = crate::permissions::normalize_permission(perm);
                                    if !norm.is_empty() && !out.contains(&norm) {
                                        out.push(norm);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        off = chunk_end;
    }
    out
}

fn env_flag(name: &str) -> bool {
    match std::env::var(name) {
        Ok(v) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => false,
    }
}

#[cfg(test)]
mod platform_service_tests {
    use super::*;
    use crate::android::STUB_DEX;

    fn test_vm(out: &mut Vec<u8>) -> Vm<'_> {
        let dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
        Vm::new(dexes, out)
    }

    #[test]
    fn platform_package_info_sets_package_and_source_dir() {
        let mut out = Vec::new();
        let mut vm = test_vm(&mut out);
        let path = "/data/app/com.fake.pkg/base.apk";
        let info = vm
            .build_platform_package_info("com.fake.pkg", path)
            .expect("package info");
        assert_eq!(
            vm.get_string_field(
                &info,
                "Landroid/content/pm/PackageInfo;->packageName:Ljava/lang/String;"
            )
            .as_deref(),
            Some("com.fake.pkg")
        );
        assert!(matches!(
            vm.get_object_field(
                &info,
                "Landroid/content/pm/PackageInfo;->versionCode:I"
            ),
            Some(Value::Int(0))
        ));
        let app = vm
            .get_object_field(
                &info,
                "Landroid/content/pm/PackageInfo;->applicationInfo:Landroid/content/pm/ApplicationInfo;",
            )
            .expect("applicationInfo");
        for field in ["sourceDir", "publicSourceDir"] {
            let key = format!("Landroid/content/pm/ApplicationInfo;->{field}:Ljava/lang/String;");
            assert_eq!(vm.get_string_field(&app, &key).as_deref(), Some(path));
        }
    }

    #[test]
    fn explicit_intent_component_requires_a_component() {
        let mut out = Vec::new();
        let mut vm = test_vm(&mut out);
        let intent = vm
            .new_service_instance("Landroid/content/Intent;", "()V", &[])
            .expect("intent");
        assert_eq!(vm.explicit_intent_component(&intent), None);
        let pkg = vm.make_string("com.example".to_string());
        let cls = vm.make_string("com.example.Main".to_string());
        vm.call_method(
            "Landroid/content/Intent;",
            "setClassName",
            "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
            &[intent.clone(), pkg, cls],
        )
        .expect("setClassName");
        assert_eq!(
            vm.explicit_intent_component(&intent).as_deref(),
            Some("com.example/com.example.Main")
        );
    }
}
