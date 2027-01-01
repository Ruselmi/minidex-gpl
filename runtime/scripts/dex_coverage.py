#!/usr/bin/env python3
"""Measure DEX opcode and platform-reference coverage of an APK or DEX file.

Pure-Python DEX reader (035..041, including the v41 multi-DEX container).
Prints opcode counts, opcodes not handled by runtime/src/vm.rs, and the top
referenced platform classes, methods and fields.

Usage: python scripts/dex_coverage.py tests/fixtures/demo.apk [--top N]
"""

import argparse
import os
import re
import struct
import sys
import zipfile
from collections import Counter

# ---------------------------------------------------------------------------
# Opcode table
# ---------------------------------------------------------------------------

FMT_WIDTH = {
    "10x": 1, "12x": 1, "11n": 1, "11x": 1, "10t": 1,
    "20t": 2, "22x": 2, "21t": 2, "21s": 2, "21h": 2, "21c": 2, "23x": 2,
    "22b": 2, "22t": 2, "22s": 2, "22c": 2,
    "32x": 3, "30t": 3, "31t": 3, "31i": 3, "31c": 3, "35c": 3, "3rc": 3,
    "45cc": 4, "4rcc": 4, "51l": 5,
}


def build_opcodes():
    ops = {}

    def put(code, name, fmt):
        ops[code] = (name, fmt)

    explicit = [
        (0x00, "nop", "10x"), (0x01, "move", "12x"), (0x02, "move/from16", "22x"),
        (0x03, "move/16", "32x"), (0x04, "move-wide", "12x"),
        (0x05, "move-wide/from16", "22x"), (0x06, "move-wide/16", "32x"),
        (0x07, "move-object", "12x"), (0x08, "move-object/from16", "22x"),
        (0x09, "move-object/16", "32x"), (0x0a, "move-result", "11x"),
        (0x0b, "move-result-wide", "11x"), (0x0c, "move-result-object", "11x"),
        (0x0d, "move-exception", "11x"), (0x0e, "return-void", "10x"),
        (0x0f, "return", "11x"), (0x10, "return-wide", "11x"),
        (0x11, "return-object", "11x"), (0x12, "const/4", "11n"),
        (0x13, "const/16", "21s"), (0x14, "const", "31i"),
        (0x15, "const/high16", "21h"), (0x16, "const-wide/16", "21s"),
        (0x17, "const-wide/32", "31i"), (0x18, "const-wide", "51l"),
        (0x19, "const-wide/high16", "21h"), (0x1a, "const-string", "21c"),
        (0x1b, "const-string/jumbo", "31c"), (0x1c, "const-class", "21c"),
        (0x1d, "monitor-enter", "11x"), (0x1e, "monitor-exit", "11x"),
        (0x1f, "check-cast", "21c"), (0x20, "instance-of", "22c"),
        (0x21, "array-length", "12x"), (0x22, "new-instance", "21c"),
        (0x23, "new-array", "22c"), (0x24, "filled-new-array", "35c"),
        (0x25, "filled-new-array/range", "3rc"), (0x26, "fill-array-data", "31t"),
        (0x27, "throw", "11x"), (0x28, "goto", "10t"), (0x29, "goto/16", "20t"),
        (0x2a, "goto/32", "30t"), (0x2b, "packed-switch", "31t"),
        (0x2c, "sparse-switch", "31t"), (0x2d, "cmpl-float", "23x"),
        (0x2e, "cmpg-float", "23x"), (0x2f, "cmpl-double", "23x"),
        (0x30, "cmpg-double", "23x"), (0x31, "cmp-long", "23x"),
        (0x32, "if-eq", "22t"), (0x33, "if-ne", "22t"), (0x34, "if-lt", "22t"),
        (0x35, "if-ge", "22t"), (0x36, "if-gt", "22t"), (0x37, "if-le", "22t"),
        (0x38, "if-eqz", "21t"), (0x39, "if-nez", "21t"), (0x3a, "if-ltz", "21t"),
        (0x3b, "if-gez", "21t"), (0x3c, "if-gtz", "21t"), (0x3d, "if-lez", "21t"),
        (0x44, "aget", "23x"), (0x45, "aget-wide", "23x"),
        (0x46, "aget-object", "23x"), (0x47, "aget-boolean", "23x"),
        (0x48, "aget-byte", "23x"), (0x49, "aget-char", "23x"),
        (0x4a, "aget-short", "23x"), (0x4b, "aput", "23x"),
        (0x4c, "aput-wide", "23x"), (0x4d, "aput-object", "23x"),
        (0x4e, "aput-boolean", "23x"), (0x4f, "aput-byte", "23x"),
        (0x50, "aput-char", "23x"), (0x51, "aput-short", "23x"),
        (0x52, "iget", "22c"), (0x53, "iget-wide", "22c"),
        (0x54, "iget-object", "22c"), (0x55, "iget-boolean", "22c"),
        (0x56, "iget-byte", "22c"), (0x57, "iget-char", "22c"),
        (0x58, "iget-short", "22c"), (0x59, "iput", "22c"),
        (0x5a, "iput-wide", "22c"), (0x5b, "iput-object", "22c"),
        (0x5c, "iput-boolean", "22c"), (0x5d, "iput-byte", "22c"),
        (0x5e, "iput-char", "22c"), (0x5f, "iput-short", "22c"),
        (0x60, "sget", "21c"), (0x61, "sget-wide", "21c"),
        (0x62, "sget-object", "21c"), (0x63, "sget-boolean", "21c"),
        (0x64, "sget-byte", "21c"), (0x65, "sget-char", "21c"),
        (0x66, "sget-short", "21c"), (0x67, "sput", "21c"),
        (0x68, "sput-wide", "21c"), (0x69, "sput-object", "21c"),
        (0x6a, "sput-boolean", "21c"), (0x6b, "sput-byte", "21c"),
        (0x6c, "sput-char", "21c"), (0x6d, "sput-short", "21c"),
        (0x6e, "invoke-virtual", "35c"), (0x6f, "invoke-super", "35c"),
        (0x70, "invoke-direct", "35c"), (0x71, "invoke-static", "35c"),
        (0x72, "invoke-interface", "35c"), (0x74, "invoke-virtual/range", "3rc"),
        (0x75, "invoke-super/range", "3rc"), (0x76, "invoke-direct/range", "3rc"),
        (0x77, "invoke-static/range", "3rc"), (0x78, "invoke-interface/range", "3rc"),
        (0xfa, "invoke-polymorphic", "45cc"), (0xfb, "invoke-polymorphic/range", "4rcc"),
        (0xfc, "invoke-custom", "35c"), (0xfd, "invoke-custom/range", "3rc"),
        (0xfe, "const-method-handle", "21c"), (0xff, "const-method-type", "21c"),
    ]
    for code, name, fmt in explicit:
        put(code, name, fmt)

    unary = [
        "neg-int", "not-int", "neg-long", "not-long", "neg-float", "neg-double",
        "int-to-long", "int-to-float", "int-to-double", "long-to-int",
        "long-to-float", "long-to-double", "float-to-int", "float-to-long",
        "float-to-double", "double-to-int", "double-to-long", "double-to-float",
        "int-to-byte", "int-to-char", "int-to-short",
    ]
    for i, name in enumerate(unary):
        put(0x7b + i, name, "12x")

    binops = []
    for t in ("int", "long"):
        for op in ("add", "sub", "mul", "div", "rem", "and", "or", "xor",
                   "shl", "shr", "ushr"):
            binops.append("%s-%s" % (op, t))
    for t in ("float", "double"):
        for op in ("add", "sub", "mul", "div", "rem"):
            binops.append("%s-%s" % (op, t))
    for i, name in enumerate(binops):
        put(0x90 + i, name, "23x")
    for i, name in enumerate(binops):
        put(0xb0 + i, name + "/2addr", "12x")

    lit8 = [
        "add-int/lit8", "rsub-int/lit8", "mul-int/lit8", "div-int/lit8",
        "rem-int/lit8", "and-int/lit8", "or-int/lit8", "xor-int/lit8",
        "shl-int/lit8", "shr-int/lit8", "ushr-int/lit8",
    ]
    for i, name in enumerate(lit8):
        put(0xd8 + i, name, "22b")
    for code, name, fmt in [
        (0xd0, "add-int/lit16", "22s"), (0xd1, "rsub-int", "22s"),
        (0xd2, "mul-int/lit16", "22s"), (0xd3, "div-int/lit16", "22s"),
        (0xd4, "rem-int/lit16", "22s"), (0xd5, "and-int/lit16", "22s"),
        (0xd6, "or-int/lit16", "22s"), (0xd7, "xor-int/lit16", "22s"),
    ]:
        put(code, name, fmt)
    return ops


