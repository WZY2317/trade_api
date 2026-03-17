//! https://xxchan.me/cs/2023/02/11/optimize-rust-comptime.html#step-4-single-binary-integration-test
#[macro_use]
extern crate rust_decimal_macros;
pub(crate) mod config;
mod test_account_base;
mod test_async_rest;
mod test_market_apis;
mod test_order_base;
mod test_ws;
