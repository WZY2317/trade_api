use crate::spot::model::*;
use crate::swap::model::{BybitOrderReq, BybitOrderRsp, CancelReq, CategoryType};
use crate::swap::{BybitSwapAsyncRest, BybitSwapRest};
use common::Error;
use ex_core::{AsyncRest, ExConfig, Exchange, Method, Order, OrderBase, PostOrderParams, Symbol};
use std::ops::Deref;
pub mod path {
    pub const SPOT_TICKER: &str = "/v5/market/tickers?category=spot";
    pub const INSTRUMETS_INFO: &str = "/v5/market/instruments-info?category=spot";
    pub const TICKER_SYMBOL: &str = "/v5/market/tickers";
    pub const ORDER: &str = "/v5/order/create";
    pub const CANCEL: &str = "/v5/order/cancel";
    pub const HEDGE_MODE: &str = "/v5/account/set-hedging-mode";
}
pub struct BybitSpotRest(BybitSwapRest);
impl Deref for BybitSpotRest {
    type Target = BybitSwapRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl BybitSpotRest {
    pub fn new(config: ExConfig) -> Self {
        Self(BybitSwapRest::new(config))
    }
    pub fn get_spot_tickers(self) -> Result<Vec<BybitSpotTicker>, Error> {
        let tickers: BybitTickersData = self.req(Method::GET, path::SPOT_TICKER, "", "", false)?;
        Ok(tickers.list)
    }
    pub fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<BybitSpotTicker, Error> {
        let req = SymbolReq::new(symbol)?;
        let ticker: BybitTickersData = self.req(
            Method::GET,
            path::TICKER_SYMBOL,
            &sonic_rs::to_string(&req)?,
            "",
            false,
        )?;
        if let Some(first_ticker) = ticker.list.first().cloned() {
            Ok(first_ticker)
        } else {
            Err(Error::new("symbol not found"))
        }
    }
    pub fn get_instruments_spot_info(self) -> Result<Vec<BybitSpotInfo>, Error> {
        let info: BybitSpotInstrumentsInfos =
            self.req(Method::GET, path::INSTRUMETS_INFO, "", "", false)?;
        Ok(info.list)
    }
    pub fn set_hedging_mode(self, is_hedge: bool) -> Result<(), Error> {
        let param = HedgeMode {
            set_hedging_mode: if is_hedge {
                "ON".to_string()
            } else {
                "OFF".to_string()
            },
        };
        self.req::<()>(
            Method::POST,
            path::HEDGE_MODE,
            &sonic_rs::to_string(&param)?,
            "",
            true,
        )?;
        Ok(())
    }
}

impl OrderBase for BybitSpotRest {
    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = BybitOrderReq::from_spot_order(&order, params)?;
        let rsp: BybitOrderRsp = self.req(
            Method::POST,
            path::ORDER,
            "",
            &sonic_rs::to_string(&req)?,
            true,
        )?;
        order.order_id = rsp.order_id;
        order.posted_ns = common::time_ns();
        Ok(order)
    }
    fn cancel_order(
        &self,
        symbol: ex_core::Symbol,
        order_id: ex_core::OrderId,
    ) -> Result<(), Error> {
        let ex_symbol = match GET_SPOT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(info) => info.symbol,
            None => return Err(Error::new("symbol not found")),
        };
        let cancel_req = CancelReq {
            category: CategoryType::Spot,
            symbol: ex_symbol.to_string(),
            order_id: order_id.to_string(),
        };
        let _: CancelRsp = self.req(
            Method::POST,
            path::CANCEL,
            "",
            &sonic_rs::to_string(&cancel_req)?,
            true,
        )?;
        Ok(())
    }
}
#[derive(Clone)]
pub struct BybitSpotAsyncRest(BybitSwapAsyncRest);
impl Deref for BybitSpotAsyncRest {
    type Target = BybitSwapAsyncRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl BybitSpotAsyncRest {
    pub async fn get_tickers_by_symbol(&self, symbol: Symbol) -> Result<BybitSpotTicker, Error> {
        let req = SymbolReq::new(symbol)?;
        let ticker: BybitTickersData = self
            .req(
                Method::GET,
                path::TICKER_SYMBOL,
                &sonic_rs::to_string(&req)?,
                "",
                false,
            )
            .await?;
        println!("ssss");
        if let Some(first_ticker) = ticker.list.first().cloned() {
            Ok(first_ticker)
        } else {
            Err(Error::new("symbol not found"))
        }
    }
    pub fn new(config: ExConfig) -> Self {
        Self(BybitSwapAsyncRest::new(config))
    }
}
impl AsyncRest for BybitSpotAsyncRest {
    async fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = BybitOrderReq::from_spot_order(&order, params)?;
        let rsp: BybitOrderRsp = self
            .req(
                Method::POST,
                path::ORDER,
                "",
                &sonic_rs::to_string(&req)?,
                true,
            )
            .await?;
        order.order_id = rsp.order_id;
        order.posted_ns = common::time_ns();
        Ok(order)
    }
    async fn cancel_order(
        &self,
        symbol: ex_core::Symbol,
        order_id: ex_core::OrderId<'_>,
    ) -> Result<(), Error> {
        let ex_symbol = match GET_SPOT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(info) => info.symbol,
            None => return Err(Error::new("symbol not found")),
        };
        let cancel_req = CancelReq {
            category: CategoryType::Spot,
            symbol: ex_symbol.to_string(),
            order_id: order_id.to_string(),
        };
        let _: CancelRsp = self
            .req(
                Method::POST,
                path::CANCEL,
                "",
                &sonic_rs::to_string(&cancel_req)?,
                true,
            )
            .await?;
        Ok(())
    }
    fn exchange(&self) -> Exchange {
        Exchange::BybitSpot
    }

    async fn server_time(&self) -> Result<u64, Error> {
        todo!()
    }

    async fn get_fundings(&self) -> Result<Vec<ex_core::Funding>, Error> {
        todo!()
    }

    async fn get_user_id(&self) -> Result<u64, Error> {
        todo!()
    }

    async fn get_account(&self) -> Result<ex_core::Account, Error> {
        todo!()
    }

    async fn get_positions(&self) -> Result<Vec<ex_core::Position>, Error> {
        todo!()
    }
}
