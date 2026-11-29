#!/usr/bin/env bash
# Builds Qt for Linux ARM64 from source in the cross build container (see
# packaging/linux/Containerfile.aarch64 and release.sh, which runs this).
# Environment: QT_VERSION, QT_SRC (directory of the source archives),
# HOST_QT (the official x86_64 Qt of the same version, for the build tools),
# QT_PREFIX (installation directory), QT_BUILD (scratch directory).
set -euo pipefail

: "${QT_VERSION:?}" "${QT_SRC:?}" "${HOST_QT:?}" "${QT_PREFIX:?}" "${QT_BUILD:?}"
TS=/sysroot/opt/rh/gcc-toolset-12/root/usr
GCCV=12

mkdir -p "$QT_BUILD"
cat > "$QT_BUILD/toolchain.cmake" <<EOF
set(CMAKE_SYSTEM_NAME Linux)
set(CMAKE_SYSTEM_PROCESSOR aarch64)
set(CMAKE_SYSROOT /sysroot)
set(CMAKE_C_COMPILER aarch64-linux-gnu-gcc)
set(CMAKE_CXX_COMPILER aarch64-linux-gnu-g++)
set(CMAKE_C_FLAGS_INIT "-DMB_LEN_MAX=16 -ffile-prefix-map=$QT_BUILD=/qt-build -ffile-prefix-map=$QT_SRC=/qt-src")
set(CMAKE_CXX_FLAGS_INIT "-DMB_LEN_MAX=16 -isystem $TS/include/c++/$GCCV -isystem $TS/include/c++/$GCCV/aarch64-redhat-linux -ffile-prefix-map=$QT_BUILD=/qt-build -ffile-prefix-map=$QT_SRC=/qt-src")
set(CMAKE_EXE_LINKER_FLAGS_INIT "-L$TS/lib/gcc/aarch64-redhat-linux/$GCCV -Wl,-rpath-link,/sysroot/usr/lib64 -Wl,-rpath-link,/sysroot/lib64")
set(CMAKE_SHARED_LINKER_FLAGS_INIT "-L$TS/lib/gcc/aarch64-redhat-linux/$GCCV -Wl,-rpath-link,/sysroot/usr/lib64 -Wl,-rpath-link,/sysroot/lib64")
set(CMAKE_FIND_ROOT_PATH /sysroot)
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE BOTH)
set(CMAKE_LIBRARY_ARCHITECTURE aarch64-linux-gnu)
EOF
export SOURCE_DATE_EPOCH=0

# The limits.h of the cross compiler does not reach the one of glibc, so the
# limits (MB_LEN_MAX, PATH_MAX) are given here. These flags go on the command
# line, because the _INIT variables of the toolchain only apply to a new build
# directory.
CMAKE_FLAGS=(
    "-DCMAKE_C_FLAGS=-DMB_LEN_MAX=16 -DPATH_MAX=4096 -ffile-prefix-map=$QT_BUILD=/qt-build -ffile-prefix-map=$QT_SRC=/qt-src"
    "-DCMAKE_CXX_FLAGS=-DMB_LEN_MAX=16 -DPATH_MAX=4096 -isystem $TS/include/c++/$GCCV -isystem $TS/include/c++/$GCCV/aarch64-redhat-linux -ffile-prefix-map=$QT_BUILD=/qt-build -ffile-prefix-map=$QT_SRC=/qt-src"
    "-DCMAKE_EXE_LINKER_FLAGS=-L$TS/lib/gcc/aarch64-redhat-linux/$GCCV -Wl,-rpath-link,/sysroot/usr/lib64 -Wl,-rpath-link,/sysroot/lib64"
    "-DCMAKE_SHARED_LINKER_FLAGS=-L$TS/lib/gcc/aarch64-redhat-linux/$GCCV -Wl,-rpath-link,/sysroot/usr/lib64 -Wl,-rpath-link,/sysroot/lib64"
    "-DCMAKE_MODULE_LINKER_FLAGS=-L$TS/lib/gcc/aarch64-redhat-linux/$GCCV -Wl,-rpath-link,/sysroot/usr/lib64 -Wl,-rpath-link,/sysroot/lib64"
)

unpack() {
    local m=$1
    [ -d "$QT_BUILD/src/$m" ] || { mkdir -p "$QT_BUILD/src"; tar -C "$QT_BUILD/src" -xf "$QT_SRC/$m-everywhere-src-$QT_VERSION.tar.xz"; mv "$QT_BUILD/src/$m-everywhere-src-$QT_VERSION" "$QT_BUILD/src/$m"; }
}

