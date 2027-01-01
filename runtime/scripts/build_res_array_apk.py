#!/usr/bin/env python3
"""Build tests/fixtures/res_array.apk from scratch.

The APK is a minimal Android 17 (SDK 37) app for the typed resource natives
(`Resources.getStringArray/getIntArray/getColor/getDimension*`):

  AndroidManifest.xml   binary AXML
  classes.dex           javac --release 8 + D8 container v041
  resources.arsc        string/array/color/dimen/integer resource table

Usage: python scripts/build_res_array_apk.py
"""

import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
JAVA_SRC = ROOT / "tests" / "java_src" / "resarray"
STUB_JAR = ROOT / "framework" / "android_stubs.jar"
OUT_APK = ROOT / "tests" / "fixtures" / "res_array.apk"

PACKAGE = "com.example.resarray"
ACTIVITY = ".MainActivity"
APP_LABEL = "Res Array"

# Res_value data types
TYPE_REFERENCE = 0x01
TYPE_STRING = 0x03
TYPE_DIMENSION = 0x05
TYPE_INT_DEC = 0x10
TYPE_INT_BOOLEAN = 0x12
TYPE_INT_COLOR_ARGB8 = 0x1C

ENTRY_FLAG_COMPLEX = 0x0001

UNIT_PX, UNIT_DIP, UNIT_SP, UNIT_PT, UNIT_IN, UNIT_MM = 0, 1, 2, 3, 4, 5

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
    x.start("application", [(None, "label", APP_LABEL, TYPE_STRING, x.s(APP_LABEL))])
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


# ---------------------------------------------------------------------------
# resources.arsc


def dimen_data(value, unit):
    """Encode a float dimension as a complex `TYPE_DIMENSION` value.

    Picks the first radix (0, 7, 15 or 23 fractional bits) that represents
    the value exactly, mirroring aapt's `floatToComplex`.
    """
    for radix, scale in enumerate((1, 128, 32768, 1 << 23)):
        scaled = value * scale
        mantissa = int(round(scaled))
        if abs(scaled - mantissa) < 1e-6 and -(1 << 23) <= mantissa < (1 << 23):
            return ((mantissa & 0xFFFFFF) << 8) | (radix << 4) | unit
    raise ValueError(f"dimension out of range: {value}")


def res_value(dtype, data):
    return struct.pack("<HBBI", 8, 0, dtype, data)


def simple_entry(key_idx, dtype, data):
    return struct.pack("<HHI", 8, 0, key_idx) + res_value(dtype, data)


def complex_entry(key_idx, items, parent=0):
    """A ResTable_map_entry (entry flag complex) with (name, dtype, data) items."""
    out = struct.pack("<HHIII", 16, ENTRY_FLAG_COMPLEX, key_idx, parent, len(items))
    for name, dtype, data in items:
        out += u32(name) + res_value(dtype, data)
    return out


def type_spec(type_id, entry_count):
    size = 16 + 4 * entry_count
    out = struct.pack("<HHI", 0x0202, 16, size)
    out += struct.pack("<BBHI", type_id, 0, 0, entry_count)
    out += b"\0\0\0\0" * entry_count
    return out


def type_chunk(type_id, entries):
    """entries: list of serialized entry bytes, or None for a hole."""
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
            data += entry
    entries_start = header_size + 4 * entry_count
    size = entries_start + len(data)
    out = struct.pack("<HHI", 0x0201, header_size, size)
    out += struct.pack("<BBHII", type_id, 0, 0, entry_count, entries_start)
    out += config
    for off in offsets:
        out += u32(off)
    out += data
    return bytes(out)


