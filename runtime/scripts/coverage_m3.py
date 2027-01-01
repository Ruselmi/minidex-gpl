#!/usr/bin/env python3
"""Report M3 missing framework API coverage for an APK.

Compares classes and methods referenced by the APK's DEX code against:
  * classes/methods defined in the APK itself,
  * classes/methods declared in framework/android_stubs.dex,
  * method keys handled by the runtime's native dispatch (best-effort static
    scan of descriptor string literals in src/*.rs).

Writes notes/m3-coverage.md (or --out) and prints a summary + top lists.

Usage: python scripts/coverage_m3.py [APK] [--top N] [--out PATH]
"""

import argparse
import os
import re
import sys
from collections import Counter, defaultdict

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import dex_coverage as dc  # noqa: E402

RUNTIME_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT_APK = "C:/Users/rusel/.capy/work/di_test.apk"
DEFAULT_STUBS = os.path.join(RUNTIME_DIR, "framework", "android_stubs.dex")
DEFAULT_OUT = os.path.join(RUNTIME_DIR, "notes", "m3-coverage.md")
SRC_DIR = os.path.join(RUNTIME_DIR, "src")

NATIVE_RE = re.compile(r'"(L[^"\s]+;->[^"\s]*\([^"]*)"')
FRAMEWORK_PREFIXES = ("Landroid/", "Ljava/", "Ljavax/", "Lorg/xml/",
                      "Lorg/json/", "Ldalvik/")


def defined_classes(dexes):
    out = set()
    for dex in dexes:
        for i in range(dex.class_defs_size):
            cd = dex.class_def(i)
            out.add(dex.type(cd["class_idx"]))
    return out


def defined_methods(dexes):
    out = set()
    for dex in dexes:
        for i in range(dex.class_defs_size):
            cd = dex.class_def(i)
            off = cd["class_data_off"]
            if not off:
                continue
            sf, off = dc.uleb128(dex.data, off)
            inf, off = dc.uleb128(dex.data, off)
            dm, off = dc.uleb128(dex.data, off)
            vm, off = dc.uleb128(dex.data, off)
            for _ in range(sf + inf):
                _, off = dc.uleb128(dex.data, off)
                _, off = dc.uleb128(dex.data, off)
            for count in (dm, vm):
                midx = 0
                for _ in range(count):
                    diff, off = dc.uleb128(dex.data, off)
                    _, off = dc.uleb128(dex.data, off)
                    _, off = dc.uleb128(dex.data, off)
                    midx += diff
                    out.add(dex.method(midx))
    return out


def stub_hierarchy(dexes):
    """Map stub class -> (super, interfaces) descriptors."""
    hier = {}
    for dex in dexes:
        for i in range(dex.class_defs_size):
            cd = dex.class_def(i)
            cls = dex.type(cd["class_idx"])
            sup = dex.descriptor(cd["super_idx"])
            ifaces = dex._type_list(cd["interfaces_off"])
            hier[cls] = ([sup] if sup else []) + list(ifaces)
    return hier


def load_stubs(path):
    items = dc.load_inputs(path)
    dexes = [dc.Dex(chunk) for _, chunk in items]
    return dexes, defined_classes(dexes), defined_methods(dexes), stub_hierarchy(dexes)


def load_natives(src_dir):
    """Best-effort extraction of native method keys from Rust string literals."""
    natives = set()
    if not os.path.isdir(src_dir):
        return natives
    for root, _, files in os.walk(src_dir):
        for name in files:
            if not name.endswith(".rs"):
                continue
            with open(os.path.join(root, name), "r", encoding="utf-8", errors="replace") as f:
                text = f.read()
            for m in NATIVE_RE.finditer(text):
                natives.add(m.group(1))
    return natives


def method_parts(key):
    owner, rest = key.split("->", 1)
    name = rest.split("(", 1)[0]
    return owner, name


def is_native_handled(key, natives, native_by_owner):
    if key in natives:
        return True
    owner, name = method_parts(key)
    if owner in native_by_owner and name in native_by_owner[owner]:
        return True
    return False


def stub_method_lookup(owner, rest, stub_methods, hier):
    """Resolve exact method, following stub super/interfaces."""
    seen = set()
    stack = [owner]
    while stack:
        cls = stack.pop()
        if cls in seen:
            continue
        seen.add(cls)
        if "%s->%s" % (cls, rest) in stub_methods:
            return True
        stack.extend(hier.get(cls, []))
    return False


