#!/usr/bin/env python3
"""Generate/additive framework stubs from the M3 coverage gap.

Reads the missing framework classes/methods reported by coverage_m3.analyze
for the default APK against framework/android_stubs.dex and emits:
  * new stub source files under framework/src/gen/... (one per top-level class),
  * additive members/nested classes inserted into existing framework sources.

Generated members return safe Java defaults (0/false/null/no-op); constructors
only chain to super(). Static-ness is inferred from the APK's invoke opcodes.
New classes referenced from parameter/return types are created recursively.

Run `python scripts/gen_stubs_phase11.py` (optionally `--build` to run
javac + D8 + jar via framework/README.md's flow). The script is idempotent:
once the stub dex is rebuilt, the remaining gap shrinks and a second run
finds nothing new for the covered prefixes.

Usage: python scripts/gen_stubs_phase11.py [--prefix L] [--dry-run] [--build]
"""

import argparse
import os
import re
import subprocess
import sys
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
RUNTIME_DIR = os.path.dirname(HERE)
sys.path.insert(0, HERE)

import coverage_m3 as cm  # noqa: E402
import dex_coverage as dc  # noqa: E402

SRC_ROOT = os.path.join(RUNTIME_DIR, "framework", "src")
GEN_ROOT = os.path.join(SRC_ROOT, "gen")
DEFAULT_PREFIXES = ("Landroid/", "Ljava/", "Ljavax/", "Lorg/")

PRIMS = {
    "V": "void", "Z": "boolean", "B": "byte", "S": "short", "C": "char",
    "I": "int", "J": "long", "F": "float", "D": "double",
}
DEFAULTS = {
    "void": "", "boolean": "false", "byte": "0", "short": "0", "char": "0",
    "int": "0", "long": "0L", "float": "0.0f", "double": "0.0",
}


# ---------------------------------------------------------------------------
# DEX invoke-kind scan (static vs instance inference)
# ---------------------------------------------------------------------------

INVOKE_KINDS = {
    0x6E: "virtual", 0x6F: "super", 0x70: "direct", 0x71: "static",
    0x72: "interface", 0x74: "virtual", 0x75: "super", 0x76: "direct",
    0x77: "static", 0x78: "interface", 0xFA: "polymorphic", 0xFB: "polymorphic",
}


def scan_invoke_kinds(apk):
    """method_ref -> set of invoke kinds used by APK code."""
    kinds = defaultdict(set)
    for _, chunk in dc.load_inputs(apk):
        dex = dc.Dex(chunk)
        for _, code_off in dex.iter_methods():
            d = dex.data
            insns_size = dc.u32(d, code_off + 12)
            insns_off = code_off + 16

            def unit(i):
                o = insns_off + 2 * i
                if o + 2 > len(d):
                    return 0
                return dc.u16(d, o)

            pc = 0
            while pc < insns_size:
                w0 = unit(pc)
                op = w0 & 0xFF
                if op == 0 and w0 != 0:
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
                        width = 1
                    pc += max(1, width)
                    continue
                entry = dc.OPCODES.get(op)
                if entry is None:
                    name, fmt = "unused-%02x" % op, "10x"
                else:
                    name, fmt = entry
                width = dc.FMT_WIDTH[fmt]
                if pc + 1 >= insns_size:
                    break
                u1 = unit(pc + 1)
                if op in INVOKE_KINDS:
                    kinds[dex.method(u1)].add(INVOKE_KINDS[op])
                pc += width
    return kinds


# ---------------------------------------------------------------------------
# Java source index
# ---------------------------------------------------------------------------

OPEN = "{}"


def tokenize_java(text):
    toks = []
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
        elif c == "/" and i + 1 < n and text[i + 1] == "*":
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
        elif c == '"' or c == "'":
            q = c
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == q:
                    j += 1
                    break
                j += 1
            toks.append(("lit", c, i, j))
            i = j
        elif c.isalpha() or c in "_$":
            j = i + 1
            while j < n and (text[j].isalnum() or text[j] in "_$"):
                j += 1
            toks.append(("id", text[i:j], i, j))
            i = j
        elif c in "{};.":
            toks.append(("p", c, i, i + 1))
            i += 1
        else:
            i += 1
    return toks


