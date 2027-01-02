// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.3 minimal WebView: HTML parser/renderer, entities, CSS, RGBA rendering,
//! loadData/data URLs, history, settings, JS evaluation and the bridge.

use minidex_runtime::webview::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn html_parse_extracts_title_text_links_images_forms() {
    let html = r#"<!DOCTYPE html><html><head><title>Test &amp; Demo</title>
<style>.x { color: red; }</style></head><body>
<h1>Hello &lt;World&gt;</h1>
<p id="p1">A <b>bold</b> &amp; &#65;&#x42; &nbsp;end</p>
<a id="l1" href="/docs?a=1&amp;b=2">Read <em>more</em></a>
<img src="pic.png" alt="A pic" width="64" height="32">
<form action="/submit" method="POST">
  <input type="text" name="q" value="hi" placeholder="search" required>
  <input type="checkbox" name="ok" checked>
  <textarea name="note">note</textarea>
  <button name="go">Go</button>
</form>
</body></html>"#;
    let doc = parse_html(html);
    assert_eq!(doc.title, "Test & Demo");
    assert_eq!(doc.links.len(), 1);
    assert_eq!(doc.links[0].id.as_deref(), Some("l1"));
    assert_eq!(doc.links[0].href, "/docs?a=1&b=2");
    assert_eq!(doc.links[0].text, "Read more");
    assert_eq!(doc.images.len(), 1);
    assert_eq!(doc.images[0].src, "pic.png");
    assert_eq!(doc.images[0].alt, "A pic");
    assert_eq!(doc.images[0].width, Some(64));
    assert_eq!(doc.images[0].height, Some(32));
    assert_eq!(doc.forms.len(), 1);
    let form = &doc.forms[0];
    assert_eq!(form.action.as_deref(), Some("/submit"));
    assert_eq!(form.method, "post");
    assert_eq!(form.inputs.len(), 4);
    assert_eq!(form.inputs[0].input_type, "text");
    assert_eq!(form.inputs[0].name, "q");
    assert_eq!(form.inputs[0].value.as_deref(), Some("hi"));
    assert_eq!(form.inputs[0].placeholder.as_deref(), Some("search"));
    assert!(form.inputs[0].required);
    assert_eq!(form.inputs[1].input_type, "checkbox");
    assert!(form.inputs[1].checked);
    assert_eq!(form.inputs[2].tag, "textarea");
    assert_eq!(form.inputs[2].value.as_deref(), Some("note"));
    assert_eq!(form.inputs[3].tag, "button");
    assert_eq!(form.inputs[3].value.as_deref(), Some("Go"));

    let text = doc.render_text();
    assert!(text.contains("Hello <World>"), "text was: {:?}", text);
    assert!(text.contains("A bold & AB end"), "text was: {:?}", text);
    assert!(text.contains("Read more"), "text was: {:?}", text);
    assert!(!text.contains("color: red"));
    assert_eq!(doc.find_element("h1").map(|e| e.tag.as_str()), Some("h1"));
    assert_eq!(doc.find_by_id("p1").map(|e| e.tag.as_str()), Some("p"));
}

#[test]
fn entities_decode_named_numeric_and_unknown() {
    assert_eq!(
        decode_entities("&amp;&lt;&gt;&quot;&apos;&nbsp;&#65;&#x41;&#x1F600;&unknown;"),
        "&<>\"'\u{a0}AA\u{1F600}&unknown;"
    );
    assert_eq!(decode_entities("plain text"), "plain text");
}

#[test]
fn text_rendering_handles_blocks_lists_scripts_and_pre() {
    let html = r#"<div><h1>Title</h1><p>First sentence with <a href="/x">link</a>.</p>
<ul><li>One</li><li>Two</li></ul>
<p>Hidden<script>bad()</script><span style="display:none">nope</span> shown<br>next</p>
<pre>a  b
c</pre></div>"#;
    let doc = parse_html(html);
    let text = doc.render_text();
    let expected = "Title\n\nFirst sentence with link.\n\n- One\n- Two\n\nHidden shown\nnext\n\na  b\nc";
    assert_eq!(text, expected);
    assert!(!text.contains("bad()"));
    assert!(!text.contains("nope"));
    // Malformed HTML: unclosed tags are closed at EOF, stray closers ignored.
    let doc = parse_html("<p>one<p>two</div><span> three");
    assert_eq!(doc.render_text(), "one\n\ntwo three");
}

