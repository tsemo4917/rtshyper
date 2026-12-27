extern crate alloc;

#[allow(dead_code)]
#[path = "../src/util/downcast.rs"]
mod downcast;
#[allow(dead_code)]
#[path = "../src/util/timer_list.rs"]
mod timer_list;

use std::sync::Arc;
use std::time::Duration;
use timer_list::{TimerEvent, TimerList, TimerValue};

struct Event;

impl TimerEvent for Event {
    fn callback(self: Arc<Self>, _: TimerValue) {}
}

#[test]
fn pop_returns_only_expired_events_in_deadline_order() {
    let mut timers = TimerList::new();
    let early = Duration::from_millis(5);
    let late = Duration::from_millis(10);
    timers.push(late, Arc::new(Event));
    timers.push(early, Arc::new(Event));

    assert!(timers.pop(Duration::ZERO).is_none());
    assert_eq!(timers.pop(early).map(|(time, _)| time), Some(early));
    assert!(timers.pop(early).is_none());
    assert_eq!(timers.pop(late).map(|(time, _)| time), Some(late));
    assert!(timers.pop(late).is_none());
}

#[test]
fn remove_all_cancels_only_matching_events() {
    let mut timers = TimerList::new();
    let cancelled: Arc<dyn TimerEvent> = Arc::new(Event);
    let kept: Arc<dyn TimerEvent> = Arc::new(Event);
    let deadline = Duration::from_millis(10);
    timers.push(Duration::ZERO, cancelled.clone());
    timers.push(deadline, kept.clone());
    timers.push(deadline, cancelled.clone());

    timers.remove_all(|event| Arc::ptr_eq(event, &cancelled));

    let (_, event) = timers.pop(deadline).unwrap();
    assert!(Arc::ptr_eq(&event, &kept));
    assert!(timers.pop(deadline).is_none());
}
