use super::model::{
    default_currency, generate_signature, CancelOrderRsp, LeverageReq, PhemexSymbol, PlaceOrderReq,
    PlaceOrderRsp, PositionsResp, QueryPositionReq, Rsp, SetModeReq,
};
use super::{generate_symbol, prelude::*, OrderReq};
use crate::GET_PRODUCT_INFO;
use ex_core::*;
use serde::de::DeserializeOwned;
use std::time::{SystemTime, UNIX_EPOCH};
use ureq::Agent;
mod path {
    pub const ORDER: &str = "/g-orders";
    pub const LEVERAGE_PATH: &str = "/g-positions/leverage";
    pub const PRODUCT_INFO: &str = "/public/products";
    pub const POSITION_BY_SYMBOL: &str = "/g-accounts/positions";
    pub const CANCEL_ORDER: &str = "/g-orders/cancel";
    pub const SER_POS_MODE: &str = "/g-positions/switch-pos-mode-sync";
}
#[allow(dead_code)]
#[derive(Clone)]
pub struct PhemexSwapRest {
    pub(crate) base_url: Url,
    pub(crate) client: Agent,
    pub(crate) config: ExConfig,
}
fn rest_base_url(conf: &ExConfig) -> url::Url {
    let url = match (conf.is_testnet, conf.is_vip) {
        (true, Some(false)) => "https://testnet-api.phemex.com",
        (false, Some(false)) => "https://api.phemex.com",
        (false, Some(true)) => "https://vapi.phemex.com",
        _ => "https://api.phemex.com",
    };
    url.parse().unwrap()
}
impl PhemexSwapRest {
    pub fn new(config: ExConfig) -> Self {
        let base_url = rest_base_url(&config);
        let agent = common::agent::new_agent(
            base_url.host().unwrap().to_string(),
            config.proxy.as_deref(),
        );
        Self {
            base_url,
            client: agent,
            config,
        }
    }

    pub fn get_product_info(&self) -> Result<String, Error> {
        let rsp = self.req_get(path::PRODUCT_INFO)?;
        Ok(rsp)
    }
    pub(crate) fn req_get(&self, path: &str) -> Result<String, Error> {
        let url = self.base_url.join(path)?;
        let address = url.as_str();
        let body: String = self.client.get(address).call()?.into_string()?;
        Ok(body)
    }

    pub(crate) fn req<RSP: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        _params: &str,
        body: &str,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let mut query_string = String::new();
        if !_params.is_empty() {
            let json_value: serde_json::Value = serde_json::from_str(_params).unwrap();
            if let Some(json_object) = json_value.as_object() {
                for (key, value) in json_object {
                    let param = format!("{}={}", key, value.as_str().unwrap());
                    if !query_string.is_empty() {
                        query_string.push('&');
                    }
                    query_string.push_str(&param);
                }
            }
        }
        let mut url = self.base_url.join(path)?;
        if !query_string.is_empty() {
            url.set_query(Some("?"));
            url.set_query(Some(&query_string));
        }
        let mut req = self.client.request_url(method, &url);
        if required_auth {
            let epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("Failed to get duration since UNIX epoch");
            let expiry = (epoch.as_secs() + 60).to_string();
            let sign = generate_signature(
                path,
                &query_string,
                body,
                &expiry,
                self.config.secret.as_bytes(),
            );
            req = req.set("x-phemex-request-signature", &sign);
            req = req.set("x-phemex-access-token", &self.config.key);
            req = req.set("x-phemex-request-expiry", &expiry);
            req = req.set("Content-Type", "application/json");
        }

