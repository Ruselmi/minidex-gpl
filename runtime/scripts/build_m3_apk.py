#!/usr/bin/env python3
"""Build tests/fixtures/m3.apk from scratch.

The APK is a minimal Android 17 (SDK 37) app exercising the M3 runtime
surface end to end:

  AndroidManifest.xml            binary AXML (package com.example.m3)
  classes.dex                    javac --release 8 + D8 container v041
  resources.arsc                 minimal ResTable (string/layout/id types)
  res/layout/activity_main.xml   binary AXML layout (TextView/Button/EditText)

MainActivity calls setContentView(0x7f020000), reads strings from
resources.arsc via Resources.getString, uses Handler/Looper.post, a lambda,
reflection (Class.forName/getMethod/invoke), Thread start/join, Bundle
putInt/getInt, try/catch and String.format, then updates a TextView and logs.

Usage: python scripts/build_m3_apk.py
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
JAVA_SRC = ROOT / "tests" / "java_src" / "m3"
STUB_JAR = ROOT / "framework" / "android_stubs.jar"
OUT_APK = ROOT / "tests" / "fixtures" / "m3.apk"

PACKAGE = "com.example.m3"
ACTIVITY = ".MainActivity"
APP_LABEL = "M3 Demo"
TEXT_HELLO = "M3 Initial"
TEXT_BUTTON = "Run"
HINT_INPUT = "Type here"
LAYOUT_PATH = "res/layout/activity_main.xml"

RES_STRING_GREETING = 0x7F010000
RES_STRING_HINT = 0x7F010001
RES_LAYOUT_MAIN = 0x7F020000
RES_ID_ROOT = 0x7F030000
RES_ID_LABEL = 0x7F030001
RES_ID_BUTTON = 0x7F030002
RES_ID_INPUT = 0x7F030003

# Res_value data types
TYPE_REFERENCE = 0x01
TYPE_STRING = 0x03
TYPE_INT_DEC = 0x10
TYPE_INT_BOOLEAN = 0x12

NO_INDEX = 0xFFFFFFFF
UTF8_FLAG = 0x100


def u16(v):
    return struct.pack("<H", v)


def u32(v):
    return struct.pack("<I", v)


def len8(n):
    if n < 0x80:
        return bytes([n])
    return bytes([0x80 | (n >> 8), n & 0xFF])


def string_pool(strings):
    """ResStringPool with UTF-8 strings (best practice for AXML/ARSC)."""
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
        self.resource_map = []

    def s(self, value):
        if value not in self.strings:
            self.strings.append(value)
        return self.strings.index(value)

    def add_resource_map(self, mapping):
        # mapping: list of (attr_name_string, resource_id); attr strings must
        # be inserted first so that their pool indices match the map order.
        for name, _ in mapping:
            self.s(name)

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
        parts = [pool]
        if self.resource_map:
            ids = b"".join(u32(rid) for rid in self.resource_map)
            parts.append(struct.pack("<HHI", 0x0180, 8, 8 + len(ids)) + ids)
        parts.extend(self.chunks)
        payload = b"".join(parts)
        total = 8 + len(payload)
        return struct.pack("<HHI", 0x0003, 8, total) + payload


def build_manifest():
    x = XmlBuilder()
    x.start(
        "manifest",
        [
            (None, "package", PACKAGE, TYPE_STRING, x.s(PACKAGE)),
            (None, "versionCode", None, TYPE_INT_DEC, 1),
        ],
    )
    x.start(
        "uses-sdk",
        [
            (None, "minSdkVersion", None, TYPE_INT_DEC, 37),
            (None, "targetSdkVersion", None, TYPE_INT_DEC, 37),
        ],
    )
    x.end("uses-sdk")
    x.start(
        "application",
        [(None, "label", APP_LABEL, TYPE_STRING, x.s(APP_LABEL))],
    )
    x.start(
        "activity",
        [
            (None, "name", ACTIVITY, TYPE_STRING, x.s(ACTIVITY)),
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
    x.end("application")
    x.end("manifest")
    return x.bytes()


def build_layout():
    x = XmlBuilder()
    x.add_resource_map(
        [
            ("id", 0x010100D0),
            ("orientation", 0x010100C4),
            ("text", 0x0101014F),
            ("hint", 0x01010150),
        ]
    )
    x.resource_map = [0x010100D0, 0x010100C4, 0x0101014F, 0x01010150]
    ns = "http://schemas.android.com/apk/res/android"
    x.start_namespace("android", ns)

    x.start(
        "LinearLayout",
        [
            (ns, "id", None, TYPE_REFERENCE, RES_ID_ROOT),
            (ns, "orientation", None, TYPE_INT_DEC, 1),
        ],
    )
    x.start(
        "TextView",
        [
            (ns, "id", None, TYPE_REFERENCE, RES_ID_LABEL),
            (ns, "text", TEXT_HELLO, TYPE_STRING, x.s(TEXT_HELLO)),
        ],
    )
    x.end("TextView")
    x.start(
        "Button",
        [
            (ns, "id", None, TYPE_REFERENCE, RES_ID_BUTTON),
            (ns, "text", TEXT_BUTTON, TYPE_STRING, x.s(TEXT_BUTTON)),
        ],
    )
    x.end("Button")
    x.start(
        "EditText",
        [
            (ns, "id", None, TYPE_REFERENCE, RES_ID_INPUT),
            (ns, "hint", HINT_INPUT, TYPE_STRING, x.s(HINT_INPUT)),
        ],
    )
    x.end("EditText")
    x.end("LinearLayout")
    x.end_namespace("android", ns)
    return x.bytes()


# ---------------------------------------------------------------------------
# resources.arsc


def res_entry(key_idx, dtype, data):
    return struct.pack("<HHI", 8, 0, key_idx) + struct.pack("<HBBI", 8, 0, dtype, data)


def type_spec(type_id, entry_count):
    size = 16 + 4 * entry_count
    out = struct.pack("<HHI", 0x0202, 16, size)
    out += struct.pack("<BBHI", type_id, 0, 0, entry_count)
    out += b"\0\0\0\0" * entry_count
    return out


def type_chunk(type_id, entries):
    """entries: list of (key_idx, dtype, data) or None for a hole."""
    entry_count = len(entries)
    config = struct.pack("<I", 48) + b"\0" * 44
    header_size = 20 + len(config)
    offsets = []
    data = bytearray()
    for entry in entries:
        if entry is None:
            offsets.append(NO_INDEX)
        else:
            offsets.append(len(data))
            data += res_entry(*entry)
    entries_start = header_size + 4 * entry_count
    size = entries_start + len(data)
    out = struct.pack("<HHI", 0x0201, header_size, size)
    out += struct.pack("<BBHII", type_id, 0, 0, entry_count, entries_start)
    out += config
    for off in offsets:
        out += u32(off)
    out += data
    return bytes(out)


def build_arsc():
    # Global value string pool: referenced by TYPE_STRING Res_values.
    global_strings = ["Hello from res", HINT_INPUT, LAYOUT_PATH]
    global_pool = string_pool(global_strings)

    type_strings = ["string", "layout", "id"]
    key_strings = [
        "greeting",
        "hint",
        "activity_main",
        "root",
        "label",
        "button",
        "input",
    ]
    type_pool = string_pool(type_strings)
    key_pool = string_pool(key_strings)

    # Type 1 = string: 0x7f010000 -> "Hello from res", 0x7f010001 -> hint
    # Type 2 = layout: 0x7f020000 -> "res/layout/activity_main.xml"
    # Type 3 = id:     0x7f030000..3 -> root/label/button/input ids
    body = bytearray()
    body += type_pool
    body += key_pool
    body += type_spec(1, 2)
    body += type_chunk(1, [(0, TYPE_STRING, 0), (1, TYPE_STRING, 1)])
    body += type_spec(2, 1)
    body += type_chunk(2, [(2, TYPE_STRING, 2)])
    body += type_spec(3, 4)
    body += type_chunk(
        3,
        [
            (3, TYPE_INT_BOOLEAN, 0),
            (4, TYPE_INT_BOOLEAN, 0),
            (5, TYPE_INT_BOOLEAN, 0),
            (6, TYPE_INT_BOOLEAN, 0),
        ],
    )

    name_field = PACKAGE.encode("utf-16-le")
    name_field += b"\0" * (256 - len(name_field))

    header_size = 288
    type_strings_off = header_size
    key_strings_off = header_size + len(type_pool)
    pkg_size = header_size + len(body)
    pkg = bytearray()
    pkg += struct.pack("<HHI", 0x0200, header_size, pkg_size)
    pkg += u32(0x7F)
    pkg += name_field
    pkg += struct.pack("<IIII", type_strings_off, 0, key_strings_off, 0)
    pkg += u32(0)  # typeIdOffset
    pkg += body

    out = bytearray()
    out += struct.pack("<HHI", 0x0002, 12, 12 + len(global_pool) + len(pkg))
    out += u32(1)
    out += global_pool
    out += pkg
    return bytes(out)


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
    with tempfile.TemporaryDirectory(prefix="minidex-m3-") as tmp:
        work = Path(tmp)
        dex = build_dex(work)
        manifest = build_manifest()
        layout = build_layout()
        arsc = build_arsc()

        OUT_APK.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(OUT_APK, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("AndroidManifest.xml", manifest)
            z.writestr("classes.dex", dex)
            z.writestr("resources.arsc", arsc)
            z.writestr(LAYOUT_PATH, layout)
    print(f"wrote {OUT_APK} ({OUT_APK.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
