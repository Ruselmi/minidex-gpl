#!/usr/bin/env python3
"""Build malformed AXML manifests for the APK/AXML robustness tests.

Produces tests/fixtures/bad_axml_*.apk.  Run from the runtime directory:
    python scripts/build_bad_axml_apks.py
"""

import os
import struct
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
FIXTURES = os.path.join(HERE, "..", "tests", "fixtures")


def u16(v):
    return struct.pack("<H", v)


def u32(v):
    return struct.pack("<I", v)


def doc(*chunks):
    """Wrap chunks in an AXML document header with a consistent total size."""
    body = b"".join(chunks)
    return u16(0x0003) + u16(8) + u32(8 + len(body)) + body


def chunk(ty, hsize, payload, size=None):
    if size is None:
        size = 8 + len(payload)
    return u16(ty) + u16(hsize) + u32(size) + payload


def _pool_chunk(strings_start, offsets, data, *, flags, count=None, size=None,
                hsize=28):
    if count is None:
        count = len(offsets)
    if size is None:
        size = 28 + 4 * len(offsets) + len(data)
    body = bytearray()
    body += u16(0x0001)
    body += u16(hsize)
    body += u32(size)
    body += u32(count)
    body += u32(0)  # styleCount
    body += u32(flags)
    body += u32(strings_start)
    body += u32(0)  # stylesStart
    for o in offsets:
        body += u32(o)
    body += data
    return bytes(body)


