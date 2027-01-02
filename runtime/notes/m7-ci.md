# M7 probes in the Android emulator CI

`.github/workflows/minidex-m4-ci.yml` (`android-emulator` job) now runs the M7
corpus and platform-binder probes on the x86_64 API 35 emulator through
`runtime/scripts/m7_emulator_probe.sh`. All earlier M3/M4/M5/M6 steps are
unchanged.

## What the probe does

The probe assumes the workflow has already pushed `apkrun` and `bindercli` to
`/data/local/tmp/minidex` and exits non-zero on the first missing marker.

1. Pushes `m7_notes.apk`, `m7b_calculator.apk`, and `m4_services.apk`.
2. Runs `m7_notes.apk --tree --snapshot m7-notes.png --width 240 --height 160`
   and asserts `I/M7Notes: start notes=2`, `I/M7Notes: list rendered rows=2`,
   `My Notes`, and `New note`.
3. Runs a notes click sequence (`--click 2131034115` = New note,
   `--click 2131034119` = Save, `--text 2131034116` = latest row) and asserts
   `I/M7Notes: new note`,
   `I/M7Notes: saved Buy milk count=3 pref=Buy milk`,
   `I/M7Notes: list rendered rows=3`, and `Buy milk`.
4. Runs the calculator click sequence
   `7 + 8 * 2 =` (`--click 2130903049 --click 2130903052 --click 2130903050
   --click 2130903054 --click 2130903044 --click 2130903057`), reads the
   display (`--text 2130903041`), and writes `m7-calc.png` at 240x160.
   Asserts `I/Calc: ready`, `I/Calc: 7+8*2=23`, and the display text `23`.
5. Pulls both PNGs to `runtime/m7-notes.png` and `runtime/m7-calc.png`.
6. Exercises platform binder wiring with
   `MINIDEX_PLATFORM_SERVICES=1 ./apkrun m4_services.apk`, asserting the
   manifest metadata (`pkg=com.example.m4 vc=7 vn=1.2.3`) and the
   `NameNotFoundException` fallback for `com.example.other`. It also logs the
   device `service list`, `cmd package path android`, and `bindercli`
   `--service-list` / `--package-path android` / `--packages` output for
   comparison. `--tree` is intentionally not passed for `m4_services.apk`
   because that Activity never calls `setContentView` and has no content view.
7. Writes the probe transcript to `runtime/m7-emulator.log` and a filtered
   `adb logcat -d` (`M7Notes|Calc|M4|MINIDEX`) to `runtime/m7-logcat.txt`.

## Artifacts

A new `m7-artifacts` artifact (uploaded with `if: always()`) contains:

- `runtime/m7-notes.png`
- `runtime/m7-calc.png`
- `runtime/m7-emulator.log`
- `runtime/m7-logcat.txt`

## Local validation (host-side)

The probe logic was verified with a host `apkrun` build against the checked-in
fixtures:

- Notes tree/snapshot and click sequence match every asserted marker; the
  saved note appears as the third row.
- Calculator `7 + 8 * 2 =` yields `I/Calc: 7+8*2=23` and display `23`; the
  snapshot renders at 240x160.
- `m4_services.apk --tree` fails with `activity has no contentView`, so the
  probe launches it without `--tree`; the log lines still match.
- Workflow YAML parses with PyYAML, every `run` block and the probe script
  passes `bash -n`.

## Expected CI

The emulator job passes only if all M7 markers are present and both PNGs are
non-empty; otherwise the probe exits before the artifact upload step, which
still runs and retains any partial log/PNG output.