#[test]
fn inline_css_and_colors_parse() {
    let style = parse_inline_style(
        "color: #ff0000; background-color: rgba(0, 128, 255, 0.5); width: 50%; height: 40px; font-size: 16px; display: none; text-align: center; font-weight: bold",
    );
    assert_eq!(style.color, Some([255, 0, 0, 255]));
    assert_eq!(style.background_color, Some([0, 128, 255, 128]));
    assert_eq!(style.width, Some(CssLength::Percent(50.0)));
    assert_eq!(style.height, Some(CssLength::Px(40.0)));
    assert_eq!(style.font_size, Some(16));
    assert_eq!(style.display, Some(CssDisplay::None));
    assert_eq!(style.text_align, Some(TextAlign::Center));
    assert_eq!(style.bold, Some(true));

    assert_eq!(parse_css_color("#abc"), Some([170, 187, 204, 255]));
    assert_eq!(parse_css_color("#102030"), Some([16, 32, 48, 255]));
    assert_eq!(parse_css_color("rgb(1, 2, 3)"), Some([1, 2, 3, 255]));
    assert_eq!(parse_css_color("blue"), Some([0, 0, 255, 255]));
    assert_eq!(parse_css_color("transparent"), Some([0, 0, 0, 0]));
    assert_eq!(parse_css_color("not-a-color"), None);

    let doc = parse_html(
        r#"<div id="d" style="color: red; width: 30px; height: 10px">x</div><img src="a" width="12">"#,
    );
    let div = doc.find_by_id("d").unwrap();
    let computed = div.computed_style();
    assert_eq!(computed.color, Some([255, 0, 0, 255]));
    assert_eq!(computed.width, Some(CssLength::Px(30.0)));
    assert_eq!(computed.height, Some(CssLength::Px(10.0)));
    assert_eq!(doc.images[0].width, Some(12));
}

#[test]
fn rgba_rendering_draws_background_blocks_text_and_images() {
    let html = r#"<body style="background-color:#ffffff">
<div style="background-color: rgb(255,0,0); width: 40px; height: 20px"></div>
<p style="color:#0000ff">Hi</p>
<img src="x" width="10" height="10">
</body>"#;
    let img = render_html_image(html, 100, 100);
    assert_eq!(img.width, 100);
    assert_eq!(img.height, 100);
    assert_eq!(img.get_pixel(0, 0), [255, 255, 255, 255]);
    assert_eq!(img.get_pixel(10, 10), [255, 0, 0, 255]);
    assert_eq!(img.get_pixel(47, 27), [255, 0, 0, 255]);

    let mut blue_pixels = 0;
    for y in 28..45 {
        for x in 0..60 {
            if img.get_pixel(x, y) == [0, 0, 255, 255] {
                blue_pixels += 1;
            }
        }
    }
    assert!(blue_pixels > 0, "expected blue text pixels");

    // The image placeholder is drawn after the paragraph with a border.
    let mut border_pixels = 0;
    for y in 35..60 {
        for x in 0..40 {
            if img.get_pixel(x, y) == [102, 102, 102, 255] {
                border_pixels += 1;
            }
        }
    }
    assert!(border_pixels > 0, "expected image border pixels");

    let surface = img.to_rgb_surface();
    assert_eq!(surface.width, 100);
    assert_eq!(surface.height, 100);
    assert_eq!(surface.pixels.len(), 100 * 100 * 3);
    assert_eq!(&surface.pixels[0..3], &[255, 255, 255]);
    let rgb = img.to_rgb_surface_on(minidex_runtime::surface::Rgb::new(0, 0, 0));
    assert_eq!(rgb.pixels.len(), 100 * 100 * 3);

    let empty = render_html_image("<p>x</p>", 0, 0);
    assert_eq!(empty.width, 0);
    assert_eq!(empty.pixels.len(), 0);
}

