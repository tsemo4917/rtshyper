# RT-Shyper 任务指引

先确定板级、feature、命令和可观察的故障，再从下表定位入口。模块关系见 [架构导览](architecture.md)，命令见 [构建与验证](build-and-test.md)。

| 任务 | 从哪里读 | 怎样验证 |
| --- | --- | --- |
| 启动、镜像与 DTB | [`start.rs`](../../src/arch/aarch64/start.rs) → [`main.rs`](../../src/main.rs) → 板级 [`src/config`](../../src/config) → [`device_tree.rs`](../../src/dtb/device_tree.rs) | 检查链接入口及选中的 VM0 镜像，观察 hypervisor、VM0 内核和 VM0 用户空间各阶段的串口日志。 |
| VM 创建、移除与内存 | [`manager.rs`](../../src/vmm/manager.rs)、[`init.rs`](../../src/vmm/init.rs)、[`remove.rs`](../../src/vmm/remove.rs) → [`address.rs`](../../src/vmm/address.rs)、[`vm.rs`](../../src/kernel/vm.rs) 和 [`page_table.rs`](../../src/arch/aarch64/page_table.rs) | 编译受影响的板级。具备 MVM 测试环境时检查创建、启动、移除及再次创建。涉及页着色或 balloon 时覆盖页的分配、归还与重用。 |
| 调度、FP/SIMD 与中断 | [`vcpu_array.rs`](../../src/kernel/vcpu_array.rs)、[`src/kernel/sched`](../../src/kernel/sched)、[`fpsimd.rs`](../../src/arch/aarch64/fpsimd.rs)、[`ipi.rs`](../../src/kernel/ipi.rs) | FP 或异常编码改动运行 `fp_switch` 宿主单测。运行时验证中覆盖涉及的 vCPU 切换、空闲、唤醒、移除和跨核中断路径。 |
| Virtio MMIO 与队列 | [`emu.rs`](../../src/device/emu.rs) → [`mmio.rs`](../../src/device/virtio/mmio.rs) → [`queue.rs`](../../src/device/virtio/queue.rs) 与 [`deps/virtq`](../../deps/virtq) | 运行 `virtq` 宿主单测，编译受影响的设备 feature。验证实际设备通知与 used ring 完成，mediated block 还需 MVM 服务端。 |
| HVC、IVC 与 MVM 服务 | [`sync.rs`](../../src/arch/aarch64/sync.rs) → [`hvc.rs`](../../src/kernel/hvc.rs) → [`configure.rs`](../../src/config/configure.rs)、[`ivc.rs`](../../src/kernel/ivc.rs) 或 [`unilib.rs`](../../src/util/unilib.rs) | 核对 MVM/GVM 调用方、HVC 编号、参数和返回值、共享结构布局。具备配套 guest 工具时验证请求、错误处理与完成通知。 |
| TX2 直通、页着色与内存带宽 | [`tx2.rs`](../../src/board/tx2.rs)、[`iommu.rs`](../../src/kernel/iommu.rs)、[`smmu.rs`](../../src/arch/aarch64/smmu.rs)、[`mem.rs`](../../src/kernel/mem.rs)、[`src/kernel/bwres`](../../src/kernel/bwres) | 使用对应板级和 feature 编译。检查硬件 IRQ、DMA 与 PMU 行为时使用目标板。 |

## 代码简化与可维护性

**下次替换一个组件或增加一种输入，需要同步改动多少处？** 用这个问题衡量简化效果，优先消除重复配置、并行维护的分支和不必要的上游补丁。只把逻辑从源码搬到脚本里，即使行数减少，维护成本也可能不变。

- **一个选择只表达一次。** 新增参数前，先确认谁读取它、它能独立改变什么行为。已有输入能表达的选择，直接沿用，避免再加一个必须与输入保持一致的模式开关。各实例可以独立选择的行为，放在实例配置中。
- **共用格式和流程。** 不同路径能使用同一份制品时，直接共用。若只有内容不同，就让同一个生成流程接收不同输入。验证时共用基本断言，只补充各路径特有的检查。
- **按组件职责划分逻辑。** 优先通过标准接口传递必要信息，由使用方解析和决策。能从运行环境或设备描述中可靠获取的信息，避免在多个组件里重复写死。替换上层组件时，尽量让底层代码保持不变。
- **优先使用上游已有能力。** 先核对上游默认配置、原生接口和构建参数能否满足需求，并验证最终产物是否生效。确需修改上游源码时，尽量将补丁限制在相关模块，说明原有机制缺少什么。
- **按实际需求决定通用化范围。** 平台特有的约束留在平台配置中。新增通用逻辑或兼容分支前，先确认实际使用场景，并权衡它能替代多少现有特例。
- **集中处理依赖和默认值。** 在构建系统中显式声明共享产物的依赖，避免多个入口重复构建。用户显式指定与默认值相同的资源时，其他无关选项应保持不变。改动后核对默认调用、显式覆盖和并行构建。

