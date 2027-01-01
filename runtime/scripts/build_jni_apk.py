#!/usr/bin/env python3
"""Build tests/fixtures/jni_demo.apk from scratch.

A minimal Android 17 (SDK 37) app that exercises the JNI load-validation
layer (no native code is executed; the .so files carry real ELF section
headers, symbol tables, and string tables so the ELF parser can read them):

  AndroidManifest.xml                        binary AXML (com.example.jni)
  classes.dex                                com.example.jni.JniActivity
  lib/arm64-v8a/libjni_demo.so               ELF64 aarch64: .dynsym/.symtab
                                             with JNI_OnLoad, two Java_*
                                             entry points, a local helper func
                                             and a data symbol
  lib/armeabi-v7a/libjni_demo.so             ELF32 arm: JNI_OnLoad and one
                                             Java_* entry point

JniActivity calls System.loadLibrary("jni_demo") twice (succeeds), then
loadLibrary("jni_missing") (throws UnsatisfiedLinkError, caught), System.load
of a host file named by the MINIDEX_JNI_HOST_LIB env var (succeeds when set),
and System.load of an absent path (throws UnsatisfiedLinkError, caught).

Usage: python scripts/build_jni_apk.py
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
OUT_APK = ROOT / "tests" / "fixtures" / "jni_demo.apk"

PACKAGE = "com.example.jni"
ACTIVITY = ".JniActivity"
APP_LABEL = "JNI Demo"
MIN_SDK = 37
TARGET_SDK = 37
NO_INDEX = 0xFFFFFFFF
UTF8_FLAG = 0x00000100
TYPE_STRING = 0x03
TYPE_INT_DEC = 0x10
TYPE_INT_BOOLEAN = 0x12

JAVA_SOURCE = """\
package com.example.jni;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;

public class JniActivity extends Activity {
    private static final String TAG = "M4JNI";