def analyze(apk, stubs_path, src_dir):
    items = dc.load_inputs(apk)
    apk_dexes = [dc.Dex(chunk) for _, chunk in items]
    apk_classes = defined_classes(apk_dexes)
    apk_methods = defined_methods(apk_dexes)

    _, stub_classes, stub_methods, hier = load_stubs(stubs_path)
    natives = load_natives(src_dir)
    native_by_owner = defaultdict(set)
    for key in natives:
        owner, name = method_parts(key)
        native_by_owner[owner].add(name)

    cov = dc.Coverage()
    for dex in apk_dexes:
        for _, code_off in dex.iter_methods():
            dc.scan_method(dex, code_off, cov)

    # Referenced classes and where the references come from.
    class_refs = Counter()
    for desc, n in cov.type_refs.items():
        class_refs[desc] += n
    for dex in apk_dexes:
        for i in range(dex.class_defs_size):
            cd = dex.class_def(i)
            sup = dex.descriptor(cd["super_idx"])
            if sup:
                class_refs[sup] += 1
            for iface in dex._type_list(cd["interfaces_off"]):
                class_refs[iface] += 1
    for ref, n in cov.method_refs.items():
        class_refs[ref.split("->", 1)[0]] += n
    for ref, n in cov.field_refs.items():
        class_refs[ref.split("->", 1)[0]] += n

    framework_refs = {d: n for d, n in class_refs.items()
                      if d.startswith(FRAMEWORK_PREFIXES)}

    stub_defined = {d for d in framework_refs if d in stub_classes}
    apk_defined_refs = {d for d in framework_refs if d in apk_classes}
    native_class_refs = {d for d in framework_refs if d in native_by_owner}
    missing_classes = {d: n for d, n in framework_refs.items()
                       if d not in apk_classes and d not in stub_classes
                       and d not in native_by_owner}
    native_only_classes = {d: n for d, n in framework_refs.items()
                           if d not in apk_classes and d not in stub_classes
                           and d in native_by_owner}

    # Referenced methods.
    missing_methods = Counter()
    covered_methods = Counter()
    missing_methods_by_class = defaultdict(Counter)
    for ref, n in cov.method_refs.items():
        owner = ref.split("->", 1)[0]
        if not owner.startswith(FRAMEWORK_PREFIXES):
            # Non-framework classes are APK-defined; anything else is a
            # third-party/lib class and outside the android.*/java.* scope.
            continue
        if ref in apk_methods:
            covered_methods[ref] += n
            continue
        rest = ref.split("->", 1)[1]
        if stub_method_lookup(owner, rest, stub_methods, hier):
            covered_methods[ref] += n
            continue
        if is_native_handled(ref, natives, native_by_owner):
            covered_methods[ref] += n
            continue
        missing_methods[ref] += n
        missing_methods_by_class[owner][ref] += n

    # Missing fields are reported as context only (counted, not prioritized).
    missing_fields = Counter()
    for ref, n in cov.field_refs.items():
        owner = ref.split("->", 1)[0]
        if owner.startswith(FRAMEWORK_PREFIXES) and owner not in apk_classes:
            if owner not in stub_classes:
                missing_fields[ref] += n

    return {
        "inputs": [label for label, _ in items],
        "apk_classes": len(apk_classes),
        "apk_methods": len(apk_methods),
        "stub_classes": len(stub_classes),
        "stub_methods": len(stub_methods),
        "native_keys": len(natives),
        "framework_classes_referenced": len(framework_refs),
        "class_refs": class_refs,
        "framework_refs": framework_refs,
        "apk_defined_refs": apk_defined_refs,
        "stub_defined": stub_defined,
        "native_only_classes": native_only_classes,
        "missing_classes": missing_classes,
        "method_refs_total": sum(cov.method_refs.values()),
        "distinct_methods_referenced": len(cov.method_refs),
        "covered_methods": covered_methods,
        "missing_methods": missing_methods,
        "missing_methods_by_class": missing_methods_by_class,
        "missing_fields": missing_fields,
        "cov": cov,
    }


def prio_classes(res):
    """Rank missing classes by references, with missing methods as a boost."""
    by_class_methods = res["missing_methods_by_class"]
    rows = []
    for desc, refs in res["missing_classes"].items():
        meth_refs = sum(by_class_methods.get(desc, Counter()).values())
        rows.append((refs + meth_refs, refs, meth_refs, desc))
    rows.sort(key=lambda r: (-r[0], r[3]))
    return rows


def prio_methods(res, prefixes=FRAMEWORK_PREFIXES):
    rows = []
    for ref, n in res["missing_methods"].items():
        owner = ref.split("->", 1)[0]
        if owner.startswith(prefixes):
            rows.append((n, ref))
    rows.sort(key=lambda r: (-r[0], r[1]))
    return rows


def fmt(n):
    return "{:,}".format(n)


