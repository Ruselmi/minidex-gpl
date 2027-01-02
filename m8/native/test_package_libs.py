#!/usr/bin/env python3
"""Tests for package_libs.py (portable, no compiler required)."""

from __future__ import annotations

import pathlib
import sys
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import package_libs  # noqa: E402


def touch_libs(directory: pathlib.Path, names: list[str]) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    for name in names:
        (directory / name).write_bytes(b"archive")


class PackageLibsTests(unittest.TestCase):
    def test_linux_layout_validates_and_packages_flat(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            lib_dir = root / "lib"
            touch_libs(lib_dir, [f"lib{name}.a" for name in package_libs.CORE_LIBS])
            package_libs.validate_lib_dir(lib_dir, "linux-x64")

            archive = package_libs.package(lib_dir, root / "dist", "linux-x64")
            self.assertEqual(archive.name, "minidex-m8-native-linux-x64.zip")
            with zipfile.ZipFile(archive) as zf:
                names = sorted(zf.namelist())
            expected = sorted(f"lib/lib{name}.a" for name in package_libs.CORE_LIBS)
            self.assertEqual(names, expected)

            extracted = package_libs.extract(archive, root / "unpacked", "linux-x64")
            self.assertEqual(extracted, root / "unpacked" / "lib")
            self.assertTrue((extracted / "libdynarmic.a").is_file())

    def test_linux_rejects_nested_archives(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            lib_dir = pathlib.Path(tmp) / "lib"
            nested = lib_dir / "sub"
            touch_libs(nested, [f"lib{name}.a" for name in package_libs.CORE_LIBS])
            with self.assertRaises(ValueError):
                package_libs.validate_lib_dir(lib_dir, "linux-x64")

    def test_linux_rejects_missing_dependency(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            lib_dir = pathlib.Path(tmp) / "lib"
            touch_libs(lib_dir, ["libminidex_m8_native.a", "libdynarmic.a"])
            with self.assertRaises(ValueError) as ctx:
                package_libs.validate_lib_dir(lib_dir, "linux-x64")
            self.assertIn("libfmt.a", str(ctx.exception))

    def test_windows_requires_lib_and_alias_files(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            lib_dir = pathlib.Path(tmp) / "lib"
            real_libs = [f"{name}.lib" for name in package_libs.CORE_LIBS]
            aliases = [f"lib{name}.a" for name in package_libs.ALIAS_DEPS]
            touch_libs(lib_dir, real_libs)
            with self.assertRaises(ValueError):
                package_libs.validate_lib_dir(lib_dir, "windows-x64")

            touch_libs(lib_dir, aliases)
            package_libs.validate_lib_dir(lib_dir, "windows-x64")
            archive = package_libs.package(lib_dir, pathlib.Path(tmp) / "dist", "windows-x64")
            self.assertEqual(archive.name, "minidex-m8-native-windows-x64.zip")
            extracted = package_libs.extract(archive, pathlib.Path(tmp) / "unpacked", "windows-x64")
            self.assertTrue((extracted / "dynarmic.lib").is_file())
            self.assertTrue((extracted / "libdynarmic.a").is_file())


if __name__ == "__main__":
    unittest.main()
