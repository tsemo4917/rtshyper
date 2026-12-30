//! Synchronous VM0 transport for the existing HVC dispatcher.
pub(super) mod page;

use crate::vmm::VMInfoList;
use page::{buffer_ipa, Header, EINVAL, EPROTONOSUPPORT, VERSION};
use spin::Mutex;

use super::{active_vm, hvc_guest_handler, HVC_GENERIC, HVC_VMM, HVC_VMM_GET_VM_ID, HVC_VMM_LIST_VM};

const REGISTER: usize = 1;
const UNREGISTER: usize = 2;
const SUBMIT: usize = 3;
const EPERM: i32 = -1;
const EBUSY: i32 = -16;
const EOPNOTSUPP: i32 = -95;

// Hold the lock for the entire call so unregister waits for the last page access.
static CONTROL_IPA: Mutex<Option<usize>> = Mutex::new(None);

pub(super) fn handle(op: usize, arg: usize, version: usize) -> Result<(), i32> {
    let vm = active_vm().filter(|vm| vm.id() == 0).ok_or(EPERM)?;
    let mut registered = CONTROL_IPA.lock();
    match op {
        REGISTER => {
            if version != VERSION as usize {
                return Err(EPROTONOSUPPORT);
            }
            if registered.is_some() {
                return Err(EBUSY);
            }
            vm.with_control_header(arg, |header| {
                header.initialize();
                *registered = Some(arg);
                Ok(())
            })
        }
        UNREGISTER => {
            if *registered != Some(arg) {
                return Err(EINVAL);
            }
            *registered = None;
            Ok(())
        }
        SUBMIT => {
            let ipa = registered.ok_or(EINVAL)?;
            let seq = u32::try_from(arg).map_err(|_| EINVAL)?;
            vm.with_control_header(ipa, |header| submit(header, ipa, seq))
        }
        _ => Err(EOPNOTSUPP),
    }
}

fn submit(header: &Header, ipa: usize, seq: u32) -> Result<(), i32> {
    // Snapshot once. Never re-read guest arguments after validation.
    let (fid, event, [offset, x1, x2, x3, x4, x5, x6]) = header.read_request(seq)?;

    // Both queries take an output IPA in x0. Handlers must neither retain
    // the pointer nor reacquire VM0's page-table lock.
    let x0 = match (fid, event) {
        (HVC_GENERIC, _) => return Err(EINVAL), // recursive submission
        (HVC_VMM, HVC_VMM_GET_VM_ID) => buffer_ipa::<usize>(ipa, offset)?,
        (HVC_VMM, HVC_VMM_LIST_VM) => buffer_ipa::<VMInfoList>(ipa, offset)?,
        _ => return Err(EOPNOTSUPP),
    };
    let result = hvc_guest_handler(fid, event, x0, x1, x2, x3, x4, x5, x6);
    // Mirror sync.rs, keeping the inner x0 separate from transport errno.
    header.complete(seq, result.unwrap_or(usize::MAX));
    Ok(())
}
