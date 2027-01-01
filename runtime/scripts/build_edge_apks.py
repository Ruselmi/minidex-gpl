#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build edge-case APK fixtures for tests/android_edge.rs.

Compiles Java app classes with javac --release 8, dexes them with D8, and
packages them with a synthetic binary AXML AndroidManifest.xml.
"""

import os
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
RUNTIME = os.path.dirname(HERE)
FIXTURES = os.path.join(RUNTIME, "tests", "fixtures")
DEFAULT_D8_JAR = r"C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar"
STUBS_JAR = os.path.join(RUNTIME, "framework", "android_stubs.jar")


def u16(v):
    return struct.pack("<H", v)


def u32(v):
    return struct.pack("<I", v)


class ManifestBuilder:
    def __init__(self, package, label):
        self.package = package
        self.label = label
        self.strings = []
        self.body = b""

    def s(self, text):
        if text not in self.strings:
            self.strings.append(text)
        return self.strings.index(text)

    def _start(self, name, attrs):
        name_idx = self.s(name)
        encoded = []
        for aname, kind, val in attrs:
            encoded.append((self.s(aname), kind, val))
        size = 16 + 20 + 20 * len(encoded)
        out = bytearray()
        out += u16(0x0102)
        out += u16(16)
        out += u32(size)
        out += u32(0)
        out += u32(0xFFFFFFFF)
        out += u32(0xFFFFFFFF)
        out += u32(name_idx)
        out += u16(20)
        out += u16(20)
        out += u16(len(encoded))
        out += u16(0)
        out += u16(0)
        out += u16(0)
        for aname_idx, kind, val in encoded:
            out += u32(0xFFFFFFFF)
            out += u32(aname_idx)
            if kind == "s":
                vidx = self.s(val)
                out += u32(vidx)
                out += u16(8)
                out += bytes([0, 0x03])
                out += u32(vidx)
            elif kind == "i":
                out += u32(0xFFFFFFFF)
                out += u16(8)
                out += bytes([0, 0x10])
                out += u32(val)
            elif kind == "b":
                out += u32(0xFFFFFFFF)
                out += u16(8)
                out += bytes([0, 0x12])
                out += u32(1 if val else 0)
            else:
                raise ValueError(kind)
        self.body += bytes(out)

    def _end(self, name):
        out = bytearray()
        out += u16(0x0103)
        out += u16(16)
        out += u32(24)
        out += u32(0)
        out += u32(0xFFFFFFFF)
        out += u32(0xFFFFFFFF)
        out += u32(self.s(name))
        self.body += bytes(out)

    def manifest(self, version_code=1, version_name="1.0", min_sdk=37, target_sdk=37):
        self._start(
            "manifest",
            [
                ("package", "s", self.package),
                ("versionCode", "i", version_code),
                ("versionName", "s", version_name),
            ],
        )
        self._start(
            "uses-sdk",
            [("minSdkVersion", "i", min_sdk), ("targetSdkVersion", "i", target_sdk)],
        )
        self._end("uses-sdk")
        self._start("application", [("label", "s", self.label)])

    def activity(self, name, launcher):
        self._start("activity", [("name", "s", name), ("exported", "b", True)])
        if launcher:
            self._start("intent-filter", [])
            self._start(
                "action", [("name", "s", "android.intent.action.MAIN")]
            )
            self._end("action")
            self._start(
                "category", [("name", "s", "android.intent.category.LAUNCHER")]
            )
            self._end("category")
            self._end("intent-filter")
        self._end("activity")

    def finish(self):
        self._end("application")
        self._end("manifest")
        pool = self._string_pool()
        header = u16(0x0003) + u16(8) + u32(0)
        blob = header + pool + self.body
        blob = blob[:4] + u32(len(blob)) + blob[8:]
        return blob

    def _string_pool(self):
        data = bytearray()
        offsets = []
        for text in self.strings:
            offsets.append(len(data))
            units = text.encode("utf-16-le")
            data += u16(len(text))
            data += units
            data += u16(0)
        while len(data) % 4 != 0:
            data += b"\0"
        count = len(self.strings)
        strings_start = 28 + 4 * count
        size = strings_start + len(data)
        out = bytearray()
        out += u16(0x0001)
        out += u16(28)
        out += u32(size)
        out += u32(count)
        out += u32(0)
        out += u32(0)
        out += u32(strings_start)
        out += u32(0)
        for o in offsets:
            out += u32(o)
        out += data
        return bytes(out)


def run(cmd, **kw):
    print("+", " ".join(cmd))
    subprocess.run(cmd, check=True, **kw)


def compile_java(work, name, sources):
    src_dir = os.path.join(work, name + "_src")
    cls_dir = os.path.join(work, name + "_cls")
    for rel, text in sources.items():
        path = os.path.join(src_dir, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
    os.makedirs(cls_dir, exist_ok=True)
    files = [os.path.join(src_dir, rel) for rel in sources]
    run(["javac", "--release", "8", "-cp", STUBS_JAR, "-d", cls_dir] + files)
    return cls_dir


def jar_classes(work, name, cls_dir, include=None):
    jar_path = os.path.join(work, name + ".jar")
    entries = []
    for root, _dirs, files in os.walk(cls_dir):
        for fn in sorted(files):
            if not fn.endswith(".class"):
                continue
            full = os.path.join(root, fn)
            rel = os.path.relpath(full, cls_dir).replace(os.sep, "/")
            if include is not None and not include(rel):
                continue
            entries.append(rel)
    with zipfile.ZipFile(jar_path, "w", zipfile.ZIP_STORED) as z:
        for rel in sorted(entries):
            z.write(os.path.join(cls_dir, rel), rel)
    return jar_path


def dex(work, name, jars, d8_jar):
    out_dir = os.path.join(work, name + "_dex")
    os.makedirs(out_dir, exist_ok=True)
    out_dex = []
    for i, jar in enumerate(jars):
        sub = out_dir if len(jars) == 1 else os.path.join(out_dir, f"part{i}")
        os.makedirs(sub, exist_ok=True)
        run(
            [
                "java",
                "-Dcom.android.tools.r8.dexContainerExperiment=true",
                "-cp",
                d8_jar,
                "com.android.tools.r8.D8",
                "--min-api",
                "37",
                "--output",
                sub,
                jar,
            ]
        )
        # D8 emits classes.dex (or classes2.dex if it sees existing output).
        dexes = sorted(f for f in os.listdir(sub) if f.endswith(".dex"))
        if not dexes:
            raise RuntimeError(f"D8 produced no dex for {jar}")
        out_dex.append(os.path.join(sub, dexes[0]))
    return out_dex


def write_apk(path, manifest, dex_files):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("AndroidManifest.xml", manifest)
        for i, dex_path in enumerate(dex_files):
            entry = "classes.dex" if i == 0 else f"classes{i + 1}.dex"
            z.write(dex_path, entry)


def build(work, name, manifest, sources, d8_jar, split=None):
    cls_dir = compile_java(work, name, sources)
    if split is None:
        jars = [jar_classes(work, name, cls_dir)]
    else:
        jars = [
            jar_classes(work, f"{name}_{i}", cls_dir, include=pred)
            for i, (_part, pred) in enumerate(split)
        ]
    dex_files = dex(work, name, jars, d8_jar)
    out = os.path.join(FIXTURES, name + ".apk")
    write_apk(out, manifest, dex_files)
    print("wrote", out)
    return out


THROW_SRC = """package com.example.edgethrow;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

