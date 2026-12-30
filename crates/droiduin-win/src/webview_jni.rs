//! Windows JNI bridge for `android.webkit.WebViewHost`.
//!
//! Registers all 39 native methods from `framework/src/android/webkit/WebViewHost.java`
//! so WebView-based APKs (such as RushTune) finish `MainActivity.onCreate(null)` cleanly
//! on Windows without `UnsatisfiedLinkError`. Cookie storage and active view URLs are
//! tracked in-process; Edge WebView2 rendering can attach to the same view IDs next.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::{Mutex, OnceLock};

use jni::objects::{
    JByteArray, JClass, JIntArray, JObjectArray, JString,
};
use jni::sys::{jboolean, jfloat, jint, jlong, jstring};
use jni::{JNIEnv, NativeMethod};

const WEBVIEW_HOST: &str = "android/webkit/WebViewHost";

#[derive(Default)]
struct WebViewState {
    urls: BTreeMap<jint, String>,
    cookies: BTreeMap<String, Vec<String>>,
}

fn state() -> &'static Mutex<WebViewState> {
    static ST: OnceLock<Mutex<WebViewState>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(WebViewState::default()))
}

fn get_string(env: &mut JNIEnv<'_>, s: &JString<'_>) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(s).map(String::from).unwrap_or_default()
}

extern "system" fn n_version(env: JNIEnv<'_>, _cls: JClass<'_>) -> jstring {
    env.new_string("132.0.0.0")
        .map(|s| s.into_raw())
        .unwrap_or(ptr::null_mut())
}

/// Returns `null` on success per `WebViewHost.java:215`.
extern "system" fn n_start(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _data_dir: JString<'_>,
    _pkg: JString<'_>,
) -> jstring {
    ptr::null_mut()
}

extern "system" fn n_create(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _w: jint,
    _h: jint,
    _scale: jfloat,
    _flags: jint,
    _font_sizes: JIntArray<'_>,
    _font_families: JObjectArray<'_>,
    _ua: JString<'_>,
) {
}

extern "system" fn n_resize(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _w: jint,
    _h: jint,
    _scale: jfloat,
) {
}

extern "system" fn n_close(_env: JNIEnv<'_>, _cls: JClass<'_>, view: jint) {
    if let Ok(mut st) = state().lock() {
        st.urls.remove(&view);
    }
}

extern "system" fn n_load_url(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    view: jint,
    url: JString<'_>,
    _headers: JString<'_>,
) {
    let u = get_string(&mut env, &url);
    println!("[webview] loadUrl(view={view}): {u}");
    if let Ok(mut st) = state().lock() {
        st.urls.insert(view, u);
    }
}

extern "system" fn n_load_data(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _data: JByteArray<'_>,
    _mime: JString<'_>,
    _enc: JString<'_>,
    _base_url: JString<'_>,
) {
}

extern "system" fn n_navigate(_env: JNIEnv<'_>, _cls: JClass<'_>, _view: jint, _op: jint) {}

extern "system" fn n_evaluate(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _id: jint,
    _script: JString<'_>,
) {
}

extern "system" fn n_configure(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _flags: jint,
    _font_sizes: JIntArray<'_>,
    _font_families: JObjectArray<'_>,
    _ua: JString<'_>,
) {
}

extern "system" fn n_mouse(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _kind: jint,
    _x: jint,
    _y: jint,
    _button: jint,
    _clicks: jint,
    _meta: jint,
    _dx: jint,
    _dy: jint,
) {
}

extern "system" fn n_touch(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _kind: jint,
    _id: jint,
    _x: jfloat,
    _y: jfloat,
    _meta: jint,
) {
}

extern "system" fn n_key(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _kind: jint,
    _key_code: jint,
    _ch: jint,
    _meta: jint,
    _repeat: jboolean,
) {
}

extern "system" fn n_focus(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _focused: jboolean,
) {
}

extern "system" fn n_show_frame(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _bitmap: jlong,
    _w: jint,
    _h: jint,
) -> jlong {
    -1
}

extern "system" fn n_frame_bitmap(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    w: jint,
    h: jint,
) -> jlong {
    crate::bitmap_jni::WinBitmap::new(
        w.max(1) as u32,
        h.max(1) as u32,
        crate::bitmap_jni::CONFIG_ARGB_8888,
        true,
    )
    .into_handle()
}

