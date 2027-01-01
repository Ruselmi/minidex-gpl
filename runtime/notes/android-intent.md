# Launch intents with extras

Host support for launching the manifest's launcher Activity with an
`android.content.Intent` that carries extras.

## API (`src/android.rs`)

- `ExtraValue`: `String(String)`, `Int(i32)`, `Bool(bool)`, `Long(i64)`.
- `IntentExtras`: owned, VM-independent, deterministic (`BTreeMap`) map of
  extras. Builder-style helpers: `new()`, `insert`, `put_string`, `put_int`,
  `put_bool`, `put_long`, plus `get`, `len`, `is_empty`, `iter`.
- `AppSession::launch_with_intent(apk_path, out, extras)` builds an
  `android.content.Intent` and installs it via `Activity.setIntent(Intent)`
  before `onCreate` runs, so `getIntent()` returns it from the first lifecycle
  callback.

## How extras are populated

The bundled `android.content.Intent` stub only exposes
`putExtra(String,String)` and `getStringExtra(String)`, so:

- string extras go through `Intent.putExtra(String,String)`;
- int/bool/long extras are written into the Intent's `extras` Bundle field
  through `BaseBundle.putInt/putBoolean/putLong` (the same Bundle API the
  saved-state support uses). No framework stub changes were needed.

`launch()` and `launch_with_state()` are unchanged and create no host Intent
(the Activity keeps its default empty Intent).

## Fixture

- `tests/java_src/intent/com/example/intentdemo/MainActivity.java`: reads
  `getIntent().getStringExtra("name")` in `onCreate` and shows
  `"Hello, <name>"` in the label TextView (`"no name"` when absent).
- `tests/fixtures/intent_demo.apk`: built by `scripts/build_intent_apk.py`
  (same AXML/ARSC/D8 container-v041 recipe as `state_demo.apk`).

## Tests (`tests/android_intent.rs`)

- `launch_with_intent_delivers_string_extra_to_get_intent`: string plus
  int/bool/long extras, asserts TextView text `"Hello, Ada"` and log line.
- `launch_without_extras_sees_missing_name`: plain `launch()` renders
  `"no name"`.
- `launch_with_empty_intent_keeps_default_intent_behaviour`: empty
  `IntentExtras` also renders `"no name"`.

Run: `cargo test --test android_intent --test android --test android_state`.
