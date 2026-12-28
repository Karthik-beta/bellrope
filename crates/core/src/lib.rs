//! The verified core of Bellrope: events in, new state and a list of actions out.
//!
//! The crate has no standard library, so it can't reach a clock, network, file or environment.
#![no_std]
// Verus generates methods without documentation. The ordinary build still requires it.
#![cfg_attr(verus_only, allow(missing_docs))]
#![forbid(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::string_slice,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable,
    clippy::unwrap_used
)]

extern crate alloc;

pub mod engine;
