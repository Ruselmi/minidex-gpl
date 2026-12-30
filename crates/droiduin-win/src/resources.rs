//! Minimal Windows-native `android.content.res.AssetManager` JNI backend (stage 5e).
//!
//! Uses `apk::ResourceTable`, `apk::Config`, and `zip::ZipArchive` directly with zero
//! Linux/mmap dependencies so `ContextImpl$SharedResources` and `Activity.attach(...)`
//! can load `framework-res.apk` and the app APK on Windows.

use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use apk::{Config, EntryData, ResourceTable};
use jni::objects::{JByteArray, JClass, JIntArray, JLongArray, JObject, JObjectArray, JString};
use jni::sys::{jboolean, jint, jintArray, jlong, jobjectArray, jstring};
use jni::{JNIEnv, NativeMethod};
use zip::ZipArchive;

use crate::style::{self, Theme, WinTables};
use crate::xml_jni;

const ASSET_MANAGER: &str = "android/content/res/AssetManager";

struct WinAssets {
    /// Raw `resources.arsc` bytes for each APK (index matches `cookie - 1`).
    arscs: Vec<Box<[u8]>>,
    /// Host APK paths matching `arscs` indices (for `nativeOpenXml`).
    apk_paths: Vec<String>,
    config: Mutex<Config>,
    generation: AtomicU64,
}

struct WinTheme {
    assets: Arc<WinAssets>,
    theme: Mutex<Theme>,
}

struct WinAssetStream {
    bytes: Box<[u8]>,
    pos: usize,
}