def parse_java_file(path):
    """Return list of type records for one Java file."""
    with open(path, "r", encoding="utf-8", errors="replace") as f:
        text = f.read()
    toks = tokenize_java(text)
    pkg = ""
    for k, t in enumerate(toks):
        if t[0] == "id" and t[1] == "package":
            parts = []
            j = k + 1
            want_id = True
            while j < len(toks):
                tk, tv = toks[j][0], toks[j][1]
                if want_id and tk == "id":
                    parts.append(tv)
                    want_id = False
                elif not want_id and tk == "p" and tv == ".":
                    want_id = True
                else:
                    break
                j += 1
            pkg = ".".join(parts)
            break
    records = []
    stack = []  # list of (name, is_interface)
    pending = None
    prev = None
    for k, t in enumerate(toks):
        kind, val, s, e = t
        if kind == "id":
            if val in ("class", "interface", "enum") and prev != ".":
                j = k + 1
                while j < len(toks) and toks[j][0] != "id":
                    j += 1
                if j < len(toks):
                    pending = (toks[j][1], val in ("interface", "enum"), s)
            elif val == "new":
                pending = None
        if kind == "p":
            if val == "{":
                if pending is not None:
                    stack.append({"name": pending[0], "iface": pending[1]})
                    pending = None
                else:
                    stack.append({"name": None, "iface": False})
            elif val == "}":
                if stack:
                    ctx = stack.pop()
                    if ctx["name"] is not None:
                        chain = [c["name"] for c in stack if c["name"]] + [ctx["name"]]
                        fq = (pkg + "." if pkg else "") + ".".join(chain)
                        records.append({
                            "fq": fq,
                            "pkg": pkg,
                            "chain": tuple(chain),
                            "name": ctx["name"],
                            "file": path,
                            "is_interface": ctx["iface"],
                            "body_end": s,
                            "text": text,
                        })
        prev = val if kind in ("id",) else (val if kind == "p" else "?")
    return records


class Index:
    def __init__(self):
        self.by_fq = {}
        self.by_file = {}

    def add_file(self, path):
        for rec in parse_java_file(path):
            self.by_fq[rec["fq"]] = rec
            self.by_file.setdefault(path, []).append(rec)

    def build(self, root):
        for dirpath, _, files in os.walk(root):
            for name in sorted(files):
                if name.endswith(".java"):
                    self.add_file(os.path.join(dirpath, name))


# ---------------------------------------------------------------------------
# Descriptor helpers
# ---------------------------------------------------------------------------

def parse_type(desc, i):
    dims = 0
    while desc[i] == "[":
        dims += 1
        i += 1
    c = desc[i]
    if c in PRIMS:
        base = PRIMS[c]
        i += 1
    else:
        j = desc.index(";", i)
        inner = desc[i + 1:j]
        base = inner.replace("/", ".").replace("$", ".")
        i = j + 1
    return base + "[]" * dims, i


def parse_method_rest(rest):
    name, desc = rest.split("(", 1)
    params_desc = desc[:desc.index(")")]
    ret_desc = desc[desc.index(")") + 1:]
    params = []
    i = 0
    while i < len(params_desc):
        t, i = parse_type(params_desc, i)
        params.append(t)
    ret = PRIMS[ret_desc] if ret_desc in PRIMS else parse_type(ret_desc, 0)[0]
    return name, params, ret


def ref_type_descs(rest):
    """Yield L-type descriptors in a method signature (params + return)."""
    desc = rest[rest.index("(") + 1:]
    i = 0
    out = []
    while i < len(desc):
        c = desc[i]
        if c == "[" or c == "L":
            start = i
            while desc[i] == "[":
                i += 1
            if desc[i] == "L":
                j = desc.index(";", i)
                out.append(desc[start:j + 1].lstrip("["))
                i = j + 1
            else:
                i += 1
        else:
            i += 1
    return out


def split_desc(desc):
    inner = desc[1:-1]
    if "/" in inner:
        pkg, cls = inner.rsplit("/", 1)
    else:
        pkg, cls = "", inner
    chain = cls.split("$")
    return pkg, chain


def desc_to_parts(desc):
    pkg, chain = split_desc(desc)
    return pkg.replace("/", "."), chain


def dotted_of(desc):
    pkg, chain = desc_to_parts(desc)
    return (pkg + "." if pkg else "") + ".".join(chain)


# ---------------------------------------------------------------------------
# Generator
# ---------------------------------------------------------------------------

