pub(crate) mod model;
pub(crate) mod rest;
pub(crate) mod ws;

#[allow(unused_imports)]
pub(super) mod prelude {
    // pub use super::model::*;
    pub(super) use common::error::{ErrReason, Error};
    pub(super) use ex_core::model::*;
    pub(super) use rust_decimal::Decimal;
    pub(super) use serde::{Deserialize, Serialize};
    pub(super) use std::time::Duration;
    pub(super) use url::Url;
    pub(super) const EXCHANGE: Exchange = Exchange::PhemexSwap;
}

pub(crate) use model::*;
