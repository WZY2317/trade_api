mod model;
mod rest;
mod ws;

pub(crate) mod prelude {
    pub(super) use super::model::*;
    pub use super::rest::DydxSwapRest;
    pub(super) use crate::base;
    pub(super) use base::model::*;
    pub(super) use base::ExConfig;
    pub(super) use base::Exchange;
    pub(super) use chrono::{DateTime, Utc};
    pub(super) use common::error::Error;
    pub(super) use rust_decimal::Decimal;
    pub(super) use serde::{Deserialize, Serialize};
    pub(super) use url::Url;
    pub(super) const EXCHANGE: Exchange = Exchange::DydxSwap;
}
pub use prelude::DydxSwapRest;
pub use ws::DydxSwapWs;
