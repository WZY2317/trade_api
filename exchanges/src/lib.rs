#![deny(unused_crate_dependencies)]
pub mod base;
pub(crate) mod bybit_swap;
pub(crate) mod coinex_spot;
pub(crate) mod dydx_swap;
pub(crate) mod kucoin_spot;
pub(crate) mod kucoin_swap;
pub(crate) mod mexc_swap;

pub use base::ws::AsyncWebsocket;
pub use base::ws::NewAsyncWs;

// tests/integration only deps
use rust_decimal_macros as _;
#[cfg(test)]
mod tests {
    use libc as _;
    use once_cell as _;
    use toml as _;
}
