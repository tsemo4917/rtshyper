#!/usr/bin/env bash
# Build the VM0 test system independently of the bare-metal EL2 toolchain.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
source "$here/../../scripts/qemu-common.sh"
export ARCH=arm64
bridge="$repo/drivers/linux/shyper_bridge"
kernel=linux-6.18.71
busybox=busybox-1.37.0
fix=0001-hexdump-fix-regression-with-n4-e-u.patch

command -v sgdisk >/dev/null || { echo "Missing sgdisk. Install gdisk." >&2; exit 1; }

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
    local disk="$work/$2"
    local partition_mib=64 alignment_mib=1
    install -m 755 "$here/$1" "$root/sbin/init"
    # Leave space for GPT at both ends of the disk.
    truncate -s "$((partition_mib + 2 * alignment_mib))M" "$disk"
    sgdisk -n "1:${alignment_mib}M:+${partition_mib}M" -A 1:set:2 "$disk" >/dev/null
    mkfs.ext4 -q -E "offset=$((alignment_mib * 1024 * 1024))" -d "$root" "$disk" "${partition_mib}M"
}

kernel_path=/boot/Image
mkdir -p "$root/lib/modules" "$root/boot/extlinux"
install -Dm 644 "$out/$kernel/arch/arm64/boot/Image" "$root$kernel_path"
cat > "$root/boot/extlinux/extlinux.conf" <<EOF
default vm0
label vm0
    linux $kernel_path
EOF
install -m 644 "$out/shyper_bridge/shyper_bridge.ko" "$root/lib/modules/"
install -m 755 "$work/shyper-test" "$root/bin/"
make_disk shell root.img
make_disk init test.img
mv "$root$kernel_path" "$out/Image"
mv "$work/root.img" "$work/test.img" "$out/"
echo "Built Image, root.img and test.img in build/qemu/"
