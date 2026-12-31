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
| QEMU `virt` | `qemu` | `0x40080000` | `make run` 使用 `build/qemu/Image`，`make qemu` 和 Cargo 使用 `image/Image_vanilla` |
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

用 `make qemu VM0_IMAGE_PATH=/path/to/Image` 构建，或用 `make run VM0_IMAGE_PATH=/path/to/Image DISK=/path/to/root.img,format=raw` 启动指定镜像。也可在 Cargo 命令前设置同名环境变量。内核须为未压缩的小端 AArch64 Linux `Image`，路径可为绝对路径或相对仓库根目录。仅传 `DISK` 时沿用 `image/Image_vanilla`，仅传 `VM0_IMAGE_PATH` 时不挂磁盘。直接引导默认挂载第一分区 `/dev/vda1`。旧的裸 ext4 根盘需先迁移到带分区表的磁盘。

串口的 `ARM64 Image` 行记录入口、偏移、预留大小和 DTB 地址。DTB 放在首段 RAM 中第一个 2 MiB 对齐的基址，内核入口为基址加 `text_offset`。若间隙放不下 DTB，内核改用 DTB 之后的下一个对齐基址。QEMU 默认 DTB 地址为 `0x50000000`，自带内核入口为 `0x50080000`，零偏移镜像入口为 `0x50200000`。用 `cargo unit --test arm64_image` 验证[启动协议](https://docs.kernel.org/arch/arm64/booting.html)相关的解析和布局。

## QEMU VM0 固件引导

`VM0_IMAGE_PATH` 指定 RT-Shyper 嵌入并在 VM0 中执行的首个镜像，`DISK` 指定 VM0 的 Virtio 磁盘。默认的 `make run` 直接引导 Linux。要让 VM0 自行从盘启动系统，将镜像路径设为 `build/qemu/u-boot.bin`。外层 QEMU 仍用 `-kernel` 启动 RT-Shyper。两条路径共用 `qemu` feature 和 `TEXT_START=0x40080000`。

```sh
# 仅构建含 U-Boot 的 RT-Shyper
make qemu VM0_IMAGE_PATH=build/qemu/u-boot.bin

# 从同一张 BusyBox 盘分别直接引导和经 U-Boot 引导
make run
make run VM0_IMAGE_PATH=build/qemu/u-boot.bin DISK=build/qemu/root.img,format=raw,snapshot=on

# 使用同一固件启动自备的 AArch64 云盘
make run VM0_IMAGE_PATH=build/qemu/u-boot.bin DISK=/path/to/jammy-server-cloudimg-arm64.img,format=qcow2,snapshot=on

# 分别测试直接引导和 U-Boot 引导
make test-qemu
make test-qemu VM0_IMAGE_PATH=build/qemu/u-boot.bin
```

[Makefile](../../Makefile) 识别自带镜像的相对路径和绝对路径，文件缺失或构建输入更新时自动生成。可用 `make build/qemu/u-boot.bin` 单独构建固件。除 EL2 工具链外，Ubuntu 需要 `build-essential gcc-aarch64-linux-gnu bc bison flex libssl-dev python3 curl ca-certificates`。下载缓存位于 `build/qemu/downloads/`，可用 `JOBS=8` 限制并行度。

[构建脚本](../../scripts/qemu-uboot/build.sh)下载并校验 U-Boot v2025.07，在临时目录使用 [rtshyper_defconfig](../../scripts/qemu-uboot/rtshyper_defconfig) 和 [rtshyper.env](../../scripts/qemu-uboot/rtshyper.env) 构建。脚本传入空的 `CONFIG_SYS_CONFIG_NAME` 跳过上游固定 RAM 基址的板级头文件，用 `KCPPFLAGS` 设置 VM0 基址、ARM64 Image 头和相对栈。这些参数不会全部反映在 `.config` 中，复现构建时请使用上述 Make 目标。

- **自备磁盘**。使用自备盘时只需构建固件和 EL2。U-Boot 可识别 MBR 和 GPT 分区表。磁盘需要提供可引导内容，例如 EFI 系统分区上的 `/EFI/BOOT/BOOTAA64.EFI` 或 extlinux 配置 `/boot/extlinux/extlinux.conf` 及其引用的内核。示例中的 `snapshot=on` 会丢弃写入。仅传 `VM0_IMAGE_PATH` 时，`make run` 和 `make debug` 不挂盘。
- **自带磁盘**。两种引导方式共用下文的 `root.img` 和 `test.img`。指定仓库的 U-Boot 路径运行 `make test-qemu` 时，额外核对串口中的 U-Boot 标记和读取 `/boot/Image` 的记录。

## 单独编译 shyper_bridge

[`drivers/linux/shyper_bridge/`](../../drivers/linux/shyper_bridge/) 可以独立构建。将 `KDIR` 指向目标 ARM64 Linux 的内核构建目录（分离构建时使用 `O=` 的输出目录）。内核需启用模块和 4 KiB 页，并备好生成的头文件、模块构建脚本和 `Module.symvers`。

```sh
cd drivers/linux/shyper_bridge
make KDIR=/path/to/linux/build
```

默认产物为 `build/shyper_bridge.ko`，可用 `MO=/path/to/output` 指定输出目录。ARM64 主机默认使用本机编译器，其他主机默认使用 `aarch64-linux-gnu-` 前缀，可通过 `CROSS_COMPILE` 覆盖。清理时用相同的 `KDIR` 和 `MO` 运行 `make clean`。

## 单独编译 shyper-test

从仓库根目录运行以下命令，生成静态程序 `tools/shyper-test/build/shyper-test`。

```sh
make -C tools/shyper-test
```

[工具的 Makefile](../../tools/shyper-test/Makefile) 只需要 Linux C 工具链、静态 libc 和 [`shyper.h`](../../drivers/linux/shyper_bridge/shyper.h)，无需内核构建目录、Cargo 或 QEMU。ARM64 主机默认使用本机 GCC，其他主机默认使用 `aarch64-linux-gnu-gcc`。可覆盖 `CROSS_COMPILE` 或 `CC`。单独复制工具目录时，用 `SHYPER_INCLUDE=/path/to/include` 指定包含 `shyper.h` 的目录。用 `OUT_DIR` 指定输出目录，`make -C tools/shyper-test clean` 清理对应的程序。

## QEMU Linux + BusyBox 测试

在仓库根目录使用 GNU Make 4.3 或更高版本。镜像缺失或[测试源码](../../tests/qemu/)更新时自动在本机交叉编译。

| 命令 | 用途 |
| --- | --- |
| `make run` | 使用 `root.img` 进入串口 [BusyBox shell](../../tests/qemu/shell)，自动加载桥接模块。输入 `shyper-test list` 查询 VM，输入 `exit` 关机 |
| `make test-qemu` | 使用 `test.img` 执行[自动测试](../../tests/qemu/init)，检查串口结果并关机 |
| `make qemu-test-linux` | 仅构建 `build/qemu/` 下的 Linux `Image` 和两张 GPT 磁盘 |

两张磁盘都使用 GPT，唯一的 64 MiB ext4 分区同时存放根文件系统和内核。[构建脚本](../../tests/qemu/build.sh)将内核安装到 `/boot/Image`，并用同一路径生成 `/boot/extlinux/extlinux.conf`。两张盘只更换 `/sbin/init`。直接引导使用 EL2 内嵌的内核，U-Boot 读取盘内的同一份内核。两者沿用 [QEMU VM0](../../src/config/qemu_def.rs) 传入的设备树和启动参数，根设备均为 `/dev/vda1`。

除 EL2 工具链外，Ubuntu 需要 `gcc-aarch64-linux-gnu libc6-dev-arm64-cross build-essential bc bison flex libssl-dev libelf-dev e2fsprogs gdisk curl xz-utils bzip2 patch`。构建脚本[校验源码和补丁](../../tests/qemu/SHA256SUMS)，缓存在 `build/qemu/downloads/`。Linux 6.18.71 使用 ARM64 自带的 `virtconfig`，BusyBox 1.37.0 以 `defconfig` 为基础，启用静态链接并关闭引用 x86 指令的 `SHA1_HWACCEL`。可用 `JOBS=8` 限制并行度，或设置 `KERNEL_MIRROR` 指定包含 `v6.x/` 的内核镜像站目录。

[构建脚本](../../tests/qemu/build.sh) 将 UIO 核心和通用中断驱动编入 Linux（`CONFIG_UIO=y`、`CONFIG_UIO_PDRV_GENIRQ=y`）。[桥接模块](../../drivers/linux/shyper_bridge/) 的构建产物位于 `build/qemu/shyper_bridge/shyper_bridge.ko`，两张根盘均将其安装到 `/lib/modules/`。[shyper-test](../../tools/shyper-test/shyper-test.c) 使用 `aarch64-linux-gnu-gcc -static` 编译，无需 Linux Rust 目标。

QEMU 优先使用 `/usr/bin/qemu-system-aarch64`，可用 `QEMU=/path/to/qemu-system-aarch64` 覆盖。8 GiB 内存由文件支持，默认目录为 `/tmp`，可用 `QEMU_MEM_PATH=/path/to/dir` 指定其他可写目录。两张根盘均以快照方式运行，关机后写入丢弃。

自动测试检查四个 CPU、ext4 根挂载、清页缓存后的 SHA256 和网关连通性，再验证[同步 HVC](architecture.md#vm0-通用-hvc) 查询、参数校验、重连和模块重载。卸载桥接模块后独立测试 UIO 设备发现、中断禁用和重新使能。

QEMU VM0 启动时不预留大页。[`init`](../../tests/qemu/init) 通过 sysfs 按需分配大页，耗尽 2 MiB 和 32 MiB 页池后再次运行 `shyper-test list`，最后释放大页。

交互盘默认不绑定 UIO，`shyper-test list` 可直接运行。需要测试 IRQ 时，在 VM0 shell 中按需绑定并在用完后解绑。

```sh
device=/sys/bus/platform/devices/vm_service
driver=/sys/bus/platform/drivers/uio_pdrv_genirq
echo uio_pdrv_genirq > "$device/driver_override"
echo vm_service > "$driver/bind"
shyper-test uio
echo vm_service > "$driver/unbind"
echo > "$device/driver_override"
```

绑定期间可用 `shyper-test uio --wait` 等待外部中断，读出计数并重新使能。没有中断源时会在 5 秒后超时，`shyper-test list` 不会唤醒它。

`make test-qemu` 在 `build/qemu/serial.log` 中检查各项通过标记和 `Hypervisor shutdown`，超时 45 秒、内核崩溃或缺少标记均判失败。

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

两条标记分别确认 EL2 初始化结束和 VM0 进入 Linux。超时退出码 `124` 需要结合日志判断。无磁盘用例会在 Linux 尝试挂载 `/dev/vda1` 时报告根文件系统不可用，覆盖范围到 guest 内核启动为止。使用自备磁盘时，`make run DISK=vm0.img` 保留宿主 TCP 端口 `5555` 到 guest `22` 的转发。默认的 BusyBox 环境不转发端口。

### 物理核配置与失败路径

`cargo unit --test board_cpu` 验证[物理核配置](architecture.md#物理核配置与启动)的容量、硬件 ID 和排列顺序。将 QEMU 核列表配置为 `[0, 2, 1, 3]` 时，EL2 应在启动任何次核前报告 `GIC mapping mismatch for CPU 1`。

运行 `make test-qemu` 后，用同一份四核镜像在 QEMU 6.2 上模拟两核。应在 CPU 2 启动失败时停止。超时只用于回收模拟器。

```sh
(
    set -eu
    log=build/qemu/serial-smp2.log
    timeout 5s /usr/bin/qemu-system-aarch64 \
        -object memory-backend-file,id=ram,size=8G,mem-path=/tmp,share=on \
        -machine virt,virtualization=on,gic-version=2,memory-backend=ram \
        -cpu cortex-a57 -smp 2 -m 8g -display none -monitor none -serial stdio -nic none \
        -kernel target/aarch64-unknown-none-softfloat/release/rtshyper_rs.bin \
        >"$log" 2>&1 || test "$?" -eq 124
    grep -F 'power on cpu 1' "$log"
    grep -F 'CPU_ON failed for CPU 2 (hardware ID 0x2), status -2' "$log"
    if grep -E 'power on cpu 3|Cpu init ok|Hypervisor init ok|Start booting Monitor VM' "$log"; then
        exit 1
    fi
)
```

### GDB 启动调试

调试时用相同的 QEMU Cargo 构建命令去掉 `--release`，再从 `target/aarch64-unknown-none-softfloat/debug/rtshyper_rs` 生成裸镜像。启动 QEMU 时使用该镜像并加上 `-gdb tcp:127.0.0.1:1234 -S`，等待支持 AArch64 的 GDB 加载 [gdb/aarch64.gdb](../../gdb/aarch64.gdb)。脚本加载 debug ELF，并在 QEMU 的 `TEXT_START` 设置断点。

## 记录验证结果

记录执行的命令、板级、feature 与 profile。运行时验证还应写明 QEMU 或目标板、串口到达的阶段以及第一个相关错误。若工具链、镜像或硬件缺失，记录已完成的检查和阻塞原因。
