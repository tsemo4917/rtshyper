#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
source "$here/../qemu-common.sh"
export ARCH=arm

# U-Boot v2025.07
rev=e37de002fac3895e8d0b60ae2015e17bb33e2b5b
archive=u-boot-2025.07.tar.gz
cd "$out/downloads"
fetch "https://codeload.github.com/u-boot/u-boot/tar.gz/$rev" "$archive"
sha256sum -c "$here/SHA256SUMS"
tar -xf "$archive" -C "$work" --strip-components=1
cd "$work"
cp "$here/rtshyper_defconfig" configs/
cp "$here/rtshyper.env" board/emulation/qemu-arm/
make -s rtshyper_defconfig

# QEMU's Kconfig requires a fixed SP even though crt0 uses the relative SP below.
scripts/config --set-val CUSTOM_SYS_INIT_SP_ADDR 0x50200000

# Skip qemu-arm.h's fixed RAM base. Pass the ARM64 Image header and stack
# settings to the C, assembly and linker-script preprocessors together.
cppflags=(
    -DCFG_SYS_SDRAM_BASE=0x50000000
    -DCONFIG_LINUX_KERNEL_IMAGE_HEADER=1
    -DCONFIG_LNX_KRNL_IMG_TEXT_OFFSET_BASE=CONFIG_TEXT_BASE
    -DCONFIG_INIT_SP_RELATIVE=1
    -DCONFIG_SYS_INIT_SP_BSS_OFFSET=524288
)
make -s -j"$jobs" CONFIG_SYS_CONFIG_NAME= KCPPFLAGS="${cppflags[*]}"
mv u-boot.bin "$out/u-boot.bin"
