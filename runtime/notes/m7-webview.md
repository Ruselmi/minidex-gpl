# M7.3 `webview` — minimal WebView engine

Files: `src/webview.rs`, `tests/m7_webview.rs`, this note. No new dependencies
(only `crate::surface` for the RGB888 conversion helper).

## HTML parser / DOM

- `parse_html(html) -> Document`, `parse_html_fragment(html) -> Vec<Node>`.
  Tolerant parser: decodes entities in text and attribute values, skips
  comments/doctype/PIs, handles void and self-closing tags, raw text elements
  (`script`/`style`/`title`/`textarea`), optional closing for `p`, `li`,
  `dt`/`dd`, `option`, `tr`, `td`/`th` (and closes an open `p` before block
  tags), unwinds to a matching closing tag and ignores stray closers.
- `Document { nodes, title, links, images, forms }` with `parse`,
  `extract` (re-scan after DOM mutation), `find_by_id[_mut]`,
  `find_element[_mut]`, `set_title`, `render_text`, `render_image`.
- `Node::{Element, Text}`, `Element { tag, attrs, children }` with `attr`,
  `has_attr`, `set_attr`, `remove_attr`, `id`, `class`, `text_content`,
  `find_by_id[_mut]`, `computed_style`, `is_display_none`.
- Extracted metadata:
  - `LinkInfo { href, text, id }` from `<a href>` (raw href; resolve with
    `resolve_url` / `WebView::base_url`).
  - `ImageInfo { src, alt, width, height }` from `<img src>` (width/height
    from attributes or inline CSS px).
  - `FormInfo { action, method (lower-case, default "get"), id, name, inputs }`
    and `InputInfo { tag, input_type, name, id, value, placeholder, required,
    checked, disabled }` for `input`/`textarea`/`select`/`button` inside forms.
- `serialize_nodes(&[Node]) -> String` backs `innerHTML` reads.

## Entities

`decode_entities(&str)` handles numeric decimal/hex (`&#65;`, `&#x1F600;`) and
named basics: `amp lt gt quot apos nbsp copy reg trade hellip mdash ndash
lsquo rsquo ldquo rdquo bull middot times divide deg euro pound yen cent laquo
raquo larr rarr uarr darr frac12 frac14 frac34 sup2 sup3 micro`. Unknown
entities stay literal.

## CSS

- `parse_inline_style(&str) -> CssStyle` reads `color`, `background`,
  `background-color`, `width`, `height` (px/pt/em/rem/%), `font-size`,
  `display` (`none`/`block`/`inline`/`inline-block`), `text-align`,
  `font-weight` (bold / >=600), ignoring `!important`.
- `parse_css_color` supports `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`,
  `rgb()`/`rgba()` (numbers or percentages), `transparent` and basic named
  colors.
- `CssStyle` also merges presentational attributes (`bgcolor`, `color`,
  `width`, `height`), with the `style` attribute winning.

## Plain text rendering

`Document::render_text()` / `render_nodes_text(&[Node])` /
`render_html_text(html)` produce trimmed lines: block elements separated by a
blank line, `<li>` prefixed with `- `, `<br>` newline, `<pre>` preserves
whitespace, inline whitespace collapsed, `script`/`style`/`head`/`title`/
hidden (`display:none`) elements excluded.

## RGBA rendering

- `RgbaImage { width, height, pixels }` (RGBA8888, top-left origin, same
  conventions as `surface::Surface`): `new`, `get_pixel`, `set_pixel`,
  `fill_rect`, `stroke_rect`, `to_rgb_surface`, `to_rgb_surface_on(Rgb)`.
- `Document::render_image(w, h)` / `render_html_image(html, w, h)` /
  `WebView::render_image(w, h)` / `render_document_rgba`.
- Built-in 5x7 bitmap font (upper-cased ASCII), 8 px margin, block backgrounds
  and widths/heights from inline CSS or attributes, blue underlined-style links
  (`[0,0,238]`), image placeholders (border + fill), input/textarea boxes with
  value/placeholder text, `<hr>`, `display:none`, body `background-color`
  (defaults to white). Text wraps at the right margin.

## WebView state API

- Settings: `WebViewSettings` (`java_script_enabled`, `dom_storage_enabled`,
  `database_enabled`, `loads_images_automatically`, `allow_file_access`,
  `built_in_zoom`, `support_zoom`, `media_playback_requires_user_gesture`,
  `user_agent_string`), `settings()/settings_mut()`,
  `javascript_enabled()/set_javascript_enabled`, and generic
  `get_setting(key)/set_setting(key, value)` using Android names
  (`JavaScriptEnabled`, `DomStorageEnabled`, `LoadsImagesAutomatically`,
  `AllowFileAccess`, `BuiltInZoomControls`, `SupportZoom`, `DatabaseEnabled`,
  `MediaPlaybackRequiresUserGesture`, `UserAgentString`; unknown key or bad
  bool -> `InvalidSetting`).
