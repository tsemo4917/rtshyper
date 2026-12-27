#[path = "../src/util/time.rs"]
mod time;

// Replace crate::kernel::timer only in this test executable.
mod kernel {
    pub mod timer {
        use std::cell::RefCell;
        use std::collections::VecDeque;
        use std::time::Duration;

        thread_local! {
            pub static TICKS: RefCell<VecDeque<u64>> = const { RefCell::new(VecDeque::new()) };
        }

        pub fn now() -> Duration {
            let us = TICKS.with_borrow_mut(|ticks| ticks.pop_front().expect("unexpected timer read"));
            Duration::from_micros(us)
        }
    }
}

#[test]
fn sleep_polls_until_deadline() {
    kernel::timer::TICKS.set([10, 10, 11, 12].into());
    time::sleep(2);
    assert!(kernel::timer::TICKS.take().is_empty());
}
