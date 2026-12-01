# Embedded link proof

This is a `no_std`, `no_main` fixture with no global allocator. It parses a fixed
YAML tree, deserializes a plain struct, and serializes it into fixed tree and
output buffers.

```sh
rustup target add thumbv7em-none-eabihf
cargo build --manifest-path fixtures/embedded/Cargo.toml --release
```

The `unsafe(no_mangle)` attribute exports the entry symbol only. It is isolated
to this fixture and accompanied by an explanatory allow; `serde-ryml` itself is
`#![forbid(unsafe_code)]`.
