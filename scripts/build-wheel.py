#!/usr/bin/env python3
"""Builds a Python wheel of sdoe around one native library.

  build-wheel.py VERSION LIBRARY PLATFORM_TAG OUTDIR

The package is python/sdoe plus the library (libsdoe.so, libsdoe.dylib or
sdoe.dll). The wheel is independent of the Python version (py3-none), so
there is one for each platform. Every entry has the date 1980-01-01, the
earliest a zip file can hold.
"""
import base64
import hashlib
import os
import sys
import zipfile

DATE = (1980, 1, 1, 0, 0, 0)
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LIBRARIES = {"libsdoe.so", "libsdoe.dylib", "sdoe.dll"}


def main():
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    version, lib, tag, outdir = sys.argv[1:]
    libname = os.path.basename(lib)
    if libname not in LIBRARIES:
        sys.exit(f"unexpected library name {libname}")
    dist = f"sdoe-{version}"
    info = f"{dist}.dist-info"

    def read(path):
        with open(path, "rb") as f:
            return f.read()

    license_text = read(os.path.join(ROOT, "LICENSE"))
    metadata = (
        "Metadata-Version: 2.1\n"
        f"Name: sdoe\nVersion: {version}\n"
        "Summary: Design-of-experiments engine\n"
        "License-Expression: GPL-3.0-only AND OFL-1.1-RFN\n"
        "License-File: LICENSE\n"
        "License-File: LICENSE-fonts\n"
        "Requires-Python: >=3.8\n"
        "Description-Content-Type: text/markdown\n\n"
    ).encode() + read(os.path.join(ROOT, "python", "README.md"))
    wheel = f"Wheel-Version: 1.0\nGenerator: sdoe build-wheel\nRoot-Is-Purelib: false\nTag: py3-none-{tag}\n".encode()
    files = [
        ("sdoe/__init__.py", read(os.path.join(ROOT, "python", "sdoe", "__init__.py")), 0o644),
        (f"sdoe/{libname}", read(lib), 0o755),
        (f"{info}/METADATA", metadata, 0o644),
        (f"{info}/WHEEL", wheel, 0o644),
        (f"{info}/licenses/LICENSE", license_text, 0o644),
        (f"{info}/licenses/LICENSE-fonts", read(os.path.join(ROOT, "core", "fonts", "LICENSE")), 0o644),
        (f"{info}/licenses/API.md", read(os.path.join(ROOT, "API.md")), 0o644),
    ]
    record = []
    for name, data, _ in files:
        digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=").decode()
        record.append(f"{name},sha256={digest},{len(data)}")
    record.append(f"{info}/RECORD,,")
    files.append((f"{info}/RECORD", ("\n".join(record) + "\n").encode(), 0o644))

    os.makedirs(outdir, exist_ok=True)
    path = os.path.join(outdir, f"{dist}-py3-none-{tag}.whl")
    with zipfile.ZipFile(path, "w") as z:
        for name, data, mode in files:
            entry = zipfile.ZipInfo(name, DATE)
            entry.create_system = 3
            entry.external_attr = (0o100000 | mode) << 16
            entry.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(entry, data, compresslevel=9)
    print(path)


main()
