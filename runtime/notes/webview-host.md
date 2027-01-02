# `webview_host` — host WebView orchestrator

Files: `src/webview_host.rs`, `tests/webview_host.rs`, this note. Built on the
M7.3 `webview` engine (`WebView`); `webview.rs` is untouched. No new
dependencies and no dependency on `m8`. Registered as `pub mod webview_host;`
in `lib.rs`.

## Shape

`WebViewHost` owns a `WebView` engine plus host-level state. The engine is
always present and acts as the authoritative state/DOM/screenshot mirror;
an optional `Box<dyn WebViewBackend>` (real WebView2 etc.) is tried first for
navigation, settings and script evaluation and transparently falls back to
the engine on error (`HostEvent::BackendError`, `last_backend_error()`).

Constructors: `WebViewHost::new()` (in-memory prefs),
`WebViewHost::with_prefs(SharedPreferences)`, `WebViewHost::open(path)`
(SharedPreferences XML file; restores settings/cookies/history).

## Navigation stack

- `load_url(url) -> Result<NavigationOutcome, HostError>` — http/https via the
  engine's injected fetcher, `data:`/`about:` URLs, relative references
  resolved against the current http(s) page. Returns
  `NavigationOutcome::Loaded { url, title, source }` or
  `NavigationOutcome::OAuthRedirect(callback)`.
- `load_data(data, mime, encoding)` (base64 aware),
  `load_data_with_base_url(base_url, data, mime, encoding, history_url)`.
- `go_back`, `go_forward`, `can_go_back`, `can_go_forward`, `reload`,
  `clear_history`, `current_url`, `title`, `base_url`, `document_text`,
  `engine()`/`engine_mut()`, `set_fetcher`/`clear_fetcher`.
- `visited() -> &[VisitedPage]` — host-level visit log (capped at
  `MAX_VISITED_PAGES = 256`, consecutive dedupe, title updates in place),
  persisted to `webview.history`.
- Events (`HostEvent`, `events()`/`take_events()`/`clear_events()` and
  `set_event_listener`): `NavigationStarted { url, navigation_id }`,
  `NavigationCompleted { url, title, source }`, `TitleChanged`, `OAuthRedirect`,
  `BridgeCall`, `BackendError`, `ScreenshotFallback`, `CookieRejected`.

## Settings

`settings()`, `get_setting`, `set_setting`, `apply_settings(&WebViewSettings)`.
Every mutation is persisted as JSON under `webview.settings`
(`SharedPreferences`), pushes the same keys to the backend when attached, and
is restored by `with_prefs`/`open`. Engine setting names/validation are the
M7.3 ones (`JavaScriptEnabled`, `UserAgentString`, …).

## OAuth redirect interception

- `register_oauth_redirect("myapp://oauth/callback")` (exact scheme+host+path;
  query/fragment and trailing slash ignored) and
  `register_oauth_redirect_prefix("https://app.example/oauth/")`.
- `load_url` checks the redirect list **before** navigating: matching URLs are
  not loaded, do not touch history, and produce `OAuthCallback { url,
  redirect_uri, code, state, error, error_description, params }` via the
  return value, `oauth_callback()`/`take_oauth_callback()` and the
  `OAuthRedirect` event. Both query (`?code=`) and fragment
  (`#access_token=`) parameters are percent-decoded (`+` → space).
  `OAuthCallback::param(name)`, `is_success()`.
- `is_oauth_redirect(url)`, `clear_oauth_redirects()`, `oauth_config()`.

## Cookies (`CookieJar`)

`StoredCookie { name, value, domain, path, host_only, secure, http_only,
same_site, max_age }`, `CookieUpdate::{Stored, Removed, Rejected}`.
`CookieJar::set_cookie(url, set_cookie_header)` implements the usual rules:
host-only vs `Domain=` (leading dot stripped, domain-match with label
boundary), default path from the request path, `Path` boundary matching,
`Secure` only sent over https and rejected from http origins, `HttpOnly`,
`SameSite`, `Max-Age <= 0` deletes, replacement of name+domain+path.
`cookie_header(url)` emits `name=value; …` sorted by longest path then name;
`cookies_for_url`, `get`, `remove`, `remove_cookie(url, name)`, `clear`.
JSON (`to_json`/`from_json`) persisted under `webview.cookies`; host methods
`set_cookie`, `cookie_header`, `get_cookie`, `cookies`, `cookie_jar`,
`remove_cookie`, `clear_cookies` keep prefs in sync and emit
`CookieRejected` on invalid headers. `parse_url`/`percent_decode` are public
helpers.

## JavaScript bridge

- `register_bridge(name, handler)`, `unregister_bridge`, `bridge_names`,
  `has_bridge`, `dispatch_bridge_call(&JsCall)` (handlers live in the engine;
  every dispatch emits `BridgeCall { interface, method, ok }`).
- `evaluate_javascript(script)`: respects `JavaScriptEnabled`; scripts that are
  pure bridge calls to a registered interface go through the host registry
  (so the bridge works with a backend attached too); everything else goes to
  the backend first, engine second. Title changes after evaluation emit
  `TitleChanged` and update the visited entry.
- `set_title(&str)` assigns `document.title` through evaluation;
  `js_string_literal` quotes safely.
- `bridge_shim()` generates a JS prelude exposing
  `window.<Name>.<method>(...)` → `window.__minidexBridge.call(name, method,
  args)` for external backends.

## Screenshots

`screenshot(width, height) -> Result<Screenshot, HostError>` returns RGBA8888
`Screenshot { width, height, pixels, source: Backend | Engine }`.
Backend first (`WebViewBackend::screenshot`); if it is missing or errors, the
engine's `WebView::render_image` is used and `ScreenshotFallback { reason }`
is emitted. Non-positive sizes → `HostErrorKind::InvalidSize`.

## External backend trait

`WebViewBackend`: `name`, `navigate`, `load_html`, `set_setting`,
`evaluate_javascript`, `add_bridge`, `screenshot`, `title`, `current_url`,
`close`; only `name`/`navigate` are required (`navigate` can return
`BackendError` to force the engine fallback). `BackendError { message }`.
Host: `attach_backend` (pushes current settings + bridge names),
`detach_backend`, `backend_name`, `has_backend`, `last_backend_error`.
No `m8` types cross this boundary; a WebView2 backend implements the trait
in its own crate and returns `JsValue`/`RgbaImage` from `runtime`.

## Errors

`HostError { kind: HostErrorKind, message }` with kinds `Engine`, `Storage`,
`InvalidUrl`, `InvalidSize`; `From<WebViewError>` and `From<StorageError>`.
Engine failures (invalid URL/scheme/network/JS disabled/missing element) are
`Engine` with the engine's `Display` text in `message`.

## Tests (`tests/webview_host.rs`)

- `navigation_stack_load_url_load_data_and_history`
- `oauth_redirect_interception_and_callbacks`
- `cookie_matching_storage_and_rules` (incl. SharedPreferences file round-trip)
- `js_bridge_registry_evaluation_and_title_updates`
- `screenshot_engine_backend_and_fallback`
- `backend_navigation_settings_js_and_fallback`
- `settings_and_history_persist_across_restore`
- `url_and_redirect_helpers`
