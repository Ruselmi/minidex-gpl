#!/usr/bin/env python3
"""M0: build the Android 17 platform staging image for the compatibility layer.

Input: a raw Android 17 super.img (Cuttlefish/GSI) or an already extracted
partition root (containing system_a/, system_ext_a/, product_a/).
Output: <out>/image17 with:
  system/framework/classes*.dex   merged platform DEX (DEX v41)
  system/framework/framework-res.apk
  system/build.prop
  platform.json                    build facts + jar inventory

GPL-3.0-or-later.
"""
import argparse
import hashlib
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

NEEDED_PARTS = ("system_a", "system_ext_a", "product_a")

# JARs that live directly in <root>/system/framework and belong to the platform.
SYSTEM_JARS = (
    "framework.jar",
    "framework-graphics.jar",
    "ext.jar",
    "telephony-common.jar",
    "voip-common.jar",
    "ims-common.jar",
    "com.android.location.provider.jar",
    "com.android.media.remotedisplay.jar",
    "com.android.mediadrm.signer.jar",
    "com.android.nfc_extras.jar",
    "framework-location.jar",
    "framework-ondeviceintelligence-platform.jar",
    "javax.obex.jar",
    "org.apache.http.legacy.jar",
    "com.android.future.usb.accessory.jar",
    "android.test.base.jar",
    "android.test.mock.jar",
    "android.test.runner.jar",
)

# APEX modules whose classes apps/our framework need at runtime.
APEX_MODULES = (
    "com.android.art",
    "com.android.conscrypt",
    "com.android.i18n",
    "com.android.media",
    "com.android.mediaprovider",
    "com.android.permission",
    "com.android.sdkext",
    "com.android.wifi",
    "com.android.tethering",
    "com.android.os.statsd",
    "com.android.adservices",
    "com.android.appsearch",
    "com.android.ipsec",
    "com.android.healthfitness",
    "com.android.configinfrastructure",
    "com.android.devicelock",
    "com.android.crashrecovery",
    "com.android.profiling",
    "com.android.scheduling",
    "com.android.ondevicepersonalization",
    "com.android.npumanager",
    "com.android.uprobestats",
    "com.android.telephonycore",
    "com.android.uwb",
    "com.android.webapp",
    "com.android.bt",
    "com.android.nfcservices",
)

APEX_SKIP_JAR_PREFIX = ("service-",)
APEX_SKIP_JAR_NAMES = ("ons-lib.jar",)


def die(msg):
    print(f"[ERR] {msg}", file=sys.stderr)
    sys.exit(1)


def which_or_env(env, names):
    p = os.environ.get(env)
    if p:
        return p
    for n in names:
        p = shutil.which(n)
        if p:
            return p
    return None


def parse_super(path):
    """Return {partition_name: (offset, size)} from a raw liblp super image."""
    with open(path, "rb") as f:
        head = f.read(4 * 1024 * 1024)
    if len(head) < 8704:
        die(f"{path} too small to be a super image")
    if head[:4] == b"\x3a\xff\x26\xed":
        die("super image is Android sparse; run simg2img first")
    magic, = struct.unpack_from("<I", head, 4096)
    if magic != 0x616C4467:
        die(f"liblp geometry magic mismatch: {magic:#x}")
    base = head.find(b"\x30\x50\x4c\x41")
    if base < 0:
        die("liblp metadata header not found")
    hdr = head[base:base + 128]
    tables_size, = struct.unpack_from("<I", hdr, 44)
    tables = head[base + 128:base + 128 + tables_size]
    descs = {}
    p = 80
    for name in ("partitions", "extents", "groups", "block_devices"):
        toff, num, esz = struct.unpack_from("<III", hdr, p)
        descs[name] = (toff, num, esz)
        p += 12
    toff, num, esz = descs["extents"]
    extents = []
    for i in range(num):
        e = tables[toff + i * esz:toff + (i + 1) * esz]
        ns, _tt, td, _ts = struct.unpack_from("<QIQI", e, 0)
        extents.append((td * 512, ns * 512))
    toff, num, esz = descs["partitions"]
    parts = {}
    for i in range(num):
        e = tables[toff + i * esz:toff + (i + 1) * esz]
        nm = e[:36].split(b"\0")[0].decode()
        _attr, first, count, _grp = struct.unpack_from("<IIII", e, 36)
        if count == 0:
            continue
        off = extents[first][0]
        size = sum(extents[first + j][1] for j in range(count))
        parts[nm] = (off, size)
    return parts


