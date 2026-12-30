//! Windows-native `droiduin.display.Bridge` JNI bridge backed by `win32-host`.
//!
//! Registers all `Bridge` native methods so the Android framework display layer
//! can create, track, poll, and destroy native Win32 windows without throwing
//! `UnsatisfiedLinkError`. Picture rasterization (`nSubmit`) records acceptance
//! for live windows and awaits the Skia `Canvas` JNI backend in a follow-up pass.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr;

use jni::objects::{JClass, JFloatArray, JIntArray, JObject, JString};
use jni::sys::{jboolean, jfloat, jint, jintArray, jlong, jobjectArray, jstring};
use jni::{JNIEnv, NativeMethod};
use win32_host::{HostEvent, HostWindow, WindowConfig};

const BRIDGE_CLASS: &str = "droiduin/display/Bridge";

struct WinDisplayBridge {
    connected: bool,
    next_id: i32,
    windows: BTreeMap<i32, HostWindow>,
    titles: BTreeMap<i32, String>,
    buffers: BTreeMap<i32, Vec<u8>>,
    submitted_frames: u64,
    last_density: f32,
}

impl WinDisplayBridge {
    fn new() -> Self {
        Self {
            connected: false,
            next_id: 1,
            windows: BTreeMap::new(),
            titles: BTreeMap::new(),
            buffers: BTreeMap::new(),
            submitted_frames: 0,
            last_density: 1.25,
        }
    }

    fn alloc_id(&mut self) -> i32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        id
    }

    fn paint_surface_frame(buf: &mut Vec<u8>, w: u32, h: u32, frame: u64) {
        let needed = (w as usize).saturating_mul(h as usize).saturating_mul(4);
        if buf.len() != needed {
            buf.resize(needed, 0);
        }
        let bar_y = (h as i32) / 2;
        let bar_x = ((frame.wrapping_mul(6) % (w.max(1) as u64 + 80)) as i32) - 40;
        for y in 0..h as i32 {
            let t = y as f32 / h.max(1) as f32;
            let r = (0x1B as f32 + (0x67 - 0x1B) as f32 * t) as u8;
            let g = (0x1B as f32 + (0x50 - 0x1B) as f32 * t) as u8;
            let b = (0x2B as f32 + (0xA4 - 0x2B) as f32 * t) as u8;
            let in_bar = (y - bar_y).abs() < 6;
            for x in 0..w as i32 {
                let idx = ((y as u32 * w + x as u32) * 4) as usize;
                if in_bar && (x - bar_x).abs() < 40 {
                    buf[idx..idx + 4].copy_from_slice(&[0xFF, 0xEC, 0xD0, 0xFF]);
                } else {
                    buf[idx..idx + 4].copy_from_slice(&[b, g, r, 0xFF]);
                }
            }
        }
    }
}

pub fn active_window_count() -> usize {
    with_bridge(|st| st.windows.len())
}

pub fn poll_all() {
    with_bridge(|st| {
        let mut closed = Vec::new();
        for (&id, win) in st.windows.iter_mut() {
            for ev in win.poll_events() {
                if matches!(ev, HostEvent::Close) {
                    closed.push(id);
                }
            }
        }
        for id in closed {
            st.windows.remove(&id);
            st.titles.remove(&id);
            st.buffers.remove(&id);
        }
    });
}

thread_local! {
    static BRIDGE: RefCell<WinDisplayBridge> = RefCell::new(WinDisplayBridge::new());
}

fn with_bridge<R>(f: impl FnOnce(&mut WinDisplayBridge) -> R) -> R {
    BRIDGE.with(|cell| f(&mut cell.borrow_mut()))
}

fn get_string(env: &mut JNIEnv<'_>, s: &JString<'_>) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(s).map(String::from).unwrap_or_default()
}

fn int_array_of(env: &JNIEnv<'_>, vals: &[jint]) -> jintArray {
    let Ok(arr) = env.new_int_array(vals.len() as i32) else {
        return ptr::null_mut();
    };
    let _ = env.set_int_array_region(&arr, 0, vals);
    arr.into_raw()
}