OPCODES = build_opcodes()

# Opcodes implemented by runtime/src/vm.rs (manually mirrored from the match
# arms in exec_simple/step_one; unimplemented-error arms are excluded).
HANDLED_OPCODES = (
    set(range(0x00, 0x26))            # nop .. filled-new-array/range
    | {0x27}                          # throw (0x26 fill-array-data is an Err)
    | set(range(0x28, 0x2b))          # goto, goto/16, goto/32
    | set(range(0x32, 0x3e))          # if-eq .. if-lez
    | set(range(0x44, 0x73))          # aget..sput-short, invoke-virtual..interface
    | set(range(0x74, 0x79))          # invoke-*/range
    | set(range(0x7b, 0x90))          # neg/not, conversions
    | set(range(0x90, 0xc6))          # binop, int/long 2addr (0xc6+ float 2addr Err)
    | set(range(0xd0, 0xe3))          # lit16, lit8
    | {0xfc, 0xfd}                    # invoke-custom (+/range)
)

# ---------------------------------------------------------------------------
# DEX reading
# ---------------------------------------------------------------------------


def u16(b, off):
    return struct.unpack_from("<H", b, off)[0]


def u32(b, off):
    return struct.unpack_from("<I", b, off)[0]


def uleb128(b, off):
    result = 0
    shift = 0
    while True:
        x = b[off]
        off += 1
        result |= (x & 0x7F) << shift
        if not (x & 0x80):
            return result, off
        shift += 7


