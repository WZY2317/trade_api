mod model;
mod rest;
mod utils;
pub(crate) mod ws;

use tokio as _;

pub(crate) mod prelude {
    pub(super) use super::model::*;
    pub(super) use base::model::*;
    pub(super) use base::Exchange;
    pub(super) use common::error::Error;
    pub(super) use ex_core as base;
    pub(super) use rust_decimal::Decimal;
    pub(super) use serde::{Deserialize, Serialize};
    pub(super) use url::Url;
    pub(super) const EXCHANGE: Exchange = Exchange::CoinexSwap;
}

pub use model::{CeSymbol, MarketType, PageParams};
pub use rest::{CeSwapAsyncRest, CoinexSwapRest};
pub use ws::{CeAsyncWs, CoinexSwapWs};