extern "system" fn n_connect(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _queue: JObject<'_>,
    _socket: jint,
) -> jboolean {
    with_bridge(|st| st.connected = true);
    1
}

extern "system" fn n_disconnect(_env: JNIEnv<'_>, _cls: JClass<'_>) {
    with_bridge(|st| {
        st.windows.clear();
        st.titles.clear();
        st.connected = false;
    });
}

extern "system" fn n_create_window(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    title: JString<'_>,
    package_name: JString<'_>,
    width_dp: jint,
    height_dp: jint,
    _maximized: jboolean,
    _dialog: jboolean,
) -> jint {
    let title_str = get_string(&mut env, &title);
    let pkg_str = get_string(&mut env, &package_name);
    let label = if !title_str.is_empty() {
        title_str
    } else if !pkg_str.is_empty() {
        pkg_str
    } else {
        "Droiduin".to_owned()
    };
    let width = width_dp.max(240);
    let height = height_dp.max(240);
    match HostWindow::create(WindowConfig {
        title: label.clone(),
        width,
        height,
    }) {
        Ok(win) => {
            let density = win.dpi_scale();
            with_bridge(|st| {
                let id = st.alloc_id();
                st.last_density = density;
                st.titles.insert(id, label);
                st.windows.insert(id, win);
                id
            })
        }
        Err(e) => {
            eprintln!("[display] HostWindow::create failed: {e}");
            -1
        }
    }
}

extern "system" fn n_set_shape(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    id: jint,
    _orientation: jint,
    _min_aspect: jfloat,
    _max_aspect: jfloat,
    _resizeable: jboolean,
    _notify: jboolean,
) -> jintArray {
    let (w, h) = with_bridge(|st| {
        st.windows
            .get(&id)
            .map(|win| win.client_size())
            .unwrap_or((405, 720))
    });
    int_array_of(&env, &[w as jint, h as jint])
}

extern "system" fn n_set_crop(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _x: jint,
    _y: jint,
    _width: jint,
    _height: jint,
    _card_x: jint,
    _card_y: jint,
    _card_width: jint,
    _card_height: jint,
) {
}

extern "system" fn n_set_title(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    id: jint,
    title: JString<'_>,
) {
    let title_str = get_string(&mut env, &title);
    with_bridge(|st| {
        st.titles.insert(id, title_str);
    });
}

extern "system" fn n_set_foreign_parent(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _handle: JString<'_>,
    _modal: jboolean,
) -> jboolean {
    0
}

extern "system" fn n_parent_handle(_env: JNIEnv<'_>, _cls: JClass<'_>) -> jstring {
    ptr::null_mut()
}

extern "system" fn n_activate(_env: JNIEnv<'_>, _cls: JClass<'_>, _id: jint) {}
extern "system" fn n_minimize(_env: JNIEnv<'_>, _cls: JClass<'_>, _id: jint) {}
extern "system" fn n_startup_done(_env: JNIEnv<'_>, _cls: JClass<'_>) {}

extern "system" fn n_activate_with(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _token: JString<'_>,
) {
}

extern "system" fn n_output(env: JNIEnv<'_>, _cls: JClass<'_>, id: jint) -> jintArray {
    let (w, h, dpi) = with_bridge(|st| {
        st.windows
            .get(&id)
            .map(|win| {
                let (w, h) = win.client_size();
                (w, h, (win.dpi_scale() * 160.0).round() as jint)
            })
            .unwrap_or((405, 720, 200))
    });
    int_array_of(&env, &[w as jint, h as jint, dpi, 60])
}

extern "system" fn n_poll(_env: JNIEnv<'_>, _cls: JClass<'_>, _timeout_ms: jint) {
    poll_all();
}

