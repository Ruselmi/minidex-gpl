# M7.6 real APK corpus fixtures

Added five clean-room Android 17 (SDK 37) app fixtures generated end to end
(binary AXML manifest/layouts, `resources.arsc`, `javac --release 8` + D8 dex
container v041) by `scripts/build_m7_corpus.py`:

- `tests/fixtures/m7_notes.apk`
- `tests/fixtures/m7_settings.apk`
- `tests/fixtures/m7_news.apk`
- `tests/fixtures/m7_theme_dark.apk`
- `tests/fixtures/m7_multi_layout.apk`

The generator embeds the Java sources in the script (no `tests/java_src`
addition, no edits to existing scripts/workflows). Run
`python scripts/build_m7_corpus.py [name ...]` to regenerate.

## Fixtures

### `m7_notes.apk` (`com.example.m7notes`)

Multi-Activity notes app: `NotesActivity` (launcher) and `EditorActivity` plus
a `NotesStore` static store with a tiny key/value preference array
(SharedPreferences-like static state).

- `activity_notes.xml`: header, `Button` "New note", `ScrollView` with a
  `LinearLayout#rows` container; rows are built programmatically (title and
  body `TextView`s, clickable row logs `open note <title>`).
- `activity_editor.xml`: `EditText` prefilled "Buy milk" (hint from resource)
  and Save button.
- Click New → logs `new note`, mirrors the editor via `setContentView`; Save
  appends the text to `NotesStore`, updates `last_note`, logs
  `saved Buy milk count=3 pref=Buy milk`, rebuilds the list (3 rows).
- Resources: strings (`app_name`, `header_title`, `new_note`, `save_note`,
  `hint_note`), dimens (8dp/18sp), colors (header/row/accent), two layouts,
  ids.

### `m7_settings.apk` (`com.example.m7settings`)

Settings screen backed by a static `Prefs` class (`wifi`, `bluetooth`,
`volume`, `mode`).

- `activity_settings.xml`: `CheckBox#wifi` (checked), `CheckBox#bluetooth`
  (switch-pattern toggle), `ProgressBar#volume` + `Button#volume_up`
  (seek-pattern stepper, +20 per click), `CheckBox#radio_light` /
  `CheckBox#radio_dark` (mutually exclusive radio pattern), summary
  `TextView#summary`.
- Click handlers toggle prefs, enforce exclusivity, update summary and log
  `I/M7Settings: prefs wifi=… bt=… seek=… mode=… src=…`.

### `m7_news.apk` (`com.example.m7news`)

Card list + detail flow: `NewsActivity` (launcher) and `DetailActivity`.

- `activity_news.xml`: header `TextView`, `ProgressBar#loading` (60/100),
  `ScrollView` with three horizontal card rows (`ImageView` + title/subtitle
  `TextView`s), and a hidden detail panel.
- Card click builds an `Intent` for `DetailActivity` with `title`/`body`/
  `index` extras, calls `startActivity`, and shows the same payload in the
  inline detail panel; logs `open detail title=… index=…` and
  `detail rendered title=… body=…`.
- Launching with `IntentExtras` (`title`, `body`) renders the detail
  immediately and logs `intent detail title=…`; `DetailActivity.onCreate`
  reads the extras and is declared in the manifest.
- Resources: strings, dimens, colors, two layouts, ids, `drawable` entries
  (`thumb`, `hero`).

### `m7_theme_dark.apk` (`com.example.m7theme`)

Theme/style/attr app:

- Resource table: `attr` (`colorPrimary`, `colorSurface`, `textColor`,
  `divider`, `badgeRadius`), `color` (`primary`, `surface`, `text_primary`,
  night-only `surface_night`/`text_night`/`accent_night`), `string`, `dimen`
  (`radius` 8dp, `text_size` 16sp), `layout`, `id`, `style`.
- Styles: `Theme.Day`; `Theme.Night` (parent `Theme.Day`, overrides
  primary/surface/text); `Theme.App` (parent `Theme.Day`, `?attr/colorPrimary`
  divider). Night-qualified `color` chunks (`uiMode = night`) are emitted into
  the table for `primary`, `surface`, `text_primary`.
