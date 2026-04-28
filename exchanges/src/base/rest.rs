use super::*;

use aevo::{rest::AevoRest, rest_async::AevoRestAsync};
use bitget::BgSpotAsyncRest;
use bitmex::BitmexRest;
use coinw::CoinWRest;
pub use ex_core::rest::*;
use huobi::{HuobiSpotAsyncRest, HuobiSpotRest, HuobiSwapAsyncRest, HuobiSwapRest};
pub use reqwest::header::{self, HeaderValue, CONTENT_TYPE};
pub use reqwest::Client;
pub use reqwest::Method;
pub use std::time::Duration;

#[derive(Clone)]
pub struct Dummy;
impl ExchangeBase for Dummy {}
impl MarketBase for Dummy {}
impl AccountBase for Dummy {}
impl OrderBase for Dummy {}

#[derive(Clone)]
pub enum Rest {
    Dummy(Dummy),
    BinanceSwap(BinanceSwapRest),
    XtSwap(XtSwapRest),
    GateSwap(GateSwapRest),
    Okx(OkxRest),
    DydxSwap(DydxSwapRest),
    BitgetSwap(BitgetSwapRest),
    BitgetSpot(BitgetSpotRest),
    KucoinSwap(KucoinSwapRest),
    KucoinSpot(KucoinSpotRest),
    CoinexSwap(CoinexSwapRest),
    HuobiSwap(HuobiSwapRest),
    HuobiSpot(HuobiSpotRest),
    MexcSwap(MexcSwapRest),
    BybitSwap(BybitSwapRest),
    BinanceSpot(BinanceSpotRest),
    CoinexSpot(CoinexSpotRest),
    CoinW(CoinWRest),
    BitmexSwap(BitmexRest),
    BitmexSpot(BitmexRest),
    Aevo(AevoRest),
    Phemex(PhemexSwapRest),
}

impl Default for Rest {
    fn default() -> Self {
        Self::Dummy(Dummy)
    }
}

impl Rest {
    #[must_use]
    pub fn new(ex: Exchange, config: ExConfig) -> Rest {
        match ex {
            Exchange::BinanceSwap => Rest::BinanceSwap(BinanceSwapRest::new(config)),
            Exchange::XtSwap => Rest::XtSwap(XtSwapRest::new(config)),
            Exchange::GateSwap | Exchange::GateSpot => {
                Rest::GateSwap(GateSwapRest::new(ex, config))
            }
            Exchange::OkxSwap
            | Exchange::OkxFutures
            | Exchange::OkxSpot
            | Exchange::OkxMargin
            | Exchange::OkxOption => Rest::Okx(OkxRest::new(ex, config)),
            Exchange::CoinWSpot => Rest::CoinW(CoinWRest::new(config, ex)),
            Exchange::DydxSwap => Rest::DydxSwap(DydxSwapRest::new(config)),
            Exchange::BitgetSwap => Rest::BitgetSwap(BitgetSwapRest::new(config)),
            Exchange::BitgetSpot => Rest::BitgetSpot(BitgetSpotRest::new(config)),
            Exchange::KucoinSwap => Rest::KucoinSwap(KucoinSwapRest::new(config)),
            Exchange::KucoinSpot => Rest::KucoinSpot(KucoinSpotRest::new(config)),
            Exchange::CoinexSwap => Rest::CoinexSwap(CoinexSwapRest::new(config)),
            Exchange::HuobiSwap => Rest::HuobiSwap(HuobiSwapRest::new(config)),
            Exchange::HuobiSpot => Rest::HuobiSpot(HuobiSpotRest::new(config)),
            Exchange::MexcSwap => Rest::MexcSwap(MexcSwapRest::new(config)),
            Exchange::BybitSwap => Rest::BybitSwap(BybitSwapRest::new(config)),
            Exchange::BinanceSpot => Rest::BinanceSpot(BinanceSpotRest::new(config)),
            Exchange::CoinexSpot => Rest::CoinexSpot(CoinexSpotRest::new(config)),
            Exchange::BitmexSwap => Rest::BitmexSwap(BitmexRest::new(config, Exchange::BitmexSwap)),
            Exchange::BitmexSpot => Rest::BitmexSpot(BitmexRest::new(config, Exchange::BitmexSpot)),
            Exchange::Aevo => Rest::Aevo(AevoRest::new(&config)),
            _ => unimplemented!(),
        }
    }
}

