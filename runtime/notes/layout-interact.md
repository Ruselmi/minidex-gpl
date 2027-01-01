# Layout demo interactivity

The layout fixture (`tests/fixtures/layout_demo.apk`) is now interactive:

- `MainActivity.onCreate` calls `setContentView(0x7f020000)`, looks up the
  TextView (`0x7f030001`) and Button (`0x7f030002`) via `findViewById`, and
  attaches a `View.OnClickListener` to the button.
- Each click increments a counter, sets the TextView text to
  `"clicked " + count`, and logs `I/LayoutDemo: clicked <count>`.
- The layout XML and manifest are unchanged (TextView "Layout Hello",
  Button "Press", package `com.example.layoutdemo`).

Rebuild with `python scripts/build_layout_fixture.py`.

Tests: `tests/android_layout_interact.rs` drives `AppSession::click` twice and
checks `text_of`, `render_text`, and the log output;
`tests/android_layout.rs` still covers initial inflation and rendering.