- Navigation:
  - `load_url(url) -> Result<(), WebViewError>`: `about:blank`, `data:` URLs
    (`data:[mime][;base64],payload`, percent/base64 decoded, `parse_data_url`),
    and tracked `http`/`https`. Relative URLs resolve against the current
    http(s) page via `resolve_url`.
  - **No implicit networking**: http/https only calls an injected fetcher
    (`set_fetcher(FnMut(&str) -> Result<String, String>)`, `clear_fetcher`).
    Without one, the URL is recorded with an empty page.
  - `load_data(data, mime, encoding)` (`encoding == "base64"` decodes) and
    `load_data_with_base_url(base_url, data, mime, encoding, history_url)`.
  - Failures (unsupported scheme, invalid URL/data URL, network, invalid
    setting) set `get_error() -> Option<&WebViewError>` (`clear_error`);
    the failing load leaves the current page/history untouched. Successful
    loads clear the error.
  - `get_url`/`current_url`, `get_title`, `base_url`, `document`, `links`,
    `images`, `forms`, `render_text`, `render_image`.
- History: `history()`, `history_len`, `history_index`, `can_go_back`,
  `can_go_forward`, `go_back`, `go_forward`, `reload` (re-fetches http pages
  when a fetcher is present, re-parses `data:`/`loadData` stored HTML),
  `clear_history`. New navigations truncate forward history.
- JavaScript:
  - `evaluate_javascript(script) -> Result<JsValue, WebViewError>`; returns
    `JavascriptDisabled` when `JavaScriptEnabled` is false.
  - Supported reads: `document.title`, `document.URL`/`document.location`/
    `location.href`, `document.body.innerText`/`textContent`,
    `document.documentElement.innerText`/`textContent`,
    `document.links/images/forms.length`,
    `document.getElementById('id').textContent|innerText|innerHTML|value|
    checked|disabled|id|name|className|placeholder|tagName|href|src`,
    literals (string/number/bool/null/undefined), `console.log`/`alert`
    no-ops, and bridge calls. Assignments to `document.title` and the
    writable element properties above (`textContent`/`innerText`/`innerHTML`/
    `value`/`id`/`name`/`className`/`placeholder`/`checked`/`disabled`) update
    the DOM and refresh `title`/links/images/forms extraction + history entry
    title. Bridge call results can be assignment RHS values.
  - `JsValue { Undefined, Null, Bool, Number, String }` with `to_js_string`,
    `to_json`, `truthy`, `type_name`, typed accessors.
- Bridge:
  - `parse_bridge_call(script) -> Option<JsCall>` parses
    `ClassName.method(args)` / `window.ClassName.method(args)`, optional
    `return`/`await` prefix and trailing `;`; args are JS string/number/bool/
    null/undefined literals with comma/quote/escape aware splitting.
  - `add_javascript_interface(name, FnMut(&str, &[JsValue]) -> Result<JsValue,
    String>)`, `remove_javascript_interface`, `has_javascript_interface`,
    `interface_names`, `dispatch_bridge_call(&JsCall)`.
  - Errors: `UnknownInterface`, `JavascriptError` (handler/handler-error/
    unsupported script), `MissingElement`, `UnsupportedOperation`.
- `WebViewErrorKind`: `UnsupportedScheme`, `InvalidUrl`, `InvalidDataUrl`,
  `Network`, `JavascriptDisabled`, `JavascriptError`, `UnknownInterface`,
  `UnknownMethod`, `InvalidSetting`, `MissingElement`,
  `UnsupportedOperation`.

## VM / stub integration points (not edited here)

`src/webview.rs` is pure Rust with no VM dependency, so wiring is mechanical:

1. **Framework stub** (`framework/src/android/webkit/WebView.java`,
   `WebSettings.java`): keep a native `long nativePtr` field per WebView
   instance; declare `native` methods for `loadUrl`, `loadData`,
   `loadDataWithBaseURL`, `getUrl`, `getTitle`, `evaluateJavascript`,
   `addJavascriptInterface`, `goBack`, `goForward`, `reload`, `canGoBack`,
   `canGoForward`, `getSettings()`; `WebSettings` setters/getters forward to
   `nativeSetSetting(ptr, key, value)` / `nativeGetSetting(ptr, key)` using the
   Android property names listed above.
2. **VM dispatch** (`src/vm.rs` native dispatch or a `HostLibrary`-style table):
   register the descriptor `Landroid/webkit/WebView;` with a thread-local or
   `HashMap<i64, WebView>` registry keyed by `nativePtr` (allocate ids on
   `WebView.<init>` / `create`). Each native method maps 1:1 to the `WebView`
   API; `loadUrl`/`loadData` return void and set `get_error()` on failure
   (optionally call `onReceivedError` / `WebViewClient` stub), `getUrl`/
   `getTitle` return strings, `evaluateJavascript(script, ValueCallback)` calls
   `evaluate_javascript` and invokes `onReceiveValue(JsValue::to_json())`.
3. **JS bridge**: `addJavascriptInterface(obj, name)` records the DEX object
   in the native registry; the native handler resolves the Java method by name
   using the VM's reflection/dispatch (or a stub callback table), converts
   `JsValue` args, and returns `JsValue` so page scripts can call
   `ClassName.method(...)` through `evaluateJavascript` or an injected script
   callback.
4. **Content loading**: implement `set_fetcher` in the host with the runtime's
   existing networking/asset hooks (or wire `WebViewClient.shouldInterceptRequest`
   to return `data:` HTML). Without a fetcher, http(s) pages only track URL.
5. **Rendering**: `render_image(w, h)` produces RGBA pixels; convert with
   `to_rgb_surface()` / `to_rgb_surface_on()` and present through the existing
   `surface`/compositor path (or `apkrun --html`-style output for tests).
6. **Error state**: map `WebViewError.kind` to `WebResourceError` codes in a
   `WebViewClient.onReceivedError` callback if/when the stub adds one.
