# AndroidX / AppCompat / Compose compatibility stubs

Clean-room, pure-Java stand-ins added under `framework/src/androidx/` so APKs
that compile against common AndroidX libraries can resolve and run their
classes in the stub runtime. Everything is compiled with `javac --release 8`
and DEX-ed with D8 (`--min-api 37`), matching the existing bundled framework
workflow in `framework/README.md`.

## Added classes

### AppCompat / Activity / Fragment

- `androidx.appcompat.app.AppCompatActivity` — extends `FragmentActivity`.
  Lifecycle is forwarded to `ComponentActivity`; `getSupportActionBar()` is
  backed by `AppCompatDelegate`; `onCreate`/`onDestroy` call the delegate.
- `androidx.appcompat.app.AppCompatDelegate` — minimal delegate with night
  mode constants (`MODE_NIGHT_FOLLOW_SYSTEM`, `MODE_NIGHT_NO`, `MODE_NIGHT_YES`,
  `MODE_NIGHT_AUTO*`), `setDefaultNightMode`/`getDefaultNightMode`, local night
  mode, `getSupportActionBar`, `setSupportActionBar`, and content-view forwarding.
- `androidx.appcompat.app.ActionBar` — title/subtitle/show/hide/up-affordance
  state object returned by the delegate (never null once created).
- `androidx.appcompat.widget.Toolbar` — thin subclass of `android.widget.Toolbar`.
- `androidx.activity.ComponentActivity` — extends `android.app.Activity`,
  implements `LifecycleOwner`, `ViewModelStoreOwner` and
  `OnBackPressedDispatcherOwner`; drives a `LifecycleRegistry` through the
  Activity lifecycle callbacks, clears its `ViewModelStore` on destroy when not
  changing configurations, and forwards `onBackPressed()` to the dispatcher.
- `androidx.activity.OnBackPressedDispatcher` / `OnBackPressedCallback` /
  `OnBackPressedDispatcherOwner` — reverse-ordered enabled-callback dispatch
  with the standard no-callback fallback to `Activity.onBackPressed()`;
  lifecycle-scoped registration activates callbacks on `ON_START` and removes
  them on `ON_DESTROY`.
- `androidx.fragment.app.FragmentActivity` — supplies a `FragmentManager`,
  `getSupportFragmentManager()`, and a back callback that pops the fragment
  back stack before falling back to normal back handling.
- `androidx.fragment.app.Fragment` / `FragmentManager` /
  `FragmentTransaction` — synchronous fragment transactions: `add`, `replace`,
  `remove`, `hide`, `show`, `addToBackStack`, `commit` / `commitNow` and
  `runOnCommit`. Commits immediately attach/detach fragments, invoke
  `onAttach`/`onCreate`/`onCreateView`/`onViewCreated`/`onStart`/`onResume` (and
  the matching teardown callbacks), add the fragment view to the target
  container when the container id resolves to a `ViewGroup`, and support
  `findFragmentById` / `findFragmentByTag` plus `popBackStackImmediate()`.

### Lifecycle / ViewModel

- `androidx.lifecycle.Lifecycle`, `LifecycleOwner`, `LifecycleObserver`,
  `LifecycleEventObserver`, `LifecycleRegistry` — real state machine with
  ascending/descending event dispatch and observer catch-up on add.
- `androidx.lifecycle.ViewModel`, `ViewModelStore`, `ViewModelStoreOwner`,
  `ViewModelProvider` — provider supports default constructor reflection and
  custom `Factory`; store deduplicates by key and clears (`onCleared`) all
  view models.
- `androidx.lifecycle.LiveData`, `MutableLiveData`, `Observer` — identity-stable
  value delivery, `observe` tied to a `LifecycleOwner` (active at STARTED),
  `observeForever`, `removeObserver`, `removeObservers`, `hasObservers`,
  `hasActiveObservers`. `postValue` is synchronous in the single-threaded stub.

### Core / compat helpers

- `androidx.annotation.NonNull` / `Nullable` — marker annotations. The bundled
  `java.lang.annotation.*` surface is intentionally minimal, so these carry no
  retention/target meta-annotations (compile-time usage only).
