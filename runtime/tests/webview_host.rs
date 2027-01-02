// SPDX-License-Identifier: GPL-3.0-or-later
//! Host WebView orchestrator: navigation stack, OAuth redirect interception,
//! cookie storage, JS bridge registry, settings/history persistence, external
//! backend trait and screenshot fallback.

use minidex_runtime::storage::SharedPreferences;
use minidex_runtime::webview::{JsValue, RgbaImage};
use minidex_runtime::webview_host::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

fn temp_prefs_path(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!(
        "minidex-webview-host-{}-{}-{}.xml",
        std::process::id(),
        tag,
        n
    ))
}

fn page_fetcher(
    pages: Vec<(&'static str, &'static str)>,
    log: Rc<RefCell<Vec<String>>>,
) -> impl FnMut(&str) -> Result<String, String> + 'static {
    move |url: &str| {
        log.borrow_mut().push(url.to_string());
        for (u, html) in &pages {
            if *u == url {
                return Ok(html.to_string());
            }
        }
        Err(format!("404 {}", url))
    }
}

// ---------------------------------------------------------------------------
// Navigation stack
// ---------------------------------------------------------------------------

#[test]
fn navigation_stack_load_url_load_data_and_history() {
    let fetched = Rc::new(RefCell::new(Vec::new()));
    let mut host = WebViewHost::new();
    host.set_fetcher(page_fetcher(
        vec![
            (
                "https://example.com/a",
                "<title>Page A</title><p>alpha</p>",
            ),
            (
                "https://example.com/b",
                "<title>Page B</title><p>beta</p>",
            ),
        ],
        fetched.clone(),
    ));

    match host.load_url("https://example.com/a").unwrap() {
        NavigationOutcome::Loaded { url, title, source } => {
            assert_eq!(url, "https://example.com/a");
            assert_eq!(title, "Page A");
            assert_eq!(source, NavigationSource::Engine);
        }
        other => panic!("unexpected outcome: {:?}", other),
    }
    assert_eq!(host.current_url(), "https://example.com/a");
    assert_eq!(host.title(), "Page A");
    assert!(host.document_text().contains("alpha"));
    // The engine starts with about:blank, so the first page can go back to it.
    assert_eq!(host.engine().history_len(), 2);
    assert!(host.can_go_back());
    assert!(!host.can_go_forward());

    // Relative navigation resolves against the current http(s) page.
    host.load_url("/b").unwrap();
    assert_eq!(host.current_url(), "https://example.com/b");
    assert_eq!(host.title(), "Page B");
    assert_eq!(
        fetched.borrow().as_slice(),
        &["https://example.com/a", "https://example.com/b"]
    );

    // Back / forward stack.
    assert!(host.can_go_back());
    assert!(host.go_back());
    assert_eq!(host.current_url(), "https://example.com/a");
    assert_eq!(host.title(), "Page A");
    assert!(host.can_go_forward());
    assert!(host.go_forward());
    assert_eq!(host.current_url(), "https://example.com/b");
    assert!(!host.go_forward());
    assert_eq!(host.engine().history_len(), 3); // about:blank, a, b
    assert_eq!(host.engine().history_index(), 2);

    // loadData.
    host.load_data("<title>Loaded</title><p>inline</p>", "text/html", "utf-8")
        .unwrap();
    assert_eq!(host.title(), "Loaded");
    assert_eq!(host.current_url(), "about:blank");
    assert!(host.document_text().contains("inline"));

    // loadData with base64 payload.
    host.load_data("PGI+aGk8L2I+", "text/html", "base64").unwrap();
    assert_eq!(host.document_text(), "hi");

    // loadDataWithBaseURL: relative links resolve against the base URL, the
    // history URL is recorded.
    host.load_data_with_base_url(
        Some("https://site.test/dir/"),
        "<link id='l'><a id='lnk' href='x.html'>go</a>",
        "text/html",
        "utf-8",
        Some("https://site.test/dir/page.html"),
    )
    .unwrap();
    assert_eq!(host.current_url(), "https://site.test/dir/page.html");
    assert_eq!(host.base_url().as_deref(), Some("https://site.test/dir/"));
    assert_eq!(
        host.evaluate_javascript("document.getElementById('lnk').href")
            .unwrap(),
        JsValue::String("https://site.test/dir/x.html".to_string())
    );

    // A new navigation truncates forward history.
    host.go_back();
    assert!(host.can_go_forward());
    host.load_url("https://example.com/a").unwrap();
    assert!(!host.can_go_forward());

    // Reload re-fetches the current http page.
    host.reload().unwrap();
    let fetch_count = fetched.borrow().len();
    assert_eq!(fetched.borrow()[fetch_count - 1], "https://example.com/a");

    // Visited history records navigations, most recent last.
    let visited: Vec<&str> = host.visited().iter().map(|p| p.url.as_str()).collect();
    assert!(visited.contains(&"https://example.com/a"));
    assert!(visited.contains(&"https://site.test/dir/page.html"));

    // clear_history keeps only the current entry.
    host.clear_history();
    assert_eq!(host.engine().history_len(), 1);
    assert!(!host.can_go_back());

    // Failures surface as engine errors and leave the page untouched.
    let before = host.current_url();
    let err = host.load_url("ftp://example.com/x").unwrap_err();
    assert_eq!(err.kind, HostErrorKind::Engine);
    assert!(err.message.contains("UnsupportedScheme"), "{:?}", err);
    assert_eq!(host.current_url(), before);
    let err = host.load_url("   ").unwrap_err();
    assert_eq!(err.kind, HostErrorKind::Engine);
    let err = host.load_url("https://example.com/missing").unwrap_err();
    assert!(err.message.contains("Network"), "{:?}", err);
    assert_eq!(host.current_url(), before);
    assert!(!host.go_back());
}