def split_dex(data):
    """Split raw bytes into logical DEX files (handles v41 containers)."""
    if len(data) < 0x70 or data[:4] != b"dex\n":
        return []
    version = int(data[4:7].decode("ascii", "replace") or "0")
    header_size = u32(data, 0x24)
    file_size = u32(data, 0x20)
    if version < 41 or header_size < 0x78:
        return [data[: min(file_size, len(data))]]
    container_size = u32(data, 0x70)
    out = []
    off = 0
    while off < min(container_size, len(data)):
        fs = u32(data, off + 0x20)
        if fs == 0:
            break
        out.append(data[off:off + fs])
        off += fs
    return out


class Dex:
    def __init__(self, data):
        self.data = data
        self.string_ids_off = u32(data, 0x3C)
        self.string_ids_size = u32(data, 0x38)
        self.type_ids_off = u32(data, 0x44)
        self.type_ids_size = u32(data, 0x40)
        self.proto_ids_off = u32(data, 0x4C)
        self.proto_ids_size = u32(data, 0x48)
        self.field_ids_off = u32(data, 0x54)
        self.field_ids_size = u32(data, 0x50)
        self.method_ids_off = u32(data, 0x5C)
        self.method_ids_size = u32(data, 0x58)
        self.class_defs_off = u32(data, 0x64)
        self.class_defs_size = u32(data, 0x60)
        self._strings = {}
        self._types = {}
        self._protos = {}
        self._methods = {}
        self._fields = {}

    def string(self, idx):
        s = self._strings.get(idx)
        if s is not None:
            return s
        off = u32(self.data, self.string_ids_off + 4 * idx)
        _, p = uleb128(self.data, off)
        end = self.data.find(b"\x00", p)
        if end < 0:
            end = len(self.data)
        s = self.data[p:end].decode("utf-8", "replace")
        self._strings[idx] = s
        return s

    def type(self, idx):
        t = self._types.get(idx)
        if t is not None:
            return t
        t = self.string(u32(self.data, self.type_ids_off + 4 * idx))
        self._types[idx] = t
        return t

    def descriptor(self, type_idx):
        if type_idx == 0xFFFFFFFF:
            return None
        return self.type(type_idx)

    def _type_list(self, off):
        if off == 0:
            return []
        n = u32(self.data, off)
        return [self.type(u16(self.data, off + 4 + 2 * i)) for i in range(n)]

    def proto(self, idx):
        p = self._protos.get(idx)
        if p is not None:
            return p
        base = self.proto_ids_off + 12 * idx
        ret = self.type(u32(self.data, base + 4))
        params = self._type_list(u32(self.data, base + 8))
        p = "(" + "".join(params) + ")" + ret
        self._protos[idx] = p
        return p

    def method(self, idx):
        m = self._methods.get(idx)
        if m is not None:
            return m
        base = self.method_ids_off + 8 * idx
        cls = self.type(u16(self.data, base))
        proto = self.proto(u16(self.data, base + 2))
        name = self.string(u32(self.data, base + 4))
        m = "%s->%s%s" % (cls, name, proto)
        self._methods[idx] = m
        return m

    def method_owner(self, idx):
        return self.type(u16(self.data, self.method_ids_off + 8 * idx))

    def field(self, idx):
        f = self._fields.get(idx)
        if f is not None:
            return f
        base = self.field_ids_off + 8 * idx
        cls = self.type(u16(self.data, base))
        typ = self.type(u16(self.data, base + 2))
        name = self.string(u32(self.data, base + 4))
        f = "%s->%s:%s" % (cls, name, typ)
        self._fields[idx] = f
        return f

    def field_owner(self, idx):
        return self.type(u16(self.data, self.field_ids_off + 8 * idx))

    def class_def(self, i):
        base = self.class_defs_off + 32 * i
        return {
            "class_idx": u32(self.data, base),
            "super_idx": u32(self.data, base + 8),
            "interfaces_off": u32(self.data, base + 12),
            "class_data_off": u32(self.data, base + 24),
        }

    def iter_methods(self):
        """Yield (method_idx, code_off) for every encoded method with code."""
        for i in range(self.class_defs_size):
            cd_off = self.class_def(i)["class_data_off"]
            if cd_off == 0:
                continue
            off = cd_off
            sf, off = uleb128(self.data, off)
            inf, off = uleb128(self.data, off)
            dm, off = uleb128(self.data, off)
            vm, off = uleb128(self.data, off)
            for _ in range(sf + inf):
                _, off = uleb128(self.data, off)
                _, off = uleb128(self.data, off)
            for count in (dm, vm):
                midx = 0
                for _ in range(count):
                    diff, off = uleb128(self.data, off)
                    _, off = uleb128(self.data, off)
                    code_off, off = uleb128(self.data, off)
                    midx += diff
                    if code_off:
                        yield midx, code_off