#[test]
fn data_urls_and_load_data() {
    let mut wv = WebView::new();
    assert_eq!(wv.get_url(), "about:blank");

    wv.load_url("data:text/html,<title>Data%20Page</title><h1>Hi%20there</h1>")
        .unwrap();
    assert_eq!(wv.get_title(), "Data Page");
    assert_eq!(wv.render_text(), "Hi there");
    assert!(wv.get_url().starts_with("data:text/html,"));
    assert!(wv.get_error().is_none());

    wv.load_url("data:text/html;base64,PGgxPkJhc2U2NDwvaDE+")
        .unwrap();
    assert_eq!(wv.get_title(), "");
    assert_eq!(wv.render_text(), "Base64");

    wv.load_data("<title>Loaded</title><p>Body</p>", "text/html", "utf-8")
        .unwrap();
    assert_eq!(wv.get_url(), "about:blank");
    assert_eq!(wv.get_title(), "Loaded");
    assert_eq!(wv.render_text(), "Body");

    wv.load_data("PGgxPkJhc2U2NDwvaDE+", "text/html", "base64")
        .unwrap();
    assert_eq!(wv.render_text(), "Base64");

    wv.load_data_with_base_url(
        Some("https://example.com/app/index.html"),
        "<a id='a' href='next.html'>N</a>",
        "text/html",
        "utf-8",
        Some("https://example.com/app/history"),
    )
    .unwrap();
    assert_eq!(wv.get_url(), "https://example.com/app/history");
    assert_eq!(
        wv.base_url(),
        Some("https://example.com/app/index.html")
    );
    assert_eq!(
        wv.evaluate_javascript("document.getElementById('a').href")
            .unwrap(),
        JsValue::String("https://example.com/app/next.html".to_string())
    );
    assert_eq!(wv.images().len(), 0);
    assert_eq!(wv.forms().len(), 0);
}

#[test]
fn unsupported_scheme_sets_error_state() {
    let mut wv = WebView::new();
    wv.load_url("data:text/html,<p>ok</p>").unwrap();
    let err = wv.load_url("ftp://example.com/x").unwrap_err();
    assert_eq!(err.kind, WebViewErrorKind::UnsupportedScheme);
    assert_eq!(
        wv.get_error().unwrap().kind,
        WebViewErrorKind::UnsupportedScheme
    );
    // Current page is preserved on a failed load.
    assert!(wv.get_url().starts_with("data:"));
    assert_eq!(wv.render_text(), "ok");

    assert_eq!(
        wv.load_url("file:///etc/passwd").unwrap_err().kind,
        WebViewErrorKind::UnsupportedScheme
    );
    assert_eq!(
        wv.load_url("data:no-comma").unwrap_err().kind,
        WebViewErrorKind::InvalidDataUrl
    );
    assert_eq!(
        wv.load_url("").unwrap_err().kind,
        WebViewErrorKind::InvalidUrl
    );

    wv.load_url("about:blank").unwrap();
    assert!(wv.get_error().is_none());
    assert_eq!(wv.get_url(), "about:blank");
    assert_eq!(wv.render_text(), "");
}

#[test]
fn http_is_tracked_and_only_fetched_through_injected_fetcher() {
    let mut wv = WebView::new();
    wv.load_url("https://example.com/page").unwrap();
    assert_eq!(wv.get_url(), "https://example.com/page");
    assert_eq!(wv.get_title(), "");
    assert_eq!(wv.render_text(), "");
    assert!(wv.get_error().is_none());

    wv.set_fetcher(|url| match url {
        "https://example.com/page" => {
            Ok("<title>Fetched</title><p>Hello net</p>".to_string())
        }
        "https://example.com/next" => Ok("<p>Next</p>".to_string()),
        other => Err(format!("404 {}", other)),
    });
    wv.reload().unwrap();
    assert_eq!(wv.get_title(), "Fetched");
    assert_eq!(wv.render_text(), "Hello net");

    // Relative navigation resolves against the tracked http URL.
    wv.load_url("next").unwrap();
    assert_eq!(wv.get_url(), "https://example.com/next");
    assert_eq!(wv.render_text(), "Next");

    // Fetcher failures surface as network errors and keep the page.
    let err = wv.load_url("https://example.com/missing").unwrap_err();
    assert_eq!(err.kind, WebViewErrorKind::Network);
    assert_eq!(
        wv.get_error().unwrap().kind,
        WebViewErrorKind::Network
    );
    assert_eq!(wv.get_url(), "https://example.com/next");
    assert_eq!(wv.render_text(), "Next");

    wv.clear_fetcher();
    wv.load_url("http://example.org/plain").unwrap();
    assert_eq!(wv.get_url(), "http://example.org/plain");
    assert_eq!(wv.render_text(), "");
}

