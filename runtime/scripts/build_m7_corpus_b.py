#!/usr/bin/env python3
"""Build the five M7.6B realistic APK fixtures from scratch.

Fixtures (all Android 17 / SDK 37, javac --release 8 + D8 container v041):

  m7b_todo.apk       checklist with CheckBox toggles, counters, Reset/All
  m7b_calculator.apk keypad buttons + TextView with a +-*/ evaluator
  m7b_login.apk      EditText validation, button, Intent extras -> second Activity
  m7b_gallery.apk    two LinearLayout rows of ImageViews, assets, click highlight
  m7b_tabs.apk       tab buttons switching content panels via visibility

Each APK carries AndroidManifest.xml, classes.dex, resources.arsc and binary
AXML layouts under res/layout/. The gallery fixture also ships assets/ and
res/drawable PNG files.

Usage: python scripts/build_m7_corpus_b.py
"""

import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
JAVA_SRC = ROOT / "tests" / "java_src"
STUB_JAR = ROOT / "framework" / "android_stubs.jar"
FIXTURES = ROOT / "tests" / "fixtures"

# Res_value data types
TYPE_REFERENCE = 0x01
TYPE_STRING = 0x03
TYPE_INT_DEC = 0x10
TYPE_INT_BOOLEAN = 0x12

ENTRY_FLAG_COMPLEX = 0x0001

NO_INDEX = 0xFFFFFFFF
UTF8_FLAG = 0x100

ANDROID_NS = "http://schemas.android.com/apk/res/android"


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
        return struct.pack("<HHI", 0x0003, 8, 8 + len(payload)) + payload


