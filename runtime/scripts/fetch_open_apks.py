#!/usr/bin/env python3
"""Fetch the small open-source APK corpus used for real-world apkrun triage.

All packages are distributed on F-Droid (https://f-droid.org), each with a
free/open licence (see `LICENSE` column in APKS). The pinned sha256 digests
and byte sizes make the download reproducible; a mismatch is a hard error.

Usage:
  python scripts/fetch_open_apks.py [--dest tests/fixtures] [--only NAME ...]

Files are written as ``open_<name>.apk``; existing files that already match
their digest are skipped.
"""

import argparse
import hashlib
import sys
import urllib.error
import urllib.request
from pathlib import Path

REPO = "https://f-droid.org/repo/"
ROOT = Path(__file__).resolve().parent.parent

# name, F-Droid apk file, licence, upstream source, sha256, size
APKS = [
    (
        "red_screen",
        "org.vi_server.red_screen_3.apk",
        "MIT",
        "https://github.com/vi/redscreen.apk",
        "70e9b8490e5303210b93c7505e05f6b04724f20a426f5ac20c5d677b9147d085",
        17562,
    ),
    (
        "signboard",
        "com.veszelovszki.signboard_7.apk",
        "MIT",
        "https://github.com/vdavid/signboard",
        "53e15288f9382ec0f6df7d1bc2c23e4234d038f4e9bc0ddb2f08551a503b7976",
        30584,
    ),
    (
        "badpixels",
        "tk.al54.dev.badpixels_4.apk",
        "GPL-3.0-only",
        "https://github.com/SibDev/BadPixels",
        "43842c079c9f8cde375dc4a25ad62f7cd39237b4dcbf5ddbbb45738a620dd82f",
        13949,
    ),
    (
        "bizzle",
        "com.page.bizzle_2.apk",
        "GPL-3.0-only",
        "https://github.com/8izzle/page",
        "918a8e017d7fd0eb9cc42dccf583643c5040476c039481c786d2d4a8fd3b7f5c",
        21183,
    ),
    (
        "textlauncher",
        "ademar.textlauncher_10.apk",
        "MIT",
        "https://gitlab.com/ademar111190/textlauncher",
        "dbe9cbe58703b6a7f067bfa7338a4913a3fa043c6cbe161b46e87d1938a32bf3",
        25503,
    ),
    (
        "fileexplorer",
        "com.martinmimigames.simplefileexplorer_17.apk",
        "GPL-3.0-only",
        "https://github.com/martinmimigames/little-file-explorer",
        "49706bdf07c4e12165b4a6b8169500caa88e31b23ea0f89bfa72dd070c515a62",
        38042,
    ),
]


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def fetch(name, apk_name, license_, source, digest, size, dest):
    out = dest / f"open_{name}.apk"
    if out.is_file() and out.stat().st_size == size and sha256_file(out) == digest:
        print(f"ok   {out.name} ({size} bytes, cached)")
        return True
    url = REPO + apk_name
    print(f"get  {out.name} <- {url}")
    try:
        with urllib.request.urlopen(url, timeout=120) as r:
            data = r.read()
    except (urllib.error.URLError, TimeoutError) as e:
        print(f"FAIL {name}: {e}", file=sys.stderr)
        return False
    if len(data) != size or hashlib.sha256(data).hexdigest() != digest:
        print(
            f"FAIL {name}: digest/size mismatch "
            f"({len(data)} bytes, {hashlib.sha256(data).hexdigest()})",
            file=sys.stderr,
        )
        return False
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(data)
    print(f"ok   {out.name} ({size} bytes, {license_}, {source})")
    return True


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--dest", default=str(ROOT / "tests" / "fixtures"))
    ap.add_argument("--only", nargs="*", help="fetch only these corpus names")
    args = ap.parse_args()
    dest = Path(args.dest)
    selected = [a for a in APKS if not args.only or a[0] in args.only]
    if args.only and not selected:
        print(f"unknown corpus name(s): {args.only}", file=sys.stderr)
        return 2
    failed = 0
    for name, apk_name, license_, source, digest, size in selected:
        if not fetch(name, apk_name, license_, source, digest, size, dest):
            failed += 1
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
