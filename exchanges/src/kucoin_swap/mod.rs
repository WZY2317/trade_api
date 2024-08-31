// mod model;
mod model;
mod rest;
mod ws;

#[allow(unused_imports)]
pub(crate) mod prelude {
    // pub use super::model::*;
    pub(super) use crate::base;
    pub(super) use base::model::*;
    pub(super) use base::Exchange;
    pub(super) use common::error::{ErrReason, Error};
    pub(super) use rust_decimal::Decimal;
    pub(super) use serde::{Deserialize, Serialize};
    pub(super) use std::time::Duration;
    pub(super) use url::Url;
    pub(super) const EXCHANGE: Exchange = Exchange::KucoinSwap;
}

pub use rest::KucoinRest;
pub use rest::KucoinSwapRest;
pub use ws::KucoinSwapWs;
