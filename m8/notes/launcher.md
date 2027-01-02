# MiniDeX M8 Launcher (`m8run --launcher`)

Interactive desktop launcher that composes the existing M8 building blocks
into a clickable window list:

| Layer | Module | Role |
|---|---|---|
| App catalog + microG config | `m8/src/app_store.rs` (`AppStoreManager`, unchanged API) | F-Droid / Aurora / microG catalog entries, `plan_download`, `set_microg_enabled` |
| Installed packages | `m8/src/android_shell.rs` (`PackageManagerState`, `Intent`) | installed app list + launcher intent resolution |
| Rendering + hit regions | `m8/src/ui_canvas.rs` (`ViewTree`, `ViewNode`, `Bitmap`) | 5x7 text/rect software frames, topmost-view hit testing |
| Launcher state machine | `m8/src/launcher.rs` (new) | layout, click/hover/wheel routing, install flow, headless runner |
| APK download | `m8/src/app_store.rs::download_apk_with` + `m8/src/net_http.rs` | existing peer APIs, called as-is |
| Window presentation | `m8/src/live_window.rs` (`run_software_window`) | winit window + ANGLE GLES textured fullscreen quad presenting the launcher `Bitmap` |

No edits were made to `app_store.rs`, `net_http.rs`, `lib.rs`, `Cargo.toml`
or `Cargo.lock`.

## Layout

`LauncherState::view_tree()` rebuilds the full `ViewTree` from state on every
render/click so view ids stay deterministic:

- `header` — "MINIDEX M8 LAUNCHER" (inert)
- `status` — last action result, coloured by `StatusKind` (`Info` / `Ok` / `Error`)
- `catalog_header` / `installed_header` — section titles with counts
- `install:fdroid`, `install:aurora`, `install:apk` — install buttons
- `toggle:microg` — "MICROG SHIM: ON|OFF" (default **ON**, from `MicroGConfig`)
- `catalog:<package_id>` — one row per catalog entry (`NAME VERSION [SOURCE]`)
- `app:<package_id>` — one row per installed package; click launches it
- `installed:empty` — placeholder when nothing is installed
- `footer` — key hints (inert)

Both lists are scrollable independently (wheel over the left panel scrolls
the catalog, wheel over the right panel scrolls installed apps). Rows are
clipped to their list viewport and to the footer, and scroll offsets are
clamped after every state change or resize.

### Input routing

`LauncherState::click(x, y)` runs `ViewTree::dispatch_click` (topmost view
first) and maps the hit id to a `LauncherAction`:

| Hit id | Action |
|---|---|
| `app:<pkg>` | `LauncherAction::Launch` — `PackageManagerState::resolve_intent` (`<pkg>/<activity>`) |
| `install:fdroid` / `install:aurora` | `LauncherAction::Install` for that catalog package |
| `catalog:<pkg>` | `LauncherAction::Install` for any catalog entry (including parsed F-Droid repo lines) |
| `install:apk` | `LauncherAction::InstallLocalApk` using the `--apk <path>` file |
| `toggle:microg` | `LauncherAction::ToggleMicroG` via `AppStoreManager::set_microg_enabled` |
| header / footer / status / empty space | no action |

`hover(x, y)` uses `ViewTree::hit_test` (no click-counter mutation) and only
keeps actionable ids; the hovered view is lightened in the next frame.
`scroll_at(x, y, lines)` uses winit's wheel convention (positive = up).

### Install backends

`InstallBackend` turns an `InstallRequest` into an `InstalledPackage`:

- `StoreInstallBackend` (default): catalog requests are planned with
  `AppStoreManager::plan_download` and downloaded through
  `AppStoreManager::download_apk_with` over `net_http::HttpClientState`
  (HTTPS/TLS, cache reuse, SHA-256 verification, atomic write to the planned
  `<dir>/<package>-<version>.apk`). The launcher then checks the ZIP magic
  `PK\x03\x04` and registers the package in `PackageManagerState`.
  `LocalApk` reads the file from disk, validates the ZIP magic, and derives
  package id / version from the file name (`name-1.2.3.apk` → `name`, `1.2.3`).
- `FakeInstallBackend` (`--offline`, unit tests): records every request in
  `install_requests()` and succeeds deterministically; `with_failure(pkg)`
  simulates a refused install.

## CLI

```text
m8run --launcher [--width 960 --height 640] [--vsync] [--duration SECS] [--out snap.png]
                 [--install-dir DIR] [--apk local.apk] [--offline]

m8run --launcher --headless [--offline] [--out shot.png] [--width W --height H]
                 [--apk local.apk] [--install-dir DIR]
                 [--hover X,Y]... [--click X,Y]... [--scroll X,Y,LINES]...
```

- Interactive window: winit window + ANGLE GLES 3.0 (texture upload of the
  software `Bitmap`). Left click = launcher click, pointer move = hover,
  wheel = list scroll, `Esc` / close = quit. Window title shows microG state
  and installed count.
- Headless mode (CI): no window or GPU needed. Replays `--hover`, `--click`,
  `--scroll` events in command-line order through the same hit-testing path,
  renders one frame to PNG (default `m8_launcher.png`), and prints:
  - one `[LAUNCHER] <action>` line per triggered action
  - a `[LAUNCHER] headless | clicks=.. actions=.. apps=.. microg=.. png=.. status=".."` summary
- `--offline` swaps in `FakeInstallBackend`, so CI runs never touch the
  network. Without `--offline`, catalog installs perform real HTTPS/HTTP
  downloads into `--install-dir` (default `m8_launcher_downloads`).
- `--apk` supplies the file used by the "INSTALL APK" button (`--apk` alone
  still drives the existing APK inspect mode when `--launcher` is absent).

## Tests (`m8/tests/m8_launcher.rs`)

All tests use `FakeInstallBackend` (no network, no GPU):

- `launcher_lists_catalog_with_microg_enabled_by_default`
- `launcher_click_launches_installed_app_via_viewtree_hit`
- `launcher_install_fdroid_and_aurora_wire_app_store_plans`
- `launcher_catalog_row_click_installs_repo_entry`
- `launcher_microg_toggle_flips_store_and_label`
- `launcher_install_failure_reports_error_status`
- `launcher_install_local_apk_button_requires_path_and_installs`
- `launcher_hover_and_wheel_scroll_route_by_hit_region`
- `launcher_installed_panel_scrolls_when_it_overflows`
- `launcher_headless_replays_clicks_and_writes_png`
- `launcher_software_surface_pointer_and_render_flow`
- `launcher_rows_clip_to_viewport_and_respect_footer`
- `fake_backend_records_requests_and_supports_noop_trait_defaults`

## CI expectations

- `m8-hybrid-ci.yml` already runs `cargo test --no-fail-fast -- --test-threads=1`
  in `m8/`, which picks up `tests/m8_launcher.rs` on both ubuntu and windows.
  None of the tests open a window or touch the network.
- Suggested smoke artifact (existing workflow's "Probe m8run" step, manual):
  `cargo run --bin m8run -- --launcher --headless --offline --out m8_launcher.png`
  exits 0 and writes a 960x640 PNG with the catalog, install buttons and the
  microG toggle (ON).
- The interactive window path needs ANGLE (`libEGL`/`libGLESv2`) and, like the
  existing `--window` mode, a Win32 window handle; it is not exercised by CI.

## Local build note

`cargo check` on the dev device needs a working C compiler for `ring` /
`libsqlite3-sys`; the system `gcc.exe` is broken there, so verification was run
with `CC="C:/Program Files/LLVM/bin/clang.exe" cargo check --tests`.
