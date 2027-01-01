#!/usr/bin/env python3
"""Build tests/fixtures/install_demo.apk, a minimal unsigned installable APK.

The fixture is deliberately tiny so it can be signed with apksigner and
installed on a real Android emulator (API 35):

  AndroidManifest.xml   binary AXML, package install.demo
                        minSdkVersion 24, targetSdkVersion 35
  classes.dex           javac --release 8 + D8 (--min-api 24)

MainActivity creates a TextView, calls setContentView and logs
`I/InstallDemo: ready package=install.demo`.

The APK is unsigned; sign it before installing:

  keytool -genkeypair -keystore install-debug.jks -storepass android \\
      -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 \\
      -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
  zipalign -f 4 install_demo.apk install_demo-aligned.apk
  apksigner sign --ks install-debug.jks --ks-pass pass:android \\
      --key-pass pass:android --out install_demo-signed.apk \\
      install_demo-aligned.apk
  adb install -r install_demo-signed.apk

Usage: python scripts/build_install_apk.py
"""

import os
import shutil
import struct
import subprocess
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STUB_JAR = ROOT / "framework" / "android_stubs.jar"
OUT_APK = ROOT / "tests" / "fixtures" / "install_demo.apk"

PACKAGE = "install.demo"
ACTIVITY = "install.demo.MainActivity"
APP_LABEL = "Install Demo"
MIN_SDK = 24
TARGET_SDK = 35
ANDROID_NS = "http://schemas.android.com/apk/res/android"

# android:* attribute resource IDs (AOSP public.xml).
ATTR_IDS = [
    ("versionCode", 0x0101021B),
    ("versionName", 0x0101021C),
    ("minSdkVersion", 0x0101020C),
    ("targetSdkVersion", 0x01010270),
    ("label", 0x01010001),
    ("name", 0x01010003),
    ("exported", 0x01010010),
]

TYPE_STRING = 0x03
TYPE_INT_DEC = 0x10
TYPE_INT_BOOLEAN = 0x12

NO_INDEX = 0xFFFFFFFF
UTF8_FLAG = 0x100

JAVA_SOURCE = """\
package install.demo;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

public class MainActivity extends Activity {
    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        TextView label = new TextView(this);
        label.setText("Install Demo");
        setContentView(label);
        Log.i("InstallDemo", "ready package=install.demo");
    }
}
"""


def u32(v):
    return struct.pack("<I", v)


def len8(n):
    if n < 0x80:
        return bytes([n])
    return bytes([0x80 | (n >> 8), n & 0xFF])


def string_pool(strings):
    """ResStringPool with UTF-8 strings."""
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
    """Assembles a binary AXML document (UTF-8 string pool, resource map)."""

    def __init__(self, attr_ids=()):
        self.strings = []
        self.attr_ids = []
        for name, rid in attr_ids:
            self.attr_ids.append(rid)
            self.s(name)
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
        chunk += struct.pack("<IIHHHHHH", NO_INDEX, name_idx, 20, 20, len(attrs), 0, 0, 0)
        chunk += body
        self.chunks.append(bytes(chunk))

    def end(self, name):
        self.chunks.append(
            struct.pack("<HHIIIII", 0x0103, 16, 24, 1, NO_INDEX, NO_INDEX, self.s(name))
        )

    def bytes(self):
        pool = string_pool(self.strings)
        parts = [pool]
        if self.attr_ids:
            ids = b"".join(u32(rid) for rid in self.attr_ids)
            parts.append(struct.pack("<HHI", 0x0180, 8, 8 + len(ids)) + ids)
        parts.extend(self.chunks)
        payload = b"".join(parts)
        return struct.pack("<HHI", 0x0003, 8, 8 + len(payload)) + payload


def build_manifest():
    x = XmlBuilder(ATTR_IDS)
    x.start_namespace("android", ANDROID_NS)
    x.start(
        "manifest",
        [
            (None, "package", PACKAGE, TYPE_STRING, x.s(PACKAGE)),
            (ANDROID_NS, "versionCode", None, TYPE_INT_DEC, 1),
            (ANDROID_NS, "versionName", "1.0", TYPE_STRING, x.s("1.0")),
        ],
    )
    x.start(
        "uses-sdk",
        [
            (ANDROID_NS, "minSdkVersion", None, TYPE_INT_DEC, MIN_SDK),
            (ANDROID_NS, "targetSdkVersion", None, TYPE_INT_DEC, TARGET_SDK),
        ],
    )
    x.end("uses-sdk")
    x.start(
        "application",
        [(ANDROID_NS, "label", APP_LABEL, TYPE_STRING, x.s(APP_LABEL))],
    )
    x.start(
        "activity",
        [
            (ANDROID_NS, "name", ACTIVITY, TYPE_STRING, x.s(ACTIVITY)),
            (ANDROID_NS, "exported", None, TYPE_INT_BOOLEAN, 1),
        ],
    )
    x.start("intent-filter")
    main_action = "android.intent.action.MAIN"
    x.start("action", [(ANDROID_NS, "name", main_action, TYPE_STRING, x.s(main_action))])
    x.end("action")
    launcher = "android.intent.category.LAUNCHER"
    x.start("category", [(ANDROID_NS, "name", launcher, TYPE_STRING, x.s(launcher))])
    x.end("category")
    x.end("intent-filter")
    x.end("activity")
    x.end("application")
    x.end("manifest")
    x.end_namespace("android", ANDROID_NS)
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

    src = work / "src" / "install" / "demo" / "MainActivity.java"
    src.parent.mkdir(parents=True)
    src.write_text(JAVA_SOURCE)
    classes = work / "classes"
    dex_out = work / "dex"
    classes.mkdir()
    dex_out.mkdir()

    subprocess.run(
        [
            javac,
            "--release",
            "8",
            "-cp",
            str(STUB_JAR),
            "-d",
            str(classes),
            str(src),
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
            str(MIN_SDK),
            "--lib",
            str(STUB_JAR),
            "--output",
            str(dex_out),
            *[str(c) for c in class_files],
        ],
        check=True,
    )
    dex = (dex_out / "classes.dex").read_bytes()
    if not dex.startswith(b"dex\n"):
        raise SystemExit("D8 did not produce a dex file")
    return dex


def main():
    with tempfile.TemporaryDirectory(prefix="minidex-install-") as tmp:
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
