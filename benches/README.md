# Benchmarks

Run from the repository root:

```sh
cargo bench --manifest-path benches/Cargo.toml
```

To run `serde-saphyr` without its default comment capture:

```sh
cargo bench --manifest-path benches/Cargo.toml --no-default-features
```

The suite compares identical owned inputs and identical Rust targets through
`benches/support/mod.rs`. `serde-ryml` appears as both the Core default and the
`SerdeYaml` profile; the latter is not counted as a separate competing
implementation. Semantic validation runs before every benchmark, but validation
and canonicalization are never part of the timed loops. Read throughput uses the fixed input size;
write throughput uses each implementation's own encoded output size.

The neutral suite covers a small typed configuration, a real CI workflow, an
OpenAPI document, generated record throughput, text-heavy literal blocks, and
document streams. The `application/` group adds two MSYT documents and three
roead BYML/AAMP outputs. MSYT is run only with the five serde_yaml-compatible
configurations, and AAMP is read-only because its YAML tags carry AAMP type
information.

CI compiles the benchmarks and runs `benches/validate.rs`. Timing should be run
manually on an idle, pinned machine. Keep Criterion's generated `target/`
output uncommitted; record only concise result tables and environment details.
