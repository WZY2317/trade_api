pub mod model;
mod rest;
mod ws;

#[allow(unused_imports)]
pub(super) mod prelude {
    // pub use super::model::*;
    pub(super) use base::model::*;
    pub(super) use base::Exchange;
    pub(super) use common::error::{ErrReason, Error};
    pub(super) use exchanges::base;
    pub(super) use rust_decimal::Decimal;
    pub(super) use serde::{Deserialize, Serialize};
    pub(super) use std::time::Duration;
    pub(super) use url::Url;

    pub(super) const EXCHANGE: Exchange = Exchange::BybitSwap;
}

pub use super::spot::model::GET_SPOT_INFO;
pub use rest::BybitSwapAsyncRest;
pub use rest::BybitSwapRest;
pub use ws::BybitSwapWs;
