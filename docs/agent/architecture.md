# RT-Shyper 架构导览

从 [仓库指引](../../AGENTS.md) 返回索引。构建命令见 [构建与验证](build-and-test.md)，按问题查找源码见 [任务指引](task-guide.md)。

## 从上电到 VM0

1. [链接脚本](../../linkers/aarch64.ld) 将 `_start` 所在的 `.text.boot.entry` 放在 `TEXT_START`。[EL2 启动代码](../../src/arch/aarch64/start.rs) 保存引导程序传入的 DTB 指针，设置栈和页表，初始化 EL2 寄存器和异常向量。其他物理核经 `_secondary_start` 进入。
2. [主初始化 `init`](../../src/main.rs) 在主核上只读校验启动 DTB，初始化串口、日志、堆和 hypervisor VA 空间，再复制出 VM0 DTB 模板，初始化物理内存和可选的 IOMMU。各核初始化 CPU 和定时器，经 barrier 同步，再执行 feature 控制的 hypervisor self-coloring。
3. 主核调用 [`vm_init`](../../src/vmm/init.rs) 注册板级 VM0 配置并创建 VM0，再由 [`vmm_boot_vm`](../../src/vmm/manager.rs) 唤醒其启动 vCPU。调度器选中 vCPU 后，由 `context_vm_entry` 恢复上下文并进入 guest。

## 模块与边界

| 目录 | 职责 |
| --- | --- |
| [`src/arch`](../../src/arch) | 架构接口及 AArch64 实现。包括启动、异常向量、上下文、Stage-1/Stage-2 页表、TLB、GIC/vGIC、SMMU、定时器、PMU 和 PSCI。 |
| [`src/board`](../../src/board) 与 [`src/config`](../../src/config) | `board` 描述物理平台的 CPU、RAM、UART、GIC 和调度策略。`config` 描述 VM 的 vCPU、镜像、内存、DTB 和设备，含每个平台的 VM0 定义及动态配置。 |
| [`src/vmm`](../../src/vmm) | 创建、启动、重启及移除 VM，设置镜像和设备，协调各核更新 guest 内存的 hypervisor 映射。 |
| [`src/kernel`](../../src/kernel) | CPU、VM/vCPU 状态和调度、IRQ/IPI、HVC、IVC、异步任务、物理页着色及内存带宽控制。 |
| [`src/mm`](../../src/mm) 与 [`src/util`](../../src/util) | `mm` 提供堆、页帧与虚拟页分配。`util` 提供日志、barrier、定时器队列等通用机制，以及 feature 控制的 UniLib 服务。 |
| [`src/device`](../../src/device) 与 [`src/driver`](../../src/driver) | `device` 实现面向 guest 的设备模拟和 Virtio MMIO。`driver` 管理 hypervisor 使用的 UART 和板级 GPIO。 |
| [`drivers/linux/shyper_bridge`](../../drivers/linux/shyper_bridge/) | VM0 的 Linux 树外内核模块及用户态共用的 ioctl 头文件。 |
| [`tools/shyper-test`](../../tools/shyper-test/) | 独立编译的 Linux 用户态 C 工具，测试通用 HVC 和 UIO。 |
| [`src/dtb`](../../src/dtb)、[`dts`](../../dts) 与 [`image`](../../image) | EL2 使用 `dtoolkit` 修改 VM0 的设备树并为其他 VM 生成设备树。`dts` 收录设备树源文件，`image` 包含 guest 内核、DTB 和根文件系统相关制品。 |

[`build.rs`](../../build.rs) 将 `TEXT_START` 传给链接器，按板级设置 `VM0_IMAGE_PATH` 和 `CORE_NUM`，并生成供启动日志使用的构建信息。板级配置和构建信息从 Cargo 的 `OUT_DIR` 加载。

[EL2 串口](../../src/driver/uart/mod.rs) 按板级别名或 `/chosen/stdout-path` 定位节点，按 `compatible` 顺序匹配已编入的驱动，从 `reg` 和 `ranges` 解析物理地址。仅在缺少节点或 `reg` 时使用板级备用地址。寄存器布局或映射无效时，通过备用串口报告错误并停止启动。

### 物理核配置与启动

[板级配置](../../src/board/platform_common.rs) 的 `PLAT_DESC.cpu_desc.core_list` 按逻辑核编号列出硬件 ID 和调度策略。列表长度决定 EL2 参与同步的核数、IPI 目标范围和跨核映射范围。`CORE_NUM` 只限定静态容量，VM 的 vCPU 分配由 VM 配置决定。

内核调用 `Platform::power_on_secondary_cores()`。架构层校验完整列表后，平台从逻辑核 1 开始，依次调用 `Self::cpu_on(hardware_id, entry, id)`。板级可以单独覆盖任一操作。`cpu_on` 默认返回 [PSCI 调用结果](../../src/arch/aarch64/psci.rs)。首次失败时，主核报告逻辑核、硬件 ID 和状态码，在进入同步屏障前停止。