# xcb-util-cursor, which the xcb platform plugin needs and AlmaLinux 8 lacks.
# It goes to /usr/local of the sysroot, which is a mounted directory.
if [ ! -f /sysroot/usr/local/lib/libxcb-cursor.so ]; then
    curl -fsSLo "$QT_BUILD/xcb-util-cursor.tar.xz" https://xcb.freedesktop.org/dist/xcb-util-cursor-0.1.5.tar.xz
    echo "0caf99b0d60970f81ce41c7ba694e5eaaf833227bb2cbcdb2f6dc9666a663c57  $QT_BUILD/xcb-util-cursor.tar.xz" | sha256sum -c -
    tar -C "$QT_BUILD" -xf "$QT_BUILD/xcb-util-cursor.tar.xz"
    (
        cd "$QT_BUILD/xcb-util-cursor-0.1.5"
        export PKG_CONFIG_PATH=/sysroot/usr/local/lib/pkgconfig
        ./configure --host=aarch64-linux-gnu --prefix=/usr/local CC="aarch64-linux-gnu-gcc --sysroot=/sysroot" \
            CFLAGS="-O2 -ffile-prefix-map=$QT_BUILD=/qt-build"
        make -j"$(nproc)"
        make DESTDIR=/sysroot install
    )
fi
export PKG_CONFIG_PATH=/sysroot/usr/local/lib/pkgconfig

# qtbase
if [ ! -f "$QT_PREFIX/lib/cmake/Qt6/qt.toolchain.cmake" ]; then
    unpack qtbase
    cmake -S "$QT_BUILD/src/qtbase" -B "$QT_BUILD/qtbase" -G Ninja \
        -DCMAKE_TOOLCHAIN_FILE="$QT_BUILD/toolchain.cmake" -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_PREFIX="$QT_PREFIX" -DQT_HOST_PATH="$HOST_QT" \
        -DQT_BUILD_EXAMPLES=OFF -DQT_BUILD_TESTS=OFF -DQT_BUILD_BENCHMARKS=OFF "${CMAKE_FLAGS[@]}" \
        -DINPUT_opengl=desktop -DFEATURE_xcb=ON -DFEATURE_xcb_xlib=ON -DFEATURE_xkbcommon=ON -DFEATURE_fontconfig=ON \
        -DFEATURE_system_freetype=ON -DFEATURE_system_harfbuzz=OFF -DFEATURE_system_png=OFF -DFEATURE_system_jpeg=OFF \
        -DFEATURE_system_zlib=ON -DFEATURE_system_pcre2=ON \
        -DFEATURE_dbus=ON -DFEATURE_glib=OFF -DFEATURE_icu=OFF -DFEATURE_openssl=OFF -DFEATURE_cups=OFF -DFEATURE_sql=OFF \
        -DFEATURE_libinput=OFF -DFEATURE_eglfs=OFF -DFEATURE_linuxfb=OFF -DFEATURE_kms=OFF -DFEATURE_gbm=OFF -DFEATURE_vulkan=OFF \
        -DFEATURE_gssapi=OFF -DFEATURE_libproxy=OFF -DFEATURE_networklistmanager=OFF -DFEATURE_brotli=OFF -DFEATURE_zstd=OFF \
        -DFEATURE_journald=OFF -DFEATURE_syslog=OFF -DFEATURE_use_lld_linker=OFF -DBUILD_WITH_PCH=OFF
    cmake --build "$QT_BUILD/qtbase"
    cmake --install "$QT_BUILD/qtbase"
fi

module() {
    local m=$1; shift
    [ ! -e "$QT_BUILD/done-$m" ] || return 0
    unpack "$m"
    cmake -S "$QT_BUILD/src/$m" -B "$QT_BUILD/$m" -G Ninja \
        -DCMAKE_TOOLCHAIN_FILE="$QT_PREFIX/lib/cmake/Qt6/qt.toolchain.cmake" -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_PREFIX_PATH="$QT_PREFIX" -DCMAKE_INSTALL_PREFIX="$QT_PREFIX" -DQT_HOST_PATH="$HOST_QT" \
        -DQT_BUILD_EXAMPLES=OFF -DQT_BUILD_TESTS=OFF -DBUILD_WITH_PCH=OFF "${CMAKE_FLAGS[@]}" "$@"
    cmake --build "$QT_BUILD/$m"
    cmake --install "$QT_BUILD/$m"
    touch "$QT_BUILD/done-$m"
}

module qtshadertools
module qtlanguageserver
module qtdeclarative
module qtsvg
module qtimageformats
module qtwayland
