//! The actual MSYT 1.4.0 Serde model, re-exported for oracle checks.
//!
//! The definitions live in the pinned `reference/msyt` source. No compatibility
//! copy is maintained here, so typed comparisons include every control variant.

#![allow(unused_imports)]

pub use msyt::botw::{
    Colour, Control, Font, Icon, Localisation, PauseKind, PauseLength, RawControl,
};
pub use msyt::model::{Content, Entry, MsbtInfo, Msyt, Nli1};