- `androidx.core.app.ActivityCompat` — permission checks/requests, rationale,
  `startActivityForResult`, `finishAffinity`, `recreate`.
- `androidx.core.content.ContextCompat` — canonical helpers (permission check,
  color/color-state-list/drawable lookup, activity starts, service lookup,
  main executor). `androidx.core.app.ContextCompat` is provided as a thin
  subclass alias because that name is also requested by callers.
- `androidx.core.view.ViewCompat` + `OnApplyWindowInsetsListener` — padding,
  alpha, elevation, layout direction, background/tint, min size, attach state,
  system UI visibility, root window insets, and a functional
  `setOnApplyWindowInsetsListener` adapter to the platform listener.
- `androidx.core.view.WindowCompat` + `WindowInsetsControllerCompat` — decor
  fits system windows and light bar appearance/insets controller with an
  internal fallback when `Window.getInsetsController()` is null.
- `androidx.core.view.WindowInsetsCompat`, `androidx.core.graphics.Insets`,
  `androidx.core.view.InsetsCompat` — immutable inset value objects with
  window-insets conversion and the standard getters. (`InsetsCompat` is the
  requested `androidx.core.view` name; `WindowInsetsCompat` is the canonical
  AndroidX class used by `ViewCompat`.)

### Compose

- `androidx.compose.runtime.Composer` — minimal composer interface
  (`changed`, group start/end, skipping).
- `androidx.compose.runtime.Composable` — marker annotation.
- `androidx.compose.runtime.State`, `MutableState` — value holder interfaces
  (`getValue`/`setValue` plus destructuring `component1`/`component2`).
- `androidx.compose.runtime.SnapshotStateKt` — `mutableStateOf`,
  `mutableIntStateOf`, `mutableLongStateOf`, `mutableFloatStateOf`,
  `mutableDoubleStateOf`, policy overload.
- `androidx.compose.runtime.ComposerKt` — `remember` overloads (Java
  `Supplier`-based); `RuntimeKt` provides convenience aliases.
- `androidx.compose.material.Text`, `Button`, `Surface`, `Column`, `Row` —
  Views: `TextView`, `Button`, `FrameLayout`, and vertical/horizontal
  `LinearLayout` respectively. `androidx.compose.foundation.layout.Column` and
  `Row` are subclasses for the common layout package name.

## Behavior and integration notes

- `android.view.View.setOnApplyWindowInsetsListener` previously ignored the
  listener. It now stores the listener and `onApplyWindowInsets` invokes it
  (falling back to the input insets when the listener returns null). This is
  required for `ViewCompat.setOnApplyWindowInsetsListener` to work and does not
  affect existing callers.
- `AppCompatActivity` deliberately does not override `setContentView`: the
  delegate forwards to the Activity, so overriding would recurse. Inherited
  `Activity.setContentView` continues to work.
- Fragment commits and back-stack pops are synchronous; there is no deferred
  transaction queue, state saving, or animation. `executePendingTransactions`
  returns false.
- `LiveData.postValue` executes synchronously rather than posting to the main
  Looper.
- Compose classes are plain Views/state holders; there is no composition,
  recomposition, or rendering engine.

## Tests

Fixture: `tests/java_src/androidx_compat/AndroidxCompat.java`, DEX fixture
`tests/fixtures/androidx_compat.dex`, Rust test `tests/androidx_compat.rs`
(`androidx_compat_matches_jvm`). The fixture confirms all 34 listed classes
resolve in the stub VM and exercises AppCompat lifecycle/action bar, fragment
commit/hide/show/back-stack removal, back-press dispatch, ViewModel identity
and clearing, LiveData active/inactive delivery, core compat helpers,
WindowInsetsCompat/ViewCompat listeners, and Compose state + material views.

Build commands:

```
cd framework
javac --release 8 -encoding UTF-8 -d out_stubs $(find src -name '*.java')
jar cf android_stubs.jar -C out_stubs .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output . android_stubs.jar
mv classes.dex android_stubs.dex
```

Fixture build commands are recorded at the top of `tests/androidx_compat.rs`.
