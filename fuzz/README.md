# Fuzzing

Install `cargo-fuzz`, then run from this directory:

```sh
cargo fuzz run profiles
cargo fuzz run roundtrip
```

`profiles` feeds arbitrary bytes to both scalar/reference profiles. `roundtrip`
checks that successfully decoded external `serde_yaml::Value` values emit YAML
which parses and emits again identically. Both targets use the public API only.
The fuzz crate and its instrumentation dependencies are excluded from the
published `serde-ryml` package.

Known upstream caveat: ryml 0.4.0's parser can hit a debug-only arithmetic
overflow (`line_ended_undo`, `parse/engine.rs`) on pathological folded block
scalars. cargo-fuzz builds with debug assertions and `panic=abort`, so such an
input aborts the `profiles` target; production release builds wrap instead and
keep parsing. The target wraps parsing in `catch_unwind` for non-abort builds,
and a release-mode smoke (overflow checks off, as in production) can be run
over mutated seeds instead.