#[test]
fn history_back_forward_reload_and_truncation() {
    let mut wv = WebView::new();
    wv.load_data("<title>One</title><p>First</p>", "text/html", "utf-8")
        .unwrap();
    wv.load_url("data:text/html,<title>Two</title><p>Second</p>")
        .unwrap();
    assert_eq!(wv.get_title(), "Two");
    assert_eq!(wv.history_len(), 3);
    assert_eq!(wv.history_index(), 2);
    assert!(wv.can_go_back());
    assert!(!wv.can_go_forward());

    assert!(wv.go_back());
    assert_eq!(wv.get_title(), "One");
    assert_eq!(wv.render_text(), "First");
    assert!(wv.can_go_forward());
    assert!(wv.can_go_back());

    assert!(wv.go_forward());
    assert_eq!(wv.get_title(), "Two");
    assert!(!wv.go_forward());
    assert!(wv.go_back());

    // Navigating from the middle truncates the forward entries.
    wv.load_data("<title>Three</title><p>Third</p>", "text/html", "utf-8")
        .unwrap();
    assert_eq!(wv.history_len(), 3);
    assert!(!wv.can_go_forward());
    assert!(wv.go_back());
    assert_eq!(wv.get_title(), "One");
    wv.reload().unwrap();
    assert_eq!(wv.render_text(), "First");
    assert_eq!(wv.get_title(), "One");

    wv.clear_history();
    assert_eq!(wv.history_len(), 1);
    assert!(!wv.can_go_back());
}

#[test]
fn settings_and_javascript_toggle() {
    let mut wv = WebView::new();
    assert!(wv.java_script_enabled());
    assert_eq!(
        wv.get_setting("JavaScriptEnabled").as_deref(),
        Some("true")
    );
    wv.set_setting("JavaScriptEnabled", "false").unwrap();
    assert!(!wv.java_script_enabled());
    let err = wv.evaluate_javascript("document.title").unwrap_err();
    assert_eq!(err.kind, WebViewErrorKind::JavascriptDisabled);
    wv.set_javascript_enabled(true);
    assert_eq!(
        wv.evaluate_javascript("document.title").unwrap(),
        JsValue::String(String::new())
    );

    wv.set_setting("DomStorageEnabled", "true").unwrap();
    assert!(wv.settings().dom_storage_enabled);
    wv.set_setting("LoadsImagesAutomatically", "0").unwrap();
    assert!(!wv.settings().loads_images_automatically);
    wv.set_setting("SupportZoom", "yes").unwrap();
    assert!(wv.settings().support_zoom);
    wv.set_setting("UserAgentString", "TestAgent").unwrap();
    assert_eq!(wv.settings().user_agent_string, "TestAgent");
    assert_eq!(
        wv.get_setting("UserAgentString").as_deref(),
        Some("TestAgent")
    );
    assert_eq!(
        wv.set_setting("BogusSetting", "true").unwrap_err().kind,
        WebViewErrorKind::InvalidSetting
    );
    assert_eq!(
        wv.set_setting("SupportZoom", "maybe").unwrap_err().kind,
        WebViewErrorKind::InvalidSetting
    );
    assert_eq!(wv.get_setting("BogusSetting"), None);
}

