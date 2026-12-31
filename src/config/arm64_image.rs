//! Direct boot of an uncompressed Linux Image. All addresses are guest IPAs.
//! https://docs.kernel.org/arch/arm64/booting.html

use core::ops::Range;

use crate::dtb::{DTB_ALIGNMENT, MAX_DTB_SIZE};

const HEADER_SIZE: usize = 64;
const IMAGE_ALIGNMENT: usize = 2 << 20;
const LEGACY_OFFSET: usize = 0x80000;
const BIG_ENDIAN: u64 = 1;
const ANY_PLACEMENT: u64 = 1 << 3;

#[repr(C)]
struct Arm64ImageHeader {
    code0: u32,
    code1: u32,
    text_offset: u64,
    image_size: u64,
    flags: u64,
    reserved: [u64; 3],
    magic: [u8; 4],
    res5: u32,
}

static_assertions::const_assert_eq!(size_of::<Arm64ImageHeader>(), HEADER_SIZE);

#[derive(Debug)]
pub struct Arm64Image {
    pub text_offset: usize,
    pub image_size: usize,
    any_placement: bool,
}

#[derive(Debug)]
pub struct BootLayout {
    pub kernel: Range<usize>,
    pub dtb: Range<usize>,
}

impl Arm64Image {
    pub fn parse(image: &[u8]) -> Result<Self, &'static str> {
        let bytes = image.get(..HEADER_SIZE).ok_or("truncated ARM64 Image header")?;
        // SAFETY: The slice covers the whole header and all fields accept every bit pattern.
        let header = unsafe { bytes.as_ptr().cast::<Arm64ImageHeader>().read_unaligned() };
        if header.magic != *b"ARM\x64" {
            return Err("expected an uncompressed ARM64 Linux Image");
        }
        let size = usize::try_from(u64::from_le(header.image_size)).map_err(|_| "Image size overflow")?;
        let flags = u64::from_le(header.flags);
        if flags & BIG_ENDIAN != 0 {
            return Err("big-endian Linux Image is unsupported");
        }
        // Before v3.17 the offset's byte order was unspecified and image_size was zero.
        let text_offset = if size == 0 {
            LEGACY_OFFSET
        } else {
            usize::try_from(u64::from_le(header.text_offset)).map_err(|_| "Image offset overflow")?
        };
        if text_offset % 4 != 0 {
            return Err("unaligned ARM64 entry point");
        }
        Ok(Self {
            text_offset,
            // Reserve both the bytes we copy and the kernel's in-memory footprint.
            image_size: size.max(image.len()),
            any_placement: flags & ANY_PLACEMENT != 0,
        })
    }

    pub fn layout(
        &self,
        ram: Range<usize>,
        preferred_base: Option<usize>,
        fixed_dtb: Option<usize>,
        dtb_size: usize,
    ) -> Result<BootLayout, &'static str> {
        let align_up = |addr: usize| {
            addr.checked_next_multiple_of(IMAGE_ALIGNMENT)
                .ok_or("Image base overflow")
        };
        let base = match preferred_base {
            Some(base) if self.any_placement => base,
            _ => align_up(ram.start)?,
        };
        if base % IMAGE_ALIGNMENT != 0 || !ram.contains(&base) {
            return Err("invalid ARM64 Image base");
        }

        // Keep the DTB near the selected base for older kernels (pre-v4.2).
        let dtb_ipa = fixed_dtb.unwrap_or(base);
        if dtb_ipa % DTB_ALIGNMENT != 0 || !(1..=MAX_DTB_SIZE).contains(&dtb_size) {
            return Err("invalid ARM64 DTB alignment or size");
        }
        let dtb = dtb_ipa..dtb_ipa.checked_add(dtb_size).ok_or("DTB end overflow")?;
        if dtb.start < ram.start || dtb.end > ram.end {
            return Err("DTB outside guest RAM");
        }
        // If the DTB does not fit in the gap before the entry, try the next aligned base.
        let entry_at = |base: usize| base.checked_add(self.text_offset).ok_or("Image entry overflow");
        let mut load = entry_at(base)?;
        if dtb.contains(&load) {
            load = entry_at(align_up(dtb.end)?)?;
        }
        let end = load.checked_add(self.image_size).ok_or("Image end overflow")?;
        if end > ram.end {
            return Err("ARM64 Image outside guest RAM");
        }
        if load < dtb.end && dtb.start < end {
            return Err("ARM64 Image overlaps DTB");
        }
        Ok(BootLayout { kernel: load..end, dtb })
    }
}