def utf16_pool(strings):
    """UTF-16 string pool (flags=0).  Entries may be str or raw unit lists."""
    data = bytearray()
    offsets = []
    for s in strings:
        offsets.append(len(data))
        if isinstance(s, str):
            units = [ord(c) if ord(c) <= 0xFFFF else 0xD800 for c in s]
            raw = s.encode("utf-16-le")
            data += u16(len(raw) // 2)
            data += raw
        else:
            data += u16(len(s))
            for u in s:
                data += u16(u)
        data += u16(0)
    while len(data) % 4:
        data.append(0)
    return _pool_chunk(28 + 4 * len(strings), offsets, bytes(data), flags=0)


def utf8_pool(strings):
    """UTF-8 string pool (flags=0x100).  Entries may be str or raw bytes."""
    data = bytearray()
    offsets = []
    for s in strings:
        offsets.append(len(data))
        if isinstance(s, str):
            raw = s.encode("utf-8")
            char_len = len(s.encode("utf-16-le")) // 2
        else:
            raw = s
            char_len = len(raw)
        data += bytes([char_len, len(raw)]) + raw + b"\x00"
    while len(data) % 4:
        data.append(0)
    return _pool_chunk(28 + 4 * len(strings), offsets, bytes(data), flags=0x100)


def start_elem(name_idx, attrs=(), *, attr_start=20, attr_size=20,
               attr_count=None):
    """attrs: list of (attr_name_idx, raw_idx, data_type, data)."""
    if attr_count is None:
        attr_count = len(attrs)
    size = 8 + 16 + attr_start + attr_size * attr_count if attrs else 36
    body = bytearray()
    body += u32(0)  # line
    body += u32(0xFFFFFFFF)  # comment
    body += u32(0xFFFFFFFF)  # ns
    body += u32(name_idx)
    body += u16(attr_start)
    body += u16(attr_size)
    body += u16(attr_count)
    body += u16(0) + u16(0) + u16(0)
    for aname, raw, dtype, data in attrs:
        body += u32(0xFFFFFFFF)
        body += u32(aname)
        body += u32(raw)
        body += u16(8)
        body += b"\x00"
        body += bytes([dtype])
        body += u32(data)
    size = 8 + len(body)
    return u16(0x0102) + u16(16) + u32(size) + bytes(body)


def end_elem(name_idx, *, size=24):
    body = u32(0) + u32(0xFFFFFFFF) + u32(0xFFFFFFFF) + u32(name_idx)
    raw = u16(0x0103) + u16(16) + u32(size) + body
    return raw[:size] if len(raw) > size else raw


def write_apk(name, manifest_bytes):
    path = os.path.join(FIXTURES, name)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as zf:
        zf.writestr("AndroidManifest.xml", manifest_bytes)
        zf.writestr("classes.dex", b"dex\n041\x00")
    print("wrote", os.path.relpath(path, HERE))


def build_fixtures():
    # 1. UTF-8 pool whose single string offset points far past the chunk.
    #    This is the review-m2 H3 repro (badpool_utf8.apk).
    pool = bytearray(utf8_pool(["manifest"]))
    pool[28:32] = u32(0xFFFF)
    write_apk("bad_axml_utf8_oob_offset.apk", doc(bytes(pool)))

    # 2. UTF-8 pool string whose declared byte length runs past the chunk.
    pool = bytearray(utf8_pool(["abcdefgh"]))
    data_at = 28 + 4
    pool[data_at + 1] = 0x7F  # byte length
    write_apk("bad_axml_utf8_oversize_len.apk", doc(bytes(pool)))

    # 3. UTF-8 two-byte length prefix split by the end of the document.
    pool = bytearray(utf8_pool(["x"]))
    pool[-1] = 0x81  # high-bit first length byte at the very end of the chunk
    pool[20:24] = u32(len(pool) - 1)  # stringsStart -> last byte
    pool[28:32] = u32(0)  # offset 0
    write_apk("bad_axml_utf8_split_len.apk", doc(bytes(pool)[:len(pool)]))

    # 4. UTF-8 pool with bytes that are not valid UTF-8.
    write_apk("bad_axml_utf8_invalid.apk", doc(utf8_pool([b"\xff\xfe"])))

    # 5. UTF-16 pool with an unpaired surrogate.
    write_apk("bad_axml_utf16_unpaired.apk", doc(utf16_pool([[0xD800]])))

    # 6. UTF-16 long-string length word claims more data than the chunk has.
    data = bytearray()
    data += u16(0x8001)  # 1 unit in the high word, low word in next u16
    data += u16(0x00FF)  # total length = (1 << 16) | 0xFF
    data += u16(0x0041) + u16(0)  # one unit + terminator only
    pool = _pool_chunk(28 + 4, [0], bytes(data), flags=0)
    write_apk("bad_axml_utf16_oversize_len.apk", doc(pool))

    # 7. String pool count claims 2^32-1 strings.
    pool = bytearray(utf16_pool(["a", "b"]))
    pool[8:12] = u32(0xFFFFFFFF)
    write_apk("bad_axml_pool_count_huge.apk", doc(bytes(pool)))

    # 8. stringsStart points beyond the chunk.
    pool = bytearray(utf16_pool(["a", "b"]))
    pool[20:24] = u32(0xFFFFFF)
    write_apk("bad_axml_pool_strings_start_oob.apk", doc(bytes(pool)))

    # 9. String pool headerSize smaller than the 28-byte header.
    pool = bytearray(utf16_pool(["a"]))
    pool[2:4] = u16(12)
    write_apk("bad_axml_pool_bad_hsize.apk", doc(bytes(pool)))

    # 10. A pool string offset exactly at the chunk end.
    pool = bytearray(utf16_pool(["a"]))
    size = struct.unpack_from("<I", pool, 4)[0]
    pool[20:24] = u32(size)
    pool[28:32] = u32(0)
    write_apk("bad_axml_pool_string_at_end.apk", doc(bytes(pool)))

    # 11. Document total size larger than the available bytes.
    write_apk("bad_axml_manifest_truncated.apk", u16(0x0003) + u16(8) + u32(512))

    # 12. Document header declares a total smaller than the header itself.
    write_apk("bad_axml_header_total_zero.apk", u16(0x0003) + u16(8) + u32(0))

    # 13. Chunk with size 0 (must not loop forever or panic).
    write_apk(
        "bad_axml_chunk_size_zero.apk",
        u16(0x0003) + u16(8) + u32(16) + u16(0x0001) + u16(8) + u32(0),
    )

    # 14. String pool chunk extends past the document total.
    pool = utf16_pool(["manifest"])
    cut_total = 8 + len(pool) - 4
    raw = u16(0x0003) + u16(8) + u32(cut_total) + pool
    write_apk("bad_axml_chunk_out_of_range.apk", raw)

    # 15. End-element chunk whose declared size (8) is too small to hold the
    #     name index at offset 20 (the review-m2 H3 crash).
    write_apk(
        "bad_axml_end_elem_truncated.apk",
        doc(utf16_pool(["manifest"]), u16(0x0103) + u16(8) + u32(8)),
    )

    # 16. Start-element chunk with only its 16-byte node header.
    start_short = u16(0x0102) + u16(16) + u32(16) + u32(0) + u32(0xFFFFFFFF)
    write_apk(
        "bad_axml_start_elem_truncated.apk",
        doc(utf16_pool(["manifest"]), start_short),
    )

    # 17. Start element with attributeSize 0 and one attribute.
    strings = ["manifest", "package", "x"]
    pool = utf16_pool(strings)
    elem = bytearray(start_elem(0, [(1, 0xFFFFFFFF, 0x03, 2)]))
    elem[26:28] = u16(0)  # attributeSize = 0
    write_apk("bad_axml_attr_size_zero.apk", doc(pool, bytes(elem)))

    # 18. Start element declares one attribute but its chunk ends right
    #     after the element header.
    elem = bytearray(start_elem(0, [], attr_count=1))
    elem[4:8] = u32(36)
    elem = elem[:36]
    write_apk("bad_axml_attr_truncated.apk", doc(pool, bytes(elem)))

    # 19. Attribute count far beyond the chunk.
    elem = bytearray(start_elem(0, [(1, 0xFFFFFFFF, 0x03, 2)]))
    elem[28:30] = u16(0xFFFF)
    write_apk("bad_axml_attr_count_huge.apk", doc(pool, bytes(elem)))

    # 20. End element with a name index past the string pool (must not panic;
    #     names resolve to "" and parsing continues).
    elem = end_elem(0xFFFF)
    write_apk("bad_axml_end_elem_name_oob.apk", doc(pool, elem))


def main():
    os.makedirs(FIXTURES, exist_ok=True)
    build_fixtures()


if __name__ == "__main__":
    main()