extern "system" fn n_reply(_env: JNIEnv<'_>, _cls: JClass<'_>, _id: jint, _cancel: jboolean) {}

extern "system" fn n_asset_reply(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _data: JByteArray<'_>,
    _mime: JString<'_>,
) {
}

extern "system" fn n_intercept_reply(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _response: jboolean,
    _failed: jboolean,
    _status: jint,
    _reason: JString<'_>,
    _mime: JString<'_>,
    _charset: JString<'_>,
    _headers: JString<'_>,
    _fd: jint,
) {
}

extern "system" fn n_set_cookie(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    url: JString<'_>,
    value: JString<'_>,
) -> jboolean {
    let u = get_string(&mut env, &url);
    let v = get_string(&mut env, &value);
    if let Ok(mut st) = state().lock() {
        st.cookies.entry(u).or_default().push(v);
        return 1;
    }
    0
}

extern "system" fn n_get_cookies(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    url: JString<'_>,
) -> jstring {
    let u = get_string(&mut env, &url);
    let joined = state()
        .lock()
        .ok()
        .and_then(|st| st.cookies.get(&u).map(|v| v.join("; ")));
    match joined {
        Some(s) if !s.is_empty() => env
            .new_string(s)
            .map(|j| j.into_raw())
            .unwrap_or(ptr::null_mut()),
        _ => ptr::null_mut(),
    }
}

extern "system" fn n_remove_all_cookies(_env: JNIEnv<'_>, _cls: JClass<'_>) -> jboolean {
    if let Ok(mut st) = state().lock() {
        st.cookies.clear();
        return 1;
    }
    0
}

extern "system" fn n_flush_cookies(_env: JNIEnv<'_>, _cls: JClass<'_>) {}

extern "system" fn n_has_cookies(_env: JNIEnv<'_>, _cls: JClass<'_>) -> jboolean {
    state()
        .lock()
        .map(|st| !st.cookies.is_empty())
        .unwrap_or(false) as jboolean
}

extern "system" fn n_clear_cache(_env: JNIEnv<'_>, _cls: JClass<'_>, _view: jint) {}
extern "system" fn n_clear_history(_env: JNIEnv<'_>, _cls: JClass<'_>, _view: jint) {}
extern "system" fn n_pause(_env: JNIEnv<'_>, _cls: JClass<'_>, _view: jint, _paused: jboolean) {}
extern "system" fn n_pause_timers(_env: JNIEnv<'_>, _cls: JClass<'_>, _paused: jboolean) {}

extern "system" fn n_print_pdf(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _id: jint,
    _fd: jint,
    _w: jfloat,
    _h: jfloat,
    _t: jfloat,
    _b: jfloat,
    _l: jfloat,
    _r: jfloat,
) {
}

extern "system" fn n_bridge_serve(_env: JNIEnv<'_>, _cls: JClass<'_>) {}

extern "system" fn n_post_url(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _url: JString<'_>,
    _data: JByteArray<'_>,
) {
}

extern "system" fn n_edit(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _op: jint,
    _text: JString<'_>,
) {
}

extern "system" fn n_find(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _text: JString<'_>,
    _fwd: jboolean,
    _next: jboolean,
) {
}

extern "system" fn n_stop_finding(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _view: jint,
    _clear: jboolean,
) {
}

extern "system" fn n_zoom(_env: JNIEnv<'_>, _cls: JClass<'_>, _view: jint, _scale: jfloat) {}

extern "system" fn n_dialog_reply(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _ok: jboolean,
    _text: JString<'_>,
) {
}

extern "system" fn n_ssl_reply(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _proceed: jboolean,
) {
}

extern "system" fn n_permission_reply(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _granted: jboolean,
) {
}

extern "system" fn n_camera_capture(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _on: jboolean,
    _real: jboolean,
) {
}

extern "system" fn n_auth_reply(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _id: jint,
    _user: JString<'_>,
    _pass: JString<'_>,
) {
}

