#![allow(dead_code)]
#![allow(clippy::unwrap_used)]

mod models;
mod support;
mod workloads;

#[test]
fn benchmark_workloads_are_semantically_equivalent() {
    workloads::validate_all();
}