- `ThemedBadgeView` is a custom `View` constructed programmatically and added
  to the root layout; it resolves `colorPrimary` + `badgeRadius` through
  `Resources.Theme.obtainStyledAttributes`.
- `activity_theme.xml`: title, palette summary, `CheckBox#night_toggle`.
  Toggling applies `Theme.Night`, updates the summary and badge, and logs
  `I/M7Theme: palette=day|night surface=… text=… accent=… divider=… radius=8 badge=…`.

### `m7_multi_layout.apk` (`com.example.m7multi`)

Layout variants, include/merge and state-list patterns:

- `res/layout/activity_main.xml` (portrait default): `<include
  layout="@layout/header">`, `<include layout="@layout/body_merge">`
  (`<merge>` with two `TextView`s flattened into the root), `<include
  layout="@layout/footer">`. Include `id` overrides are applied to the
  header/footer roots.
- `res/layout-land/activity_main.xml` and
  `res/layout-sw600dp/activity_main.xml` exist as layout resources under
  non-default config chunks (`orientation=land`, `smallestScreenWidthDp=600`)
  and as APK entries; the runtime selects the default entry.
- `res/drawable/panel_bg.xml` (shape) and `res/color/button_text.xml`
  (selector) are shipped in the APK with `drawable` resource entries.
- `MultiActivity` builds a programmatic `ColorStateList` (pressed/default) and
  `ColorDrawable` for the footer button; each click updates the button text
  and logs `action clicked count=… pressed=… default=… bg=…`.

## Runtime subset adjustments

- **Custom view tags in XML**: the inflater resolves tags by their simple
  name against `android.widget.*` / `android.view.*` and falls back to plain
  `View`; fully-qualified app view tags therefore do not construct app
  classes. `m7_theme_dark` adds `ThemedBadgeView` programmatically instead.
- **Switch / SeekBar / RadioButton**: the bundled stubs have no usable
  widgets for these (`Switch`/`SeekBar`/`RadioButton` in `gen/` are shells).
  `m7_settings` models the same app patterns with supported widgets:
  `CheckBox` for switch/radio rows (with activity-side exclusivity) and
  `ProgressBar` + increment `Button` for the seek row.
- **Activity transitions**: `startActivity` is a no-op in the stub and
  `AppSession` launches only the manifest launcher activity. Both
  `m7_notes` and `m7_news` still declare and compile the second Activity
  (manifest component checked), and mirror the destination screen inline via
  `setContentView` / detail panel using the same state/extras.
- **XML drawables / color state lists**: `Resources.getDrawable` is a null
  stub and selector XML is not parsed. The multi-layout fixture ships the XML
  files and exercises equivalent `ColorStateList`/`ColorDrawable` objects
  programmatically.
- **Configuration qualifiers**: night color chunks and land/sw600 layout
  chunks are parsed into the table but resolution uses the default config
  entry. Styles are selected explicitly (`Theme.Day`/`Theme.Night`).

## Tests

`tests/m7_corpus.rs` launches every fixture through `AppSession`, asserts
package/main Activity/manifest components, rendered tree text (including
`CheckBox` checked flags and flattened merge children), click results, typed
view state (`ProgressBar.getProgress`, `ImageView.getImageResource`,
`ThemedBadgeView.getAccent/getRadius`), `IntentExtras` launch behaviour,
resource-table style resolution, and log markers.

Run (verified on Windows):

```
CARGO_TARGET_DIR=D:/cargo/target-m7b CARGO_PROFILE_DEV_DEBUG=0 \
  cargo test --test m7_corpus -j 1
```

Result: `42 passed; 0 failed` for the library unit tests and `5 passed; 0
failed` for the corpus tests (`notes_fixture_lists_edits_and_saves_notes`,
`settings_fixture_toggles_preferences_and_logs`,
`news_fixture_opens_detail_with_intent_extras`,
`theme_dark_fixture_resolves_styles_and_night_values`,
`multi_layout_fixture_inflates_include_merge_and_state_lists`). A private
target dir was used because the shared `D:/cargo/target` was locked by other
agents.
