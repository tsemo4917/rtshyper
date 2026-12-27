#[path = "../src/kernel/bwres/ema.rs"]
mod ema;

use ema::ExponentialMovingAverage;

#[test]
fn reset_starts_a_new_average() {
    let mut average = ExponentialMovingAverage::new(3).unwrap();
    assert_eq!(average.next(10.0), 10.0);
    assert_eq!(average.next(20.0), 15.0);
    average.reset();
    assert_eq!(average.next(40.0), 40.0);
}