// ---------------------------------------------------------------------------
// OAuth redirects
// ---------------------------------------------------------------------------

#[test]
fn oauth_redirect_interception_and_callbacks() {
    let fetched = Rc::new(RefCell::new(Vec::new()));
    let mut host = WebViewHost::new();
    host.set_fetcher(page_fetcher(
        vec![
            (
                "https://app.example/home",
                "<title>Home</title><p>welcome</p>",
            ),
            (
                "https://app.example/home?code=zzz",
                "<title>Home Code</title><p>welcome back</p>",
            ),
        ],
        fetched.clone(),
    ));
    host.load_url("https://app.example/home").unwrap();

    host.register_oauth_redirect("myapp://oauth/callback");
    host.register_oauth_redirect_prefix("https://app.example/oauth/");
    assert!(host.is_oauth_redirect("myapp://oauth/callback?code=1"));
    assert!(host.is_oauth_redirect("https://app.example/oauth/done?code=1"));
    assert!(!host.is_oauth_redirect("https://app.example/home"));

    // Custom-scheme redirect is intercepted: no navigation, no fetch.
    let history_before = host.engine().history_len();
    let fetched_before = fetched.borrow().len();
    match host
        .load_url("myapp://oauth/callback?code=abc123&state=xyz")
        .unwrap()
    {
        NavigationOutcome::OAuthRedirect(cb) => {
            assert_eq!(cb.url, "myapp://oauth/callback?code=abc123&state=xyz");
            assert_eq!(cb.redirect_uri, "myapp://oauth/callback");
            assert_eq!(cb.code.as_deref(), Some("abc123"));
            assert_eq!(cb.state.as_deref(), Some("xyz"));
            assert_eq!(cb.error, None);
            assert!(cb.is_success());
            assert_eq!(cb.param("code"), Some("abc123"));
        }
        other => panic!("expected OAuth redirect, got {:?}", other),
    }
    assert_eq!(host.current_url(), "https://app.example/home");
    assert_eq!(host.title(), "Home");
    assert_eq!(host.engine().history_len(), history_before);
    assert_eq!(fetched.borrow().len(), fetched_before);
    assert_eq!(
        host.oauth_callback().and_then(|c| c.code.clone()),
        Some("abc123".to_string())
    );
    assert!(host.take_oauth_callback().is_some());
    assert!(host.take_oauth_callback().is_none());

    // Error callback via prefix with percent-encoded description.
    match host
        .load_url("https://app.example/oauth/done?error=access_denied&error_description=User%20denied&state=s1")
        .unwrap()
    {
        NavigationOutcome::OAuthRedirect(cb) => {
            assert_eq!(cb.error.as_deref(), Some("access_denied"));
            assert_eq!(cb.error_description.as_deref(), Some("User denied"));
            assert_eq!(cb.state.as_deref(), Some("s1"));
            assert_eq!(cb.code, None);
            assert!(!cb.is_success());
            assert_eq!(cb.redirect_uri, "https://app.example/oauth/");
        }
        other => panic!("expected OAuth redirect, got {:?}", other),
    }

    // Fragment parameters (implicit flow) are decoded too.
    match host
        .load_url("myapp://oauth/callback#access_token=tok%2B1&state=st&token_type=Bearer")
        .unwrap()
    {
        NavigationOutcome::OAuthRedirect(cb) => {
            assert_eq!(cb.param("access_token"), Some("tok+1"));
            assert_eq!(cb.state.as_deref(), Some("st"));
            assert_eq!(cb.error, None);
            assert!(!cb.is_success()); // no auth code in the implicit flow
        }
        other => panic!("expected OAuth redirect, got {:?}", other),
    }

    // A redirect-shaped URL on an unregistered path still navigates.
    match host
        .load_url("https://app.example/home?code=zzz")
        .unwrap()
    {
        NavigationOutcome::Loaded { title, .. } => assert_eq!(title, "Home Code"),
        other => panic!("expected a normal load, got {:?}", other),
    }
    assert!(host.oauth_callback().is_some()); // remains the previous callback
    assert_eq!(
        host.oauth_callback()
            .and_then(|c| c.param("access_token").map(str::to_string)),
        Some("tok+1".to_string())
    );

    // Events record the interception.
    let events = host.take_events();
    let redirects = events
        .iter()
        .filter(|e| matches!(e, HostEvent::OAuthRedirect { .. }))
        .count();
    assert_eq!(redirects, 3);
    // The non-matching load went through and did not add another redirect.
    assert!(events
        .iter()
        .any(|e| matches!(e, HostEvent::NavigationCompleted { url, .. } if url == "https://app.example/home?code=zzz")));

    host.clear_oauth_redirects();
    assert!(!host.is_oauth_redirect("myapp://oauth/callback?code=1"));
}

