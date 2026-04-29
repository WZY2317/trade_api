#[rustfmt::skip]
#[allow(clippy::unused_unit)]
mod codegen;
pub mod model {
    pub use ex_core::model::*;
}
pub mod rest;
pub mod ws;

pub use crate::{
    bybit_swap::{BybitSwapRest, BybitSwapWs},
    coinex_spot::{CeSpotAsyncRest, CoinexSpotRest},
    dydx_swap::{DydxSwapRest, DydxSwapWs},
    kucoin_spot::KucoinSpotRest,
    kucoin_swap::{KucoinSwapRest, KucoinSwapWs},
    mexc_swap::{MexcSwapRest, MexcSwapWs},
};
pub use binance::{
    BinanceSpotRest, BinanceSpotWs, BinanceSwapRest, BinanceSwapWs, BnSpotAsyncRest, BnSpotAsyncWs,
    BnSwapAsyncRest, BnSwapAsyncWs,
};
pub use bitget::{BgSwapAsyncRest, BgSwapAsyncWs, BitgetSpotRest, BitgetSwapRest, BitgetSwapWs};
pub use coinex_swap::{CeAsyncWs, CeSwapAsyncRest, CoinexSwapRest, CoinexSwapWs};
pub use gate_swap::{GateAsyncWs, GateSwapAsyncRest, GateSwapRest, GateSwapWs};
pub use huobi::*;
pub use model::*;
pub use okx::{OkxAsyncRest, OkxAsyncWs, OkxRest, OkxWs};
pub use phemex::*;
pub use reqwest;
pub use rest::*;
pub use ws::*;
pub use xt::{XtSwapAsyncRest, XtSwapAsyncWs, XtSwapRest};
