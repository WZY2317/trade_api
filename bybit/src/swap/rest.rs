use chrono::Utc;
use ureq::Agent;

use base::rest::*;
use ex_core::{rest::new_async_rest_client, AsyncRest};

use super::model::{
    generate_signature, AccountInfo, AccountReq, AccountType, AllMarkets, ByBitMarket,
    BybitOrderReq, BybitOrderRsp, BybitSymbol, BybitTicker, BybitTickerData, CancelReq,
    CategoryType, LeverageReq, MarketReq, PositionList, PositionReq, SetPosModeReq, TickerReq,
    GET_PRODUCT_INFO,
};
use super::prelude::*;

const RECV_WINDOW: &str = "8000";
mod path {
    pub const ORDER: &str = "/v5/order/create";
    pub const POSITIONS: &str = "/v5/position/list";
    pub const MODE: &str = "/v5/position/switch-mode";
    pub const LEVERAGE: &str = "/v5/position/set-leverage";
    pub const ACCOUNT: &str = "/v5/account/wallet-balance";
    pub const MARKET: &str = "/v5/market/instruments-info";
    pub const CANCEL: &str = "/v5/order/cancel";
    pub const TICKERS: &str = "/v5/market/tickers?category=linear";
}
#[allow(dead_code)]
#[derive(Clone)]
pub struct BybitSwapRest {
    base_url: Url,
    client: Agent,
    config: ExConfig,
}

impl BybitSwapRest {
    fn base_url(config: &ExConfig) -> url::Url {
        let url = if config.is_testnet {
            "https://api-testnet.bybit.com/v5/"
        } else {
            "https://api.bybit.com/v5/"
        };
        Url::parse(url).unwrap()
    }

    pub fn new(config: ExConfig) -> Self {
        let base_url = Self::base_url(&config);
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
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct Rsp {
    ret_code: i32,
    #[allow(dead_code)]
    ret_msg: String,
    result: RawValue,
}

#[allow(dead_code)]
impl BybitSwapRest {
    pub fn get_product_info(&self) -> Result<AllMarkets, Error> {
        let req = MarketReq::new(None);
        let exchanges_info: AllMarkets = self.req(
            Method::GET,
            path::MARKET,
            &sonic_rs::to_string(&req)?,
            "",
            false,
        )?;
        Ok(exchanges_info)
    }
    pub fn get_product_info_by_symbol(&self, symbol: Symbol) -> Result<ByBitMarket, Error> {
        let ex_symbol = match GET_PRODUCT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(product_info) => product_info.symbol,
            None => {
                return Err(Error::new("Symbol not found"));
            }
        };
        let req = MarketReq::new(Some(ex_symbol));
        let exchanges_info: AllMarkets = self.req(
            Method::GET,
            path::MARKET,
            &sonic_rs::to_string(&req)?,
            "",
            false,
        )?;
        Ok(exchanges_info.list[0].clone())
    }
    ///获取ticker的列表,带有资金费率的
    pub fn get_tickers(&self) -> Result<Vec<BybitTicker>, Error> {
        let tickers: BybitTickerData = self.req(Method::GET, path::TICKERS, "", "", false)?;
        Ok(tickers.list)
    }
    pub fn get_tickers_symbol(&self, symbol: Symbol) -> Result<BybitTicker, Error> {
        let ex_symbol = match GET_PRODUCT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(product_info) => product_info.symbol,
            None => {
                return Err(Error::new("Symbol not found"));
            }
        };
        let req = TickerReq {
            category: CategoryType::Linear,
            symbol: ex_symbol,
        };
        let tickers: BybitTickerData = self.req(
            Method::GET,
            path::TICKERS,
            &sonic_rs::to_string(&req)?,
            "",
            false,
        )?;
        Ok(tickers.list[0].clone())
    }
    pub fn req<T: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        params: &str,
        body: &str,
        required_auth: bool,
    ) -> Result<T, Error> {
        let mut query_string = String::new();
        if !params.is_empty() {
            let json_value: serde_json::Value = serde_json::from_str(params).unwrap();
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
        let mut req = self.client.request_url(method.as_ref(), &url);
        if required_auth {
            let in_ms = Utc::now().timestamp_millis().to_string();
            let sign = generate_signature(
                &in_ms,
                &self.config.key,
                RECV_WINDOW, //当错误码是10002的时候,表示recv_window 太小,适当调大recv_window的值,也就是网络太差了
                &query_string,
                self.config.secret.as_bytes(),
                method.clone(),
                body,
            );
            if method == Method::POST {
                req = req.set("X-BAPI-API-KEY", &self.config.key);
                req = req.set("X-BAPI-SIGN", &sign);
                req = req.set("X-BAPI-SIGN-TYPE", "2");
                req = req.set("X-BAPI-TIMESTAMP", &in_ms);
                req = req.set("X-BAPI-RECV-WINDOW", RECV_WINDOW);
                req = req.set("Content-Type", "application/json");
            } else if method == Method::GET {
                req = req.set("X-BAPI-SIGN", &sign);
                req = req.set("X-BAPI-API-KEY", &self.config.key);
                req = req.set("X-BAPI-SIGN-TYPE", "2");
                req = req.set("X-BAPI-TIMESTAMP", &in_ms);
                req = req.set("X-BAPI-RECV-WINDOW", RECV_WINDOW);
            }
        }

        let rsp = req_get_resp::<Rsp>(req, body)?;
        if rsp.ret_code != 0 {
            return Err(Error::new(&format!("{method} {path} {rsp:?}",)));
        }
        let json = rsp.result.get();
        sonic_rs::from_str::<T>(json)
            .map_err(|err| Error::new(&format!("{method} {path} {query_string} {err}{json}")))
    }
}

