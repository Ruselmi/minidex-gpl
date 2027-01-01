#!/usr/bin/env python3
"""Build synthetic AXML manifests and APKs for the manifest edge-case tests.

Produces tests/fixtures/manifest_edge_*.apk.  Run from the runtime directory:
    python scripts/build_manifest_edge.py
"""

import os
import struct
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURES = os.path.join(HERE, "..", "tests", "fixtures")


def u16(v):
    return struct.pack("<H", v)


def u32(v):
    return struct.pack("<I", v)


def string_pool(strings):
    """UTF-16 string pool (flags=0), matching the runtime's AXML reader."""
    data = bytearray()
    offsets = []
    for s in strings:
        offsets.append(len(data))
        units = s.encode("utf-16-le")
        data += u16(len(units) // 2)
        data += units
        data += u16(0)
    while len(data) % 4:
        data.append(0)
    header_size = 28
    strings_start = header_size + 4 * len(strings)
    size = strings_start + len(data)
    out = bytearray()
    out += u16(0x0001)
    out += u16(header_size)
    out += u32(size)
    out += u32(len(strings))
    out += u32(0)
    out += u32(0)  # flags: UTF-16
    out += u32(strings_start)
    out += u32(0)
    for o in offsets:
        out += u32(o)
    out += data
    return bytes(out)


class Elem:
    def __init__(self, name, attrs=(), children=()):
        self.name = name
        self.attrs = list(attrs)
        self.children = list(children)


def S(v):
    return ("S", v)


def I(v):
    return ("I", v)


def B(v):
    return ("B", v)


def collect_strings(node, out):
    def add(s):
        if s not in out:
            out.append(s)

    add(node.name)
    for an, (_, av) in node.attrs:
        add(an)
        if isinstance(av, str):
            add(av)
    for child in node.children:
        collect_strings(child, out)


def build_manifest(root):
    strings = []
    collect_strings(root, strings)
    idx = {s: i for i, s in enumerate(strings)}

    def start_elem(node):
        attrs = node.attrs
        size = 16 + 20 + 20 * len(attrs)
        c = bytearray()
        c += u16(0x0102)
        c += u16(16)
        c += u32(size)
        c += u32(0)
        c += u32(0xFFFFFFFF)
        c += u32(0xFFFFFFFF)
        c += u32(idx[node.name])
        c += u16(20)  # attributeStart
        c += u16(20)  # attributeSize
        c += u16(len(attrs))
        c += u16(0)
        c += u16(0)
        c += u16(0)
        for an, (kind, av) in attrs:
            c += u32(0xFFFFFFFF)
            c += u32(idx[an])
            c += u32(0xFFFFFFFF)
            c += u16(8)
            c += b"\x00"
            if kind == "S":
                c += b"\x03"
                c += u32(idx[av])
            elif kind == "I":
                c += b"\x10"
                c += u32(av)
            elif kind == "B":
                c += b"\x12"
                c += u32(1 if av else 0)
            else:
                raise ValueError(kind)
        return bytes(c)

    def end_elem(name):
        c = bytearray()
        c += u16(0x0103)
        c += u16(16)
        c += u32(24)
        c += u32(0)
        c += u32(0xFFFFFFFF)
        c += u32(0xFFFFFFFF)
        c += u32(idx[name])
        return bytes(c)

    def emit(node):
        out = bytearray()
        out += start_elem(node)
        for child in node.children:
            out += emit(child)
        out += end_elem(node.name)
        return bytes(out)

    body = emit(root)
    pool = string_pool(strings)
    total = 8 + len(pool) + len(body)
    out = bytearray()
    out += u16(0x0003)
    out += u16(8)
    out += u32(total)
    out += pool
    out += body
    return bytes(out)


def activity(name, *, exported=None, attrs=(), children=()):
    a = []
    if name is not None:
        a.append(("name", S(name)))
    if exported is not None:
        a.append(("exported", B(exported)))
    a.extend(attrs)
    return Elem("activity", a, children)


def intent_filter(actions, categories=()):
    kids = []
    for act in actions:
        kids.append(Elem("action", [("name", S(act))]))
    for cat in categories:
        kids.append(Elem("category", [("name", S(cat))]))
    return Elem("intent-filter", [], kids)


MAIN = "android.intent.action.MAIN"
LAUNCHER = "android.intent.category.LAUNCHER"
VIEW = "android.intent.action.VIEW"


def manifest_node(package, *, label=None, uses_sdk=None, version_code=None,
                  version_name=None, children=()):
    attrs = [("package", S(package))]
    if version_code is not None:
        attrs.append(("versionCode", I(version_code)))
    if version_name is not None:
        attrs.append(("versionName", S(version_name)))
    kids = []
    if uses_sdk is not None:
        min_sdk, target_sdk = uses_sdk
        sdk_attrs = []
        if min_sdk is not None:
            sdk_attrs.append(("minSdkVersion", I(min_sdk)))
        if target_sdk is not None:
            sdk_attrs.append(("targetSdkVersion", I(target_sdk)))
        kids.append(Elem("uses-sdk", sdk_attrs))
    app_children = list(children)
    app_attrs = []
    if label is not None:
        app_attrs.append(("label", S(label)))
    kids.append(Elem("application", app_attrs, app_children))
    return Elem("manifest", attrs, kids)


def write_apk(name, manifest_bytes, *, extra_entries=(), include_manifest=True):
    path = os.path.join(FIXTURES, name)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as zf:
        if include_manifest:
            zf.writestr("AndroidManifest.xml", manifest_bytes)
        zf.writestr("classes.dex", b"dex\n041\x00")
        for entry_name, data in extra_entries:
            zf.writestr(entry_name, data)
    print("wrote", os.path.relpath(path, HERE))


def build_good_fixtures():
    # 1. activity-alias launcher: the alias carries MAIN+LAUNCHER, the real
    #    activity has no intent filter.
    axml = build_manifest(manifest_node(
        "com.example.alias",
        label="Alias Demo",
        uses_sdk=(37, 37),
        children=[
            activity(".RealActivity"),
            Elem("activity-alias", [
                ("name", S(".LauncherAlias")),
                ("targetActivity", S(".RealActivity")),
                ("exported", B(True)),
            ], [intent_filter([MAIN], [LAUNCHER])]),
        ],
    ))
    write_apk("manifest_edge_alias.apk", axml)

    # 2. Multiple activities, only one MAIN+LAUNCHER.  `Second` has MAIN
    #    without LAUNCHER, `Viewer` has a non-MAIN action plus LAUNCHER.
    axml = build_manifest(manifest_node(
        "com.example.multi",
        label="Multi",
        uses_sdk=(37, 37),
        children=[
            activity(".SettingsActivity"),
            activity(".SecondActivity",
                     children=[intent_filter([MAIN])]),
            activity(".MainActivity",
                     children=[intent_filter([MAIN], [LAUNCHER])]),
            activity(".ViewerActivity",
                     children=[intent_filter([VIEW], [LAUNCHER])]),
        ],
    ))
    write_apk("manifest_edge_multi.apk", axml)

    # 3. Relative and fully-qualified activity names.
    axml = build_manifest(manifest_node(
        "com.example.names",
        label="Names",
        uses_sdk=(37, 37),
        children=[
            activity(".RelativeActivity"),
            activity("BareActivity"),
            activity(".sub.NestedActivity"),
            activity("com.other.FullyQualifiedActivity",
                     children=[intent_filter([MAIN], [LAUNCHER])]),
            Elem("activity-alias", [
                ("name", S("AliasToOther")),
                ("targetActivity", S("com.other.FullyQualifiedActivity")),
            ]),
        ],
    ))
    write_apk("manifest_edge_names.apk", axml)

    # 4. Missing / explicit exported attributes.  One attribute uses the
    #    `android:` prefix to exercise local-name matching.
    axml = build_manifest(manifest_node(
        "com.example.export",
        label="Export",
        uses_sdk=(37, 37),
        children=[
            activity(".NoExportActivity",
                     children=[intent_filter([MAIN], [LAUNCHER])]),
            activity(".TrueActivity", exported=True),
            activity(".FalseActivity",
                     attrs=[("android:exported", B(False))]),
            Elem("service", [("name", S(".NoExportService"))]),
            Elem("receiver", [("name", S(".NoExportReceiver")),
                              ("exported", B(True))]),
        ],
    ))
    write_apk("manifest_edge_noexport.apk", axml)

    # 5. Unicode application label, including a supplementary-plane emoji.
    label = "Caf\u00e9 \u2615 \u65e5\u672c\u8a9e \U0001F680"
    axml = build_manifest(manifest_node(
        "com.example.unicode",
        label=label,
        uses_sdk=(37, 37),
        children=[
            activity(".MainActivity",
                     children=[intent_filter([MAIN], [LAUNCHER])]),
        ],
    ))
    write_apk("manifest_edge_unicode.apk", axml)

    # 6. Missing uses-sdk: min/target sdk must surface as None.
    axml = build_manifest(manifest_node(
        "com.example.nosdk",
        label="No SDK",
        uses_sdk=None,
        version_code=3,
        version_name="0.3",
        children=[
            activity(".MainActivity",
                     children=[intent_filter([MAIN], [LAUNCHER])]),
        ],
    ))
    write_apk("manifest_edge_nosdk.apk", axml)


def build_bad_fixtures():
    # Plain text XML, not AXML at all.
    write_apk(
        "manifest_edge_plainxml.apk",
        b'<?xml version="1.0"?><manifest package="com.example.plain"/>',
    )

    # Truncated inside the string pool data.  Chunk/document sizes are patched
    # to match the truncated length so the parser reaches the string table and
    # reports the short string; truncating at a chunk boundary instead is
    # silently accepted by the current parser (see notes/manifest-edge.md).
    good = build_manifest(manifest_node(
        "com.example.trunc",
        uses_sdk=(37, 37),
        label="Truncated",
        children=[
            activity(".MainActivity",
                     children=[intent_filter([MAIN], [LAUNCHER])]),
        ],
    ))
    count = struct.unpack_from("<I", good, 8 + 8)[0]
    cut = 8 + 28 + 4 * count + 4
    trunc = bytearray(good[:cut])
    trunc[4:8] = u32(len(trunc))
    trunc[12:16] = u32(len(trunc) - 8)
    write_apk("manifest_edge_truncated.apk", bytes(trunc))

    # String pool claims many strings so its offset table runs past the chunk.
    pool = bytearray(string_pool(["a", "b"]))
    pool[8:12] = u32(1000)  # stringCount
    axml = u16(0x0003) + u16(8) + u32(8 + len(pool)) + bytes(pool)
    write_apk("manifest_edge_badpool.apk", axml)

    # Valid string pool followed by a start-element chunk whose declared size
    # is smaller than its attribute table, and whose attribute count is huge.
    strings = ["manifest", "package", "com.example.badattr", "activity"]
    pool = string_pool(strings)
    elem = bytearray()
    elem += u16(0x0102)
    elem += u16(16)
    elem += u32(36)
    elem += u32(0)
    elem += u32(0xFFFFFFFF)
    elem += u32(0xFFFFFFFF)
    elem += u32(strings.index("manifest"))
    elem += u16(20)
    elem += u16(20)
    elem += u16(50)  # attributeCount far beyond the chunk
    elem += u16(0) + u16(0) + u16(0)
    axml = u16(0x0003) + u16(8) + u32(8 + len(pool) + len(elem)) + pool + bytes(elem)
    write_apk("manifest_edge_badattr.apk", axml)

    # APK with no AndroidManifest.xml entry at all.
    write_apk("manifest_edge_nomanifest.apk", b"", include_manifest=False)


def main():
    os.makedirs(FIXTURES, exist_ok=True)
    build_good_fixtures()
    build_bad_fixtures()


if __name__ == "__main__":
    main()