        let (status, rsp) = send_req(req, body)?;
        let rsp_body = body_str(rsp)?;
        if !status.is_success() {
            return Err(Error::new(&format!(
                "{method} {path} {query_string:?} {body} {status} {rsp_body}"
            )));
        }
        let rsp = sonic_rs::from_str::<Rsp>(&rsp_body)?;
        if let Some(code) = rsp.code {
            if code != 0 {
                return Err(Error::new(&format!(
                    "{method} {path} {query_string:?} {body} {rsp_body}",
                )));
            }
        }
        let json = rsp.data.unwrap_or_default();
        let json: &str = json.get();
        sonic_rs::from_str::<RSP>(json).map_err(|err| {
            Error::new(&format!(
                "{method} {path} {query_string:?} {body} {err} {json}"
            ))
        })
    }
    ///取消订单,依据orderid和仓位方向
    pub fn cancel_order_by_pos(
        &self,
        symbol: Symbol,
        order_id: OrderId,
        pos_side: PosSide,
    ) -> Result<(), Error> {
        let requ = OrderReq::new(symbol, order_id.to_string(), pos_side);
        let param = sonic_rs::to_string(&requ)?;
        let _: CancelOrderRsp = self.req("DELETE", path::CANCEL_ORDER, &param, "", true)?;
        Ok(())
    }
}

impl MarketBase for PhemexSwapRest {
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let products_map = &GET_PRODUCT_INFO.perp_products_map;
        #[allow(clippy::iter_kv_map)]
        let markets: Vec<Market> = products_map
            .clone()
            .into_iter()
            .map(|(_, value)| value.into())
            .collect();
        Ok(markets)
    }
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let products_map: &std::collections::HashMap<String, super::PerpProduct> =
            &GET_PRODUCT_INFO.perp_products_map;
        let _symbol = PhemexSymbol(symbol.clone()).to_string();
        let target_symbol = generate_symbol(_symbol)?;
        let market = products_map
            .get(&target_symbol)
            .cloned()
            .ok_or_else(|| Error::new("Symbol not found"))?
            .into();
        Ok(market)
    }
}
impl OrderBase for PhemexSwapRest {
    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = PlaceOrderReq::from(&order, params)?;
        let rsp: PlaceOrderRsp =
            self.req("POST", path::ORDER, "", &sonic_rs::to_string(&req)?, true)?;
        order.order_id = rsp.order_id;
        order.posted_ns = common::time_ns();
        log::info!("post order: {:?}", order);
        Ok(order)
    }
}
impl AccountBase for PhemexSwapRest {
    //如果是单向持仓,需要先设置为双向持仓再设置杠杆
    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        let req = LeverageReq::new(symbol, leverage);
        let req = sonic_rs::to_string(&req)?;
        let _res: RawValue = self.req("PUT", path::LEVERAGE_PATH, &req, "", true)?;
        Ok(Market::MAX_NOTIONAL)
    }
    fn get_account(&self) -> Result<Account, Error> {
        let param = sonic_rs::to_string(&QueryPositionReq {
            currency: default_currency(),
        })?;
        let resp: PositionsResp = self.req("GET", path::POSITION_BY_SYMBOL, &param, "", true)?;
        Ok(resp.account.convert(resp.positions))
    }
    ///这个是获取成交记录
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let param = sonic_rs::to_string(&QueryPositionReq {
            currency: default_currency(),
        })?;
        let _resp: PositionsResp = self.req("GET", path::POSITION_BY_SYMBOL, &param, "", true)?;
        let positions: Vec<Position> = Vec::new();
        Ok(positions)
    } //restful只能查成交记录
    fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
        let product_map: std::collections::HashMap<String, super::PerpProduct> =
            GET_PRODUCT_INFO.perp_products_map.clone();
        for (key, val) in product_map.iter() {
            if val.status == "Delisted" {
                continue;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
            let req: SetModeReq = SetModeReq::new(key.to_string(), in_dual_side);
            let param: String = sonic_rs::to_string(&req)?;
            let _resp: String = self.req("PUT", path::SER_POS_MODE, &param, "", true)?;
            log::info!("set mode success : {}", key);
        }
        Ok(()) // 如果循环结束且没有发生错误，返回成功
    }
}
#[derive(Clone)]
pub struct PhemexSwapAsyncRest {
    pub(crate) base_url: Url,
    pub(crate) client: Client,
    pub(crate) config: ExConfig,
}
impl PhemexSwapAsyncRest {
    pub fn new(config: ExConfig) -> Self {
        let base_url = rest_base_url(&config);
        Self {
            base_url,
            client: new_async_rest_client(None, None),
            config,
        }
    }
    #[inline]
    async fn req<RSP: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        _params: &str,
        body: &str,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let mut query_string = String::new();
        if !_params.is_empty() {
            let json_value: serde_json::Value = serde_json::from_str(_params).unwrap();
            if let Some(json_object) = json_value.as_object() {
                for (key, value) in json_object {
                    let param = format!("{}={}", key, value.as_str().unwrap());
                    if !query_string.is_empty() {
                        query_string.push('&');
                    }
                    query_string.push_str(&param);
                }
            }
        }
        let mut url = self.base_url.join(path)?;
        if !query_string.is_empty() {
            url.set_query(Some("?"));
            url.set_query(Some(&query_string));
        }
        let mut req: reqwest::RequestBuilder = self.client.request(method, url);
        if required_auth {
            let epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("Failed to get duration since UNIX epoch");
            let expiry = (epoch.as_secs() + 60).to_string();
            let sign = generate_signature(
                path,
                &query_string,
                body,
                &expiry,
                self.config.secret.as_bytes(),
            );
            req = req.header("x-phemex-request-signature", &sign);
            req = req.header("x-phemex-access-token", &self.config.key);
            req = req.header("x-phemex-request-expiry", &expiry);
            req = req.header("Content-Type", "application/json");
        }
        if !body.is_empty() {
            req = req.body(body.to_owned());
        }
        let rsp = req.send().await?;
        let status = rsp.status();
        let body = rsp.bytes().await?;
        let text = String::from_utf8_lossy(&body);
        if !status.is_success() {
            let text = String::from_utf8_lossy(&body);
            return Err(Error::new(&format!("Http status {} {}", status, text)));
        }
        let rsp = sonic_rs::from_str::<Rsp>(&text)?;
        let json = rsp.data.unwrap_or_default();
        let json: &str = json.get();
        sonic_rs::from_str::<RSP>(json).map_err(common::Error::from)
    }
    pub async fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = PlaceOrderReq::from(&order, params)?;
        let rsp: PlaceOrderRsp = self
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
        log::info!("post order: {:?}", order);
        Ok(order)
    }
}
impl AsyncRest for PhemexSwapAsyncRest {
    fn exchange(&self) -> Exchange {
        todo!()
    }

