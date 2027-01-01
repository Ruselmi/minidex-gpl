# apkrun: window snapshot flags

`src/bin/apkrun.rs` gained three flags (documented in its USAGE line):

- `--snapshot <file.bmp>`: after all `--click` / `--text` actions have been
  applied, render the activity's `contentView` through `surface::render_rgb`
  and write it. Prints the path on stdout. A `.ppm` extension writes a binary
  PPM instead of a BMP.
- `--width <px>` / `--height <px>`: surface size for the snapshot. Both
  default to `surface::DEFAULT_WIDTH` (480) and `surface::DEFAULT_HEIGHT`
  (800); non-positive or unparsable values exit with code 2.

Details:

- `--snapshot` forces the session to launch even when no other action is
  requested, and reuses the same `contentView` lookup as `--tree`/`--html`
  (`contentView` field, plain or interpreter key). Missing contentView is a
  launch-style failure (exit 1, `tree failed: activity has no contentView`).
- `--snapshot` combines with `--tree`, `--html`, `--json`, `--click` and
  `--text`; the snapshot reflects the state after the actions.
- Write errors (bad path, unwritable directory) exit with code 1 and print
  `snapshot failed: <err>` on stderr.
- Example: `apkrun app.apk --click 1002 --snapshot out.bmp --width 320 --height 240`.

Tests: `tests/m4_surface.rs` spawns the binary on
`tests/fixtures/layout_demo.apk` and validates the BMP header and file size,
plus a default 480x800 run. The existing `tests/apkrun_cli.rs` cases are
unchanged and still pass.
