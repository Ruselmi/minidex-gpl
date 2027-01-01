#!/usr/bin/env python3
"""Build tests/fixtures/m4_services.apk from scratch.

The APK is a minimal Android 17 (SDK 37) app that exercises the host-backed
Android service stubs (PackageManager, ActivityManager, WindowManager/Display)
end to end:

  AndroidManifest.xml   binary AXML: package com.example.m4, versionCode 7,
                        versionName "1.2.3", minSdk 24 / targetSdk 37,
                        application label "M4 Services Demo", two activities
                        (the second one is the MAIN/LAUNCHER), a service and
                        a receiver
  classes.dex           javac --release 8 + D8 container v041

ServicesActivity reads package metadata through PackageManager
(getPackageInfo with both flag overloads, getApplicationInfo,
getApplicationLabel, getLaunchIntentForPackage, hasSystemFeature), catches
NameNotFoundException for an unknown package, then queries ActivityManager
(isLowRamDevice, getMemoryInfo, getRunningAppProcesses,
getDeviceConfigurationInfo) and the WindowManager display metrics
(getDefaultDisplay, Display.getMetrics/getRealMetrics/getWidth/getHeight/
getRealSize) and logs every value under the tag "M4".

Usage: python scripts/build_m4_services_apk.py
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
JAVA_SRC = ROOT / "tests" / "java_src" / "m4_services"
STUB_JAR = ROOT / "framework" / "android_stubs.jar"
OUT_APK = ROOT / "tests" / "fixtures" / "m4_services.apk"

PACKAGE = "com.example.m4"
VERSION_CODE = 7
VERSION_NAME = "1.2.3"
MIN_SDK = 24
TARGET_SDK = 37
APP_LABEL = "M4 Services Demo"
MAIN_ACTIVITY = ".ServicesActivity"
SECOND_ACTIVITY = ".SecondActivity"
SERVICE = ".SyncService"
RECEIVER = ".BootReceiver"

# Res_value data types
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
    """ResStringPool with UTF-8 strings (best practice for AXML)."""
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
    """Assembles a binary AXML document (UTF-8 string pool)."""

    def __init__(self):
        self.strings = []
        self.chunks = []

    def s(self, value):
        if value not in self.strings:
            self.strings.append(value)
        return self.strings.index(value)

    def start_namespace(self, prefix, uri):
        self.chunks.append(
            struct.pack("<HHIIIII", 0x0100, 16, 24, 1, NO_INDEX, self.s(prefix), self.s(uri))
        )

    def end_namespace(self, prefix, uri):
        self.chunks.append(
            struct.pack("<HHIIIII", 0x0101, 16, 24, 1, NO_INDEX, self.s(prefix), self.s(uri))
        )

    def start(self, name, attrs=()):
        """attrs: sequence of (ns_or_None, name, raw_or_None, data_type, data)."""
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
        chunk += struct.pack(
            "<IIHHHHHH",
            NO_INDEX,
            name_idx,
            20,
            20,
            len(attrs),
            0,
            0,
            0,
        )
        chunk += body
        self.chunks.append(bytes(chunk))

    def end(self, name):
        self.chunks.append(
            struct.pack("<HHIIIII", 0x0103, 16, 24, 1, NO_INDEX, NO_INDEX, self.s(name))
        )

    def bytes(self):
        pool = string_pool(self.strings)
        payload = pool + b"".join(self.chunks)
        total = 8 + len(payload)
        return struct.pack("<HHI", 0x0003, 8, total) + payload


def build_manifest():
    x = XmlBuilder()
    x.start(
        "manifest",
        [
            (None, "package", PACKAGE, TYPE_STRING, x.s(PACKAGE)),
            (None, "versionCode", None, TYPE_INT_DEC, VERSION_CODE),
            (None, "versionName", VERSION_NAME, TYPE_STRING, x.s(VERSION_NAME)),
        ],
    )
    x.start(
        "uses-sdk",
        [
            (None, "minSdkVersion", None, TYPE_INT_DEC, MIN_SDK),
            (None, "targetSdkVersion", None, TYPE_INT_DEC, TARGET_SDK),
        ],
    )
    x.end("uses-sdk")
    x.start(
        "application",
        [(None, "label", APP_LABEL, TYPE_STRING, x.s(APP_LABEL))],
    )
    # Launcher activity (listed first so PackageInfo.activities[0] is the
    # component getLaunchIntentForPackage points at).
    x.start(
        "activity",
        [
            (None, "name", MAIN_ACTIVITY, TYPE_STRING, x.s(MAIN_ACTIVITY)),
            (None, "exported", None, TYPE_INT_BOOLEAN, 1),
        ],
    )
    x.start("intent-filter")
    main_action = "android.intent.action.MAIN"
    x.start("action", [(None, "name", main_action, TYPE_STRING, x.s(main_action))])
    x.end("action")
    launcher = "android.intent.category.LAUNCHER"
    x.start("category", [(None, "name", launcher, TYPE_STRING, x.s(launcher))])
    x.end("category")
    x.end("intent-filter")
    x.end("activity")
    x.start(
        "activity",
        [
            (None, "name", SECOND_ACTIVITY, TYPE_STRING, x.s(SECOND_ACTIVITY)),
            (None, "exported", None, TYPE_INT_BOOLEAN, 0),
        ],
    )
    x.end("activity")
    x.start(
        "service",
        [
            (None, "name", SERVICE, TYPE_STRING, x.s(SERVICE)),
            (None, "exported", None, TYPE_INT_BOOLEAN, 0),
        ],
    )
    x.end("service")
    x.start(
        "receiver",
        [
            (None, "name", RECEIVER, TYPE_STRING, x.s(RECEIVER)),
            (None, "exported", None, TYPE_INT_BOOLEAN, 1),
        ],
    )
    x.end("receiver")
    x.end("application")
    x.end("manifest")
    return x.bytes()


# ---------------------------------------------------------------------------
# classes.dex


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
        [
            javac,
            "--release",
            "8",
            "-cp",
            str(STUB_JAR),
            "-d",
            str(classes),
            *[str(s) for s in sources],
        ],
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
    with tempfile.TemporaryDirectory(prefix="minidex-m4-services-") as tmp:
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
