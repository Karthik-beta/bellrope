//! The adapter: carries out the core's decisions on Cloudflare Workers.
//!
//! [`journey`] holds the steps and knows nothing about Cloudflare. Only the `cloudflare` module,
//! which is built for WebAssembly, touches the `worker` crate.

pub mod journey;

#[cfg(target_arch = "wasm32")]
mod cloudflare;
