# WebView2 bridge (`m8/src/webview2.rs`)

Windows WebView2 host for M8, built with only the crate's existing dependencies
(`libloading`, `std`). No link-time dependency on the WebView2 SDK: the loader
DLL is resolved at runtime and the `ICoreWebView2*` vtables are called through
`cfg(windows)` dynamic COM interfaces. Non-Windows hosts (and Windows hosts
without the loader/runtime) use an in-process mock with the same API.

## Public API

| Item | Purpose |
|---|---|
| `WebView2Config` | title, width/height, initial `url` or `html`, `visible`, `backend` (`Auto`/`Native`/`Mock`), `allow_mock_fallback`, optional `loader_path`, `user_data_folder`, `browser_executable_folder`, `init_timeout_ms` |
| `WebView2::new(config)` | build the backend (`Auto`/`Native` try WebView2 first and fall back to the mock when `allow_mock_fallback` is set; `Native` failures keep the reason in `fallback_reason()`) |
| `WebView2::new_mock(config)` | force the mock backend |
| `navigate(url)` | `ICoreWebView2::Navigate` |
| `load_html(html)` | `ICoreWebView2::NavigateToString` |
| `load_data(html)` | `Navigate` to a percent-encoded `data:text/html;charset=utf-8,...` URL |
| `post_web_message(json)` / `post_web_message_string(text)` | `PostWebMessageAsJson` (vtable 32) / `PostWebMessageAsString` (33) |
| `add_init_script(js)` | `AddScriptToExecuteOnDocumentCreated` (vtable 27); returns the WebView2 script id |
| `execute_script(js)` | `ExecuteScript` (vtable 29); returns a bridge-assigned id, JSON result arrives as `WebView2Event::ScriptResult` |
| `go_back()` / `go_forward()` / `reload()` | `GoBack` (40) / `GoForward` (41) / `Reload` (31); back/forward return `false` when no history entry exists |
| `show()` / `hide()` / `set_visible(bool)` | host `ShowWindow` + `ICoreWebView2Controller::put_IsVisible` (vtable 4) |
| `close()` | controller `Close` (vtable 24), release COM interfaces, destroy the host window, `CoUninitialize`; idempotent |
| `poll()` / `take_events()` | pump the Win32 message loop, apply backend events to wrapper state, and return the events |
| `state()`, `navigation_state()`, `current_url()`, `is_visible()`, `can_go_back()`, `can_go_forward()`, `backend_kind()`, `fallback_reason()` | state inspection |
| `mock_mut()` | mock-only helpers (`push_web_message`, `set_script_result`, recorded history/scripts/messages) |

Events: `NavigationStarting`, `NavigationCompleted { url, success }`,
`InitScriptRegistered`, `ScriptResult { id, result_json }`,
`ScriptError { id, message }`, `WebMessageReceived`, `DocumentTitleChanged`,
`VisibilityChanged`, `Closed`.

State machine: `Initializing -> Ready -> Closed`. All mutating calls on a
closed view return `WebView2Error::Closed`; URLs outside `http`, `https`,
`file`, `about` and `data` are rejected with `InvalidUrl` before touching the
backend.

## Windows native backend

Loader discovery (`locate_webview2_loader`, `candidate_loader_paths`):

1. `M8_WEBVIEW2_LOADER` or `WEBVIEW2_LOADER_PATH` (explicit file path)
2. `<exe dir>/WebView2Loader.dll`, `<exe dir>/runtimes/win-x64/native/WebView2Loader.dll`
3. same two relative to the working directory
4. `WebView2Loader_x64.dll` variants of the above

`WebView2Loader::load(path)` resolves `CreateCoreWebView2EnvironmentWithOptions`
and (optionally) `GetAvailableCoreWebView2BrowserVersionString`;
`browser_version()` reports the installed runtime. Default user data folder is
`%LOCALAPPDATA%\MiniDeX\M8WebView2` (temp dir fallback).

Initialization sequence (`NativeWebView2::new`):

1. `CoInitializeEx(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)`
2. `CreateWindowExW` a `MiniDeXWebView2Host` host window (hidden when `visible = false`)
3. `CreateCoreWebView2EnvironmentWithOptions` via a completion callback, pumping
   Win32 messages until it completes or `init_timeout_ms` elapses
4. `ICoreWebView2Environment::CreateCoreWebView2Controller` (vtable 3) with a
   completion callback, pumping until completion
5. `ICoreWebView2Controller::get_CoreWebView2` (vtable 25)
6. register `NavigationStarting` (15/7), `NavigationCompleted` (vtable 15) and
   `WebMessageReceived` (vtable 34) handlers
