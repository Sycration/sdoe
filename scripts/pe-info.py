#!/usr/bin/env python3
"""Reads the export and import tables of a PE file (Windows DLL or executable).

  pe-info.py exports FILE   prints a module definition (.def) file
  pe-info.py imports FILE   prints the names of the DLLs that FILE loads
"""
import struct
import sys


def sections(b):
    pe = struct.unpack_from("<I", b, 0x3C)[0]
    nsec = struct.unpack_from("<H", b, pe + 6)[0]
    opt_size = struct.unpack_from("<H", b, pe + 20)[0]
    opt = pe + 24
    magic = struct.unpack_from("<H", b, opt)[0]
    dd = opt + (112 if magic == 0x20B else 96)
    secs = []
    for i in range(nsec):
        o = opt + opt_size + 40 * i
        vsize, va, rsize, raw = struct.unpack_from("<IIII", b, o + 8)
        secs.append((va, max(vsize, rsize), raw))
    return dd, secs


def off(secs, rva):
    for va, size, raw in secs:
        if va <= rva < va + size:
            return rva - va + raw
    raise ValueError(f"RVA {rva:#x} is in no section")


def cstr(b, o):
    return b[o:b.index(b"\0", o)].decode("ascii")


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ("exports", "imports"):
        sys.exit(__doc__)
    b = open(sys.argv[2], "rb").read()
    dd, secs = sections(b)
    if sys.argv[1] == "exports":
        rva, _ = struct.unpack_from("<II", b, dd)
        e = off(secs, rva)
        name_rva, n_names, names_rva = struct.unpack_from("<I", b, e + 12)[0], struct.unpack_from("<I", b, e + 24)[0], struct.unpack_from("<I", b, e + 32)[0]
        print(f"LIBRARY {cstr(b, off(secs, name_rva))}\nEXPORTS")
        for i in range(n_names):
            print("    " + cstr(b, off(secs, struct.unpack_from("<I", b, off(secs, names_rva) + 4 * i)[0])))
    else:
        rva, _ = struct.unpack_from("<II", b, dd + 8)
        if rva == 0:
            return
        o = off(secs, rva)
        while True:
            name = struct.unpack_from("<I", b, o + 12)[0]
            if name == 0:
                break
            print(cstr(b, off(secs, name)))
            o += 20


main()
