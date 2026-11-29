#!/usr/bin/env bash
# Builds Qt for Windows ARM64 from source with llvm-mingw (a cross compiler
# for Linux; release.sh runs this). Environment: QT_VERSION, QT_SRC
# (directory of the source archives), HOST_QT (the official Linux Qt of the
# same version, for the build tools), LLVM_MINGW (llvm-mingw directory),
# QT_PREFIX (installation directory), QT_BUILD (scratch directory).
set -euo pipefail

: "${QT_VERSION:?}" "${QT_SRC:?}" "${HOST_QT:?}" "${LLVM_MINGW:?}" "${QT_PREFIX:?}" "${QT_BUILD:?}"
export PATH="$LLVM_MINGW/bin:$PATH"
T=aarch64-w64-mingw32

mkdir -p "$QT_BUILD"
cat > "$QT_BUILD/toolchain.cmake" <<EOF
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR aarch64)
set(CMAKE_C_COMPILER $T-clang)
set(CMAKE_CXX_COMPILER $T-clang++)
set(CMAKE_RC_COMPILER $T-windres)
set(CMAKE_AR $LLVM_MINGW/bin/llvm-ar)
set(CMAKE_RANLIB $LLVM_MINGW/bin/llvm-ranlib)
set(CMAKE_C_FLAGS_INIT "-ffile-prefix-map=$QT_BUILD=/qt-build -ffile-prefix-map=$QT_SRC=/qt-src")
set(CMAKE_CXX_FLAGS_INIT "-ffile-prefix-map=$QT_BUILD=/qt-build -ffile-prefix-map=$QT_SRC=/qt-src")
set(CMAKE_FIND_ROOT_PATH $LLVM_MINGW/$T)
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
EOF
export SOURCE_DATE_EPOCH=0

unpack() {
    local m=$1
    if [ ! -d "$QT_BUILD/src/$m" ]; then
        mkdir -p "$QT_BUILD/src"
        tar -C "$QT_BUILD/src" -xf "$QT_SRC/$m-everywhere-src-$QT_VERSION.tar.xz"
        mv "$QT_BUILD/src/$m-everywhere-src-$QT_VERSION" "$QT_BUILD/src/$m"
    fi
}

if [ ! -f "$QT_PREFIX/lib/cmake/Qt6/qt.toolchain.cmake" ]; then
    unpack qtbase
    cmake -S "$QT_BUILD/src/qtbase" -B "$QT_BUILD/qtbase" -G Ninja \
        -DCMAKE_TOOLCHAIN_FILE="$QT_BUILD/toolchain.cmake" -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_PREFIX="$QT_PREFIX" -DQT_HOST_PATH="$HOST_QT" \
        -DQT_BUILD_EXAMPLES=OFF -DQT_BUILD_TESTS=OFF -DQT_BUILD_BENCHMARKS=OFF -DBUILD_WITH_PCH=OFF \
        -DINPUT_opengl=dynamic -DFEATURE_openssl=OFF -DFEATURE_sql=OFF -DFEATURE_icu=OFF -DFEATURE_dbus=OFF \
        -DFEATURE_system_zlib=OFF -DFEATURE_system_pcre2=OFF -DFEATURE_system_png=OFF -DFEATURE_system_jpeg=OFF \
        -DFEATURE_system_freetype=OFF -DFEATURE_system_harfbuzz=OFF -DFEATURE_zstd=OFF -DFEATURE_brotli=OFF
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
        -DQT_BUILD_EXAMPLES=OFF -DQT_BUILD_TESTS=OFF -DBUILD_WITH_PCH=OFF "$@"
    cmake --build "$QT_BUILD/$m"
    cmake --install "$QT_BUILD/$m"
    touch "$QT_BUILD/done-$m"
}

module qtshadertools
module qtlanguageserver
module qtdeclarative
module qtsvg
module qtimageformats