7. size the controller to the client rect, apply initial URL/HTML

COM callback scaffolding: `CompletionCallback` (vtable: `QueryInterface`,
`AddRef`, `Release`, `Invoke(HRESULT, ptr)`) and `EventCallback` (`Invoke(sender,
args)`). Each handler is a `#[repr(C)]` object whose first field is a static
vtable, with an atomic refcount and a `Mutex`-guarded Rust closure that pushes
into the shared event queue. `QueryInterface` accepts `IID_IUnknown` and the
handler's own IID. The caller releases its reference right after the WebView2
call has AddRef'd the handler; `Release` frees the box at zero.

Vtable indices and handler IIDs were taken from the WebView2 Win32 header
(verified against `WebView2.h`: `ICoreWebView2Environment` 3 =
`CreateCoreWebView2Controller`, `ICoreWebView2Controller` 4 = `put_IsVisible`,
6 = `put_Bounds`, 24 = `Close`, 25 = `get_CoreWebView2`; `ICoreWebView2` 5 =
`Navigate`, 6 = `NavigateToString`, 15 = `add_NavigationCompleted`, 27 =
`AddScriptToExecuteOnDocumentCreated`, 29 = `ExecuteScript`, 31 = `Reload`,
32/33 = `PostWebMessageAsJson/String`, 34 = `add_WebMessageReceived`, 38/39 =
`get_CanGoBack/Forward`, 40/41 = `GoBack/Forward`).

Async calls made after init (`AddScriptToExecuteOnDocumentCreated`,
`ExecuteScript`) are synchronous from the Rust caller's point of view: a
completion callback sends its result over an `mpsc` channel while the message
loop is pumped, and timeouts surface as `WebView2Error::Timeout` plus a
`ScriptError` event.

## Mock backend

`MockWebView2` models a single-tab browser:

- navigation pushes history, truncates forward entries, and emits
  `NavigationStarting` + `NavigationCompleted { success: true }`
- `go_back` / `go_forward` return `false` at history boundaries
- `load_html` / initial `html` record the HTML and navigate to `about:blank`;
  navigating to a URL clears the recorded HTML
- `add_init_script` returns `m8-init-N` ids and records `(id, script)`
- `execute_script` records the script, resolves a JSON result from the first
  matching `set_script_result(substring, json)` rule (default `null`), and
  emits `ScriptResult`
- `post_web_message` records `(payload, as_json)`
- `push_web_message` simulates a page-to-host message (`WebMessageReceived`)
- `close` emits `Closed` and rejects further calls with `Closed`

## Tests (`m8/tests/m8_webview2.rs`)

- `state_machine_ready_to_closed`
- `mock_navigation_history_and_events`
- `mock_reload_and_initial_config`
- `url_validation_and_data_urls`
- `mock_load_html_and_load_data`
- `mock_script_and_message_bridge`
- `native_backend_failure_falls_back_to_mock` (deterministic on both Windows and
  non-Windows: explicit missing loader path -> fallback mock, or error when
  fallback is disabled)
- `loader_discovery_uses_first_existing_candidate`

Run with:

```sh
cargo test --manifest-path m8/Cargo.toml --test m8_webview2
```

The module only depends on `libloading` + `std`, so it can also be verified
independently when the shared target directory is under pressure: compile the
real `webview2.rs` in a scratch crate on C: (`[lib] name = "minidex_m8"`,
`#[path = ".../m8/src/webview2.rs"] pub mod webview2;`, `libloading = "0.8"`)
and run the real `m8/tests/m8_webview2.rs` against it. All 8 tests passed that
way on this Windows host while the in-tree build was blocked by unrelated
`ring`/`rustls` build-script failures on a full `D:` drive.

## Integration notes

- `lib.rs` already registers `pub mod webview2;` — no changes needed there.
- `Cargo.toml` is untouched; the only dependency used by the native path is
  `libloading` (already present) plus `user32`/`kernel32`/`ole32` imports that
  the Windows GNU/MSVC toolchains provide.
- The native backend is UI-thread affine (STA COM + Win32 message pump); create
  and drive it from the thread that owns the message loop. `WebView2` is not
  `Send`.
- A real end-to-end native run requires `WebView2Loader.dll` (e.g. from the
  WebView2 SDK) next to the executable or pointed to by `M8_WEBVIEW2_LOADER`,
  plus an installed WebView2 Runtime. Without either, `Auto` falls back to the
  mock and records the reason.
