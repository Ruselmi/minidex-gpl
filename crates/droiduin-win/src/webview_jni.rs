//! Windows JNI bridge for `android.webkit.WebViewHost`.
//!
//! Registers all 39 native methods from `framework/src/android/webkit/WebViewHost.java`
//! so WebView-based APKs (such as RushTune) finish `MainActivity.onCreate(null)` cleanly
//! on Windows without `UnsatisfiedLinkError`. Cookie storage and active view URLs are
//! tracked in-process; Edge WebView2 rendering can attach to the same view IDs next.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr;
use std::sync::{Mutex, OnceLock};
use std::thread;

use jni::objects::{
    JByteArray, JClass, JIntArray, JObjectArray, JString,
};
use jni::sys::{jboolean, jfloat, jint, jlong, jstring};
use jni::{JNIEnv, NativeMethod};
use zip::ZipArchive;

const WEBVIEW_HOST: &str = "android/webkit/WebViewHost";
const APPASSETS_PREFIX: &str = "https://appassets.androidplatform.net/";

#[derive(Default)]
struct WebViewState {
    apk_path: Option<PathBuf>,
    asset_port: Option<u16>,
    urls: BTreeMap<jint, String>,
    resolved_urls: BTreeMap<jint, String>,
    latest_url: Option<String>,
    cookies: BTreeMap<String, Vec<String>>,
}

pub fn set_apk_path(path: PathBuf) {
    if let Ok(mut st) = state().lock() {
        st.apk_path = Some(path);
    }
}

pub fn latest_resolved_url() -> Option<String> {
    state().lock().ok().and_then(|st| st.latest_url.clone())
}

pub fn find_edge_webview2() -> Option<PathBuf> {
    for base in [
        r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application",
        r"C:\Program Files\Microsoft\EdgeWebView\Application",
    ] {
        if let Ok(entries) = fs::read_dir(base) {
            let mut dirs: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("msedgewebview2.exe"))
                .filter(|p| p.is_file())
                .collect();
            dirs.sort();
            if let Some(exe) = dirs.pop() {
                return Some(exe);
            }
        }
    }
    for edge in [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ] {
        let p = PathBuf::from(edge);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn launch_webview2(url: &str, profile_dir: &Path) -> io::Result<Child> {
    let exe = find_edge_webview2().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "neither msedgewebview2.exe nor msedge.exe found",
        )
    })?;
    let _ = fs::create_dir_all(profile_dir);
    Command::new(exe)
        .arg(format!("--app={url}"))
        .arg("--window-size=405,720")
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg("--no-first-run")
        .spawn()
}

pub fn rewrite_appassets_url(url: &str, port: u16) -> String {
    if let Some(rest) = url.strip_prefix(APPASSETS_PREFIX) {
        format!("http://127.0.0.1:{port}/{rest}")
    } else {
        url.to_owned()
    }
}

pub fn mime_for_path(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn handle_asset_conn(mut stream: TcpStream, apk_path: &Path) {
    let Ok(cloned) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(cloned);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    let raw_target = request_line.split_whitespace().nth(1).unwrap_or("/");
    let clean = raw_target
        .split('?')
        .next()
        .unwrap_or("/")
        .trim_start_matches('/');
    if clean.contains("..") {
        let _ = write!(
            stream,
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        return;
    }
    let entry_path = if clean.is_empty() {
        "assets/web/index.html"
    } else {
        clean
    };
    let mut body = Vec::new();
    let found = File::open(apk_path)
        .ok()
        .and_then(|f| ZipArchive::new(f).ok())
        .and_then(|mut zip| {
            let mut e = zip.by_name(entry_path).ok()?;
            e.read_to_end(&mut body).ok()?;
            Some(())
        })
        .is_some();
    if found {
        let mime = mime_for_path(entry_path);
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(&body);
    } else {
        let _ = write!(
            stream,
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    }
}

pub fn start_apk_asset_server(apk_path: PathBuf) -> io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    thread::Builder::new()
        .name("droiduin-webview-assets".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                handle_asset_conn(conn, &apk_path);
            }
        })?;
    Ok(port)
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
    let mut resolved = u.clone();
    if let Ok(mut st) = state().lock() {
        if u.starts_with(APPASSETS_PREFIX) {
            if st.asset_port.is_none()
                && let Some(apk) = st.apk_path.clone()
                && let Ok(port) = start_apk_asset_server(apk)
            {
                st.asset_port = Some(port);
            }
            if let Some(port) = st.asset_port {
                resolved = rewrite_appassets_url(&u, port);
            }
        }
        st.urls.insert(view, u.clone());
        st.resolved_urls.insert(view, resolved.clone());
        st.latest_url = Some(resolved.clone());
    }
    if resolved != u {
        println!("[webview] loadUrl(view={view}): {u} -> {resolved}");
    } else {
        println!("[webview] loadUrl(view={view}): {u}");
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

    #[test]
    fn rewrites_appassets_and_detects_mime() {
        assert_eq!(
            rewrite_appassets_url(
                "https://appassets.androidplatform.net/assets/web/index.html?platform=android",
                54321
            ),
            "http://127.0.0.1:54321/assets/web/index.html?platform=android"
        );
        assert_eq!(mime_for_path("assets/web/index.html"), "text/html; charset=utf-8");
        assert_eq!(mime_for_path("assets/web/app.js"), "application/javascript; charset=utf-8");
        assert_eq!(mime_for_path("assets/web/style.css"), "text/css; charset=utf-8");
        let _ = find_edge_webview2();
    }

    #[test]
    fn apk_asset_server_serves_index_html_200() {
        let tmp = std::env::temp_dir().join(format!("droiduin-wv-test-{}.apk", std::process::id()));
        {
            let f = File::create(&tmp).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("assets/web/index.html", opts).unwrap();
            z.write_all(b"<h1>RushTune</h1>").unwrap();
            z.finish().unwrap();
        }
        let port = start_apk_asset_server(tmp.clone()).unwrap();
        let mut sock = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(sock, "GET /assets/web/index.html?platform=android HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut resp = String::new();
        sock.read_to_string(&mut resp).unwrap();
        let _ = fs::remove_file(&tmp);
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "resp={resp}");
        assert!(resp.contains("text/html"));
        assert!(resp.ends_with("<h1>RushTune</h1>"));
    }
}