## 审改时核对的约束

- **地址和内存。** 在调用路径上标明 guest VA、IPA、PA、HVA。修改内存区间时核对半开边界、长度、溢出和页对齐，再检查各核 Stage-1 映射与 guest Stage-2 映射。释放或重用页前要满足相应的解除映射与 TLB 同步顺序，参见 [VM 移除](../../src/vmm/remove.rs)、[TLB 实现](../../src/arch/aarch64/tlb.rs) 和 [balloon](../../src/device/virtio/balloon.rs)。
- **同一物理核上的上下文。** `VcpuArray::switch_to` 在恢复上下文前先设置 active vCPU，恢复路径会据此注入待处理 IRQ。FP/SIMD 的硬件寄存器有独立的每核所有者，移除其拥有者时要完成写回和清理。
- **跨核同步。** 先确认等待路径的锁、IRQ 屏蔽状态和 barrier 参与核。`ipi_process_pending` 供无锁 EL2 等待路径处理队首的 `MapIPA`，需保持 FIFO 顺序。UniLib 对 MVM 的往返等待期间要释放 `UNILIB_FS_LIST`，使 MVM 能完成相关请求。
- **Guest 数据与异常。** 创建切片或访问 guest 内存前，核对地址归属、范围、对齐及映射生命周期。EL2 同步异常需沿现有分支检查 guest 异常注入、重试及成功模拟后的 PC 更新。HVC、FFI、DTB 和设备寄存器的布局应与两端使用方一致。

## VM0 开发约定

- **模块和工具独立构建。** [`drivers/linux/shyper_bridge/`](../../drivers/linux/shyper_bridge/) 用同一个 Makefile 定义 Kbuild 规则和 [`KDIR` 构建入口](build-and-test.md#单独编译-shyper_bridge)。[`tools/shyper-test/`](../../tools/shyper-test/) 用自己的 Makefile [静态编译 C 工具](build-and-test.md#单独编译-shyper-test)。两者共用 `shyper.h`，均不依赖 QEMU 或 `CONFIG_RUST`。[`tests/qemu/`](../../tests/qemu/) 负责镜像和回归，新增构建输入时同步检查根 Makefile 的 `VM0_SOURCES`。
- **通用 HVC 只做同步调用。** 由模块分配、注册和释放 4 KiB 控制页。扩展查询时，在 [`submit`](../../src/kernel/hvc_generic.rs) 中按调用签名校验页内偏移、对齐和完整长度，再把 `fid`、`event` 和 `x0..x6` 交给 [`hvc_guest_handler`](../../src/kernel/hvc.rs)。复用已有 EL2 处理函数，避免在桥接模块重复实现业务。复用 EL2 代码本身不要求维护旧客户端或额外的兼容测试盘。
- **中断与大页按需配置。** QEMU VM0 将 UIO 编入内核，需要中断时才用 sysfs 绑定 `vm_service`，用完解绑并清除 `driver_override`。普通查询应在 UIO 未绑定、未预留大页时通过。大页数量由 [`init`](../../tests/qemu/init) 按页大小设置，写后回读，测试结束后释放。其他板级按各自启动需求核对。
- **分开验证。** 用 `cargo unit --locked --test hvc_page` 检查共享页边界，用 `make test-qemu` 核对 `LIST_VM`、模块重载和 IRQ 控制。VM0 名称等板级断言留在 QEMU 回归中。验证真实中断唤醒还需独立中断源和 [`shyper-test uio --wait`](build-and-test.md#qemu-linux--busybox-测试)。

## 示例任务

### QEMU 下 VM0 启动失败

1. 复核使用 `qemu` feature、`TEXT_START=0x40080000`，并由本次构建的 ELF 生成裸镜像。按 [冒烟流程](build-and-test.md) 保留串口日志。
2. 没有 hypervisor banner 时，检查镜像入口、EL2 机器配置、DTB 参数和 UART。出现 banner 后，根据最后一个阶段定位 `init` 的 CPU、内存或 DTB 初始化，以及 `vmm_setup_config` 的配置、镜像加载和 `vmm_boot_vm`。
3. 已出现 `Booting Linux` 时，接着检查 guest 的 DTB、内核命令行和根文件系统。无磁盘用例的 `/dev/vda1` 挂载失败属于这个阶段。

### 修改 Virtio 描述符处理

1. 从 `Virtq::desc_chain` 和 `virtq::iter_chain` 定位 guest 地址解析与独立遍历逻辑，沿设备 notify handler 查看读写方向和队列完成操作。间接表遍历结束后，used ring 回填主表的链头索引。
2. 核对队列与 guest 映射的生命周期，确保遍历在队列重置前结束。根据变化检查直接链、间接链、边界和错误返回，用 `virtq` 现有测试验证。
3. 编译实际使用该队列的板级与 feature。有配套 guest 和设备配置时查看通知、数据传输和 used ring 更新。只运行无磁盘冒烟时，将验证范围记录为启动到 VM0 内核。