def extract_partition(super_path, out_path, off, size):
    with open(super_path, "rb") as f, open(out_path, "wb") as o:
        f.seek(off)
        left = size
        while left > 0:
            b = f.read(min(16 * 1024 * 1024, left))
            if not b:
                break
            o.write(b)
            left -= len(b)


def extract_erofs(img, outdir):
    """Extract an EROFS image and return the directory holding its root tree."""
    outdir = os.path.abspath(outdir)
    os.makedirs(outdir, exist_ok=True)
    tool = os.environ.get("EROFS_EXTRACT")
    if tool:
        r = subprocess.run([tool, img, outdir], capture_output=True, text=True)
        if r.returncode != 0:
            die(f"EROFS_EXTRACT failed: {r.stderr.strip() or r.stdout.strip()}")
    elif shutil.which("fsck.erofs"):
        r = subprocess.run(["fsck.erofs", f"--extract={outdir}", img],
                           capture_output=True, text=True)
        if r.returncode != 0:
            die(f"fsck.erofs failed: {r.stderr.strip()}")
        return outdir
    else:
        die("no EROFS extractor: set EROFS_EXTRACT or install erofs-utils (fsck.erofs)")
    stem = os.path.splitext(os.path.basename(img))[0]
    nested = os.path.join(outdir, stem)
    if os.path.isdir(nested):
        for child in os.listdir(nested):
            dst = os.path.join(outdir, child)
            if os.path.exists(dst):
                shutil.rmtree(dst) if os.path.isdir(dst) else os.remove(dst)
            shutil.move(os.path.join(nested, child), dst)
        os.rmdir(nested)
    return outdir


def seven_zip():
    z = which_or_env("SEVEN_ZIP", ("7z", "7zz", "7za"))
    if not z:
        die("7-Zip not found: set SEVEN_ZIP or put 7z on PATH")
    return z


def extract_apex_jars(apex_path, workdir):
    """Extract javalib/*.jar from an APEX (APEX zip -> ext4/erofs payload)."""
    z = zipfile.ZipFile(apex_path)
    payload = z.read("apex_payload.img")
    os.makedirs(workdir, exist_ok=True)
    if payload[1024:1028] == b"\xe2\xe1\xf5\xe0":
        img = os.path.join(workdir, "apex_payload.img")
        with open(img, "wb") as f:
            f.write(payload)
        root = extract_erofs(img, os.path.join(workdir, "x"))
        jdir = os.path.join(root, "javalib")
        os.remove(img)
        if not os.path.isdir(jdir):
            return []
        return [os.path.join(jdir, n) for n in os.listdir(jdir) if n.endswith(".jar")]
    # ext4 payload: let 7-Zip extract the javalib directory.
    img = os.path.join(workdir, "apex_payload.img")
    with open(img, "wb") as f:
        f.write(payload)
    out = os.path.join(workdir, "x")
    r = subprocess.run([seven_zip(), "x", "-y", f"-o{out}", img, "javalib/*"],
                       capture_output=True, text=True)
    os.remove(img)
    jdir = os.path.join(out, "javalib")
    if r.returncode != 0 or not os.path.isdir(jdir):
        return []
    return [os.path.join(jdir, n) for n in os.listdir(jdir) if n.endswith(".jar")]


