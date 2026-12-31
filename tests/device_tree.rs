extern crate alloc;

#[allow(dead_code)]
#[path = "../src/dtb/device_tree.rs"]
mod device_tree;
#[path = "../src/dtb/mod.rs"]
mod dtb;
#[allow(dead_code)]
#[path = "../src/driver/uart/mod.rs"]
mod uart;
#[allow(dead_code)]
#[path = "../src/util"]
mod util {
    pub mod device_ref;
}

use config::VmConfigEntry;
use device_tree::{create_fdt, prepare_vm0_dtb, read_boot_dtb, setup_fdt_vm0, DtbError};
use dtoolkit::error::{BufferError, FdtErrorKind, FdtMutError};
use dtoolkit::fdt::Fdt;
use dtoolkit::fdt_mut::FdtMut;
use dtoolkit::memreserve::MemoryReservation;
use dtoolkit::{FromPropertyValue, Node, Property, Tree};

mod arch {
    pub const PAGE_SIZE: usize = 4096;
    pub struct Arch;
    pub trait ArchTrait {
        fn mem_translate(va: usize) -> Option<usize>;
    }
    impl ArchTrait for Arch {
        fn mem_translate(va: usize) -> Option<usize> {
            Some(va)
        }
    }
    // Host tests use the input allocation's address directly.
    pub const PLATFORM_PHYSICAL_LIMIT_GB: usize = usize::MAX >> 30;
    pub trait Address {
        fn pa2hva(self) -> usize;
    }
    impl Address for usize {
        fn pa2hva(self) -> usize {
            self
        }
    }
}

mod board {
    pub trait PlatOperation {
        const UART_FALLBACK_BASE: usize = 0x9000000;
        const UART_ALIAS: Option<&'static str> = None;
        fn device_regions() -> &'static [core::ops::Range<usize>] {
            &[0..0x40000000, 0xfc000000..0x1_00000000]
        }
        const GICD_BASE: usize;
        const GICC_BASE: usize;
    }
    pub struct Platform;
    impl PlatOperation for Platform {
        const GICD_BASE: usize = 0x8000000;
        const GICC_BASE: usize = 0x8010000;
    }
}

mod vmm {
    pub static CPIO_RAMDISK: &[u8] = b"initrd";
}

mod device {
    #[allow(dead_code)]
    #[derive(Clone, Copy, Debug)]
    pub enum EmuDeviceType {
        EmuDeviceTConsole,
        EmuDeviceTGicd,
        EmuDeviceTVirtioBlk,
        EmuDeviceTVirtioNet,
        EmuDeviceTVirtioConsole,
        EmuDeviceTShyper,
        EmuDeviceTIOMMU,
        VirtioBalloon,
    }
}

// Only the VM configuration fields and accessors consumed by device_tree.rs.
mod config {
    use super::device::EmuDeviceType::{self, *};

    pub struct VmRegion {
        pub ipa_start: usize,
        pub length: usize,
    }
    const fn region(ipa_start: usize, length: usize) -> VmRegion {
        VmRegion { ipa_start, length }
    }
    #[derive(PartialEq)]
    pub enum DtbDevType {
        Serial,
    }
    pub struct VmDtbDevConfig {
        pub dev_type: DtbDevType,
        pub addr_region: VmRegion,
        pub irqs: [usize; 1],
    }
    pub struct VmEmulatedDeviceConfig {
        pub emu_type: EmuDeviceType,
        pub name: String,
        pub base_ipa: usize,
        pub length: usize,
        pub irq_id: usize,
    }
    pub struct VmConfigEntry {
        pub cmdline: String,
        pub devices: [VmEmulatedDeviceConfig; 3],
    }
    impl VmConfigEntry {
        pub fn new(cmdline: &str) -> Self {
            let device = |emu_type, name: &str, base_ipa, length, irq_id| VmEmulatedDeviceConfig {
                emu_type,
                name: name.into(),
                base_ipa,
                length,
                irq_id,
            };
            Self {
                cmdline: cmdline.into(),
                devices: [
                    device(EmuDeviceTGicd, "vgicd", 0x8000000, 0x1000, 0),
                    device(EmuDeviceTVirtioNet, "virtio-nic0", 0xa001000, 0x1000, 49),
                    device(EmuDeviceTShyper, "shyper", 0, 0, 64),
                ],
            }
        }

