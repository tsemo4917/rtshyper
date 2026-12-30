#!/usr/bin/env bash
# Build the VM0 test system independently of the bare-metal EL2 toolchain.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
out="$repo/build/qemu"
bridge="$repo/drivers/linux/shyper_bridge"
kernel=linux-6.18.71
busybox=busybox-1.37.0
fix=0001-hexdump-fix-regression-with-n4-e-u.patch
jobs=${JOBS:-$(nproc)}

unset CC CFLAGS MAKEFLAGS MFLAGS MAKEOVERRIDES
export ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu-
# Also support Ubuntu cross packages unpacked locally with dpkg-deb -x.
if ! command -v "${CROSS_COMPILE}gcc" >/dev/null && [[ -d $out/toolchain/usr/bin ]]; then
    export PATH="$out/toolchain/usr/bin:$PATH"
    export LD_LIBRARY_PATH="$out/toolchain/usr/lib/$(gcc -dumpmachine)${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
if ! command -v "${CROSS_COMPILE}gcc" >/dev/null; then
    echo "Missing ${CROSS_COMPILE}gcc. Install gcc-aarch64-linux-gnu and libc6-dev-arm64-cross." >&2
    exit 1
fi

mkdir -p "$out/downloads"
work=$(mktemp -d "$out/tmp.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT

fetch() {
    local file=${1##*/}
    if [[ ! -f $file ]]; then
        curl -fL --retry 3 "$1" -o "$work/$file"
        mv "$work/$file" "$file"
    fi
}

cd "$out/downloads"
fetch "${KERNEL_MIRROR:-https://cdn.kernel.org/pub/linux/kernel}/v6.x/$kernel.tar.xz"
fetch "https://busybox.net/downloads/$busybox.tar.bz2"
fetch "https://busybox.net/downloads/fixes-${busybox#busybox-}/$fix"
sha256sum -c "$here/SHA256SUMS"

if [[ ! -d $out/$kernel ]]; then
    tar -xf "$kernel.tar.xz" -C "$work"
    mv "$work/$kernel" "$out/"
fi
if [[ ! -d $out/$busybox ]]; then
    tar -xf "$busybox.tar.bz2" -C "$work"
    patch -d "$work/$busybox" -p1 < "$fix"
    mv "$work/$busybox" "$out/"
fi

cd "$out/$kernel"
echo "Building $kernel with $jobs jobs"
make -s virtconfig
scripts/config -e MODULES -e MODULE_UNLOAD -e UIO -e UIO_PDRV_GENIRQ
make -s olddefconfig
for option in MODULES MODULE_UNLOAD ARM64_4K_PAGES HUGETLBFS UIO UIO_PDRV_GENIRQ; do
    grep -qx "CONFIG_$option=y" .config || { echo "Missing CONFIG_$option=y" >&2; exit 1; }
done
make -s -j"$jobs" Image modules_prepare
# The external bridge only needs built-in symbols. Refresh Kbuild's input
# from this Image rather than building all of virtconfig's optional modules.
test -s vmlinux.symvers
cmp -s vmlinux.symvers Module.symvers || cp vmlinux.symvers Module.symvers
make -s -C "$bridge" KDIR="$out/$kernel" MO="$out/shyper_bridge"

make -s -C "$repo/tools/shyper-test" SHYPER_INCLUDE="$bridge" OUT_DIR="$work"

cd "$out/$busybox"
echo "Building static $busybox"
make -s defconfig >/dev/null
# BusyBox 1.37.0 references an x86-only SHA-NI symbol on arm64.
"$out/$kernel/scripts/config" --enable STATIC --disable SHA1_HWACCEL
make -s oldconfig </dev/null >/dev/null
root="$work/root"
mkdir -p "$root"/{sbin,dev,proc,sys,tmp}
make -s -j"$jobs" CONFIG_PREFIX="$root" install >/dev/null

make_disk() {
    install -m 755 "$here/$1" "$root/sbin/init"
    truncate -s 64M "$work/$2"
    mkfs.ext4 -q -d "$root" "$work/$2"
}

mkdir -p "$root/lib/modules"
install -m 644 "$out/shyper_bridge/shyper_bridge.ko" "$root/lib/modules/"
install -m 755 "$work/shyper-test" "$root/bin/"
make_disk shell root.img
make_disk init test.img
cp "$out/$kernel/arch/arm64/boot/Image" "$work/Image"
mv "$work/Image" "$work/root.img" "$work/test.img" "$out/"
echo "Built Image, root.img and test.img in build/qemu/"
