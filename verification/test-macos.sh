set -euo pipefail
test "$(uname -sm)" = "Darwin arm64"
export MACOSX_DEPLOYMENT_TARGET=12.0
cpu=$(sysctl -n hw.logicalcpu)
export CARGO_BUILD_JOBS=$((cpu > 2 ? cpu - 2 : 1))
echo "Jobs: $CARGO_BUILD_JOBS"
export RUST_TEST_THREADS=1
tmp=$(mktemp -d)
mkdir "$tmp/bin" "$tmp/mounted"
export SYSCTL=$(command -v sysctl) NINJA=$(command -v ninja)
cat > "$tmp/bin/sysctl" <<'EOF'
#!/bin/bash
if [[ "$*" == "-n hw.ncpu" ]]; then echo "$CARGO_BUILD_JOBS"; else exec "$SYSCTL" "$@"; fi
EOF
cat > "$tmp/bin/ninja" <<'EOF'
#!/bin/bash
exec "$NINJA" -j "$CARGO_BUILD_JOBS" "$@"
EOF
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH"

curl -fsSL --retry 2 -o "$tmp/release.dmg" https://github.com/VenturiVideo/Venturi/releases/download/v0.8.9/Venturi-arm64.dmg
echo "b864ed99c1d420e9e7a8d3778edee6cb5454ffa91179f05eda88f64e434deb47  $tmp/release.dmg" | shasum -a 256 -c -
scripts/build-ffmpeg.sh target/ffmpeg-shared
check_dmg() (
    local dmg=$1 expected=$2
    hdiutil attach -nobrowse -readonly -mountpoint "$tmp/mounted" "$dmg"
    trap 'hdiutil detach "$tmp/mounted"' EXIT
    local app="$tmp/mounted/Venturi.app"
    local libs="$app/Contents/Frameworks"
    codesign --verify --deep --strict "$app"
    if [[ $expected == 0 ]]; then
        test -s "$app/Contents/Resources/dav1d-COPYING"
        otool -L "$libs"/libavcodec.*.dylib | grep '@rpath/libdav1d\.'
    fi
    cc -Wall -Wextra -Werror -Itarget/ffmpeg-shared/include verification/software.c \
        "$libs"/libavcodec.*.dylib "$libs"/libavformat.*.dylib "$libs"/libavutil.*.dylib \
        -Wl,-rpath,"$libs" -o "$tmp/probe"
    otool -L "$tmp/probe" | grep '@rpath/libavcodec\.'
    for video in verification/libaom-av1.ivf verification/libsvtav1.ivf; do
        echo "$video"
        local rc=0
        env -u DYLD_LIBRARY_PATH -u DYLD_FALLBACK_LIBRARY_PATH "$tmp/probe" "$video" || rc=$?
        test "$rc" = "$expected"
    done
)
check_dmg "$tmp/release.dmg" 38
scripts/build-macos.sh
check_dmg target/macos/Venturi-arm64.dmg 0
