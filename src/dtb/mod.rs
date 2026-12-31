// AArch64 boot protocol, shared by the firmware input and the guest layout.
pub(crate) const DTB_ALIGNMENT: usize = 8;
pub(crate) const MAX_DTB_SIZE: usize = 2 << 20;

#[cfg(feature = "baremetal")]
pub use self::device_tree::*;
#[cfg(feature = "baremetal")]
mod device_tree;