extern "system" fn n_submit(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    window: jint,
    picture: jlong,
) -> jboolean {
    with_bridge(|st| {
        let Some(win) = st.windows.get_mut(&window) else {
            return 0;
        };
        let (w, h) = win.client_size();
        let frame = st.submitted_frames;
        let buf = st.buffers.entry(window).or_default();
        if let Some(pic) = unsafe { crate::graphics_jni::picture_ref(picture) } {
            pic.rasterize_bgra(buf, w, h);
        } else {
            WinDisplayBridge::paint_surface_frame(buf, w, h, frame);
        }
        let ok = win.present_bgra(buf, w, h).is_ok();
        if ok {
            st.submitted_frames = st.submitted_frames.saturating_add(1);
        }
        ok as jboolean
    })
}

extern "system" fn n_create_dialog(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _parent: jint,
    _x: jint,
    _y: jint,
    _width: jint,
    _height: jint,
    _inset_left: jint,
    _inset_top: jint,
    _inset_right: jint,
    _inset_bottom: jint,
) -> jint {
    -1
}

extern "system" fn n_create_popup(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _parent: jint,
    _anchor_x: jint,
    _anchor_y: jint,
    _anchor_width: jint,
    _anchor_height: jint,
    _anchor: jint,
    _gravity: jint,
    _offset_x: jint,
    _offset_y: jint,
    _width: jint,
    _height: jint,
    _flags: jint,
    _inset_left: jint,
    _inset_top: jint,
    _inset_right: jint,
    _inset_bottom: jint,
) -> jint {
    -1
}

extern "system" fn n_create_overlay(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _title: JString<'_>,
    _package_name: JString<'_>,
    _width: jint,
    _height: jint,
    _input: jboolean,
) -> jint {
    -1
}

extern "system" fn n_initial_density(_env: JNIEnv<'_>, _cls: JClass<'_>) -> jfloat {
    with_bridge(|st| st.last_density)
}

extern "system" fn n_resize_overlay(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _width: jint,
    _height: jint,
) -> jboolean {
    0
}

extern "system" fn n_set_overlay_input(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _input: jboolean,
) {
}

extern "system" fn n_set_dialog_input(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _input: jboolean,
) {
}

extern "system" fn n_move_overlay(_env: JNIEnv<'_>, _cls: JClass<'_>, _id: jint) {}

extern "system" fn n_set_pointer_capture(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _on: jboolean,
) -> jboolean {
    0
}

extern "system" fn n_set_cursor(_env: JNIEnv<'_>, _cls: JClass<'_>, _kind: jint) {}

extern "system" fn n_set_cursor_image(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _window: jint,
    _argb: JIntArray<'_>,
    _width: jint,
    _height: jint,
    _hot_x: jint,
    _hot_y: jint,
) {
}

extern "system" fn n_reposition(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _anchor_x: jint,
    _anchor_y: jint,
    _anchor_width: jint,
    _anchor_height: jint,
    _anchor: jint,
    _gravity: jint,
    _offset_x: jint,
    _offset_y: jint,
    _width: jint,
    _height: jint,
) -> jboolean {
    0
}

extern "system" fn n_place_dialog(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _x: jint,
    _y: jint,
    _width: jint,
    _height: jint,
) -> jboolean {
    0
}

extern "system" fn n_place_below(_env: JNIEnv<'_>, _cls: JClass<'_>, _id: jint, _sibling: jint) {}

extern "system" fn n_destroy(_env: JNIEnv<'_>, _cls: JClass<'_>, id: jint) {
    with_bridge(|st| {
        st.windows.remove(&id);
        st.titles.remove(&id);
        st.buffers.remove(&id);
    });
}

extern "system" fn n_idle_inhibit(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _on: jboolean,
) {
}

extern "system" fn n_set_starting(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _argb: jint,
    _picture: jlong,
) {
}

extern "system" fn n_set_opaque(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _opaque: jboolean,
    _holes: jboolean,
) {
}

extern "system" fn n_text_input_available(_env: JNIEnv<'_>, _cls: JClass<'_>) -> jboolean {
    0
}

