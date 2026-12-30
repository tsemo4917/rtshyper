//! VM0 control page v2. Only the header is borrowed while the HVC writes its output.
use core::mem::{align_of, offset_of, size_of};
use core::sync::atomic::{
    AtomicU32, AtomicU64, AtomicU8,
    Ordering::{Acquire, Relaxed, Release},
};

pub const VERSION: u32 = 2;
pub const PAGE_SIZE: usize = 4096;
const DATA_OFFSET: usize = size_of::<Header>();
const CAP_PAGE_OFFSETS: u32 = 1;
pub const EINVAL: i32 = -22;
pub const EPROTONOSUPPORT: i32 = -93;

#[repr(C)]
#[derive(Default)]
pub struct Header {
    pub version: AtomicU32,
    pub capabilities: AtomicU32,
    pub request_seq: AtomicU32,
    pub response_seq: AtomicU32,
    pub fid: AtomicU8,
    pub event: AtomicU8,
    pub args: [AtomicU64; 7],
    pub result: AtomicU64,
}

const _: () = {
    assert!(size_of::<usize>() == size_of::<u64>());
    assert!(offset_of!(Header, request_seq) == 8);
    assert!(offset_of!(Header, response_seq) == 12);
    assert!(offset_of!(Header, fid) == 16);
    assert!(offset_of!(Header, event) == 17);
    assert!(offset_of!(Header, args) == 24);
    assert!(offset_of!(Header, result) == 80);
    assert!(DATA_OFFSET == 88);
};

impl Header {
    pub fn initialize(&self) {
        self.capabilities.store(CAP_PAGE_OFFSETS, Relaxed);
        self.request_seq.store(0, Relaxed);
        self.response_seq.store(0, Relaxed);
        self.version.store(VERSION, Release);
    }

    pub fn read_request(&self, seq: u32) -> Result<(usize, usize, [usize; 7]), i32> {
        if seq == 0 || self.request_seq.load(Acquire) != seq {
            return Err(EINVAL);
        }
        if self.version.load(Relaxed) != VERSION {
            return Err(EPROTONOSUPPORT);
        }
        let fid = self.fid.load(Relaxed) as usize;
        let event = self.event.load(Relaxed) as usize;
        let args = core::array::from_fn(|i| self.args[i].load(Relaxed) as usize);
        Ok((fid, event, args))
    }

    pub fn complete(&self, seq: u32, result: usize) {
        self.result.store(result as u64, Relaxed);
        self.response_seq.store(seq, Release);
    }
}

pub fn page_fits_in(ipa: usize, start: usize, len: usize) -> bool {
    let (Some(end), Some(limit)) = (ipa.checked_add(PAGE_SIZE), start.checked_add(len)) else {
        return false;
    };
    ipa.is_multiple_of(PAGE_SIZE) && start <= ipa && end <= limit
}

/// Translate a page-relative buffer argument only after checking its full extent.
pub fn buffer_ipa<T>(page_ipa: usize, offset: usize) -> Result<usize, i32> {
    if offset < DATA_OFFSET
        || !offset.is_multiple_of(align_of::<T>())
        || offset.checked_add(size_of::<T>()).is_none_or(|end| end > PAGE_SIZE)
    {
        return Err(EINVAL);
    }
    page_ipa.checked_add(offset).ok_or(EINVAL)
}