def build_manifest(package, app_label, main_activity, extra_activities=()):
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
    x.start("application", [(None, "label", app_label, TYPE_STRING, x.s(app_label))])
    x.start(
        "activity",
        [
            (None, "name", main_activity, TYPE_STRING, x.s(main_activity)),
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
    for activity in extra_activities:
        x.start(
            "activity",
            [
                (None, "name", activity, TYPE_STRING, x.s(activity)),
                (None, "exported", None, TYPE_INT_BOOLEAN, 0),
            ],
        )
        x.end("activity")
    x.end("application")
    x.end("manifest")
    return x.bytes()


# ---------------------------------------------------------------------------
# resources.arsc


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


def type_chunk(type_id, entries):
    entry_count = len(entries)
    config = struct.pack("<I", 48) + b"\0" * 44
    header_size = 20 + len(config)
    offsets = []
    data = bytearray()
    for entry in entries:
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


def build_arsc(package, global_strings, types):
    """types: list of (type_name, entries).

    Each entry is (key, dtype, data) or ("complex", key, items, parent).
    """
    global_pool = string_pool(global_strings)
    type_names = [name for name, _ in types]
    key_strings = []
    for _, entries in types:
        for entry in entries:
            key = entry[1] if entry[0] == "complex" else entry[0]
            if key not in key_strings:
                key_strings.append(key)
    type_pool = string_pool(type_names)
    key_pool = string_pool(key_strings)

    body = bytearray()
    body += type_pool
    body += key_pool
    for type_id, (_, entries) in enumerate(types, start=1):
        body += type_spec(type_id, len(entries))
        serialized = []
        for entry in entries:
            if entry[0] == "complex":
                _, key, items, parent = entry
                serialized.append(complex_entry(key_strings.index(key), items, parent))
            else:
                key, dtype, data = entry
                serialized.append(simple_entry(key_strings.index(key), dtype, data))
        body += type_chunk(type_id, serialized)

    name_field = package.encode("utf-16-le")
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
    pkg += u32(0)
    pkg += body

    out = bytearray()
    out += struct.pack("<HHI", 0x0002, 12, 12 + len(global_pool) + len(pkg))
    out += u32(1)
    out += global_pool
    out += pkg
    return bytes(out)


# ---------------------------------------------------------------------------
# small PNG helper (gallery drawables)


def make_png(width, height, rgb):
    def chunk(tag, data):
        payload = tag + data
        return struct.pack(">I", len(data)) + payload + struct.pack(">I", zlib.crc32(payload) & 0xFFFFFFFF)

    raw = b"".join(b"\0" + bytes(rgb) * width for _ in range(height))
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )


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


def build_dex(src_dir, work):
    javac = shutil.which("javac")
    java = shutil.which("java")
    if not javac or not java:
        raise SystemExit("javac/java not found on PATH")
    if not STUB_JAR.is_file():
        raise SystemExit(f"missing stub jar: {STUB_JAR}")

    classes = work / "classes"
    dex_out = work / "dex"
    classes.mkdir(parents=True)
    dex_out.mkdir(parents=True)
    sources = sorted(src_dir.rglob("*.java"))
    if not sources:
        raise SystemExit(f"no Java sources under {src_dir}")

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


# ---------------------------------------------------------------------------
# attribute helpers


def ns_attr(name, raw, dtype, data):
    return (ANDROID_NS, name, raw, dtype, data)


def ref_attr(name, res_id):
    return ns_attr(name, None, TYPE_REFERENCE, res_id)


def str_attr(name, value, x):
    return ns_attr(name, value, TYPE_STRING, x.s(value))


def int_attr(name, value):
    return ns_attr(name, None, TYPE_INT_DEC, value)


def bool_attr(name, value):
    return ns_attr(name, None, TYPE_INT_BOOLEAN, 1 if value else 0)


def id_attr(res_id):
    return ns_attr("id", None, TYPE_REFERENCE, res_id)


# ---------------------------------------------------------------------------
# 1) m7b_todo.apk


def spec_todo():
    package = "com.example.m7btodo"
    strings = [
        "M7B Todo",
        "Todo List",
        "Buy milk",
        "Walk dog",
        "Write code",
        "Reset",
        "1/3 done",
        "All done",
    ]
    layout_path = "res/layout/activity_main.xml"
    global_strings = strings + [layout_path]
    S = {name: 0x7F010000 + i for i, name in enumerate(strings)}
    RES_LAYOUT = 0x7F020000
    ids = ["root", "title", "task1", "task2", "task3", "counter", "reset", "all"]
    ID = {name: 0x7F030000 + i for i, name in enumerate(ids)}
    types = [
        ("string", [(f"s{i}", TYPE_STRING, i) for i in range(len(strings))]),
        ("layout", [("activity_main", TYPE_STRING, len(strings))]),
        ("id", [(name, TYPE_INT_BOOLEAN, 0) for name in ids]),
    ]

    x = XmlBuilder()
    x.start_namespace("android", ANDROID_NS)
    x.start(
        "LinearLayout",
        [id_attr(ID["root"]), int_attr("orientation", 1)],
    )
    x.start(
        "TextView",
        [id_attr(ID["title"]), ref_attr("text", S["Todo List"])],
    )
    x.end("TextView")
    x.start(
        "CheckBox",
        [id_attr(ID["task1"]), ref_attr("text", S["Buy milk"])],
    )
    x.end("CheckBox")
    x.start(
        "CheckBox",
        [id_attr(ID["task2"]), ref_attr("text", S["Walk dog"])],
    )
    x.end("CheckBox")
    x.start(
        "CheckBox",
        [
            id_attr(ID["task3"]),
            ref_attr("text", S["Write code"]),
            bool_attr("checked", True),
        ],
    )
    x.end("CheckBox")
    x.start(
        "TextView",
        [id_attr(ID["counter"]), ref_attr("text", S["1/3 done"])],
    )
    x.end("TextView")
    x.start(
        "Button",
        [id_attr(ID["reset"]), ref_attr("text", S["Reset"])],
    )
    x.end("Button")
    x.start(
        "Button",
        [id_attr(ID["all"]), ref_attr("text", S["All done"])],
    )
    x.end("Button")
    x.end("LinearLayout")
    x.end_namespace("android", ANDROID_NS)

    return {
        "name": "m7b_todo",
        "src": "m7b_todo",
        "package": package,
        "label": "M7B Todo",
        "main": ".MainActivity",
        "manifest": build_manifest(package, "M7B Todo", ".MainActivity"),
        "arsc": build_arsc(package, global_strings, types),
        "files": {layout_path: x.bytes()},
    }


# ---------------------------------------------------------------------------
# 2) m7b_calculator.apk


def spec_calculator():
    package = "com.example.m7bcalc"
    strings = [
        "M7B Calculator",
        "0",
        "1",
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "8",
        "9",
        "+",
        "-",
        "*",
        "/",
        "C",
        "=",
    ]
    layout_path = "res/layout/activity_main.xml"
    global_strings = strings + [layout_path]
    S = {name: 0x7F010000 + i for i, name in enumerate(strings)}
    ids = ["root", "display"]
    ids += [f"btn{d}" for d in range(10)]
    ids += ["add", "sub", "mul", "div", "clear", "eq"]
    ID = {name: 0x7F030000 + i for i, name in enumerate(ids)}
    types = [
        ("string", [(f"s{i}", TYPE_STRING, i) for i in range(len(strings))]),
        ("layout", [("activity_main", TYPE_STRING, len(strings))]),
        ("id", [(name, TYPE_INT_BOOLEAN, 0) for name in ids]),
    ]

    def button(key, label):
        return [
            id_attr(ID[key]),
            ref_attr("text", S[label]),
        ]

    x = XmlBuilder()
    x.start_namespace("android", ANDROID_NS)
    x.start("LinearLayout", [id_attr(ID["root"]), int_attr("orientation", 1)])
    x.start(
        "TextView",
        [id_attr(ID["display"]), ref_attr("text", S["0"])],
    )
    x.end("TextView")
    rows = [
        [("btn7", "7"), ("btn8", "8"), ("btn9", "9"), ("div", "/")],
        [("btn4", "4"), ("btn5", "5"), ("btn6", "6"), ("mul", "*")],
        [("btn1", "1"), ("btn2", "2"), ("btn3", "3"), ("sub", "-")],
        [("clear", "C"), ("btn0", "0"), ("eq", "="), ("add", "+")],
    ]
    for row in rows:
        x.start("LinearLayout", [int_attr("orientation", 0)])
        for key, label in row:
            x.start("Button", button(key, label))
            x.end("Button")
        x.end("LinearLayout")
    x.end("LinearLayout")
    x.end_namespace("android", ANDROID_NS)

    return {
        "name": "m7b_calculator",
        "src": "m7b_calculator",
        "package": package,
        "label": "M7B Calculator",
        "main": ".MainActivity",
        "manifest": build_manifest(package, "M7B Calculator", ".MainActivity"),
        "arsc": build_arsc(package, global_strings, types),
        "files": {layout_path: x.bytes()},
    }


# ---------------------------------------------------------------------------
# 3) m7b_login.apk


def spec_login():
    package = "com.example.m7blogin"
    login_path = "res/layout/activity_login.xml"
    welcome_path = "res/layout/activity_welcome.xml"
    strings = [
        "M7B Login",
        "Sign in",
        "Email",
        "Password",
        "Log in",
        "Enter credentials",
        "Welcome",
        login_path,
        welcome_path,
    ]
    global_strings = list(strings)
    S = {name: 0x7F010000 + i for i, name in enumerate(strings)}
    layout_ids = [0x7F020000, 0x7F020001]
    login_ids = ["root", "title", "email", "password", "loginBtn", "status"]
    welcome_ids = ["wroot", "welcome"]
    all_ids = login_ids + welcome_ids
    ID = {name: 0x7F030000 + i for i, name in enumerate(all_ids)}
    types = [
        ("string", [(f"s{i}", TYPE_STRING, i) for i in range(len(strings))]),
        (
            "layout",
            [
                ("activity_login", TYPE_STRING, 7),
                ("activity_welcome", TYPE_STRING, 8),
            ],
        ),
        ("id", [(name, TYPE_INT_BOOLEAN, 0) for name in all_ids]),
    ]

    x = XmlBuilder()
    x.start_namespace("android", ANDROID_NS)
    x.start("LinearLayout", [id_attr(ID["root"]), int_attr("orientation", 1)])
    x.start("TextView", [id_attr(ID["title"]), ref_attr("text", S["Sign in"])])
    x.end("TextView")
    x.start(
        "EditText",
        [id_attr(ID["email"]), ref_attr("hint", S["Email"])],
    )
    x.end("EditText")
    x.start(
        "EditText",
        [id_attr(ID["password"]), ref_attr("hint", S["Password"])],
    )
    x.end("EditText")
    x.start("Button", [id_attr(ID["loginBtn"]), ref_attr("text", S["Log in"])])
    x.end("Button")
    x.start(
        "TextView",
        [id_attr(ID["status"]), ref_attr("text", S["Enter credentials"])],
    )
    x.end("TextView")
    x.end("LinearLayout")
    x.end_namespace("android", ANDROID_NS)

    y = XmlBuilder()
    y.start_namespace("android", ANDROID_NS)
    y.start("LinearLayout", [id_attr(ID["wroot"]), int_attr("orientation", 1)])
    y.start(
        "TextView",
        [id_attr(ID["welcome"]), ref_attr("text", S["Welcome"])],
    )
    y.end("TextView")
    y.end("LinearLayout")
    y.end_namespace("android", ANDROID_NS)

    return {
        "name": "m7b_login",
        "src": "m7b_login",
        "package": package,
        "label": "M7B Login",
        "main": ".LoginActivity",
        "manifest": build_manifest(
            package,
            "M7B Login",
            ".LoginActivity",
            extra_activities=[".WelcomeActivity"],
        ),
        "arsc": build_arsc(package, global_strings, types),
        "files": {
            login_path: x.bytes(),
            welcome_path: y.bytes(),
        },
    }


# ---------------------------------------------------------------------------
# 4) m7b_gallery.apk


def spec_gallery():
    package = "com.example.m7bgallery"
    layout_path = "res/layout/activity_main.xml"
    drawable_names = [
        "pic_cat",
        "pic_sunset",
        "pic_mountain",
        "pic_forest",
        "pic_ocean",
        "pic_desert",
    ]
    drawable_paths = [f"res/drawable/{n}.png" for n in drawable_names]
    strings = ["M7B Gallery", "Gallery", "Tap a photo", "selected=none"] + drawable_paths
    global_strings = strings + [layout_path]
    S = {name: 0x7F010000 + i for i, name in enumerate(strings)}
    ids = ["root", "title", "row1", "row2"]
    ids += [f"img{i}" for i in range(1, 7)]
    ids += ["caption", "selection"]
    ID = {name: 0x7F030000 + i for i, name in enumerate(ids)}
    types = [
        ("string", [(f"s{i}", TYPE_STRING, i) for i in range(len(strings))]),
        ("layout", [("activity_main", TYPE_STRING, len(strings))]),
        ("id", [(name, TYPE_INT_BOOLEAN, 0) for name in ids]),
        (
            "drawable",
            [(n, TYPE_STRING, 4 + i) for i, n in enumerate(drawable_names)],
        ),
    ]

    x = XmlBuilder()
    x.start_namespace("android", ANDROID_NS)
    x.start("LinearLayout", [id_attr(ID["root"]), int_attr("orientation", 1)])
    x.start("TextView", [id_attr(ID["title"]), ref_attr("text", S["Gallery"])])
    x.end("TextView")
    for row_i, row_id in enumerate(("row1", "row2")):
        x.start("LinearLayout", [id_attr(ID[row_id]), int_attr("orientation", 0)])
        for col in range(3):
            img_id = ID[f"img{row_i * 3 + col + 1}"]
            x.start(
                "ImageView",
                [
                    id_attr(img_id),
                    str_attr("layout_width", "48dp", x),
                    str_attr("layout_height", "48dp", x),
                ],
            )
            x.end("ImageView")
        x.end("LinearLayout")
    x.start(
        "TextView",
        [id_attr(ID["caption"]), ref_attr("text", S["Tap a photo"])],
    )
    x.end("TextView")
    x.start(
        "TextView",
        [id_attr(ID["selection"]), ref_attr("text", S["selected=none"])],
    )
    x.end("TextView")
    x.end("LinearLayout")
    x.end_namespace("android", ANDROID_NS)

    colors = [
        (240, 120, 60),
        (250, 180, 40),
        (90, 140, 200),
        (40, 160, 90),
        (30, 90, 200),
        (220, 200, 120),
    ]
    files = {layout_path: x.bytes()}
    for name, path, rgb in zip(drawable_names, drawable_paths, colors):
        files[path] = make_png(8, 8, rgb)
    files["assets/gallery/cat.txt"] = b"name=Cat\ncolor=f0783c\n"
    files["assets/gallery/sunset.txt"] = b"name=Sunset\ncolor=fab428\n"
    files["assets/gallery/mountain.txt"] = b"name=Mountain\ncolor=5a8cc8\n"

    return {
        "name": "m7b_gallery",
        "src": "m7b_gallery",
        "package": package,
        "label": "M7B Gallery",
        "main": ".MainActivity",
        "manifest": build_manifest(package, "M7B Gallery", ".MainActivity"),
        "arsc": build_arsc(package, global_strings, types),
        "files": files,
    }


# ---------------------------------------------------------------------------
# 5) m7b_tabs.apk


def spec_tabs():
    package = "com.example.m7btabs"
    layout_path = "res/layout/activity_main.xml"
    strings = [
        "M7B Tabs",
        "Home",
        "Search",
        "Profile",
        "Home panel",
        "Search panel",
        "Profile panel",
        "tab=home sel=1",
    ]
    global_strings = strings + [layout_path]
    S = {name: 0x7F010000 + i for i, name in enumerate(strings)}
    ids = [
        "root",
        "tab1",
        "tab2",
        "tab3",
        "panel1",
        "panel2",
        "panel3",
        "p1text",
        "p2text",
        "p3text",
        "status",
    ]
    ID = {name: 0x7F030000 + i for i, name in enumerate(ids)}
    types = [
        ("string", [(f"s{i}", TYPE_STRING, i) for i in range(len(strings))]),
        ("layout", [("activity_main", TYPE_STRING, len(strings))]),
        ("id", [(name, TYPE_INT_BOOLEAN, 0) for name in ids]),
    ]

    x = XmlBuilder()
    x.start_namespace("android", ANDROID_NS)
    x.start("LinearLayout", [id_attr(ID["root"]), int_attr("orientation", 1)])
    x.start("LinearLayout", [int_attr("orientation", 0)])
    for i, label in enumerate(("Home", "Search", "Profile")):
        x.start(
            "Button",
            [id_attr(ID[f"tab{i + 1}"]), ref_attr("text", S[label])],
        )
        x.end("Button")
    x.end("LinearLayout")
    panels = [
        ("panel1", "p1text", "Home panel", False),
        ("panel2", "p2text", "Search panel", True),
        ("panel3", "p3text", "Profile panel", True),
    ]
    for panel, text_id, label, gone in panels:
        attrs = [id_attr(ID[panel]), int_attr("orientation", 1)]
        if gone:
            attrs.append(str_attr("visibility", "gone", x))
        x.start("LinearLayout", attrs)
        x.start(
            "TextView",
            [id_attr(ID[text_id]), ref_attr("text", S[label])],
        )
        x.end("TextView")
        x.end("LinearLayout")
    x.start(
        "TextView",
        [id_attr(ID["status"]), ref_attr("text", S["tab=home sel=1"])],
    )
    x.end("TextView")
    x.end("LinearLayout")
    x.end_namespace("android", ANDROID_NS)

    return {
        "name": "m7b_tabs",
        "src": "m7b_tabs",
        "package": package,
        "label": "M7B Tabs",
        "main": ".MainActivity",
        "manifest": build_manifest(package, "M7B Tabs", ".MainActivity"),
        "arsc": build_arsc(package, global_strings, types),
        "files": {layout_path: x.bytes()},
    }


BUILDERS = [spec_todo, spec_calculator, spec_login, spec_gallery, spec_tabs]


def main():
    FIXTURES.mkdir(parents=True, exist_ok=True)
    for builder in BUILDERS:
        spec = builder()
        with tempfile.TemporaryDirectory(prefix=f"minidex-{spec['name']}-") as tmp:
            work = Path(tmp)
            dex = build_dex(JAVA_SRC / spec["src"], work)
            out_apk = FIXTURES / f"{spec['name']}.apk"
            with zipfile.ZipFile(out_apk, "w", zipfile.ZIP_DEFLATED) as z:
                z.writestr("AndroidManifest.xml", spec["manifest"])
                z.writestr("classes.dex", dex)
                z.writestr("resources.arsc", spec["arsc"])
                for path, data in spec["files"].items():
                    z.writestr(path, data)
            print(f"wrote {out_apk} ({out_apk.stat().st_size} bytes)")


if __name__ == "__main__":
    sys.exit(main())
