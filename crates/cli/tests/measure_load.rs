// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Apart from the other tests of the tool, because this load would change their times.

#[path = "../examples/measure/conditions.rs"]
mod conditions;

use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

#[test]
fn nothing_is_measured_while_the_processors_are_busy() {
    let allowed = thread::available_parallelism().map_or(1, Into::into);
    let statistics = std::fs::read_to_string("/proc/stat").expect("Linux has it");
    let all = statistics
        .lines()
        .filter(|line| line.starts_with("cpu") && !line.starts_with("cpu "))
        .count();
    if allowed < all {
        println!("a container with {allowed} of {all} processors cannot keep them busy");
        return;
    }
    let done = AtomicBool::new(false);
    let result = thread::scope(|scope| {
        for _ in 0..allowed {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            });
        }
        let result = conditions::check(Duration::from_millis(500));
        done.store(true, Ordering::Relaxed);
        result
    });
    let error = result.expect_err("the computer is busy");
    assert!(error.contains("of the processors"), "{error}");
}