extern "system" fn n_keyboard_layouts(mut env: JNIEnv<'_>, _cls: JClass<'_>) -> jobjectArray {
    env.new_object_array(0, "java/lang/String", JObject::null())
        .map(|a| a.into_raw())
        .unwrap_or(ptr::null_mut())
}

extern "system" fn n_set_caption_color(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _argb: jint,
) {
}

extern "system" fn n_back_keys(_env: JNIEnv<'_>, _cls: JClass<'_>) -> jint {
    0
}

extern "system" fn n_touch_input(_env: JNIEnv<'_>, _cls: JClass<'_>) -> jboolean {
    0
}

extern "system" fn n_key_tap(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _window: jint,
    _key_code: jint,
    _at: JFloatArray<'_>,
) -> jint {
    0
}

extern "system" fn n_key_up(_env: JNIEnv<'_>, _cls: JClass<'_>, _key_code: jint) {}

extern "system" fn n_pad_sticks(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _window: jint,
    _lx: jfloat,
    _ly: jfloat,
    _rx: jfloat,
    _ry: jfloat,
    _hx: jfloat,
    _hy: jfloat,
) -> jint {
    0
}

extern "system" fn n_sync_key_mapping(_env: JNIEnv<'_>, _cls: JClass<'_>) {}
extern "system" fn n_edit_key_mapping(_env: JNIEnv<'_>, _cls: JClass<'_>) {}

extern "system" fn n_set_text_input(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _window: jint,
    _input_type: jint,
    _ime_options: jint,
    _text: JString<'_>,
    _sel_start: jint,
    _sel_end: jint,
    _x: jint,
    _y: jint,
    _width: jint,
    _height: jint,
) {
}

