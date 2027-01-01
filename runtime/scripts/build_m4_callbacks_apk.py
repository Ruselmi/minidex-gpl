#!/usr/bin/env python3
"""Build tests/fixtures/m4_callbacks.apk from scratch.

The APK is a minimal Android 17 (SDK 37) app that exercises the
measure/layout callback flow:

  AndroidManifest.xml   binary AXML: package com.example.m4callbacks,
                        launcher activity .CallbacksActivity
  classes.dex           javac --release 8 + D8 container v041
  MyBox extends View      overrides onMeasure (setMeasuredDimension(40, 30))
                          and onLayout (logs its layout rectangle)
  MyFrame extends FrameLayout
                          overrides onLayout to place its children at custom
                          coordinates (12,20), then 4px apart
  CallbacksActivity       builds MyFrame(MyBox, TextView("Hi")) as contentView

Usage: python scripts/build_m4_callbacks_apk.py
"""

import os
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
JAVA_SRC = ROOT / "tests" / "java_src" / "m4_callbacks"
STUB_JAR = ROOT / "framework" / "android_stubs.jar"
OUT_APK = ROOT / "tests" / "fixtures" / "m4_callbacks.apk"

PACKAGE = "com.example.m4callbacks"
PACKAGE_NAME = "M4 Callbacks Demo"
MIN_SDK = 24
TARGET_SDK = 37
MAIN_ACTIVITY = ".CallbacksActivity"

TYPE_STRING = 0x03
TYPE_INT_DEC = 0x10
TYPE_INT_BOOLEAN = 0x12

NO_INDEX = 0xFFFFFFFF
UTF8_FLAG = 0x100


def u32(v):
    return struct.pack("<I", v)


def len8(n):
    if n < 0x80:
        return bytes([n])
    return bytes([0x80 | (n >> 8), n & 0xFF])


def string_pool(strings):
    offsets = []
    data = bytearray()
    for s in strings:
        offsets.append(len(data))
        raw = s.encode("utf-8")
        utf16_len = len(s.encode("utf-16-le")) // 2
        data += len8(utf16_len)
        data += len8(len(raw))
        data += raw + b"\0"
    while len(data) % 4:
        data += b"\0"
    count = len(strings)
    header_size = 28
    strings_start = header_size + 4 * count
    size = strings_start + len(data)
    out = bytearray()
    out += struct.pack("<HHI", 0x0001, header_size, size)
    out += struct.pack("<IIIII", count, 0, UTF8_FLAG, strings_start, 0)
    for off in offsets:
        out += u32(off)
    out += data
    return bytes(out)


class XmlBuilder:
    def __init__(self):
        self.strings = []
        self.chunks = []

    def s(self, value):
        if value not in self.strings:
            self.strings.append(value)
        return self.strings.index(value)

    def start(self, name, attrs=()):
        name_idx = self.s(name)
        body = bytearray()
        for ns, aname, raw, dtype, data in attrs:
            ns_idx = NO_INDEX if ns is None else self.s(ns)
            raw_idx = NO_INDEX if raw is None else self.s(raw)
            body += struct.pack("<III", ns_idx, self.s(aname), raw_idx)
            body += struct.pack("<HBBI", 8, 0, dtype, data & 0xFFFFFFFF)
        size = 16 + 20 + len(body)
        chunk = bytearray()
        chunk += struct.pack("<HHIII", 0x0102, 16, size, 1, NO_INDEX)
        chunk += struct.pack("<IIHHHHHH", NO_INDEX, name_idx, 20, 20, len(attrs), 0, 0, 0)
        chunk += body
        self.chunks.append(bytes(chunk))

    def end(self, name):
        self.chunks.append(
            struct.pack("<HHIIIII", 0x0103, 16, 24, 1, NO_INDEX, NO_INDEX, self.s(name))
        )

    def bytes(self):
        pool = string_pool(self.strings)
        payload = pool + b"".join(self.chunks)
        return struct.pack("<HHI", 0x0003, 8, 8 + len(payload)) + payload


