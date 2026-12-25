// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Repeats an operation and says how long it took, seen by a client.

use std::time::{Duration, Instant};

use interpres_client::ApiError;
use serde::Serialize;

/// Times of the operations that worked, in microseconds.
#[derive(Clone, Debug, Serialize)]
pub struct Run {
    /// Bytes of data in each operation, without addresses or registers.
    pub bytes: usize,
    pub requested: usize,
    pub completed: usize,
    /// The first error. Nothing is repeated, so it ends the run.
    pub error: Option<String>,
    pub median_us: f64,
    pub percentile_5_us: f64,
    pub percentile_95_us: f64,
    /// From the first operation to the last one, with everything in between.
    pub bytes_per_second: f64,
}

/// The value that a part of the sorted ones does not exceed.
fn percentile(sorted: &[Duration], percent: usize) -> f64 {
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted
        .get(rank - 1)
        .map_or(0.0, |time| time.as_secs_f64() * 1e6)
}

/// Does an operation many times. One error ends it, and nothing is tried again.
pub async fn repeat<F>(count: usize, bytes: usize, mut operation: impl FnMut() -> F) -> Run
where
    F: Future<Output = Result<(), ApiError>>,
{
    let mut times = Vec::with_capacity(count);
    let mut error = None;
    let start = Instant::now();
    for _ in 0..count {
        let begin = Instant::now();
        if let Err(problem) = operation().await {
            error = Some(problem.to_string());
            break;
        }
        times.push(begin.elapsed());
    }
    let total = start.elapsed().as_secs_f64();
    times.sort_unstable();
    #[expect(clippy::cast_precision_loss, reason = "they are small")]
    let bytes_per_second = (times.len() * bytes) as f64 / total.max(1e-9);
    Run {
        bytes,
        requested: count,
        completed: times.len(),
        error,
        median_us: percentile(&times, 50),
        percentile_5_us: percentile(&times, 5),
        percentile_95_us: percentile(&times, 95),
        bytes_per_second,
    }
}

/// What arrived while something else was sending.
#[derive(Clone, Debug, Serialize)]
pub struct Reception {
    pub seconds: f64,
    /// Bytes, frames or samples.
    pub unit: &'static str,
    pub arrived: u64,
    /// The ones that the daemon says that it lost.
    pub lost: u64,
    /// The ones that were sent, if whoever measures knows it.
    pub sent: Option<u64>,
    /// Whether every one that was sent either arrived or was counted as lost.
    pub accounted_for: Option<bool>,
    pub per_second: f64,
}

impl Reception {
    pub fn new(
        unit: &'static str,
        time: Duration,
        arrived: u64,
        lost: u64,
        sent: Option<u64>,
    ) -> Self {
        let seconds = time.as_secs_f64();
        #[expect(clippy::cast_precision_loss, reason = "a speed is not exact")]
        let per_second = arrived as f64 / seconds.max(1e-9);
        Self {
            seconds,
            unit,
            arrived,
            lost,
            sent,
            accounted_for: sent.map(|sent| sent == arrived + lost),
            per_second,
        }
    }
}
