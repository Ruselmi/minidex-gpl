#!/usr/bin/env python3
"""Validate and package the flat M8 native static library directory.

m8/build.rs expects a single flat directory (M8_NATIVE_LIB_DIR) containing
minidex_m8_native, dynarmic, and every static dependency (mcl, fmt, Zydis,
Zycore). Linux builds emit lib<name>.a archives; MSVC builds emit <name>.lib
files plus the lib<name>.a aliases copied next to them by
m8/native/CMakeLists.txt so build.rs can discover the dependencies.

The packaged archive always puts the flat directory at its root as lib/, so
unpacking it yields a directory that can be passed straight to
M8_NATIVE_LIB_DIR.
"""

from __future__ import annotations

import argparse
import pathlib
import sys
import zipfile

CORE_LIBS = ("minidex_m8_native", "dynarmic", "mcl", "fmt", "Zydis", "Zycore")
ALIAS_DEPS = ("dynarmic", "mcl", "fmt", "Zydis", "Zycore")
ARCHIVE_ROOT = "lib"


def normalize_platform(platform: str) -> str:
    value = platform.strip().lower()
    if value.startswith("windows"):
        return "windows-x64" if "x86" not in value and "arm" not in value else value
    if value.startswith("linux"):
        return "linux-x64" if "x86" not in value and "arm" not in value else value
    raise ValueError(f"unsupported platform: {platform!r}")


def expected_files(platform: str) -> list[str]:
    platform = normalize_platform(platform)
    if platform.startswith("windows"):
        required = [f"{lib}.lib" for lib in CORE_LIBS]
        required += [f"lib{lib}.a" for lib in ALIAS_DEPS]
        return required
    return [f"lib{lib}.a" for lib in CORE_LIBS]


def validate_lib_dir(lib_dir: pathlib.Path, platform: str) -> None:
    lib_dir = pathlib.Path(lib_dir)
    if not lib_dir.is_dir():
        raise ValueError(f"library directory does not exist: {lib_dir}")
    missing = []
    for name in expected_files(platform):
        candidate = lib_dir / name
        if not candidate.is_file() or candidate.stat().st_size == 0:
            missing.append(name)
    if missing:
        expected = ", ".join(expected_files(platform))
        raise ValueError(
            f"flat library directory {lib_dir} is missing required archives "
            f"{', '.join(missing)} for {normalize_platform(platform)} "
            f"(expected: {expected})"
        )


def package(lib_dir: pathlib.Path, out_dir: pathlib.Path, platform: str) -> pathlib.Path:
    lib_dir = pathlib.Path(lib_dir)
    out_dir = pathlib.Path(out_dir)
    platform = normalize_platform(platform)
    validate_lib_dir(lib_dir, platform)
    out_dir.mkdir(parents=True, exist_ok=True)
    archive = out_dir / f"minidex-m8-native-{platform}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zf:
        for entry in sorted(lib_dir.iterdir()):
            if entry.is_file():
                zf.write(entry, f"{ARCHIVE_ROOT}/{entry.name}")
    return archive


def extract(archive: pathlib.Path, dest: pathlib.Path, platform: str) -> pathlib.Path:
    archive = pathlib.Path(archive)
    dest = pathlib.Path(dest)
    platform = normalize_platform(platform)
    if not archive.is_file():
        raise ValueError(f"archive does not exist: {archive}")
    dest.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(archive) as zf:
        for info in zf.infolist():
            target = (dest / info.filename).resolve()
            root = dest.resolve()
            if root != target and root not in target.parents:
                raise ValueError(f"archive entry escapes destination: {info.filename}")
        zf.extractall(dest)
    lib_dir = dest / ARCHIVE_ROOT
    validate_lib_dir(lib_dir, platform)
    return lib_dir


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    verify = sub.add_parser("verify", help="validate a flat library directory")
    verify.add_argument("--lib-dir", required=True, type=pathlib.Path)
    verify.add_argument("--platform", required=True)

    pack = sub.add_parser("package", help="validate and zip a flat library directory")
    pack.add_argument("--lib-dir", required=True, type=pathlib.Path)
    pack.add_argument("--platform", required=True)
    pack.add_argument("--out-dir", required=True, type=pathlib.Path)

    unpack = sub.add_parser("extract", help="unpack and validate a release archive")
    unpack.add_argument("--archive", required=True, type=pathlib.Path)
    unpack.add_argument("--dest", required=True, type=pathlib.Path)
    unpack.add_argument("--platform", required=True)

    args = parser.parse_args(argv)
    try:
        if args.command == "verify":
            validate_lib_dir(args.lib_dir, args.platform)
            print(args.lib_dir)
        elif args.command == "package":
            archive = package(args.lib_dir, args.out_dir, args.platform)
            print(archive)
        elif args.command == "extract":
            lib_dir = extract(args.archive, args.dest, args.platform)
            print(lib_dir)
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
