#!/usr/bin/env python3
"""Build tests/fixtures/native_lib_demo.apk from scratch.

The APK is a minimal Android 17 (SDK 37) package used by the M4 native
library tests. It carries a binary AXML manifest plus synthetic ELF stubs
under lib/<abi>/ (no real code, execution is out of scope for the runtime):

  AndroidManifest.xml                      binary AXML (com.example.native_lib_demo)
  lib/arm64-v8a/libnative_demo.so          64-bit aarch64 ELF header stub
  lib/arm64-v8a/libnotelf.so               plain text (refusal fixture)
  lib/arm64-v8a/README.txt                 non-.so entry (ignored)
  lib/arm64-v8a/nested/libdeep.so          nested entry (ignored)
  lib/arm64-v8a/                           directory entry (ignored)
  lib/armeabi-v7a/libnative_demo.so        32-bit arm ELF header stub
  lib/x86_64/libnative_demo.so             64-bit x86_64 ELF header stub
  lib/../evil.so                           traversal bait (ignored)

Usage: python scripts/build_native_lib_apk.py
"""

import struct
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT_APK = ROOT / "tests" / "fixtures" / "native_lib_demo.apk"

PACKAGE = "com.example.native_lib_demo"
ACTIVITY = ".MainActivity"
APP_LABEL = "Native Lib Demo"
NO_INDEX = 0xFFFFFFFF
UTF8_FLAG = 0x00000100
TYPE_STRING = 0x03
TYPE_INT_DEC = 0x10
TYPE_INT_BOOLEAN = 0x12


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
    def __init__(self):
        self.strings = []
        self.chunks = []

    def s(self, value):
        if value not in self.strings:
            self.strings.append(value)
        return self.strings.index(value)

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
            "<IIHHHHHH", NO_INDEX, name_idx, 20, 20, len(attrs), 0, 0, 0
        )
        chunk += body
        self.chunks.append(bytes(chunk))

    def end(self, name):
        self.chunks.append(
            struct.pack("<HHIIIII", 0x0103, 16, 24, 1, NO_INDEX, NO_INDEX, self.s(name))
        )

    def bytes(self):
        payload = string_pool(self.strings) + b"".join(self.chunks)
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


def elf_stub(bits, machine, total_size=1024):
    """Synthetic ET_DYN ELF header with zero padding; no real code."""
    ident = bytes([0x7F, ord("E"), ord("L"), ord("F"), 2 if bits == 64 else 1, 1, 1, 0])
    ident += b"\0" * 8
    if bits == 64:
        header = ident + struct.pack(
            "<HHIQQQIHHHHHH", 3, machine, 1, 0, 64, 0, 0, 64, 56, 0, 64, 0, 0
        )
    else:
        header = ident + struct.pack(
            "<HHIIIIIHHHHHH", 3, machine, 1, 0, 52, 0, 0, 52, 32, 0, 40, 0, 0
        )
    assert len(header) == (64 if bits == 64 else 52)
    return header + b"\0" * (total_size - len(header))


def main():
    manifest = build_manifest()
    OUT_APK.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(OUT_APK, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("AndroidManifest.xml", manifest)
        z.writestr("lib/arm64-v8a/libnative_demo.so", elf_stub(64, 183))
        z.writestr("lib/arm64-v8a/libnotelf.so", b"this is not an ELF shared library\n")
        z.writestr("lib/arm64-v8a/README.txt", b"not a shared library\n")
        z.writestr("lib/arm64-v8a/nested/libdeep.so", elf_stub(64, 183))
        zi = zipfile.ZipInfo("lib/arm64-v8a/")
        z.writestr(zi, b"")
        z.writestr("lib/armeabi-v7a/libnative_demo.so", elf_stub(32, 40, 512))
        z.writestr("lib/x86_64/libnative_demo.so", elf_stub(64, 62))
        z.writestr("lib/../evil.so", elf_stub(64, 183))
    print(f"wrote {OUT_APK} ({OUT_APK.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
