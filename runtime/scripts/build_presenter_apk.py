#!/usr/bin/env python3
"""Build and sign the M6 presenter and GLES probe APKs with SDK tools.

Sources live under tests/android_presenter/:
  presenter/  com.example.present.PresenterActivity (shows assets/m5-host.png)
  glprobe/    com.example.glprobe.GlActivity (GLES20 clear + triangle)

No Gradle is involved: aapt2 compiles and links resources, javac builds
against platforms/android-35/android.jar, d8 emits classes.dex, then
zipalign and apksigner produce installable debug-signed APKs.

Usage:
  python3 scripts/build_presenter_apk.py \\
      --asset m5-host.png --keystore install-debug.jks \\
      --out-dir .
"""

import argparse
import os
import re
import shlex
import shutil
import subprocess
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC_ROOT = ROOT / "tests" / "android_presenter"
MIN_SDK = "24"
TARGET_SDK = "35"
APPS = [
    ("presenter", "presenter-signed.apk"),
    ("glprobe", "glprobe-signed.apk"),
]


def run(command):
    print("+", shlex.join(str(part) for part in command), flush=True)
    subprocess.run([str(part) for part in command], check=True)


def find_sdk_root():
    for name in ("ANDROID_SDK_ROOT", "ANDROID_HOME"):
        value = os.environ.get(name)
        if value and Path(value).is_dir():
            return Path(value)
    for candidate in (
        Path("/usr/local/lib/android/sdk"),
        Path.home() / "Android" / "Sdk",
    ):
        if candidate.is_dir():
            return candidate
    raise SystemExit("Android SDK not found; set ANDROID_SDK_ROOT or ANDROID_HOME")


def version_key(path):
    parts = []
    for token in re.split(r"[.\-]", path.name):
        parts.append((0, int(token), "") if token.isdigit() else (1, 0, token))
    return tuple(parts)


def find_build_tools(sdk_root):
    root = sdk_root / "build-tools"
    versions = sorted((p for p in root.iterdir() if p.is_dir()), key=version_key)
    if not versions:
        raise SystemExit(f"no build-tools installed under {root}")
    return versions[-1]


def find_android_jar(sdk_root):
    jar = sdk_root / "platforms" / f"android-{TARGET_SDK}" / "android.jar"
    if not jar.is_file():
        raise SystemExit(f"missing {jar}")
    return jar


def find_executable(build_tools, name):
    for filename in (name, f"{name}.exe"):
        candidate = build_tools / filename
        if candidate.is_file():
            return candidate
    return None


def java_bin(name):
    candidate = shutil.which(name)
    if not candidate:
        raise SystemExit(f"{name} not found on PATH")
    return candidate


def d8_command(java, build_tools):
    executable = find_executable(build_tools, "d8")
    if executable:
        return [executable]
    jar = build_tools / "lib" / "d8.jar"
    if not jar.is_file():
        raise SystemExit(f"d8 executable or {jar} not found")
    return [java, "-cp", jar, "com.android.tools.r8.D8"]


def apksigner_command(java, build_tools):
    executable = find_executable(build_tools, "apksigner")
    if executable:
        return [executable]
    jar = build_tools / "lib" / "apksigner.jar"
    if not jar.is_file():
        raise SystemExit(f"apksigner executable or {jar} not found")
    return [java, "-cp", jar, "com.android.apksigner.ApkSignerTool"]