        pub fn memory_region(&self) -> &[VmRegion] {
            const RAM: &[VmRegion] = &[region(0x50000000, 0x80000000), region(0x1_00000000, 0x200000)];
            RAM
        }
        pub fn dtb_device_list(&self) -> &[VmDtbDevConfig] {
            const SERIAL: &[VmDtbDevConfig] = &[VmDtbDevConfig {
                dev_type: DtbDevType::Serial,
                addr_region: region(0x3100000, 0x1000),
                irqs: [146],
            }];
            SERIAL
        }
        pub fn emulated_device_list(&self) -> &[VmEmulatedDeviceConfig] {
            &self.devices
        }
        pub fn cpu_allocated_bitmap(&self) -> usize {
            0b1010
        }
        pub fn ramdisk_load_ipa(&self) -> usize {
            0x58000000
        }
        pub fn gicd_addr(&self) -> usize {
            0x3881000
        }
        pub fn gicc_addr(&self) -> usize {
            0x3882000
        }
    }
}

fn value<'a, T: FromPropertyValue<'a>>(tree: Fdt<'a>, path: &str, key: &str) -> T {
    tree.find_node(path).unwrap().property(key).unwrap().value_as().unwrap()
}

fn check_common(tree: Fdt<'_>, gic: &str, service: &str) {
    assert_eq!(value::<&str>(tree, "/chosen", "bootargs"), "console=ttyAMA0");
    assert_eq!(
        value::<[u64; 4]>(tree, "/memory@50000000", "reg"),
        [0x50000000, 0x80000000, 0x1_00000000, 0x200000]
    );
    assert_eq!(
        value::<u32>(tree, "/", "interrupt-parent"),
        value::<u32>(tree, gic, "phandle")
    );
    assert_eq!(value::<[u64; 2]>(tree, "/virtio-nic0", "reg"), [0xa001000, 0x400]);
    value::<()>(tree, "/virtio-nic0", "dma-coherent");
    assert_eq!(value::<[u32; 3]>(tree, "/virtio-nic0", "interrupts"), [0, 17, 1]);
    assert_eq!(value::<&str>(tree, service, "compatible"), "shyper");
    assert_eq!(value::<[u32; 3]>(tree, service, "interrupts"), [0, 32, 1]);
    assert!(tree.find_node(service).unwrap().property("reg").is_none());
}

#[test]
fn creates_guest_tree_with_logical_cpu_ids_and_initrd() {
    let bytes = create_fdt(&VmConfigEntry::new("console=ttyAMA0")).unwrap();
    let tree = Fdt::new(&bytes).unwrap();
    let gic = "/interrupt-controller@3881000";
    check_common(tree, gic, "/shyper");
    assert_eq!(
        value::<[u64; 4]>(tree, gic, "reg"),
        [0x3881000, 0x1000, 0x3882000, 0x2000]
    );
    assert_eq!(value::<&str>(tree, "/psci", "method"), "smc");
    assert_eq!(value::<&str>(tree, "/timer", "compatible"), "arm,armv8-timer");
    assert_eq!(
        value::<[u32; 12]>(tree, "/timer", "interrupts"),
        [1, 13, 8, 1, 14, 8, 1, 11, 8, 1, 10, 8]
    );
    assert_eq!(tree.find_node("/cpus").unwrap().children().count(), 2);
    assert_eq!(value::<u64>(tree, "/cpus/cpu@1", "reg"), 1);
    assert_eq!(value::<[u32; 3]>(tree, "/serial@3100000", "interrupts"), [0, 114, 4]);
    assert_eq!(value::<u32>(tree, "/chosen", "linux,initrd-start"), 0x58000000);
    assert_eq!(value::<u32>(tree, "/chosen", "linux,initrd-end"), 0x58000006);
}

