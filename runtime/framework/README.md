# Bundled Android stub framework

Pure-Java stand-ins for the Android classes used by the demo and small test
APKs. `src/` is compiled to `android_stubs.jar` and DEX-ed to
`android_stubs.dex`, which `src/android.rs` embeds via `include_bytes!`.

Stub methods are no-ops returning sensible values; only `android.util.Log`
delegates to VM native hooks.

## Included classes

- `android.app.Activity` (lifecycle, views, `getResources`, `getSystemService`,
  `startActivity`, `runOnUiThread`)
- `android.content.Context`, `Intent`, `content.res.Resources`
- `android.os.Bundle`, `Build`, `Handler`, `Looper`
- `android.view.View`, `ViewGroup`, `LayoutInflater`
- `android.widget.Button`, `CheckBox`, `EditText`, `FrameLayout`, `ImageView`,
  `LinearLayout`, `ProgressBar`, `RelativeLayout`, `ScrollView`, `TextView`,
  `Toast`
- `android.graphics.Color`, `Typeface`
- `android.text.TextUtils`
- `android.util.Log`

## Rebuilding

From `runtime/framework`:

```
javac --release 8 -d out_stubs $(find src -name '*.java')
jar cf android_stubs.jar -C out_stubs .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output . android_stubs.jar
mv classes.dex android_stubs.dex
```

Then run `cargo test --test android` from `runtime/`.