impl ExchangeBase for BybitSwapRest {}

impl MarketBase for BybitSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        #[derive(Deserialize)]
        struct Rsp {
            #[serde(rename = "timeNano")]
            time_nano: String,
        }
        let nano = self
            .req::<Rsp>(Method::GET, "market/time", "", "", false)?
            .time_nano;
        Ok(nano.parse::<u64>()? / (1000 * 1000))
    }
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let market = match GET_PRODUCT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(market_info) => market_info,
            None => return Err(Error::new("symbol not found")),
        };
        Ok(market.into())
    }
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let req = MarketReq::new(None);
        let exchanges_info: AllMarkets = self.req(
            Method::GET,
            path::MARKET,
            &sonic_rs::to_string(&req)?,
            "",
            false,
        )?;
        Ok(exchanges_info
            .list
            .iter()
            .map(|market| market.into())
            .collect())
    }
}

impl AccountBase for BybitSwapRest {
    fn get_account(&self) -> Result<Account, Error> {
        let req = AccountReq {
            account_type: AccountType::default(),
            coin: None,
        };
        let account_info: AccountInfo = self.req(
            Method::GET,
            path::ACCOUNT,
            &sonic_rs::to_string_pretty(&req)?,
            "",
            true,
        )?;

        Ok(account_info.list[0].clone().into())
    }
    fn get_user_id(&self) -> Result<u64, Error> {
        unimplemented!("")
    }
    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        let multi = GET_PRODUCT_INFO
            .base_and_remote
            .get(&symbol)
            .cloned()
            .unwrap()
            .symbol
            .multiplier;
        let req = LeverageReq {
            category: CategoryType::default(),
            symbol: BybitSymbol {
                multiplier: multi,
                base_coin: symbol.base,
                quote_coin: symbol.quote,
            },
            buy_leverage: leverage.to_string(),
            sell_leverage: leverage.to_string(),
        };
        let _rsp: RawValue = self.req(
            Method::POST,
            path::LEVERAGE,
            "",
            &sonic_rs::to_string(&req)?,
            true,
        )?;
        Ok(Market::MAX_NOTIONAL)
    }
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let req = PositionReq {
            category: CategoryType::default(),
            symbol: None,
            settle_coin: Some(String::from("USDT")),
        };
        let positions_info: PositionList = self.req(
            Method::GET,
            path::POSITIONS,
            &sonic_rs::to_string(&req)?,
            "",
            true,
        )?;
        let positions: Result<Vec<Position>, Error> = match positions_info.list {
            Some(list) => list
                .into_iter()
                .map(|bybit_position| bybit_position.into())
                .collect(),
            None => Ok(Vec::new()), // Return an empty vector if `list` is `None`
        };
        positions
    }
    fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
        let req = SetPosModeReq {
            category: CategoryType::default(),
            symbol: None,
            coin: Some(QuoteCcy::USDT),
            mode: if in_dual_side { 3u16 } else { 0u16 },
        };
        let _rsp: RawValue = self.req(
            Method::POST,
            path::MODE,
            "",
            &sonic_rs::to_string(&req)?,
            true,
        )?;
        Ok(())
    }
}