def read_build_props(path):
    out = {}
    with open(path, "r", encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            k, v = line.split("=", 1)
            out[k] = v
    return out


def dex_stats(path_or_bytes):
    """Return (version, class_count) of the first classes*.dex in a jar/zip."""
    if isinstance(path_or_bytes, (bytes, bytearray)):
        data = bytes(path_or_bytes)
    else:
        with open(path_or_bytes, "rb") as f:
            data = f.read()
    if data[:4] != b"PK\x03\x04":
        return None, None
    import io
    z = zipfile.ZipFile(io.BytesIO(data))
    total = 0
    ver = None
    for n in sorted(z.namelist()):
        if not n.endswith(".dex"):
            continue
        b = z.read(n)
        if b[:4] != b"dex\n":
            continue
        if ver is None:
            ver = b[4:7].decode("ascii", "replace")
        total += struct.unpack_from("<I", b, 0x60)[0]
    return ver, total


def build_stubs(dex_dir, dex_files, out_jar, dex2jar_cp, work):
    """Convert the merged DEX files to .class files (hidden-API stubs for javac)."""
    from concurrent.futures import ThreadPoolExecutor
    os.makedirs(work, exist_ok=True)
    jars = []
    for n in dex_files:
        jars.append((os.path.join(dex_dir, n), os.path.join(work, n[:-4] + ".jar")))

    def one(pair):
        src, dst = pair
        cmd = ["java", "-Xmx3g", "-cp", dex2jar_cp,
               "com.googlecode.dex2jar.tools.Dex2jarCmd", "-f", "-o", dst, src]
        r = subprocess.run(cmd, capture_output=True, text=True)
        if r.returncode != 0:
            die(f"dex2jar failed on {os.path.basename(src)}: {r.stderr[-1000:]}")

    with ThreadPoolExecutor(max_workers=4) as ex:
        list(ex.map(one, jars))
    seen = set()
    with zipfile.ZipFile(out_jar, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as out:
        for _src, dst in jars:
            with zipfile.ZipFile(dst) as z:
                for i in z.infolist():
                    if i.filename.endswith("/") or i.filename.startswith("META-INF/"):
                        continue
                    if i.filename in seen:
                        continue
                    seen.add(i.filename)
                    out.writestr(i, z.read(i.filename))
    print(f"[stub] {out_jar}: {len(seen)} classes")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def find_root(args, tmp):
    if args.root:
        root = args.root
        for p in NEEDED_PARTS:
            if not os.path.isdir(os.path.join(root, p)):
                die(f"{root} has no {p}/ directory")
        return root
    if not args.super:
        die("pass --super SUPER.IMG or --root EXTRACTED_TREE")
    parts = parse_super(args.super)
    combined = os.path.join(tmp, "root")
    os.makedirs(combined, exist_ok=True)
    for p in NEEDED_PARTS:
        if p not in parts:
            die(f"partition {p} not found in super image")
        img = os.path.join(tmp, p + ".img")
        off, size = parts[p]
        print(f"[part] extracting {p} ({size / 1e6:.1f} MB)")
        extract_partition(args.super, img, off, size)
        extract_erofs(img, os.path.join(combined, p))
        os.remove(img)
    return combined


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--super", help="raw Android 17 super.img")
    ap.add_argument("--root", help="already extracted tree with system_a/, ...")
    ap.add_argument("--out", default="out/image17")
    ap.add_argument("--d8", help="path to d8.jar (default: $D8_JAR)")
    ap.add_argument("--no-merge", action="store_true",
                    help="stage jars without running D8")
    ap.add_argument("--stubs", action="store_true",
                    help="also build fwstubs.jar (needs --dex2jar / DEX2JAR_LIB)")
    ap.add_argument("--dex2jar", help="dex-tools lib directory (jars inside)")
    args = ap.parse_args()

    out = os.path.abspath(args.out)
    os.makedirs(out, exist_ok=True)
    tmp = tempfile.mkdtemp(prefix="a17img-")
    try:
        root = find_root(args, tmp)
        sysroot = os.path.join(root, "system_a", "system")
        fw = os.path.join(sysroot, "framework")
        jars = []
        for n in SYSTEM_JARS:
            p = os.path.join(fw, n)
            if os.path.isfile(p):
                jars.append(p)
        # framework-res and build props
        fres = os.path.join(fw, "framework-res.apk")
        if not os.path.isfile(fres):
            die("framework-res.apk not found")
        with open(os.path.join(root, "system_a", "system", "build.prop"), "rb") as f:
            props = read_build_props(os.path.join(root, "system_a", "system", "build.prop"))

        # platform jars from APEXes
        apex_dir = os.path.join(sysroot, "apex")
        for mod in APEX_MODULES:
            a = os.path.join(apex_dir, mod + ".apex")
            if not os.path.isfile(a):
                continue
            ws = os.path.join(tmp, "apex-" + mod)
            for p in extract_apex_jars(a, ws):
                base = os.path.basename(p)
                if base.startswith(APEX_SKIP_JAR_PREFIX) or base in APEX_SKIP_JAR_NAMES:
                    continue
                jars.append(p)

        # dedupe by basename, first wins
        seen = {}
        uniq = []
        for p in jars:
            b = os.path.basename(p)
            if b in seen:
                print(f"[warn] duplicate jar {b}: keeping {seen[b]}, dropping {p}")
                continue
            seen[b] = p
            uniq.append(p)
        jars = uniq

        inv = []
        for p in jars:
            ver, ncls = dex_stats(p)
            inv.append({"name": os.path.basename(p), "path": p,
                        "bytes": os.path.getsize(p), "sha256": sha256(p),
                        "dex": ver, "classes": ncls})
            print(f"[jar] {os.path.basename(p)}: dex {ver}, {ncls} classes")

        dex_out = os.path.join(out, "system", "framework")
        os.makedirs(dex_out, exist_ok=True)
        for old in os.listdir(dex_out):
            if old.startswith("classes") and old.endswith(".dex"):
                os.remove(os.path.join(dex_out, old))

        merged = []
        if not args.no_merge:
            d8 = args.d8 or os.environ.get("D8_JAR")
            if not d8 or not os.path.isfile(d8):
                die("d8.jar not found: pass --d8 or --no-merge")
            print(f"[d8] merging {len(jars)} jars ...")
            cmd = ["java", "-Dcom.android.tools.r8.dexContainerExperiment",
                   "-Xmx6g", "-cp", d8, "com.android.tools.r8.D8",
                   "--release", "--min-api", "37", "--android-platform-build",
                   "--no-desugaring", "--output", dex_out] + jars
            r = subprocess.run(cmd, capture_output=True, text=True)
            if r.returncode != 0:
                print(r.stdout[-4000:])
                print(r.stderr[-4000:], file=sys.stderr)
                die("D8 merge failed")
            merged = sorted(n for n in os.listdir(dex_out)
                            if n.startswith("classes") and n.endswith(".dex"))
            for n in merged:
                p = os.path.join(dex_out, n)
                print(f"[dex] {n}: {os.path.getsize(p) / 1e6:.1f} MB")
        else:
            print("[warn] --no-merge: jars staged only")

        shutil.copyfile(fres, os.path.join(dex_out, "framework-res.apk"))
        with open(os.path.join(out, "system", "build.prop"), "w") as f:
            for k, v in props.items():
                f.write(f"{k}={v}\n")

        stub_path = None
        if args.stubs and merged:
            cp = args.dex2jar or os.environ.get("DEX2JAR_LIB")
            if not cp:
                die("--stubs needs --dex2jar or DEX2JAR_LIB")
            if os.path.isdir(cp):
                cp = os.path.join(cp, "*")
            stub_path = os.path.join(out, "fwstubs.jar")
            build_stubs(dex_out, merged, stub_path, cp, os.path.join(tmp, "stubs"))

        dex_info = []
        for n in merged:
            p = os.path.join(dex_out, n)
            data = open(p, "rb").read()
            version = data[4:7].decode("ascii", "replace")
            entries = 0
            classes = 0
            off = 0
            while off + 0x78 <= len(data) and data[off:off + 4] == b"dex\n":
                hs = struct.unpack_from("<I", data, off + 0x24)[0]
                fs = struct.unpack_from("<I", data, off + 0x20)[0]
                classes += struct.unpack_from("<I", data, off + 0x60)[0]
                entries += 1
                if not (version == "041" and hs >= 0x78):
                    break
                container_size = struct.unpack_from("<I", data, off + 0x70)[0]
                off += fs
                if off >= container_size:
                    break
            dex_info.append({"name": n, "bytes": os.path.getsize(p),
                             "version": version, "classes": classes,
                             "logical_dex": entries})

        info = {
            "android": {
                "release": props.get("ro.build.version.release"),
                "sdk": props.get("ro.build.version.sdk"),
                "sdk_full": props.get("ro.build.version.sdk_full"),
                "codename": props.get("ro.build.version.codename"),
                "security_patch": props.get("ro.build.version.security_patch"),
                "fingerprint": props.get("ro.build.fingerprint"),
            },
            "jars": [{k: v for k, v in j.items() if k != "path"} for j in inv],
            "framework_res": "system/framework/framework-res.apk",
            "dex": merged,
            "dex_info": dex_info,
            "stubs": "fwstubs.jar" if stub_path else None,
        }
        with open(os.path.join(out, "platform.json"), "w") as f:
            json.dump(info, f, indent=2)
        print(f"[ok] wrote {out}")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
