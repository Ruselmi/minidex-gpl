#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

DEV=/data/local/tmp/minidex
LOG=runtime/m7-emulator.log
: > "$LOG"

run() {
  echo ">>> $*" | tee -a "$LOG"
  "$@" 2>&1 | tee -a "$LOG"
}

shellrun() {
  echo ">>> adb shell: $1" | tee -a "$LOG"
  adb shell "$1" 2>&1 | tr -d '\r' | tee -a "$LOG"
}

expect() {
  local marker="$1"
  if ! grep -qF -- "$marker" "$LOG"; then
    echo "M7 emulator probe missing marker: $marker" >&2
    exit 1
  fi
  echo "marker ok: $marker" | tee -a "$LOG"
}

run adb shell mkdir -p "$DEV"
run adb push runtime/tests/fixtures/m7_notes.apk "$DEV/m7_notes.apk"
run adb push runtime/tests/fixtures/m7b_calculator.apk "$DEV/m7b_calculator.apk"
run adb push runtime/tests/fixtures/m4_services.apk "$DEV/m4_services.apk"
adb shell test -x "$DEV/apkrun"

echo "M7 NOTES TREE + SNAPSHOT:" | tee -a "$LOG"
shellrun "cd $DEV && LD_LIBRARY_PATH=. ./apkrun m7_notes.apk --tree --snapshot m7-notes.png --width 240 --height 160"
expect "I/M7Notes: start notes=2"
expect "I/M7Notes: list rendered rows=2"
expect "My Notes"
expect "New note"

echo "M7 NOTES CLICK SEQUENCE:" | tee -a "$LOG"
shellrun "cd $DEV && LD_LIBRARY_PATH=. ./apkrun m7_notes.apk --click 2131034115 --click 2131034119 --text 2131034116 --tree"
expect "I/M7Notes: new note"
expect "I/M7Notes: saved Buy milk count=3 pref=Buy milk"
expect "I/M7Notes: list rendered rows=3"
expect "Buy milk"

echo "M7 CALCULATOR CLICK SEQUENCE + SNAPSHOT:" | tee -a "$LOG"
shellrun "cd $DEV && LD_LIBRARY_PATH=. ./apkrun m7b_calculator.apk --click 2130903049 --click 2130903052 --click 2130903050 --click 2130903054 --click 2130903044 --click 2130903057 --text 2130903041 --snapshot m7-calc.png --width 240 --height 160 --tree"
expect "I/Calc: ready"
expect "I/Calc: 7+8*2=23"
expect "23"

run adb pull "$DEV/m7-notes.png" runtime/m7-notes.png
run adb pull "$DEV/m7-calc.png" runtime/m7-calc.png
test -s runtime/m7-notes.png
test -s runtime/m7-calc.png
ls -l runtime/m7-notes.png runtime/m7-calc.png | tee -a "$LOG"

echo "M7 PLATFORM BINDER SERVICES:" | tee -a "$LOG"
shellrun "cd $DEV && LD_LIBRARY_PATH=. MINIDEX_PLATFORM_SERVICES=1 ./apkrun m4_services.apk"
expect "I/M4: pkg=com.example.m4 vc=7 vn=1.2.3"
expect "I/M4: nfe=nfe:com.example.other nfe2=nfe:com.example.other"
shellrun "service list | head -5"
shellrun "cmd package path android"
shellrun "cd $DEV && LD_LIBRARY_PATH=. MINIDEX_PLATFORM_SERVICES=1 ./bindercli --service-list | head -5"
shellrun "cd $DEV && LD_LIBRARY_PATH=. MINIDEX_PLATFORM_SERVICES=1 ./bindercli --package-path android"
shellrun "cd $DEV && LD_LIBRARY_PATH=. MINIDEX_PLATFORM_SERVICES=1 ./bindercli --packages | head -5"

adb logcat -d 2>&1 | tr -d '\r' | grep -E "M7Notes|Calc|M4|MINIDEX" > runtime/m7-logcat.txt || true
cat runtime/m7-logcat.txt | tee -a "$LOG"
echo "M7 emulator probe complete" | tee -a "$LOG"