def new_node(name):
    return {
        "name": name,
        "methods": [],        # list of method source strings
        "ctors": [],
        "children": {},       # name -> node
        "is_interface": False,
        "sigs": set(),
        "ctor_sigs": set(),
        "existing": None,     # Index record for existing classes
    }


class Generator:
    def __init__(self, index, invoke_kinds, prefixes, existing_only=False):
        self.index = index
        self.kinds = invoke_kinds
        self.prefixes = prefixes
        self.existing_only = existing_only
        self.new_top = {}     # (pkg, name) -> node
        self.existing_nodes = {}  # fq -> node wrapper for patching
        self.generated_classes = {}  # dotted -> node (for recursion/existence)

    # -- class location / creation -----------------------------------------

    def existing_for(self, fq):
        rec = self.index.by_fq.get(fq)
        if rec is None:
            return None
        node = self.existing_nodes.get(fq)
        if node is None:
            node = new_node(rec["name"])
            node["existing"] = rec
            node["is_interface"] = rec["is_interface"]
            self.existing_nodes[fq] = node
        return node

    def get_node(self, desc):
        """Locate/create the node for a class descriptor."""
        dotted = dotted_of(desc)
        if dotted in self.generated_classes:
            return self.generated_classes[dotted]
        pkg, chain = desc_to_parts(desc)
        # Try existing top-level.
        top_fq = (pkg + "." if pkg else "") + chain[0]
        if top_fq in self.index.by_fq:
            node = self.existing_for(top_fq)
            fq = top_fq
            for part in chain[1:]:
                fq = fq + "." + part
                if fq in self.index.by_fq:
                    node = self.existing_for(fq)
                    continue
                child = node["children"].get(part)
                if child is None:
                    child = new_node(part)
                    node["children"][part] = child
                node = child
            self.generated_classes[dotted] = node
            return node
        if self.existing_only:
            return None
        # New top-level tree.
        key = (pkg, chain[0])
        node = self.new_top.get(key)
        if node is None:
            node = new_node(chain[0])
            self.new_top[key] = node
        fq = top_fq
        for part in chain[1:]:
            fq = fq + "." + part
            child = node["children"].get(part)
            if child is None:
                child = new_node(part)
                node["children"][part] = child
            node = child
        self.generated_classes[dotted] = node
        return node

    # -- member rendering ---------------------------------------------------

    def render_method(self, name, params, ret, is_static, is_iface):
        sig = (name, tuple(params))
        default = DEFAULTS.get(ret, "null")
        body = "{}".format("" if ret == "void" else " return %s; " % default)
        if ret == "void":
            body = "{}"
        else:
            body = "{ return %s; }" % default
        param_txt = ", ".join("%s p%d" % (t, i) for i, t in enumerate(params))
        if is_iface:
            if is_static:
                head = "static %s %s(%s)" % (ret, name, param_txt)
            else:
                head = "default %s %s(%s)" % (ret, name, param_txt)
        else:
            head = "%s%s %s(%s)" % ("static " if is_static else "", ret, name, param_txt)
            head = "public " + head
        return "    %s %s" % (head, body)

    def add_method(self, node, rest, ref):
        name, params, ret = parse_method_rest(rest)
        if name == "<init>":
            if node["is_interface"]:
                return
            sig = ("<init>", tuple(params))
            if sig in node["ctor_sigs"]:
                return
            node["ctor_sigs"].add(sig)
            param_txt = ", ".join("%s p%d" % (t, i) for i, t in enumerate(params))
            node["ctors"].append("    public %s(%s) {}" % (node["name"], param_txt))
            if node["existing"] is not None:
                pass
            return
        sig = (name, tuple(params))
        if sig in node["sigs"]:
            return
        node["sigs"].add(sig)
        kinds = self.kinds.get(ref, set())
        is_static = bool(kinds) and kinds <= {"static"}
        node["methods"].append(self.render_method(
            name, params, ret, is_static, node["is_interface"]))

    # -- rendering new class trees -----------------------------------------

    def render_new_node(self, node, indent, is_top):
        pad = " " * indent
        lines = []
        if is_top:
            lines.append("%spublic class %s {" % (pad, node["name"]))
        else:
            lines.append("%spublic static class %s {" % (pad, node["name"]))
        for ctor in node["ctors"]:
            lines.append(pad + "    " + ctor.strip())
        for m in node["methods"]:
            lines.append(pad + "    " + m.strip())
        for child in node["children"].values():
            lines.extend(self.render_new_node(child, indent + 4, False))
        lines.append("%s}" % pad)
        return lines

    def render_patch(self, node):
        lines = []
        for ctor in node["ctors"]:
            lines.append(ctor)
        for m in node["methods"]:
            lines.append(m)
        for child in node["children"].values():
            lines.extend(self.render_new_node(child, 4, False))
        return "\n".join(lines)

    # -- main ---------------------------------------------------------------

    def run(self, missing_classes, missing_methods):
        # 1. Create/ensure every missing class exists.
        for desc in sorted(missing_classes):
            if not desc.startswith(self.prefixes):
                continue
            self.get_node(desc)

        # 2. Add every missing method/constructor to its owner.
        for ref in sorted(missing_methods):
            owner, rest = ref.split("->", 1)
            if not owner.startswith(self.prefixes):
                continue
            node = self.get_node(owner)
            if node is None:
                continue
            self.add_method(node, rest, ref)

        # 3. Recursively create stub classes for referenced parameter/return types.
        seen = set()
        pending = list(self.generated_classes.items())
        while pending:
            dotted, node = pending.pop()
            all_members = list(node["methods"]) + list(node["ctors"])
            # Recover descriptors from the original refs is simpler: walk the
            # signatures collected in sigs (types already in Java form). We
            # instead record descriptors when adding methods.
            pending.extend(())
        # (type recursion is handled through the separate type refs pass)

    def collect_type_refs(self, refs):
        """For descriptors referenced in signatures, create empty stub classes.

        Non-java types are always stubbed (they are needed to compile and
        resolve at runtime); java.* types are only stubbed when java/ is in
        the configured prefixes, otherwise the JDK remains the compile source
        of truth.
        """
        added = True
        while added:
            added = False
            for desc in list(refs):
                if desc.startswith("Ljava/lang/"):
                    continue
                if desc.startswith("Ljava/") and "Ljava/" not in self.prefixes:
                    continue
                dotted = dotted_of(desc)
                if dotted in self.index.by_fq or dotted in self.generated_classes:
                    continue
                self.get_node(desc)
                added = True


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--apk", default=cm.DEFAULT_APK)
    ap.add_argument("--stubs", default=cm.DEFAULT_STUBS)
    ap.add_argument("--prefix", default=",".join(DEFAULT_PREFIXES),
                    help="comma-separated descriptor prefixes to generate")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--build", action="store_true")
    ap.add_argument("--build-only", action="store_true")
    ap.add_argument("--existing-only", action="store_true",
                    help="only add members to classes already in framework/src")
    args = ap.parse_args()

    if args.build_only:
        build_runtime()
        return

    prefixes = tuple(p for p in args.prefix.split(",") if p)

    res = cm.analyze(args.apk, args.stubs, cm.SRC_DIR)
    missing_classes = set(res["missing_classes"])
    missing_methods = set(res["missing_methods"])
    print("Missing classes: %d, missing methods: %d" %
          (len(missing_classes), len(missing_methods)))

    kinds = scan_invoke_kinds(args.apk)
    index = Index()
    index.build(SRC_ROOT)

    gen = Generator(index, kinds, prefixes, existing_only=args.existing_only)
    gen.run(missing_classes, missing_methods)

    # Collect referenced types from generated method signatures.
    type_refs = set()
    for ref in ([] if args.existing_only else missing_methods):
        owner, rest = ref.split("->", 1)
        if not owner.startswith(prefixes):
            continue
        for d in ref_type_descs(rest):
            type_refs.add(d)
    gen.collect_type_refs(type_refs)

    # Report and serialize.
    new_classes = len(gen.generated_classes)
    added_methods = 0
    for node in gen.generated_classes.values():
        added_methods += len(node["methods"]) + len(node["ctors"])
    print("Classes ensured: %d, members generated: %d" %
          (new_classes, added_methods))

    if args.dry_run:
        for key, node in sorted(gen.new_top.items()):
            print("new top-level: %s.%s" % (key[0], key[1]))
        for fq, node in sorted(gen.existing_nodes.items()):
            if node["methods"] or node["ctors"] or node["children"]:
                print("patch: %s (+%d methods, +%d ctors, +%d nested)" % (
                    fq, len(node["methods"]), len(node["ctors"]),
                    len(node["children"])))
        return

    # Write new top-level files.
    os.makedirs(GEN_ROOT, exist_ok=True)
    for (pkg, name), node in sorted(gen.new_top.items()):
        rel = os.path.join(*pkg.split(".")) if pkg else ""
        outdir = os.path.join(GEN_ROOT, rel)
        os.makedirs(outdir, exist_ok=True)
        path = os.path.join(outdir, name + ".java")
        lines = []
        if pkg:
            lines.append("package %s;" % pkg)
            lines.append("")
        lines.extend(gen.render_new_node(node, 0, True))
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("wrote", os.path.relpath(path, RUNTIME_DIR))

    # Patch existing files.
    patches = defaultdict(list)
    for fq, node in sorted(gen.existing_nodes.items()):
        text = gen.render_patch(node)
        if not text.strip():
            continue
        patches[node["existing"]["file"]].append((node["existing"]["body_end"], text))
    for path, items in sorted(patches.items()):
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            content = f.read()
        for off, text in sorted(items, key=lambda x: -x[0]):
            content = content[:off] + "\n" + text + "\n" + content[off:]
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(content)
        print("patched", os.path.relpath(path, RUNTIME_DIR))

    if args.build:
        build_runtime()