# ---------------------------------------------------------------------------
# Scanning
# ---------------------------------------------------------------------------

PAYLOAD_NAMES = {0x0100: "packed-switch-payload", 0x0200: "sparse-switch-payload",
                 0x0300: "fill-array-data-payload"}

TYPE_OPS = {0x1C, 0x1F, 0x20, 0x22, 0x23, 0x24, 0x25}
FIELD_OPS = set(range(0x52, 0x6E))
INVOKE_OPS = set(range(0x6E, 0x73)) | set(range(0x74, 0x79)) | {0xFA, 0xFB}
STRING_OPS = {0x1A, 0x1B}


class Coverage:
    def __init__(self):
        self.opcodes = Counter()
        self.payloads = Counter()
        self.code_items = 0
        self.instructions = 0
        self.strings = 0
        self.type_refs = Counter()
        self.method_refs = Counter()
        self.field_refs = Counter()
        self.call_sites = 0


def scan_method(dex, code_off, cov):
    d = dex.data
    insns_size = u32(d, code_off + 12)
    insns_off = code_off + 16
    cov.code_items += 1

    def unit(i):
        o = insns_off + 2 * i
        if o + 2 > len(d):
            return 0
        return u16(d, o)

    pc = 0
    while pc < insns_size:
        w0 = unit(pc)
        op = w0 & 0xFF
        if op == 0x00 and w0 != 0:
            payload = PAYLOAD_NAMES.get(w0)
            if w0 == 0x0100:
                count = unit(pc + 1)
                width = 4 + 2 * count
            elif w0 == 0x0200:
                count = unit(pc + 1)
                width = 2 + 4 * count
            elif w0 == 0x0300:
                elem_width = unit(pc + 1)
                count = unit(pc + 2) | (unit(pc + 3) << 16)
                width = 4 + (elem_width * count + 1) // 2
            else:
                payload = "unknown-payload-%04x" % w0
                width = 1
            cov.payloads[payload] += 1
            pc += max(1, width)
            continue

        entry = OPCODES.get(op)
        if entry is None:
            name, fmt = "unused-%02x" % op, "10x"
        else:
            name, fmt = entry
        cov.opcodes[op] += 1
        cov.instructions += 1
        width = FMT_WIDTH[fmt]
        if pc + 1 >= insns_size:
            break
        u1 = unit(pc + 1)

        if op in TYPE_OPS:
            cov.type_refs[dex.type(u1)] += 1
        elif op in FIELD_OPS:
            cov.field_refs[dex.field(u1)] += 1
        elif op in INVOKE_OPS:
            cov.method_refs[dex.method(u1)] += 1
            if op in (0xFA, 0xFB):
                proto_idx = unit(pc + 2) if op == 0xFB else unit(pc + 3)
                cov.type_refs[dex.proto(proto_idx)] += 0
        elif op in STRING_OPS:
            cov.strings += 1
        elif op in (0xFC, 0xFD):
            cov.call_sites += 1
        pc += width