    async fn server_time(&self) -> Result<u64, Error> {
        todo!()
    }

    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        todo!()
    }

    async fn get_user_id(&self) -> Result<u64, Error> {
        todo!()
    }

    async fn get_account(&self) -> Result<Account, Error> {
        todo!()
    }

    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        todo!()
    }

    async fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = PlaceOrderReq::from(&order, params)?;
        let rsp: PlaceOrderRsp = self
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
        log::info!("post order: {:?}", order);
        Ok(order)
    }
}
#[cfg(test)]
mod tests {
    use crate::PhemexSwapAsyncRest;
    use common::init_logger;
    use ex_core::{
        ExConfig, Exchange, Order, OrderType, PosSide, PostOrderParams, Side, Symbol, TimeInForce,
    };
    use rust_decimal::Decimal;
    #[tokio::test]
    #[ignore = "reason"]
    pub async fn test_post_order() {
        init_logger();
        let exchange = Exchange::PhemexSwap;
        let client_id = exchange.create_client_id(None);
        let symbol = Symbol::new("W");
        let order: Order = Order {
            exchange,
            symbol,
            side: Side::Buy,
            price: Some(Decimal::new(150_i64, 2)),
            amount: Decimal::new(5, 0),
            typ: OrderType::Limit,
            time_in_force: TimeInForce::IOC,
            position_side: PosSide::Long,
            custom_order_id: Some(client_id.clone()),
            ..Default::default()
        };

        let conf: ExConfig = ExConfig {
            ..Default::default()
        };

        let rest = PhemexSwapAsyncRest::new(conf);
        let result = rest
            .post_order(
                order,
                Some(PostOrderParams {
                    forbid_cookie: false,
                    is_dual_side: false,
                    leverage: 10,
                    take_profit: None,
                    stop_loss: None,
                    price_match: None,
                    ..Default::default()
                }),
            )
            .await;
        assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());
    }
}