#[derive(Clone)]
pub enum AsyncRestImpl {
    CoinexSwap(CeSwapAsyncRest),
    CoinexSpot(CeSpotAsyncRest),
    BinanceSwap(BnSwapAsyncRest),
    BinanceSpot(BnSpotAsyncRest),
    XtSwap(XtSwapAsyncRest),
    GateSwap(GateSwapAsyncRest),
    Okx(OkxAsyncRest),
    HuobiSwap(HuobiSwapAsyncRest),
    HuobiSpot(HuobiSpotAsyncRest),
    BitgetSwap(BgSwapAsyncRest),
    BitgetSpot(BgSpotAsyncRest),
    Aevo(AevoRestAsync),
    PhemexSwap(PhemexSwapAsyncRest),
}

impl AsyncRestImpl {
    #[must_use]
    pub fn new(ex: Exchange, conf: ExConfig) -> AsyncRestImpl {
        match ex {
            Exchange::CoinexSwap => AsyncRestImpl::CoinexSwap(CeSwapAsyncRest::new(conf)),
            Exchange::CoinexSpot => AsyncRestImpl::CoinexSpot(CeSpotAsyncRest::new(conf)),
            Exchange::BinanceSwap => AsyncRestImpl::BinanceSwap(BnSwapAsyncRest::new(conf)),
            Exchange::BinanceSpot => AsyncRestImpl::BinanceSpot(BnSpotAsyncRest::new(conf)),
            Exchange::XtSwap => AsyncRestImpl::XtSwap(XtSwapAsyncRest::new(conf)),
            Exchange::GateSwap => AsyncRestImpl::GateSwap(GateSwapAsyncRest::new(conf)),
            Exchange::GateSpot => AsyncRestImpl::GateSwap(GateSwapAsyncRest::new_spot(conf)),
            Exchange::OkxSwap | Exchange::OkxSpot => {
                AsyncRestImpl::Okx(OkxAsyncRest::new(ex, conf))
            }
            Exchange::HuobiSwap => AsyncRestImpl::HuobiSwap(HuobiSwapAsyncRest::new(conf)),
            Exchange::HuobiSpot => AsyncRestImpl::HuobiSpot(HuobiSpotAsyncRest::new(conf)),
            Exchange::BitgetSwap => AsyncRestImpl::BitgetSwap(BgSwapAsyncRest::new(conf)),
            Exchange::BitgetSpot => AsyncRestImpl::BitgetSpot(BgSpotAsyncRest::new(conf)),
            Exchange::PhemexSwap => AsyncRestImpl::PhemexSwap(PhemexSwapAsyncRest::new(conf)),
            Exchange::Aevo => AsyncRestImpl::Aevo(AevoRestAsync::new(&conf)),
            _ => todo!("{ex}"),
        }
    }
}

pub trait NewRest {
    fn new_rest(self, conf: ExConfig) -> Rest;
}
impl NewRest for Exchange {
    fn new_rest(self, conf: ExConfig) -> Rest {
        Rest::new(self, conf)
    }
}

pub trait NewAsyncRest {
    fn new_rest_async(self, conf: ExConfig) -> AsyncRestImpl;
}
impl NewAsyncRest for Exchange {
    fn new_rest_async(self, conf: ExConfig) -> AsyncRestImpl {
        AsyncRestImpl::new(self, conf)
    }
}