fn with_table<R>(
    assets: &WinAssets,
    f: impl FnOnce(&mut ResourceTable<'_>) -> R,
) -> Option<R> {
    let slices: Vec<&[u8]> = assets.arscs.iter().map(|b| b.as_ref()).collect();
    let mut table = ResourceTable::new(&slices).ok()?;
    if let Ok(cfg) = assets.config.lock() {
        table.set_config(&cfg);
    }
    Some(f(&mut table))
}

fn write_value_row(env: &JNIEnv<'_>, out: &JIntArray<'_>, row: &[jint; 6]) {
    let room = env.get_array_length(out).unwrap_or(0).max(0) as usize;
    let n = room.min(row.len());
    if n > 0 {
        let _ = env.set_int_array_region(out, 0, &row[..n]);
    }
}

fn empty_string_array(env: &mut JNIEnv<'_>) -> jobjectArray {
    env.new_object_array(0, "java/lang/String", JObject::null())
        .map(|a| a.into_raw())
        .unwrap_or(ptr::null_mut())
}

fn empty_int_array(env: &JNIEnv<'_>) -> jintArray {
    env.new_int_array(0)
        .map(|a| a.into_raw())
        .unwrap_or(ptr::null_mut())
}

extern "system" fn native_create(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    apk_paths: JObjectArray<'_>,
) -> jlong {
    let len = env.get_array_length(&apk_paths).unwrap_or(0);
    let mut arscs: Vec<Box<[u8]>> = Vec::with_capacity(len.max(0) as usize);
    let mut paths: Vec<String> = Vec::with_capacity(len.max(0) as usize);
    for i in 0..len {
        let Ok(obj) = env.get_object_array_element(&apk_paths, i) else {
            continue;
        };
        if obj.is_null() {
            arscs.push(Box::new([]));
            paths.push(String::new());
            continue;
        }
        let jstr = JString::from(obj);
        let path: String = match env.get_string(&jstr) {
            Ok(s) => s.into(),
            Err(_) => {
                arscs.push(Box::new([]));
                paths.push(String::new());
                continue;
            }
        };
        let mut data = Vec::new();
        if let Ok(file) = File::open(&path)
            && let Ok(mut zip) = ZipArchive::new(file)
            && let Ok(mut entry) = zip.by_name("resources.arsc")
        {
            let _ = entry.read_to_end(&mut data);
        }
        arscs.push(data.into_boxed_slice());
        paths.push(path);
    }
    let assets = Arc::new(WinAssets {
        arscs,
        apk_paths: paths,
        config: Mutex::new(Config::default()),
        generation: AtomicU64::new(0),
    });
    Arc::into_raw(assets) as usize as jlong
}

extern "system" fn native_destroy(_env: JNIEnv<'_>, _cls: JClass<'_>, ptr: jlong) {
    if ptr != 0 {
        unsafe {
            drop(Arc::from_raw(ptr as usize as *const WinAssets));
        }
    }
}

#[allow(clippy::too_many_arguments)]
extern "system" fn native_set_configuration(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    mcc: jint,
    mnc: jint,
    _locale: JString<'_>,
    orientation: jint,
    _touchscreen: jint,
    density: jint,
    _keyboard: jint,
    _keyboard_hidden: jint,
    _navigation: jint,
    screen_width: jint,
    screen_height: jint,
    smallest_screen_width_dp: jint,
    screen_width_dp: jint,
    screen_height_dp: jint,
    _screen_layout: jint,
    ui_mode: jint,
    _color_mode: jint,
    _major_version: jint,
) {
    if ptr == 0 {
        return;
    }
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    if let Ok(mut cfg) = assets.config.lock() {
        cfg.mcc = mcc.max(0) as u16;
        cfg.mnc = mnc.max(0) as u16;
        cfg.orientation = orientation.max(0) as u8;
        cfg.density = density.max(0) as u16;
        cfg.screen_width = screen_width.max(0) as u16;
        cfg.screen_height = screen_height.max(0) as u16;
        cfg.smallest_screen_width_dp = smallest_screen_width_dp.max(0) as u16;
        cfg.screen_width_dp = screen_width_dp.max(0) as u16;
        cfg.screen_height_dp = screen_height_dp.max(0) as u16;
        cfg.ui_mode = ui_mode.max(0) as u8;
    }
}

extern "system" fn native_set_loader_tables(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _ptr: jlong,
    _tables: JObjectArray<'_>,
) {
}

extern "system" fn native_get_resource_value(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    res_id: jint,
    density: jint,
    _resolve_refs: jboolean,
    out_value: JIntArray<'_>,
) -> jboolean {
    if ptr == 0 || out_value.is_null() {
        return 0;
    }
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    let id = res_id as u32;
    let found = with_table(assets, |table| {
        let entry = if density > 0 {
            table.entry_for_density(id, density as u16).ok().flatten()
        } else {
            table.entry(id).ok().flatten()
        }?;
        match entry.data() {
            EntryData::Value(val) => Some([
                val.data_type as jint,
                val.data as jint,
                (entry.table_index() as jint) + 1,
                id as jint,
                0,
                entry.config().density as jint,
            ]),
            EntryData::Bag(_) => None,
        }
    })
    .flatten();
    if let Some(row) = found {
        write_value_row(&env, &out_value, &row);
        1
    } else {
        0
    }
}

extern "system" fn native_get_pooled_string(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    cookie: jint,
    index: jint,
) -> jstring {
    if ptr == 0 || cookie <= 0 || index < 0 {
        return ptr::null_mut();
    }
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    let text = with_table(assets, |table| {
        let pool = table.string_pool((cookie - 1) as u16)?;
        pool.get(index as u32).ok().map(|s| s.to_string())
    })
    .flatten();
    match text {
        Some(s) => env
            .new_string(s)
            .map(|j| j.into_raw())
            .unwrap_or(ptr::null_mut()),
        None => ptr::null_mut(),
    }
}

extern "system" fn native_get_pooled_string_style(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _ptr: jlong,
    _cookie: jint,
    _index: jint,
) -> jintArray {
    ptr::null_mut()
}

extern "system" fn native_get_resource_name(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    res_id: jint,
    part: jint,
) -> jstring {
    if ptr == 0 {
        return ptr::null_mut();
    }
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    let name = with_table(assets, |table| {
        let rn = table.resource_name(res_id as u32).ok().flatten()?;
        Some(match part {
            1 => rn.package.to_owned(),
            2 => rn.type_name.to_string(),
            3 => rn.entry.to_string(),
            _ => format!("{}:{}/{}", rn.package, rn.type_name, rn.entry),
        })
    })
    .flatten();
    match name {
        Some(s) => env
            .new_string(s)
            .map(|j| j.into_raw())
            .unwrap_or(ptr::null_mut()),
        None => ptr::null_mut(),
    }
}

fn private_attr(name: &str) -> Option<String> {
    let (package, rest) = name.strip_prefix('@').unwrap_or(name).split_once(':')?;
    let entry = rest.strip_prefix("attr/")?;
    Some(format!("{package}:^attr-private/{entry}"))
}

extern "system" fn native_get_identifier(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    full_name: JString<'_>,
) -> jint {
    if ptr == 0 || full_name.is_null() {
        return 0;
    }
    let Ok(name) = env.get_string(&full_name) else {
        return 0;
    };
    let name: String = name.into();
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    with_table(assets, |table| {
        let find = |n: &str| table.find(n).ok().flatten();
        find(&name).or_else(|| find(&private_attr(&name)?))
    })
    .flatten()
    .unwrap_or(0) as jint
}

extern "system" fn native_get_resource_array(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    res_id: jint,
) -> jintArray {
    if ptr == 0 {
        return empty_int_array(&env);
    }
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    let mut out = Vec::new();
    let ok = with_tables(assets, |tables| style::resource_array(tables, res_id as u32, &mut out))
        .unwrap_or(false);
    if !ok {
        return empty_int_array(&env);
    }
    match env.new_int_array(out.len() as i32) {
        Ok(arr) => {
            let _ = env.set_int_array_region(&arr, 0, &out);
            arr.into_raw()
        }
        Err(_) => empty_int_array(&env),
    }
}

extern "system" fn native_get_resource_bag_value(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    res_id: jint,
    key: jint,
    out_value: JIntArray<'_>,
) -> jboolean {
    if ptr == 0 || out_value.is_null() {
        return 0;
    }
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    let found = with_tables(assets, |tables| style::bag_value(tables, res_id as u32, key as u32))
        .flatten();
    if let Some(sel) = found {
        let mut row = [0i32; 6];
        sel.write_value6(&mut row);
        write_value_row(&env, &out_value, &row);
        1
    } else {
        0
    }
}

extern "system" fn native_open_xml(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    cookie: jint,
    file_name: JString<'_>,
    res_id: jint,
) -> jlong {
    if ptr == 0 || file_name.is_null() {
        return 0;
    }
    let Ok(name) = env.get_string(&file_name).map(String::from) else {
        return 0;
    };
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    let idx = if cookie > 0 { (cookie - 1) as usize } else { 0 };
    let Some(apk_path) = assets.apk_paths.get(idx).filter(|p| !p.is_empty()) else {
        return 0;
    };
    let Ok(file) = File::open(apk_path) else {
        return 0;
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return 0;
    };
    let Ok(mut entry) = zip.by_name(&name) else {
        return 0;
    };
    let mut data = Vec::with_capacity(entry.size() as usize);
    if entry.read_to_end(&mut data).is_err() {
        return 0;
    }
    match crate::xml_jni::XmlState::new(data.into(), res_id as u32) {
        Ok(state) => Box::into_raw(Box::new(state)) as jlong,
        Err(_) => 0,
    }
}

extern "system" fn native_open_fd(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _ptr: jlong,
    _cookie: jint,
    _path: JString<'_>,
    _out_range: JLongArray<'_>,
) -> jstring {
    ptr::null_mut()
}

extern "system" fn native_list(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _ptr: jlong,
    _dir: JString<'_>,
) -> jobjectArray {
    empty_string_array(&mut env)
}

extern "system" fn native_get_locales(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _ptr: jlong,
    _exclude_system: jboolean,
) -> jobjectArray {
    empty_string_array(&mut env)
}

extern "system" fn native_get_size_configurations(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _ptr: jlong,
) -> jintArray {
    empty_int_array(&env)
}

extern "system" fn native_decode_image(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    cookie: jint,
    file_name: JString<'_>,
    _in_density: jint,
    _target_density: jint,
    out_size: JIntArray<'_>,
) -> jlong {
    if ptr == 0 || file_name.is_null() {
        return 0;
    }
    let Ok(name) = env.get_string(&file_name).map(String::from) else {
        return 0;
    };
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    let idx = if cookie > 0 { (cookie - 1) as usize } else { 0 };
    let Some(apk_path) = assets.apk_paths.get(idx).filter(|p| !p.is_empty()) else {
        return 0;
    };
    let Ok(file) = File::open(apk_path) else {
        return 0;
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return 0;
    };
    let Ok(mut entry) = zip.by_name(&name) else {
        return 0;
    };
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    if entry.read_to_end(&mut bytes).is_err() {
        return 0;
    }
    let Some(bmp) = crate::bitmap_jni::decode_png(&bytes) else {
        return 0;
    };
    if !out_size.is_null() {
        let chunk_len = bmp.nine_patch.as_ref().map(|c| c.len() as jint).unwrap_or(0);
        let row = [
            bmp.width as jint,
            bmp.height as jint,
            jint::from(bmp.opaque()),
            chunk_len,
            0,
            bmp.config,
        ];
        write_value_row(&env, &out_size, &row);
    }
    bmp.into_handle()
}

fn with_tables<R>(
    assets: &WinAssets,
    f: impl FnOnce(&WinTables<'_>) -> R,
) -> Option<R> {
    let slices: Vec<&[u8]> = assets.arscs.iter().map(|b| b.as_ref()).collect();
    let mut table = ResourceTable::new(&slices).ok()?;
    if let Ok(cfg) = assets.config.lock() {
        table.set_config(&cfg);
    }
    let tables = WinTables::new(table, assets.generation.load(Ordering::Acquire));
    Some(f(&tables))
}

extern "system" fn native_theme_create(_env: JNIEnv<'_>, _cls: JClass<'_>, ptr: jlong) -> jlong {
    if ptr == 0 {
        return 0;
    }
    let assets = unsafe {
        Arc::increment_strong_count(ptr as usize as *const WinAssets);
        Arc::from_raw(ptr as usize as *const WinAssets)
    };
    let generation = assets.generation.load(Ordering::Acquire);
    Box::into_raw(Box::new(WinTheme {
        assets,
        theme: Mutex::new(Theme::new(generation)),
    })) as usize as jlong
}

extern "system" fn native_theme_destroy(_env: JNIEnv<'_>, _cls: JClass<'_>, theme: jlong) {
    if theme != 0 {
        unsafe {
            drop(Box::from_raw(theme as usize as *mut WinTheme));
        }
    }
}

extern "system" fn native_theme_apply_style(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    theme: jlong,
    res_id: jint,
    force: jboolean,
) -> jboolean {
    if theme == 0 {
        return 0;
    }
    let th = unsafe { &*(theme as usize as *const WinTheme) };
    let applied = with_tables(&th.assets, |tables| {
        th.theme
            .lock()
            .map(|mut t| t.apply_style(tables, res_id as u32, force != 0))
            .unwrap_or(false)
    })
    .unwrap_or(false);
    applied as jboolean
}

extern "system" fn native_theme_copy(_env: JNIEnv<'_>, _cls: JClass<'_>, dst: jlong, src: jlong) {
    if dst == 0 || src == 0 {
        return;
    }
    let dst_th = unsafe { &*(dst as usize as *const WinTheme) };
    let src_th = unsafe { &*(src as usize as *const WinTheme) };
    if let (Ok(mut d), Ok(s)) = (dst_th.theme.lock(), src_th.theme.lock()) {
        d.set_to(&s);
    }
}

extern "system" fn native_theme_get_attr(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    theme: jlong,
    res_id: jint,
    resolve_refs: jboolean,
    out_value: JIntArray<'_>,
) -> jboolean {
    if theme == 0 {
        return 0;
    }
    let th = unsafe { &*(theme as usize as *const WinTheme) };
    let found = with_tables(&th.assets, |tables| {
        let mut t = th.theme.lock().ok()?;
        t.sync(tables);
        if resolve_refs != 0 {
            t.resolved_attribute(tables, res_id as u32)
        } else {
            t.get_attribute(res_id as u32)
        }
    })
    .flatten();
    if let Some(sel) = found {
        let mut row = [0i32; 6];
        sel.write_value6(&mut row);
        write_value_row(&env, &out_value, &row);
        1
    } else {
        0
    }
}

extern "system" fn native_theme_changing_configs(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    theme: jlong,
) -> jint {
    if theme == 0 {
        return 0;
    }
    let th = unsafe { &*(theme as usize as *const WinTheme) };
    th.theme
        .lock()
        .map(|t| t.type_spec_flags() as jint)
        .unwrap_or(0)
}

extern "system" fn native_apply_style(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    theme: jlong,
    xml: jlong,
    def_style_attr: jint,
    def_style_res: jint,
    attrs: JIntArray<'_>,
    out_values: JIntArray<'_>,
    out_indices: JIntArray<'_>,
) {
    if theme == 0 || attrs.is_null() || out_values.is_null() || out_indices.is_null() {
        return;
    }
    let n = env.get_array_length(&attrs).unwrap_or(0).max(0) as usize;
    let mut attr_ids = vec![0i32; n];
    if n > 0 && env.get_int_array_region(&attrs, 0, &mut attr_ids).is_err() {
        return;
    }
    let attr_u32: Vec<u32> = attr_ids.into_iter().map(|v| v as u32).collect();
    let val_len = env.get_array_length(&out_values).unwrap_or(0).max(0) as usize;
    let idx_len = env.get_array_length(&out_indices).unwrap_or(0).max(0) as usize;
    if val_len < n * style::STYLE_NUM_ENTRIES || idx_len < 1 {
        return;
    }
    let mut values = vec![0i32; val_len];
    let mut indices = vec![0i32; idx_len];
    let mut scratch = style::Scratch::default();

    let th = unsafe { &*(theme as usize as *const WinTheme) };
    let xml_state = unsafe { xml_jni::state(xml) };
    let xml_attrs = xml_state.as_deref().map(|s| s.attrs());

    let _ = with_tables(&th.assets, |tables| {
        if let Ok(mut t) = th.theme.lock() {
            style::apply_style(
                &mut t,
                tables,
                xml_attrs,
                def_style_attr as u32,
                def_style_res as u32,
                &attr_u32,
                &mut values,
                &mut indices,
                &mut scratch,
            );
        }
    });
    let _ = env.set_int_array_region(&out_values, 0, &values);
    let _ = env.set_int_array_region(&out_indices, 0, &indices);
}

extern "system" fn native_retrieve_attributes(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    xml: jlong,
    attrs: JIntArray<'_>,
    out_values: JIntArray<'_>,
    out_indices: JIntArray<'_>,
) {
    if ptr == 0 || xml == 0 || attrs.is_null() || out_values.is_null() || out_indices.is_null() {
        return;
    }
    let n = env.get_array_length(&attrs).unwrap_or(0).max(0) as usize;
    let mut attr_ids = vec![0i32; n];
    if n > 0 && env.get_int_array_region(&attrs, 0, &mut attr_ids).is_err() {
        return;
    }
    let attr_u32: Vec<u32> = attr_ids.into_iter().map(|v| v as u32).collect();
    let val_len = env.get_array_length(&out_values).unwrap_or(0).max(0) as usize;
    let idx_len = env.get_array_length(&out_indices).unwrap_or(0).max(0) as usize;
    if val_len < n * style::STYLE_NUM_ENTRIES || idx_len < 1 {
        return;
    }
    let mut values = vec![0i32; val_len];
    let mut indices = vec![0i32; idx_len];
    let mut scratch = style::Scratch::default();

    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    let Some(xml_state) = (unsafe { xml_jni::state(xml) }) else {
        return;
    };
    let xml_attrs = xml_state.attrs();
    let _ = with_tables(assets, |tables| {
        style::retrieve_attributes(
            tables,
            xml_attrs,
            &attr_u32,
            &mut values,
            &mut indices,
            &mut scratch,
        );
    });
    let _ = env.set_int_array_region(&out_values, 0, &values);
    let _ = env.set_int_array_region(&out_indices, 0, &indices);
}

pub(crate) fn read_asset_remaining(asset: jlong) -> Option<Vec<u8>> {
    if asset == 0 {
        return None;
    }
    let stream = unsafe { &mut *(asset as usize as *mut WinAssetStream) };
    let out = stream.bytes.get(stream.pos..)?.to_vec();
    stream.pos = stream.bytes.len();
    Some(out)
}

extern "system" fn native_open_asset(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
    cookie: jint,
    path: JString<'_>,
) -> jlong {
    if ptr == 0 || path.is_null() {
        return 0;
    }
    let Ok(name) = env.get_string(&path).map(String::from) else {
        return 0;
    };
    let assets = unsafe { &*(ptr as usize as *const WinAssets) };
    let idx_list: Vec<usize> = if cookie > 0 {
        vec![(cookie - 1) as usize]
    } else {
        (0..assets.apk_paths.len()).collect()
    };
    let mut found = Vec::new();
    let alt = format!("assets/{name}");
    for idx in idx_list {
        let Some(apk_path) = assets.apk_paths.get(idx).filter(|p| !p.is_empty()) else {
            continue;
        };
        let Ok(file) = File::open(apk_path) else {
            continue;
        };
        let Ok(mut zip) = ZipArchive::new(file) else {
            continue;
        };
        let mut got = false;
        if let Ok(mut entry) = zip.by_name(&name) {
            if entry.read_to_end(&mut found).is_ok() {
                got = true;
            } else {
                found.clear();
            }
        }
        if !got && let Ok(mut entry) = zip.by_name(&alt) {
            if entry.read_to_end(&mut found).is_ok() {
                got = true;
            } else {
                found.clear();
            }
        }
        if got {
            break;
        }
    }
    if found.is_empty() {
        return 0;
    }
    let stream = Box::new(WinAssetStream {
        bytes: found.into_boxed_slice(),
        pos: 0,
    });
    Box::into_raw(stream) as usize as jlong
}

extern "system" fn native_asset_destroy(_env: JNIEnv<'_>, _cls: JClass<'_>, asset: jlong) {
    if asset != 0 {
        unsafe {
            drop(Box::from_raw(asset as usize as *mut WinAssetStream));
        }
    }
}

extern "system" fn native_asset_read_char(_env: JNIEnv<'_>, _cls: JClass<'_>, asset: jlong) -> jint {
    if asset == 0 {
        return -1;
    }
    let st = unsafe { &mut *(asset as usize as *mut WinAssetStream) };
    if st.pos >= st.bytes.len() {
        return -1;
    }
    let b = st.bytes[st.pos];
    st.pos += 1;
    b as jint
}

extern "system" fn native_asset_read(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    asset: jlong,
    buf: JByteArray<'_>,
    off: jint,
    len: jint,
) -> jint {
    if asset == 0 || buf.is_null() || len <= 0 || off < 0 {
        return -1;
    }
    let st = unsafe { &mut *(asset as usize as *mut WinAssetStream) };
    if st.pos >= st.bytes.len() {
        return -1;
    }
    let n = (len as usize).min(st.bytes.len() - st.pos);
    let chunk: Vec<i8> = st.bytes[st.pos..st.pos + n]
        .iter()
        .map(|&b| b as i8)
        .collect();
    if env.set_byte_array_region(&buf, off, &chunk).is_err() {
        return -1;
    }
    st.pos += n;
    n as jint
}

extern "system" fn native_asset_seek(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    asset: jlong,
    offset: jlong,
    whence: jint,
) -> jlong {
    if asset == 0 {
        return -1;
    }
    let st = unsafe { &mut *(asset as usize as *mut WinAssetStream) };
    let base = match whence {
        1 => st.pos as i64,
        2 => st.bytes.len() as i64,
        _ => 0,
    };
    let next = (base + offset).clamp(0, st.bytes.len() as i64) as usize;
    st.pos = next;
    next as jlong
}

extern "system" fn native_asset_len(_env: JNIEnv<'_>, _cls: JClass<'_>, asset: jlong) -> jlong {
    if asset == 0 {
        return 0;
    }
    let st = unsafe { &*(asset as usize as *const WinAssetStream) };
    st.bytes.len() as jlong
}

extern "system" fn native_asset_remaining(_env: JNIEnv<'_>, _cls: JClass<'_>, asset: jlong) -> jlong {
    if asset == 0 {
        return 0;
    }
    let st = unsafe { &*(asset as usize as *const WinAssetStream) };
    st.bytes.len().saturating_sub(st.pos) as jlong
}

pub fn register(env: &mut JNIEnv<'_>) -> Result<(), Box<dyn std::error::Error>> {
    let cls = env.find_class(ASSET_MANAGER)?;
    macro_rules! m {
        ($name:literal, $sig:literal, $f:expr) => {
            NativeMethod {
                name: $name.into(),
                sig: $sig.into(),
                fn_ptr: $f as *mut c_void,
            }
        };
    }
    let methods = [
        m!("nativeCreate", "([Ljava/lang/String;)J", native_create),
        m!("nativeDestroy", "(J)V", native_destroy),
        m!(
            "nativeSetConfiguration",
            "(JIILjava/lang/String;IIIIIIIIIIIIIIII)V",
            native_set_configuration
        ),
        m!("nativeSetLoaderTables", "(J[[B)V", native_set_loader_tables),
        m!(
            "nativeGetResourceValue",
            "(JIIZ[I)Z",
            native_get_resource_value
        ),
        m!(
            "nativeGetPooledString",
            "(JII)Ljava/lang/String;",
            native_get_pooled_string
        ),
        m!(
            "nativeGetPooledStringStyle",
            "(JII)[I",
            native_get_pooled_string_style
        ),
        m!(
            "nativeGetResourceName",
            "(JII)Ljava/lang/String;",
            native_get_resource_name
        ),
        m!(
            "nativeGetIdentifier",
            "(JLjava/lang/String;)I",
            native_get_identifier
        ),
        m!("nativeGetResourceArray", "(JI)[I", native_get_resource_array),
        m!(
            "nativeGetResourceBagValue",
            "(JII[I)Z",
            native_get_resource_bag_value
        ),
        m!("nativeOpenXml", "(JILjava/lang/String;I)J", native_open_xml),
        m!(
            "nativeOpenFd",
            "(JILjava/lang/String;[J)Ljava/lang/String;",
            native_open_fd
        ),
        m!("nativeList", "(JLjava/lang/String;)[Ljava/lang/String;", native_list),
        m!(
            "nativeGetLocales",
            "(JZ)[Ljava/lang/String;",
            native_get_locales
        ),
        m!(
            "nativeGetSizeConfigurations",
            "(J)[I",
            native_get_size_configurations
        ),
        m!(
            "nativeDecodeImage",
            "(JILjava/lang/String;II[I)J",
            native_decode_image
        ),
        m!("nativeThemeCreate", "(J)J", native_theme_create),
        m!("nativeThemeDestroy", "(J)V", native_theme_destroy),
        m!("nativeThemeApplyStyle", "(JIZ)Z", native_theme_apply_style),
        m!("nativeThemeCopy", "(JJ)V", native_theme_copy),
        m!(
            "nativeThemeGetAttributeValue",
            "(JIZ[I)Z",
            native_theme_get_attr
        ),
        m!(
            "nativeThemeGetChangingConfigurations",
            "(J)I",
            native_theme_changing_configs
        ),
        m!("nativeApplyStyle", "(JJII[I[I[I)V", native_apply_style),
        m!(
            "nativeRetrieveAttributes",
            "(JJ[I[I[I)V",
            native_retrieve_attributes
        ),
        m!("nativeOpenAsset", "(JILjava/lang/String;)J", native_open_asset),
        m!("nativeAssetDestroy", "(J)V", native_asset_destroy),
        m!("nativeAssetReadChar", "(J)I", native_asset_read_char),
        m!("nativeAssetRead", "(J[BII)I", native_asset_read),
        m!("nativeAssetSeek", "(JJI)J", native_asset_seek),
        m!("nativeAssetGetLength", "(J)J", native_asset_len),
        m!(
            "nativeAssetGetRemainingLength",
            "(J)J",
            native_asset_remaining
        ),
    ];
    env.register_native_methods(cls, &methods)?;
    Ok(())
}
