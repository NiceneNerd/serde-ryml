# MSYT compatibility oracle (development only)

This standalone executable compares `serde_ryml` with `serde_yaml 0.9.34`
against the actual MSYT 1.4.0 model. It is deliberately outside the root crate's
targets, has `publish = false`, and adds no runtime dependency to `serde-ryml`.

## References and inputs

- MSYT source: `NiceneNerd/msyt` commit
  `d1acc2e84c8c79af508deb46075204576a46bbb2`.
- MSBT source: `NiceneNerd/msbt-rs` commit
  `9837597fe8e8349b6b079a0d17b9ac224df3984d`.
- Both source trees are vendored below `reference/` for offline, reproducible
  builds. See `reference/UPSTREAM.md` for the three fixture-only integration
  changes. The Serde model and base64 behavior are upstream MSYT's own code.
- `serde_yaml` is pinned to `=0.9.34` both here and in the vendored MSYT crate.
- `serde-ryml` is used as `path = "../../"`, with `default-features = false` and
  `features = ["std"]`.
- No corpus files are vendored. The default corpus is
  `/cella/.local/share/Cemu/mlc01/usr/title/0005000E/101C9400/content/Pack/Bootup_USen/Message/Msg_USen.product`.
  Override it with `--corpus` or `MSYT_CORPUS`.
- The old executable defaults to `/opt/cargo/bin/msyt`. Override it with
  `--msyt-bin` or `MSYT_BIN`. Binary mode refuses anything that does not report
  exactly `msyt 1.4.0`.

## Commands

Run from this directory.

### Synthetic model/scalar/enum checks only

```sh
cargo run --release -- --synthetic-only
```

### Small representative corpus smoke gate

This selects plain text/attributes, nested `RawControl`, and `PauseKind` cases,
and checks both the old binary and old library:

```sh
cargo run --release -- \
  --file ActorType/ArmorHead.msyt \
  --file StaticMsg/SpecialStatus.msyt \
  --file DemoMsg/Demo708_0.msyt \
  --file StaticMsg/GetDemoOther.msyt \
  --byte-checks both
```

An evenly spaced alternative is:

```sh
cargo run --release -- --sample 12
```

`--limit 8` is also available for a deterministic first-N parser smoke check.

### Full corpus gate (default)

```sh
cargo run --release -- \
  --corpus /cella/.local/share/Cemu/mlc01/usr/title/0005000E/101C9400/content/Pack/Bootup_USen/Message/Msg_USen.product \
  --msyt-bin /opt/cargo/bin/msyt
```

With the default paths, the full gate is simply:

```sh
cargo run --release
```

The corpus gate is not ignored or opt-in inside a test suite: invoking the
executable without selection options runs every discovered `.msyt` file and its
adjacent `.msbt`. Discovery fails on an unpaired MSYT, and any mismatch or read,
write, command, or file error exits nonzero.

### Reference backend selection

```sh
# Faster: use the pinned old MSYT/MSBT libraries, not the old executable.
cargo run --release -- --byte-checks library

# Cross-check the old executable and pinned libraries as well as old versus new.
cargo run --release -- --byte-checks both

# Parser/serializer diagnostic only; this explicitly omits the byte gate.
cargo run --release -- --byte-checks none
```

The default is `--byte-checks binary`.

## Differential coverage

Every selected corpus pair performs all of the following:

1. Deserialize the original YAML into the exact upstream `Msyt` model using
   `serde_yaml 0.9.34` and
   `serde_ryml::from_slice_with(..., ReadOptions::serde_yaml())`.
2. Require full typed `PartialEq` equality, including `MsbtInfo`, ordered entries,
   attributes, every `Content`, `Control`, `RawControl`, and nested raw variant.
3. Use the old `singleton_map_recursive` serializer to produce an externally
   tagged-map representation, then compare old fallback and new direct typed
   deserialization of that representation. (The old fallback does not accept
   the corpus's normal YAML-tag spelling.)
4. Serialize the **new typed value** using
   `serde_ryml::to_string_with(..., WriteOptions::serde_yaml())`.
5. Parse the newly emitted YAML with the old direct MSYT model, requiring typed
   equality with the original old value.
6. Run old-MSYT `create` on original YAML and newly emitted YAML and require
   identical MSBT bytes. Platform (`wiiu`/`switch`) is detected from each original
   MSBT byte-order mark; create uses UTF-16 like the MSYT CLI default.
7. Run old-MSYT `import` with copies of the original adjacent MSBT and require
   identical output bytes for original YAML and newly emitted YAML.
8. In `library` or `both` mode, perform the equivalent create/import operations
   through the pinned old libraries. `both` also requires old library and old
   binary outputs to match each other.

These are old-versus-new semantic and byte comparisons, not new implementation
self-roundtrips.

Five synthetic differential cases fill corpus gaps:

- YAML scalar spellings and types, including nulls, booleans, YAML 1.1-looking
  strings, integer bases, infinities, negative zero, escapes, and Unicode.
- Unit, newtype, tuple, and struct enums in YAML-tag form.
- The same enum shapes in recursive singleton-map form.
- The full tagged MSYT model with standard padded/empty base64 (`ato1`, `tsy1`,
  and `Control::Bin`), `nli1`, attributes, raw controls, pauses, and byte vectors.
- The equivalent recursive singleton-map MSYT document, compared against the
  actual old `singleton_map_recursive` fallback.

## Temporary files and diagnostics

The corpus is read-only. Reference commands receive copies under a unique
`serde-ryml-msyt-oracle-*` directory in the system temp directory. Set
`MSYT_ORACLE_TEMP` to choose another parent. Generated files are deleted on
exit by default; `--keep-temp` retains them and prints their location. No game
files are written into this repository.

`target/` is fixture-local and ignored. `Cargo.lock` is retained to make this
executable's dependency resolution reproducible.

## Root API integration

The harness expects these idiomatic root exports:

```rust
serde_ryml::from_slice_with<T>(bytes, ReadOptions::serde_yaml())
serde_ryml::to_string_with(&value, WriteOptions::serde_yaml())
```

No root `Cargo.toml`, root source, root test, CI, or `ext/rapidyaml` integration
is needed by this fixture beyond those public functions.
