use tock_registers::interfaces::*;
use tock_registers::register_structs;
use tock_registers::registers::*;

use super::{UartDriver, UartOperation};

pub(super) const DRIVER: UartDriver = UartDriver {
    name: "PL011",
    compatible: &["arm,pl011", "brcm,bcm2835-pl011"],
    mmio_size: size_of::<Pl011Mmio>(),
    validate: |_| Ok(()),
    start: Pl011Mmio::start,
};

const UART_FR_RXFF: u32 = 1 << 4;
const UART_FR_TXFF: u32 = 1 << 5;

register_structs! {
  #[allow(non_snake_case)]
  pub Pl011Mmio {
    (0x000 => pub Data: ReadWrite<u32>),
    (0x004 => pub RecvStatusErrClr: ReadWrite<u32>),
    (0x008 => _reserved_1),
    (0x018 => pub Flag: ReadOnly<u32>),
    (0x01c => _reserved_2),
    (0x020 => pub IrDALowPower: ReadWrite<u32>),
    (0x024 => pub IntBaudRate: ReadWrite<u32>),
    (0x028 => pub FracBaudRate: ReadWrite<u32>),
    (0x02c => pub LineControl: ReadWrite<u32>),
    (0x030 => pub Control: ReadWrite<u32>),
    (0x034 => pub IntFIFOLevel: ReadWrite<u32>),
    (0x038 => pub IntMaskSetClr: ReadWrite<u32>),
    (0x03c => pub RawIntStatus: ReadOnly<u32>),
    (0x040 => pub MaskedIntStatus: ReadOnly<u32>),
    (0x044 => pub IntClear: WriteOnly<u32>),
    (0x048 => pub DmaControl: ReadWrite<u32>),
    (0x04c => @END),
  }
}

impl UartOperation for Pl011Mmio {
    #[inline]
    fn init(&self) {}

    #[inline]
    fn send(&self, byte: u8) {
        while self.Flag.get() & UART_FR_TXFF != 0 {
            core::hint::spin_loop();
        }
        self.Data.set(byte as u32);
    }
}
