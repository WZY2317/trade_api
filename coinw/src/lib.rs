#![deny(unused_crate_dependencies)]

mod model;
mod rest;
mod ws;

pub use rest::CoinWRest;
pub use ws::CoinwWs;
