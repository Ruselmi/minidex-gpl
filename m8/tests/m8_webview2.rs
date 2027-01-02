// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the WebView2 bridge: wrapper state machine, mock navigation,
//! HTML/data loading, the script/message bridge, visibility and fallback.

use minidex_m8::webview2::{
    candidate_loader_paths, html_data_url, locate_webview2_loader_from, validate_url,
    BackendPreference, NavigationState, WebView2, WebView2BackendKind, WebView2Config,
    WebView2Error, WebView2Event, WebView2State,
};
use std::path::PathBuf;

fn mock_config() -> WebView2Config {
    WebView2Config {
        backend: BackendPreference::Mock,
        visible: true,
        ..Default::default()
    }
}

#[test]
fn state_machine_ready_to_closed() {
    let mut wv = WebView2::new_mock(mock_config()).unwrap();
    assert_eq!(wv.state(), WebView2State::Ready);
    assert_eq!(wv.backend_kind(), WebView2BackendKind::Mock);
    assert!(wv.fallback_reason().is_none());
    assert!(wv.is_visible());
    assert_eq!(wv.navigation_state(), &NavigationState::Idle);
    assert_eq!(wv.current_url(), None);

    wv.hide().unwrap();
    let events = wv.poll();
    assert_eq!(events, vec![WebView2Event::VisibilityChanged(false)]);
    assert!(!wv.is_visible());

    wv.show().unwrap();
    let events = wv.poll();
    assert_eq!(events, vec![WebView2Event::VisibilityChanged(true)]);
    assert!(wv.is_visible());

    wv.close().unwrap();
    assert_eq!(wv.state(), WebView2State::Closed);
    assert!(!wv.is_visible());
    assert_eq!(wv.poll(), vec![WebView2Event::Closed]);
    // Closing again is idempotent and emits nothing new.
    wv.close().unwrap();
    assert!(wv.poll().is_empty());

    assert_eq!(
        wv.navigate("https://example.com"),
        Err(WebView2Error::Closed)
    );
    assert_eq!(wv.load_html("<p>x</p>"), Err(WebView2Error::Closed));
    assert_eq!(wv.load_data("<p>x</p>"), Err(WebView2Error::Closed));
    assert_eq!(wv.execute_script("1 + 1"), Err(WebView2Error::Closed));
    assert_eq!(wv.add_init_script("1"), Err(WebView2Error::Closed));
    assert_eq!(wv.reload(), Err(WebView2Error::Closed));
    assert_eq!(wv.go_back(), Err(WebView2Error::Closed));
    assert_eq!(wv.go_forward(), Err(WebView2Error::Closed));
    assert_eq!(wv.post_web_message("{}"), Err(WebView2Error::Closed));
    assert_eq!(wv.show(), Err(WebView2Error::Closed));
}

#[test]
fn mock_navigation_history_and_events() {
    let mut wv = WebView2::new_mock(mock_config()).unwrap();
    let a = "https://example.com/a";
    let b = "https://example.com/b";
    let c = "https://example.com/c";

    wv.navigate(a).unwrap();
    wv.navigate(b).unwrap();
    let events = wv.poll();
    assert_eq!(
        events,
        vec![
            WebView2Event::NavigationStarting(a.to_string()),
            WebView2Event::NavigationCompleted {
                url: a.to_string(),
                success: true
            },
            WebView2Event::NavigationStarting(b.to_string()),
            WebView2Event::NavigationCompleted {
                url: b.to_string(),
                success: true
            },
        ]
    );
    assert_eq!(wv.current_url(), Some(b));
    assert_eq!(
        wv.navigation_state(),
        &NavigationState::Loaded {
            url: b.to_string()
        }
    );
    assert!(wv.can_go_back());
    assert!(!wv.can_go_forward());

    assert!(wv.go_back().unwrap());
    let events = wv.poll();
    assert_eq!(events[0], WebView2Event::NavigationStarting(a.to_string()));
    assert_eq!(wv.current_url(), Some(a));
    assert!(!wv.can_go_back());
    assert!(wv.can_go_forward());
    assert!(!wv.go_back().unwrap());

    assert!(wv.go_forward().unwrap());
    let _ = wv.poll();
    assert_eq!(wv.current_url(), Some(b));
    assert!(!wv.go_forward().unwrap());

    // Going back then navigating truncates forward history.
    assert!(wv.go_back().unwrap());
    let _ = wv.poll();
    wv.navigate(c).unwrap();
    let _ = wv.poll();
    assert_eq!(wv.current_url(), Some(c));
    assert!(!wv.can_go_forward());
    assert!(wv.can_go_back());

    let mock = wv.mock_mut().unwrap();
    assert_eq!(mock.history(), &[a.to_string(), c.to_string()]);
    assert_eq!(mock.history_index(), 1);
    assert_eq!(mock.url(), Some(c));
}

