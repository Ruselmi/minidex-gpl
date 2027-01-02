# `webview_activity` — WebView-as-View integration

Files: `src/webview_activity.rs`, `tests/webview_activity.rs`, this note.
Layout: `pub mod webview_activity;` is already registered in `lib.rs`; no other
files were edited. Built on the existing `webview_host::WebViewHost` (used
unmodified) and the M7.3 `webview` engine, with DOM frames composited through
`ui_skia`. Clean-room, no TinyDroid code, no dependency or `Cargo.toml` changes,
and no Play Integrity / anti-cheat work (plain host WebView shim only).

## Shape

`WebViewActivity` owns a `WebViewHost`, a lifecycle state, one `WebViewNode`
(the WebView as a view-tree node), progress-bar state, OAuth callback state,
download interception state and an event buffer/listener.

Constructors: `WebViewActivity::new()` (in-memory host),
`with_host(WebViewHost)`, `with_prefs(SharedPreferences)`,
`open(path)` (SharedPreferences XML file). `host()` / `host_mut()` expose the
host for fetcher/settings/backend configuration.

## Lifecycle

`LifecycleState::{Initial, Created, Resumed, Paused, Destroyed}` with
`on_create() -> Result<(), ActivityError>`, `on_resume()`,
`on_pause()` and `destroy()`:

- `on_create` is valid once from `Initial` and snapshots the DOM into the view
  node; `on_resume` accepts `Created`/`Paused`; `on_pause` accepts `Resumed`
  and persists host state (`WebViewHost::save`); invalid transitions return
  `ActivityErrorKind::InvalidState`.
- `destroy()` is idempotent: detaches/closes any attached backend, best-effort
  saves the host, resets the progress bar and parks the activity. Any later
  `load_*` / `render_rgba` / `capture_frame` / bridge call fails with
  `ActivityErrorKind::Destroyed`; `on_back_pressed()` returns `ExitActivity`.
- `lifecycle()`, `is_created()`, `is_resumed()`, `is_paused()`,
  `is_destroyed()`.

## Navigation

- `load_url(url)` — OAuth redirect URIs (registered through the host) are
  handed back as `ActivityNavigation::OAuthRedirect(OAuthCallback)` without
  navigating; http(s)/relative links whose extension is intercepted become
  `ActivityNavigation::Download(DownloadRequest)` without touching the host;
  everything else goes through `WebViewHost::load_url` and returns
  `ActivityNavigation::Loaded { url, title, source }` where `source` is
  `NavigationSource::Engine | Backend`.
- `load_data(data, mime, encoding)` / `load_data_with_base_url(...)` mirror
  Android `loadData` / `loadDataWithBaseURL`.
- `load_finished` / `load_started` update the view node (`sync_content()`)
  from `current_url`, `title`, `document_text`, `engine().links()` and
  `engine().images()`.
- Back key: `on_back_pressed()` (alias `on_key_back()`) returns
  `BackResult::HandledByWebView` after popping the host history and refreshing
  content, or `BackResult::ExitActivity` when no history remains (the activity
  should finish). No history at all -> `ExitActivity`.

## View node (`WebViewNode`)

One node in a view tree: `id` / `set_id`, `bounds` / `set_bounds` /
`layout(x, y, w, h)`, `measure(avail_w, avail_h)` (auto dims follow available
space until laid out), `is_visible` / `set_visible`, `alpha` / `set_alpha`
(clamped 0..=1), `hit_test(x, y)` (honours visibility/alpha/bounds), and
`content()` exposing `WebViewContent { url, title, text, links, images,
frame }`.

Rendering to `ui_skia` RGBA:

- `capture_frame(w, h)` asks `WebViewHost::screenshot` (backend first, engine
  DOM renderer fallback) and stores the `FrameImage { url, width, height,
  pixels, source }` on the node.
- `WebViewNode::draw(&mut Canvas, ProgressState) -> bool` clips to the node
  bounds (empty bounds fill the canvas), blits the frame through
  `ui_skia::Canvas::draw_bitmap` scaled to the draw rect, then paints the
  progress bar overlay while visible. Hidden nodes / alpha 0 paint nothing.
- `draw_into(&mut Canvas)` draws using the last captured frame.
- `WebViewActivity::render_rgba(width, height) -> Result<RenderedView, ActivityError>`
  captures at that size, composites onto a white `ui_skia::Canvas`, and returns
  straight-alpha RGBA8888 `RenderedView { width, height, pixels, source,
  progress }` (`pixel(x, y)` helper). `0` sizes -> `InvalidSize`.

## Progress bar

`ProgressState { visible, progress }` (`idle()`, `at(percent)` clamps to
0..=100 and is visible until 100). A load starts at `PROGRESS_START = 10`
(visible) and finishes at `PROGRESS_DONE = 100` (hidden); failed loads reset
to `idle()`. `set_progress(percent)` mirrors `WebChromeClient.onProgressChanged`
and dedupes. `set_progress_bar_enabled(false)` suppresses the overlay while
keeping state. Overlay: 4 px (`PROGRESS_BAR_HEIGHT`) track
`PROGRESS_TRACK_COLOR = rgb(224,224,224)` with filled portion
`PROGRESS_FILL_COLOR = rgb(33,150,243)` at the top of the node rect.