pub fn register(env: &mut JNIEnv<'_>) -> Result<(), Box<dyn std::error::Error>> {
    let cls = env.find_class(BRIDGE_CLASS)?;
    let methods = [
        NativeMethod {
            name: "nConnect".into(),
            sig: "(Landroid/os/MessageQueue;I)Z".into(),
            fn_ptr: n_connect as *mut c_void,
        },
        NativeMethod {
            name: "nDisconnect".into(),
            sig: "()V".into(),
            fn_ptr: n_disconnect as *mut c_void,
        },
        NativeMethod {
            name: "nCreateWindow".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;IIZZ)I".into(),
            fn_ptr: n_create_window as *mut c_void,
        },
        NativeMethod {
            name: "nSetShape".into(),
            sig: "(IIFFZZ)[I".into(),
            fn_ptr: n_set_shape as *mut c_void,
        },
        NativeMethod {
            name: "nSetCrop".into(),
            sig: "(IIIIIIIII)V".into(),
            fn_ptr: n_set_crop as *mut c_void,
        },
        NativeMethod {
            name: "nSetTitle".into(),
            sig: "(ILjava/lang/String;)V".into(),
            fn_ptr: n_set_title as *mut c_void,
        },
        NativeMethod {
            name: "nSetForeignParent".into(),
            sig: "(ILjava/lang/String;Z)Z".into(),
            fn_ptr: n_set_foreign_parent as *mut c_void,
        },
        NativeMethod {
            name: "nParentHandle".into(),
            sig: "()Ljava/lang/String;".into(),
            fn_ptr: n_parent_handle as *mut c_void,
        },
        NativeMethod {
            name: "nActivate".into(),
            sig: "(I)V".into(),
            fn_ptr: n_activate as *mut c_void,
        },
        NativeMethod {
            name: "nMinimize".into(),
            sig: "(I)V".into(),
            fn_ptr: n_minimize as *mut c_void,
        },
        NativeMethod {
            name: "nStartupDone".into(),
            sig: "()V".into(),
            fn_ptr: n_startup_done as *mut c_void,
        },
        NativeMethod {
            name: "nActivateWith".into(),
            sig: "(ILjava/lang/String;)V".into(),
            fn_ptr: n_activate_with as *mut c_void,
        },
        NativeMethod {
            name: "nOutput".into(),
            sig: "(I)[I".into(),
            fn_ptr: n_output as *mut c_void,
        },
        NativeMethod {
            name: "nPoll".into(),
            sig: "(I)V".into(),
            fn_ptr: n_poll as *mut c_void,
        },
        NativeMethod {
            name: "nSubmit".into(),
            sig: "(IJ)Z".into(),
            fn_ptr: n_submit as *mut c_void,
        },
        NativeMethod {
            name: "nCreateDialog".into(),
            sig: "(IIIIIIIII)I".into(),
            fn_ptr: n_create_dialog as *mut c_void,
        },
        NativeMethod {
            name: "nCreatePopup".into(),
            sig: "(IIIIIIIIIIIIIIII)I".into(),
            fn_ptr: n_create_popup as *mut c_void,
        },
        NativeMethod {
            name: "nCreateOverlay".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;IIZ)I".into(),
            fn_ptr: n_create_overlay as *mut c_void,
        },
        NativeMethod {
            name: "nInitialDensity".into(),
            sig: "()F".into(),
            fn_ptr: n_initial_density as *mut c_void,
        },
        NativeMethod {
            name: "nResizeOverlay".into(),
            sig: "(III)Z".into(),
            fn_ptr: n_resize_overlay as *mut c_void,
        },
        NativeMethod {
            name: "nSetOverlayInput".into(),
            sig: "(IZ)V".into(),
            fn_ptr: n_set_overlay_input as *mut c_void,
        },
        NativeMethod {
            name: "nSetDialogInput".into(),
            sig: "(IZ)V".into(),
            fn_ptr: n_set_dialog_input as *mut c_void,
        },
        NativeMethod {
            name: "nMoveOverlay".into(),
            sig: "(I)V".into(),
            fn_ptr: n_move_overlay as *mut c_void,
        },
        NativeMethod {
            name: "nSetPointerCapture".into(),
            sig: "(IZ)Z".into(),
            fn_ptr: n_set_pointer_capture as *mut c_void,
        },
        NativeMethod {
            name: "nSetCursor".into(),
            sig: "(I)V".into(),
            fn_ptr: n_set_cursor as *mut c_void,
        },
        NativeMethod {
            name: "nSetCursorImage".into(),
            sig: "(I[IIIII)V".into(),
            fn_ptr: n_set_cursor_image as *mut c_void,
        },
        NativeMethod {
            name: "nReposition".into(),
            sig: "(IIIIIIIIIII)Z".into(),
            fn_ptr: n_reposition as *mut c_void,
        },
        NativeMethod {
            name: "nPlaceDialog".into(),
            sig: "(IIIII)Z".into(),
            fn_ptr: n_place_dialog as *mut c_void,
        },
        NativeMethod {
            name: "nPlaceBelow".into(),
            sig: "(II)V".into(),
            fn_ptr: n_place_below as *mut c_void,
        },
        NativeMethod {
            name: "nDestroy".into(),
            sig: "(I)V".into(),
            fn_ptr: n_destroy as *mut c_void,
        },
        NativeMethod {
            name: "nIdleInhibit".into(),
            sig: "(IZ)V".into(),
            fn_ptr: n_idle_inhibit as *mut c_void,
        },
        NativeMethod {
            name: "nSetStarting".into(),
            sig: "(IIJ)V".into(),
            fn_ptr: n_set_starting as *mut c_void,
        },
        NativeMethod {
            name: "nSetOpaque".into(),
            sig: "(IZZ)V".into(),
            fn_ptr: n_set_opaque as *mut c_void,
        },
        NativeMethod {
            name: "nTextInputAvailable".into(),
            sig: "()Z".into(),
            fn_ptr: n_text_input_available as *mut c_void,
        },
        NativeMethod {
            name: "nKeyboardLayouts".into(),
            sig: "()[Ljava/lang/String;".into(),
            fn_ptr: n_keyboard_layouts as *mut c_void,
        },
        NativeMethod {
            name: "nSetCaptionColor".into(),
            sig: "(II)V".into(),
            fn_ptr: n_set_caption_color as *mut c_void,
        },
        NativeMethod {
            name: "nBackKeys".into(),
            sig: "()I".into(),
            fn_ptr: n_back_keys as *mut c_void,
        },
        NativeMethod {
            name: "nTouchInput".into(),
            sig: "()Z".into(),
            fn_ptr: n_touch_input as *mut c_void,
        },
        NativeMethod {
            name: "nKeyTap".into(),
            sig: "(II[F)I".into(),
            fn_ptr: n_key_tap as *mut c_void,
        },
        NativeMethod {
            name: "nKeyUp".into(),
            sig: "(I)V".into(),
            fn_ptr: n_key_up as *mut c_void,
        },
        NativeMethod {
            name: "nPadSticks".into(),
            sig: "(IFFFFFF)I".into(),
            fn_ptr: n_pad_sticks as *mut c_void,
        },
        NativeMethod {
            name: "nSyncKeyMapping".into(),
            sig: "()V".into(),
            fn_ptr: n_sync_key_mapping as *mut c_void,
        },
        NativeMethod {
            name: "nEditKeyMapping".into(),
            sig: "()V".into(),
            fn_ptr: n_edit_key_mapping as *mut c_void,
        },
        NativeMethod {
            name: "nSetTextInput".into(),
            sig: "(IIILjava/lang/String;IIIIII)V".into(),
            fn_ptr: n_set_text_input as *mut c_void,
        },
    ];
    env.register_native_methods(cls, &methods)?;
    register_clipboard(env)?;
    Ok(())
}

