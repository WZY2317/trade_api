#![deny(unused_crate_dependencies)]
pub(crate) mod spot;
pub(crate) mod swap;

pub(crate) use ex_core as base;
pub use spot::rest::{BinanceSpotRest, BnSpotAsyncRest};
pub use spot::ws::{BinanceSpotWs, BnSpotAsyncWs};
pub use swap::rest::{BinanceSwapRest, BnSwapAsyncRest};
pub use swap::ws::{BinanceSwapWs, BnSwapAsyncWs, DepthLevel};