## OAuth redirects

`register_oauth_redirect(uri)` / `register_oauth_redirect_prefix(prefix)` /
`is_oauth_redirect(url)` delegate to `WebViewHost`; `oauth_callback()` and
`take_oauth_callback()` expose the last `OAuthCallback` (query and fragment
tokens parsed by the host). OAuth matching wins over download interception.

## JavaScript bridge

`register_bridge(name, handler)` (`FnMut(&str, &[JsValue]) -> Result<JsValue,
String>`) / `unregister_bridge` / `bridge_names` / `has_bridge` provide the Java
object interface; `evaluate_javascript`, `dispatch_bridge_call` and
`bridge_shim()` delegate to the host (the host also pushes interface names to
an attached backend). Bridge calls still route through the host registry while
an external backend is attached.

## Download link interception

`should_intercept_download(url)` is true for `http(s)`/relative URLs whose
last path-segment extension (query/fragment stripped) is in
`download_extensions` (default `DOWNLOAD_EXTENSIONS`: apk, zip, gz, tar, rar,
7z, pdf, doc(x), xls(x), ppt(x), mp3, mp4, avi, mkv, exe, msi, bin, iso, dmg,
jar, epub, obb). Custom schemes and OAuth redirects are never downloads.
`set_download_interception(bool)`, `set_download_extensions(&[&str])`,
`request_download(url)` (mirrors `DownloadListener.onDownloadStart`, fills
`DownloadRequest { url, mime_type, user_agent, content_disposition,
content_length }` from the extension + host user agent),
`set_download_listener(f)`, `downloads()`, `take_downloads()`,
`clear_downloads()`. Helpers: `extension_of`, `mime_type_for_extension`.

## Events and errors

`ActivityEvent::{Lifecycle, LoadStarted, Progress, LoadFinished,
OAuthRedirect, DownloadRequested, BackHandled, BackUnhandled, Destroyed}` via
`events()`, `take_events()`, `clear_events()`, `set_event_listener(f)` (capped
at `MAX_EVENTS = 256`).

`ActivityError { kind, message }` with
`ActivityErrorKind::{Host, Destroyed, InvalidState, InvalidSize}`;
`From<HostError>` maps to `Host`. `Display`/`std::error::Error` implemented.

## Tests (`tests/webview_activity.rs`)

10 integration tests, all passing:

- `lifecycle_on_create_resume_pause_destroy`
- `load_data_renders_dom_to_ui_skia_rgba` (loadData DOM frame, progress overlay
  pixels at 50%, hidden at 100% and when disabled, invalid sizes)
- `view_node_measure_layout_draw_and_hit_test` (clip to bounds, hidden node,
  empty node with progress bar)
- `oauth_redirect_handoff` (exact + prefix redirects, query/fragment tokens,
  no navigation, OAuth beats download)
- `js_bridge_registration_and_dispatch`
- `back_key_navigation_pops_history`
- `download_link_interception`
- `mock_backend_load_data_screenshot_and_fallback` (mock `WebViewBackend`:
  `load_html`, backend screenshot pixels win, engine fallback on screenshot
  error, `close` on destroy)
- `load_url_progress_events_and_listener` (fetcher, relative URL, error
  resets progress, progress clamping/dedupe)
- `activity_prefs_persist_across_pause_and_destroy`

## Verification notes

The shared crate lib currently fails to compile on unrelated peer modules
(`intent_filter.rs` `write!` match arms and `apk_install.rs`
`Option::map_err` as of this run), and the shared `D:\cargo\target` was busy,
so the tests were compiled and run against a scratch copy of `runtime/src`
at `~/.capy/work/wa_check` with those two peer modules commented out of the
copy's `lib.rs` (same `Cargo.toml` minus the optional `minidex-m8` path dep,
plus `framework/android_stubs.dex` for `include_bytes!`): all 10 tests pass.
`cargo check --lib` on the real crate reported no errors or warnings in
`webview_activity.rs`; re-run `cargo test --test webview_activity` in
`runtime/` once the peer modules compile.

## Integration notes

- Keep `webview_host.rs` unmodified; everything here is a thin activity layer
  over its public API (`load_url`, `load_data*`, `go_back`, `register_bridge`,
  `screenshot`, OAuth helpers, events).
- The peer `lifecycle_host` / `activity_stack` modules can drive
  `WebViewActivity` by forwarding `on_create`/`on_resume`/`on_pause`/`destroy`
  and mapping `BackResult::ExitActivity` to finishing the activity.
- The view node is self-contained (`WebViewNode` with its own bounds/alpha/
  content/frame), so a `view_root`/layout pass can measure/layout/hit-test it
  and call `draw` or `activity.render_rgba`.
- No `m8` types cross this boundary; a WebView2 backend implements
  `webview_host::WebViewBackend` and is attached via `host_mut().attach_backend`.
- Clean-room implementation; no anti-cheat bypass or Play Integrity spoofing.
