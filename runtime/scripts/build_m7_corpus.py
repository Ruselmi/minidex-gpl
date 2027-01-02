#!/usr/bin/env python3
"""Build the M7 realistic APK corpus fixtures from scratch.

All five fixtures are clean-room Android 17 (SDK 37) applications built with
the same toolchain as the earlier M3-M6 fixtures (binary AXML, resources.arsc,
javac --release 8 + D8 dex container v041):

  m7_notes.apk         multi-Activity notes app: ListView-style rows, EditText,
                       Save appends a note, static SharedPreferences-like state
  m7_settings.apk      settings screen: CheckBox, app-defined SwitchView,
                       SeekBarView and RadioView toggling static preferences
  m7_news.apk          card list with ImageView/ProgressBar/ScrollView; card
                       click builds an Intent with extras and shows the detail
  m7_theme_dark.apk    attr/color/string/dimen/style resource table with
                       Theme.Day/Theme.Night styles, night config entries and
                       a custom ThemedBadgeView
  m7_multi_layout.apk  layout variants (portrait/land/600dp), <include>/<merge>,
                       and drawable/color-state-list patterns

Usage: python scripts/build_m7_corpus.py [name ...]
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
STUB_JAR = ROOT / "framework" / "android_stubs.jar"
FIXTURES = ROOT / "tests" / "fixtures"

NS = "http://schemas.android.com/apk/res/android"

# Res_value data types
TYPE_REFERENCE = 0x01
TYPE_ATTRIBUTE = 0x02
TYPE_STRING = 0x03
TYPE_DIMENSION = 0x05
TYPE_INT_DEC = 0x10
TYPE_INT_HEX = 0x11
TYPE_INT_BOOLEAN = 0x12
TYPE_INT_COLOR_ARGB8 = 0x1C

ENTRY_FLAG_COMPLEX = 0x0001

UNIT_PX, UNIT_DIP, UNIT_SP = 0, 1, 2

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
        self.resource_map = []

    def s(self, value):
        if value not in self.strings:
            self.strings.append(value)
        return self.strings.index(value)

    def add_resource_map(self, mapping):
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
        """attrs: sequence of (ns_or_None, name, raw_or_None, dtype, data)."""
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
        if self.resource_map:
            ids = b"".join(u32(rid) for rid in self.resource_map)
            parts.append(struct.pack("<HHI", 0x0180, 8, 8 + len(ids)) + ids)
        parts.extend(self.chunks)
        payload = b"".join(parts)
        return struct.pack("<HHI", 0x0003, 8, 8 + len(payload)) + payload


# ---------------------------------------------------------------------------
# AndroidManifest.xml


def build_manifest(package, label, main_activity, other_activities=()):
    """Manifest with a launcher activity plus optional non-launcher activities."""
    x = XmlBuilder()
    x.start(
        "manifest",
        [
            (None, "package", package, TYPE_STRING, x.s(package)),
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
    x.start("application", [(None, "label", label, TYPE_STRING, x.s(label))])

    def activity(name, launcher):
        attrs = [
            (None, "name", name, TYPE_STRING, x.s(name)),
            (None, "exported", None, TYPE_INT_BOOLEAN, 1 if (launcher or name == main_activity) else 0),
        ]
        x.start("activity", attrs)
        if launcher:
            x.start("intent-filter")
            action = "android.intent.action.MAIN"
            x.start("action", [(None, "name", action, TYPE_STRING, x.s(action))])
            x.end("action")
            category = "android.intent.category.LAUNCHER"
            x.start("category", [(None, "name", category, TYPE_STRING, x.s(category))])
            x.end("category")
            x.end("intent-filter")
        x.end("activity")

    activity(main_activity, True)
    for name in other_activities:
        activity(name, False)

    x.end("application")
    x.end("manifest")
    return x.bytes()


# ---------------------------------------------------------------------------
# resources.arsc


def dimen_data(value, unit):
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


def type_chunk(type_id, entries, config=None):
    """entries: list of serialized entry bytes, or None for a hole."""
    if config is None:
        config = struct.pack("<I", 48) + b"\0" * 44
    entry_count = len(entries)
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


def config_bytes(landscape=False, night=False, sw_dp=None):
    """48-byte ResTable_config with a single qualifier set (or none)."""
    b = bytearray(48)
    struct.pack_into("<I", b, 0, 48)
    if landscape:
        b[12] = 2  # orientation = ORIENTATION_LAND
    if night:
        b[29] = 0x20  # uiMode = UI_MODE_NIGHT_YES
    if sw_dp is not None:
        struct.pack_into("<H", b, 30, sw_dp)
    return bytes(b)


class ResTable:
    def __init__(self, package, type_names):
        self.package = package
        self.type_names = list(type_names)
        self.entries = {t: [] for t in self.type_names}
        self.strings = []
        self._string_index = {}

    def intern(self, s):
        if s not in self._string_index:
            self._string_index[s] = len(self.strings)
            self.strings.append(s)
        return self._string_index[s]

    def add(self, type_name, key, desc):
        if type_name not in self.entries:
            raise KeyError(f"unknown resource type {type_name}")
        t_idx = self.type_names.index(type_name) + 1
        idx = len(self.entries[type_name])
        self.entries[type_name].append({"key": key, "default": desc, "variants": {}})
        return 0x7F000000 | (t_idx << 16) | idx

    def variant(self, res_id, config, desc):
        t_idx = (res_id >> 16) & 0xFF
        idx = res_id & 0xFFFF
        type_name = self.type_names[t_idx - 1]
        self.entries[type_name][idx]["variants"][config] = desc

    def encode_desc(self, desc):
        kind = desc[0]
        if kind == "string":
            return (TYPE_STRING, self.intern(desc[1]))
        if kind == "color":
            return (TYPE_INT_COLOR_ARGB8, desc[1])
        if kind == "dimen":
            return (TYPE_DIMENSION, dimen_data(desc[1], desc[2]))
        if kind == "int":
            return (TYPE_INT_DEC, desc[1])
        if kind == "bool":
            return (TYPE_INT_BOOLEAN, 0xFFFFFFFF if desc[1] else 0)
        if kind == "ref":
            return (TYPE_REFERENCE, desc[1])
        if kind == "attr":
            return (TYPE_ATTRIBUTE, desc[1])
        if kind == "bag":
            items = desc[1]
            parent = desc[2] if len(desc) > 2 else 0
            return ("complex", [(name, self.encode_desc(v)) for name, v in items], parent)
        raise ValueError(f"unknown resource value descriptor {desc}")

    def entry_bytes(self, key_idx, desc):
        enc = self.encode_desc(desc)
        if enc[0] == "complex":
            items = [(name, val[0], val[1]) for name, val in enc[1]]
            return complex_entry(key_idx, items, enc[2])
        return simple_entry(key_idx, enc[0], enc[1])

    def bytes(self):
        all_keys = [e["key"] for t in self.type_names for e in self.entries[t]]
        key_index = {k: i for i, k in enumerate(all_keys)}

        encoded = {}
        for t in self.type_names:
            rows = []
            for e in self.entries[t]:
                k = key_index[e["key"]]
                default = self.entry_bytes(k, e["default"])
                variants = {
                    cfg: self.entry_bytes(k, desc) for cfg, desc in e["variants"].items()
                }
                rows.append((default, variants))
            encoded[t] = rows

        global_pool = string_pool(self.strings)
        type_pool = string_pool(self.type_names)
        key_pool = string_pool(all_keys)

        body = bytearray()
        body += type_pool
        body += key_pool

        for t_idx, t in enumerate(self.type_names, start=1):
            rows = encoded[t]
            body += type_spec(t_idx, len(rows))
            body += type_chunk(t_idx, [r[0] for r in rows])
            configs = []
            for _, variants in rows:
                for cfg in variants:
                    if cfg not in configs:
                        configs.append(cfg)
            for cfg in configs:
                body += type_chunk(t_idx, [r[1].get(cfg) for r in rows], cfg)

        name_field = self.package.encode("utf-16-le")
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
# Binary layout XML


ANDROID_ATTRS = [
    ("id", 0x010100D0),
    ("orientation", 0x010100C4),
    ("text", 0x0101014F),
    ("hint", 0x01010150),
    ("textColor", 0x01010098),
    ("textSize", 0x01010095),
    ("background", 0x010100D4),
    ("layout_width", 0x010100F4),
    ("layout_height", 0x010100F5),
    ("layout_weight", 0x01010181),
    ("layout_margin", 0x010100D6),
    ("layout_marginTop", 0x010100D9),
    ("padding", 0x010100D5),
    ("paddingLeft", 0x010100D7),
    ("gravity", 0x010100AF),
    ("checked", 0x01010106),
    ("visibility", 0x010100DC),
    ("src", 0x01010119),
    ("enabled", 0x0101000E),
    ("singleLine", 0x0101015A),
    ("inputType", 0x010100B5),
    ("contentDescription", 0x01010273),
    ("layout", 0x010100F3),
]


class LayoutDoc:
    """Builds one binary AXML layout document.

    Nodes are (tag, attrs, children) with attrs entries `(name, kind, value)`
    where kind is one of id/ref/str/int/bool/color.
    """

    def __init__(self):
        self.x = XmlBuilder()
        self.x.add_resource_map(ANDROID_ATTRS)
        self.x.resource_map = [rid for _, rid in ANDROID_ATTRS]
        self.x.start_namespace("android", NS)

    def _node(self, tag, attrs, children):
        encoded = []
        for name, kind, value in attrs:
            ns = None if name == "layout" else NS
            if kind in ("id", "ref"):
                encoded.append((ns, name, None, TYPE_REFERENCE, value))
            elif kind == "str":
                encoded.append((ns, name, value, TYPE_STRING, self.x.s(value)))
            elif kind == "int":
                encoded.append((ns, name, None, TYPE_INT_DEC, value))
            elif kind == "bool":
                encoded.append((ns, name, None, TYPE_INT_BOOLEAN, 0xFFFFFFFF if value else 0))
            elif kind == "color":
                encoded.append((ns, name, None, TYPE_INT_COLOR_ARGB8, value))
            else:
                raise ValueError(f"unknown layout attr kind {kind}")
        self.x.start(tag, encoded)
        for child in children:
            self._node(*child)
        self.x.end(tag)

    def add(self, tag, attrs=(), children=()):
        self._node(tag, attrs, children)

    def bytes(self):
        self.x.end_namespace("android", NS)
        return self.x.bytes()


def W(v):
    return ("layout_width", "str", v)


def H(v):
    return ("layout_height", "str", v)


# ---------------------------------------------------------------------------
# Java build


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


def build_dex(sources, work):
    javac = shutil.which("javac")
    java = shutil.which("java")
    if not javac or not java:
        raise SystemExit("javac/java not found on PATH")
    if not STUB_JAR.is_file():
        raise SystemExit(f"missing stub jar: {STUB_JAR}")

    src = work / "src"
    classes = work / "classes"
    dex_out = work / "dex"
    classes.mkdir()
    dex_out.mkdir()
    java_files = []
    for rel, text in sources.items():
        p = src / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text, encoding="utf-8")
        java_files.append(p)

    subprocess.run(
        [
            javac,
            "--release",
            "8",
            "-cp",
            str(STUB_JAR),
            "-d",
            str(classes),
            *[str(p) for p in sorted(java_files)],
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


def write_apk(name, package, label, main_activity, other_activities, res, layouts, sources, raw_files=None):
    apk_path = FIXTURES / f"{name}.apk"
    with tempfile.TemporaryDirectory(prefix=f"minidex-{name}-") as tmp:
        work = Path(tmp)
        dex = build_dex(sources, work)
        manifest = build_manifest(package, label, main_activity, other_activities)
        arsc = res.bytes()

        FIXTURES.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(apk_path, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("AndroidManifest.xml", manifest)
            z.writestr("classes.dex", dex)
            z.writestr("resources.arsc", arsc)
            for path, data in layouts.items():
                z.writestr(path, data)
            for path, text in (raw_files or {}).items():
                z.writestr(path, text.encode("utf-8"))
    print(f"wrote {apk_path} ({apk_path.stat().st_size} bytes)")


# ---------------------------------------------------------------------------
# 1) m7_notes.apk


def build_notes():
    res = ResTable("com.example.m7notes", ["string", "dimen", "color", "layout", "id"])
    R_APP_NAME = res.add("string", "app_name", ("string", "M7 Notes"))
    R_HEADER = res.add("string", "header_title", ("string", "My Notes"))
    R_NEW = res.add("string", "new_note", ("string", "New note"))
    R_SAVE = res.add("string", "save_note", ("string", "Save"))
    R_EDITOR_TITLE = res.add("string", "editor_title", ("string", "Edit note"))
    R_EMPTY = res.add("string", "empty_notes", ("string", "No notes yet"))
    R_HINT = res.add("string", "hint_note", ("string", "Note title"))
    res.add("dimen", "row_padding", ("dimen", 8.0, UNIT_DIP))
    res.add("dimen", "title_size", ("dimen", 18.0, UNIT_SP))
    res.add("color", "header_bg", ("color", 0xFF263238))
    res.add("color", "row_bg", ("color", 0xFFF5F5F5))
    res.add("color", "accent", ("color", 0xFF1E88E5))
    R_LAYOUT_NOTES = res.add("layout", "activity_notes", ("string", "res/layout/activity_notes.xml"))
    R_LAYOUT_EDITOR = res.add("layout", "activity_editor", ("string", "res/layout/activity_editor.xml"))
    R_ID_ROOT = res.add("id", "root", ("bag", []))
    R_ID_HEADER = res.add("id", "header", ("bag", []))
    R_ID_ROWS = res.add("id", "rows", ("bag", []))
    R_ID_NEW = res.add("id", "new_button", ("bag", []))
    R_ID_LATEST = res.add("id", "latest_title", ("bag", []))
    R_ID_EDITOR_ROOT = res.add("id", "editor_root", ("bag", []))
    R_ID_INPUT = res.add("id", "editor_input", ("bag", []))
    R_ID_SAVE = res.add("id", "save_button", ("bag", []))
    R_ID_ANDROID_HEADER = res.add("id", "editor_heading", ("bag", []))

    assert (R_APP_NAME, R_HEADER, R_LAYOUT_NOTES, R_ID_ROOT, R_ID_ANDROID_HEADER) == (
        0x7F010000,
        0x7F010001,
        0x7F040000,
        0x7F050000,
        0x7F050008,
    )

    d = LayoutDoc()
    d.add(
        "LinearLayout",
        [
            ("id", "id", R_ID_ROOT),
            ("orientation", "int", 1),
            ("padding", "str", "16dp"),
            W("match_parent"),
            H("match_parent"),
        ],
        [
            (
                "TextView",
                [
                    ("id", "id", R_ID_HEADER),
                    ("text", "ref", R_HEADER),
                    ("textColor", "ref", res_id(res, "color", "header_bg")),
                ],
                [],
            ),
            (
                "Button",
                [("id", "id", R_ID_NEW), ("text", "ref", R_NEW), W("wrap_content"), H("wrap_content")],
                [],
            ),
            (
                "ScrollView",
                [W("match_parent"), H("wrap_content")],
                [
                    (
                        "LinearLayout",
                        [("id", "id", R_ID_ROWS), ("orientation", "int", 1), W("match_parent"), H("wrap_content")],
                        [],
                    )
                ],
            ),
        ],
    )
    notes_layout = d.bytes()

    d = LayoutDoc()
    d.add(
        "LinearLayout",
        [
            ("id", "id", R_ID_EDITOR_ROOT),
            ("orientation", "int", 1),
            ("padding", "str", "16dp"),
            W("match_parent"),
            H("match_parent"),
        ],
        [
            (
                "TextView",
                [
                    ("id", "id", R_ID_ANDROID_HEADER),
                    ("text", "ref", R_EDITOR_TITLE),
                    ("textColor", "ref", res_id(res, "color", "accent")),
                ],
                [],
            ),
            (
                "EditText",
                [
                    ("id", "id", R_ID_INPUT),
                    ("hint", "ref", R_HINT),
                    ("text", "str", "Buy milk"),
                    ("singleLine", "bool", True),
                    W("match_parent"),
                    H("wrap_content"),
                ],
                [],
            ),
            (
                "Button",
                [("id", "id", R_ID_SAVE), ("text", "ref", R_SAVE), W("wrap_content"), H("wrap_content")],
                [],
            ),
        ],
    )
    editor_layout = d.bytes()

    sources = {
        "com/example/m7notes/NotesStore.java": '''package com.example.m7notes;

public class NotesStore {
    private static String[] titles = {"Welcome", "Groceries"};
    private static String[] bodies = {
        "First note in the clean-room notes app",
        "Milk, bread, coffee"
    };
    public static String lastSaved = "";
    private static String[] prefsKeys = new String[0];
    private static String[] prefsValues = new String[0];

    public static int count() {
        return titles.length;
    }

    public static String titleAt(int i) {
        return i >= 0 && i < titles.length ? titles[i] : "";
    }

    public static String bodyAt(int i) {
        return i >= 0 && i < bodies.length ? bodies[i] : "";
    }

    public static void add(String title) {
        int n = titles.length;
        String[] nt = new String[n + 1];
        String[] nb = new String[n + 1];
        for (int i = 0; i < n; i++) {
            nt[i] = titles[i];
            nb[i] = bodies[i];
        }
        nt[n] = title;
        nb[n] = "Saved from editor";
        titles = nt;
        bodies = nb;
        lastSaved = title;
        putPref("last_note", title);
    }

    private static void putPref(String key, String value) {
        for (int i = 0; i < prefsKeys.length; i++) {
            if (prefsKeys[i].equals(key)) {
                prefsValues[i] = value;
                return;
            }
        }
        String[] nk = new String[prefsKeys.length + 1];
        String[] nv = new String[prefsValues.length + 1];
        for (int i = 0; i < prefsKeys.length; i++) {
            nk[i] = prefsKeys[i];
            nv[i] = prefsValues[i];
        }
        nk[prefsKeys.length] = key;
        nv[prefsKeys.length] = value;
        prefsKeys = nk;
        prefsValues = nv;
    }

    public static String getPref(String key) {
        for (int i = 0; i < prefsKeys.length; i++) {
            if (prefsKeys[i].equals(key)) {
                return prefsValues[i];
            }
        }
        return "";
    }
}
''',
        "com/example/m7notes/NotesActivity.java": '''package com.example.m7notes;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

public class NotesActivity extends Activity {
    static final String TAG = "M7Notes";
    static final int LAYOUT_NOTES = 0x7f040000;
    static final int LAYOUT_EDITOR = 0x7f040001;
    static final int ID_HEADER = 0x7f050001;
    static final int ID_ROWS = 0x7f050002;
    static final int ID_NEW = 0x7f050003;
    static final int ID_LATEST = 0x7f050004;
    static final int ID_INPUT = 0x7f050006;
    static final int ID_SAVE = 0x7f050007;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        showList();
        Log.i(TAG, "start notes=" + NotesStore.count() + " pref=" + NotesStore.lastSaved);
    }

    private void showList() {
        setContentView(LAYOUT_NOTES);
        Button newButton = (Button) findViewById(ID_NEW);
        newButton.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                openEditor();
            }
        });
        LinearLayout rows = (LinearLayout) findViewById(ID_ROWS);
        for (int i = 0; i < NotesStore.count(); i++) {
            final String title = NotesStore.titleAt(i);
            LinearLayout row = new LinearLayout(this);
            row.setOrientation(LinearLayout.VERTICAL);
            row.setPadding(8, 8, 8, 8);
            TextView titleView = new TextView(this);
            titleView.setText(title);
            if (i == NotesStore.count() - 1) {
                titleView.setId(ID_LATEST);
            }
            TextView bodyView = new TextView(this);
            bodyView.setText(NotesStore.bodyAt(i));
            row.addView(titleView);
            row.addView(bodyView);
            row.setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    Log.i(TAG, "open note " + title);
                }
            });
            rows.addView(row);
        }
        Log.i(TAG, "list rendered rows=" + NotesStore.count());
    }

    private void openEditor() {
        Log.i(TAG, "new note");
        Intent intent = new Intent(this, EditorActivity.class);
        startActivity(intent);
        setContentView(LAYOUT_EDITOR);
        Button save = (Button) findViewById(ID_SAVE);
        save.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                EditText input = (EditText) findViewById(ID_INPUT);
                String text = input.getText();
                if (text == null || text.length() == 0) {
                    text = "Untitled";
                }
                NotesStore.add(text);
                Log.i(TAG, "saved " + text + " count=" + NotesStore.count()
                        + " pref=" + NotesStore.getPref("last_note"));
                showList();
            }
        });
    }
}
''',
        "com/example/m7notes/EditorActivity.java": '''package com.example.m7notes;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;

public class EditorActivity extends Activity {
    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(0x7f040001);
        Button save = (Button) findViewById(0x7f050007);
        save.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                EditText input = (EditText) findViewById(0x7f050006);
                String text = input.getText();
                if (text == null || text.length() == 0) {
                    text = "Untitled";
                }
                NotesStore.add(text);
                Log.i("M7Notes", "editor saved " + NotesStore.lastSaved
                        + " count=" + NotesStore.count());
            }
        });
    }
}
''',
    }

    write_apk(
        "m7_notes",
        "com.example.m7notes",
        "M7 Notes",
        ".NotesActivity",
        [".EditorActivity"],
        res,
        {
            "res/layout/activity_notes.xml": notes_layout,
            "res/layout/activity_editor.xml": editor_layout,
        },
        sources,
    )


def res_id(res, type_name, key):
    for idx, entry in enumerate(res.entries[type_name]):
        if entry["key"] == key:
            t_idx = res.type_names.index(type_name) + 1
            return 0x7F000000 | (t_idx << 16) | idx
    raise KeyError(f"{type_name}/{key}")


# ---------------------------------------------------------------------------
# 2) m7_settings.apk


def build_settings():
    res = ResTable("com.example.m7settings", ["string", "dimen", "color", "layout", "id"])
    res.add("string", "app_name", ("string", "M7 Settings"))
    R_TITLE = res.add("string", "title", ("string", "Settings"))
    R_WIFI = res.add("string", "wifi", ("string", "Wi-Fi"))
    R_BT = res.add("string", "bluetooth", ("string", "Bluetooth"))
    R_SEEK = res.add("string", "seek_label", ("string", "Volume"))
    R_LIGHT = res.add("string", "light", ("string", "Light"))
    R_DARK = res.add("string", "dark", ("string", "Dark"))
    R_SUMMARY = res.add("string", "summary_init", ("string", "wifi=true bt=false seek=20 mode=light"))
    R_VOLUME_UP = res.add("string", "volume_up", ("string", "Volume +"))
    res.add("dimen", "pad", ("dimen", 12.0, UNIT_DIP))
    res.add("dimen", "subtitle", ("dimen", 14.0, UNIT_SP))
    R_ACCENT = res.add("color", "accent", ("color", 0xFF1E88E5))
    res.add("color", "bg", ("color", 0xFFFAFAFA))
    res.add("color", "muted", ("color", 0xFF757575))
    R_LAYOUT = res.add("layout", "activity_settings", ("string", "res/layout/activity_settings.xml"))
    R_ID_ROOT = res.add("id", "root", ("bag", []))
    R_ID_TITLE = res.add("id", "title", ("bag", []))
    R_ID_WIFI = res.add("id", "wifi", ("bag", []))
    R_ID_BT = res.add("id", "bluetooth", ("bag", []))
    R_ID_VOLUME = res.add("id", "volume", ("bag", []))
    R_ID_LIGHT = res.add("id", "radio_light", ("bag", []))
    R_ID_DARK = res.add("id", "radio_dark", ("bag", []))
    R_ID_SUMMARY = res.add("id", "summary", ("bag", []))
    R_ID_VOLUME_UP = res.add("id", "volume_up", ("bag", []))
    assert (R_LAYOUT, R_ID_ROOT, R_ID_SUMMARY, R_ID_VOLUME_UP) == (
        0x7F040000,
        0x7F050000,
        0x7F050007,
        0x7F050008,
    )

    d = LayoutDoc()
    d.add(
        "LinearLayout",
        [
            ("id", "id", R_ID_ROOT),
            ("orientation", "int", 1),
            ("padding", "str", "12dp"),
            W("match_parent"),
            H("match_parent"),
        ],
        [
            (
                "TextView",
                [
                    ("id", "id", R_ID_TITLE),
                    ("text", "ref", R_TITLE),
                    ("textColor", "ref", R_ACCENT),
                ],
                [],
            ),
            (
                "CheckBox",
                [
                    ("id", "id", R_ID_WIFI),
                    ("text", "ref", R_WIFI),
                    ("checked", "bool", True),
                    W("wrap_content"),
                    H("wrap_content"),
                ],
                [],
            ),
            (
                "CheckBox",
                [
                    ("id", "id", R_ID_BT),
                    ("text", "ref", R_BT),
                    ("checked", "bool", False),
                    W("wrap_content"),
                    H("wrap_content"),
                ],
                [],
            ),
            (
                "TextView",
                [("text", "ref", R_SEEK), ("textColor", "ref", res_id(res, "color", "muted"))],
                [],
            ),
            (
                "ProgressBar",
                [("id", "id", R_ID_VOLUME), W("match_parent"), H("wrap_content")],
                [],
            ),
            (
                "Button",
                [("id", "id", R_ID_VOLUME_UP), ("text", "ref", R_VOLUME_UP)],
                [],
            ),
            (
                "CheckBox",
                [
                    ("id", "id", R_ID_LIGHT),
                    ("text", "ref", R_LIGHT),
                    ("checked", "bool", True),
                    W("wrap_content"),
                    H("wrap_content"),
                ],
                [],
            ),
            (
                "CheckBox",
                [
                    ("id", "id", R_ID_DARK),
                    ("text", "ref", R_DARK),
                    ("checked", "bool", False),
                    W("wrap_content"),
                    H("wrap_content"),
                ],
                [],
            ),
            (
                "TextView",
                [
                    ("id", "id", R_ID_SUMMARY),
                    ("text", "ref", R_SUMMARY),
                    W("match_parent"),
                    H("wrap_content"),
                ],
                [],
            ),
        ],
    )
    layout = d.bytes()

    sources = {
        "com/example/m7settings/Prefs.java": '''package com.example.m7settings;

public class Prefs {
    public static boolean wifi = true;
    public static boolean bluetooth = false;
    public static int volume = 20;
    public static String mode = "light";
}
''',
        "com/example/m7settings/SettingsActivity.java": '''package com.example.m7settings;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.ProgressBar;
import android.widget.TextView;

public class SettingsActivity extends Activity {
    static final String TAG = "M7Settings";
    static final int ID_WIFI = 0x7f050002;
    static final int ID_BT = 0x7f050003;
    static final int ID_VOLUME = 0x7f050004;
    static final int ID_LIGHT = 0x7f050005;
    static final int ID_DARK = 0x7f050006;
    static final int ID_SUMMARY = 0x7f050007;
    static final int ID_VOLUME_UP = 0x7f050008;

    private TextView summary;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(0x7f040000);
        summary = (TextView) findViewById(ID_SUMMARY);
        final CheckBox wifi = (CheckBox) findViewById(ID_WIFI);
        final CheckBox bluetooth = (CheckBox) findViewById(ID_BT);
        final ProgressBar volume = (ProgressBar) findViewById(ID_VOLUME);
        Button volumeUp = (Button) findViewById(ID_VOLUME_UP);
        final CheckBox light = (CheckBox) findViewById(ID_LIGHT);
        final CheckBox dark = (CheckBox) findViewById(ID_DARK);

        wifi.setChecked(Prefs.wifi);
        bluetooth.setChecked(Prefs.bluetooth);
        volume.setMax(100);
        volume.setProgress(Prefs.volume);
        light.setChecked("light".equals(Prefs.mode));
        dark.setChecked("dark".equals(Prefs.mode));

        wifi.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                wifi.setChecked(!wifi.isChecked());
                Prefs.wifi = wifi.isChecked();
                refresh("wifi");
            }
        });
        bluetooth.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                bluetooth.setChecked(!bluetooth.isChecked());
                Prefs.bluetooth = bluetooth.isChecked();
                refresh("bluetooth");
            }
        });
        volumeUp.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                int next = volume.getProgress() + 20;
                if (next > 100) {
                    next = 100;
                }
                volume.setProgress(next);
                Prefs.volume = next;
                refresh("volume");
            }
        });
        light.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                Prefs.mode = "light";
                light.setChecked(true);
                dark.setChecked(false);
                refresh("mode");
            }
        });
        dark.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                Prefs.mode = "dark";
                light.setChecked(false);
                dark.setChecked(true);
                refresh("mode");
            }
        });
        refresh("init");
    }

    private void refresh(String source) {
        String text = "wifi=" + Prefs.wifi + " bt=" + Prefs.bluetooth
                + " seek=" + Prefs.volume + " mode=" + Prefs.mode;
        summary.setText(text);
        Log.i(TAG, "prefs " + text + " src=" + source);
    }
}
''',
    }

    write_apk(
        "m7_settings",
        "com.example.m7settings",
        "M7 Settings",
        ".SettingsActivity",
        [],
        res,
        {"res/layout/activity_settings.xml": layout},
        sources,
    )


# ---------------------------------------------------------------------------
# 3) m7_news.apk


def build_news():
    res = ResTable("com.example.m7news", ["string", "dimen", "color", "layout", "id", "drawable"])
    res.add("string", "app_name", ("string", "M7 News"))
    R_HEADER = res.add("string", "header", ("string", "Top Stories"))
    R_T1 = res.add("string", "title_1", ("string", "Markets rally"))
    R_S1 = res.add("string", "sub_1", ("string", "Finance"))
    R_T2 = res.add("string", "title_2", ("string", "Storm warning"))
    R_S2 = res.add("string", "sub_2", ("string", "Weather"))
    R_T3 = res.add("string", "title_3", ("string", "Match report"))
    R_S3 = res.add("string", "sub_3", ("string", "Sports"))
    R_META = res.add("string", "meta", ("string", "Updated just now"))
    res.add("string", "detail_heading", ("string", "Article"))
    res.add("string", "detail_placeholder", ("string", "Select a story"))
    res.add("dimen", "gap", ("dimen", 12.0, UNIT_DIP))
    res.add("dimen", "title_size", ("dimen", 20.0, UNIT_SP))
    res.add("color", "bg", ("color", 0xFFFFFFFF))
    R_ACCENT = res.add("color", "accent", ("color", 0xFFD81B60))
    res.add("color", "muted", ("color", 0xFF757575))
    R_LAYOUT_NEWS = res.add("layout", "activity_news", ("string", "res/layout/activity_news.xml"))
    R_LAYOUT_DETAIL = res.add("layout", "activity_detail", ("string", "res/layout/activity_detail.xml"))
    R_ID_ROOT = res.add("id", "root", ("bag", []))
    R_ID_HEADER = res.add("id", "header", ("bag", []))
    R_ID_LOADING = res.add("id", "loading", ("bag", []))
    R_ID_SCROLL = res.add("id", "scroll", ("bag", []))
    R_ID_CARDS = res.add("id", "cards", ("bag", []))
    R_ID_CARD1 = res.add("id", "card1", ("bag", []))
    R_ID_THUMB1 = res.add("id", "thumb1", ("bag", []))
    R_ID_TITLE1 = res.add("id", "title1", ("bag", []))
    R_ID_CARD2 = res.add("id", "card2", ("bag", []))
    R_ID_THUMB2 = res.add("id", "thumb2", ("bag", []))
    R_ID_TITLE2 = res.add("id", "title2", ("bag", []))
    R_ID_CARD3 = res.add("id", "card3", ("bag", []))
    R_ID_THUMB3 = res.add("id", "thumb3", ("bag", []))
    R_ID_TITLE3 = res.add("id", "title3", ("bag", []))
    R_ID_DETAIL_PANEL = res.add("id", "detail_panel", ("bag", []))
    R_ID_DETAIL_TITLE = res.add("id", "detail_title", ("bag", []))
    R_ID_DETAIL_BODY = res.add("id", "detail_body", ("bag", []))
    R_ID_DETAIL_IMG = res.add("id", "detail_img", ("bag", []))
    R_ID_DETAIL_ROOT = res.add("id", "detail_root", ("bag", []))
    R_ID_DETAIL_HEADING = res.add("id", "detail_heading", ("bag", []))
    R_DRAWABLE_THUMB = res.add("drawable", "thumb", ("color", 0xFF90CAF9))
    R_DRAWABLE_HERO = res.add("drawable", "hero", ("color", 0xFF4DD0E1))

    assert (R_LAYOUT_NEWS, R_ID_DETAIL_TITLE, R_DRAWABLE_HERO) == (
        0x7F040000,
        0x7F05000F,
        0x7F060001,
    )

    cards = []
    card_specs = [
        (R_ID_CARD1, R_ID_THUMB1, R_ID_TITLE1, R_T1, R_S1),
        (R_ID_CARD2, R_ID_THUMB2, R_ID_TITLE2, R_T2, R_S2),
        (R_ID_CARD3, R_ID_THUMB3, R_ID_TITLE3, R_T3, R_S3),
    ]
    for card_id, thumb_id, title_id, title_res, sub_res in card_specs:
        cards.append(
            (
                "LinearLayout",
                [
                    ("id", "id", card_id),
                    ("orientation", "int", 0),
                    ("padding", "str", "8dp"),
                    W("match_parent"),
                    H("wrap_content"),
                ],
                [
                    (
                        "ImageView",
                        [
                            ("id", "id", thumb_id),
                            ("src", "ref", R_DRAWABLE_THUMB),
                            W("wrap_content"),
                            H("wrap_content"),
                        ],
                        [],
                    ),
                    (
                        "LinearLayout",
                        [("orientation", "int", 1), W("match_parent"), H("wrap_content")],
                        [
                            (
                                "TextView",
                                [("id", "id", title_id), ("text", "ref", title_res)],
                                [],
                            ),
                            (
                                "TextView",
                                [
                                    ("text", "ref", sub_res),
                                    ("textColor", "ref", res_id(res, "color", "muted")),
                                ],
                                [],
                            ),
                        ],
                    ),
                ],
            )
        )

    d = LayoutDoc()
    d.add(
        "LinearLayout",
        [
            ("id", "id", res_id(res, "id", "root")),
            ("orientation", "int", 1),
            W("match_parent"),
            H("match_parent"),
        ],
        [
            (
                "TextView",
                [
                    ("id", "id", R_ID_HEADER),
                    ("text", "ref", R_HEADER),
                    ("textColor", "ref", R_ACCENT),
                ],
                [],
            ),
            (
                "ProgressBar",
                [
                    ("id", "id", R_ID_LOADING),
                    W("match_parent"),
                    H("wrap_content"),
                ],
                [],
            ),
            (
                "ScrollView",
                [("id", "id", R_ID_SCROLL), W("match_parent"), H("wrap_content")],
                [
                    (
                        "LinearLayout",
                        [("id", "id", R_ID_CARDS), ("orientation", "int", 1), W("match_parent"), H("wrap_content")],
                        cards,
                    )
                ],
            ),
            (
                "LinearLayout",
                [
                    ("id", "id", R_ID_DETAIL_PANEL),
                    ("orientation", "int", 1),
                    ("visibility", "str", "gone"),
                    W("match_parent"),
                    H("wrap_content"),
                ],
                [
                    (
                        "ImageView",
                        [
                            ("id", "id", R_ID_DETAIL_IMG),
                            ("src", "ref", R_DRAWABLE_HERO),
                            W("wrap_content"),
                            H("wrap_content"),
                        ],
                        [],
                    ),
                    (
                        "TextView",
                        [("id", "id", R_ID_DETAIL_TITLE), W("match_parent"), H("wrap_content")],
                        [],
                    ),
                    (
                        "TextView",
                        [("id", "id", R_ID_DETAIL_BODY), W("match_parent"), H("wrap_content")],
                        [],
                    ),
                ],
            ),
        ],
    )
    news_layout = d.bytes()

    d = LayoutDoc()
    d.add(
        "LinearLayout",
        [
            ("id", "id", R_ID_DETAIL_ROOT),
            ("orientation", "int", 1),
            ("padding", "str", "16dp"),
            W("match_parent"),
            H("match_parent"),
        ],
        [
            (
                "TextView",
                [
                    ("id", "id", R_ID_DETAIL_HEADING),
                    ("text", "str", "Article"),
                    ("textColor", "ref", R_ACCENT),
                ],
                [],
            ),
            (
                "ImageView",
                [("id", "id", R_ID_DETAIL_IMG), ("src", "ref", R_DRAWABLE_HERO), W("wrap_content"), H("wrap_content")],
                [],
            ),
            (
                "TextView",
                [("id", "id", R_ID_DETAIL_TITLE), W("match_parent"), H("wrap_content")],
                [],
            ),
            (
                "TextView",
                [("id", "id", R_ID_DETAIL_BODY), W("match_parent"), H("wrap_content")],
                [],
            ),
        ],
    )
    detail_layout = d.bytes()

    sources = {
        "com/example/m7news/NewsActivity.java": '''package com.example.m7news;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

public class NewsActivity extends Activity {
    static final String TAG = "M7News";
    static final int LAYOUT_NEWS = 0x7f040000;
    static final int ID_LOADING = 0x7f050002;
    static final int ID_CARD1 = 0x7f050005;
    static final int ID_THUMB1 = 0x7f050006;
    static final int ID_CARD2 = 0x7f050008;
    static final int ID_THUMB2 = 0x7f050009;
    static final int ID_CARD3 = 0x7f05000b;
    static final int ID_THUMB3 = 0x7f05000c;
    static final int ID_DETAIL_PANEL = 0x7f05000e;
    static final int ID_DETAIL_TITLE = 0x7f05000f;
    static final int ID_DETAIL_BODY = 0x7f050010;
    static final int ID_DETAIL_IMG = 0x7f050011;
    static final int DRAWABLE_THUMB = 0x7f060000;
    static final int DRAWABLE_HERO = 0x7f060001;

    static final String[] TITLES = {"Markets rally", "Storm warning", "Match report"};
    static final String[] BODIES = {
        "Indexes closed higher after strong earnings.",
        "Coastal areas brace for heavy rain.",
        "Late goal seals the derby."
    };

    private LinearLayout detailPanel;
    private TextView detailTitle;
    private TextView detailBody;
    private ImageView detailImage;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_NEWS);
        ProgressBar loading = (ProgressBar) findViewById(ID_LOADING);
        loading.setMax(100);
        loading.setProgress(60);
        detailPanel = (LinearLayout) findViewById(ID_DETAIL_PANEL);
        detailTitle = (TextView) findViewById(ID_DETAIL_TITLE);
        detailBody = (TextView) findViewById(ID_DETAIL_BODY);
        detailImage = (ImageView) findViewById(ID_DETAIL_IMG);
        ((ImageView) findViewById(ID_THUMB1)).setImageResource(DRAWABLE_THUMB);
        ((ImageView) findViewById(ID_THUMB2)).setImageResource(DRAWABLE_THUMB);
        ((ImageView) findViewById(ID_THUMB3)).setImageResource(DRAWABLE_THUMB);
        final int[] cards = {ID_CARD1, ID_CARD2, ID_CARD3};
        for (int i = 0; i < cards.length; i++) {
            final int index = i;
            findViewById(cards[i]).setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    openDetail(index);
                }
            });
        }
        Log.i(TAG, "loaded cards=" + cards.length + " progress=" + loading.getProgress());

        Intent intent = getIntent();
        if (intent != null && intent.hasExtra("title")) {
            String title = intent.getStringExtra("title");
            String body = intent.getStringExtra("body");
            if (body == null) {
                body = "No body";
            }
            showDetail(title, body, 0);
            Log.i(TAG, "intent detail title=" + title);
        }
    }

    private void openDetail(int index) {
        Intent intent = new Intent(this, DetailActivity.class);
        intent.putExtra("title", TITLES[index]);
        intent.putExtra("body", BODIES[index]);
        intent.putExtra("index", index);
        startActivity(intent);
        showDetail(TITLES[index], BODIES[index], index);
        Log.i(TAG, "open detail title=" + TITLES[index] + " index=" + index);
    }

    private void showDetail(String title, String body, int index) {
        detailPanel.setVisibility(View.VISIBLE);
        detailTitle.setText(title);
        detailBody.setText(body);
        detailImage.setImageResource(DRAWABLE_HERO);
        Log.i(TAG, "detail rendered title=" + title + " body=" + body);
    }
}
''',
        "com/example/m7news/DetailActivity.java": '''package com.example.m7news;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.widget.ImageView;
import android.widget.TextView;

public class DetailActivity extends Activity {
    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(0x7f040001);
        Intent intent = getIntent();
        String title = intent == null ? null : intent.getStringExtra("title");
        if (title == null) {
            title = "No story";
        }
        String body = intent == null ? null : intent.getStringExtra("body");
        if (body == null) {
            body = "";
        }
        ((TextView) findViewById(0x7f05000f)).setText(title);
        ((TextView) findViewById(0x7f050010)).setText(body);
        ((ImageView) findViewById(0x7f050011)).setImageResource(0x7f060001);
        Log.i("M7NewsDetail", "detail title=" + title + " body=" + body);
    }
}
''',
    }

    write_apk(
        "m7_news",
        "com.example.m7news",
        "M7 News",
        ".NewsActivity",
        [".DetailActivity"],
        res,
        {
            "res/layout/activity_news.xml": news_layout,
            "res/layout/activity_detail.xml": detail_layout,
        },
        sources,
    )


# ---------------------------------------------------------------------------
# 4) m7_theme_dark.apk


def build_theme_dark():
    res = ResTable("com.example.m7theme", ["attr", "color", "string", "dimen", "layout", "id", "style"])
    R_ATTR_PRIMARY = res.add("attr", "colorPrimary", ("bag", []))
    R_ATTR_SURFACE = res.add("attr", "colorSurface", ("bag", []))
    R_ATTR_TEXT = res.add("attr", "textColor", ("bag", []))
    R_ATTR_DIVIDER = res.add("attr", "divider", ("bag", []))
    R_ATTR_RADIUS = res.add("attr", "badgeRadius", ("bag", []))
    R_COLOR_PRIMARY = res.add("color", "primary", ("color", 0xFF1E88E5))
    R_COLOR_SURFACE = res.add("color", "surface", ("color", 0xFFFFFFFF))
    R_COLOR_TEXT = res.add("color", "text_primary", ("color", 0xFF212121))
    R_COLOR_SURFACE_NIGHT = res.add("color", "surface_night", ("color", 0xFF121212))
    R_COLOR_TEXT_NIGHT = res.add("color", "text_night", ("color", 0xFFE0E0E0))
    R_COLOR_ACCENT_NIGHT = res.add("color", "accent_night", ("color", 0xFF80CBC4))
    res.add("string", "app_name", ("string", "M7 Theme Dark"))
    R_STR_TITLE = res.add("string", "title", ("string", "Theme Lab"))
    R_STR_DAY = res.add("string", "day_label", ("string", "Day palette"))
    R_STR_NIGHT = res.add("string", "night_label", ("string", "Night palette"))
    R_STR_TOGGLE = res.add("string", "toggle", ("string", "Night mode"))
    R_DIMEN_RADIUS = res.add("dimen", "radius", ("dimen", 8.0, UNIT_DIP))
    res.add("dimen", "text_size", ("dimen", 16.0, UNIT_SP))
    R_LAYOUT = res.add("layout", "activity_theme", ("string", "res/layout/activity_theme.xml"))
    R_ID_ROOT = res.add("id", "root", ("bag", []))
    R_ID_TITLE = res.add("id", "title", ("bag", []))
    R_ID_PALETTE = res.add("id", "palette", ("bag", []))
    R_ID_BADGE = res.add("id", "badge", ("bag", []))
    R_ID_TOGGLE = res.add("id", "night_toggle", ("bag", []))
    R_STYLE_DAY = res.add(
        "style",
        "Theme.Day",
        (
            "bag",
            [
                (R_ATTR_PRIMARY, ("ref", R_COLOR_PRIMARY)),
                (R_ATTR_SURFACE, ("ref", R_COLOR_SURFACE)),
                (R_ATTR_TEXT, ("ref", R_COLOR_TEXT)),
                (R_ATTR_DIVIDER, ("attr", R_ATTR_PRIMARY)),
                (R_ATTR_RADIUS, ("ref", R_DIMEN_RADIUS)),
            ],
        ),
    )
    R_STYLE_NIGHT = res.add(
        "style",
        "Theme.Night",
        (
            "bag",
            [
                (R_ATTR_PRIMARY, ("ref", R_COLOR_ACCENT_NIGHT)),
                (R_ATTR_SURFACE, ("ref", R_COLOR_SURFACE_NIGHT)),
                (R_ATTR_TEXT, ("ref", R_COLOR_TEXT_NIGHT)),
                (R_ATTR_DIVIDER, ("attr", R_ATTR_PRIMARY)),
                (R_ATTR_RADIUS, ("ref", R_DIMEN_RADIUS)),
            ],
            R_STYLE_DAY,
        ),
    )
    R_STYLE_APP = res.add(
        "style",
        "Theme.App",
        (
            "bag",
            [
                (R_ATTR_PRIMARY, ("ref", R_COLOR_PRIMARY)),
                (R_ATTR_DIVIDER, ("attr", R_ATTR_PRIMARY)),
            ],
            R_STYLE_DAY,
        ),
    )

    # Night-qualified color values (the runtime resolves the default config;
    # the night chunks make the table realistic for tools that honour them).
    night_cfg = config_bytes(night=True)
    res.variant(R_COLOR_PRIMARY, night_cfg, ("color", 0xFF64B5F6))
    res.variant(R_COLOR_SURFACE, night_cfg, ("color", 0xFF121212))
    res.variant(R_COLOR_TEXT, night_cfg, ("color", 0xFFE0E0E0))

    assert (R_STYLE_DAY, R_STYLE_NIGHT, R_STYLE_APP) == (0x7F070000, 0x7F070001, 0x7F070002)
    assert (R_ID_PALETTE, R_ID_BADGE, R_ID_TOGGLE) == (0x7F060002, 0x7F060003, 0x7F060004)

    d = LayoutDoc()
    d.add(
        "LinearLayout",
        [
            ("id", "id", R_ID_ROOT),
            ("orientation", "int", 1),
            ("padding", "str", "16dp"),
            W("match_parent"),
            H("match_parent"),
        ],
        [
            (
                "TextView",
                [
                    ("id", "id", R_ID_TITLE),
                    ("text", "ref", R_STR_TITLE),
                    ("textColor", "ref", R_COLOR_PRIMARY),
                ],
                [],
            ),
            (
                "TextView",
                [
                    ("id", "id", R_ID_PALETTE),
                    ("text", "ref", R_STR_DAY),
                    W("match_parent"),
                    H("wrap_content"),
                ],
                [],
            ),
            (
                "CheckBox",
                [
                    ("id", "id", R_ID_TOGGLE),
                    ("text", "ref", R_STR_TOGGLE),
                    ("checked", "bool", False),
                    W("wrap_content"),
                    H("wrap_content"),
                ],
                [],
            ),
        ],
    )
    layout = d.bytes()

    sources = {
        "com/example/m7theme/ThemedBadgeView.java": '''package com.example.m7theme;

import android.content.Context;
import android.content.res.Resources;
import android.content.res.TypedArray;
import android.view.View;

public class ThemedBadgeView extends View {
    static final int ATTR_COLOR_PRIMARY = 0x7f010000;
    static final int ATTR_BADGE_RADIUS = 0x7f010004;

    private int accent;
    private int radius;

    public ThemedBadgeView(Context context) {
        super(context);
    }

    public void applyTheme(Resources res, int styleId) {
        Resources.Theme theme = res.newTheme();
        theme.applyStyle(styleId, true);
        TypedArray a = theme.obtainStyledAttributes(new int[] {
                ATTR_COLOR_PRIMARY, ATTR_BADGE_RADIUS });
        accent = a.getColor(0, 0);
        radius = a.getDimensionPixelSize(1, 0);
        a.recycle();
    }

    public int getAccent() {
        return accent;
    }

    public int getRadius() {
        return radius;
    }
}
''',
        "com/example/m7theme/ThemeActivity.java": '''package com.example.m7theme;

import android.app.Activity;
import android.content.res.Resources;
import android.content.res.TypedArray;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.CheckBox;
import android.widget.LinearLayout;
import android.widget.TextView;

public class ThemeActivity extends Activity {
    static final String TAG = "M7Theme";
    static final int ATTR_COLOR_PRIMARY = 0x7f010000;
    static final int ATTR_COLOR_SURFACE = 0x7f010001;
    static final int ATTR_TEXT_COLOR = 0x7f010002;
    static final int ATTR_DIVIDER = 0x7f010003;
    static final int ATTR_BADGE_RADIUS = 0x7f010004;
    static final int STYLE_DAY = 0x7f070000;
    static final int STYLE_NIGHT = 0x7f070001;
    static final int STYLE_APP = 0x7f070002;
    static final int ID_PALETTE = 0x7f060002;
    static final int ID_BADGE = 0x7f060003;
    static final int ID_NIGHT = 0x7f060004;

    private TextView palette;
    private ThemedBadgeView badge;
    private boolean night;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(0x7f050000);
        palette = (TextView) findViewById(ID_PALETTE);
        LinearLayout root = (LinearLayout) findViewById(0x7f060000);
        badge = new ThemedBadgeView(this);
        badge.setId(ID_BADGE);
        root.addView(badge);
        final CheckBox toggle = (CheckBox) findViewById(ID_NIGHT);
        toggle.setOnClickListener(new View.OnClickListener() {
            public void onClick(View v) {
                night = !night;
                toggle.setChecked(night);
                applyPalette(night ? "night" : "day", night ? STYLE_NIGHT : STYLE_DAY);
            }
        });
        applyPalette("day", STYLE_DAY);
        Log.i(TAG, "theme ready");
    }

    private void applyPalette(String name, int styleId) {
        Resources res = getResources();
        Resources.Theme theme = res.newTheme();
        theme.applyStyle(styleId, true);
        TypedArray a = theme.obtainStyledAttributes(new int[] {
                ATTR_COLOR_PRIMARY, ATTR_COLOR_SURFACE, ATTR_TEXT_COLOR,
                ATTR_DIVIDER, ATTR_BADGE_RADIUS });
        int primary = a.getColor(0, 0);
        int surface = a.getColor(1, 0);
        int text = a.getColor(2, 0);
        int divider = a.getColor(3, 0);
        int radius = a.getDimensionPixelSize(4, 0);
        a.recycle();
        badge.applyTheme(res, styleId);
        palette.setText(name + " surface=" + hex(surface) + " text=" + hex(text)
                + " accent=" + hex(primary) + " radius=" + radius);
        Log.i(TAG, "palette=" + name + " surface=" + hex(surface) + " text=" + hex(text)
                + " accent=" + hex(primary) + " divider=" + hex(divider)
                + " radius=" + radius + " badge=" + hex(badge.getAccent()));
    }

    private static String hex(int v) {
        String s = Integer.toHexString(v);
        while (s.length() < 8) {
            s = "0" + s;
        }
        return s;
    }
}
''',
    }

    write_apk(
        "m7_theme_dark",
        "com.example.m7theme",
        "M7 Theme Dark",
        ".ThemeActivity",
        [],
        res,
        {"res/layout/activity_theme.xml": layout},
        sources,
    )


# ---------------------------------------------------------------------------
# 5) m7_multi_layout.apk


def build_multi_layout():
    res = ResTable("com.example.m7multi", ["string", "color", "dimen", "layout", "id", "drawable"])
    res.add("string", "app_name", ("string", "M7 Multi Layout"))
    R_STR_TITLE = res.add("string", "title", ("string", "Multi Layout"))
    R_STR_PORTRAIT = res.add("string", "body_portrait", ("string", "Portrait body"))
    R_STR_SHARED = res.add("string", "body_shared", ("string", "Shared body"))
    R_STR_ACTION = res.add("string", "action", ("string", "Action"))
    R_STR_DONE = res.add("string", "action_done", ("string", "Action clicked"))
    R_STR_LAND = res.add("string", "extra_land", ("string", "Landscape body"))
    R_STR_TABLET = res.add("string", "extra_tablet", ("string", "Tablet body"))
    R_STR_PANEL = res.add("string", "drawable_panel", ("string", "res/drawable/panel_bg.xml"))
    R_STR_SELECTOR = res.add("string", "color_selector", ("string", "res/color/button_text.xml"))
    R_COLOR_PANEL = res.add("color", "panel", ("color", 0xFFE3F2FD))
    R_COLOR_PRIMARY = res.add("color", "primary", ("color", 0xFF1565C0))
    R_COLOR_TEXT = res.add("color", "text_default", ("color", 0xFF0D47A1))
    R_COLOR_PRESSED = res.add("color", "text_pressed", ("color", 0xFFFFFFFF))
    res.add("dimen", "gap", ("dimen", 12.0, UNIT_DIP))
    R_LAYOUT_MAIN = res.add("layout", "activity_main", ("string", "res/layout/activity_main.xml"))
    R_LAYOUT_HEADER = res.add("layout", "header", ("string", "res/layout/header.xml"))
    R_LAYOUT_MERGE = res.add("layout", "body_merge", ("string", "res/layout/body_merge.xml"))
    R_LAYOUT_FOOTER = res.add("layout", "footer", ("string", "res/layout/footer.xml"))
    R_ID_ROOT = res.add("id", "root", ("bag", []))
    R_ID_HEADER = res.add("id", "header", ("bag", []))
    R_ID_HEADER_TITLE = res.add("id", "header_title", ("bag", []))
    R_ID_BODY_ONE = res.add("id", "body_one", ("bag", []))
    R_ID_BODY_TWO = res.add("id", "body_two", ("bag", []))
    R_ID_FOOTER = res.add("id", "footer", ("bag", []))
    R_ID_FOOTER_BUTTON = res.add("id", "footer_button", ("bag", []))
    R_ID_FOOTER_ROOT = res.add("id", "footer_root", ("bag", []))
    R_ID_EXTRA = res.add("id", "extra", ("bag", []))
    R_ID_HEADER_ROOT = res.add("id", "header_root", ("bag", []))
    R_ID_HEADER_INCLUDE = res.add("id", "header_include", ("bag", []))
    R_DRAWABLE_PANEL = res.add("drawable", "panel_bg", ("string", "res/drawable/panel_bg.xml"))

    land_cfg = config_bytes(landscape=True)
    sw_cfg = config_bytes(sw_dp=600)
    res.variant(R_LAYOUT_MAIN, land_cfg, ("string", "res/layout-land/activity_main.xml"))
    res.variant(R_LAYOUT_MAIN, sw_cfg, ("string", "res/layout-sw600dp/activity_main.xml"))

    assert (R_LAYOUT_MAIN, R_ID_ROOT, R_ID_FOOTER_BUTTON, R_ID_EXTRA) == (
        0x7F040000,
        0x7F050000,
        0x7F050006,
        0x7F050008,
    )

    def header_doc():
        d = LayoutDoc()
        d.add(
            "LinearLayout",
            [
                ("id", "id", R_ID_HEADER_ROOT),
                ("orientation", "int", 1),
                W("match_parent"),
                H("wrap_content"),
            ],
            [
                (
                    "TextView",
                    [
                        ("id", "id", R_ID_HEADER_TITLE),
                        ("text", "ref", R_STR_TITLE),
                        ("textColor", "ref", R_COLOR_PRIMARY),
                    ],
                    [],
                )
            ],
        )
        return d.bytes()

    d = LayoutDoc()
    d.add(
        "merge",
        [],
        [
            (
                "TextView",
                [
                    ("id", "id", R_ID_BODY_ONE),
                    ("text", "ref", R_STR_PORTRAIT),
                    W("match_parent"),
                    H("wrap_content"),
                ],
                [],
            ),
            (
                "TextView",
                [
                    ("id", "id", R_ID_BODY_TWO),
                    ("text", "ref", R_STR_SHARED),
                    W("match_parent"),
                    H("wrap_content"),
                ],
                [],
            ),
        ],
    )
    merge_layout = d.bytes()

    d = LayoutDoc()
    d.add(
        "LinearLayout",
        [
            ("id", "id", R_ID_FOOTER_ROOT),
            ("orientation", "int", 0),
            W("match_parent"),
            H("wrap_content"),
        ],
        [
            (
                "Button",
                [
                    ("id", "id", R_ID_FOOTER_BUTTON),
                    ("text", "ref", R_STR_ACTION),
                    W("wrap_content"),
                    H("wrap_content"),
                ],
                [],
            )
        ],
    )
    footer_layout = d.bytes()

    def main_doc(horizontal, extra_res=None):
        attrs = [
            ("id", "id", R_ID_ROOT),
            ("orientation", "int", 0 if horizontal else 1),
            ("padding", "str", "12dp"),
            W("match_parent"),
            H("match_parent"),
        ]
        children = [
            (
                "include",
                [
                    ("layout", "ref", R_LAYOUT_HEADER),
                    ("id", "id", R_ID_HEADER),
                ],
                [],
            ),
            ("include", [("layout", "ref", R_LAYOUT_MERGE)], []),
        ]
        if extra_res is not None:
            children.append(
                (
                    "TextView",
                    [
                        ("id", "id", R_ID_EXTRA),
                        ("text", "ref", extra_res),
                        W("match_parent"),
                        H("wrap_content"),
                    ],
                    [],
                )
            )
        children.append(
            (
                "include",
                [
                    ("layout", "ref", R_LAYOUT_FOOTER),
                    ("id", "id", R_ID_FOOTER),
                ],
                [],
            )
        )
        d = LayoutDoc()
        d.add("LinearLayout", attrs, children)
        return d.bytes()

    main_portrait = main_doc(False)
    main_land = main_doc(True, R_STR_LAND)
    main_sw600 = main_doc(True, R_STR_TABLET)

    sources = {
        "com/example/m7multi/MultiActivity.java": '''package com.example.m7multi;

import android.app.Activity;
import android.content.res.ColorStateList;
import android.graphics.drawable.ColorDrawable;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.TextView;

public class MultiActivity extends Activity {
    static final String TAG = "M7Multi";
    static final int STATE_PRESSED = 0x010100a7;
    static final int COLOR_PANEL = 0x7f020000;
    static final int COLOR_TEXT_DEFAULT = 0x7f020002;
    static final int COLOR_TEXT_PRESSED = 0x7f020003;
    static final int ID_FOOTER_BUTTON = 0x7f050006;
    static final int ID_EXTRA = 0x7f050008;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(0x7f040000);
        final Button action = (Button) findViewById(ID_FOOTER_BUTTON);
        final ColorStateList colors = new ColorStateList(
                new int[][] { new int[] { STATE_PRESSED }, new int[0] },
                new int[] { getColor(COLOR_TEXT_PRESSED), getColor(COLOR_TEXT_DEFAULT) });
        action.setTextColor(colors);
        final ColorDrawable panel = new ColorDrawable(getColor(COLOR_PANEL));
        action.setBackgroundDrawable(panel);
        action.setOnClickListener(new View.OnClickListener() {
            int clicks = 0;

            public void onClick(View v) {
                clicks++;
                action.setText("Action clicked " + clicks);
                Log.i(TAG, "action clicked count=" + clicks
                        + " pressed=" + hex(colors.getColorForState(new int[] { STATE_PRESSED }, 0))
                        + " default=" + hex(colors.getColorForState(new int[0], 0))
                        + " bg=" + hex(panel.getColor()));
            }
        });
        TextView extra = (TextView) findViewById(ID_EXTRA);
        Log.i(TAG, "layout default action=" + action.getText() + " variant="
                + (extra == null ? "portrait" : "alternate"));
    }

    private static String hex(int v) {
        String s = Integer.toHexString(v);
        while (s.length() < 8) {
            s = "0" + s;
        }
        return s;
    }
}
''',
    }

    raw_files = {
        "res/drawable/panel_bg.xml": '''<?xml version="1.0" encoding="utf-8"?>
<shape xmlns:android="http://schemas.android.com/apk/res/android" android:shape="rectangle">
    <solid android:color="#FFE3F2FD"/>
    <corners android:radius="8dp"/>
</shape>
''',
        "res/color/button_text.xml": '''<?xml version="1.0" encoding="utf-8"?>
<selector xmlns:android="http://schemas.android.com/apk/res/android">
    <item android:state_pressed="true" android:color="#FFFFFFFF"/>
    <item android:color="#FF0D47A1"/>
</selector>
''',
    }

    write_apk(
        "m7_multi_layout",
        "com.example.m7multi",
        "M7 Multi Layout",
        ".MultiActivity",
        [],
        res,
        {
            "res/layout/activity_main.xml": main_portrait,
            "res/layout-land/activity_main.xml": main_land,
            "res/layout-sw600dp/activity_main.xml": main_sw600,
            "res/layout/header.xml": header_doc(),
            "res/layout/body_merge.xml": merge_layout,
            "res/layout/footer.xml": footer_layout,
        },
        sources,
        raw_files=raw_files,
    )


BUILDERS = {
    "m7_notes": build_notes,
    "m7_settings": build_settings,
    "m7_news": build_news,
    "m7_theme_dark": build_theme_dark,
    "m7_multi_layout": build_multi_layout,
}


def main(argv):
    names = argv[1:] or list(BUILDERS)
    for name in names:
        if name not in BUILDERS:
            print(f"unknown fixture {name!r}; known: {', '.join(BUILDERS)}", file=sys.stderr)
            return 2
        BUILDERS[name]()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