#[test]
fn evaluate_javascript_reads_and_mutates_document() {
    let mut wv = WebView::new();
    wv.load_data(
        "<title>Start</title><p id='p1'>Hello</p><input id='in1' value='old'><div id='box'><b>Bold</b></div>",
        "text/html",
        "utf-8",
    )
    .unwrap();

    assert_eq!(
        wv.evaluate_javascript("document.title").unwrap(),
        JsValue::String("Start".to_string())
    );
    assert_eq!(
        wv.evaluate_javascript("document.body.innerText")
            .unwrap()
            .as_str()
            .unwrap(),
        "Hello\n\nBold"
    );
    assert_eq!(
        wv.evaluate_javascript("document.getElementById('p1').textContent")
            .unwrap(),
        JsValue::String("Hello".to_string())
    );
    assert_eq!(
        wv.evaluate_javascript("document.getElementById('in1').value")
            .unwrap(),
        JsValue::String("old".to_string())
    );
    assert_eq!(
        wv.evaluate_javascript("document.getElementById('box').innerHTML")
            .unwrap(),
        JsValue::String("<b>Bold</b>".to_string())
    );
    assert_eq!(
        wv.evaluate_javascript("document.getElementById('box').innerHTML.length"),
        Err(WebViewError::new(
            WebViewErrorKind::JavascriptError,
            "unsupported JavaScript expression: document.getElementById('box').innerHTML.length"
        ))
    );

    // Title read/write.
    assert_eq!(
        wv.evaluate_javascript("document.title = 'Changed';").unwrap(),
        JsValue::String("Changed".to_string())
    );
    assert_eq!(wv.get_title(), "Changed");
    assert_eq!(
        wv.evaluate_javascript("document.title").unwrap().as_str(),
        Some("Changed")
    );
    assert_eq!(wv.history()[wv.history_index()].title, "Changed");

    // textContent write (with an escaped quote).
    wv.evaluate_javascript(r#"document.getElementById('p1').textContent = 'Updated \'text\''"#)
        .unwrap();
    assert_eq!(
        wv.evaluate_javascript("document.getElementById('p1').textContent")
            .unwrap()
            .as_str(),
        Some("Updated 'text'")
    );
    assert_eq!(wv.render_text().lines().next().unwrap(), "Updated 'text'");

    // innerHTML write reparses and refreshes extracted links/text.
    wv.evaluate_javascript(
        r#"document.getElementById('box').innerHTML = '<i>New</i> <a href="x.html">link</a>'"#,
    )
    .unwrap();
    assert_eq!(wv.links().len(), 1);
    assert_eq!(wv.links()[0].href, "x.html");
    assert_eq!(
        wv.evaluate_javascript("document.getElementById('box').textContent")
            .unwrap()
            .as_str(),
        Some("New link")
    );

    // Input value write.
    wv.evaluate_javascript("document.getElementById('in1').value = 'typed'")
        .unwrap();
    assert_eq!(
        wv.evaluate_javascript("document.getElementById('in1').value")
            .unwrap()
            .as_str(),
        Some("typed")
    );

    // Missing elements and unsupported script.
    assert_eq!(
        wv.evaluate_javascript("document.getElementById('nope').textContent")
            .unwrap(),
        JsValue::Null
    );
    let err = wv
        .evaluate_javascript("document.getElementById('nope').textContent = 'x'")
        .unwrap_err();
    assert_eq!(err.kind, WebViewErrorKind::MissingElement);
    let err = wv.evaluate_javascript("while(true){}").unwrap_err();
    assert_eq!(err.kind, WebViewErrorKind::JavascriptError);
    // no-op logging stays safe
    assert_eq!(
        wv.evaluate_javascript("console.log('x')").unwrap(),
        JsValue::Undefined
    );
    assert_eq!(
        wv.evaluate_javascript("   ; ").unwrap(),
        JsValue::Undefined
    );
}

#[test]
fn js_bridge_calls_parse_and_dispatch() {
    let call = parse_bridge_call("ClassName.method(\"a,b\", 42, true, null)").unwrap();
    assert_eq!(call.interface, "ClassName");
    assert_eq!(call.method, "method");
    assert_eq!(
        call.args,
        vec![
            JsValue::String("a,b".to_string()),
            JsValue::Number(42.0),
            JsValue::Bool(true),
            JsValue::Null
        ]
    );
    let call = parse_bridge_call("  return window.Android.show('hi'); ").unwrap();
    assert_eq!(call.interface, "Android");
    assert_eq!(call.method, "show");
    assert_eq!(call.args, vec![JsValue::String("hi".to_string())]);
    let call = parse_bridge_call("ClassName.empty()").unwrap();
    assert!(call.args.is_empty());
    assert!(parse_bridge_call("ClassName.method(\"unterminated)").is_none());
    assert!(parse_bridge_call("justARead").is_none());
    assert!(parse_bridge_call("not valid.method()").is_none());

    let mut wv = WebView::new();
    wv.load_data("<p>x</p>", "text/html", "utf-8").unwrap();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let calls_ref = calls.clone();
    wv.add_javascript_interface("ClassName", move |method, args| {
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
            "add" => {
                let sum: f64 = args.iter().filter_map(|a| a.as_f64()).sum();
                Ok(JsValue::Number(sum))
            }
            "flag" => Ok(JsValue::Bool(true)),
            "fail" => Err("boom".to_string()),
            _ => Err("unknown method".to_string()),
        }
    })
    .unwrap();
    assert!(wv.has_javascript_interface("ClassName"));
    assert_eq!(wv.interface_names(), vec!["ClassName".to_string()]);

    assert_eq!(
        wv.evaluate_javascript("ClassName.echo('hi', 5, true)")
            .unwrap(),
        JsValue::String("hi|5|true".to_string())
    );
    assert_eq!(
        wv.evaluate_javascript("window.ClassName.add(2, 3.5)")
            .unwrap(),
        JsValue::Number(5.5)
    );
    assert_eq!(
        wv.evaluate_javascript("ClassName.flag()").unwrap(),
        JsValue::Bool(true)
    );
    let err = wv.evaluate_javascript("ClassName.fail()").unwrap_err();
    assert_eq!(err.kind, WebViewErrorKind::JavascriptError);
    assert_eq!(err.message, "boom");
    let err = wv.evaluate_javascript("Other.method()").unwrap_err();
    assert_eq!(err.kind, WebViewErrorKind::UnknownInterface);
    let err = wv.evaluate_javascript("ClassName.other()").unwrap_err();
    assert_eq!(err.message, "unknown method");

    // Bridge result used as an assignment RHS.
    wv.evaluate_javascript("document.title = ClassName.echo('FromBridge')")
        .unwrap();
    assert_eq!(wv.get_title(), "FromBridge");

    assert_eq!(
        calls.borrow().as_slice(),
        &[
            "echo/3".to_string(),
            "add/2".to_string(),
            "flag/0".to_string(),
            "fail/0".to_string(),
            "other/0".to_string(),
            "echo/1".to_string()
        ]
    );

    assert!(wv.remove_javascript_interface("ClassName"));
    assert!(!wv.has_javascript_interface("ClassName"));
    assert_eq!(
        wv.evaluate_javascript("ClassName.echo('x')").unwrap_err().kind,
        WebViewErrorKind::UnknownInterface
    );
    assert_eq!(
        wv.add_javascript_interface("", |_, _| Ok(JsValue::Undefined))
            .unwrap_err()
            .kind,
        WebViewErrorKind::InvalidSetting
    );
}