# Resource ids (package 0x7f).
RES_STRING_APP = 0x7F010000
RES_STRING_GREETING = 0x7F010001
RES_ARRAY_WORDS = 0x7F020000
RES_ARRAY_NUMBERS = 0x7F020001
RES_ARRAY_ALIAS_INTS = 0x7F020002
RES_ARRAY_NAMES = 0x7F020003
RES_COLOR_PRIMARY = 0x7F030000
RES_COLOR_ACCENT = 0x7F030001
RES_DIMEN_SPACING = 0x7F040000
RES_DIMEN_GAP = 0x7F040001
RES_DIMEN_TEXT_SIZE = 0x7F040002
RES_DIMEN_HALF = 0x7F040003
RES_INTEGER_ANSWER = 0x7F050000

GLOBAL_STRINGS = ["ResArray", "Hello array", "alpha", "beta", "gamma"]
TYPE_STRINGS = ["string", "array", "color", "dimen", "integer"]
KEY_STRINGS = [
    "app_name",
    "greeting",
    "words",
    "numbers",
    "alias_ints",
    "names",
    "primary",
    "accent",
    "spacing",
    "gap",
    "text_size",
    "half",
    "answer",
]


def build_arsc():
    global_pool = string_pool(GLOBAL_STRINGS)
    type_pool = string_pool(TYPE_STRINGS)
    key_pool = string_pool(KEY_STRINGS)

    body = bytearray()
    body += type_pool
    body += key_pool

    # Type 1 = string
    body += type_spec(1, 2)
    body += type_chunk(
        1,
        [
            simple_entry(0, TYPE_STRING, 0),
            simple_entry(1, TYPE_STRING, 1),
        ],
    )

    # Type 2 = array (string-array / integer-array bags)
    body += type_spec(2, 4)
    body += type_chunk(
        2,
        [
            complex_entry(
                2,
                [
                    (0, TYPE_STRING, 2),
                    (0, TYPE_STRING, 3),
                    (0, TYPE_STRING, 4),
                ],
            ),
            complex_entry(
                3,
                [
                    (0, TYPE_INT_DEC, 3),
                    (0, TYPE_INT_DEC, 1),
                    (0, TYPE_INT_DEC, 4),
                    (0, TYPE_INT_DEC, 1),
                    (0, TYPE_INT_DEC, 5),
                ],
            ),
            complex_entry(4, [(0, TYPE_REFERENCE, RES_INTEGER_ANSWER)]),
            complex_entry(
                5,
                [
                    (0, TYPE_REFERENCE, RES_STRING_APP),
                    (0, TYPE_REFERENCE, RES_STRING_GREETING),
                ],
            ),
        ],
    )

    # Type 3 = color
    body += type_spec(3, 2)
    body += type_chunk(
        3,
        [
            simple_entry(6, TYPE_INT_COLOR_ARGB8, 0xFF1E88E5),
            simple_entry(7, TYPE_INT_COLOR_ARGB8, 0x80FF0000),
        ],
    )

    # Type 4 = dimen
    body += type_spec(4, 4)
    body += type_chunk(
        4,
        [
            simple_entry(8, TYPE_DIMENSION, dimen_data(16.0, UNIT_DIP)),
            simple_entry(9, TYPE_DIMENSION, dimen_data(10.0, UNIT_PX)),
            simple_entry(10, TYPE_DIMENSION, dimen_data(14.0, UNIT_SP)),
            simple_entry(11, TYPE_DIMENSION, dimen_data(1.5, UNIT_DIP)),
        ],
    )

    # Type 5 = integer
    body += type_spec(5, 1)
    body += type_chunk(5, [simple_entry(12, TYPE_INT_DEC, 42)])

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
    import os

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
    with tempfile.TemporaryDirectory(prefix="minidex-resarray-") as tmp:
        work = Path(tmp)
        dex = build_dex(work)
        manifest = build_manifest()
        arsc = build_arsc()

        OUT_APK.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(OUT_APK, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("AndroidManifest.xml", manifest)
            z.writestr("classes.dex", dex)
            z.writestr("resources.arsc", arsc)
    print(f"wrote {OUT_APK} ({OUT_APK.stat().st_size} bytes)")


if __name__ == "__main__":
    sys.exit(main())
