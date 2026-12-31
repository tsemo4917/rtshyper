use crate::arch::GicDesc;
use crate::arch::SmmuDesc;

use super::platform_common::{
    ArchDesc, PlatCpuConfig, PlatCpuCoreConfig, PlatMemoryConfig, PlatOperation, PlatformConfig, SchedRule,
};

pub struct Platform;

impl PlatOperation for Platform {
    fn boot_dtb(firmware_pa: usize) -> Option<core::ops::Range<usize>> {
        // The gap between the two allocator regions is RAM reserved for boot data.
        let ram = &PLAT_DESC.mem_desc;
        let end = ram.regions[1].start;
        (ram.base..end).contains(&firmware_pa).then_some(firmware_pa..end)
    }

    const UART_0_ADDR: usize = 0x9000000;
    const UART_1_ADDR: usize = 0x9100000;
    const UART_2_ADDR: usize = 0x9110000;

    const UART_0_INT: usize = 32 + 0x70;
    const UART_1_INT: usize = 32 + 0x72;

    const UART_ALIAS: Option<&'static str> = None; // /chosen/stdout-path

    const GICD_BASE: usize = 0x08000000;
    const GICC_BASE: usize = 0x08010000;
    const GICH_BASE: usize = 0x08030000;
    const GICV_BASE: usize = 0x08040000;

    fn cpuid_to_cpuif(cpuid: usize) -> usize {
        cpuid
    }

    fn cpuif_to_cpuid(cpuif: usize) -> usize {
        cpuif
    }

    #[inline]
    fn device_regions() -> &'static [core::ops::Range<usize>] {
        debug_assert_eq!(PLAT_DESC.mem_desc.base, 0x40000000);
        static DEVICES: &[core::ops::Range<usize>] = &[0..PLAT_DESC.mem_desc.base];
        DEVICES
    }

    #[inline]
    fn pmu_irq_list() -> &'static [usize] {
        &[16 + 0x07; PLAT_DESC.cpu_desc.core_list.len()]
    }
}

pub static PLAT_DESC: PlatformConfig = PlatformConfig {
    cpu_desc: PlatCpuConfig {
        core_list: &[
            PlatCpuCoreConfig {
                hardware_id: 0,
                sched: SchedRule::RoundRobin,
            },
            PlatCpuCoreConfig {
                hardware_id: 1,
                sched: SchedRule::RoundRobin,
            },
            PlatCpuCoreConfig {
                hardware_id: 2,
                sched: SchedRule::RoundRobin,
            },
            PlatCpuCoreConfig {
                hardware_id: 3,
                sched: SchedRule::RoundRobin,
            },
        ],
    },
    mem_desc: PlatMemoryConfig {
        regions: &[
            // reserve 0x48000000 ~ 0x48100000 for QEMU dtb
            0x40000000..0x48000000,
            0x50000000..0x50000000 + 0x1f0000000,
        ],
        base: 0x40000000,
    },
    arch_desc: ArchDesc {
        gic_desc: GicDesc {
            gicd_addr: Platform::GICD_BASE,
            gicc_addr: Platform::GICC_BASE,
            gich_addr: Platform::GICH_BASE,
            gicv_addr: Platform::GICV_BASE,
            maintenance_int_id: 25,
        },
        smmu_desc: SmmuDesc {
            base: 0,
            interrupt_id: 0,
            global_mask: 0,
        },
    },
};