DUP_ERR_RE = re.compile(
    r'^(.*\.java):(\d+): error: (?:method|constructor) .* is already defined in (?:class|interface) ')
UNINIT_ERR_RE = re.compile(
    r'^(.*\.java):(\d+): error: variable \w+ might not have been initialized')


def removable_error_lines(stderr):
    hits = defaultdict(set)
    for line in stderr.splitlines():
        m = DUP_ERR_RE.match(line) or UNINIT_ERR_RE.match(line)
        if m:
            hits[m.group(1)].add(int(m.group(2)))
    return hits


def remove_duplicate_lines(stderr, root):
    """Delete generated lines javac flags as duplicate or uninitialized."""
    hits = removable_error_lines(stderr)
    for path in list(hits):
        if not os.path.isabs(path):
            hits[os.path.join(os.getcwd(), path)] = hits.pop(path)
    for path, lines in hits.items():
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            content = f.readlines()
        for ln in lines:
            if 1 <= ln <= len(content):
                content[ln - 1] = ""
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.writelines(content)
    return bool(hits)


def run_javac(srcs, out):
    argfile = os.path.join(out, "sources.txt")
    with open(argfile, "w", encoding="utf-8") as f:
        for s in srcs:
            f.write('"%s"\n' % s.replace("\\", "/"))
    proc = subprocess.run(
        ["javac", "--release", "8", "-encoding", "UTF-8", "-d", out,
         "@" + argfile],
        capture_output=True, text=True)
    return proc.returncode, proc.stderr


