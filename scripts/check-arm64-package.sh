#!/usr/bin/env bash
set -euo pipefail

checker=$(cd "$(dirname "$0")" && pwd)/check-arm64-package.py
package=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
cd "$(dirname "$package")"
unset LD_LIBRARY_PATH DYLD_LIBRARY_PATH FFMPEG_DIR

if [[ $(uname -s) == Linux ]]; then
    test "$(uname -m)" = aarch64
    chmod +x "$package"
    "$package" --appimage-extract >/dev/null
    libdir=$PWD/squashfs-root/usr/lib
    expected="$libdir/libavcodec.so.63.24.100"
    if [[ ! -f $expected ]]; then
        echo "Missing FFmpeg 9.1 libavcodec payload" >&2
        exit 1
    fi
    ldd "$PWD/squashfs-root/usr/bin/vv-app" > linkage.log
    codec=$(awk '$1 == "libavcodec.so.63" && $2 == "=>" {print $3}' linkage.log)
    if [[ -z $codec || $(realpath "$codec") != "$expected" ]]; then
        grep -E 'libavcodec|not found' linkage.log >&2 || true
        exit 1
    fi
    echo "FFmpeg 9.1 libavcodec resolves inside the AppImage"
    export APPIMAGE_EXTRACT_AND_RUN=1
    export XDG_RUNTIME_DIR="$PWD/runtime"
    mkdir -m 700 "$XDG_RUNTIME_DIR"
    VK_DRIVER_FILES=$(find /usr/share/vulkan/icd.d -name 'lvp_icd*.json' -print -quit)
    test -n "$VK_DRIVER_FILES"
    export VK_DRIVER_FILES
    python3 -u "$checker" "$package"
else
    test "$(uname -m)" = arm64
    mkdir -p "$PWD/mount"
    hdiutil attach -nobrowse -readonly -mountpoint "$PWD/mount" "$package" >/dev/null
    trap 'hdiutil detach "$PWD/mount" >/dev/null' EXIT
    app=$PWD/mount/Venturi.app
    codesign --verify --deep --strict "$app"
    otool -L "$app/Contents/Frameworks/libavcodec.63.dylib" > linkage.log
    grep -Fq '@rpath/libavcodec.63.dylib' linkage.log
    grep -Fq 'current version 63.24.100' linkage.log
    echo "The application bundles FFmpeg 9.1 libavcodec"
    export VENTURI_DYLD_TRACE="$PWD/venturi-dyld.log"
    result=0
    python3 -u "$checker" "$app/Contents/MacOS/vv-app" || result=$?
    if grep -Fq 'Venturi.app/Contents/Frameworks/libavcodec.63.dylib' "$VENTURI_DYLD_TRACE"; then
        echo "The application loaded its bundled libavcodec"
    else
        echo "The application did not report loading its bundled libavcodec" >&2
        result=1
    fi
    if [[ $result != 0 ]]; then
        grep -v '^dyld' "$VENTURI_DYLD_TRACE" | tail -20 >&2 || true
    fi
    exit "$result"
fi
