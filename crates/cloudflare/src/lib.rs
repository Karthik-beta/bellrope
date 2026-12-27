//! The adapter: carries out the core's decisions on Cloudflare Workers.
//!
//! [`pager`] holds the steps of the engine, [`telegram`] what is said to Telegram, and [`journey`] the steps of the example. None of them knows about Cloudflare. Only `cloudflare`, `engine_object`, `sender_object`,
//! `telegram_object` and `open_alerts`, which are built for WebAssembly, touch the `worker` crate.

pub mod journey;
pub mod log;
pub mod pager;
pub mod plan_file;
pub mod saved;
pub mod senders;
pub mod telegram;

#[cfg(target_arch = "wasm32")]
mod cloudflare;
#[cfg(target_arch = "wasm32")]
mod engine_object;
#[cfg(target_arch = "wasm32")]
mod open_alerts;
#[cfg(target_arch = "wasm32")]
mod sender_object;
#[cfg(target_arch = "wasm32")]
mod telegram_object;
