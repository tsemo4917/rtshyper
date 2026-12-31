use dtoolkit::fdt::{Fdt, FdtNode};
use dtoolkit::standard::{NodeStandard, TreeStandard};
use dtoolkit::Tree;

use crate::arch::{Arch, ArchTrait};
use crate::board::{PlatOperation, Platform};
use crate::util::device_ref::DeviceRef;

#[cfg(any(feature = "ns16550", test))]
mod ns16550;
#[cfg(any(feature = "pl011", test))]
mod pl011;

// Use the board's console for diagnostics before DTB selection completes.
#[cfg(feature = "tx2")]
use ns16550 as fallback_uart;
#[cfg(not(feature = "tx2"))]
use pl011 as fallback_uart;

pub(super) struct UartDriver {
    pub(super) name: &'static str,
    compatible: &'static [&'static str],
    mmio_size: usize,
    validate: fn(FdtNode<'_>) -> Result<(), &'static str>,
    start: fn(usize) -> Console,
}

static DRIVERS: &[UartDriver] = &[
    #[cfg(any(feature = "pl011", test))]
    pl011::DRIVER,
    #[cfg(any(feature = "ns16550", test))]
    ns16550::DRIVER,
];

struct Console {
    base: usize,
    send: fn(usize, u8),
}

trait UartOperation: Sized + 'static {
    fn init(&self);
    fn send(&self, byte: u8);

    fn port(base: usize) -> DeviceRef<'static, Self> {
        // SAFETY: Only the checked, identity-mapped DTB port or the board's
        // statically mapped diagnostic port is installed in CONSOLE.
        unsafe { DeviceRef::new(base as *const Self) }
    }

    fn start(base: usize) -> Console {
        Self::port(base).init();
        Console {
            base,
            send: |addr, byte| Self::port(addr).send(byte),
        }
    }
}

static CONSOLE: spin::Once<Console> = spin::Once::new();

pub fn putc(byte: u8) {
    let console = CONSOLE.call_once(|| (fallback_uart::DRIVER.start)(Platform::UART_FALLBACK_BASE));
    if byte == b'\n' {
        (console.send)(console.base, b'\r');
    }
    (console.send)(console.base, byte);
}

// Walk from the UART's parent bus to the root. Empty ranges mean identity mapping.
fn physical_address(input: Fdt<'_>, mut path: &str, mut addr: u64, size: u64) -> Result<usize, &'static str> {
    while let Some((parent, _)) = path.rsplit_once('/') {
        if parent.is_empty() {
            break;
        }
        path = parent;
        let bus = input.find_node(parent).ok_or("missing UART bus")?;
        let mut ranges = bus
            .ranges()
            .map_err(|_| "invalid UART ranges")?
            .ok_or("missing UART ranges")?
            .peekable();
        if ranges.peek().is_none() {
            continue;
        }
        addr = ranges
            .find_map(|range| {
                let offset = addr.checked_sub(range.child_bus_address::<u64>().ok()?)?;
                if offset.checked_add(size)? > range.length::<u64>().ok()? {
                    return None;
                }
                range.parent_bus_address::<u64>().ok()?.checked_add(offset)
            })
            .ok_or("UART outside bus ranges")?;
    }
    usize::try_from(addr).map_err(|_| "UART address overflow")
}

pub(super) fn detect(
    input: Fdt<'_>,
    alias: Option<&str>,
) -> Result<(&'static UartDriver, Option<usize>), &'static str> {
    let port = match alias {
        Some(port) => Some(port),
        None => input
            .chosen()
            .map_or(Ok(None), |chosen| chosen.stdout_path())
            .map_err(|_| "invalid stdout-path")?,
    };
    let path = match port.and_then(|p| p.split(':').next()) {
        Some(path) if path.starts_with('/') => Some(path),
        Some(alias) => input.resolve_alias(alias),
        None => None,
    };
    let Some((path, node)) = path.and_then(|p| input.find_node(p).map(|node| (p, node))) else {
        return Ok((&fallback_uart::DRIVER, None));
    };

    // DT lists the most specific compatible first. Do not touch MMIO while probing.
    let driver = node
        .compatible()
        .ok_or("missing UART compatible")?
        .find_map(|compatible| DRIVERS.iter().find(|d| d.compatible.contains(&compatible)))
        .ok_or("no enabled UART driver matches compatible")?;
    (driver.validate)(node)?;
    let Some(mut regs) = node.reg().map_err(|_| "invalid UART reg")? else {
        return Ok((driver, None));
    };
    let reg = regs.next().ok_or("empty UART reg")?;
    let addr = reg.address::<u64>().map_err(|_| "invalid UART address")?;
    let size = reg.size::<u64>().map_err(|_| "invalid UART size")?;
    if size < driver.mmio_size as u64 {
        return Err("UART reg too small");
    }
    let base = physical_address(input, path, addr, size)?;
    let last = base.checked_add(driver.mmio_size - 1).ok_or("UART address overflow")?;
    if base == 0
        || base % 4 != 0
        || !Platform::device_regions()
            .iter()
            .any(|r| r.contains(&base) && r.contains(&last))
        || Arch::mem_translate(base) != Some(base)
        || Arch::mem_translate(last) != Some(last)
    {
        return Err("invalid or unmapped UART address");
    }
    Ok((driver, Some(base)))
}

pub(super) fn init(input: Fdt<'_>) {
    let (driver, address) = detect(input, Platform::UART_ALIAS).unwrap_or_else(|err| panic!("EL2 UART: {err}"));
    let base = address.unwrap_or(Platform::UART_FALLBACK_BASE);
    CONSOLE.call_once(|| (driver.start)(base));
    let source = if address.is_some() { "DTB" } else { "board fallback" };
    println!("EL2 UART: {} at {base:#x} ({source})", driver.name);
}