def build_report(res, apk_path, top):
    cov = res["cov"]
    mc_rows = prio_classes(res)
    mm_rows = prio_methods(res)
    total_missing_class_refs = sum(res["missing_classes"].values())
    total_missing_method_refs = sum(res["missing_methods"].values())

    lines = []
    lines.append("# M3 API coverage report (%s)" % os.path.basename(apk_path))
    lines.append("")
    lines.append("Generated by `scripts/coverage_m3.py` (re-run to refresh).")
    lines.append("")
    lines.append("Input: `%s` (%s)" % (apk_path, ", ".join(res["inputs"])))
    lines.append("")
    lines.append("## Counts")
    lines.append("")
    lines.append("| metric | value |")
    lines.append("| --- | ---: |")
    lines.append("| APK classes defined | %s |" % fmt(res["apk_classes"]))
    lines.append("| APK methods defined | %s |" % fmt(res["apk_methods"]))
    lines.append("| stub classes defined (`android_stubs.dex`) | %s |" % fmt(res["stub_classes"]))
    lines.append("| stub methods declared | %s |" % fmt(res["stub_methods"]))
    lines.append("| native method keys (static scan of `src/`) | %s |" % fmt(res["native_keys"]))
    lines.append("| code items | %s |" % fmt(cov.code_items))
    lines.append("| instructions | %s |" % fmt(cov.instructions))
    lines.append("| distinct framework classes referenced | %s |" % fmt(res["framework_classes_referenced"]))
    lines.append("| framework classes defined in APK | %s |" % fmt(len(res["apk_defined_refs"])))
    lines.append("| framework classes in stubs | %s |" % fmt(len(res["stub_defined"])))
    lines.append("| framework classes covered only by natives | %s |" % fmt(len(res["native_only_classes"])))
    lines.append("| **missing framework classes** | **%s** |" % fmt(len(res["missing_classes"])))
    lines.append("| missing class references (weighted) | %s |" % fmt(total_missing_class_refs))
    lines.append("| distinct framework methods referenced | %s |" % fmt(res["distinct_methods_referenced"]))
    lines.append("| framework methods covered (APK/stubs/natives) | %s |" % fmt(len(res["covered_methods"])))
    lines.append("| **missing framework methods** | **%s** |" % fmt(len(res["missing_methods"])))
    lines.append("| missing method invocations (weighted) | %s |" % fmt(total_missing_method_refs))
    lines.append("| missing field accesses (context) | %s |" % fmt(sum(res["missing_fields"].values())))
    lines.append("")
    lines.append("Notes: coverage of a method = defined in the APK, declared in")
    lines.append("`android_stubs.dex` (including inherited stub members), or handled by a")
    lines.append("runtime native key. Classes in the APK itself and non-framework")
    lines.append("classes are outside the missing-API scope; class coverage treats a")
    lines.append("class with any native handler as native-covered.")
    lines.append("")

    half = max(1, top // 2)
    lines.append("## Prioritized top-%d missing framework classes (of %d)" %
                 (min(half, len(mc_rows)), len(mc_rows)))
    lines.append("")
    lines.append("Ranked by referenced class+method invocations.")
    lines.append("")
    lines.append("| # | class | class refs | missing method refs |")
    lines.append("| ---: | --- | ---: | ---: |")
    for i, (score, refs, meth_refs, desc) in enumerate(mc_rows[:half], 1):
        lines.append("| %d | `%s` | %s | %s |" % (i, desc, fmt(refs), fmt(meth_refs)))
    if not mc_rows:
        lines.append("| - | *(none)* | | |")
    lines.append("")

    rest = max(1, top - half)
    lines.append("## Prioritized top-%d missing framework methods (of %d)" %
                 (min(rest, len(mm_rows)), len(mm_rows)))
    lines.append("")
    lines.append("Ranked by invocation count.")
    lines.append("")
    lines.append("| # | method | invocations |")
    lines.append("| ---: | --- | ---: |")
    for i, (n, ref) in enumerate(mm_rows[:rest], 1):
        lines.append("| %d | `%s` | %s |" % (i, ref, fmt(n)))
    if not mm_rows:
        lines.append("| - | *(none)* | |")
    lines.append("")

    lines.append("## Reference: top missing `android.*` / `java.*` classes overall")
    lines.append("")
    lines.append("| class | class refs | missing method refs |")
    lines.append("| --- | ---: | ---: |")
    for score, refs, meth_refs, desc in mc_rows[:25]:
        lines.append("| `%s` | %s | %s |" % (desc, fmt(refs), fmt(meth_refs)))
    lines.append("")
    lines.append("## Reference: top missing methods overall")
    lines.append("")
    lines.append("| method | invocations |")
    lines.append("| --- | ---: |")
    for n, ref in mm_rows[:25]:
        lines.append("| `%s` | %s |" % (ref, fmt(n)))
    lines.append("")
    return "\n".join(lines)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("apk", nargs="?", default=DEFAULT_APK)
    ap.add_argument("--stubs", default=DEFAULT_STUBS)
    ap.add_argument("--src", default=SRC_DIR)
    ap.add_argument("--top", type=int, default=40,
                    help="total entries in the prioritized list (split classes/methods)")
    ap.add_argument("--out", default=DEFAULT_OUT)
    ap.add_argument("--no-write", action="store_true")
    args = ap.parse_args()

    res = analyze(args.apk, args.stubs, args.src)
    report = build_report(res, args.apk, args.top)
    if not args.no_write:
        os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
        with open(args.out, "w", encoding="utf-8", newline="\n") as f:
            f.write(report + "\n")
    print(report)
    print("Wrote %s" % args.out if not args.no_write else "(no write)")


if __name__ == "__main__":
    main()
