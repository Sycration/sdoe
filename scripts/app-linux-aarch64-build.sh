#!/usr/bin/env bash
# Builds the Linux ARM64 application in the cross build container (see
# release.sh, which runs this). Environment: ROOT (the checkout), QT_PREFIX
# (Qt for ARM64), HOST_QT (the official x86_64 Qt of the same version),
# CARGO_TARGET_DIR.
set -euo pipefail
: "${ROOT:?}" "${QT_PREFIX:?}" "${HOST_QT:?}"
TS=/sysroot/opt/rh/gcc-toolset-12/root/usr
GCCV=12
W=$(mktemp -d)

# qmake stand-in for cxx-qt: headers and libraries of the ARM64 Qt, tools of the host Qt.
cat > "$W/qmake" <<EOF
#!/bin/sh
value() {
    case "\${1%/get}" in
        QT_INSTALL_PREFIX|QT_INSTALL_ARCHDATA|QT_INSTALL_DATA) echo "$QT_PREFIX" ;;
        QT_INSTALL_HEADERS) echo "$QT_PREFIX/include" ;;
        QT_INSTALL_LIBS) echo "$QT_PREFIX/lib" ;;
        QT_INSTALL_PLUGINS) echo "$QT_PREFIX/plugins" ;;
        QT_INSTALL_QML) echo "$QT_PREFIX/qml" ;;
        QT_INSTALL_TRANSLATIONS) echo "$QT_PREFIX/translations" ;;
        QT_INSTALL_LIBEXECS) "$HOST_QT/bin/qmake" -query QT_HOST_LIBEXECS ;;
        QT_INSTALL_BINS) "$HOST_QT/bin/qmake" -query QT_HOST_BINS ;;
        *) "$HOST_QT/bin/qmake" -query "\${1%/get}" ;;
    esac
}
if [ "\$1" = -query ] && [ -n "\${2:-}" ]; then value "\$2"; exit; fi
exec "$HOST_QT/bin/qmake" "\$@"
EOF
chmod +x "$W/qmake"

# The compiler with the sysroot and the libstdc++ of the toolset.
CXXFLAGS_T="--sysroot=/sysroot -DMB_LEN_MAX=16 -DPATH_MAX=4096 -isystem $TS/include/c++/$GCCV -isystem $TS/include/c++/$GCCV/aarch64-redhat-linux"
# The sysroot has no libgcc_s.so development link.
mkdir "$W/lib"
ln -s /sysroot/lib64/libgcc_s.so.1 "$W/lib/libgcc_s.so"
cat > "$W/aarch64-g++" <<EOF
#!/bin/sh
exec aarch64-linux-gnu-g++ --sysroot=/sysroot -L$W/lib -L$TS/lib/gcc/aarch64-redhat-linux/$GCCV -Wl,-rpath-link,/sysroot/usr/lib64 -Wl,-rpath-link,/sysroot/lib64 -Wl,-rpath-link,$QT_PREFIX/lib -Wl,-rpath-link,/sysroot/usr/local/lib "\$@"
EOF
chmod +x "$W/aarch64-g++"

export QMAKE="$W/qmake"
export CC_aarch64_unknown_linux_gnu="aarch64-linux-gnu-gcc --sysroot=/sysroot -DMB_LEN_MAX=16 -DPATH_MAX=4096"
export CXX_aarch64_unknown_linux_gnu="aarch64-linux-gnu-g++ $CXXFLAGS_T"
export AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$W/aarch64-g++"
export PKG_CONFIG_ALLOW_CROSS=1

cd "$ROOT"
cargo rustc --release -p sdoe-app --bin sdoe --target aarch64-unknown-linux-gnu \
    -- -C link-arg=-Wl,-rpath,'$ORIGIN/../lib'
