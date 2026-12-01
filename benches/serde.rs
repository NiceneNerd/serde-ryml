#![allow(clippy::unwrap_used)]

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
struct Config {
    name: String,
    enabled: bool,
    workers: u32,
    threshold: f64,
    endpoints: Vec<Endpoint>,
    labels: Vec<(String, String)>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Endpoint {
    host: String,
    port: u16,
    path: Option<String>,
    weights: Vec<f32>,
}

const INPUT: &str = r#"name: edge-cache
enabled: true
workers: 16
threshold: 0.875
endpoints:
  - host: alpha.internal
    port: 8080
    path: /v1
    weights: [0.25, 0.5, 1.0]
  - host: beta.internal
    port: 9090
    path: null
    weights: [1.5, 2.0]
labels:
  - [environment, production]
  - [region, eu-west]
  - [owner, runtime]
"#;

fn config() -> Config {
    Config {
        name: "edge-cache".into(),
        enabled: true,
        workers: 16,
        threshold: 0.875,
        endpoints: vec![
            Endpoint {
                host: "alpha.internal".into(),
                port: 8080,
                path: Some("/v1".into()),
                weights: vec![0.25, 0.5, 1.0],
            },
            Endpoint {
                host: "beta.internal".into(),
                port: 9090,
                path: None,
                weights: vec![1.5, 2.0],
            },
        ],
        labels: vec![
            ("environment".into(), "production".into()),
            ("region".into(), "eu-west".into()),
            ("owner".into(), "runtime".into()),
        ],
    }
}

fn deserialize(c: &mut Criterion) {
    let mut group = c.benchmark_group("typed-config-deserialize");
    group.bench_function(BenchmarkId::new("serde-ryml", "core"), |b| {
        b.iter(|| serde_ryml::from_str::<Config>(black_box(INPUT)).unwrap())
    });
    group.bench_function(BenchmarkId::new("serde-ryml", "serde-yaml"), |b| {
        b.iter(|| {
            serde_ryml::from_str_with::<Config>(
                black_box(INPUT),
                serde_ryml::ReadOptions::serde_yaml(),
            )
            .unwrap()
        })
    });
    group.bench_function("yaml_serde", |b| {
        b.iter(|| yaml_serde::from_str::<Config>(black_box(INPUT)).unwrap())
    });
    group.bench_function("serde-saphyr", |b| {
        b.iter(|| serde_saphyr::from_str::<Config>(black_box(INPUT)).unwrap())
    });
    group.finish();
}

fn serialize(c: &mut Criterion) {
    let value = config();
    let mut group = c.benchmark_group("typed-config-serialize");
    group.bench_function(BenchmarkId::new("serde-ryml", "core"), |b| {
        b.iter(|| serde_ryml::to_string(black_box(&value)).unwrap())
    });
    group.bench_function(BenchmarkId::new("serde-ryml", "serde-yaml"), |b| {
        b.iter(|| {
            serde_ryml::to_string_with(
                black_box(&value),
                serde_ryml::WriteOptions::serde_yaml(),
            )
            .unwrap()
        })
    });
    group.bench_function("yaml_serde", |b| {
        b.iter(|| yaml_serde::to_string(black_box(&value)).unwrap())
    });
    group.bench_function("serde-saphyr", |b| {
        b.iter(|| serde_saphyr::to_string(black_box(&value)).unwrap())
    });
    group.finish();
}

criterion_group!(benches, deserialize, serialize);
criterion_main!(benches);