#[test]
fn mock_reload_and_initial_config() {
    let mut wv = WebView2::new_mock(mock_config()).unwrap();
    wv.navigate("https://example.com/start").unwrap();
    let _ = wv.poll();

    wv.reload().unwrap();
    let events = wv.poll();
    assert_eq!(
        events,
        vec![
            WebView2Event::NavigationStarting("https://example.com/start".to_string()),
            WebView2Event::NavigationCompleted {
                url: "https://example.com/start".to_string(),
                success: true
            },
        ]
    );

    // Initial URL from config is applied and reported on first poll.
    let config = WebView2Config {
        url: Some("https://start.example/".to_string()),
        ..mock_config()
    };
    let mut wv = WebView2::new_mock(config).unwrap();
    assert_eq!(wv.current_url(), Some("https://start.example/"));
    assert_eq!(wv.poll().len(), 2);

    // Initial HTML from config is applied through NavigateToString.
    let config = WebView2Config {
        html: Some("<h1>boot</h1>".to_string()),
        ..mock_config()
    };
    let mut wv = WebView2::new_mock(config).unwrap();
    assert_eq!(wv.current_url(), Some("about:blank"));
    assert_eq!(wv.mock_mut().unwrap().html(), Some("<h1>boot</h1>"));
    assert_eq!(wv.poll().len(), 2);

    // Invalid initial URL is rejected before any backend is created.
    let config = WebView2Config {
        url: Some("javascript:alert(1)".to_string()),
        ..mock_config()
    };
    assert_eq!(
        WebView2::new_mock(config).err().unwrap(),
        WebView2Error::InvalidUrl("javascript:alert(1)".to_string())
    );

    // Zero-sized windows are rejected.
    let config = WebView2Config {
        width: 0,
        ..mock_config()
    };
    assert!(matches!(
        WebView2::new_mock(config),
        Err(WebView2Error::InvalidArgument(_))
    ));
}

#[test]
fn url_validation_and_data_urls() {
    assert!(validate_url("https://example.com").is_ok());
    assert!(validate_url("http://example.com/path?q=1").is_ok());
    assert!(validate_url("file:///C:/tmp/page.html").is_ok());
    assert!(validate_url("about:blank").is_ok());
    assert!(validate_url("data:text/html,<p>x</p>").is_ok());
    assert!(validate_url("").is_err());
    assert!(validate_url("example.com").is_err());
    assert!(validate_url("javascript:alert(1)").is_err());
    assert!(validate_url("https://").is_err());

    assert_eq!(
        html_data_url("<h1>Hi</h1>"),
        "data:text/html;charset=utf-8,%3Ch1%3EHi%3C%2Fh1%3E"
    );
    assert_eq!(html_data_url("a b"), "data:text/html;charset=utf-8,a%20b");

    let mut wv = WebView2::new_mock(mock_config()).unwrap();
    assert_eq!(
        wv.navigate("ftp://example.com"),
        Err(WebView2Error::InvalidUrl("ftp://example.com".to_string()))
    );
    assert!(wv.poll().is_empty());
    assert_eq!(wv.current_url(), None);

    wv.load_data("<p>Hello M8</p>").unwrap();
    let events = wv.poll();
    let expected = html_data_url("<p>Hello M8</p>");
    assert_eq!(events[0], WebView2Event::NavigationStarting(expected.clone()));
    assert_eq!(wv.current_url(), Some(expected.as_str()));
    assert_eq!(wv.mock_mut().unwrap().history(), &[expected]);
}

#[test]
fn mock_load_html_and_load_data() {
    let mut wv = WebView2::new_mock(mock_config()).unwrap();
    wv.load_html("<h1>Hello M8</h1>").unwrap();
    let events = wv.poll();
    assert_eq!(
        events,
        vec![
            WebView2Event::NavigationStarting("about:blank".to_string()),
            WebView2Event::NavigationCompleted {
                url: "about:blank".to_string(),
                success: true
            },
        ]
    );
    assert_eq!(wv.current_url(), Some("about:blank"));
    assert_eq!(
        wv.navigation_state(),
        &NavigationState::Loaded {
            url: "about:blank".to_string()
        }
    );
    assert_eq!(wv.mock_mut().unwrap().html(), Some("<h1>Hello M8</h1>"));

    // Navigating to a URL clears the last loaded HTML.
    wv.navigate("https://example.com").unwrap();
    let _ = wv.poll();
    assert_eq!(wv.mock_mut().unwrap().html(), None);
    assert_eq!(wv.current_url(), Some("https://example.com"));

    wv.load_data("<b>data</b>").unwrap();
    let _ = wv.poll();
    assert_eq!(wv.mock_mut().unwrap().html(), None);
    assert!(wv.current_url().unwrap().starts_with("data:text/html"));
}