extern "system" fn n_clear_ssl_preferences(_env: JNIEnv<'_>, _cls: JClass<'_>) {}
extern "system" fn n_delete_storage(_env: JNIEnv<'_>, _cls: JClass<'_>, _origin: JString<'_>) {}

pub fn register(env: &mut JNIEnv<'_>) -> Result<(), Box<dyn std::error::Error>> {
    macro_rules! m {
        ($name:literal, $sig:literal, $f:expr) => {
            NativeMethod {
                name: $name.into(),
                sig: $sig.into(),
                fn_ptr: $f as *mut c_void,
            }
        };
    }
    let cls = env.find_class(WEBVIEW_HOST)?;
    env.register_native_methods(
        cls,
        &[
            m!("nVersion", "()Ljava/lang/String;", n_version),
            m!(
                "nStart",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                n_start
            ),
            m!(
                "nCreate",
                "(IIIFI[I[Ljava/lang/String;Ljava/lang/String;)V",
                n_create
            ),
            m!("nResize", "(IIIF)V", n_resize),
            m!("nClose", "(I)V", n_close),
            m!(
                "nLoadUrl",
                "(ILjava/lang/String;Ljava/lang/String;)V",
                n_load_url
            ),
            m!(
                "nLoadData",
                "(I[BLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
                n_load_data
            ),
            m!("nNavigate", "(II)V", n_navigate),
            m!("nEvaluate", "(IILjava/lang/String;)V", n_evaluate),
            m!(
                "nConfigure",
                "(II[I[Ljava/lang/String;Ljava/lang/String;)V",
                n_configure
            ),
            m!("nMouse", "(IIIIIIIII)V", n_mouse),
            m!("nTouch", "(IIIFFI)V", n_touch),
            m!("nKey", "(IIIIIZ)V", n_key),
            m!("nFocus", "(IZ)V", n_focus),
            m!("nShowFrame", "(IJII)J", n_show_frame),
            m!("nFrameBitmap", "(II)J", n_frame_bitmap),
            m!("nReply", "(IZ)V", n_reply),
            m!("nAssetReply", "(I[BLjava/lang/String;)V", n_asset_reply),
            m!(
                "nInterceptReply",
                "(IZZILjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)V",
                n_intercept_reply
            ),
            m!(
                "nSetCookie",
                "(Ljava/lang/String;Ljava/lang/String;)Z",
                n_set_cookie
            ),
            m!("nGetCookies", "(Ljava/lang/String;)Ljava/lang/String;", n_get_cookies),
            m!("nRemoveAllCookies", "()Z", n_remove_all_cookies),
            m!("nFlushCookies", "()V", n_flush_cookies),
            m!("nHasCookies", "()Z", n_has_cookies),
            m!("nClearCache", "(I)V", n_clear_cache),
            m!("nClearHistory", "(I)V", n_clear_history),
            m!("nPause", "(IZ)V", n_pause),
            m!("nPauseTimers", "(Z)V", n_pause_timers),
            m!("nPrintPdf", "(IIIFFFFFF)V", n_print_pdf),
            m!("nBridgeServe", "()V", n_bridge_serve),
            m!("nPostUrl", "(ILjava/lang/String;[B)V", n_post_url),
            m!("nEdit", "(IILjava/lang/String;)V", n_edit),
            m!("nFind", "(ILjava/lang/String;ZZ)V", n_find),
            m!("nStopFinding", "(IZ)V", n_stop_finding),
            m!("nZoom", "(IF)V", n_zoom),
            m!("nDialogReply", "(IZLjava/lang/String;)V", n_dialog_reply),
            m!("nSslReply", "(IZ)V", n_ssl_reply),
            m!("nPermissionReply", "(IZ)V", n_permission_reply),
            m!("nCameraCapture", "(ZZ)V", n_camera_capture),
            m!(
                "nAuthReply",
                "(ILjava/lang/String;Ljava/lang/String;)V",
                n_auth_reply
            ),
            m!("nClearSslPreferences", "()V", n_clear_ssl_preferences),
            m!("nDeleteStorage", "(Ljava/lang/String;)V", n_delete_storage),
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_cookie_jar_roundtrips() {
        let mut st = WebViewState::default();
        st.cookies
            .entry("https://example.com".into())
            .or_default()
            .push("sid=abc".into());
        assert_eq!(st.cookies["https://example.com"], vec!["sid=abc"]);
        st.cookies.clear();
        assert!(st.cookies.is_empty());
    }
}
