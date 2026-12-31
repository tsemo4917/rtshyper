# RT-Shyper

forked form [Rust-Shyper](https://gitee.com/openeuler/rust_shyper)

An embedded hypervisor for mixed-critical system.
- Fully based on Rust.
- High performance and reliability.
- Virtio (blk, net and console) support.
- Supporting strong memory isolation (LLC isolation based on coloring and memory bandwidth control).

For repository onboarding and AI coding agent guidance, see [AGENTS.md](AGENTS.md).

## Supported Platform

The list of supported (and work in progress) platforms is presented below:

**aarch64**
- [x] NVIDIA Jetson TX2
- [x] QEMU
- [ ] (work-in-progress) Raspberry Pi 4 Model B

## Build Dependencies

First, install the [Rust](https://www.rust-lang.org/tools/install) toolchain. 

For cross-compiling, install the gcc-multilib (on Ubuntu)

Install **clang** and **LLVM** toolchain. 

Install u-boot-tools to use `mkimage`

```bash
sudo apt install gcc-multilib u-boot-tools clang llvm
```

If you want to build the C library with other cross compiling toolchain, for example, [aarch64-none-elf toolchain](https://developer.arm.com/downloads/-/gnu-a), you can add it to **PATH** and set the **CROSS_COMPILE** on the command line.

## How to Build

Simply run `make`

```bash
make [LLVM=1] [CARGO_ACTION=build|clippy|fix|...] [PROFILE=release|debug] [FEATURES=...] <platform>
```

### QEMU VM0 boot

`VM0_IMAGE_PATH` selects the first image RT-Shyper runs in VM0. `DISK` selects the Virtio disk. Both boot paths share the same BusyBox disk with one ext4 partition (`/dev/vda1`) on GPT.

```sh
# Boot Linux directly with the BusyBox root disk
make run

# Boot the same disk via U-Boot and extlinux
make run VM0_IMAGE_PATH=build/qemu/u-boot.bin DISK=build/qemu/root.img,format=raw,snapshot=on

# Boot an AArch64 EFI disk with the same firmware
make run VM0_IMAGE_PATH=build/qemu/u-boot.bin DISK=/path/to/arm64.img,format=qcow2,snapshot=on

make test-qemu
make test-qemu VM0_IMAGE_PATH=build/qemu/u-boot.bin
```

See the [build guide](docs/agent/build-and-test.md#qemu-vm0-固件引导) for prerequisites, disk layout and verification.

## Host unit tests

Run `cargo unit` for all host tests or `cargo unit --test time` for one file. Cargo discovers new `tests/*.rs` files automatically. See [tests/time.rs](tests/time.rs) for an example that replaces the kernel clock.

## Rust FFI programming with C
only freestanding C headers are available: <float.h>, <iso646.h>, <limits.h>, <stdarg.h>, <stdbool.h>, <stddef.h>, and <stdint.h>

see http://cs107e.github.io/guides/gcc/

## See more
[Unishyper](https://gitee.com/unishyper/unishyper): A reliable Rust-based unikernel for embedded scenarios.
