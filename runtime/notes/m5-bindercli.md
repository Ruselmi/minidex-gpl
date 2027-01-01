# M5 `bindercli` — Binder-backed Android platform commands

`src/bin/bindercli.rs` is a small CLI that talks to **real** Android system
services by invoking the platform binaries that use Binder underneath. It is
not part of the loopback `binderd`/`binderping` transport; it needs a real
device or emulator (Android's `/system/bin`), and is a clean-room wrapper
around stock platform commands only.

## Commands

| flag | platform command | output |
|------|------------------|--------|
| `--service-list` | `/system/bin/service list` | one `code<TAB>name<TAB>[descriptor]` line per service |
| `--package-path <pkg>` | `/system/bin/cmd package path <pkg>` | one APK path per line (split APKs preserved) |
| `--packages [filter]` | `/system/bin/cmd package list packages` | one package name per line, optional case-insensitive substring filter applied locally |
| `--prop <name>` | `/system/bin/getprop <name>` | the trimmed property value |
| `--binder-call <svc> <code> [int...]` | `/system/bin/service call <svc> <code> [int...]` | decoded parcel words, 4 per line |
| `--help`, `-h` | — | usage |
| `--selftest` | — | runs the internal parser checks, prints `ok` |

`service` commands are the Binder-facing ones: `service list` queries
ServiceManager, `service call` issues a Binder transaction to the named
service, `cmd package ...` goes through the `package` service, and `getprop`
reads property service values. bindercli only shells out to them and parses
stdout.

## Exit codes

- `0` success
- `1` platform command missing or failed (non-zero exit)
- `2` usage error (no command, unknown flag, missing/invalid value, more than
  one command)
- `3` command ran but produced no result (no services, package not found,
  filter matched nothing, empty property, empty call output)

## Output parsing (`src/bin/bindercli.rs`)

- `parse_service_line` — `"12\tfoo: [desc]"` → `(code, name, descriptor)`;
  header lines (`Found N services:`) and malformed lines are ignored.
- `parse_package_path` — strips the `package:` prefix, ignores other lines,
  dedupes while keeping order.
- `parse_package_list` — strips `package:`, optional case-insensitive
  substring filter, dedupes.
- `parse_prop_value` — trims the trailing newline/whitespace.
- `parse_call_words` — handles both `Result: Parcel(00000000 '....')` and the
  multi-row `0x00000000: 00000000 ...` dump, returning the hex words.
- `format_call_output` — `words=N` plus 4 words per line; falls back to the
  trimmed raw output (e.g. `Error: ...`) if no words are found.
- `parse_int_arg` — decimal or `0x` hex ints for the transaction code and
  arguments (`0xffffffff` wraps to `-1`).

Non-Android hosts: `/system/bin/<program>` does not exist, so the binary exits
`1` with `cannot run /system/bin/...: ... (bindercli talks to Android system
services; run it on a device or emulator)`.

## Override / test hook

`BINDERCLI_PLATFORM_BIN=<dir>` swaps the `/system/bin` lookup directory.
`tests/m5_bindercli.rs` uses it to point at a nonexistent temp dir so the
missing-command path is deterministic even on a device.

## Tests (`tests/m5_bindercli.rs`)

`cargo test --test m5_bindercli` (8 tests): help for `--help`/`-h`, selftest
prints `ok`, no args → exit 2, unknown option → exit 2, missing/invalid
values → exit 2, only one command allowed, missing platform command gives a
clear exit-1 error (auto-skipped when the real commands exist), and the
`BINDERCLI_PLATFORM_BIN` override drives lookup.

Build: `cargo build --bin bindercli`.

## Emulator CI commands

```sh
cargo build --bin bindercli --release
adb push target/release/bindercli /data/local/tmp/bindercli
adb shell chmod +x /data/local/tmp/bindercli
adb shell /data/local/tmp/bindercli --service-list
adb shell /data/local/tmp/bindercli --package-path android
adb shell /data/local/tmp/bindercli --packages | head
adb shell /data/local/tmp/bindercli --prop ro.build.version.sdk
adb shell /data/local/tmp/bindercli --binder-call SurfaceFlinger 1
adb shell /data/local/tmp/bindercli --selftest
```
