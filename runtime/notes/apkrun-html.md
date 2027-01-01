# apkrun --html

`apkrun <app.apk> [--click <id>]... [--text <id>]... [--tree] [--html <outputPath>] [--list-components] [--json]`

- `--html <path>` renders the current view tree (after lifecycle and any `--click`/`--text` actions) with
  `render::render_html` and writes a standalone page to `<path>`: `<!DOCTYPE html>`, `<meta charset="utf-8">`,
  `<title>package — activity</title>`, a small inline `<style>`, and the rendered fragment in `<body>`.
- Prints `html: <path>` to stderr on success; exits 1 if the activity has no `contentView` or the write fails.
- `--html` requires a path argument (exit code 2 when missing) and composes with `--tree` in the same run.
- Tests in `tests/apkrun_cli.rs`: standalone page content, click reflected in HTML with `--tree` alongside, and
  missing-path argument error.