#[test]
fn mock_script_and_message_bridge() {
    let mut wv = WebView2::new_mock(mock_config()).unwrap();

    let init_id = wv.add_init_script("window.__m8 = true;").unwrap();
    assert_eq!(init_id, "m8-init-1");
    assert_eq!(
        wv.poll(),
        vec![WebView2Event::InitScriptRegistered(init_id.clone())]
    );
    assert_eq!(
        wv.add_init_script("window.__m8Ready = true;").unwrap(),
        "m8-init-2"
    );
    let _ = wv.poll();

    wv.mock_mut()
        .unwrap()
        .set_script_result("navigator.userAgent", "\"M8WebView\"");
    let script_id = wv.execute_script("navigator.userAgent").unwrap();
    assert_eq!(script_id, 0);
    assert_eq!(
        wv.poll(),
        vec![WebView2Event::ScriptResult {
            id: script_id,
            result_json: "\"M8WebView\"".to_string()
        }]
    );

    // Unmatched scripts resolve to JSON null and ids increment.
    let script_id = wv.execute_script("document.title").unwrap();
    assert_eq!(script_id, 1);
    assert_eq!(
        wv.poll(),
        vec![WebView2Event::ScriptResult {
            id: script_id,
            result_json: "null".to_string()
        }]
    );

    wv.post_web_message(r#"{"type":"ready","n":1}"#).unwrap();
    wv.post_web_message_string("ping").unwrap();
    assert_eq!(wv.post_web_message(""), Err(WebView2Error::InvalidArgument("web message must not be empty".to_string())));
    assert_eq!(
        wv.execute_script("   "),
        Err(WebView2Error::InvalidArgument("script must not be empty".to_string()))
    );
    assert_eq!(
        wv.add_init_script(""),
        Err(WebView2Error::InvalidArgument("init script must not be empty".to_string()))
    );

    // Page-to-host messages are surfaced on poll.
    wv.mock_mut().unwrap().push_web_message(r#"{"type":"pong"}"#);
    assert_eq!(
        wv.poll(),
        vec![WebView2Event::WebMessageReceived(
            r#"{"type":"pong"}"#.to_string()
        )]
    );

    let mock = wv.mock_mut().unwrap();
    assert_eq!(
        mock.init_scripts(),
        &[
            ("m8-init-1".to_string(), "window.__m8 = true;".to_string()),
            (
                "m8-init-2".to_string(),
                "window.__m8Ready = true;".to_string()
            ),
        ]
    );
    assert_eq!(
        mock.executed_scripts(),
        &["navigator.userAgent".to_string(), "document.title".to_string()]
    );
    assert_eq!(
        mock.posted_messages(),
        &[
            (r#"{"type":"ready","n":1}"#.to_string(), true),
            ("ping".to_string(), false),
        ]
    );
}

#[test]
fn native_backend_failure_falls_back_to_mock() {
    let missing_loader = PathBuf::from("Z:/definitely-missing/m8/WebView2Loader.dll");
    let config = WebView2Config {
        backend: BackendPreference::Native,
        allow_mock_fallback: true,
        loader_path: Some(missing_loader.clone()),
        ..Default::default()
    };
    let wv = WebView2::new(config).unwrap();
    assert_eq!(wv.backend_kind(), WebView2BackendKind::Mock);
    let reason = wv.fallback_reason().expect("fallback reason recorded");
    assert!(reason.contains("WebView2"), "unexpected reason: {reason}");

    let config = WebView2Config {
        backend: BackendPreference::Native,
        allow_mock_fallback: false,
        loader_path: Some(missing_loader),
        ..Default::default()
    };
    let err = WebView2::new(config).err().expect("native backend must fail");
    assert!(matches!(err, WebView2Error::BackendUnavailable(_)));
}

#[test]
fn loader_discovery_uses_first_existing_candidate() {
    let candidates = candidate_loader_paths();
    assert!(!candidates.is_empty());
    assert!(candidates
        .iter()
        .any(|path| path.file_name().is_some_and(|name| name == "WebView2Loader.dll")));

    let dir = std::env::temp_dir().join(format!("m8-webview2-loader-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dll = dir.join("WebView2Loader.dll");
    let probe = [dir.join("missing.dll"), dll.clone()];
    assert_eq!(locate_webview2_loader_from(&probe), None);
    std::fs::write(&dll, b"not-a-real-dll").unwrap();
    assert_eq!(locate_webview2_loader_from(&probe), Some(dll.clone()));
    let _ = std::fs::remove_file(&dll);
    let _ = std::fs::remove_dir(&dir);
}
