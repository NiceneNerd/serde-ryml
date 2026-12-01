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
# Ok::<(), Box<dyn std::error::Error>>(())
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

## Licence and attribution

MIT. The underlying `ryml` engine is a native Rust port of rapidyaml; the
original rapidyaml copyright and permission notice are retained in
[LICENSE](LICENSE). The maintainer performs crates.io publication.
