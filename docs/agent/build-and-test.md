# RT-Shyper 构建与验证

以下命令从仓库根目录运行。代码入口见 [架构导览](architecture.md)，按任务选择验证范围见 [任务指引](task-guide.md)。

## 工具链

- [rust-toolchain](../../rust-toolchain) 选择 `stable` 和 `llvm-tools-preview`。[.cargo/config.toml](../../.cargo/config.toml) 将目标设为 `aarch64-unknown-none-softfloat`。可用 `rustup target list --installed` 检查目标，缺少时用 `rustup target add aarch64-unknown-none-softfloat` 安装。格式检查需要 `rustfmt`。
- [`fdt` 构建脚本](../../deps/libfdt-binding/build.rs) 通过 `cc` 编译 C 代码，通过 `bindgen` 调用宿主的 `libclang`。默认 `CROSS_COMPILE` 为 `aarch64-none-elf-`，需能在 `PATH` 找到 `aarch64-none-elf-gcc`。使用其他交叉编译器时，应确认它支持目标和仓库中的 freestanding C 编译参数。
- 本文的 QEMU 流程需要 `llvm-objcopy` 和 `qemu-system-aarch64`。Makefile 用 GNU 交叉工具执行反汇编和镜像转换，`LLVM=1` 切换为 Clang/LLVM。打包实体板镜像时 `mkimage` 来自 U-Boot 工具集。
- Cargo 的 `--locked` 使用现有锁文件。网络不可用且依赖已缓存时可加 `--offline`。缓存缺少 `shyper` 时，检查 `Cargo.lock` 锁定的 `libshyper` Git 依赖。

## 板级与 feature

| 平台 | Cargo feature | `TEXT_START` | 默认嵌入的 VM0 内核 |
| --- | --- | --- | --- |
| NVIDIA Jetson TX2 | `tx2`，默认 | `0x83000000` | `image/L4T` |
| QEMU `virt` | `qemu` | `0x40080000` | `image/Image_vanilla` |
| Raspberry Pi 4 | `pi4` | `0xF0080000` | `image/Image_pi4_5.4.83_tlb` |

命令统一使用 `--no-default-features --features <板级>`，需要时在同一个参数中用逗号追加任务相关的 feature。平台 feature 互斥，`gpio` 仅用于 Pi 4，`dynamic-budget` 依赖 `memory-reservation`，当前 `pa-bits-48` 会报编译错误。约束见 [Cargo.toml](../../Cargo.toml) 和 [src/feature.rs](../../src/feature.rs)。

## 本地检查

```sh
cargo fmt --all -- --check
cargo unit

TEXT_START=0x83000000 cargo check --locked --no-default-features --features tx2
TEXT_START=0xF0080000 cargo check --locked --no-default-features --features pi4
TEXT_START=0x40080000 cargo build --locked --release --no-default-features --features qemu
```

`cargo check` 只验证到类型检查阶段。需要验证实体板镜像能链接时，把相应板级的 `cargo check` 改为 `cargo build --release`。实际引导和硬件行为需要目标板验证。

检查 [Makefile](../../Makefile) 展开的动作可用 `make -n qemu`、`make -n tx2` 或 `make -n pi4`。普通 Make 构建先运行 `cargo fmt`。`make tx2`、`make pi4` 和 `make upload` 会通过 `scp` 写入 `TFTP_SERVER` 指定的目标，Pi 4 还会上传 DTB。仅做本地验证时使用上面的 Cargo 命令。

## 宿主机单元测试

在仓库根目录运行 `cargo unit` 执行宿主机测试，包括 `fp_switch` 和 `virtq`。用 `cargo unit --test time` 单独编译并运行 [tests/time.rs](../../tests/time.rs)，用 `cargo unit -- --list` 列出全部用例。

新增测试只需创建 `tests/<名称>.rs`，通过 `#[path = "../src/…"] mod …;` 引入被测源码并编写 `#[test]`，参见 [tests/ema.rs](../../tests/ema.rs)。Cargo 自动将每个文件编译为独立的测试程序。源码中的 `crate::` 指向当前测试程序，因此可以在文件内提供同名模块替换依赖。例如 `tests/time.rs` 用预设读数替换 `crate::kernel::timer::now()`，直接测试原有的 `sleep`。

