# RT-Shyper 仓库指引

RT-Shyper 是面向混合关键系统的 AArch64 裸机 hypervisor，运行在 EL2。主程序使用 Rust `no_std` 和 `alloc`。VM0 是 Monitor VM（MVM），其余 guest VM（GVM）可由 MVM 管理。

## 从哪里开始

| 任务 | 入口 |
| --- | --- |
| 简化代码、设计配置或评审维护成本 | [代码简化与可维护性](docs/agent/task-guide.md#代码简化与可维护性) |
| 理解从上电到 VM0 启动、查找模块或接口 | [架构导览](docs/agent/architecture.md) |
| 配置工具链、编译、测试或运行 QEMU | [构建与验证](docs/agent/build-and-test.md) |
| 修改 VM0 通用 HVC、Linux 驱动、用户态工具或运行时配置 | [VM0 开发约定](docs/agent/task-guide.md#vm0-开发约定) |
| 排查启动、内存、调度、Virtio 或 HVC 问题 | [任务指引](docs/agent/task-guide.md) |

## 修改前

- 用 `git status --short` 确认工作区状态，保留已有改动和本地镜像。根据任务选定板级 feature，再沿调用路径检查相关 `cfg`、板级常量和 VM 配置。
- 只改当前任务需要的路径。优先复用已有实现和脚本，新增依赖、独立组件或兼容路径前，先确认当前有实际调用方。
- Linux guest 能通过用户态命令或 sysfs 配置的功能，优先在运行时按需设置。只有必须在启动阶段生效或运行时接口无法满足需求时，才修改内核 `cmdline`。
- `tx2`、`qemu`、`pi4` 只能启用一种，默认是 `tx2`。直接运行 Cargo 时，QEMU 和 Pi 4 需要显式指定各自的 `TEXT_START`。以 [Cargo.toml](Cargo.toml)、[.cargo/config.toml](.cargo/config.toml)、[src/feature.rs](src/feature.rs) 和 [Makefile](Makefile) 为准。
- 涉及 `unsafe`、汇编、页表或硬件寄存器时，先核对执行异常级别、地址类型、内存所有权及中断上下文。涉及 HVC、DTB、FFI 或 Virtio 接口时，一并检查调用方和数据布局。

## 验证与交付

- 用 `cargo fmt --all -- --check` 检查格式，用 `cargo check` 或 `cargo build` 按板级和受影响的 feature 验证。根 Makefile 的 EL2 构建目标会先运行 `cargo fmt`，`make tx2` 和 `make pi4` 会上传镜像。
- 修改描述符遍历或 FP/异常相关的独立逻辑时，运行 `virtq` 或 `fp_switch` 的宿主单测。启动或运行时改动用 QEMU 串口日志或目标板验证，按 [构建与验证](docs/agent/build-and-test.md) 确认覆盖范围。
- 交付时记录板级、feature、执行的命令和结果，注明环境缺失或未验证的运行阶段。修改入口、构建方式或模块职责时同步更新相关文档。
- 用户要求提交时，按文件核对交付范围。临时计划、工作笔记和本地制品默认留在工作区，除非用户明确要求提交。提交前检查 `git diff --cached --name-status`，amend 时还要用 `git diff --cached --name-status HEAD^` 核对整条提交。