fn qemu_input() -> Result<Vec<u8>, FdtMutError> {
    let mut bytes = Vec::new();
    let mut fdt = FdtMut::create(&mut bytes)?;
    fdt.add_memory_reservation(MemoryReservation::new(0x50001000, 4096).unwrap())?;
    let mut root = fdt.root_mut();
    root.add_property("interrupt-parent", 0x8005u32)?;
    root.add_child("platform@c000000")?;
    root.add_child("pmu")?.add_property("compatible", "arm,armv8-pmuv3")?;
    root.add_child("timer")?.add_property("always-on", ())?;
    let mut chosen = root.add_child("chosen")?;
    chosen.add_property("linux,initrd-start", 1u32)?;
    chosen.add_property("linux,initrd-end", 2u32)?;
    let mut gic = root.add_child("intc@8000000")?;
    gic.add_property("compatible", "arm,cortex-a15-gic")?;
    gic.add_property("phandle", 0x8005u32)?;
    gic.add_property("interrupts", [1u32, 9, 4])?;
    gic.add_property("interrupt-controller", ())?;
    gic.add_property("#interrupt-cells", 3u32)?;
    gic.add_child("v2m@8020000")?;
    for name in [
        "memory@40000000",
        "fw-cfg@9020000",
        "gpio-keys",
        "pl061@9030000",
        "pcie@10000000",
        "pl031@9010000",
        "flash@0",
    ] {
        root.add_child(name)?;
    }
    for slot in 0..32u32 {
        let addr = 0xa000000 + u64::from(slot) * 0x200;
        let mut node = root.add_child(&format!("virtio_mmio@{addr:x}"))?;
        node.add_property("compatible", "virtio,mmio")?;
        node.add_property("reg", [addr, 0x200])?;
        node.add_property("interrupts", [0, 16 + slot, 1])?;
    }
    Ok(bytes)
}

fn qemu_template() -> Result<Vec<u8>, DtbError> {
    prepare_vm0_dtb(Fdt::new(&qemu_input()?)?)
}

fn boot_input(input: &[u8]) -> Result<Fdt<'_>, DtbError> {
    let addr = input.as_ptr() as usize;
    // SAFETY: The test mapping is the original, immutable allocation.
    unsafe { read_boot_dtb(addr..addr + input.len(), 0..0) }
}

#[test]
fn boot_dtb_checks_ram_and_image_boundaries_before_borrowing() {
    let input = qemu_input().unwrap();
    let start = input.as_ptr() as usize;
    let end = start + input.len();
    assert!(matches!(boot_input(&input[..7]), Err(DtbError::InvalidBootAddress(_))));
    assert!(matches!(boot_input(&input[1..]), Err(DtbError::InvalidBootAddress(_))));
    assert!(matches!(boot_input(&input[..input.len() - 1]), Err(DtbError::Parse(_))));

    // SAFETY: The simulated EL2 image can only reduce the readable range.
    let read = |image| unsafe { read_boot_dtb(start..end, image) };
    assert!(matches!(read(start..end), Err(DtbError::InvalidBootAddress(_))));
    assert!(matches!(read(end - 8..end), Err(DtbError::Parse(_))));
    assert!(read(end..end + 8).is_ok());
}

