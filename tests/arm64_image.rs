#[path = "../src/config/arm64_image.rs"]
mod arm64_image;
#[path = "../src/dtb/mod.rs"]
mod dtb;

use arm64_image::Arm64Image;

const RAM: core::ops::Range<usize> = 0x5000_0000..0xd000_0000;
const BASE: usize = 0x8000_0000;

fn header(offset: u64, size: u64) -> [u8; 64] {
    let mut bytes = [0; 64];
    bytes[8..16].copy_from_slice(&offset.to_le_bytes());
    bytes[16..24].copy_from_slice(&size.to_le_bytes());
    bytes[24] = 0xa; // Little endian, 4 KiB pages, arbitrary aligned base.
    bytes[56..60].copy_from_slice(b"ARM\x64");
    bytes
}

#[test]
fn shipped_linux_images_use_the_first_aligned_ram_base() {
    for (name, ram, entry) in [
        ("Image_vanilla", RAM, 0x5008_0000),
        ("L4T", 0xa000_0000..0x1_0000_0000, 0xa008_0000),
        ("Image_pi4_5.4.83_tlb", 0x20_0000..0x3e00_0000, 0x28_0000),
    ] {
        let bytes = std::fs::read(format!("image/{name}")).unwrap();
        let image = Arm64Image::parse(&bytes).unwrap();
        let dtb = ram.start;
        let layout = image.layout(ram, None, None, 0x8000).unwrap();
        assert_eq!(layout.kernel.start, entry, "{name}");
        assert!(layout.kernel.len() >= bytes.len());
        assert_eq!(layout.dtb, dtb..dtb + 0x8000);
    }
}

#[test]
fn parses_borrowed_images_at_any_byte_alignment() {
    let mut buffer = [0; 72];
    for start in 0..8 {
        buffer[start..start + 64].copy_from_slice(&header(0x12000, 64));
        let image = Arm64Image::parse(&buffer[start..]).unwrap();
        assert_eq!(image.text_offset, 0x12000);
        assert_eq!(image.image_size, buffer.len() - start);
    }
}

#[test]
fn dtb_only_moves_the_kernel_when_the_gap_is_too_small() {
    for (offset, expected) in [(0, 0x5020_0000), (0x1000, 0x5020_1000), (0x8000, 0x5000_8000)] {
        let image = Arm64Image::parse(&header(offset, 0x180_0000)).unwrap();
        let layout = image.layout(RAM, None, None, 0x8000).unwrap();
        assert_eq!(layout.kernel, expected..expected + 0x180_0000);
        assert_eq!(layout.dtb.start, RAM.start);
    }
}

#[test]
fn automatic_layout_rounds_up_unaligned_ram_start() {
    let image = Arm64Image::parse(&header(0x80000, 0x1000)).unwrap();
    let layout = image.layout(0x5000_1000..RAM.end, None, None, 0x1000).unwrap();
    assert_eq!(layout.dtb.start, 0x5020_0000);
    assert_eq!(layout.kernel.start, 0x5028_0000);
}

#[test]
fn restricted_placement_uses_first_aligned_ram_base() {
    let mut bytes = header(0, 0x1000);
    bytes[24] &= !8;
    let image = Arm64Image::parse(&bytes).unwrap();
    let layout = image
        .layout(0x5000_1000..RAM.end, Some(BASE), Some(BASE), 0x1000)
        .unwrap();
    assert_eq!(layout.kernel.start, 0x5020_0000);
    assert_eq!(layout.dtb.start, BASE);
}

#[test]
fn legacy_zero_size_ignores_the_offset_byte_order() {
    let mut bytes = header(0x80000_u64.swap_bytes(), 0);
    bytes[24] = 0;
    let image = Arm64Image::parse(&bytes).unwrap();
    assert_eq!(image.text_offset, 0x80000);
    assert_eq!(image.image_size, 64);
    let layout = image.layout(RAM, None, None, 0x8000).unwrap();
    assert_eq!(layout.dtb.start, RAM.start);
    assert_eq!(layout.kernel.start, RAM.start + 0x80000);
}

#[test]
fn rejects_truncated_non_linux_and_unsupported_images() {
    let mut bytes = header(0, 0x1000);
    assert!(Arm64Image::parse(&bytes[..63]).is_err());
    assert!(Arm64Image::parse(&[0; 64]).is_err());
    assert!(Arm64Image::parse(&header(1, 0x1000)).is_err());
    bytes[24] |= 1;
    assert!(Arm64Image::parse(&bytes).is_err());
}

#[test]
fn checks_full_memory_footprint_and_copy_length() {
    let image = Arm64Image::parse(&header(0, 0x2000)).unwrap();
    assert!(image.layout(RAM, Some(BASE), Some(BASE + 0x1000), 8).is_err());
    assert!(image.layout(RAM, Some(BASE), Some(BASE + 0x2000), 8).is_ok());
    let entry = RAM.start + 0x20_0000;
    assert!(image.layout(RAM.start..entry + 0x1fff, None, None, 8).is_err());
    assert!(image.layout(RAM.start..entry + 0x2000, None, None, 8).is_ok());

    let mut bytes = header(0, 64).to_vec();
    bytes.push(0);
    let image = Arm64Image::parse(&bytes).unwrap();
    assert!(image.layout(RAM.start..entry + 64, None, None, 8).is_err());
}

#[test]
fn rejects_invalid_addresses_and_overflow() {
    let image = Arm64Image::parse(&header(0, 0x1000)).unwrap();
    assert!(image.layout(usize::MAX - 7..usize::MAX, None, None, 8).is_err());
    assert!(image.layout(RAM, Some(BASE + 4), None, 8).is_err());
    assert!(image.layout(RAM, Some(RAM.start - 0x20_0000), None, 8).is_err());
    assert!(image.layout(RAM, None, Some(BASE + 1), 8).is_err());
    assert!(image.layout(RAM, None, None, 0).is_err());
    assert!(image.layout(RAM, None, None, 0x20_0001).is_err());
    assert!(image.layout(RAM, None, Some(RAM.end - 8), 16).is_err());
    assert!(image.layout(RAM, None, Some(usize::MAX - 7), 8).is_err());
    for bytes in [header(u64::MAX - 3, 0x1000), header(0, u64::MAX)] {
        assert!(Arm64Image::parse(&bytes).unwrap().layout(RAM, None, None, 8).is_err());
    }
}
