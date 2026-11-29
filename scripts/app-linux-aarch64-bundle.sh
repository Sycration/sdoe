#!/usr/bin/env bash
# Collects the Linux ARM64 application with Qt into an AppDir (run in the
# cross build container by release.sh). Environment: APPDIR (output),
# SDOE_BIN (the executable), QT_PREFIX (Qt for ARM64), ROOT (the checkout).
# The libraries that every desktop Linux system provides (glibc, X11, OpenGL,
# fontconfig, ...) stay out; Qt and the small helper libraries come along.
set -euo pipefail
: "${APPDIR:?}" "${SDOE_BIN:?}" "${QT_PREFIX:?}" "${ROOT:?}"
OBJDUMP=aarch64-linux-gnu-objdump
SEARCH=("$QT_PREFIX/lib" /sysroot/usr/local/lib /sysroot/usr/lib64 /sysroot/lib64)

# Libraries of the system that stay out (and are not bundled).
SYSTEM='^(ld-linux-aarch64|libc|libm|libdl|libpthread|librt|libutil|libresolv|libnsl|libgcc_s|libstdc\+\+|libGL|libGLX|libGLdispatch|libEGL|libOpenGL|libX11|libX11-xcb|libXau|libXdmcp|libXext|libXi|libXrender|libXfixes|libXcursor|libXrandr|libXinerama|libxcb|libxcb-(shm|render|xfixes|shape|sync|xkb|xinput|randr|glx|present|dri2|dri3|xv)|libxkbcommon|libfontconfig|libfreetype|libexpat|libuuid|libz|libdbus-1|libwayland-(client|cursor|egl|server)|libdrm|libgbm|libffi|libpng16|libbz2|libbrotli(dec|common)|libharfbuzz|libgraphite2|libglib-2\.0|libgobject-2\.0|libgmodule-2\.0|libgthread-2\.0|libSM|libICE|libsystemd|libcap|liblz4|liblzma|libgcrypt|libgpg-error|libselinux|libmd|libbsd|libxcb-)\.so'

mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/plugins" "$APPDIR/usr/qml"
cp "$SDOE_BIN" "$APPDIR/usr/bin/sdoe"
aarch64-linux-gnu-strip --strip-unneeded "$APPDIR/usr/bin/sdoe" 2>/dev/null || true
printf '[Paths]\nPrefix = ..\nPlugins = plugins\nQmlImports = qml\nQml2Imports = qml\n' > "$APPDIR/usr/bin/qt.conf"

for p in platforms imageformats iconengines styles xcbglintegrations platforminputcontexts \
         wayland-decoration-client wayland-graphics-integration-client wayland-shell-integration tls networkinformation; do
    [ -d "$QT_PREFIX/plugins/$p" ] && cp -r "$QT_PREFIX/plugins/$p" "$APPDIR/usr/plugins/"
done
for p in QtQuick QtQml QtCore QML Qt; do
    [ -d "$QT_PREFIX/qml/$p" ] && cp -r "$QT_PREFIX/qml/$p" "$APPDIR/usr/qml/"
done

find_lib() {
    local d
    for d in "${SEARCH[@]}"; do [ -e "$d/$1" ] && { echo "$d/$1"; return; }; done
    return 1
}

# Copies the libraries that the ELF files in the AppDir need until nothing is missing.
added=1
while [ "$added" = 1 ]; do
    added=0
    while IFS= read -r need; do
        [[ "$need" =~ $SYSTEM ]] && continue
        [ -e "$APPDIR/usr/lib/$need" ] && continue
        src=$(find_lib "$need") || { echo "library $need not found" >&2; exit 1; }
        cp -L "$src" "$APPDIR/usr/lib/$need"
        added=1
    done < <(find "$APPDIR/usr" -type f \( -name '*.so*' -o -path '*/bin/sdoe' \) -print0 |
        xargs -0 "$OBJDUMP" -p 2>/dev/null | sed -n 's/^ *NEEDED *//p' | sort -u)
done
# Qt resolves its libraries by the rpath of each file.
for f in "$APPDIR"/usr/lib/*.so*; do aarch64-linux-gnu-strip --strip-unneeded "$f" 2>/dev/null || true; done

cp "$ROOT/packaging/linux/sdoe.desktop" "$ROOT/packaging/linux/sdoe.svg" "$APPDIR/"
ln -s usr/bin/sdoe "$APPDIR/AppRun"
ls "$APPDIR/usr/lib"
