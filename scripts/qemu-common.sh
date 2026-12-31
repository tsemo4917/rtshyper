# Shared by the VM0 Linux and U-Boot builds. Do not inherit the EL2 compiler.
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
out="$repo/build/qemu"
jobs=${JOBS:-$(nproc)}

unset CC CFLAGS LLVM MAKEFLAGS MFLAGS MAKEOVERRIDES KBUILD_OUTPUT KCONFIG_CONFIG
export CROSS_COMPILE=aarch64-linux-gnu-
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
    local file=${2:-${1##*/}}
    if [[ ! -f $file ]]; then
        curl -fL --retry 3 "$1" -o "$work/$file"
        mv "$work/$file" "$file"
    fi
}