    static native String nativeHello();
    static native int nativeAdd(int a, int b);

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        try {
            System.loadLibrary("jni_demo");
            Log.i(TAG, "loadLibrary:ok");
        } catch (UnsatisfiedLinkError e) {
            Log.i(TAG, "loadLibrary:error");
        }
        try {
            System.loadLibrary("jni_demo");
            Log.i(TAG, "loadAgain:ok");
        } catch (UnsatisfiedLinkError e) {
            Log.i(TAG, "loadAgain:error");
        }
        try {
            System.loadLibrary("jni_missing");
            Log.i(TAG, "missingLoad:bad");
        } catch (UnsatisfiedLinkError e) {
            Log.i(TAG, "missingLoad:ok");
        }
        String hostPath = System.getenv("MINIDEX_JNI_HOST_LIB");
        if (hostPath != null) {
            try {
                System.load(hostPath);
                Log.i(TAG, "loadHost:ok");
            } catch (UnsatisfiedLinkError e) {
                Log.i(TAG, "loadHost:error");
            }
        }
        try {
            System.load("/minidex/absent/libnope.so");
            Log.i(TAG, "loadAbsent:bad");
        } catch (UnsatisfiedLinkError e) {
            Log.i(TAG, "loadAbsent:ok");
        }
    }
}
"""


# ---------------------------------------------------------------------------
# Binary AXML manifest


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
            (None, "minSdkVersion", None, TYPE_INT_DEC, MIN_SDK),
            (None, "targetSdkVersion", None, TYPE_INT_DEC, TARGET_SDK),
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


# ---------------------------------------------------------------------------
# Synthetic shared objects with real section headers


SHT_NULL = 0
SHT_SYMTAB = 2
SHT_STRTAB = 3
SHT_DYNSYM = 11
STT_OBJECT = 1
STT_FUNC = 2
STB_LOCAL = 0
STB_GLOBAL = 1
SHN_UNDEF = 0


def symrec(name, stype, value, size, bind=STB_GLOBAL, shndx=1):
    return {
        "name": name,
        "type": stype,
        "bind": bind,
        "value": value,
        "size": size,
        "shndx": shndx,
    }


def symbol_table(bits, symbols):
    """Return (symtab bytes, strtab bytes) for one symbol table."""
    strtab = bytearray(b"\0")
    offsets = {}
    for s in symbols:
        if s["name"] not in offsets:
            offsets[s["name"]] = len(strtab)
            strtab += s["name"].encode("utf-8") + b"\0"
    entry_size = 24 if bits == 64 else 16
    entries = bytearray(b"\0" * entry_size)
    for s in symbols:
        info = (s["bind"] << 4) | s["type"]
        name_off = offsets[s["name"]]
        if bits == 64:
            entries += struct.pack(
                "<IBBHQQ", name_off, info, 0, s["shndx"], s["value"], s["size"]
            )
        else:
            entries += struct.pack(
                "<IIIBBH", name_off, s["value"], s["size"], info, 0, s["shndx"]
            )
    return bytes(entries), bytes(strtab)


def align(n, a=8):
    return (n + a - 1) & ~(a - 1)


def build_elf(bits, machine, dynsyms, syms):
    """Little-endian ET_DYN with NULL, .dynsym, .dynstr, .symtab, .strtab,
    .shstrtab sections and a section header table."""
    is64 = bits == 64
    ehsize = 64 if is64 else 52
    shentsize = 64 if is64 else 40
    entsize = 24 if is64 else 16

    dynsym, dynstr = symbol_table(bits, dynsyms)
    symtab, strtab = symbol_table(bits, syms)

    shstr = bytearray(b"\0")
    shname = {}
    for n in (".dynsym", ".dynstr", ".symtab", ".strtab", ".shstrtab"):
        shname[n] = len(shstr)
        shstr += n.encode("ascii") + b"\0"
    shstr = bytes(shstr)

    # (name, type, data, link, entsize)
    sections = [
        (None, SHT_NULL, b"", 0, 0),
        (".dynsym", SHT_DYNSYM, dynsym, 2, entsize),
        (".dynstr", SHT_STRTAB, dynstr, 0, 0),
        (".symtab", SHT_SYMTAB, symtab, 4, entsize),
        (".strtab", SHT_STRTAB, strtab, 0, 0),
        (".shstrtab", SHT_STRTAB, shstr, 0, 0),
    ]

    body = bytearray(b"\0" * ehsize)
    placed = []
    for name, stype, data, link, ent in sections:
        off = 0 if name is None else align(len(body))
        if name is not None:
            if len(body) < off:
                body += b"\0" * (off - len(body))
            body += data
        placed.append((name, stype, off, len(data), link, ent))

    shoff = align(len(body))
    body += b"\0" * (shoff - len(body))
    shdrs = bytearray()
    for name, stype, off, size, link, ent in placed:
        name_off = 0 if name is None else shname[name]
        if is64:
            shdrs += struct.pack(
                "<IIQQQQIIQQ", name_off, stype, 0, 0, off, size, link, 0, 8, ent
            )
        else:
            shdrs += struct.pack(
                "<IIIIIIIIII", name_off, stype, 0, 0, off, size, link, 0, 4, ent
            )
    body += shdrs

    ident = bytes([0x7F, ord("E"), ord("L"), ord("F"), 2 if is64 else 1, 1, 1, 0])
    ident += b"\0" * 8
    if is64:
        header = ident + struct.pack(
            "<HHIQQQIHHHHHH",
            3, machine, 1, 0, 0, shoff, 0, ehsize, 56, 0, shentsize, len(sections), 5,
        )
    else:
        header = ident + struct.pack(
            "<HHIIIIIHHHHHH",
            3, machine, 1, 0, 0, shoff, 0, ehsize, 32, 0, shentsize, len(sections), 5,
        )
    assert len(header) == ehsize
    assert len(shdrs) == shentsize * len(sections)
    body[0:ehsize] = header
    return bytes(body)


def jni_demo_arm64():
    common = [
        symrec("JNI_OnLoad", STT_FUNC, 0x1000, 0x40),
        symrec("Java_com_example_jni_JniActivity_nativeHello", STT_FUNC, 0x1040, 0x30),
        symrec("Java_com_example_jni_JniActivity_nativeAdd", STT_FUNC, 0x1070, 0x38),
        symrec("g_jni_counter", STT_OBJECT, 0x2000, 4),
        symrec("__cxa_finalize", STT_FUNC, 0, 0, shndx=SHN_UNDEF),
    ]
    syms = common + [symrec("minidex_helper_impl", STT_FUNC, 0x10A0, 0x10, bind=STB_LOCAL)]
    return build_elf(64, 183, common, syms)


def jni_demo_armv7():
    common = [
        symrec("JNI_OnLoad", STT_FUNC, 0x800, 0x20),
        symrec("Java_com_example_jni_JniActivity_nativeAdd", STT_FUNC, 0x820, 0x18),
    ]
    return build_elf(32, 40, common, common)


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

    src = work / "src" / "com" / "example" / "jni"
    src.mkdir(parents=True)
    java_file = src / "JniActivity.java"
    java_file.write_text(JAVA_SOURCE, encoding="utf-8")
    classes = work / "classes"
    dex_out = work / "dex"
    classes.mkdir()
    dex_out.mkdir()

    subprocess.run(
        [javac, "--release", "8", "-cp", str(STUB_JAR), "-d", str(classes), str(java_file)],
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
    with tempfile.TemporaryDirectory(prefix="minidex-jni-apk-") as tmp:
        work = Path(tmp)
        dex = build_dex(work)
        manifest = build_manifest()

        OUT_APK.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(OUT_APK, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("AndroidManifest.xml", manifest)
            z.writestr("classes.dex", dex)
            z.writestr("lib/arm64-v8a/libjni_demo.so", jni_demo_arm64())
            z.writestr("lib/armeabi-v7a/libjni_demo.so", jni_demo_armv7())
    print(f"wrote {OUT_APK} ({OUT_APK.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
