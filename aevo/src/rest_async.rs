#![allow(unused)]

use crate::{
    common::{calc_auth_signature, current_nanos, current_secs, hash_string_to_u64, load_config},
    concat_strings, consts,
    eip712_order::{EIP712OrderSigner, UnsignedOrder},
    model::{
        AevoAccount, AevoFeeStructure, AevoFeeStructures, AevoRestFunding, AevoRestOrder,
        AevoRestOrderBook, AevoRestPositions, AevoServerTime, CancelAllOrdersResult,
        CancelOrderResult, HistoricalSettlementPrice, IndexPrice, IndexPriceHistory, Instrument,
        MarkPrice, TrivialResponse,
    },
    prelude::EXCHANGE,
    SWAP_SYMBOLS_TO_INSTRUMENTS,
};
use common::{error::ErrReason, Error};
use ex_core::{
    new_async_rest_client, Account, AsyncRest, BookTicker, CommissionRate, ExConfig, Exchange,
    Funding, Market, Order, OrderId, PlanOrder, Position, PostOrderParams, Side, Symbol, TpslArg,
    Transfer,
};
use rand::Rng;
use reqwest::{Client, Method};
use rust_decimal::Decimal;
use serde_json::json;
use std::{collections::HashMap, str::FromStr};

#[derive(Clone, Debug)]
pub struct AevoRestAsync {
    end_point: String,
    api_key: String,
    api_secret: String,
    agent: Client,
    order_signer: Option<EIP712OrderSigner>,
    symbol2instrument: HashMap<Symbol, Instrument>,
}

impl AevoRestAsync {
    pub fn new_with_config_path(config_path: &str) -> Self {
        let config = load_config(config_path);
        Self::new(&config)
    }