public class MainActivity extends Activity {
    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Log.i("EdgeThrow", "onCreate");
        throw new IllegalArgumentException("boom");
    }
}
"""

NOLAUNCHER_SRC = """package com.example.nolauncher;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

public class HiddenActivity extends Activity {
    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Log.i("NoLauncher", "should not run");
    }
}
"""

MULTIDEX_HELPER_SRC = """package com.example.multidex;

public class EdgeHelper {
    public static String message() {
        return "helper-ok";
    }
}
"""

MULTIDEX_MAIN_SRC = """package com.example.multidex;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

public class MainActivity extends Activity {
    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Log.i("MultiDex", EdgeHelper.message());
    }
}
"""

STATE_SRC = """package com.example.edgestate;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

public class MainActivity extends Activity {
    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        Log.i("EdgeState", "saved-null=" + (savedInstanceState == null));
        savedInstanceState.putString("key", "value");
        Log.i("EdgeState", "roundtrip=" + savedInstanceState.getString("key"));
    }

    @Override
    public void onSaveInstanceState(Bundle outState) {
        super.onSaveInstanceState(outState);
        outState.putString("saved", "state");
        Log.i("EdgeState", "onSaveInstanceState");
    }
}
"""


def main():
    d8_jar = os.environ.get("D8_JAR", DEFAULT_D8_JAR)
    if not os.path.isfile(d8_jar):
        sys.exit(f"D8 jar not found: {d8_jar} (set D8_JAR)")
    os.makedirs(FIXTURES, exist_ok=True)
    work = tempfile.mkdtemp(prefix="edge_apks_")
    try:
        mb = ManifestBuilder("com.example.edgethrow", "EdgeThrow")
        mb.manifest()
        mb.activity(".MainActivity", True)
        build(
            work,
            "edge_throw",
            mb.finish(),
            {"com/example/edgethrow/MainActivity.java": THROW_SRC},
            d8_jar,
        )

        mb = ManifestBuilder("com.example.nolauncher", "NoLauncher")
        mb.manifest()
        mb.activity(".HiddenActivity", False)
        build(
            work,
            "edge_nolauncher",
            mb.finish(),
            {"com/example/nolauncher/HiddenActivity.java": NOLAUNCHER_SRC},
            d8_jar,
        )

        mb = ManifestBuilder("com.example.multidex", "MultiDex")
        mb.manifest()
        mb.activity(".MainActivity", True)
        build(
            work,
            "edge_multidex",
            mb.finish(),
            {
                "com/example/multidex/MainActivity.java": MULTIDEX_MAIN_SRC,
                "com/example/multidex/EdgeHelper.java": MULTIDEX_HELPER_SRC,
            },
            d8_jar,
            split=[
                (None, lambda rel: "MainActivity" in rel),
                (None, lambda rel: "EdgeHelper" in rel),
            ],
        )

        mb = ManifestBuilder("com.example.edgestate", "EdgeState")
        mb.manifest()
        mb.activity(".MainActivity", True)
        build(
            work,
            "edge_state",
            mb.finish(),
            {"com/example/edgestate/MainActivity.java": STATE_SRC},
            d8_jar,
        )
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
