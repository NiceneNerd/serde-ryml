[![crates.io](https://img.shields.io/crates/v/serde-ryml)](https://crates.io/crates/serde-ryml)
[![api](https://img.shields.io/badge/api-rustdoc-558b2f)](https://docs.rs/serde-ryml/)
[![license](https://img.shields.io/badge/license-MIT-blue)](https://spdx.org/licenses/MIT.html)

# ⚠️🛑🚨 VIBE-CODED SLOP WARNING 🚨🛑⚠️

This software is **almost entirely** produced by LLMs. As I have long said, AI agents are very curious tools: it's like having a highly talented assistant with ADD and substance abuse issues. So why do I use them? Well, they can accomplish quite a bit, even if poorly, and my condition of life no longer permits me quite so much time for involved programming projects as I once had. In particular, I have an excellent wife, seven children, several chickens (fewer every week, though), and an honestly-more-than-full-time job as a humanities teacher at a classical Christian school. I love this life and render thanks to God for it daily, but it does put limits on how much code I can crank out.

Thus, clankers to the rescue. They can do an awful lot in the time it would take for me to research and implement new projects on my own. I can't say the quality is great (not that the quality of my own work has always been stellar; just look at [BCML](https://github.com/NiceneNerd/BCML)), but I can say that I usually know enough about what's going on to make sure it's not a **complete** mess.

Do be suspicious of this work. Feel free to add human review. You don't have to trust the clankers. My only assurance is that, if I bothered posting a README, it probably means the output was good enough to satisfy my own daily use.

# serde-ryml

Serde support for YAML in Rust, built on the published safe-Rust
[`ryml`](https://crates.io/crates/ryml) 0.4 parser, tree, and emitter. The crate
is `#![forbid(unsafe_code)]` and `#![no_std]` capable, with only `ryml` and
`serde` as runtime dependencies.

## Example

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Credo {
    name: String,
    lines: Vec<String>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Read a YAML document into any Serde type
    let yaml = "name: Apostolicus\nlines:\n  - in Deum, Patrem omnipotentem\n  - et in Iesum Christum\n";
    let credo: Credo = serde_ryml::from_str(yaml)?;
    assert_eq!(credo.name, "Apostolicus");

    // Write any Serde type back to YAML
    let out = serde_ryml::to_string(&credo)?;
    assert!(out.contains("Apostolicus"));

    // Multi-document streams work too
    let docs: Vec<Credo> = serde_ryml::from_str_stream(
        "---\nname: Apostolicus\nlines: []\n---\nname: Nicene\nlines: []\n",
    )?;
    assert_eq!(docs.len(), 2);
    Ok(())
}
```

## Profiles

- **Core** (the default): YAML 1.2 Core Schema semantics with checked
  conversions and type-preserving output.
- **SerdeYaml**: semantic compatibility with `serde_yaml` 0.9.34, including its
  tagged enum representation and expected-type-guided scalar behavior. Select
  it with `ReadOptions::for_profile(Profile::SerdeYaml)` (likewise
  `WriteOptions`).

See [the compatibility contract](docs/compatibility.md) for profile semantics
and oracle pins.

## Dynamic values

With `alloc`, `Value` provides the same seven variants as `serde_yaml::Value`:
null, bool, number, string, sequence, mapping, and local-tag values. Convert to
and from typed values with `to_value` and `from_value`:

```rust
let value = serde_ryml::to_value(vec!["one", "two"])?;
assert_eq!(value[0], "one");

let words: Vec<String> = serde_ryml::from_value(value)?;
assert_eq!(words, ["one", "two"]);
# Ok::<(), serde_ryml::Error>(())
```

`BorrowedValue<'de>` borrows scalar text and local tags from caller-owned trees
through `from_tree` or `from_fixed_tree`. Containers still allocate, and
`into_owned` converts the result to `Value`. Mappings retain insertion order;
lookups are linear. Local tags survive on scalars, containers, and scalar
mapping keys, while comments, styles, anchors, and verbatim tag spellings do
not.

## Feature tiers

| Cargo features | Capabilities |
|---|---|
| default (`std`) | Owned input/output, readers, writers, files |
| `--no-default-features --features alloc` | Owned trees and buffers without `std::io` |
| `--no-default-features` | Fixed trees, caller buffers, and scratch storage |

The tree-backed implementation covers Serde primitives, borrowed strings and
bytes, options, sequences, maps, structs, all enum derive forms, multi-document
streams, YAML aliases and merge keys, duplicate-key policies, `!!binary`, and
caller-provided allocation-free scratch. Scalar mapping keys are supported;
composite sequence/mapping keys are rejected with a structured error.
Serialization writes a fresh document: it does not preserve comments, original
whitespace, scalar presentation, or anchor names.

## Benchmarks

Exploratory medians from the [benchmark suite](benches/results/2026-12-02-E5-1620v3-ryml-0.4.2.md) on an
Intel Xeon E5-1620 v3, measured against ryml 0.4.2. Each cell is relative time / throughput.
Relative time is the geometric-mean time against the fastest implementation in that category
(`1.00×` is fastest, lower is better). Throughput is geometric-mean input MiB/s for reads and
encoded-output MiB/s for writes. Writes cover the neutral workloads; application reads include
MSYT and roead BYML/AAMP fixtures. The Core profile does not apply to the MSYT cases.

| Implementation | Typed | Dynamic | Text/stream | Application | Writes |
|---|---:|---:|---:|---:|---:|
| `serde-ryml/core` | 1.07× / 38.9 MiB/s | 1.07× / 47.2 MiB/s | 1.09× / 59.2 MiB/s | — | 1.05× / 94.1 MiB/s |
| `serde-ryml/serde-yaml` | **1.00× / 41.6 MiB/s** | **1.00× / 50.5 MiB/s** | **1.00× / 64.8 MiB/s** | **1.00× / 49.1 MiB/s** | **1.02× / 97.2 MiB/s** |
| `serde_norway` | 2.43× / 17.1 MiB/s | 2.43× / 20.8 MiB/s | 3.04× / 21.3 MiB/s | 2.39× / 20.5 MiB/s | 2.70× / 35.0 MiB/s |
| `serde_saphyr` | 4.96× / 8.4 MiB/s | 4.63× / 10.9 MiB/s | 4.65× / 13.9 MiB/s | 4.58× / 10.7 MiB/s | 1.07× / 90.0 MiB/s |
| `yaml_serde` | 2.45× / 17.0 MiB/s | 2.51× / 20.1 MiB/s | 3.05× / 21.2 MiB/s | 2.43× / 20.2 MiB/s | 2.70× / 34.9 MiB/s |
| `serde_yaml_ng` | 2.46× / 16.9 MiB/s | 2.52× / 20.1 MiB/s | 3.14× / 20.6 MiB/s | 2.41× / 20.3 MiB/s | 2.76× / 34.2 MiB/s |

## Licence and attribution

MIT. The underlying `ryml` engine is a native Rust port of rapidyaml; the
original rapidyaml copyright and permission notice are retained in
[LICENSE](LICENSE). The maintainer performs crates.io publication.
