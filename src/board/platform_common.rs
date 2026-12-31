use core::ops::Range;

use crate::arch::GicDesc;
use crate::arch::SmmuDesc;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub enum SchedRule {
    RoundRobin,
    #[cfg(feature = "rt-sched")]
    RealTime,
}

pub struct PlatMemoryConfig {
    pub base: usize,
    pub regions: &'static [Range<usize>],
}

pub struct PlatCpuCoreConfig {
    pub hardware_id: usize,
    pub sched: SchedRule,
}

pub struct PlatCpuConfig {
    pub core_list: &'static [PlatCpuCoreConfig],
}

pub struct ArchDesc {
    pub gic_desc: GicDesc,
    pub smmu_desc: SmmuDesc,
}

pub struct PlatformConfig {
    pub cpu_desc: PlatCpuConfig,
    pub mem_desc: PlatMemoryConfig,
    pub arch_desc: ArchDesc,
}

pub trait PlatOperation {
    /// Start of the boot DTB and the end of the contiguous RAM available to it (PAs).
    fn boot_dtb(firmware_pa: usize) -> Option<Range<usize>> {
        let ram = super::PLAT_DESC
            .mem_desc
            .regions
            .iter()
            .find(|r| r.contains(&firmware_pa))?;
        Some(firmware_pa..ram.end)
    }

    // must offer UART_0 and UART_1 address
    const UART_0_ADDR: usize;
    const UART_1_ADDR: usize;
    const UART_2_ADDR: usize = usize::MAX;

    // None selects /chosen/stdout-path. The fixed PA is only a fallback.
    const UART_ALIAS: Option<&'static str>;
    const UART_FALLBACK_BASE: usize = Self::UART_0_ADDR;

    const UART_0_INT: usize = usize::MAX;
    const UART_1_INT: usize = usize::MAX;
    const UART_2_INT: usize = usize::MAX;

    // must offer interrupt controller
    const GICD_BASE: usize;
    const GICC_BASE: usize;
    const GICH_BASE: usize;
    const GICV_BASE: usize;

    fn cpu_on(hardware_id: usize, entry: usize, ctx: usize) -> Result<(), i64> {
        crate::arch::power_arch_cpu_on(hardware_id, entry, ctx)
    }

    fn cpu_shutdown() {
        crate::arch::power_arch_cpu_shutdown();
    }

    fn power_on_secondary_cores() {
        use super::PLAT_DESC;
        let cores = PLAT_DESC.cpu_desc.core_list;
        crate::arch::validate_cpu_ids(cores.iter().map(|core| core.hardware_id));

        let entry = crate::arch::secondary_start as *const () as usize;
        for (id, core) in cores.iter().enumerate().skip(1) {
            if let Err(status) = Self::cpu_on(core.hardware_id, entry, id) {
                panic!(
                    "CPU_ON failed for CPU {id} (hardware ID {:#x}), status {status}",
                    core.hardware_id
                );
            }
        }
    }

    fn sys_reboot() -> ! {
        info!("Hypervisor reset...");
        crate::arch::power_arch_sys_reset();
        loop {
            core::hint::spin_loop();
        }
    }

    fn sys_shutdown() -> ! {
        info!("Hypervisor shutdown...");
        crate::arch::power_arch_sys_shutdown();
        loop {
            core::hint::spin_loop();
        }
    }

    fn cpuid_to_cpuif(cpuid: usize) -> usize;

    fn cpuif_to_cpuid(cpuif: usize) -> usize;

    fn device_regions() -> &'static [Range<usize>];

    fn pmu_irq_list() -> &'static [usize];

    #[inline]
    fn boot_cpu_id(_cluster: usize, core: usize) -> usize {
        core
    }
}