[AArch64 核心列表校验](../../src/arch/aarch64/cpu_boot.rs) 依据当前三块板的 GIC 路由约束，要求核心与启动核同属一个集群，集群内编号从 0 连续排列。TX2 的 A57 集群使用 GIC 接口 4～7。

## 运行路径

### VM 创建与内存映射

[`Arm64Image::parse(bytes)`](../../src/config/arm64_image.rs) 从字节切片解析镜像头。QEMU、TX2 和 Pi 4 只向 `linux_vm0` 传入 VM0 的首段 RAM。[`VmImageConfig::from_linux_image`](../../src/config/configure.rs) 根据镜像头、guest RAM 区间和 DTB 大小计算启动地址，也可指定首选基址和固定 DTB 地址。[更换 QEMU 内核](build-and-test.md#更换-qemu-vm0-内核)无需修改板级地址。Unishyper 和静态 GVM 仍使用固定入口。

动态配置由 [`hvc_guest_handler`](../../src/kernel/hvc.rs) 进入 [`VmConfigEntry` 及配置管理](../../src/config/configure.rs)。[`vmm_init_gvm`](../../src/vmm/manager.rs) 提交 VM 对象后，[`vmm_setup_config`](../../src/vmm/init.rs) 依次设置 vCPU、内存、镜像和硬件资源。VM0 的首个镜像随 hypervisor 嵌入。动态 GVM 的内核由 MVM 走镜像上传路径加载，`static-config` 另有静态 GVM 配置。

QEMU 默认嵌入 Linux。指定 [`VM0_IMAGE_PATH=build/qemu/u-boot.bin`](build-and-test.md#qemu-vm0-固件引导) 时，Make 构建带 ARM64 Image 头的 U-Boot 并将其嵌入 EL2。RT-Shyper 沿用同一装载路径，在 EL1 启动 VM0。这份 U-Boot 从 VM0 的 RAM 起点 `0x50000000` 读取 DTB。[构建参数](../../scripts/qemu-uboot/build.sh)和[加载地址](../../scripts/qemu-uboot/rtshyper.env)与 [QEMU VM0 的 IPA 布局](../../src/config/qemu_def.rs)配套。U-Boot 通过直通的 Virtio-MMIO 块设备扫描 `DISK` 上的分区，执行 EFI 程序或按 extlinux 配置加载 Linux。

Guest VA 经 guest Stage-1 翻译为 IPA，IPA 经 Stage-2 翻译为 PA。Hypervisor 使用自己的 Stage-1 页表，将 `Vm::ipa2hva` 计算的 HVA 映射到对应 PA。`ipa2hva` 与 `ipa2pa` 的实现见 [VM 对象](../../src/kernel/vm.rs)。[各核 HVA 映射](../../src/vmm/address.rs) 通过 IPI 和 barrier 协调，guest 数据复制集中在 [access.rs](../../src/kernel/access.rs)。设备直通还涉及中断与 [IOMMU/SMMU](../../src/kernel/iommu.rs) 配置。

[`vmm_remove_vm`](../../src/vmm/remove.rs) 调度各核移除 vCPU，清理设备、异步任务和配置，再拆除 HVA 映射。在 VM 的页归还内存池前按 VMID 失效 Stage-2 TLB。VMID 可以重用，资源生命周期判断应同时跟踪 VM 的 `Arc` 和各核回调。

### EL2 异常、调度与跨核消息

[异常向量](../../src/arch/aarch64/exception.S) 将上下文交给 [Rust 异常入口](../../src/arch/aarch64/exception.rs)。同步异常进入 [`sync.rs`](../../src/arch/aarch64/sync.rs) 的 HVC、SMC 或 data abort 路径，或由异常入口处理 FP/SIMD、guest 异常注入等分支。IRQ 经 [GIC 接口](../../src/arch/aarch64/interrupt.rs) 进入 [内核中断处理](../../src/kernel/interrupt.rs)。

[`VcpuArray`](../../src/kernel/vcpu_array.rs) 管理每个物理核的 vCPU 集合和切换，[调度器](../../src/kernel/sched) 选择下一 vCPU。上下文恢复会处理中断状态，切换还会安装下一 VM 的 Stage-2 页表。FP/SIMD 使用[每核惰性所有权](../../src/arch/aarch64/fpsimd.rs)。[IPI 分发](../../src/kernel/ipi.rs) 串起跨核调度、映射更新和中断注入。

### VM0 通用 HVC

在 QEMU 的 VM0 里运行 [`shyper-test list`](../../tools/shyper-test/shyper-test.c) 会打开 `/dev/shyper`。[Linux C 模块](../../drivers/linux/shyper_bridge/shyper_bridge.c) 独占分配一个清零的 4 KiB RAM 页，注册其 VM0 IPA 并允许用户态 `MAP_SHARED` 映射。最后一个文件和映射引用释放后，模块向 EL2 注销，确认成功才回收页面。注销失败时保留页面并阻止模块卸载。

同一控制页一次只允许一个在途请求。若线程或子进程共享文件描述符和映射，调用方须将填写请求、提交 ioctl 和读完响应作为整体串行化。驱动锁只保护 HVC 调用。Linux 不向 `close()` 传递 `release` 的返回值，排查注销失败时应查看内核日志。

[`HVC_GENERIC`](../../src/kernel/hvc_generic.rs) 使用 `hvc #0` 和 `x7 = 0x2000`。操作码由驱动填写，`x0` 返回 0 或负 Linux errno。

| `x0` 操作 | `x1` | `x2` | 触发时机 |
| --- | --- | --- | --- |
| 1 注册 | 控制页 IPA | 版本 2 | `open` |
| 2 注销 | 控制页 IPA | 0 | `release` |
| 3 提交 | 非零请求序列号 | 0 | [`SHYPER_SUBMIT`](../../drivers/linux/shyper_bridge/shyper.h) |

通用 HVC 只做同步调用，EL2 用一把锁保护已注册的 IPA。用户态将 `fid`、`event`、七个 64 位参数 `x0..x6` 写入 [v2 页头](../../src/kernel/hvc_generic/page.rs)，发布请求序列号后调用 ioctl。EL2 读取一次请求，校验参数后调用原有 [`hvc_guest_handler`](../../src/kernel/hvc.rs)。ioctl 返回值表示驱动操作是否成功，`status` 表示通用入口的校验结果。校验通过后，页头 `result` 保存内层 HVC 的返回值，内层 `Err(())` 对应 `u64::MAX`。读取输出前先核对响应序列号。

| 内层 `fid` | `event` | `x0` 指向的页内输出 |
| --- | --- | --- |
| `HVC_VMM = 1` | `HVC_VMM_LIST_VM = 0` | [`vmm_list_vm`](../../src/vmm/manager.rs) 写入 360 字节的 `VMInfoList`，包含计数和至多 8 条记录 |
| `HVC_VMM = 1` | `HVC_VMM_GET_VM_ID = 8` | `get_vm_id` 写入 8 字节的 VMID |

数据区从页首偏移 `DATA_OFFSET`（88 字节）开始。用户态通过 `x0` 提交页内偏移，EL2 的 [`submit`](../../src/kernel/hvc_generic.rs) 检查完整输出区的范围和对齐，再加上已注册的 IPA。新增同步调用时在这里声明参数规则，处理函数沿用原分发。禁止递归调用 `HVC_GENERIC`。会保留指针、等待其他核或重新获取 VM0 页表锁的调用需要单独审查。

VM0 需要中断时，通过 [sysfs](build-and-test.md#qemu-linux--busybox-测试) 将 `/vm_service`（INTID 64）绑定到内建的 `uio_pdrv_genirq`。[`shyper-test uio`](../../tools/shyper-test/shyper-test.c) 独立打开对应的 UIO 设备，无需打开 `/dev/shyper`。同步查询不会触发通知。IVC 仍使用自身的队列和中断路径。

### Virtio 与 MVM 服务

可模拟的 guest MMIO 访问经 [`data_abort_handler`](../../src/arch/aarch64/sync.rs) 到 [`EmuDev::handler`](../../src/device/emu.rs)。[Virtio MMIO](../../src/device/virtio/mmio.rs) 处理寄存器和队列通知，[队列包装](../../src/device/virtio/queue.rs) 使用 `virtq` 遍历描述符，具体设备处理程序通过 used ring 和中断完成请求。Mediated block 还经 [mediated.rs](../../src/device/virtio/mediated.rs)、[异步任务](../../src/kernel/async_task.rs) 和 HVC 与 MVM 协作。

## Workspace 依赖

- [`deps/virtq`](../../deps/virtq) 实现 split virtqueue 的直接和间接描述符遍历。[`deps/fp_switch`](../../deps/fp_switch) 包含惰性 FP 所有权决策与异常编码辅助函数。两个 crate 均可独立在宿主运行测试。
- [`deps/spin`](../../deps/spin) 是 `preempt` feature 使用的 irq-save `spin`，其他构建使用清单中的 crates.io `spin`。
- [`deps/ffi_interface`](../../deps/ffi_interface) 提供 C ABI 包装宏，[`deps/raii`](../../deps/raii) 与 [`deps/raii-derive`](../../deps/raii-derive) 提供 RAII 辅助。
- Git 依赖 `libshyper` 提供 `VMInfo`、VM 数量上限和 mediated block 结构，版本由 [Cargo.lock](../../Cargo.lock) 锁定。VM0 的 C 测试工具用静态断言核对布局，并与模块共用 [ioctl 头文件](../../drivers/linux/shyper_bridge/shyper.h)。