def build_manifest():
    x = XmlBuilder()
    x.start("manifest", [(None, "package", PACKAGE, TYPE_STRING, x.s(PACKAGE))])
    x.start(
        "uses-sdk",
        [
            (None, "minSdkVersion", None, TYPE_INT_DEC, MIN_SDK),
            (None, "targetSdkVersion", None, TYPE_INT_DEC, TARGET_SDK),
        ],
    )
    x.end("uses-sdk")
    x.start("application", [(None, "label", PACKAGE_NAME, TYPE_STRING, x.s(PACKAGE_NAME))])
    x.start(
        "activity",
        [
            (None, "name", MAIN_ACTIVITY, TYPE_STRING, x.s(MAIN_ACTIVITY)),
            (None, "exported", None, TYPE_INT_BOOLEAN, 1),
        ],
    )
    x.start("intent-filter")
    action = "android.intent.action.MAIN"
    x.start("action", [(None, "name", action, TYPE_STRING, x.s(action))])
    x.end("action")
    category = "android.intent.category.LAUNCHER"
    x.start("category", [(None, "name", category, TYPE_STRING, x.s(category))])
    x.end("category")
    x.end("intent-filter")
    x.end("activity")
    x.end("application")
    x.end("manifest")
    return x.bytes()


def find_d8_jar():
    env = os.environ.get("D8_JAR")
    if env and Path(env).is_file():
        return Path(env)
    roots = []
    for var in ("ANDROID_HOME", "ANDROID_SDK_ROOT"):
        v = os.environ.get(var)
        if v:
            roots.append(Path(v) / "build-tools")
    roots.append(Path.home() / ".capy" / "work" / "build-tools")
    candidates = []
    for root in roots:
        if root.is_dir():
            candidates.extend(root.glob("*/lib/d8.jar"))
    if not candidates:
        raise SystemExit("d8.jar not found; set D8_JAR to its path")
    candidates.sort(key=lambda p: p.parent.parent.name)
    return candidates[-1]


def build_dex(work):
    javac = shutil.which("javac")
    java = shutil.which("java")
    if not javac or not java:
        raise SystemExit("javac/java not found on PATH")
    if not STUB_JAR.is_file():
        raise SystemExit(f"missing stub jar: {STUB_JAR}")

    classes = work / "classes"
    dex_out = work / "dex"
    classes.mkdir()
    dex_out.mkdir()
    sources = sorted(JAVA_SRC.rglob("*.java"))
    if not sources:
        raise SystemExit(f"no Java sources under {JAVA_SRC}")

    subprocess.run(
        [javac, "--release", "8", "-cp", str(STUB_JAR), "-d", str(classes),
         *[str(s) for s in sources]],
        check=True,
    )

    d8_jar = find_d8_jar()
    class_files = sorted(classes.rglob("*.class"))
    subprocess.run(
        [
            java,
            "-Dcom.android.tools.r8.dexContainerExperiment=true",
            "-cp",
            str(d8_jar),
            "com.android.tools.r8.D8",
            "--min-api",
            "37",
            "--lib",
            str(STUB_JAR),
            "--output",
            str(dex_out),
            *[str(c) for c in class_files],
        ],
        check=True,
    )
    dex = (dex_out / "classes.dex").read_bytes()
    if not dex.startswith(b"dex\n041\0"):
        raise SystemExit("D8 did not produce a dex container v041 file")
    return dex


def main():
    with tempfile.TemporaryDirectory(prefix="minidex-m4-callbacks-") as tmp:
        work = Path(tmp)
        dex = build_dex(work)
        manifest = build_manifest()
        OUT_APK.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(OUT_APK, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("AndroidManifest.xml", manifest)
            z.writestr("classes.dex", dex)
    print(f"wrote {OUT_APK} ({OUT_APK.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
