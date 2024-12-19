use crate::swap::rest::{BinanceRest, BnRest};

use super::model::*;
use super::swap::model::{
    BnSymbol, CancelOrderRequest, NewOrderRequest, OrderResponse, TrivialResponse, UM_SYMBOL,
};
use super::swap::rest::BinanceSwapRest;
use common::Error;
use ex_core::{
    AccountBase, ExConfig, Exchange, Order, OrderBase, OrderId, PostOrderParams, Symbol,
};
use std::ops::Deref;
use url::Url;

pub const EXCHANGE: Exchange = Exchange::BinancePm;

mod path {
    pub const UMORDER: &str = "/papi/v1/um/order";
    pub const PATH_UMEXCHANGE_INFO: &str = "/dapi/v1/exchangeInfo";
    pub const PATH_CMEXCHANGE_INFO: &str = "/papi/v1/cm/order";
    pub const ACCOUNT: &str = "/papi/v1/balance";
}
pub struct BinancePmSwapRest(BinanceSwapRest);
impl Deref for BinancePmSwapRest {
    type Target = BinanceSwapRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl BinancePmSwapRest {
    pub fn um_exchange_info(&self) -> Result<ExchangeInfo, Error> {
        let host: Url = "https://dapi.binance.com".parse().unwrap();
        let url = host.join(path::PATH_UMEXCHANGE_INFO)?;
        let address = url.as_str();
        let body: String = self.client.get(address).call()?.into_string()?;
        let info: ExchangeInfo = sonic_rs::from_str(&body)?;
        Ok(info)
    }
    pub fn new(config: ExConfig) -> Self {
        let url: Url = "https://papi.binance.com".parse().unwrap();
        Self(BinanceRest {
            host: BnRest::new(url.clone()),
            client: common::agent::new_agent(
                url.host().unwrap().to_string(),
                config.proxy.as_deref(),
            ),
            config,
        })
    }

    ///cm 为 永续币本位合约
    pub fn post_order_cm(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance  pm futures"));
        }
        let order_request = OrderRequest::new_cm_order(
            &order,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
        );
        log::debug!("post binance order: {:?}", &order_request);

        let order_resp: OrderResponse = self.post(path::PATH_CMEXCHANGE_INFO, &order_request)?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);

        log::info!("post_order {order:?}");

        Ok(order)
    }
    pub fn cancel_order_cm(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let symbol = UM_SYMBOL.get(&symbol.base).cloned().unwrap();
        let cancel_request = CancelOrderReq { symbol, order_id };
        let _: TrivialResponse =
            self.req_signed("DELETE", path::PATH_CMEXCHANGE_INFO, &cancel_request)?;
        Ok(())
    }
    pub fn get_account(&self) -> Result<Vec<PmAccountInfo>, Error> {
        let accounts = self.get_signed::<_, Vec<PmAccountInfo>>(path::ACCOUNT, &())?;
        Ok(accounts)
    }
}
impl OrderBase for BinancePmSwapRest {
    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        #[cfg(debug_assertions)]
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance  pm futures"));
        }

        let order_request = NewOrderRequest::new(
            &order,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
        );
        log::debug!("post binance order: {:?}", &order_request);

        let order_resp: OrderResponse = self.post(path::UMORDER, &order_request)?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);

        log::info!("post_order {order:?}");

        Ok(order)
    }
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let cancel_request = CancelOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
        };

        let _: TrivialResponse = self.req_signed("DELETE", path::UMORDER, &cancel_request)?;
        Ok(())
    }
}
impl AccountBase for BinancePmSwapRest {}
