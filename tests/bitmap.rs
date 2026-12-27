extern crate alloc;

mod arch {
    pub const PAGE_SIZE: usize = 4096;
}

#[allow(dead_code)]
#[path = "../src/util/bitmap.rs"]
mod bitmap;
#[allow(dead_code)]
#[path = "../src/util/utility.rs"]
mod util;

use bitmap::{BitAlloc, BitAlloc256, FlexBitmap};

#[test]
fn adjacent_blocks_do_not_share_bits() {
    let mut bits = BitAlloc256::default();
    bits.set(15);
    bits.set(16);
    bits.clear(15);
    assert_eq!(bits.get(15), 0);
    assert_eq!(bits.get(16), 1);
}

#[test]
fn clearing_a_word_preserves_the_next_word() {
    let mut bits = FlexBitmap::new(128);
    bits.set_bits(0, 64, true);
    bits.set(64, true);
    assert_eq!(bits.sum(), 65);
    bits.set_bits(0, 64, false);
    assert_eq!(bits.first(), 64);
    assert_eq!(bits.sum(), 1);
}
