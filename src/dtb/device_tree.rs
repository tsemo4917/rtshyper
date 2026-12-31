use alloc::string::ToString;
use alloc::vec::Vec;
use core::ops::Range;

use dtoolkit::error::{BufferError, FdtMutError, FdtParseError};
use dtoolkit::fdt::{Fdt, FdtOptions};
use dtoolkit::fdt_mut::{FdtBuffer, FdtMut, FdtNodeMut};
use dtoolkit::standard::NodeStandard;
use dtoolkit::{Node, Property, ToPropertyValue};

use crate::arch::{Address, PAGE_SIZE, PLATFORM_PHYSICAL_LIMIT_GB};
use crate::board::{PlatOperation, Platform};
use crate::config::{DtbDevType, VmConfigEntry, VmDtbDevConfig, VmEmulatedDeviceConfig, VmRegion};
use crate::device::EmuDeviceType;
use crate::dtb::{DTB_ALIGNMENT, MAX_DTB_SIZE};
use crate::vmm::CPIO_RAMDISK;

pub static SYSTEM_FDT: spin::Once<Vec<u8>> = spin::Once::new();
const FDT_HEADER_SIZE: usize = 40;

#[derive(Debug, derive_more::From)]
pub enum DtbError {
    #[from(ignore)]
    InvalidBootAddress(usize),
    Parse(FdtParseError),
    Edit(FdtMutError),
    Buffer(BufferError),
    Missing(&'static str),
    InvalidIrq(usize),
    UnsupportedDevice(EmuDeviceType),
    ExpectedLeaf,
}

fn set_property(
    node: &mut FdtNodeMut<impl FdtBuffer>,
    name: &str,
    value: impl ToPropertyValue,
) -> Result<(), FdtMutError> {
    if let Some(mut prop) = node.property_mut(name) {
        prop.set_value(value)
    } else {
        node.add_property(name, value)?;
        Ok(())
    }
}

fn check_vm0_size(requested: usize, capacity: usize) -> Result<(), BufferError> {
    if requested > capacity {
        return Err(BufferError::OutOfSpace { requested, capacity });
    }
    Ok(())
}

pub fn setup_fdt_vm0(config: &VmConfigEntry, dtb: &mut Vec<u8>) -> Result<(), DtbError> {
    // Bound edits to the VM0 image reservation even if the Vec could grow.
    let mut fdt = FdtMut::new(dtb.as_mut_slice())?;
    let mut root = fdt.root_mut();
    // The original VM0 binding allowed at most four memory regions.
    let regions = config.memory_region();
    setup_memory_node(&mut root, &regions[..regions.len().min(4)])?;
    setup_timer_node(&mut root)?;
    setup_chosen_node(&mut root, &config.cmdline, None)?;

    // The old writer prepended each VM0 device. FdtMut appends, so reverse
    // the list to preserve enumeration (notably the two TX2 consoles).
    for emu_cfg in config.emulated_device_list().iter().rev() {
        match emu_cfg.emu_type {
            EmuDeviceType::EmuDeviceTGicd => {
                let high = if cfg!(feature = "pi4") { 0xf_0000_0000 } else { 0 };
                update_gic_node(
                    &mut root,
                    &emu_cfg.name,
                    Platform::GICD_BASE | high,
                    Platform::GICC_BASE | high,
                )?;
            }
            EmuDeviceType::EmuDeviceTVirtioNet
            | EmuDeviceType::EmuDeviceTVirtioConsole
            | EmuDeviceType::VirtioBalloon => {
                if !cfg!(feature = "pi4") && root.child(&emu_cfg.name).is_none() {
                    create_virtio_node(&mut root, emu_cfg)?;
                }
            }
            EmuDeviceType::EmuDeviceTShyper => {
                if !cfg!(feature = "pi4") && root.child("vm_service").is_none() {
                    create_shyper_node(&mut root, "vm_service", emu_cfg)?;
                }
            }
            EmuDeviceType::EmuDeviceTIOMMU => {}
            other => return Err(DtbError::UnsupportedDevice(other)),
        }
    }
    // The emulated NIC precedes the passthrough NIC and disk in Linux.
    #[cfg(any(feature = "qemu", test))]
    for name in ["virtio_mmio@a003000", "virtio_mmio@a003200"] {
        move_leaf(&mut root, name, name)?;
    }
    fdt.compact();
    dtb.truncate(dtb.as_slice().data().len());
    Ok(())
}

/// Read the boot CPU's input through the early PA-to-HVA mapping.
///
/// # Safety
/// The board must supply readable RAM which remains immutable for the borrow.
/// Finish using it before physical memory initialization can recycle the pages.
pub unsafe fn read_boot_dtb<'a>(ram: Range<usize>, image: Range<usize>) -> Result<Fdt<'a>, DtbError> {
    let pa = ram.start;
    let mut end = ram.end.min(PLATFORM_PHYSICAL_LIMIT_GB << 30);
    if pa < image.start {
        end = end.min(image.start);
    }
    let available = end.saturating_sub(pa).min(MAX_DTB_SIZE);
    if pa == 0 || pa % DTB_ALIGNMENT != 0 || image.contains(&pa) || available < FDT_HEADER_SIZE {
        return Err(DtbError::InvalidBootAddress(pa));
    }

    // SAFETY: The prefix is readable. dtoolkit checks magic and totalsize
    // against this bound before borrowing and validating the whole blob.
    let options = FdtOptions::new().max_size(available);
    Ok(unsafe { Fdt::from_raw_with_options(pa.pa2hva() as *const u8, options) }?)
}

pub fn init_vm0_dtb(input: Fdt<'_>) {
    SYSTEM_FDT.call_once(|| {
        let template = prepare_vm0_dtb(input).expect("failed to prepare VM0 DTB");
        log::info!(
            "VM0 DTB: input {} bytes, reserved {} bytes",
            input.data().len(),
            template.len()
        );
        template
    });
}

#[cfg(any(feature = "qemu", test))]
const REMOVE_NODES: &[&str] = &[
    "/fw-cfg@9020000",
    "/memory@40000000",
    "/virtio_mmio@a000000",
    "/virtio_mmio@a000200",
    "/virtio_mmio@a000400",
    "/virtio_mmio@a000600",
    "/virtio_mmio@a000800",
    "/virtio_mmio@a000a00",
    "/virtio_mmio@a000c00",
    "/virtio_mmio@a000e00",
    "/virtio_mmio@a001000",
    "/virtio_mmio@a001200",
    "/virtio_mmio@a001400",
    "/virtio_mmio@a001600",
    "/virtio_mmio@a001800",
    "/virtio_mmio@a001a00",
    "/virtio_mmio@a001c00",
    "/virtio_mmio@a001e00",
    "/virtio_mmio@a002000",
    "/virtio_mmio@a002200",
    "/virtio_mmio@a002400",
    "/virtio_mmio@a002600",
    "/virtio_mmio@a002800",
    "/virtio_mmio@a002a00",
    "/virtio_mmio@a002c00",
    "/virtio_mmio@a002e00",
    // Keep a003000 and a003200 for the passthrough NIC and disk.
    "/virtio_mmio@a003400",
    "/virtio_mmio@a003600",
    "/virtio_mmio@a003800",
    "/virtio_mmio@a003a00",
    "/virtio_mmio@a003c00",
    "/virtio_mmio@a003e00",
    "/gpio-keys",
    "/pl061@9030000",
    "/pcie@10000000",
    "/pl031@9010000",
    "/intc@8000000/v2m@8020000",
    "/flash@0",
];

#[cfg(any(feature = "qemu", test))]
const DISABLE_NODES: &[&str] = &[
    "/platform@c000000",
    #[cfg(feature = "memory-reservation")]
    "/pmu",
];

#[cfg(feature = "tx2")]
const REMOVE_NODES: &[&str] = &["/cpus/cpu-map/cluster0/core0", "/cpus/cpu-map/cluster0/core1"];

#[cfg(feature = "tx2")]
const DISABLE_NODES: &[&str] = &[
    "/cpus/cpu@0",
    "/cpus/cpu@1",
    "/sdhci@3460000",
    "/sdhci@3440000",
    "/serial@c280000",
    "/serial@3110000",
    "/serial@3130000",
    "/combined-uart",
    "/trusty",
    "/host1x/nvdisplay@15210000",
    "/reserved-memory/ramoops_carveout",
    "/watchdog@30c0000",
    "/denver-pmu",
    #[cfg(feature = "memory-reservation")]
    "/arm-pmu",
];

#[cfg(all(feature = "tx2", not(feature = "memory-reservation")))]
fn setup_pmu(fdt: &mut FdtMut<impl FdtBuffer>) -> Result<(), DtbError> {
    let mut root = fdt.root_mut();
    let mut children = root.children_mut();
    while let Some(mut pmu) = children.next() {
        if pmu.as_read_only().is_compatible("arm,armv8-pmuv3") {
            // Cluster 1, CPU 0.
            set_property(&mut pmu, "interrupts", [0u32, 0x128, 4])?;
            set_property(&mut pmu, "interrupt-affinity", 4u32)?;
            return Ok(());
        }
    }
    Err(DtbError::Missing("arm,armv8-pmuv3"))
}

#[cfg(not(feature = "pi4"))]
fn disable_node(fdt: &mut FdtMut<impl FdtBuffer>, path: &'static str) -> Result<(), DtbError> {
    let mut node = fdt.find_node_mut(path).ok_or(DtbError::Missing(path))?;
    // Preserve the board templates' historical marker for existing status properties.
    if let Some(mut status) = node.property_mut("status") {
        status.set_value("NILL")?;
    } else {
        node.add_property("status", "disabled")?;
    }
    Ok(())
}

#[cfg(not(feature = "pi4"))]
fn packed_size(input: Fdt<'_>) -> usize {
    // Match the original pre-edit fdt_pack layout. A validated v17 header
    // ends with size_dt_strings and size_dt_struct. totalsize can include
    // substantial trailing padding (QEMU supplies a 1 MiB buffer).
    let block_size = |offset: usize| u32::from_be_bytes(input.data()[offset..offset + 4].try_into().unwrap()) as usize;
    FDT_HEADER_SIZE + (input.memory_reservations().count() + 1) * 16 + block_size(32) + block_size(36)
}

pub(crate) fn prepare_vm0_dtb(input: Fdt<'_>) -> Result<Vec<u8>, DtbError> {
    #[cfg(feature = "pi4")]
    let size = input.data().len();
    #[cfg(not(feature = "pi4"))]
    let size = packed_size(input);

    // SYSTEM_FDT.len() is the space reserved by the ARM64 image layout.
    // The DTB header tracks only the active bytes inside that allocation.
    let reserved = size.next_multiple_of(PAGE_SIZE) + PAGE_SIZE;
    check_vm0_size(reserved, MAX_DTB_SIZE)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(reserved.max(input.data().len()))
        .map_err(BufferError::from)?;
    bytes.extend_from_slice(input.data());

    #[cfg(not(feature = "pi4"))]
    {
        // The bytes are still an exact copy of the validated input Fdt.
        let mut fdt = FdtMut::new_unchecked(&mut bytes);
        if let Some(mut chosen) = fdt.find_node_mut("/chosen") {
            chosen.remove_property("linux,initrd-start");
            chosen.remove_property("linux,initrd-end");
        }

        #[cfg(feature = "tx2")]
        fdt.remove_memory_reservation(0)
            .ok_or(DtbError::Missing("first memory reservation"))?;

        for &path in REMOVE_NODES {
            fdt.find_node_mut(path).ok_or(DtbError::Missing(path))?.remove()?;
        }
        // Removal writes NOPs. Reclaim them and the firmware's padding before
        // growing any properties.
        fdt.compact();

        for &path in DISABLE_NODES {
            disable_node(&mut fdt, path)?;
        }
        #[cfg(all(feature = "tx2", not(feature = "memory-reservation")))]
        setup_pmu(&mut fdt)?;
    }

    check_vm0_size(bytes.len(), reserved)?;
    bytes.resize(reserved, 0);
    bytes.shrink_to_fit();
    Ok(bytes)
}

const GUEST_GIC_PHANDLE: u32 = 0x8001;

pub fn create_fdt(config: &VmConfigEntry) -> Result<Vec<u8>, DtbError> {
    let mut bytes = Vec::new();
    let mut fdt = FdtMut::create(&mut bytes)?;
    let mut root = fdt.root_mut();
    root.add_property("compatible", "linux,dummy-virt")?;
    root.add_property("#address-cells", 2u32)?;
    root.add_property("#size-cells", 2u32)?;
    root.add_property("interrupt-parent", GUEST_GIC_PHANDLE)?;

    let mut psci = root.add_child("psci")?;
    psci.add_property("compatible", "arm,psci-1.0")?;
    psci.add_property("method", "smc")?;
    psci.add_property("interrupts", [1u32, 7, 4])?;

    setup_memory_node(&mut root, config.memory_region())?;
    setup_timer_node(&mut root)?;
    setup_chosen_node(&mut root, &config.cmdline, Some(config.ramdisk_load_ipa()))?;
    create_cpu_node(&mut root, config.cpu_allocated_bitmap().count_ones())?;
    for dev in config.dtb_device_list() {
        if dev.dev_type == DtbDevType::Serial {
            create_serial_node(&mut root, dev)?;
        }
    }
    create_gic_node(&mut root, config.gicd_addr(), config.gicc_addr())?;

    for emu_cfg in config.emulated_device_list() {
        match emu_cfg.emu_type {
            EmuDeviceType::EmuDeviceTVirtioBlk
            | EmuDeviceType::EmuDeviceTVirtioNet
            | EmuDeviceType::EmuDeviceTVirtioConsole => create_virtio_node(&mut root, emu_cfg)?,
            EmuDeviceType::EmuDeviceTShyper => create_shyper_node(&mut root, &emu_cfg.name, emu_cfg)?,
            _ => {}
        }
    }
    Ok(bytes)
}

fn setup_memory_node(root: &mut FdtNodeMut<impl FdtBuffer>, regions: &[VmRegion]) -> Result<(), DtbError> {
    let first = regions.first().ok_or(DtbError::Missing("VM memory region"))?;
    let mut children = root.children_mut();
    while let Some(child) = children.next() {
        if child.property("device_type").is_some_and(|p| p.value() == b"memory\0") {
            child.remove()?;
            break;
        }
    }
    let mut memory = root.add_child(&format!("memory@{:x}", first.ipa_start))?;
    let reg: Vec<u64> = regions
        .iter()
        .flat_map(|r| [r.ipa_start as u64, r.length as u64])
        .collect();
    memory.add_property("device_type", "memory")?;
    memory.add_property("reg", reg)?;
    Ok(())
}

fn setup_timer_node(root: &mut FdtNodeMut<impl FdtBuffer>) -> Result<(), FdtMutError> {
    // Preserve the platform timer's interrupt masks and other properties.
    // TX2 also has a distinct timer@3020000.
    if root
        .children()
        .any(|node| node.name() == "timer" || node.is_compatible("arm,armv8-timer"))
    {
        return Ok(());
    }
    let mut timer = root.add_child("timer")?;
    timer.add_property("compatible", "arm,armv8-timer")?;
    timer.add_property("interrupts", [1u32, 13, 8, 1, 14, 8, 1, 11, 8, 1, 10, 8])?;
    Ok(())
}

fn setup_chosen_node(
    root: &mut FdtNodeMut<impl FdtBuffer>,
    cmdline: &str,
    initrd: Option<usize>,
) -> Result<(), DtbError> {
    let mut chosen = root.find_or_add_child("chosen")?;
    // VM0's board configurations already include the C string terminator.
    set_property(&mut chosen, "bootargs", cmdline.trim_end_matches('\0'))?;
    if let Some(ipa) = initrd {
        chosen.add_property("linux,initrd-start", ipa as u32)?;
        chosen.add_property("linux,initrd-end", (ipa + CPIO_RAMDISK.len()) as u32)?;
    } else {
        #[cfg(feature = "tx2")]
        set_property(&mut chosen, "stdout-path", "/serial@3100000")?;
    }
    Ok(())
}

fn create_cpu_node(root: &mut FdtNodeMut<impl FdtBuffer>, count: u32) -> Result<(), FdtMutError> {
    let mut cpus = root.add_child("cpus")?;
    cpus.add_property("#size-cells", 0u32)?;
    cpus.add_property("#address-cells", 2u32)?;
    for id in 0..count {
        let mut cpu = cpus.add_child(&format!("cpu@{id:x}"))?;
        cpu.add_property("compatible", "arm,cortex-a57")?;
        cpu.add_property("device_type", "cpu")?;
        cpu.add_property("enable-method", "psci")?;
        cpu.add_property("reg", [0, id])?;
    }
    Ok(())
}

fn spi(irq: usize, flags: u32) -> Result<[u32; 3], DtbError> {
    let number = u32::try_from(irq)
        .ok()
        .and_then(|id| id.checked_sub(32))
        .ok_or(DtbError::InvalidIrq(irq))?;
    Ok([0, number, flags])
}

fn create_serial_node(root: &mut FdtNodeMut<impl FdtBuffer>, dev: &VmDtbDevConfig) -> Result<(), DtbError> {
    let address = dev.addr_region.ipa_start;
    let irq = dev.irqs.first().ok_or(DtbError::Missing("serial IRQ"))?;
    let mut serial = root.add_child(&format!("serial@{address:x}"))?;
    serial.add_property("compatible", "ns16550")?;
    serial.add_property("reg", [address as u64, 0x1000])?;
    serial.add_property("reg-shift", 2u32)?;
    serial.add_property("interrupts", spi(*irq, 4)?)?;
    serial.add_property("clock-frequency", 408000000u32)?;
    Ok(())
}

fn set_gic_reg(gic: &mut FdtNodeMut<impl FdtBuffer>, gicd: usize, gicc: usize) -> Result<(), FdtMutError> {
    set_property(gic, "reg", [gicd as u64, 0x1000, gicc as u64, 0x2000])
}

// FdtMut has no rename or reorder operation. Reinsert a leaf with all its
// properties, including any phandle referenced by the rest of the tree.
fn move_leaf(root: &mut FdtNodeMut<impl FdtBuffer>, old_name: &str, name: &str) -> Result<(), DtbError> {
    let Some(node) = root.child_mut(old_name) else {
        return Ok(());
    };
    if node.children().next().is_some() {
        return Err(DtbError::ExpectedLeaf);
    }
    let properties: Vec<_> = node
        .properties()
        .map(|p| (p.name().to_string(), p.value().to_vec()))
        .collect();
    node.remove()?;
    let mut replacement = root.add_child(name)?;
    for (key, value) in properties {
        replacement.add_property(&key, value)?;
    }
    Ok(())
}

fn update_gic_node(
    root: &mut FdtNodeMut<impl FdtBuffer>,
    name: &str,
    gicd: usize,
    gicc: usize,
) -> Result<(), DtbError> {
    let original = ["arm,cortex-a15-gic", "arm,gic-400"]
        .into_iter()
        .find_map(|compatible| root.as_read_only().find_compatible(compatible).next())
        .ok_or(DtbError::Missing("GICv2"))?;

    if original.name() != name {
        let old_name = original.name().to_string();
        move_leaf(root, &old_name, name)?;
    }
    let mut gic = root.child_mut(name).ok_or(DtbError::Missing("GICv2"))?;
    gic.remove_property("interrupts");
    set_gic_reg(&mut gic, gicd, gicc)?;
    Ok(())
}

fn create_gic_node(root: &mut FdtNodeMut<impl FdtBuffer>, gicd: usize, gicc: usize) -> Result<(), FdtMutError> {
    let mut gic = root.add_child(&format!("interrupt-controller@{gicd:x}"))?;
    gic.add_property("phandle", GUEST_GIC_PHANDLE)?;
    set_gic_reg(&mut gic, gicd, gicc)?;
    gic.add_property("compatible", "arm,gic-400")?;
    gic.add_property("#interrupt-cells", 3u32)?;
    gic.add_property("interrupt-controller", ())?;
    Ok(())
}

fn create_virtio_node(root: &mut FdtNodeMut<impl FdtBuffer>, dev: &VmEmulatedDeviceConfig) -> Result<(), DtbError> {
    let mut virtio = root.add_child(&dev.name)?;
    virtio.add_property("dma-coherent", ())?;
    virtio.add_property("compatible", "virtio,mmio")?;
    virtio.add_property("interrupts", spi(dev.irq_id, 1)?)?;
    virtio.add_property("reg", [dev.base_ipa as u64, 0x400])?;
    Ok(())
}

fn create_shyper_node(
    root: &mut FdtNodeMut<impl FdtBuffer>,
    name: &str,
    dev: &VmEmulatedDeviceConfig,
) -> Result<(), DtbError> {
    let mut shyper = root.add_child(name)?;
    shyper.add_property("compatible", "shyper")?;
    shyper.add_property("interrupts", spi(dev.irq_id, 1)?)?;
    if dev.base_ipa != 0 && dev.length != 0 {
        shyper.add_property("reg", [dev.base_ipa as u64, dev.length as u64])?;
    }
    Ok(())
}