def load_inputs(path):
    """Return list of (label, logical dex bytes)."""
    items = []
    if os.path.isdir(path):
        for name in sorted(os.listdir(path)):
            if name.endswith(".dex"):
                with open(os.path.join(path, name), "rb") as f:
                    raw = f.read()
                for i, chunk in enumerate(split_dex(raw)):
                    items.append((name if i == 0 else "%s[%d]" % (name, i), chunk))
        return items
    if zipfile.is_zipfile(path):
        with zipfile.ZipFile(path) as z:
            names = [n for n in z.namelist() if re.match(r"^classes\d*\.dex$", n)]
            names.sort(key=lambda n: (len(n), n))
            for name in names:
                raw = z.read(name)
                for i, chunk in enumerate(split_dex(raw)):
                    items.append((name if i == 0 else "%s[%d]" % (name, i), chunk))
        return items
    with open(path, "rb") as f:
        raw = f.read()
    for i, chunk in enumerate(split_dex(raw)):
        items.append((os.path.basename(path) + ("" if i == 0 else "[%d]" % i), chunk))
    return items


def analyze(path):
    items = load_inputs(path)
    dexes = [(label, Dex(chunk)) for label, chunk in items]
    defined = set()
    super_refs = Counter()
    for _, dex in dexes:
        for i in range(dex.class_defs_size):
            cd = dex.class_def(i)
            defined.add(dex.type(cd["class_idx"]))
            sup = dex.descriptor(cd["super_idx"])
            if sup:
                super_refs[sup] += 1
            for iface in dex._type_list(cd["interfaces_off"]):
                super_refs[iface] += 1

    cov = Coverage()
    for _, dex in dexes:
        for _, code_off in dex.iter_methods():
            scan_method(dex, code_off, cov)

    platform_classes = Counter()
    for desc, n in cov.type_refs.items():
        if desc not in defined:
            platform_classes[desc] += n
    for desc, n in super_refs.items():
        if desc not in defined:
            platform_classes[desc] += n
    platform_methods = Counter()
    platform_fields = Counter()
    for ref, n in cov.method_refs.items():
        owner = ref.split("->", 1)[0]
        if owner not in defined:
            platform_methods[ref] += n
            platform_classes[owner] += n
    for ref, n in cov.field_refs.items():
        owner = ref.split("->", 1)[0]
        if owner not in defined:
            platform_fields[ref] += n
            platform_classes[owner] += n

    return {
        "inputs": [label for label, _ in items],
        "defined_classes": defined,
        "cov": cov,
        "platform_classes": platform_classes,
        "platform_methods": platform_methods,
        "platform_fields": platform_fields,
        "super_refs": super_refs,
    }


def opcode_name(code):
    entry = OPCODES.get(code)
    return entry[0] if entry else "unused-%02x" % code


def report(path, result, top):
    cov = result["cov"]
    print("# DEX coverage: %s" % path)
    print("DEX entries: %s (%d logical)" % (", ".join(result["inputs"]), len(result["inputs"])))
    print("Class defs: %d" % len(result["defined_classes"]))
    print("Code items: %d" % cov.code_items)
    print("Instructions: %d  strings=%d call_sites=%d" %
          (cov.instructions, cov.strings, cov.call_sites))

    total = max(1, cov.instructions)
    print("\n## Opcodes present (count, % of instructions)")
    for code, n in cov.opcodes.most_common():
        mark = "" if code in HANDLED_OPCODES else "  [NOT HANDLED]"
        print("  0x%02x  %-28s %8d  %5.2f%%%s" % (code, opcode_name(code), n, 100.0 * n / total, mark))
    if cov.payloads:
        print("\n## Pseudo-instruction payloads")
        for name, n in cov.payloads.most_common():
            print("  %-28s %8d" % (name, n))

    unhandled = [(code, n) for code, n in cov.opcodes.items() if code not in HANDLED_OPCODES]
    unhandled.sort(key=lambda kv: -kv[1])
    print("\n## Opcodes NOT handled by runtime/src/vm.rs")
    if not unhandled:
        print("  (none)")
    for code, n in unhandled:
        print("  0x%02x  %-28s %8d  %5.2f%%" % (code, opcode_name(code), n, 100.0 * n / total))

    print("\n## Top referenced platform classes (not defined in this APK)")
    for desc, n in result["platform_classes"].most_common(top):
        print("  %6d  %s" % (n, desc))
    print("\n## Top invoked platform methods")
    for ref, n in result["platform_methods"].most_common(top):
        print("  %6d  %s" % (n, ref))
    print("\n## Top accessed platform fields")
    for ref, n in result["platform_fields"].most_common(min(top, 15)):
        print("  %6d  %s" % (n, ref))


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("input", help="APK, DEX, or directory of DEX files")
    ap.add_argument("--top", type=int, default=25, help="number of platform refs to show")
    args = ap.parse_args()
    result = analyze(args.input)
    report(args.input, result, args.top)


if __name__ == "__main__":
    main()
