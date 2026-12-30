#!/usr/bin/env python3
"""Dump metadata logical partition (liblp) dari super.img RAW.

Pengganti lpdump yang tidak ada di otatools.zip build Cuttlefish ini.
GPL-3.0-or-later.
"""
import struct
import sys


def main(path):
    with open(path, "rb") as f:
        data = f.read(1024 * 1024)
    if len(data) < 8192:
        print("ERROR: berkas terlalu kecil untuk super.img")
        return 1
    if data[:4].hex() == "3aff26ed":
        print("ERROR: image masih Android sparse, bukan RAW")
        return 1
    geo_magic, = struct.unpack("<I", data[4096:4100])
    if geo_magic != 0x616C4467:
        print(f"ERROR: geometry magic tidak dikenal {geo_magic:#x}")
        return 1
    meta_max, meta_slots, logical_blk = struct.unpack("<III", data[4136:4148])
    print(f"metadata_max_size={meta_max} metadata_slot_count={meta_slots} "
          f"logical_block_size={logical_blk}")
    base = data.find(b"\x30\x50\x4c\x41")
    if base < 0:
        print("ERROR: header metadata LP tidak ditemukan")
        return 1
    h = data[base:base + 128]
    major, minor, hsize = struct.unpack("<HHI", h[4:12])
    tables_size, = struct.unpack("<I", h[44:48])
    print(f"metadata version={major}.{minor} header_size={hsize} "
          f"tables_size={tables_size}")
    descs = []
    p = 80
    for name in ("partitions", "extents", "groups", "block_devices"):
        toff, num, esz = struct.unpack("<III", h[p:p + 12])
        descs.append((name, toff, num, esz))
        p += 12
    tables = data[base + hsize:base + hsize + tables_size]
    extents = []
    for name, toff, num, esz in descs:
        if name == "extents":
            for i in range(num):
                e = tables[toff + i * esz:toff + (i + 1) * esz]
                ns, tt, td, ts = struct.unpack("<QIQI", e[:24])
                extents.append((ns * 512, td * 512))
    for name, toff, num, esz in descs:
        print(f"{name}: {num}")
        for i in range(num):
            e = tables[toff + i * esz:toff + (i + 1) * esz]
            if name == "partitions":
                nm = e[:36].split(b"\0")[0].decode()
                attr, first, count, grp = struct.unpack("<IIII", e[36:52])
                size = sum(extents[first + j][0] for j in range(count))
                print(f"  {nm} size={size} attr={attr} group={grp} "
                      f"extents={count}")
            elif name == "groups":
                nm = e[:36].split(b"\0")[0].decode()
                flags, maxsz = struct.unpack("<IQ", e[36:48])
                print(f"  {nm} maximum_size={maxsz} flags={flags}")
            elif name == "block_devices":
                first_sector, = struct.unpack("<Q", e[:8])
                align, align_off = struct.unpack("<II", e[8:16])
                bsize, = struct.unpack("<Q", e[16:24])
                nm = e[24:60].split(b"\0")[0].decode()
                print(f"  {nm} size={bsize} alignment={align} "
                      f"first_sector={first_sector}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