    pub fn new(config: &ExConfig) -> Self {
        let end_point = consts::AEVO_REST_END_POINT.to_string();
        let url = end_point.parse::<url::Url>().unwrap();
        let host = url.host().unwrap().to_string();
        let agent = new_async_rest_client(None, config.proxy.as_deref());
        let order_signer = match (&config.account, &config.signing_key) {
            (Some(acc), Some(key)) => Some(EIP712OrderSigner::new(acc, key)),
            _ => None,
        };

        AevoRestAsync {
            end_point,
            api_key: config.key.clone(),
            api_secret: config.secret.clone(),
            agent,
            order_signer,
            symbol2instrument: HashMap::new(),
        }
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/gettime
    pub(crate) async fn get_time(&self) -> Result<u64, reqwest::Error> {
        let resp = self.agent.get("/time").send().await?;
        Ok(resp.json::<AevoServerTime>().await?.timestamp)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getorderbook
    pub(crate) async fn get_order_book(
        &self,
        instrument_name: &str,
        depth: u32,
    ) -> Result<AevoRestOrderBook, reqwest::Error> {
        let mut params = HashMap::new();
        params.insert("instrument_name", instrument_name);
        let resp = self.agent.get("/orderbook").query(&params).send().await?;
        let mut order_book = resp.json::<AevoRestOrderBook>().await?;
        order_book.bids.truncate(depth as usize);
        order_book.asks.truncate(depth as usize);
        Ok(order_book)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getfunding
    pub(crate) async fn get_funding(
        &self,
        instrument_name: &str,
    ) -> Result<AevoRestFunding, reqwest::Error> {
        let mut params = HashMap::new();
        params.insert("instrument_name", instrument_name);
        let req = self.agent.get("/funding").query(&params);
        req.send().await?.json::<AevoRestFunding>().await
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getassets
    // Returns the list of active underlying assets.
    pub(crate) async fn get_assets(&self) -> Result<Vec<String>, reqwest::Error> {
        let url = concat_strings!(self.end_point, "/assets");
        let req = self.agent.get(&url);
        req.send().await?.json::<Vec<String>>().await
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getexpiries
    // Returns the expiry timestamps of derivatives of the given asset.
    pub(crate) async fn get_expiries(&self, asset: &str) -> Result<Vec<u64>, reqwest::Error> {
        let url = concat_strings!(self.end_point, "/expiries");
        let mut params = HashMap::new();
        params.insert("asset", asset);
        let req = self.agent.get(&url).query(&params);
        let expiries = req.send().await?.json::<Vec<String>>().await?;
        let expiries = expiries.into_iter().map(|s| s.parse().unwrap()).collect();
        Ok(expiries)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getindex
    // Returns the current index price of the given asset.
    pub(crate) async fn get_index(&self, asset: &str) -> Result<IndexPrice, reqwest::Error> {
        let url = concat_strings!(self.end_point, "/index");
        let mut params = HashMap::new();
        params.insert("asset", asset);
        let req = self.agent.get(&url).query(&params);
        req.send().await?.json::<IndexPrice>().await
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getindexhistory
    // Returns the historical index price for a given asset.
    pub(crate) async fn get_index_history(
        &self,
        asset: &str,
        resolution: u64,
        start_time: u64,
        end_time: u64,
        limit: u64,
    ) -> Result<Vec<IndexPrice>, reqwest::Error> {
        let url = concat_strings!(self.end_point, "/index-history");
        let resolution = resolution.to_string();
        let limit = limit.to_string();
        let start_time = start_time.to_string();
        let end_time = end_time.to_string();
        let params = HashMap::from([
            ("asset", asset),
            ("resolution", &resolution),
            ("limit", &limit),
            ("start_time", &start_time),
            ("end_time", &end_time),
        ]);
        let req = self.agent.get(&url).query(&params);
        let index_prices = req.send().await?.json::<IndexPriceHistory>().await?;
        Ok(index_prices.history)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getmarkhistory
    // Returns the historical mark prices for a given instrument.
    pub(crate) async fn get_mark_history(
        &self,
        instrument_name: &str,
        resolution: u64,
        limit: u64,
        start_time: u64,
        end_time: u64,
    ) -> Result<Vec<MarkPrice>, reqwest::Error> {
        let url = concat_strings!(self.end_point, "/mark-history");

        let mut params = HashMap::new();
        params.insert("instrument_name", instrument_name);
        let resolution = resolution.to_string();
        let limit = limit.to_string();
        let start_time = start_time.to_string();
        let end_time = end_time.to_string();
        params.insert("resolution", &resolution);
        params.insert("limit", &limit);
        params.insert("start_time", &start_time);
        params.insert("end_time", &end_time);

        let req = self.agent.get(&url).query(&params);
        let mark_prices = req.send().await?.json::<IndexPriceHistory>().await?;
        Ok(mark_prices.history)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getsettlementhistory
    // Returns the historical settlement prices for a given asset.
    pub(crate) async fn get_settlement_history(
        &self,
        asset: &str,
        start_time: u64,
        end_time: u64,
        limit: u64,
    ) -> Result<Vec<HistoricalSettlementPrice>, reqwest::Error> {
        let url = concat_strings!(self.end_point, "/settlement-history");

        let mut params = HashMap::new();
        if !asset.is_empty() {
            params.insert("asset", asset);
        }
        let start_time = start_time.to_string();
        let end_time = end_time.to_string();
        let limit_time = limit.to_string();
        params.insert("start_time", &start_time);
        params.insert("end_time", &end_time);
        params.insert("limit", &limit_time);

        let req = self.agent.get(&url).query(&params);
        let historical_settlement_prices = req
            .send()
            .await?
            .json::<Vec<HistoricalSettlementPrice>>()
            .await?;
        Ok(historical_settlement_prices)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getmarkets
    // Returns a list of instruments. If asset is not specified, the response will include all listed instruments.
    pub(crate) async fn get_instruments(
        &self,
        asset: &str,
        instrument_type: &str,
    ) -> Result<Vec<Instrument>, reqwest::Error> {
        let url = concat_strings!(self.end_point, "/markets");
        let mut params = HashMap::new();
        if !asset.is_empty() {
            params.insert("asset", asset);
        }
        if !instrument_type.is_empty() {
            params.insert("instrument_type", instrument_type);
        }
        let mut req = self.agent.get(&url).query(&params);
        req.send().await?.json::<Vec<Instrument>>().await
    }

    pub(crate) async fn get_fee_structures(&self) -> Result<AevoFeeStructures, common::Error> {
        self.get("/account").await
    }

    pub(crate) async fn set_leverage(
        &self,
        instrument_id: u64,
        leverage: u8,
    ) -> Result<(), common::Error> {
        let json = json!({"instrument": instrument_id, "leverage": leverage});
        let _: TrivialResponse = self.post("/account/leverage", json).await?;
        Ok(())
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getorders
    pub(crate) async fn get_orders(&self) -> Result<Vec<AevoRestOrder>, common::Error> {
        self.get("/orders").await
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/postorders
    pub(crate) async fn create_order(
        &self,
        symbol: Symbol,
        mut unsigned_order: UnsignedOrder,
    ) -> Result<AevoRestOrder, common::Error> {
        let inst = SWAP_SYMBOLS_TO_INSTRUMENTS.get(&symbol);
        if inst.is_none() {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }

        unsigned_order.instrument = inst.unwrap().instrument_id;
        unsigned_order.salt = rand::thread_rng().gen_range(100000..=999999);
        unsigned_order.timestamp = current_secs();

        let order = self
            .order_signer
            .as_ref()
            .ok_or_else(|| common::err!("no order signer"))?
            .sign(unsigned_order);
        self.post("/orders", order).await
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/deleteordersorderid
    pub(crate) async fn cancel_order(
        &self,
        order_id: &str,
    ) -> Result<CancelOrderResult, common::Error> {
        let path = concat_strings!("/orders/", order_id);
        self.delete(&path, "".to_string()).await
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getordersorderid
    pub(crate) async fn get_order(&self, order_id: &str) -> Result<AevoRestOrder, common::Error> {
        let path = concat_strings!("/orders/", order_id);
        self.get(&path).await
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/postordersorderid
    pub(crate) async fn edit_order(
        &self,
        symbol: Symbol,
        mut unsigned_order: UnsignedOrder,
    ) -> Result<AevoRestOrder, common::Error> {
        let inst = SWAP_SYMBOLS_TO_INSTRUMENTS.get(&symbol);
        if inst.is_none() {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }

        let path = concat_strings!("/orders/", unsigned_order.order_id);

        unsigned_order.instrument = inst.unwrap().instrument_id;
        unsigned_order.salt = rand::thread_rng().gen_range(100000..=999999);
        unsigned_order.timestamp = current_secs();

        let order = self
            .order_signer
            .as_ref()
            .ok_or_else(|| common::err!("no order signer"))?
            .sign(unsigned_order);
        self.post(&path, order).await
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/deleteordersall
    pub(crate) async fn cancel_all_orders(
        &self,
        asset: &str,
        instrument_type: &str,
    ) -> Result<CancelAllOrdersResult, common::Error> {
        let body = json!({"asset": asset, "instrument_type": instrument_type});
        self.delete("/orders-all", body).await
    }

    async fn get<T>(&self, path: &str) -> Result<T, common::Error>
    where
        T: serde::de::DeserializeOwned,
    {
        self.request(consts::GET, path, "".to_string()).await
    }

    async fn post<Body, T>(&self, path: &str, body: Body) -> Result<T, common::Error>
    where
        Body: serde::ser::Serialize,
        T: serde::de::DeserializeOwned,
    {
        self.request(consts::POST, path, body).await
    }

    async fn delete<Body, T>(&self, path: &str, body: Body) -> Result<T, common::Error>
    where
        Body: serde::ser::Serialize,
        T: serde::de::DeserializeOwned,
    {
        self.request(consts::DELETE, path, body).await
    }

    async fn request<Body, T>(
        &self,
        method: &str,
        path: &str,
        body: Body,
    ) -> Result<T, common::Error>
    where
        Body: serde::ser::Serialize,
        T: serde::de::DeserializeOwned,
    {
        let body = sonic_rs::to_string(&body)?;

        let ts = current_nanos();
        let auth_signature = calc_auth_signature(
            &self.api_key,
            ts,
            method,
            path,
            &body,
            self.api_secret.as_bytes(),
        );
        let url = concat_strings!(self.end_point, path);
        let method = Method::from_str(method).unwrap();
        let mut req = self
            .agent
            .request(method.clone(), url)
            .header(consts::AEVO_KEY, &self.api_key)
            .header(consts::AEVO_TIMESTAMP, &ts.to_string())
            .header(consts::AEVO_SIGNATURE, &auth_signature);
        #[cfg(debug_assertions)]
        {
            log::debug!("{:?}", req);
            if !body.is_empty() {
                log::debug!("Request body: {}", body);
            }
        }
        if !body.is_empty() {
            req = req.body(body);
            req = req.header("Content-Type", "application/json");
        }

        let rsp = req.send().await?;
        if !rsp.status().is_success() {
            let text = match rsp.text().await {
                Ok(text) => text,
                Err(err) => err.to_string(),
            };
            return Err(common::Error::new(&text));
        }

        #[cfg(debug_assertions)]
        for (name, value) in rsp.headers().iter() {
            log::debug!("Response header, [ {}: {:?} ]", name, value);
        }

        let rsp = rsp.text().await?;
        #[cfg(debug_assertions)]
        log::debug!("Response body: [ {:?} ]", rsp);
        sonic_rs::from_str(&rsp).map_err(|err| Error::new(&format!("{method} {path}? {rsp} {err}")))
    }
}

impl AsyncRest for AevoRestAsync {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    /// 获取服务器时间(ms)
    async fn server_time(&self) -> Result<u64, Error> {
        Ok(self.get_time().await?)
    }

    /* 行情相关 */
    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let instruments = self.get_instruments("", consts::PERPETUAL).await?;
        Ok(instruments.into_iter().map(|inst| inst.into()).collect())
    }

    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        todo!()
    }

    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let mut fundings = Vec::new();
        for inst in SWAP_SYMBOLS_TO_INSTRUMENTS.values() {
            fundings.push(self.get_funding(&inst.instrument_name).await?.into());
        }
        Ok(fundings)
    }

    async fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let inst = SWAP_SYMBOLS_TO_INSTRUMENTS.get(&symbol);
        if inst.is_none() {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }
        Ok(self
            .get_funding(&inst.unwrap().instrument_name)
            .await?
            .into())
    }

    /* private api */
    async fn get_user_id(&self) -> Result<u64, Error> {
        let account = self.get::<AevoAccount>("/account").await?;
        Ok(hash_string_to_u64(&account.account))
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getaccount
    async fn get_account(&self) -> Result<Account, Error> {
        Ok(self.get::<AevoAccount>("/account").await?.into())
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getpositions
    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let positions = self.get::<AevoRestPositions>("/positions").await?.positions;
        Ok(positions
            .into_iter()
            .map(|position| position.into())
            .collect())
    }

    async fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let fees = self.get_fee_structures().await?.fee_structures;
        let mut fees: Vec<AevoFeeStructure> = fees
            .into_iter()
            .filter(|fee| fee.asset == symbol.base)
            .collect();
        Ok(fees.remove(0).into())
    }

    async fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let orders = self.get_orders().await?;
        Ok(orders.into_iter().map(|order| order.into()).collect())
    }

    async fn is_dual_side(&self) -> Result<bool, Error> {
        Ok(false)
    }

    async fn post_order(
        &self,
        order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let inst = SWAP_SYMBOLS_TO_INSTRUMENTS.get(&order.symbol);
        if inst.is_none() {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }
        let symbol = order.symbol.clone();
        let order = self
            .create_order(symbol.clone(), {
                let unsigned_order: UnsignedOrder = order.into();

                if let Some(params) = params {
                    unsigned_order.set_close(&params, symbol.clone())?
                } else {
                    unsigned_order
                }
            })
            .await?;
        Ok(order.into())
    }

    async fn post_plan_order(
        &self,
        order: PlanOrder,
        _params: Option<PostOrderParams>,
    ) -> Result<PlanOrder, Error> {
        unimplemented!()
    }

    async fn set_position_tpsl(&self, symbol: Symbol, arg: TpslArg) -> Result<(), Error> {
        unimplemented!()
    }

    async fn cancel_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        self.cancel_order(order_id).await?;
        Ok(())
    }

    async fn cancel_plan_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        unimplemented!()
    }

    async fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        unimplemented!()
    }

    async fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        let inst = SWAP_SYMBOLS_TO_INSTRUMENTS.get(&symbol);
        if inst.is_none() {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }
        self.set_leverage(inst.unwrap().instrument_id, leverage)
            .await?;
        Ok(inst.unwrap().max_notional_value)
    }
}

#[cfg(test)]
mod tests {
    use super::consts;
    use ethers::types::U256;
    use ex_core::{AsyncRest, Order, Side, Symbol};
    use rust_decimal::prelude::FromPrimitive;
    use rust_decimal::Decimal;
    use tokio::runtime::Runtime;

    use crate::{
        common::scale_f64, eip712_order::UnsignedOrder, prelude::EXCHANGE,
        rest_async::AevoRestAsync,
    };

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_post_order() {
        env_logger::builder()
            .filter_level(log::LevelFilter::Debug)
            .init();

        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let mut aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);

            let order = Order {
                exchange: EXCHANGE,
                symbol: Symbol::new(consts::ETH),
                price: Some(Decimal::from_f64(2985.0).unwrap()),
                amount: Decimal::from_f64(0.01).unwrap(),
                side: Side::Buy,
                reduce_only: true,
                ..Default::default()
            };
            let order = aevo.post_order(order, None).await;
            println!("{:?}", order);
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_open_orders() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let mut aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let orders = aevo.get_open_orders().await;
            if let Ok(orders) = orders {
                println!("{:?}", orders);
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn tesg_get_markets() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let mut aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let market = aevo.get_markets().await;
            if let Ok(market) = market {
                println!("{:?}", market);
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_assets() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let assets = aevo.get_assets().await;
            assert!(assets.is_ok());
            println!("assets: {:?}", assets.unwrap());
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_expires() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let expires = aevo.get_expiries(consts::ETH).await;
            assert!(expires.is_ok());
            println!("expires: {:?}", expires.unwrap());
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_index() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let index_price = aevo.get_index(consts::ETH).await;
            assert!(index_price.is_ok());
            println!("index_price: {:?}", index_price.unwrap());
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_index_history() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let index_histories = aevo
                .get_index_history(
                    consts::ETH,
                    30,
                    1672531200000000000,
                    1675036800000000000,
                    10,
                )
                .await;
            match index_histories {
                Ok(index_histories) => {
                    println!("index_histories: {:?}", index_histories);
                }
                Err(err) => {
                    println!("get index history failed: {}", err);
                }
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_mark_history() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let mark_history = aevo
                .get_mark_history(
                    "ETH-30JUN23-1600-C",
                    30,
                    10,
                    1672531200000000000,
                    1675036800000000000,
                )
                .await;
            assert!(mark_history.is_ok());
            println!("mark_history: {:?}", mark_history.unwrap());
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_settlement_history() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let settlement_history = aevo
                .get_settlement_history(consts::ETH, 1672531200000000000, 1675036800000000000, 10)
                .await;
            println!("settlement_history: {:?}", settlement_history);
            assert!(settlement_history.is_ok());
            println!("settlement_history: {:?}", settlement_history.unwrap());
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_instruments() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let instruments = aevo.get_instruments("", consts::PERPETUAL).await;
            match instruments {
                Ok(instruments) => {
                    println!("instruments: {:?}", instruments);
                }
                Err(err) => {
                    println!("get instruments failed: {}", err);
                }
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_account() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let account = aevo.get_account().await;
            match account {
                Ok(account) => {
                    println!("{:?}", account);
                }
                Err(err) => {
                    println!("get account failed: {}", err);
                }
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_positions() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let positions = aevo.get_positions().await;
            match positions {
                Ok(positions) => {
                    println!("{:?}", positions);
                }
                Err(err) => {
                    println!("get positions failed: {}", err);
                }
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_orders() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let orders = aevo.get_orders().await;
            match orders {
                Ok(orders) => {
                    println!("{:?}", orders);
                }
                Err(err) => {
                    println!("get orders failed: {}", err);
                }
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_is_eth_address() {
        use ethers_core::types::Address;

        let config = crate::common::load_config(consts::AEVO_CFG);
        assert!(config.account.unwrap().parse::<Address>().is_ok());
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_create_order() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let mut aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);

            let symbol = Symbol::new(consts::ETH);

            let limit_price = 1200.0;
            let amount = 0.01;
            let unsigned_order = UnsignedOrder {
                instrument: 1,
                limit_price: U256::from(scale_f64(limit_price, consts::SCALE)),
                amount: scale_f64(amount, consts::SCALE),
                ..Default::default()
            };

            let order = aevo.create_order(symbol, unsigned_order).await;
            match order {
                Ok(order) => {
                    println!("create order success: {:?}", order);
                }
                Err(err) => {
                    println!("create order failed: {}", err);
                }
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_cancel_order() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let orders = aevo.get_orders().await;
            if let Ok(orders) = orders {
                if orders.is_empty() {
                    return;
                }
                let order_id = &orders.first().unwrap().order_id;
                let result = aevo.cancel_order(order_id).await;
                match result {
                    Ok(canced_order_id) => {
                        assert_eq!(*order_id, canced_order_id.order_id);
                    }
                    Err(err) => {
                        println!("cancel order failed: {}", err);
                    }
                }
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_order() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let orders = aevo.get_orders().await;
            if let Ok(orders) = orders {
                if orders.is_empty() {
                    return;
                }
                let order_id = &orders.first().unwrap().order_id;
                let order = aevo.get_order(order_id).await;
                match order {
                    Ok(order) => {
                        assert_eq!(*order_id, order.order_id);
                    }
                    Err(err) => {
                        println!("get order failed: {}", err);
                    }
                }
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_edit_order() {
        use crate::common::scale_decimal;
        use rust_decimal::prelude::ToPrimitive;

        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let mut aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);

            let orders = aevo.get_orders().await;
            if let Ok(orders) = orders {
                if orders.is_empty() {
                    return;
                }
                let order = orders.first().unwrap();

                let order_id = &order.order_id;
                let limit_price = order.price;
                let amount = Decimal::from_f64(0.03).unwrap();

                let symbol = Symbol::new(consts::ETH);
                let unsigned_order = UnsignedOrder {
                    order_id: order_id.to_string(),
                    limit_price: U256::from(
                        scale_decimal(order.price, consts::SCALE).to_u64().unwrap(),
                    ),
                    amount: scale_decimal(order.amount, consts::SCALE).to_u64().unwrap(),
                    ..Default::default()
                };

                let order = aevo.edit_order(symbol, unsigned_order).await;
                match order {
                    Ok(order) => {
                        assert_ne!(*order_id, order.order_id);
                    }
                    Err(err) => {
                        println!("edit order failed: {}", err);
                    }
                }
            }
        });
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_cancel_all_orders() {
        let mut rt = Runtime::new().unwrap();
        rt.block_on(async {
            let aevo = AevoRestAsync::new_with_config_path(consts::AEVO_CFG);
            let result = aevo.cancel_all_orders(consts::ETH, consts::PERPETUAL).await;
            match result {
                Ok(result) => {
                    println!("{:?}", result);
                }
                Err(err) => {
                    println!("cancel all orders failed: {}", err);
                }
            }
        });
    }
}