extern "system" fn clip_n_state(_env: JNIEnv<'_>, _cls: JClass<'_>) -> jint {
    match win32_host::clipboard_get_text() {
        Some(s) if !s.is_empty() => 1,
        _ => 0,
    }
}

extern "system" fn clip_n_read_text(
    env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _timeout_ms: jint,
) -> jstring {
    match win32_host::clipboard_get_text() {
        Some(text) => env
            .new_string(text)
            .map(|s| s.into_raw())
            .unwrap_or(ptr::null_mut()),
        None => ptr::null_mut(),
    }
}

extern "system" fn clip_n_set(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    text: JString<'_>,
    _html: JString<'_>,
) -> jboolean {
    let s = get_string(&mut env, &text);
    win32_host::clipboard_set_text(&s).is_ok() as jboolean
}

extern "system" fn clip_n_clear(_env: JNIEnv<'_>, _cls: JClass<'_>) {
    let _ = win32_host::clipboard_set_text("");
}

fn register_clipboard(env: &mut JNIEnv<'_>) -> Result<(), Box<dyn std::error::Error>> {
    let cls = env.find_class("droiduin/display/Clipboard")?;
    let methods = [
        NativeMethod {
            name: "nState".into(),
            sig: "()I".into(),
            fn_ptr: clip_n_state as *mut c_void,
        },
        NativeMethod {
            name: "nReadText".into(),
            sig: "(I)Ljava/lang/String;".into(),
            fn_ptr: clip_n_read_text as *mut c_void,
        },
        NativeMethod {
            name: "nSet".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;)Z".into(),
            fn_ptr: clip_n_set as *mut c_void,
        },
        NativeMethod {
            name: "nClear".into(),
            sig: "()V".into(),
            fn_ptr: clip_n_clear as *mut c_void,
        },
    ];
    env.register_native_methods(cls, &methods)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_allocates_monotonic_ids() {
        let mut st = WinDisplayBridge::new();
        assert_eq!(st.alloc_id(), 1);
        assert_eq!(st.alloc_id(), 2);
        assert!(!st.connected);
        assert_eq!(st.submitted_frames, 0);
    }

    #[test]
    fn paint_surface_frame_sizes_bgra_buffer() {
        let mut buf = Vec::new();
        WinDisplayBridge::paint_surface_frame(&mut buf, 16, 12, 3);
        assert_eq!(buf.len(), 16 * 12 * 4);
        assert_eq!(buf[3], 0xFF);
    }
}
