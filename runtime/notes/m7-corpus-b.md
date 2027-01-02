# M7.6B corpus (second realistic APK batch)

Five Android 17 (SDK 37) fixtures generated from scratch by
`scripts/build_m7_corpus_b.py` (javac `--release 8` + D8 container v041 with
`-Dcom.android.tools.r8.dexContainerExperiment=true` and `--min-api 37`).
Java sources live under `tests/java_src/m7b_*`, APKs under
`tests/fixtures/m7b_*.apk`, tests in `tests/m7_corpus_b.rs`.

| fixture | package | main activity | resources |
| --- | --- | --- | --- |
| `m7b_todo.apk` | `com.example.m7btodo` | `.MainActivity` | strings/layout/id |
| `m7b_calculator.apk` | `com.example.m7bcalc` | `.MainActivity` | strings/layout/id |
| `m7b_login.apk` | `com.example.m7blogin` | `.LoginActivity` (+ `.WelcomeActivity`) | strings/layout/id |
| `m7b_gallery.apk` | `com.example.m7bgallery` | `.MainActivity` | strings/layout/id/drawable, `assets/gallery/*`, `res/drawable/*.png` |
| `m7b_tabs.apk` | `com.example.m7btabs` | `.MainActivity` | strings/layout/id |

All layouts are binary AXML under `res/layout/` and reference string
resources through `@string` references resolved by the inflater. The APKs
also ship `AndroidManifest.xml`, `classes.dex`, `resources.arsc`.

## Behavior exercised

- **todo**: three `CheckBox` rows (one checked via the `checked` layout attr),
  a counter `TextView` (`n/3 done`), `Reset` and `All done` buttons. Clicking
  a box toggles it, updates the counter and logs
  `I/Todo: toggle task1 checked=true 2/3 done`. `Reset`/`All done` bulk-set
  all boxes and log `I/Todo: reset 0/3 done` / `I/Todo: all 3/3 done`.
- **calculator**: `TextView` display plus a four-row keypad of `Button`s
  (`7 8 9 /`, `4 5 6 *`, `1 2 3 -`, `C 0 = +`). A small recursive-descent
  evaluator handles `+ - *`, `/` with precedence, integer and fractional
  results, and division-by-zero -> `Error`. Logs `I/Calc: <expr>=<result>`
  and `I/Calc: clear`.
- **login**: `EditText` email/password with hints, a `Log in` button and
  status `TextView`. Empty/malformed email and short password produce status
  text and `I/Login: invalid reason=...` logs (passwords are never logged).
  Valid input builds an `Intent` for `com.example.m7blogin.WelcomeActivity`
  with string/bool/int extras, calls `startActivity(intent)`, then delivers
  the same Intent to a `WelcomeActivity` instance in-process so the second
  Activity's `onCreate` runs (`I/Welcome: email=... remember=true visits=1`).
  The manifest declares both activities.
- **gallery**: two horizontal `LinearLayout` rows of three `ImageView`s each
  (linear rows stand in for `GridLayout`, which has no framework stub),
  drawable resources assigned via `setImageResource`, `assets/gallery/*.txt`
  metadata plus eight-byte-header PNGs under `res/drawable/`. Clicking a cell
  highlights it (`setSelected`), updates the caption and `selected=imgN`
  labels, logs `I/Gallery: click img3 name=Mountain selected=3`.
- **tabs**: three tab `Button`s switch between three content panels by
  `setVisibility(VISIBLE/GONE)`, update `status` (`tab=search sel=2`) and
  log `I/Tabs: show tab=search vis=8/0/8 sel=2`. Render tree omits gone
  panels.

## Runtime adaptation notes

- `Activity.startActivity` is a stub no-op in the framework and there is no
  activity stack in `AppSession`; the login fixture therefore also constructs
  the target Activity in-process with the same Intent so the second-screen
  extras path is genuinely executed and verifiable.
- `CheckBox` inherits `View.performClick`, which does not auto-toggle like a
  real `CheckBox`; the todo fixture toggles in its click listener (`toggle()`)
  so `AppSession::click` produces the expected state change.
- `AssetManager.open/list` are stubs; gallery asset presence/contents are
  verified through the Rust `Apk` helpers, while the app uses drawable
  resource IDs.
- `GridLayout` has no stub class, so the gallery uses horizontal
  `LinearLayout` rows (accepted subset).

## Verification

```
cargo test --test m7_corpus_b --lib -j 1
```

42 lib tests + 5 integration tests pass (`todo`, `calculator`, `login`,
`gallery`, `tabs`). Regenerate fixtures with:

```
python scripts/build_m7_corpus_b.py
```
