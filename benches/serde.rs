#![allow(clippy::unwrap_used)]

mod models;
mod support;
mod workloads;

use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};

criterion_group! {
    name = benches;
    config = Criterion::default()
        .warm_up_time(Duration::from_secs(1))
        .measurement_time(Duration::from_secs(3))
        .sample_size(30);
    targets = workloads::run
}
criterion_main!(benches);