def build_runtime():
    fw = os.path.join(RUNTIME_DIR, "framework")
    out = os.path.join(fw, "out_stubs")
    jar = os.path.join(fw, "android_stubs.jar")
    d8 = r"C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar"
    srcs = []
    for dirpath, _, files in os.walk(os.path.join(fw, "src")):
        for name in sorted(files):
            if name.endswith(".java"):
                srcs.append(os.path.join(dirpath, name))
    os.makedirs(out, exist_ok=True)
    print("javac %d sources" % len(srcs))
    for attempt in range(8):
        code, err = run_javac(srcs, out)
        if code == 0:
            break
        n = sum(len(v) for v in removable_error_lines(err).values())
        if not remove_duplicate_lines(err, fw):
            sys.stderr.write(err)
            raise SystemExit("javac failed")
        print("removed %d unbuildable generated declarations (pass %d)" %
              (n, attempt + 1))
    else:
        raise SystemExit("javac still failing")
    subprocess.check_call(["jar", "cf", jar, "-C", out, "."])
    d8dir = os.path.join(fw, "out_d8")
    os.makedirs(d8dir, exist_ok=True)
    subprocess.check_call([
        "java", "-Dcom.android.tools.r8.dexContainerExperiment=true",
        "-cp", d8, "com.android.tools.r8.D8", "--min-api", "37",
        "--output", d8dir, jar])
    dex = os.path.join(d8dir, "classes.dex")
    with open(dex, "rb") as f:
        data = f.read()
    with open(os.path.join(fw, "android_stubs.dex"), "wb") as f:
        f.write(data)
    print("wrote framework/android_stubs.jar and android_stubs.dex")


if __name__ == "__main__":
    main()
