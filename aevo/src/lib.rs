use std::collections::HashMap;

use ex_core::Symbol;
use model::Instrument;
use once_cell::sync::Lazy;
use rest::AevoRest;

pub mod common;
pub(crate) mod consts;
pub(crate) mod eip712_order;
pub(crate) mod model;
pub mod rest;
pub mod rest_async;
pub mod ws;
pub mod ws_async;

pub(crate) mod prelude {
    pub(super) use common::error::Error;
    pub(super) use ex_core::model::*;
    pub(super) use ex_core::Exchange;
    pub(super) use rust_decimal::Decimal;
    pub(super) use serde::{Deserialize, Serialize};
    pub(super) const EXCHANGE: Exchange = Exchange::Aevo;
}

pub(crate) static SWAP_SYMBOLS_TO_INSTRUMENTS: Lazy<HashMap<Symbol, Instrument>> =
    Lazy::new(|| {
        let fetched_instruments = AevoRest::default()
            .get_instruments("", consts::PERPETUAL)
            .unwrap();

        let mut symbol2instrument = HashMap::new();
        for inst in fetched_instruments.into_iter() {
            if !inst.is_active || inst.instrument_type != consts::PERPETUAL {
                continue;
            }
            let symbol = inst.symbol.inner.clone();
            symbol2instrument.insert(symbol, inst);
        }
        symbol2instrument
    });
