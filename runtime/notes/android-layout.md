# Layout resources wired into Activity.setContentView(int)

`Activity.setContentView(int)` is now a native stub method. The host attaches
the running APK to the VM and parses `resources.arsc` when the APK carries it:

- `Vm` stores `Option<Apk>` and `Option<Resources>` with
  `attach_apk` / `attach_resources` (plus `apk()` / `resources()` getters).
- `AppSession::launch_inner` parses `resources.arsc` when present; a missing or
  malformed table is non-fatal and simply leaves `resources` empty.
- `AppSession` now writes the package name to the real DEX field slot
  `Landroid/content/Context;->packageName:Ljava/lang/String;`, so
  `Context.getPackageName()` returns the manifest package instead of the stub
  default `minidex.app`.

Native `Landroid/app/Activity;->setContentView(I)V` (`Vm::native_set_content_view`):

1. Looks up `Resources::layout_path(layoutResID)`.
2. Reads that ZIP entry from the attached APK (`res/layout/...`).
3. Parses it with `layout_xml::parse_layout`.
4. Inflates it with `inflater::inflate`, using the receiver Activity as the
   `Context`, roots the resulting tree, and stores it in
   `Landroid/app/Activity;->contentView:Landroid/view/View;`, which is the key
   the stub Java reads from `findViewById(int)`.

Missing resources, missing layouts, unreadable entries, and parse/inflate
failures return `Fault::Err` messages prefixed with `setContentView:`.

`framework/android_stubs.jar` and `android_stubs.dex` were rebuilt from
`framework/src` with `javac --release 8` and D8 (`--min-api 37`).

## Tests

`tests/android_layout.rs` launches `tests/fixtures/layout_demo.apk` and checks:

- `getPackageName()` equals `com.example.layoutdemo`.
- View ids `0x7f030001` ("Layout Hello") and `0x7f030002` ("Press") resolve via
  `text_of` / `find_view`.
- `render_text` renders the full tree
  `LinearLayout#2130903040 / TextView#2130903041 / Button#2130903042`.
- Calling `setContentView` with an unknown layout id on an APK without
  resources faults with `no layout resource`.
