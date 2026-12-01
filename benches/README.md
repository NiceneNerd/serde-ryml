# Benchmarks

Run from the repository root:

```sh
cargo bench --manifest-path benches/Cargo.toml
```

The typed configuration workload compares Core and SerdeYaml profiles against
`yaml_serde` 0.10.7 and `serde-saphyr` 2.1.1. The separate benchmark crate uses
newer Rust than the library because its current benchmark dependencies require
it; this does not raise `serde-ryml`'s Rust 1.85 MSRV.
