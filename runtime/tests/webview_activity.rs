// SPDX-License-Identifier: GPL-3.0-or-later
//! WebView-as-View integration: activity lifecycle, view node rendering via
//! ui_skia, OAuth hand-off, JS bridge, back-key navigation, progress bar,
//! download interception and the mock backend path.

use minidex_runtime::ui_skia::{Canvas, Color};
use minidex_runtime::webview::{JsValue, RgbaImage};
use minidex_runtime::webview_activity::*;
use minidex_runtime::webview_host::{
    BackendError, NavigationSource, ScreenshotSource, WebViewBackend,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

fn temp_prefs_path(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!(
        "minidex-webview-activity-{}-{}-{}.xml",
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
// Lifecycle
// ---------------------------------------------------------------------------

#[test]
fn lifecycle_on_create_resume_pause_destroy() {
    let mut activity = WebViewActivity::new();
    assert_eq!(activity.lifecycle(), LifecycleState::Initial);
    assert!(!activity.is_created());

    // Resume before create is rejected; create only happens once.
    assert_eq!(
        activity.on_resume().unwrap_err().kind,
        ActivityErrorKind::InvalidState
    );
    assert_eq!(
        activity.on_pause().unwrap_err().kind,
        ActivityErrorKind::InvalidState
    );
    activity.on_create().unwrap();
    assert!(activity.is_created());
    assert_eq!(activity.lifecycle(), LifecycleState::Created);
    assert_eq!(
        activity.on_create().unwrap_err().kind,
        ActivityErrorKind::InvalidState
    );

    activity.on_resume().unwrap();
    assert!(activity.is_resumed());
    activity.on_pause().unwrap();
    assert!(activity.is_paused());
    // Paused can resume again, and only from resumed can we pause.
    assert_eq!(
        activity.on_pause().unwrap_err().kind,
        ActivityErrorKind::InvalidState
    );
    activity.on_resume().unwrap();
    assert!(activity.is_resumed());

    activity.destroy();
    assert!(activity.is_destroyed());
    // Destroy is idempotent.
    activity.destroy();
    assert!(activity.is_destroyed());

    // A destroyed activity rejects navigation and rendering.
    assert_eq!(
        activity.load_url("https://example.com/").unwrap_err().kind,
        ActivityErrorKind::Destroyed
    );
    assert_eq!(
        activity
            .load_data("<p>x</p>", "text/html", "utf-8")
            .unwrap_err()
            .kind,
        ActivityErrorKind::Destroyed
    );
    assert_eq!(
        activity.render_rgba(16, 16).unwrap_err().kind,
        ActivityErrorKind::Destroyed
    );
    assert_eq!(activity.on_back_pressed(), BackResult::ExitActivity);

    let states: Vec<&str> = activity
        .events()
        .iter()
        .filter_map(|e| match e {
            ActivityEvent::Lifecycle { state } => Some(match state {
                LifecycleState::Created => "created",
                LifecycleState::Resumed => "resumed",
                LifecycleState::Paused => "paused",
                LifecycleState::Destroyed => "destroyed",
                _ => "other",
            }),
            _ => None,
        })
        .collect();
    assert_eq!(states, vec!["created", "resumed", "paused", "resumed", "destroyed"]);
    assert!(activity
        .events()
        .iter()
        .any(|e| matches!(e, ActivityEvent::Destroyed)));
}

// ---------------------------------------------------------------------------
// loadData -> DOM render -> ui_skia RGBA
// ---------------------------------------------------------------------------

#[test]
fn load_data_renders_dom_to_ui_skia_rgba() {
    let mut activity = WebViewActivity::new();
    activity.on_create().unwrap();
    activity.on_resume().unwrap();

    let html = r#"<html><head><title>Loaded Page</title></head>
<body style="background-color:#ff0000">
<h1>Hello WebView</h1>
<a id="dl" href="/files/app.apk">Download</a>
<img src="pic.png" alt="pic">
</body></html>"#;
    match activity.load_data(html, "text/html", "utf-8").unwrap() {
        ActivityNavigation::Loaded { url, title, source } => {
            assert_eq!(url, "about:blank");
            assert_eq!(title, "Loaded Page");
            assert_eq!(source, NavigationSource::Engine);
        }
        other => panic!("unexpected outcome: {:?}", other),
    }

    // Node DOM snapshot mirrors the host page.
    let content = activity.content().clone();
    assert_eq!(content.url, "about:blank");
    assert_eq!(content.title, "Loaded Page");
    assert!(content.text.contains("Hello WebView"), "{:?}", content.text);
    assert_eq!(content.links.len(), 1);
    assert_eq!(content.links[0].href, "/files/app.apk");
    assert_eq!(content.images.len(), 1);
    assert_eq!(content.images[0].alt, "pic");

    // Load finished: progress reached 100 and the bar is hidden.
    assert_eq!(
        activity.progress(),
        ProgressState {
            visible: false,
            progress: 100
        }
    );

    // Render through ui_skia: body background fills the view, white text shows.
    let rendered = activity.render_rgba(64, 48).unwrap();
    assert_eq!((rendered.width, rendered.height), (64, 48));
    assert_eq!(rendered.pixels.len(), 64 * 48 * 4);
    assert_eq!(rendered.source, ScreenshotSource::Engine);
    assert_eq!(rendered.pixel(63, 47), [255, 0, 0, 255]);
    // Text is painted black on the red body.
    assert!(rendered
        .pixels
        .chunks_exact(4)
        .any(|p| p[0] < 80 && p[1] < 80 && p[2] < 80));
    let frame = activity.node().frame().expect("frame captured");
    assert_eq!((frame.width, frame.height), (64, 48));
    assert_eq!(frame.source, ScreenshotSource::Engine);
    assert_eq!(frame.pixel(0, 0), [255, 0, 0, 255]);

    // Progress bar overlay while a load is in flight: 50% filled at the top.
    activity.set_progress(50);
    assert!(activity.progress().visible);
    assert_eq!(activity.progress().progress, 50);
    let rendered = activity.render_rgba(64, 48).unwrap();
    assert_eq!(rendered.pixel(0, 0), [33, 150, 243, 255]);
    assert_eq!(rendered.pixel(31, 0), [33, 150, 243, 255]);
    assert_eq!(rendered.pixel(40, 0), [224, 224, 224, 255]);
    assert_eq!(rendered.pixel(0, 10), [255, 0, 0, 255]);

    // 100% hides the bar; disabling the bar hides it at any progress.
    activity.set_progress(100);
    assert!(!activity.progress().visible);
    let rendered = activity.render_rgba(64, 48).unwrap();
    assert_eq!(rendered.pixel(0, 0), [255, 0, 0, 255]);
    activity.set_progress(30);
    activity.set_progress_bar_enabled(false);
    let rendered = activity.render_rgba(64, 48).unwrap();
    assert_eq!(rendered.pixel(0, 0), [255, 0, 0, 255]);
    activity.set_progress_bar_enabled(true);

    // Invalid render sizes are rejected.
    assert_eq!(
        activity.render_rgba(0, 10).unwrap_err().kind,
        ActivityErrorKind::InvalidSize
    );
    assert_eq!(
        activity.render_rgba(10, 0).unwrap_err().kind,
        ActivityErrorKind::InvalidSize
    );
}

// ---------------------------------------------------------------------------
// View tree node
// ---------------------------------------------------------------------------

#[test]
fn view_node_measure_layout_draw_and_hit_test() {
    let mut activity = WebViewActivity::new();
    activity.load_data(
        "<body style='background-color:#000000'><p style='color:#ffffff'>node</p></body>",
        "text/html",
        "utf-8",
    )
    .unwrap();

    let node = activity.node_mut();
    assert_eq!(node.id(), 0);
    node.set_id(7);
    assert_eq!(node.id(), 7);
    // Auto size follows the available space until an explicit layout arrives.
    assert_eq!(node.measure(120.0, 80.0), (120.0, 80.0));
    assert_eq!(node.measured(), (120.0, 80.0));
    node.layout(4.0, 6.0, 40.0, 30.0);
    assert_eq!(node.bounds(), ViewRect::new(4.0, 6.0, 40.0, 30.0));
    assert_eq!(node.measure(120.0, 80.0), (40.0, 30.0));
    assert_eq!(node.bounds().right(), 44.0);
    assert_eq!(node.bounds().bottom(), 36.0);

    assert!(node.hit_test(10.0, 10.0));
    assert!(!node.hit_test(0.0, 0.0));
    assert!(!node.hit_test(43.9, 35.9) == false);
    let _ = node.hit_test(44.0, 36.0);
    node.set_visible(false);
    assert!(!node.hit_test(10.0, 10.0));
    node.set_visible(true);
    node.set_alpha(0.0);
    assert!(!node.hit_test(10.0, 10.0));
    node.set_alpha(1.5);
    assert_eq!(node.alpha(), 1.0);
    node.set_visible(true);

    // Capture at the canvas size, then draw the node into its bounds.
    act_capture(&mut activity);
    let mut canvas = Canvas::with_color(64, 48, Color::WHITE);
    assert!(activity.draw_into(&mut canvas));
    // Inside the node bounds: black page pixels. Outside: untouched white.
    let inside = canvas.pixel(10, 10);
    assert_eq!((inside.r, inside.g, inside.b), (0, 0, 0));
    let outside = canvas.pixel(1, 1);
    assert_eq!((outside.r, outside.g, outside.b), (255, 255, 255));

    // Hidden node paints nothing.
    activity.node_mut().set_visible(false);
    let mut canvas = Canvas::with_color(64, 48, Color::WHITE);
    assert!(!activity.draw_into(&mut canvas));
    assert_eq!(canvas.pixel(10, 10).r, 255);

    // A node with no frame draws nothing but still honours the progress bar.
    let empty = WebViewNode::new(1);
    let mut canvas = Canvas::new(16, 16);
    assert!(!empty.draw(&mut canvas, ProgressState::idle()));
    assert!(empty.draw(&mut canvas, ProgressState::at(50)));
}

fn act_capture(activity: &mut WebViewActivity) {
    activity.capture_frame(64, 48).unwrap();
}

// ---------------------------------------------------------------------------
// OAuth redirects
// ---------------------------------------------------------------------------

#[test]
fn oauth_redirect_handoff() {
    let fetched = Rc::new(RefCell::new(Vec::new()));
    let mut activity = WebViewActivity::new();
    activity.host_mut().set_fetcher(page_fetcher(
        vec![(
            "https://app.example/home",
            "<title>Home</title><p>welcome</p>",
        )],
        fetched.clone(),
    ));
    activity.on_create().unwrap();
    activity.on_resume().unwrap();
    activity.register_oauth_redirect("myapp://oauth/callback");
    activity.register_oauth_redirect_prefix("https://app.example/oauth/");

    activity.load_url("https://app.example/home").unwrap();
    assert_eq!(activity.url(), "https://app.example/home");
    let history_before = activity.host().engine().history_len();

    // Exact redirect: intercepted, no navigation, callback handed to the
    // activity (query parameters parsed and percent-decoded).
    match activity
        .load_url("myapp://oauth/callback?code=abc%20123&state=xyz")
        .unwrap()
    {
        ActivityNavigation::OAuthRedirect(cb) => {
            assert_eq!(cb.redirect_uri, "myapp://oauth/callback");
            assert_eq!(cb.code.as_deref(), Some("abc 123"));
            assert_eq!(cb.state.as_deref(), Some("xyz"));
            assert!(cb.is_success());
        }
        other => panic!("unexpected outcome: {:?}", other),
    }
    assert_eq!(activity.url(), "https://app.example/home");
    assert_eq!(activity.host().engine().history_len(), history_before);
    assert_eq!(activity.oauth_callback().unwrap().state.as_deref(), Some("xyz"));
    assert!(activity
        .events()
        .iter()
        .any(|e| matches!(e, ActivityEvent::OAuthRedirect { .. })));

    // Fragment tokens on a prefix redirect.
    match activity
        .load_url("https://app.example/oauth/done#access_token=tok&token_type=bearer")
        .unwrap()
    {
        ActivityNavigation::OAuthRedirect(cb) => {
            assert_eq!(cb.param("access_token"), Some("tok"));
            assert_eq!(cb.redirect_uri, "https://app.example/oauth/");
        }
        other => panic!("unexpected outcome: {:?}", other),
    }
    let taken = activity.take_oauth_callback().expect("callback pending");
    assert_eq!(taken.param("access_token"), Some("tok"));
    assert!(activity.take_oauth_callback().is_none());

    // A normal link still navigates.
    match activity.load_url("https://app.example/home").unwrap() {
        ActivityNavigation::Loaded { title, .. } => assert_eq!(title, "Home"),
        other => panic!("unexpected outcome: {:?}", other),
    }
    // An OAuth redirect that looks like a download is still an OAuth redirect.
    activity.register_oauth_redirect("https://app.example/oauth/return.apk");
    assert!(activity.is_oauth_redirect("https://app.example/oauth/return.apk?code=1"));
    match activity
        .load_url("https://app.example/oauth/return.apk?code=1")
        .unwrap()
    {
        ActivityNavigation::OAuthRedirect(cb) => assert_eq!(cb.code.as_deref(), Some("1")),
        other => panic!("unexpected outcome: {:?}", other),
    }
}

// ---------------------------------------------------------------------------
// JavaScript bridge
// ---------------------------------------------------------------------------

#[test]
fn js_bridge_registration_and_dispatch() {
    let mut activity = WebViewActivity::new();
    activity.on_create().unwrap();
    activity.load_data(
        "<title>Bridge</title><p id='out'>page</p>",
        "text/html",
        "utf-8",
    )
    .unwrap();

    activity
        .register_bridge("Android", |method, args| match method {
            "echo" => Ok(JsValue::String(format!("echo:{}", args.len()))),
            "sum" => {
                let total: f64 = args.iter().filter_map(|a| a.as_f64()).sum();
                Ok(JsValue::Number(total))
            }
            other => Err(format!("unknown method {}", other)),
        })
        .unwrap();
    assert!(activity.has_bridge("Android"));
    assert_eq!(activity.bridge_names(), &["Android".to_string()]);

    // Empty interface names are rejected.
    assert_eq!(
        activity
            .register_bridge("  ", |_, _| Ok(JsValue::Undefined))
            .unwrap_err()
            .kind,
        ActivityErrorKind::Host
    );

    // Page scripts reach the bridge through evaluate_javascript.
    assert_eq!(
        activity
            .evaluate_javascript("Android.echo('a', 'b')")
            .unwrap(),
        JsValue::String("echo:2".to_string())
    );
    assert_eq!(
        activity.evaluate_javascript("window.Android.sum(2, 3, 4)").unwrap(),
        JsValue::Number(9.0)
    );
    assert!(activity
        .evaluate_javascript("Android.missing()")
        .is_err());

    // DOM reads/writes still work, and the node snapshot follows the DOM.
    activity
        .evaluate_javascript("document.getElementById('out').textContent = 'changed'")
        .unwrap();
    activity.sync_content();
    assert!(activity.content().text.contains("changed"));

    // Registered interfaces appear in the shim used by external backends.
    let shim = activity.bridge_shim();
    assert!(shim.contains("window.Android"));

    assert!(activity.unregister_bridge("Android"));
    assert!(!activity.has_bridge("Android"));
    assert!(activity
        .evaluate_javascript("Android.echo('a')")
        .is_err());
}

// ---------------------------------------------------------------------------
// Back key navigation
// ---------------------------------------------------------------------------

#[test]
fn back_key_navigation_pops_history() {
    let mut activity = WebViewActivity::new();
    activity.on_create().unwrap();
    activity.on_resume().unwrap();

    // Loading two pages leaves about:blank -> page1 -> page2 in history.
    activity
        .load_data("<title>One</title><p>one</p>", "text/html", "utf-8")
        .unwrap();
    activity
        .load_data("<title>Two</title><p>two</p>", "text/html", "utf-8")
        .unwrap();
    assert_eq!(activity.title(), "Two");
    activity.clear_events();

    // Back pops to page one and the node content follows it.
    assert_eq!(activity.on_back_pressed(), BackResult::HandledByWebView);
    assert_eq!(activity.title(), "One");
    assert!(activity.content().text.contains("one"));
    assert_eq!(activity.progress().progress, 100);
    assert!(!activity.progress().visible);
    assert!(activity
        .events()
        .iter()
        .any(|e| matches!(e, ActivityEvent::BackHandled { .. })));

    // Alias dispatches the same way.
    assert_eq!(activity.on_key_back(), BackResult::HandledByWebView);
    assert_eq!(activity.url(), "about:blank");
    assert!(activity.host().can_go_forward());

    // No history left: the activity should finish.
    activity.clear_events();
    assert_eq!(activity.on_back_pressed(), BackResult::ExitActivity);
    assert!(!activity
        .events()
        .iter()
        .any(|e| matches!(e, ActivityEvent::BackHandled { .. })));
    assert!(activity
        .events()
        .iter()
        .any(|e| matches!(e, ActivityEvent::BackUnhandled)));

    // A fresh activity at about:blank exits immediately.
    let mut fresh = WebViewActivity::new();
    assert_eq!(fresh.on_back_pressed(), BackResult::ExitActivity);
}

// ---------------------------------------------------------------------------
// Downloads
// ---------------------------------------------------------------------------

#[test]
fn download_link_interception() {
    let mut activity = WebViewActivity::new();
    activity.on_create().unwrap();
    activity.load_data(
        "<a id='a' href='files/app.apk'>apk</a><a id='b' href='/doc.pdf?x=1'>pdf</a>",
        "text/html",
        "utf-8",
    )
    .unwrap();
    let url_before = activity.url();
    let history_before = activity.host().engine().history_len();

    // Intercepting links never navigates the WebView.
    let listened: Vec<String>;
    {
        let seen = Rc::new(RefCell::new(Vec::<String>::new()));
        let seen_ref = seen.clone();
        activity.set_download_listener(move |req| {
            seen_ref.borrow_mut().push(req.url.clone());
        });
        match activity
            .load_url("https://cdn.example/files/app.apk?token=1")
            .unwrap()
        {
            ActivityNavigation::Download(req) => {
                assert_eq!(req.url, "https://cdn.example/files/app.apk?token=1");
                assert_eq!(
                    req.mime_type.as_deref(),
                    Some("application/vnd.android.package-archive")
                );
                assert!(req.user_agent.as_deref().unwrap_or("").contains("Mozilla"));
            }
            other => panic!("unexpected outcome: {:?}", other),
        }
        listened = seen.borrow().clone();
    }
    assert_eq!(listened, vec!["https://cdn.example/files/app.apk?token=1"]);
    assert_eq!(activity.url(), url_before);
    assert_eq!(activity.host().engine().history_len(), history_before);
    assert_eq!(activity.downloads().len(), 1);
    assert!(activity
        .events()
        .iter()
        .any(|e| matches!(e, ActivityEvent::DownloadRequested { .. })));

    // Relative link and query-string extension handling.
    assert!(activity.should_intercept_download("/doc.pdf?x=1"));
    assert!(activity.should_intercept_download("files/archive.ZIP#latest"));
    assert!(!activity.should_intercept_download("https://example.com/page.html"));
    assert!(!activity.should_intercept_download("https://example.com/"));
    assert!(!activity.should_intercept_download("myapp://oauth/callback?code=1"));
    match activity.load_url("/doc.pdf?x=1").unwrap() {
        ActivityNavigation::Download(req) => {
            assert_eq!(req.mime_type.as_deref(), Some("application/pdf"));
        }
        other => panic!("unexpected outcome: {:?}", other),
    }
    assert_eq!(activity.downloads().len(), 2);
    assert_eq!(activity.take_downloads().len(), 2);
    assert!(activity.downloads().is_empty());

    // Unknown extension still downloads when listed explicitly.
    activity.set_download_extensions(&[".bin", "custom"]);
    assert_eq!(
        activity.download_extensions(),
        &["bin".to_string(), "custom".to_string()]
    );
    assert!(activity.should_intercept_download("https://example.com/payload.bin"));
    assert!(!activity.should_intercept_download("https://example.com/app.apk"));
    match activity.load_url("https://example.com/payload.bin").unwrap() {
        ActivityNavigation::Download(req) => {
            assert_eq!(req.mime_type.as_deref(), Some("application/octet-stream"));
        }
        other => panic!("unexpected outcome: {:?}", other),
    }

    // Interception can be disabled; downloads can also be started directly.
    activity.set_download_interception(false);
    assert!(!activity.should_intercept_download("https://example.com/app.apk"));
    activity.set_download_interception(true);
    let req = activity.request_download("https://example.com/notes.txt");
    assert_eq!(req.mime_type.as_deref(), Some("application/octet-stream"));
    assert_eq!(activity.downloads().len(), 2);
    activity.clear_downloads();
    assert!(activity.downloads().is_empty());

    // Extension and MIME helpers.
    assert_eq!(extension_of("https://x.test/a/b.MP4?q=1#f"), Some("mp4".to_string()));
    assert_eq!(extension_of("https://x.test/a/b"), None);
    assert_eq!(
        mime_type_for_extension("zip"),
        Some("application/zip")
    );
}

// ---------------------------------------------------------------------------
// Mock backend
// ---------------------------------------------------------------------------

struct FakeBackend {
    log: Rc<RefCell<Vec<String>>>,
    screenshot: Rc<RefCell<Option<Vec<u8>>>>,
    title: Option<String>,
}

impl FakeBackend {
    fn new(log: Rc<RefCell<Vec<String>>>) -> FakeBackend {
        FakeBackend {
            log,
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
        Ok(())
    }

    fn load_html(&mut self, html: &str, base_url: Option<&str>) -> Result<(), BackendError> {
        self.log.borrow_mut().push(format!(
            "load_html:{}:{}",
            html,
            base_url.unwrap_or("")
        ));
        Ok(())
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
fn mock_backend_load_data_screenshot_and_fallback() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut activity = WebViewActivity::new();
    activity.on_create().unwrap();
    activity.on_resume().unwrap();

    // Bridge registered before attach is pushed to the backend.
    activity
        .register_bridge("Host", |method, _| Ok(JsValue::String(method.to_string())))
        .unwrap();

    let backend = FakeBackend::new(log.clone());
    activity.host_mut().attach_backend(backend);
    assert!(activity.host().has_backend());
    assert!(log.borrow().iter().any(|l| l == "bridge:Host"));

    // loadData forwards the HTML to the backend and reports Backend source.
    match activity
        .load_data("<p>backend body</p>", "text/html", "utf-8")
        .unwrap()
    {
        ActivityNavigation::Loaded { source, .. } => {
            assert_eq!(source, NavigationSource::Backend);
        }
        other => panic!("unexpected outcome: {:?}", other),
    }
    assert!(log
        .borrow()
        .iter()
        .any(|l| l == "load_html:<p>backend body</p>:"));

    // Backend pixels win when it can screenshot; the frame/source reflect it.
    let colored: Vec<u8> = std::iter::repeat([0u8, 200, 0, 255])
        .take(32 * 24)
        .flatten()
        .collect();
    {
        let backend = FakeBackend::new(log.clone());
        *backend.screenshot.borrow_mut() = Some(colored.clone());
        activity.host_mut().attach_backend(backend);
    }
    let rendered = activity.render_rgba(32, 24).unwrap();
    assert_eq!(rendered.source, ScreenshotSource::Backend);
    assert_eq!(rendered.pixel(0, 0), [0, 200, 0, 255]);
    assert_eq!(rendered.pixel(31, 23), [0, 200, 0, 255]);
    assert_eq!(activity.node().frame().unwrap().source, ScreenshotSource::Backend);

    // Backend screenshot failure falls back to the engine's DOM renderer.
    activity.host_mut().detach_backend();
    let backend = FakeBackend::new(log.clone());
    activity.host_mut().attach_backend(backend);
    activity
        .load_data(
            "<body style='background-color:#0000ff'></body>",
            "text/html",
            "utf-8",
        )
        .unwrap();
    let rendered = activity.render_rgba(24, 16).unwrap();
    assert_eq!(rendered.source, ScreenshotSource::Engine);
    assert_eq!(rendered.pixel(0, 0), [0, 0, 255, 255]);

    // destroy closes the attached backend and saves/persists nothing broken.
    let before_close = log.borrow().len();
    activity.destroy();
    assert!(log.borrow().len() > before_close);
    assert!(log.borrow().iter().any(|l| l == "close"));
    assert!(!activity.host().has_backend());
}

// ---------------------------------------------------------------------------
// loadUrl, progress events and persistence
// ---------------------------------------------------------------------------

#[test]
fn load_url_progress_events_and_listener() {
    let fetched = Rc::new(RefCell::new(Vec::new()));
    let mut activity = WebViewActivity::new();
    activity.host_mut().set_fetcher(page_fetcher(
        vec![
            ("https://example.com/a", "<title>Page A</title><p>alpha</p>"),
            ("https://example.com/b", "<title>Page B</title><p>beta</p>"),
        ],
        fetched.clone(),
    ));
    activity.on_create().unwrap();
    activity.on_resume().unwrap();

    let seen = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen_ref = seen.clone();
    activity.set_event_listener(move |event| {
        let label = match event {
            ActivityEvent::LoadStarted { .. } => "started",
            ActivityEvent::Progress { progress } => {
                if progress.progress == 100 {
                    "progress-100"
                } else {
                    "progress-start"
                }
            }
            ActivityEvent::LoadFinished { .. } => "finished",
            ActivityEvent::DownloadRequested { .. } => "download",
            ActivityEvent::OAuthRedirect { .. } => "oauth",
            ActivityEvent::Lifecycle { .. } => "lifecycle",
            ActivityEvent::BackHandled { .. } => "back",
            ActivityEvent::BackUnhandled => "back-exit",
            ActivityEvent::Destroyed => "destroyed",
        };
        seen_ref.borrow_mut().push(label.to_string());
    });

    match activity.load_url("https://example.com/a").unwrap() {
        ActivityNavigation::Loaded { url, title, source } => {
            assert_eq!(url, "https://example.com/a");
            assert_eq!(title, "Page A");
            assert_eq!(source, NavigationSource::Engine);
        }
        other => panic!("unexpected outcome: {:?}", other),
    }
    assert_eq!(
        seen.borrow().as_slice(),
        ["progress-start", "started", "progress-100", "finished"]
    );
    assert_eq!(activity.progress().progress, 100);
    assert!(!activity.progress().visible);
    assert!(activity.content().text.contains("alpha"));

    // Relative navigation resolves against the current http page.
    activity.load_url("/b").unwrap();
    assert_eq!(activity.url(), "https://example.com/b");
    assert_eq!(
        fetched.borrow().as_slice(),
        &["https://example.com/a", "https://example.com/b"]
    );

    // A failed navigation reports a host error and resets the progress bar.
    let err = activity.load_url("https://example.com/missing").unwrap_err();
    assert_eq!(err.kind, ActivityErrorKind::Host);
    assert!(err.message.contains("Network"), "{}", err.message);
    assert_eq!(activity.progress(), ProgressState::idle());
    assert_eq!(activity.url(), "https://example.com/b");

    // Explicit progress updates clamp and dedupe.
    activity.clear_events();
    activity.set_progress(250);
    assert_eq!(activity.progress().progress, 100);
    assert!(!activity.progress().visible);
    assert_eq!(activity.events().len(), 1);
    activity.set_progress(100);
    assert_eq!(activity.events().len(), 1);
}

#[test]
fn activity_prefs_persist_across_pause_and_destroy() {
    let path = temp_prefs_path("activity");
    {
        let mut activity = WebViewActivity::open(&path).unwrap();
        activity.on_create().unwrap();
        activity.on_resume().unwrap();
        activity
            .host_mut()
            .set_setting("UserAgentString", "ActivityAgent/1.0")
            .unwrap();
        activity.on_pause().unwrap();
        activity.on_resume().unwrap();
        activity.destroy();
    }
    let reopened = WebViewActivity::open(&path).unwrap();
    assert_eq!(
        reopened
            .host()
            .get_setting("UserAgentString")
            .as_deref(),
        Some("ActivityAgent/1.0")
    );
    let _ = std::fs::remove_file(&path);
}
