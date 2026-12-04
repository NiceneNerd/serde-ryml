//! Serde deserialization and serialization for YAML, powered by `ryml`.
//!
//! The default profile uses YAML 1.2 Core Schema semantics. The `SerdeYaml`
//! profile provides compatibility with `serde_yaml` 0.9.34 for migrating
//! existing applications. Both profiles share a tree-backed implementation and
//! structured, allocation-free-capable errors.

#![forbid(unsafe_code)]
#![no_std]

#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod binary;
mod error;
mod options;
mod read;
mod schema;
mod scratch;
#[cfg(feature = "alloc")]
pub mod value;
mod write;

pub mod with;

pub use binary::Base64Error;
pub use error::{Error, ErrorKind, Expected, Unsupported};
pub use options::{
    DuplicateKeyPolicy, EnumOutput, Profile, ReadLimits, ReadOptions, ReferencePolicy,
    UnknownTagPolicy, WriteOptions,
};
pub use read::*;
pub use schema::ScalarError;
pub use scratch::Scratch;
#[cfg(feature = "alloc")]
pub use value::{
    BorrowedMapping, BorrowedTag, BorrowedTaggedValue, BorrowedValue, Mapping, Number, Sequence,
    Tag, TaggedValue, Value, from_value, to_value,
};
pub use write::*;