#[test]
fn resolve_url_handles_relative_references() {
    let base = "https://example.com/a/b.html?x=1#f";
    assert_eq!(
        resolve_url(base, "c.html"),
        "https://example.com/a/c.html"
    );
    assert_eq!(
        resolve_url(base, "../d.html?y=2"),
        "https://example.com/d.html?y=2"
    );
    assert_eq!(resolve_url(base, "/root"), "https://example.com/root");
    assert_eq!(
        resolve_url(base, "//cdn.example.com/x.js"),
        "https://cdn.example.com/x.js"
    );
    assert_eq!(
        resolve_url(base, "#sec"),
        "https://example.com/a/b.html?x=1#sec"
    );
    assert_eq!(
        resolve_url(base, "https://other.org/z"),
        "https://other.org/z"
    );
    assert_eq!(resolve_url("about:blank", "x.html"), "x.html");
    assert_eq!(url_scheme("HTTPS://x"), Some("https".to_string()));
    assert_eq!(url_scheme("relative/path"), None);
}

#[test]
fn webview_render_image_uses_surface_conventions() {
    let mut wv = WebView::new();
    wv.load_url(
        "data:text/html,<body style='background-color:%230000ff'><p style='color:%23ffffff'>Hi</p></body>",
    )
    .unwrap();
    let img = wv.render_image(64, 48);
    assert_eq!(img.width, 64);
    assert_eq!(img.height, 48);
    assert_eq!(img.pixels.len(), 64 * 48 * 4);
    assert_eq!(img.get_pixel(0, 0), [0, 0, 255, 255]);
    let white_pixels = img
        .pixels
        .chunks_exact(4)
        .filter(|p| p[0] > 200 && p[1] > 200 && p[2] > 200)
        .count();
    assert!(white_pixels > 0, "expected rendered text pixels");

    let surface = img.to_rgb_surface();
    assert_eq!(surface.width, 64);
    assert_eq!(surface.height, 48);
    assert_eq!(surface.pixels.len(), 64 * 48 * 3);
    assert_eq!(&surface.pixels[0..3], &[0, 0, 255]);
}
