#![deny(unused_crate_dependencies)]
mod model;
mod rest;
pub(crate) mod ws;

pub(crate) mod prelude {
    pub use super::model::*;
    pub use base::model::*;
    pub use common::error::{ErrReason, Error};
    pub use common::time;
    pub use ex_core as base;
    pub use rust_decimal::Decimal;
    pub use serde::{Deserialize, Serialize};
    pub use std::time::Duration;
    pub use url::Url;

    pub const EXCHANGE: Exchange = Exchange::GateSwap;
    pub const SETTLE: &str = "usdt";
}
pub use rest::GateSwapAsyncRest;
pub use rest::GateSwapRest;
pub use ws::GateAsyncWs;
pub use ws::GateSwapWs;
