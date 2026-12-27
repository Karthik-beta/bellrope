//! The adapter: carries out the core's decisions on Cloudflare Workers.
//!
//! [`pager`] holds the steps of the engine, and [`journey`] those of the example. Neither knows about Cloudflare. Only the `cloudflare` module,
//! which is built for WebAssembly, touches the `worker` crate.

pub mod journey;
pub mod pager;

#[cfg(target_arch = "wasm32")]
mod cloudflare;