// ---------------------------------------------------------------------------
// Cookies
// ---------------------------------------------------------------------------

#[test]
fn cookie_matching_storage_and_rules() {
    let mut host = WebViewHost::new();

    // Basic set + host-only + Secure + HttpOnly + SameSite.
    match host
        .set_cookie(
            "https://example.com/login",
            "sid=abc; Path=/; Secure; HttpOnly; SameSite=Lax",
        )
        .unwrap()
    {
        CookieUpdate::Stored(c) => {
            assert_eq!(c.name, "sid");
            assert_eq!(c.value, "abc");
            assert_eq!(c.domain, "example.com");
            assert_eq!(c.path, "/");
            assert!(c.host_only);
            assert!(c.secure);
            assert!(c.http_only);
            assert_eq!(c.same_site.as_deref(), Some("lax"));
        }
        other => panic!("unexpected cookie update: {:?}", other),
    }
    assert_eq!(
        host.cookie_header("https://example.com/home"),
        "sid=abc"
    );
    // Secure cookies are not sent over http.
    assert_eq!(host.cookie_header("http://example.com/home"), "");
    assert_eq!(
        host.get_cookie("https://example.com/", "sid").as_deref(),
        Some("abc")
    );
    assert_eq!(host.cookies().len(), 1);

    // Domain cookies match subdomains (but not suffix lookalikes).
    host.set_cookie(
        "https://www.example.com/",
        "theme=dark; Domain=.example.com; Path=/",
    )
    .unwrap();
    assert_eq!(
        host.cookie_header("https://app.example.com/page"),
        "theme=dark"
    );
    assert_eq!(host.cookie_header("https://www.example.com/page"), "theme=dark");
    assert_eq!(host.cookie_header("https://notexample.com/"), "");

    // Path-scoped cookies and path boundary checking.
    host.set_cookie("https://example.com/app/", "pref=1; Path=/app")
        .unwrap();
    assert!(host.cookie_header("https://example.com/app/page").contains("pref=1"));
    assert!(host.cookie_header("https://example.com/app").contains("pref=1"));
    assert!(!host.cookie_header("https://example.com/apple").contains("pref=1"));
    assert!(!host.cookie_header("https://example.com/").contains("pref=1"));
    // Longer paths sort first in the header.
    let header = host.cookie_header("https://example.com/app/page");
    assert!(header.starts_with("pref=1"), "header was {:?}", header);

    // Replacing an existing cookie keeps one entry.
    host.set_cookie("https://example.com/login", "sid=rotated; Path=/; Secure")
        .unwrap();
    assert_eq!(
        host.get_cookie("https://example.com/", "sid").as_deref(),
        Some("rotated")
    );
    assert_eq!(
        host.cookies().iter().filter(|c| c.name == "sid").count(),
        1
    );

    // Max-Age <= 0 deletes.
    match host
        .set_cookie("https://example.com/login", "sid=; Path=/; Max-Age=0")
        .unwrap()
    {
        CookieUpdate::Removed(name) => assert_eq!(name, "sid"),
        other => panic!("unexpected cookie update: {:?}", other),
    }
    assert_eq!(host.get_cookie("https://example.com/", "sid"), None);

    // Rejections: domain mismatch, Secure from http, non-http URL, bad syntax.
    let rejected = host
        .set_cookie("https://example.com/", "x=1; Domain=other.com")
        .unwrap();
    assert!(matches!(rejected, CookieUpdate::Rejected(_)));
    let rejected = host
        .set_cookie("http://example.com/", "s=1; Secure")
        .unwrap();
    assert!(matches!(rejected, CookieUpdate::Rejected(_)));
    let rejected = host.set_cookie("ftp://example.com/", "a=1").unwrap();
    assert!(matches!(rejected, CookieUpdate::Rejected(_)));
    let rejected = host.set_cookie("https://example.com/", "novalue").unwrap();
    assert!(matches!(rejected, CookieUpdate::Rejected(_)));
    // Rejected cookies were not stored and events were emitted.
    assert_eq!(host.get_cookie("https://example.com/", "x"), None);
    assert_eq!(
        host.events()
            .iter()
            .filter(|e| matches!(e, HostEvent::CookieRejected { .. }))
            .count(),
        4
    );

    // remove_cookie / clear_cookies.
    assert!(host
        .remove_cookie("https://www.example.com/", "theme")
        .unwrap());
    assert_eq!(host.cookie_header("https://app.example.com/"), "");
    host.clear_cookies().unwrap();
    assert!(host.cookies().is_empty());

    // Persistence through SharedPreferences XML + JSON.
    let path = temp_prefs_path("cookies");
    {
        let mut host = WebViewHost::open(&path).unwrap();
        host.set_cookie(
            "https://example.com/",
            "session=persisted; Path=/; HttpOnly; Max-Age=3600",
        )
        .unwrap();
        host.set_cookie("https://example.com/", "pref=a=b; Path=/")
            .unwrap();
    }
    let xml = std::fs::read_to_string(&path).unwrap();
    assert!(xml.contains("webview.cookies"), "xml was {:?}", xml);
    assert!(xml.contains("session"), "xml was {:?}", xml);
    let host = WebViewHost::open(&path).unwrap();
    assert_eq!(
        host.cookie_header("https://example.com/"),
        "pref=a=b; session=persisted"
    );
    let stored = host
        .cookies()
        .iter()
        .find(|c| c.name == "session")
        .expect("session cookie restored");
    assert_eq!(stored.max_age, Some(3600));
    assert!(stored.http_only);

    // CookieJar JSON round-trip.
    let mut jar = CookieJar::new();
    jar.set_cookie("https://example.com/", "j=1; Path=/; Secure");
    let json = jar.to_json().to_json_string();
    let parsed = minidex_runtime::storage::JsonValue::parse(&json).unwrap();
    let restored = CookieJar::from_json(&parsed).unwrap();
    assert_eq!(restored.cookie_header("https://example.com/x"), "j=1");
    assert_eq!(restored.cookie_header("http://example.com/x"), "");

    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// JS bridge, evaluation, title/DOM updates
// ---------------------------------------------------------------------------

#[test]
fn js_bridge_registry_evaluation_and_title_updates() {
    let mut host = WebViewHost::new();
    host.load_data(
        "<title>Start</title><p id='p1'>Hello</p><input id='in1' value='old'>",
        "text/html",
        "utf-8",
    )
    .unwrap();
    assert_eq!(host.title(), "Start");

    let calls = Rc::new(RefCell::new(Vec::new()));
    let calls_ref = calls.clone();
    host.register_bridge("Bridge", move |method, args| {
        calls_ref
            .borrow_mut()
            .push(format!("{}/{}", method, args.len()));
        match method {
            "echo" => Ok(JsValue::String(
                args.iter()
                    .map(|a| a.to_js_string())
                    .collect::<Vec<_>>()
                    .join("|"),
            )),
            "add" => Ok(JsValue::Number(
                args.iter().filter_map(|a| a.as_f64()).sum::<f64>(),
            )),
            "fail" => Err("boom".to_string()),
            _ => Err("unknown method".to_string()),
        }
    })
    .unwrap();
    assert!(host.has_bridge("Bridge"));
    assert_eq!(host.bridge_names(), &["Bridge".to_string()]);
    assert_eq!(
        host.register_bridge("  ", |_, _| Ok(JsValue::Undefined))
            .unwrap_err()
            .kind,
        HostErrorKind::Engine
    );

    assert_eq!(
        host.evaluate_javascript("Bridge.echo('hi', 2, true)")
            .unwrap(),
        JsValue::String("hi|2|true".to_string())
    );
    assert_eq!(
        host.evaluate_javascript("window.Bridge.add(2, 3.5)")
            .unwrap(),
        JsValue::Number(5.5)
    );
    let err = host.evaluate_javascript("Bridge.fail()").unwrap_err();
    assert_eq!(err.kind, HostErrorKind::Engine);
    assert!(err.message.contains("boom"));
    let err = host.evaluate_javascript("Unknown.method()").unwrap_err();
    assert!(err.message.contains("UnknownInterface"));
    assert_eq!(
        calls.borrow().as_slice(),
        &[
            "echo/3".to_string(),
            "add/2".to_string(),
            "fail/0".to_string()
        ]
    );
    let bridge_events: Vec<(String, String, bool)> = host
        .events()
        .iter()
        .filter_map(|e| match e {
            HostEvent::BridgeCall {
                interface,
                method,
                ok,
            } => Some((interface.clone(), method.clone(), *ok)),
            _ => None,
        })
        .collect();
    assert_eq!(
        bridge_events,
        vec![
            ("Bridge".to_string(), "echo".to_string(), true),
            ("Bridge".to_string(), "add".to_string(), true),
            ("Bridge".to_string(), "fail".to_string(), false),
        ]
    );

    // Bridge call used as an assignment RHS (handled inside the engine).
    host.evaluate_javascript("document.title = Bridge.echo('FromBridge')")
        .unwrap();
    assert_eq!(host.title(), "FromBridge");

    // Plain DOM reads and writes.
    assert_eq!(
        host.evaluate_javascript("document.getElementById('p1').textContent")
            .unwrap(),
        JsValue::String("Hello".to_string())
    );
    host.evaluate_javascript("document.getElementById('p1').textContent = 'Updated'")
        .unwrap();
    assert_eq!(host.document_text(), "Updated");
    assert_eq!(
        host.evaluate_javascript("document.getElementById('in1').value")
            .unwrap()
            .as_str(),
        Some("old")
    );
    let err = host
        .evaluate_javascript("document.getElementById('nope').textContent = 'x'")
        .unwrap_err();
    assert!(err.message.contains("MissingElement"));

    // Title updates through evaluate_javascript and set_title emit events.
    host.clear_events();
    host.evaluate_javascript("document.title = 'Changed'")
        .unwrap();
    assert_eq!(host.title(), "Changed");
    host.set_title("Fancy 'quoted' title \\ end").unwrap();
    assert_eq!(host.title(), "Fancy 'quoted' title \\ end");
    let titles: Vec<String> = host
        .events()
        .iter()
        .filter_map(|e| match e {
            HostEvent::TitleChanged { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        titles,
        vec![
            "Changed".to_string(),
            "Fancy 'quoted' title \\ end".to_string()
        ]
    );
    assert_eq!(
        host.visited().last().map(|p| p.title.as_str()),
        Some("Fancy 'quoted' title \\ end")
    );

    // Disabling JavaScript blocks evaluation and bridge dispatch.
    host.set_setting("JavaScriptEnabled", "false").unwrap();
    let err = host.evaluate_javascript("document.title").unwrap_err();
    assert!(err.message.contains("JavascriptDisabled"), "{:?}", err);
    host.set_setting("JavaScriptEnabled", "true").unwrap();
    host.evaluate_javascript("document.title = 'Back'").unwrap();
    assert_eq!(host.title(), "Back");

    // Bridge shim exposes each registered interface.
    let shim = host.bridge_shim();
    assert!(shim.contains("window.Bridge = new Proxy"), "shim: {}", shim);
    assert!(shim.contains("__minidexBridge.call('Bridge'"), "shim: {}", shim);

    // Unregistering removes the interface.
    assert!(host.unregister_bridge("Bridge"));
    assert!(!host.has_bridge("Bridge"));
    assert!(!host.unregister_bridge("Bridge"));
    let err = host.evaluate_javascript("Bridge.echo('x')").unwrap_err();
    assert!(err.message.contains("UnknownInterface"));
}

// ---------------------------------------------------------------------------
// Screenshots + backend fallback
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct FakeBackend {
    log: Rc<RefCell<Vec<String>>>,
    fail_navigate: bool,
    fail_js: bool,
    screenshot: Rc<RefCell<Option<Vec<u8>>>>,
    title: Option<String>,
}

impl FakeBackend {
    fn new(log: Rc<RefCell<Vec<String>>>) -> FakeBackend {
        FakeBackend {
            log,
            fail_navigate: false,
            fail_js: false,
            screenshot: Rc::new(RefCell::new(None)),
            title: None,
        }
    }
}

impl WebViewBackend for FakeBackend {
    fn name(&self) -> &str {
        "fake"
    }

    fn navigate(&mut self, url: &str) -> Result<(), BackendError> {
        self.log.borrow_mut().push(format!("navigate:{}", url));
        if self.fail_navigate {
            Err(BackendError::new("navigate failed"))
        } else {
            Ok(())
        }
    }

    fn load_html(&mut self, html: &str, base_url: Option<&str>) -> Result<(), BackendError> {
        self.log.borrow_mut().push(format!(
            "load_html:{}:{}",
            html,
            base_url.unwrap_or("")
        ));
        Ok(())
    }

    fn set_setting(&mut self, key: &str, value: &str) -> Result<(), BackendError> {
        self.log
            .borrow_mut()
            .push(format!("setting:{}={}", key, value));
        Ok(())
    }

    fn evaluate_javascript(&mut self, script: &str) -> Result<JsValue, BackendError> {
        self.log.borrow_mut().push(format!("js:{}", script));
        if self.fail_js {
            Err(BackendError::new("js failed"))
        } else {
            Ok(JsValue::String("backend-js".to_string()))
        }
    }

    fn add_bridge(&mut self, name: &str) -> Result<(), BackendError> {
        self.log.borrow_mut().push(format!("bridge:{}", name));
        Ok(())
    }

    fn screenshot(&mut self, width: i32, height: i32) -> Result<RgbaImage, BackendError> {
        self.log
            .borrow_mut()
            .push(format!("screenshot:{}x{}", width, height));
        match self.screenshot.borrow().clone() {
            Some(pixels) => Ok(RgbaImage {
                width,
                height,
                pixels,
            }),
            None => Err(BackendError::new("no native surface")),
        }
    }

    fn title(&self) -> Option<String> {
        self.title.clone()
    }

    fn close(&mut self) -> Result<(), BackendError> {
        self.log.borrow_mut().push("close".to_string());
        Ok(())
    }
}

#[test]
fn screenshot_engine_backend_and_fallback() {
    let mut host = WebViewHost::new();
    host.load_url(
        "data:text/html,<body style='background-color:%230000ff'><p style='color:%23ffffff'>Hi</p></body>",
    )
    .unwrap();

    // No backend: the engine renderer produces the pixels.
    let shot = host.screenshot(64, 48).unwrap();
    assert_eq!(shot.source, ScreenshotSource::Engine);
    assert_eq!((shot.width, shot.height), (64, 48));
    assert_eq!(shot.pixels.len(), 64 * 48 * 4);
    assert_eq!(shot.get_pixel(0, 0), [0, 0, 255, 255]);
    assert!(shot
        .pixels
        .chunks_exact(4)
        .any(|p| p[0] > 200 && p[1] > 200 && p[2] > 200));
    assert_eq!(shot.get_pixel(-1, 0), [0, 0, 0, 0]);
    assert_eq!(
        host.screenshot(0, 10).unwrap_err().kind,
        HostErrorKind::InvalidSize
    );
    assert_eq!(
        host.screenshot(10, -1).unwrap_err().kind,
        HostErrorKind::InvalidSize
    );

    // Backend without a screenshot surface: falls back to the engine.
    let log = Rc::new(RefCell::new(Vec::new()));
    let backend = FakeBackend::new(log.clone());
    host.attach_backend(backend);
    assert_eq!(host.backend_name(), Some("fake"));
    host.clear_events();
    let shot = host.screenshot(32, 24).unwrap();
    assert_eq!(shot.source, ScreenshotSource::Engine);
    assert_eq!((shot.width, shot.height), (32, 24));
    assert_eq!(shot.get_pixel(0, 0), [0, 0, 255, 255]);
    assert!(host
        .events()
        .iter()
        .any(|e| matches!(e, HostEvent::ScreenshotFallback { reason } if reason == "no native surface")));
    assert_eq!(host.last_backend_error(), Some("no native surface"));
    assert!(log.borrow().iter().any(|l| l == "screenshot:32x24"));

    // Backend with a surface: its pixels win.
    let backend = FakeBackend::new(log.clone());
    let pixels = vec![7u8; 16 * 8 * 4];
    *backend.screenshot.borrow_mut() = Some(pixels);
    host.attach_backend(backend);
    let shot = host.screenshot(16, 8).unwrap();
    assert_eq!(shot.source, ScreenshotSource::Backend);
    assert_eq!((shot.width, shot.height), (16, 8));
    assert_eq!(shot.get_pixel(3, 4), [7, 7, 7, 7]);
}

// ---------------------------------------------------------------------------
// External backend orchestration
// ---------------------------------------------------------------------------

#[test]
fn backend_navigation_settings_js_and_fallback() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut host = WebViewHost::new();
    host.set_fetcher(page_fetcher(
        vec![
            ("https://example.com/", "<title>Engine Title</title><p>engine</p>"),
            ("https://example.com/next", "<title>Next</title><p>next</p>"),
        ],
        Rc::new(RefCell::new(Vec::new())),
    ));
    host.register_bridge("Bridge", |_, args| {
        Ok(JsValue::String(format!("bridge:{}", args.len())))
    })
    .unwrap();

    let mut backend = FakeBackend::new(log.clone());
    backend.title = Some("Backend Title".to_string());
    host.attach_backend(backend);
    assert!(host.has_backend());

    // Attaching pushed settings and existing bridge names to the backend.
    {
        let log = log.borrow();
        assert!(log.iter().any(|l| l.starts_with("setting:JavaScriptEnabled=")));
        assert!(log.iter().any(|l| l == "setting:UserAgentString=" || l.starts_with("setting:UserAgentString=Mozilla")));
        assert!(log.iter().any(|l| l == "bridge:Bridge"));
    }

    // URL navigation goes through the backend; the engine mirrors it.
    match host.load_url("https://example.com/").unwrap() {
        NavigationOutcome::Loaded { url, title, source } => {
            assert_eq!(url, "https://example.com/");
            assert_eq!(title, "Backend Title");
            assert_eq!(source, NavigationSource::Backend);
        }
        other => panic!("unexpected outcome: {:?}", other),
    }
    assert_eq!(host.title(), "Backend Title");
    assert!(log.borrow().iter().any(|l| l == "navigate:https://example.com/"));
    // Engine mirror still has the fetched DOM as screenshot/DOM fallback.
    assert!(host.document_text().contains("engine"));

    // loadData forwards decoded HTML + base URL to the backend.
    host.load_data_with_base_url(
        Some("https://base.test/"),
        "<p>hello</p>",
        "text/html",
        "utf-8",
        None,
    )
    .unwrap();
    assert!(log
        .borrow()
        .iter()
        .any(|l| l == "load_html:<p>hello</p>:https://base.test/"));

    // Non-bridge script evaluation is forwarded to the backend.
    assert_eq!(
        host.evaluate_javascript("document.title").unwrap(),
        JsValue::String("backend-js".to_string())
    );
    assert!(log.borrow().iter().any(|l| l == "js:document.title"));

    // Bridge calls still use the host registry while a backend is attached.
    let before = log.borrow().len();
    assert_eq!(
        host.evaluate_javascript("Bridge.echo('a', 'b')").unwrap(),
        JsValue::String("bridge:2".to_string())
    );
    assert_eq!(log.borrow().len(), before, "bridge call must not hit backend JS");

    // Backend JS failure falls back to the engine.
    host.detach_backend();
    assert!(log.borrow().iter().any(|l| l == "close"));
    assert!(!host.has_backend());
    let mut failing = FakeBackend::new(log.clone());
    failing.fail_js = true;
    host.attach_backend(failing);
    host.clear_events();
    assert_eq!(
        host.evaluate_javascript("document.title").unwrap(),
        JsValue::String(String::new())
    );
    assert!(host
        .events()
        .iter()
        .any(|e| matches!(e, HostEvent::BackendError { message } if message == "js failed")));
    assert_eq!(host.last_backend_error(), Some("js failed"));

    // Backend navigate failure falls back to the engine navigation.
    host.detach_backend();
    let mut failing = FakeBackend::new(log.clone());
    failing.fail_navigate = true;
    host.attach_backend(failing);
    host.clear_events();
    match host.load_url("https://example.com/next").unwrap() {
        NavigationOutcome::Loaded { url, source, .. } => {
            assert_eq!(url, "https://example.com/next");
            assert_eq!(source, NavigationSource::Engine);
        }
        other => panic!("unexpected outcome: {:?}", other),
    }
    assert_eq!(host.title(), "Next");
    assert!(host
        .events()
        .iter()
        .any(|e| matches!(e, HostEvent::BackendError { message } if message == "navigate failed")));

    // set_setting reaches both engine and backend.
    host.set_setting("SupportZoom", "true").unwrap();
    assert!(host.settings().support_zoom);
    assert!(log
        .borrow()
        .iter()
        .any(|l| l == "setting:SupportZoom=true"));
}

// ---------------------------------------------------------------------------
// Settings / history persistence and event listeners
// ---------------------------------------------------------------------------

#[test]
fn settings_and_history_persist_across_restore() {
    let path = temp_prefs_path("settings");
    let listener_events: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let mut host = WebViewHost::open(&path).unwrap();
        let listener_ref = listener_events.clone();
        host.set_event_listener(move |event| {
            let label = match event {
                HostEvent::NavigationCompleted { url, .. } => format!("nav:{}", url),
                HostEvent::TitleChanged { title, .. } => format!("title:{}", title),
                HostEvent::OAuthRedirect { .. } => "oauth".to_string(),
                other => format!("{:?}", other),
            };
            listener_ref.borrow_mut().push(label);
        });
        host.set_setting("JavaScriptEnabled", "false").unwrap();
        host.set_setting("UserAgentString", "AgentX/1.0").unwrap();
        host.set_setting("DomStorageEnabled", "true").unwrap();
        host.set_setting("LoadsImagesAutomatically", "false").unwrap();
        assert_eq!(
            host.set_setting("Nope", "true").unwrap_err().kind,
            HostErrorKind::Engine
        );

        host.set_fetcher(page_fetcher(
            vec![(
                "https://example.com/p",
                "<title>Persisted</title><p>body</p>",
            )],
            Rc::new(RefCell::new(Vec::new())),
        ));
        host.load_url("https://example.com/p").unwrap();
        host.save().unwrap();
    }
    assert!(listener_events
        .borrow()
        .iter()
        .any(|e| e == "nav:https://example.com/p"));
    assert!(listener_events
        .borrow()
        .iter()
        .any(|e| e == "title:Persisted"));

    // Restore into a fresh host from the same prefs file.
    let mut restored = WebViewHost::open(&path).unwrap();
    assert!(!restored.settings().java_script_enabled);
    assert_eq!(restored.settings().user_agent_string, "AgentX/1.0");
    assert!(restored.settings().dom_storage_enabled);
    assert!(!restored.settings().loads_images_automatically);
    assert_eq!(
        restored.visited(),
        &[VisitedPage {
            url: "https://example.com/p".to_string(),
            title: "Persisted".to_string(),
        }]
    );
    let err = restored.evaluate_javascript("1").unwrap_err();
    assert!(err.message.contains("JavascriptDisabled"));

    // apply_settings overwrites everything and persists.
    let mut changed = restored.settings().clone();
    changed.java_script_enabled = true;
    changed.support_zoom = true;
    changed.user_agent_string = "AgentY".to_string();
    restored.apply_settings(&changed).unwrap();
    let again = WebViewHost::open(&path).unwrap();
    assert!(again.settings().java_script_enabled);
    assert!(again.settings().support_zoom);
    assert_eq!(again.settings().user_agent_string, "AgentY");

    // SharedPreferences made of XML works the same way.
    let prefs = SharedPreferences::open(&path).unwrap();
    let from_xml = WebViewHost::with_prefs(prefs).unwrap();
    assert_eq!(from_xml.settings().user_agent_string, "AgentY");

    let _ = std::fs::remove_file(&path);
}

#[test]
fn url_and_redirect_helpers() {
    let parts = parse_url("HTTPS://User:pw@Example.COM:8443/a/b?x=1#frag").unwrap();
    assert_eq!(parts.scheme, "https");
    assert_eq!(parts.host, "example.com");
    assert_eq!(parts.port, Some(8443));
    assert_eq!(parts.path, "/a/b");
    assert_eq!(parts.query.as_deref(), Some("x=1"));
    assert_eq!(parts.fragment.as_deref(), Some("frag"));
    assert!(parse_url("relative/path").is_none());
    assert!(parse_url("mailto:user@example.com").is_none());
    let ipv6 = parse_url("http://[::1]:8080/x").unwrap();
    assert_eq!(ipv6.host, "[::1]");
    assert_eq!(ipv6.port, Some(8080));

    assert_eq!(percent_decode("a%2Fb%2Bc+d%20e"), "a/b+c d e");
    assert_eq!(percent_decode("100%"), "100%");
    assert_eq!(js_string_literal("it's\n"), "'it\\'s\\n'");

    let cb = parse_oauth_callback(
        "myapp://cb?code=1&state=s%3D2&code=2#error=ignored",
        "myapp://cb",
    );
    assert_eq!(cb.code.as_deref(), Some("1"));
    assert_eq!(cb.state.as_deref(), Some("s=2"));
    assert_eq!(cb.error.as_deref(), Some("ignored"));
    assert_eq!(cb.param("code"), Some("1"));
    assert!(!cb.is_success());
}
