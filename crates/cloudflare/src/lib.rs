//! The adapter: carries out the core's decisions on Cloudflare Workers.
//!
//! [`pager`] holds the steps of the engine, [`alert`] everything that one alert's object does, [`list`] the list of open
//! alerts, and [`telegram`] what is said to Telegram. They reach Cloudflare only through the traits in [`outside`], so
//! tests run them with a pretend Cloudflare.
//! Only `cloudflare`, `engine_object`, `sender_object`, `telegram_object` and `open_alerts`, which are built for
//! WebAssembly, touch the `worker` crate.

pub mod alert;
pub mod list;
pub mod log;
pub mod outside;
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