#[test]
fn boot_dtb_validates_magic_size_and_structure() {
    let input = qemu_input().unwrap();
    let structure = u32::from_be_bytes(input[8..12].try_into().unwrap()) as usize;
    for (offset, value, expected) in [
        (0, 0, FdtErrorKind::InvalidMagic),
        (4, u32::MAX, FdtErrorKind::InvalidLength),
        (structure, 0, FdtErrorKind::BadToken(0)),
    ] {
        let mut corrupt = input.clone();
        corrupt[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
        assert!(matches!(boot_input(&corrupt), Err(DtbError::Parse(e)) if e.kind == expected));
    }
}

#[test]
fn firmware_padding_does_not_change_the_boot_layout() {
    let mut input = qemu_input().unwrap();
    let expected = input.len().next_multiple_of(arch::PAGE_SIZE) + arch::PAGE_SIZE;
    let unpadded = prepare_vm0_dtb(Fdt::new(&input).unwrap()).unwrap();
    let padded_size = 1u32 << 20;
    input.resize(padded_size as usize, 0);
    input[4..8].copy_from_slice(&padded_size.to_be_bytes());
    let template = prepare_vm0_dtb(Fdt::new(&input).unwrap()).unwrap();
    assert_eq!(template.len(), expected);
    assert_eq!(template, unpadded);
}

#[test]
fn rejects_invalid_or_truncated_vm0_dtb() {
    let config = VmConfigEntry::new("console=ttyAMA0");
    let mut input = qemu_input().unwrap();
    let mut truncated = input[..input.len() - 1].to_vec();
    assert!(matches!(
        setup_fdt_vm0(&config, &mut truncated),
        Err(DtbError::Parse(_))
    ));
    input[0] = 0;
    assert!(matches!(setup_fdt_vm0(&config, &mut input), Err(DtbError::Parse(_))));
}

#[test]
fn vm0_reuses_template_without_accumulating_edits() {
    let input = qemu_input().unwrap();
    let original = input.clone();
    let template = prepare_vm0_dtb(boot_input(&input).unwrap()).unwrap();
    let config = VmConfigEntry::new("console=ttyAMA0\0");
    let mut bytes = template.clone();
    setup_fdt_vm0(&config, &mut bytes).unwrap();
    let tree = Fdt::new(&bytes).unwrap();
    assert!(bytes.len() < template.len());
    assert!(Fdt::new(&bytes[..bytes.len() - 1]).is_err());
    assert!(tree.find_node("/memory@40000000").is_none());
    assert_eq!(value::<&str>(tree, "/platform@c000000", "status"), "disabled");
    let pmu = tree.find_node("/pmu").unwrap();
    let status = pmu.property("status").map(|p| p.value_as::<&str>().unwrap());
    assert_eq!(status, cfg!(feature = "memory-reservation").then_some("disabled"));
    check_common(tree, "/vgicd", "/vm_service");
    assert_eq!(value::<u32>(tree, "/vgicd", "phandle"), 0x8005);
    assert_eq!(
        value::<[u64; 4]>(tree, "/vgicd", "reg"),
        [0x8000000, 0x1000, 0x8010000, 0x2000]
    );
    assert!(tree.find_node("/vgicd").unwrap().property("interrupts").is_none());
    assert!(tree.find_node("/intc@8000000").is_none());
    assert!(tree.find_node("/timer").unwrap().property("always-on").is_some());
    assert_eq!(tree.memory_reservations().next().unwrap().address(), 0x50001000);
    for key in ["linux,initrd-start", "linux,initrd-end"] {
        assert!(tree.find_node("/chosen").unwrap().property(key).is_none());
    }
    // The order also controls the guest's NIC and virtio device numbering.
    let names = tree.root().children().map(Node::name);
    let devices: Vec<_> = names.filter(|s| s.starts_with("virtio")).collect();
    assert_eq!(devices, ["virtio-nic0", "virtio_mmio@a003000", "virtio_mmio@a003200"]);
    assert_eq!(
        value::<[u32; 3]>(tree, "/virtio_mmio@a003200", "interrupts"),
        [0, 41, 1]
    );
    let mut second = template.clone();
    setup_fdt_vm0(&config, &mut second).unwrap();
    assert_eq!(second, bytes);
    assert_eq!(input, original);
}

#[test]
fn vm0_preserves_devices_already_in_the_template() -> Result<(), DtbError> {
    let mut input = qemu_input()?;
    let mut fdt = FdtMut::new(&mut input)?;
    let mut root = fdt.root_mut();
    let mut service = root.add_child("vm_service")?;
    service.add_property("compatible", "shyper")?;
    service.add_property("interrupts", [0u32, 0x100, 1])?;
    let mut nic = root.add_child("virtio-nic0")?;
    nic.add_property("compatible", "virtio,mmio")?;
    nic.add_property("reg", [0xa001000u64, 0x1000])?;

    let mut bytes = prepare_vm0_dtb(fdt.as_read_only())?;
    setup_fdt_vm0(&VmConfigEntry::new("console=ttyAMA0"), &mut bytes)?;
    let tree = Fdt::new(&bytes)?;
    assert_eq!(value::<[u32; 3]>(tree, "/vm_service", "interrupts"), [0, 0x100, 1]);
    assert_eq!(value::<[u64; 2]>(tree, "/virtio-nic0", "reg"), [0xa001000, 0x1000]);
    Ok(())
}

#[test]
fn vm0_rejects_bootargs_larger_than_the_reserved_buffer() {
    let mut bytes = qemu_template().unwrap();
    let reserved = bytes.len();
    // Extra heap capacity must not extend the guest's boot layout.
    bytes.reserve(reserved);
    let config = VmConfigEntry::new(&"a".repeat(reserved));
    assert!(matches!(
        setup_fdt_vm0(&config, &mut bytes),
        Err(DtbError::Edit(FdtMutError::Resize(BufferError::OutOfSpace { requested, capacity })))
            if capacity == reserved && requested > reserved
    ));
}

#[test]
fn guest_service_includes_configured_mmio_range() {
    let mut config = VmConfigEntry::new("");
    config.devices[2].base_ipa = 0xa002000;
    config.devices[2].length = 0x1000;
    let bytes = create_fdt(&config).unwrap();
    let tree = Fdt::new(&bytes).unwrap();
    assert_eq!(value::<[u64; 2]>(tree, "/shyper", "reg"), [0xa002000, 0x1000]);
}

#[test]
fn el2_uses_the_assigned_port_and_its_compatible_list() -> Result<(), FdtMutError> {
    let mut bytes = Vec::new();
    let mut tree = FdtMut::create(&mut bytes)?;
    let mut root = tree.root_mut();
    root.add_property("#size-cells", 2u32)?;
    root.add_child("chosen")?
        .add_property("stdout-path", "/serial@9000000:115200n8")?;
    root.add_child("aliases")?.add_property("serial2", "/console@c280000")?;
    let mut guest = root.add_child("serial@9000000")?;
    guest.add_property("reg", [0x9000000u64, 0x1000])?;
    guest.add_property("compatible", "vendor,uart\0arm,pl011")?;
    let mut el2 = root.add_child("console@c280000")?;
    el2.add_property("reg", [0xc280000u64, 0x40])?;
    el2.add_property("compatible", "nvidia,tegra186-hsuart")?;
    el2.add_property("reg-shift", 2u32)?;

    let input = tree.as_read_only();
    let (driver, base) = uart::detect(input, None).unwrap();
    assert_eq!((driver.name, base), ("PL011", Some(0x9000000)));
    let (driver, base) = uart::detect(input, Some("serial2")).unwrap();
    assert_eq!((driver.name, base), ("NS16550", Some(0xc280000)));
    assert_eq!(uart::detect(input, Some("missing")).unwrap().1, None);

    // The first matching compatible wins even though PL011 is registered first.
    let mut port = tree.find_node_mut("/serial@9000000").unwrap();
    port.property_mut("compatible")
        .unwrap()
        .set_value("ns16550a\0arm,pl011")?;
    assert!(matches!(
        uart::detect(tree.as_read_only(), None),
        Err("unsupported NS16550 register layout")
    ));
    tree.find_node_mut("/serial@9000000")
        .unwrap()
        .add_property("reg-shift", 2u32)?;
    assert_eq!(uart::detect(tree.as_read_only(), None).unwrap().0.name, "NS16550");
    Ok(())
}

#[test]
fn uart_uses_reg_and_only_falls_back_when_missing() -> Result<(), FdtMutError> {
    let mut bytes = Vec::new();
    let mut tree = FdtMut::create(&mut bytes)?;
    let mut root = tree.root_mut();
    root.add_child("chosen")?
        .add_property("stdout-path", "serial1:115200n8")?;
    root.add_child("aliases")?.add_property("serial1", "/console")?;
    root.add_child("console")?.add_property("compatible", "arm,pl011")?;
    assert_eq!(uart::detect(tree.as_read_only(), None).unwrap().1, None);

    let mut port = tree.find_node_mut("/console").unwrap();
    port.add_property("reg", [0u32, 0x9040000, 0x1000])?;
    assert_eq!(uart::detect(tree.as_read_only(), None).unwrap().1, Some(0x9040000));
    let mut port = tree.find_node_mut("/console").unwrap();
    port.property_mut("reg")
        .unwrap()
        .set_value([0u32, 0x40000000, 0x1000])?;
    assert!(uart::detect(tree.as_read_only(), None).is_err());
    Ok(())
}

#[test]
fn pi4_serial0_uses_the_translated_soc_address() {
    for path in ["image/pi4.dtb", "image/pi4_0.dtb", "image/pi4_fin.dtb"] {
        let bytes = std::fs::read(path).unwrap();
        let input = Fdt::new(&bytes).unwrap();
        let (driver, base) = uart::detect(input, Some("serial0")).unwrap();
        assert_eq!((driver.name, base), ("PL011", Some(0xfe201400)));
    }
}