impl OrderBase for BybitSwapRest {
    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = BybitOrderReq::from(&order, params)?;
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
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let ex_symbol = match GET_PRODUCT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(info) => info.symbol,
            None => return Err(Error::new("symbol not found")),
        };
        let cancel_req = CancelReq {
            category: CategoryType::default(),
            symbol: ex_symbol.to_string(),
            order_id: order_id.to_string(),
        };
        self.req::<()>(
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
#[allow(dead_code)]
pub struct BybitSwapAsyncRest {
    pub(crate) base_url: Url,
    pub(crate) client: Client,
    pub(crate) config: ExConfig,
}
impl BybitSwapAsyncRest {
    pub async fn get_tickers(&self) -> Result<Vec<BybitTicker>, Error> {
        let tickers: BybitTickerData = self.req(Method::GET, path::TICKERS, "", "", false).await?;
        Ok(tickers.list)
    }
    pub async fn get_product_info_by_symbol(&self, symbol: Symbol) -> Result<ByBitMarket, Error> {
        let ex_symbol = match GET_PRODUCT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(product_info) => product_info.symbol,
            None => {
                return Err(Error::new("Symbol not found"));
            }
        };
        let req = MarketReq::new(Some(ex_symbol));
        let exchanges_info: AllMarkets = self
            .req(
                Method::GET,
                path::MARKET,
                &sonic_rs::to_string(&req)?,
                "",
                false,
            )
            .await?;
        Ok(exchanges_info.list[0].clone())
    }
    pub async fn get_tickers_by_symbol(&self, symbol: Symbol) -> Result<BybitTicker, Error> {
        let ex_symbol = match GET_PRODUCT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(product_info) => product_info.symbol,
            None => {
                return Err(Error::new("Symbol not found"));
            }
        };
        let req = TickerReq {
            category: CategoryType::Linear,
            symbol: ex_symbol,
        };
        let tickers: BybitTickerData = self
            .req(
                Method::GET,
                path::TICKERS,
                &sonic_rs::to_string(&req)?,
                "",
                false,
            )
            .await?;
        Ok(tickers.list[0].clone())
    }
    #[allow(dead_code)]
    fn base_url(config: &ExConfig) -> url::Url {
        let url = if config.is_testnet {
            "https://api-testnet.bybit.com/v5/"
        } else {
            "https://api.bybit.com/v5/"
        };
        Url::parse(url).unwrap()
    }
    #[allow(dead_code)]
    pub fn new(config: ExConfig) -> Self {
        let base_url = Self::base_url(&config);
        Self {
            base_url,
            client: new_async_rest_client(None, config.proxy.as_deref()),
            config,
        }
    }
    #[inline]
    #[allow(dead_code)]
    pub async fn req<T: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        params: &str,
        body: &str,
        required_auth: bool,
    ) -> Result<T, Error> {
        let mut query_string = String::new();
        if !params.is_empty() {
            let json_value: serde_json::Value = serde_json::from_str(params).unwrap();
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
        let mut req = self.client.request(method.clone(), url);
        if required_auth {
            let in_ms = Utc::now().timestamp_millis().to_string();
            let sign = generate_signature(
                &in_ms,
                &self.config.key,
                RECV_WINDOW, //当错误码是10002的时候,表示recv_window 太小,适当调大recv_window的值,也就是网络太差了
                &query_string,
                self.config.secret.as_bytes(),
                method.clone(),
                body,
            );
            if method == Method::POST {
                req = req.header("X-BAPI-API-KEY", &self.config.key);
                req = req.header("X-BAPI-SIGN", &sign);
                req = req.header("X-BAPI-SIGN-TYPE", "2");
                req = req.header("X-BAPI-TIMESTAMP", &in_ms);
                req = req.header("X-BAPI-RECV-WINDOW", &RECV_WINDOW.to_string());
                req = req.header("Content-Type", "application/json");
            } else if method == Method::GET {
                req = req.header("X-BAPI-SIGN", &sign);
                req = req.header("X-BAPI-API-KEY", &self.config.key);
                req = req.header("X-BAPI-SIGN-TYPE", "2");
                req = req.header("X-BAPI-TIMESTAMP", &in_ms);
                req = req.header("X-BAPI-RECV-WINDOW", &RECV_WINDOW.to_string());
            }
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
        let json = rsp.result.get();
        sonic_rs::from_str::<T>(json)
            .map_err(|err| Error::new(&format!("{method} {path} {query_string} {err} {json}")))
    }
}

impl AsyncRest for BybitSwapAsyncRest {
    async fn post_order(
        &self,
        mut order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = BybitOrderReq::from(&order, _params)?;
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
    async fn cancel_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        let ex_symbol = match GET_PRODUCT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(info) => info.symbol,
            None => return Err(Error::new("symbol not found")),
        };
        let cancel_req = CancelReq {
            category: CategoryType::default(),
            symbol: ex_symbol.to_string(),
            order_id: order_id.to_string(),
        };
        self.req::<()>(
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
        unimplemented!()
    }
    async fn server_time(&self) -> Result<u64, Error> {
        #[derive(Deserialize)]
        struct Rsp {
            #[serde(rename = "timeNano")]
            time_nano: String,
        }
        let nano = self
            .req::<Rsp>(Method::GET, "market/time", "", "", false)
            .await?
            .time_nano;
        Ok(nano.parse::<u64>()? / (1000 * 1000))
    }
    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        unimplemented!()
    }
    async fn get_user_id(&self) -> Result<u64, Error> {
        unimplemented!()
    }
    async fn get_account(&self) -> Result<Account, Error> {
        let req = AccountReq {
            account_type: AccountType::default(),
            coin: None,
        };
        let account_info: AccountInfo = self
            .req(
                Method::GET,
                path::ACCOUNT,
                &sonic_rs::to_string_pretty(&req)?,
                "",
                true,
            )
            .await?;
        Ok(account_info.list[0].clone().into())
    }
    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let req = PositionReq {
            category: CategoryType::default(),
            symbol: None,
            settle_coin: Some(String::from("USDT")),
        };
        let positions_info: PositionList = self
            .req(
                Method::GET,
                path::POSITIONS,
                &sonic_rs::to_string(&req)?,
                "",
                true,
            )
            .await?;
        let positions: Result<Vec<Position>, Error> = match positions_info.list {
            Some(list) => list
                .into_iter()
                .map(|bybit_position| bybit_position.into())
                .collect(),
            None => Ok(Vec::new()), // Return an empty vector if `list` is `None`
        };
        positions
    }
    async fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        let multi = GET_PRODUCT_INFO
            .base_and_remote
            .get(&symbol)
            .cloned()
            .unwrap()
            .symbol
            .multiplier;
        let req = LeverageReq {
            category: CategoryType::default(),
            symbol: BybitSymbol {
                multiplier: multi,
                base_coin: symbol.base,
                quote_coin: symbol.quote,
            },
            buy_leverage: leverage.to_string(),
            sell_leverage: leverage.to_string(),
        };
        let _rsp: RawValue = self
            .req(
                Method::POST,
                path::LEVERAGE,
                "",
                &sonic_rs::to_string(&req)?,
                true,
            )
            .await?;
        Ok(Market::MAX_NOTIONAL)
    }
}
