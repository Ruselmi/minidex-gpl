#!/usr/bin/env python3
"""Differential test harness: build DEX fixtures from Java and diff JVM vs minidex runtime.

Each case is one Java file with a `main` method in tests/java_src/difftest/:

    <Case>.java   -> compiled with javac --release 8, run on the JVM to record
                     tests/java_src/difftest/<Case>.expected, assembled to DEX with
                     D8 as tests/fixtures/difftest_<case>.dex.

Usage:
    python scripts/difftest.py                # build every case, then diff
    python scripts/difftest.py --build-only   # rebuild fixtures and expected outputs
    python scripts/difftest.py --check-only   # only diff (needs existing fixtures)
    python scripts/difftest.py Arith Switch   # restrict to named cases

Requires javac/java on PATH and D8 at build-tools/android-37.0/lib/d8.jar
(override with D8_JAR). Runtime output is obtained from target/debug/dexrun[.exe]
(override with DEXRUN); the framework stub dex is loaded first for every case.
"""

import argparse
import os
import shutil
import subprocess
import sys
import tempfile

RUNTIME = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC_DIR = os.path.join(RUNTIME, "tests", "java_src", "difftest")
FIXTURE_DIR = os.path.join(RUNTIME, "tests", "fixtures")
BUILD_DIR = os.path.join(RUNTIME, "build", "difftest")
STUB_DEX = os.path.join(RUNTIME, "framework", "android_stubs.dex")
DEFAULT_D8 = os.path.join(
    os.path.expanduser("~"), ".capy", "work", "build-tools", "android-37.0", "lib", "d8.jar"
)
D8_JAR = os.environ.get("D8_JAR", DEFAULT_D8)


def exe(name):
    return name + ".exe" if os.name == "nt" else name


def dexrun_path():
    if os.environ.get("DEXRUN"):
        return os.environ["DEXRUN"]
    roots = [os.path.join(RUNTIME, "target")]
    if os.environ.get("CARGO_TARGET_DIR"):
        roots.insert(0, os.environ["CARGO_TARGET_DIR"])
    for root in roots:
        for profile in ("debug", "release"):
            for name in ("dexrun", "dexrun.exe"):
                p = os.path.join(root, profile, name)
                if os.path.isfile(p):
                    return p
    return os.path.join(roots[0], "debug", exe("dexrun"))


def cases(selected):
    names = sorted(
        f[:-5] for f in os.listdir(SRC_DIR) if f.endswith(".java")
    )
    if selected:
        wanted = set(selected)
        missing = wanted - set(names)
        if missing:
            sys.exit(f"unknown case(s): {', '.join(sorted(missing))}")
        names = [n for n in names if n in wanted]
    return names


def run(cmd, cwd=None, capture=True):
    return subprocess.run(
        cmd, cwd=cwd, capture_output=capture, text=True, encoding="utf-8", errors="replace"
    )


def build_case(name):
    src = os.path.join(SRC_DIR, name + ".java")
    work = os.path.join(BUILD_DIR, name)
    classes = os.path.join(work, "classes")
    dexdir = os.path.join(work, "dex")
    if os.path.isdir(work):
        shutil.rmtree(work)
    os.makedirs(classes)
    os.makedirs(dexdir)

    javac = run(["javac", "--release", "8", "-encoding", "UTF-8", "-d", classes, src])
    if javac.returncode != 0:
        return False, f"javac failed:\n{javac.stderr}"

    jvm = run(["java", "-cp", classes, name])
    if jvm.returncode != 0:
        return False, f"JVM run failed ({jvm.returncode}):\n{jvm.stderr}"
    expected = jvm.stdout.replace("\r\n", "\n")
    with open(os.path.join(SRC_DIR, name + ".expected"), "w", encoding="utf-8", newline="\n") as f:
        f.write(expected)

    jar = os.path.join(work, "fixture.jar")
    jarred = run(["jar", "cf", jar, "-C", classes, "."])
    if jarred.returncode != 0:
        return False, f"jar failed:\n{jarred.stderr}"

    d8 = run([
        "java",
        "-Dcom.android.tools.r8.dexContainerExperiment=true",
        "-cp", D8_JAR,
        "com.android.tools.r8.D8",
        "--min-api", "37",
        "--output", dexdir,
        jar,
    ])
    if d8.returncode != 0:
        return False, f"D8 failed:\n{d8.stderr}\n{d8.stdout}"

    produced = os.path.join(dexdir, "classes.dex")
    if not os.path.isfile(produced):
        return False, f"D8 produced no classes.dex in {dexdir}: {os.listdir(dexdir)}"
    fixture = os.path.join(FIXTURE_DIR, f"difftest_{name.lower()}.dex")
    shutil.copyfile(produced, fixture)
    return True, f"built {os.path.relpath(fixture, RUNTIME)}"


def run_vm(name, timeout=60):
    fixture = os.path.join(FIXTURE_DIR, f"difftest_{name.lower()}.dex")
    if not os.path.isfile(fixture):
        return None, f"missing fixture {fixture}"
    args = [dexrun_path(), fixture]
    if os.path.isfile(STUB_DEX):
        args.insert(1, STUB_DEX)
    args.append("L" + name + ";")
    try:
        proc = subprocess.run(
            args,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        return None, f"TIMEOUT after {timeout}s"
    if proc.returncode != 0:
        return None, f"exit {proc.returncode}: {proc.stderr.strip()[:400]}"
    return proc.stdout.replace("\r\n", "\n"), None


def first_diff(expected, actual):
    el = expected.splitlines()
    al = actual.splitlines()
    for idx in range(max(len(el), len(al))):
        e = el[idx] if idx < len(el) else "<missing>"
        a = al[idx] if idx < len(al) else "<missing>"
        if e != a:
            return f"line {idx + 1}: jvm={e!r} vm={a!r}"
    return "no difference"


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("cases", nargs="*", help="case names (default: all)")
    ap.add_argument("--build-only", action="store_true")
    ap.add_argument("--check-only", action="store_true")
    ap.add_argument("--timeout", type=int, default=60)
    args = ap.parse_args()

    names = cases(args.cases)
    if not names:
        sys.exit(f"no cases in {SRC_DIR}")

    failures = []
    if not args.check_only:
        for name in names:
            ok, msg = build_case(name)
            print(f"build {name}: {msg}")
            if not ok:
                failures.append(name)
        if failures:
            print(f"\nBUILD FAILURES: {' '.join(failures)}")
            if args.build_only:
                return 1

    if args.build_only:
        return 0

    print("\n== differential results ==")
    diverged = []
    for name in names:
        if name in failures:
            continue
        exp_path = os.path.join(SRC_DIR, name + ".expected")
        if not os.path.isfile(exp_path):
            print(f"{name}: SKIP (no expected output)")
            continue
        with open(exp_path, encoding="utf-8") as f:
            expected = f.read().replace("\r\n", "\n")
        actual, err = run_vm(name, timeout=args.timeout)
        if err is not None:
            print(f"{name}: VM-ERROR {err}")
            diverged.append(name)
            continue
        if actual == expected:
            print(f"{name}: PASS ({len(expected.splitlines())} lines)")
        else:
            print(f"{name}: DIVERGE {first_diff(expected, actual)}")
            diverged.append(name)

    if diverged:
        print(f"\ndivergent cases: {', '.join(diverged)}")
        return 1
    print(f"\nall {len(names)} cases match the JVM")
    return 0


if __name__ == "__main__":
    sys.exit(main())
