//! The adapter: carries out the core's decisions on Cloudflare Workers.
//!
//! [`pager`] holds the steps of the engine, and [`journey`] those of the example. Neither knows about Cloudflare. Only `cloudflare`, `engine_object`, `sender_object`
//! and `open_alerts`, which are built for WebAssembly, touch the `worker` crate.

pub mod journey;
pub mod log;
pub mod pager;
pub mod plan_file;
pub mod saved;
pub mod senders;

#[cfg(target_arch = "wasm32")]
mod cloudflare;
#[cfg(target_arch = "wasm32")]
mod engine_object;
#[cfg(target_arch = "wasm32")]
mod open_alerts;
#[cfg(target_arch = "wasm32")]
mod sender_object;