def build_app(app, asset, build_tools, android_jar, java, javac, work):
    app_dir = SRC_ROOT / app
    build_dir = work / app
    build_dir.mkdir(parents=True)

    res_zip = build_dir / "resources.zip"
    run(
        [
            find_executable(build_tools, "aapt2") or "aapt2",
            "compile",
            "--dir",
            app_dir / "res",
            "-o",
            res_zip,
        ]
    )

    assets = build_dir / "assets"
    assets.mkdir()
    shutil.copyfile(asset, assets / "m5-host.png")

    linked = build_dir / "linked.apk"
    run(
        [
            find_executable(build_tools, "aapt2") or "aapt2",
            "link",
            "-o",
            linked,
            "-I",
            android_jar,
            "--manifest",
            app_dir / "AndroidManifest.xml",
            "--min-sdk-version",
            MIN_SDK,
            "--target-sdk-version",
            TARGET_SDK,
            "--version-code",
            "1",
            "--version-name",
            "1.0",
            "-A",
            assets,
            res_zip,
        ]
    )

    classes = build_dir / "classes"
    classes.mkdir()
    java_sources = sorted((app_dir / "src").rglob("*.java"))
    run(
        [
            javac,
            "--release",
            "8",
            "-cp",
            android_jar,
            "-d",
            classes,
            *java_sources,
        ]
    )

    dex_dir = build_dir / "dex"
    dex_dir.mkdir()
    class_files = sorted(classes.rglob("*.class"))
    run(
        [
            *d8_command(java, build_tools),
            "--min-api",
            MIN_SDK,
            "--lib",
            android_jar,
            "--output",
            dex_dir,
            *class_files,
        ]
    )
    dex = dex_dir / "classes.dex"
    if not dex.is_file() or not dex.read_bytes().startswith(b"dex\n"):
        raise SystemExit(f"d8 did not produce {dex}")

    unaligned = build_dir / "unaligned.apk"
    with zipfile.ZipFile(linked, "r") as zin, zipfile.ZipFile(
        unaligned, "w", zipfile.ZIP_DEFLATED
    ) as zout:
        for item in zin.infolist():
            zout.writestr(item, zin.read(item.filename))
        zout.write(dex, "classes.dex")

    aligned = build_dir / "aligned.apk"
    zipalign = find_executable(build_tools, "zipalign")
    if not zipalign:
        raise SystemExit("zipalign not found in build-tools")
    run([zipalign, "-f", "4", unaligned, aligned])
    return aligned


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--asset", required=True, type=Path, help="PNG to embed as assets/m5-host.png")
    parser.add_argument("--keystore", required=True, type=Path, help="debug keystore for signing")
    parser.add_argument("--ks-pass", default="android")
    parser.add_argument("--key-pass", default="android")
    parser.add_argument("--alias", default="androiddebugkey")
    parser.add_argument("--out-dir", type=Path, default=ROOT)
    args = parser.parse_args()

    asset = args.asset.resolve()
    if not asset.is_file() or asset.stat().st_size == 0:
        raise SystemExit(f"asset missing or empty: {asset}")
    if not asset.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n":
        raise SystemExit(f"asset is not a PNG: {asset}")
    keystore = args.keystore.resolve()
    if not keystore.is_file():
        raise SystemExit(f"keystore missing: {keystore}")

    sdk_root = find_sdk_root()
    build_tools = find_build_tools(sdk_root)
    android_jar = find_android_jar(sdk_root)
    java = java_bin("java")
    javac = java_bin("javac")
    apksigner = apksigner_command(java, build_tools)
    args.out_dir.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="minidex-presenter-") as tmp:
        work = Path(tmp)
        for app, signed_name in APPS:
            aligned = build_app(app, asset, build_tools, android_jar, java, javac, work)
            signed = args.out_dir.resolve() / signed_name
            run(
                [
                    *apksigner,
                    "sign",
                    "--ks",
                    keystore,
                    "--ks-pass",
                    f"pass:{args.ks_pass}",
                    "--key-pass",
                    f"pass:{args.key_pass}",
                    "--ks-key-alias",
                    args.alias,
                    "--out",
                    signed,
                    aligned,
                ]
            )
            run([*apksigner, "verify", "--verbose", signed])
            print(f"wrote {signed} ({signed.stat().st_size} bytes)", flush=True)


if __name__ == "__main__":
    main()
