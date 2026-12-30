#[path = "../src/kernel/hvc_generic/page.rs"]
mod page;

use core::mem::size_of;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use page::{buffer_ipa, page_fits_in, Header, EINVAL, EPROTONOSUPPORT, PAGE_SIZE};

#[test]
fn register_frame_round_trip() {
    let header = Header::default();
    header.initialize();
    header.fid.store(1, Relaxed);
    header.event.store(8, Relaxed);
    let args = core::array::from_fn(|i| (1usize << 48) + i);
    for (slot, arg) in header.args.iter().zip(args) {
        slot.store(arg as u64, Relaxed);
    }
    header.request_seq.store(42, Release);
    assert_eq!(header.read_request(0), Err(EINVAL));
    assert_eq!(header.read_request(43), Err(EINVAL));
    assert_eq!(header.read_request(42), Ok((1, 8, args)));
    header.complete(42, 0xabcd_1234_8888_9999);
    assert_eq!(header.response_seq.load(Acquire), 42);
    assert_eq!(header.result.load(Relaxed), 0xabcd_1234_8888_9999);
    header.version.store(1, Relaxed);
    assert_eq!(header.read_request(42), Err(EPROTONOSUPPORT));
}

#[test]
fn buffers_cannot_overlap_the_header_or_cross_the_page() {
    // Same size and alignment as the arm64 VM list.
    type Output = [u64; 45];
    let data = size_of::<Header>();
    let last = PAGE_SIZE - size_of::<Output>();
    assert_eq!(buffer_ipa::<Output>(0x4000, last), Ok(0x4000 + last));
    for offset in [0, data - 8, data + 1, last + 8, usize::MAX - 7] {
        assert_eq!(buffer_ipa::<Output>(0x4000, offset), Err(EINVAL));
    }
    let last_word = PAGE_SIZE - size_of::<u64>();
    assert_eq!(buffer_ipa::<u64>(0x4000, last_word), Ok(0x4000 + last_word));
}

#[test]
fn registration_requires_a_whole_aligned_ram_page() {
    assert!(page_fits_in(0x6000, 0x5000, 0x2000));
    assert!(!page_fits_in(0x5001, 0x5000, 0x2000));
    assert!(!page_fits_in(0x6000, 0x5000, 0x1fff));
    assert!(!page_fits_in(0x4000, 0x5000, 0x2000));
    assert!(!page_fits_in(0x5000, 0x5000, usize::MAX));
    assert!(!page_fits_in(usize::MAX - 4095, 0, usize::MAX));
}