普通 `cargo test` 默认使用裸机目标。[cargo unit](../../.cargo/config.toml) 选择宿主机，关闭默认板级 feature，跳过依赖 `baremetal` 的主程序、交叉编译的 `fdt` 和使用特权指令的本地 `spin`。三个板级 feature 都自动启用 `baremetal`。

## 更换 QEMU VM0 内核

用 `make qemu VM0_IMAGE_PATH=/path/to/Image` 构建，或用 `make run VM0_IMAGE_PATH=/path/to/Image` 构建并启动。也可在上面的 Cargo 命令前设置同名环境变量。镜像须为未压缩的小端 AArch64 Linux `Image`，路径可为绝对路径或相对仓库根目录，默认使用 `image/Image_vanilla`。

串口的 `ARM64 Image` 行记录入口、偏移、预留大小和 DTB 地址。DTB 放在首段 RAM 中第一个 2 MiB 对齐的基址，内核入口为基址加 `text_offset`。若间隙放不下 DTB，内核改用 DTB 之后的下一个对齐基址。QEMU 默认 DTB 地址为 `0x50000000`，自带内核入口为 `0x50080000`，零偏移镜像入口为 `0x50200000`。用 `cargo unit --test arm64_image` 验证[启动协议](https://docs.kernel.org/arch/arm64/booting.html)相关的解析和布局。

## QEMU 启动冒烟

先完成上面的 QEMU release 构建。从 ELF 生成临时裸镜像，再通过串口核对 hypervisor 启动和 Linux 入口。以下命令使用 `virt`、GICv2、4 个 Cortex-A57 和 8 GiB 内存，与仓库默认的 QEMU 机器配置一致。

```sh
(
    set -eu
    smoke_dir=$(mktemp -d)
    elf=target/aarch64-unknown-none-softfloat/release/rtshyper_rs
    llvm-objcopy -O binary "$elf" "$smoke_dir/rtshyper_rs.bin"
    printf 'QEMU log %s\n' "$smoke_dir/serial.log"

    qemu_status=0
    timeout 30s qemu-system-aarch64 \
        -machine virt,virtualization=on,gic-version=2 \
        -cpu cortex-a57 -smp 4 -m 8g \
        -display none -monitor none -serial stdio -nic none -no-reboot \
        -kernel "$smoke_dir/rtshyper_rs.bin" >"$smoke_dir/serial.log" 2>&1 || qemu_status=$?

    if [ "$qemu_status" -ne 0 ] && [ "$qemu_status" -ne 124 ]; then
        tail -n 40 "$smoke_dir/serial.log"
        exit "$qemu_status"
    fi
    grep -F 'Hypervisor init ok' "$smoke_dir/serial.log"
    grep -F 'Booting Linux' "$smoke_dir/serial.log"
)
```

两条标记分别确认 EL2 初始化结束和 VM0 进入 Linux。超时退出码 `124` 需要结合日志判断。无磁盘用例会在 Linux 尝试挂载 `/dev/vda` 时报告根文件系统不可用，覆盖范围到 guest 内核启动为止。验证 VM0 用户空间时，准备可用的根文件系统镜像，再按 Makefile 的 `DISK` 配置运行。`make run` 默认还会将宿主 TCP 端口 `5555` 转发到 guest 的 `22` 端口。

### GDB 启动调试

调试时用相同的 QEMU Cargo 构建命令去掉 `--release`，再从 `target/aarch64-unknown-none-softfloat/debug/rtshyper_rs` 生成裸镜像。启动 QEMU 时使用该镜像并加上 `-gdb tcp:127.0.0.1:1234 -S`，等待支持 AArch64 的 GDB 加载 [gdb/aarch64.gdb](../../gdb/aarch64.gdb)。脚本加载 debug ELF，并在 QEMU 的 `TEXT_START` 设置断点。

## 记录验证结果

记录执行的命令、板级、feature 与 profile。运行时验证还应写明 QEMU 或目标板、串口到达的阶段以及第一个相关错误。若工具链、镜像或硬件缺失，记录已完成的检查和阻塞原因。
