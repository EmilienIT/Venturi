#!/bin/bash
set -euo pipefail
test "$(uname -m)" = aarch64
jobs=$(python3 - <<'PY'
import os
limit, period = open("/sys/fs/cgroup/cpu.max").read().split()
cores = len(os.sched_getaffinity(0))
if limit != "max":
    cores = min(cores, int(limit) // int(period))
print(max(1, cores - 2))
PY
)
export CARGO_BUILD_JOBS="$jobs" RUST_TEST_THREADS=1
echo "Build jobs: $jobs"
tools=$(mktemp -d)
printf '#!/bin/sh\necho "$CARGO_BUILD_JOBS"\n' > "$tools/nproc"
printf '#!/bin/sh\nexec /usr/bin/ninja -j"$CARGO_BUILD_JOBS" "$@"\n' > "$tools/ninja"
chmod +x "$tools/nproc" "$tools/ninja"
export PATH="$tools:$PATH"
scripts/build-appimage.sh
file=target/appimage/Venturi-aarch64.AppImage
sha256sum "$file" "$file.zsync"
"$file" --appimage-extract >/dev/null
test -s squashfs-root/usr/share/doc/dav1d/copyright
readelf -h squashfs-root/usr/lib/libdav1d.so.* | grep AArch64
ldd squashfs-root/usr/bin/vv-app > loader.log
grep -E 'libdav1d\.so.*squashfs-root' loader.log
if grep -q 'not found' loader.log; then exit 1; fi
apt-get update
DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ffmpeg mesa-vulkan-drivers
export XDG_RUNTIME_DIR="$(mktemp -d)" WGPU_BACKEND=vulkan
for codec in aom svt; do
    args=(-c:v libaom-av1 -cpu-used 8)
    if [ "$codec" = svt ]; then args=(-c:v libsvtav1 -preset 11); fi
    ffmpeg -hide_banner -loglevel error -f lavfi -i color=red:s=320x240:r=25:d=1 \
        -f lavfi -i color=blue:s=320x240:r=25:d=1 -filter_complex "[0:v][1:v]concat=n=2:v=1:a=0" \
        "${args[@]}" -pix_fmt yuv420p "$codec.mkv"
done
timeout 240 python3 scripts/verify-av1.py
