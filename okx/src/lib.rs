#![deny(unused_crate_dependencies)]
pub(crate) mod model;
pub(crate) mod rest;
pub(crate) mod ws;

pub(crate) mod prelude {
    pub(super) use super::model::*;
    pub(super) use super::rest::OkxRest;
    pub(super) use crate::base;
    pub(super) use base::model::*;
    pub(super) use base::ExConfig;
    pub(super) use base::Exchange;
    pub(super) use common::error::Error;
    pub(super) use rust_decimal::Decimal;
    pub(super) use serde::{Deserialize, Serialize};
    pub(super) use url::Url;
}
pub(crate) use ex_core as base;
pub use rest::{OkxAsyncRest, OkxRest};
pub use ws::{OkxAsyncWs, OkxWs};
