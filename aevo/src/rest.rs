#![allow(unused)]

use crate::{
    common::{
        calc_auth_signature, current_nanos, current_secs, hash_string_to_u64, load_config,
        scale_decimal,
    },
    concat_strings, consts,
    eip712_order::{EIP712OrderSigner, UnsignedOrder},
    model::{
        get_aevo_symbol_prefix, AevoAccount, AevoFeeStructure, AevoFeeStructures, AevoRestFunding,
        AevoRestOrder, AevoRestOrderBook, AevoRestPositions, AevoServerTime, CancelAllOrdersResult,
        CancelOrderResult, HistoricalSettlementPrice, IndexPrice, IndexPriceHistory, Instrument,
        MarkPrice, TrivialResponse,
    },
    prelude::EXCHANGE,
    SWAP_SYMBOLS_TO_INSTRUMENTS,
};
use common::{error::ErrReason, Error};
use ex_core::{
    Account, AccountBase, BookTicker, Chain, CommissionRate, DepositWithdrawRecord, ExConfig,
    Exchange, Funding, Income, IncomeType, InterestRate, Kline, Market, MarketBase, MaxPosition,
    Order, OrderBase, OrderBook, OrderId, PlanOrder, Position, PostOrderParams, QuoteCcy, Side,
    SubTransfer, Symbol, Ticker, Trade, Transfer, Withdraw,
};
use rand::Rng;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;

#[derive(Clone)]
pub struct AevoRest {
    end_point: String,
    api_key: String,
    api_secret: String,
    agent: ureq::Agent,
    order_signer: Option<EIP712OrderSigner>,
}

impl Default for AevoRest {
    fn default() -> Self {
        Self::new(&ExConfig::default())
    }
}

impl AevoRest {
    pub fn new_with_config_path(config_path: &str) -> Self {
        let config = load_config(config_path);
        Self::new(&config)
    }

    pub fn new(config: &ExConfig) -> Self {
        let end_point = consts::AEVO_REST_END_POINT.to_string();
        let url = end_point.parse::<url::Url>().unwrap();
        let host = url.host().unwrap().to_string();
        let agent = common::agent::new_agent(host, config.proxy.as_deref());
        let order_signer = match (&config.account, &config.signing_key) {
            (Some(acc), Some(key)) => Some(EIP712OrderSigner::new(acc, key)),
            _ => None,
        };

        AevoRest {
            end_point,
            api_key: config.key.clone(),
            api_secret: config.secret.clone(),
            agent,
            order_signer,
        }
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/gettime
    pub(crate) fn get_time(&self) -> Result<u64, common::Error> {
        let req = self.agent.get("/time");
        Ok(req.call()?.into_json::<AevoServerTime>()?.timestamp)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getorderbook
    pub(crate) fn get_order_book(
        &self,
        instrument_name: &str,
        depth: u32,
    ) -> Result<AevoRestOrderBook, common::Error> {
        let req = self
            .agent
            .get("/orderbook")
            .query("instrument_name", instrument_name);
        let mut order_book = req.call()?.into_json::<AevoRestOrderBook>()?;
        order_book.bids.truncate(depth as usize);
        order_book.asks.truncate(depth as usize);
        Ok(order_book)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getfunding
    pub(crate) fn get_funding(
        &self,
        instrument_name: &str,
    ) -> Result<AevoRestFunding, common::Error> {
        let req = self
            .agent
            .get("/funding")
            .query("instrument_name", instrument_name);
        Ok(req.call()?.into_json::<AevoRestFunding>()?)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getassets
    // Returns the list of active underlying assets.
    pub(crate) fn get_assets(&self) -> Result<Vec<String>, common::Error> {
        let url = concat_strings!(self.end_point, "/assets");
        Ok(self.agent.get(&url).call()?.into_json::<Vec<String>>()?)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getexpiries
    // Returns the expiry timestamps of derivatives of the given asset.
    pub(crate) fn get_expiries(&self, asset: &str) -> Result<Vec<u64>, common::Error> {
        let url = concat_strings!(self.end_point, "/expiries");
        let req = self.agent.get(&url).query("asset", asset);
        let expiries = req.call()?.into_json::<Vec<String>>()?;
        Ok(expiries.into_iter().map(|s| s.parse().unwrap()).collect())
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getindex
    // Returns the current index price of the given asset.
    pub(crate) fn get_index(&self, asset: &str) -> Result<IndexPrice, common::Error> {
        let url = concat_strings!(self.end_point, "/index");
        let req = self.agent.get(&url).query("asset", asset);
        Ok(req.call()?.into_json::<IndexPrice>()?)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getindexhistory
    // Returns the historical index price for a given asset.
    pub(crate) fn get_index_history(
        &self,
        asset: &str,
        resolution: u64,
        start_time: u64,
        end_time: u64,
        limit: u64,
    ) -> Result<Vec<IndexPrice>, common::Error> {
        let url = concat_strings!(self.end_point, "/index-history");
        let index_prices = self
            .agent
            .get(&url)
            .query("asset", asset)
            .query("resolution", &resolution.to_string())
            .query("start_time", &start_time.to_string())
            .query("end_time", &end_time.to_string())
            .query("limit", &limit.to_string())
            .call()?
            .into_json::<IndexPriceHistory>()?;
        Ok(index_prices.history)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getmarkhistory
    // Returns the historical mark prices for a given instrument.
    pub(crate) fn get_mark_history(
        &self,
        instrument_name: &str,
        resolution: u64,
        limit: u64,
        start_time: u64,
        end_time: u64,
    ) -> Result<Vec<MarkPrice>, common::Error> {
        let url = concat_strings!(self.end_point, "/mark-history");
        let mark_prices = self
            .agent
            .get(&url)
            .query("instrument_name", instrument_name)
            .query("resolution", &resolution.to_string())
            .query("limit", &limit.to_string())
            .query("start_time", &start_time.to_string())
            .query("end_time", &end_time.to_string())
            .call()?
            .into_json::<IndexPriceHistory>()?;
        Ok(mark_prices.history)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getsettlementhistory
    // Returns the historical settlement prices for a given asset.
    pub(crate) fn get_settlement_history(
        &self,
        asset: &str,
        start_time: u64,
        end_time: u64,
        limit: u64,
    ) -> Result<Vec<HistoricalSettlementPrice>, common::Error> {
        let url = concat_strings!(self.end_point, "/settlement-history");
        let historical_settlement_prices = self
            .agent
            .get(&url)
            .query("asset", asset)
            .query("start_time", &start_time.to_string())
            .query("end_time", &end_time.to_string())
            .query("limit", &limit.to_string())
            .call()?
            .into_json::<Vec<HistoricalSettlementPrice>>()?;
        Ok(historical_settlement_prices)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getmarkets
    // Returns a list of instruments. If asset is not specified, the response will include all listed instruments.
    pub(crate) fn get_instruments(
        &self,
        asset: &str,
        instrument_type: &str,
    ) -> Result<Vec<Instrument>, common::Error> {
        let url = concat_strings!(self.end_point, "/markets");
        let mut req = self.agent.get(&url);
        if !asset.is_empty() {
            req = req.query("asset", asset);
        }
        if !instrument_type.is_empty() {
            req = req.query("instrument_type", instrument_type);
        }
        let body = req.call()?.into_string()?;
        log::trace!("get instruments body: {}", body);
        Ok(serde_json::from_str::<Vec<Instrument>>(&body)?)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getaccount
    pub(crate) fn get_account(&self) -> Result<AevoAccount, common::Error> {
        self.get("/account")
    }

    pub(crate) fn get_fee_structures(&self) -> Result<AevoFeeStructures, common::Error> {
        self.get("/account")
    }

    pub(crate) fn set_leverage(
        &self,
        instrument_id: u64,
        leverage: u8,
    ) -> Result<(), common::Error> {
        let json = json!({"instrument": instrument_id, "leverage": leverage});
        let _: TrivialResponse = self.post("/account/leverage", json)?;
        Ok(())
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getpositions
    pub(crate) fn get_positions(&self) -> Result<AevoRestPositions, common::Error> {
        self.get("/positions")
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getorders
    pub(crate) fn get_orders(&self) -> Result<Vec<AevoRestOrder>, common::Error> {
        self.get("/orders")
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/postorders
    pub(crate) fn create_order(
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
        log::debug!("unsigned_order: {:?}", unsigned_order);

        let order = self
            .order_signer
            .as_ref()
            .ok_or_else(|| common::err!("no order signer"))?
            .sign(unsigned_order);
        log::debug!("signed_order: {:?}", order);
        self.post("/orders", order)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/deleteordersorderid
    pub(crate) fn cancel_order(&self, order_id: &str) -> Result<CancelOrderResult, common::Error> {
        self.delete(&concat_strings!("/orders/", order_id), "")
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/getordersorderid
    pub(crate) fn get_order(&self, order_id: &str) -> Result<AevoRestOrder, common::Error> {
        self.get(&concat_strings!("/orders/", order_id))
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/postordersorderid
    pub(crate) fn edit_order(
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

        self.post(&path, order)
    }

    // https://api-docs.aevo.xyz/v1.0.2/reference/deleteordersall
    pub(crate) fn cancel_all_orders(
        &self,
        asset: &str,
        instrument_type: &str,
    ) -> Result<CancelAllOrdersResult, common::Error> {
        let body = json!({"asset": asset, "instrument_type": instrument_type});
        self.delete("/orders-all", body)
    }

    fn get<T>(&self, path: &str) -> Result<T, common::Error>
    where
        T: serde::de::DeserializeOwned,
    {
        self.request(consts::GET, path, "")
    }

    fn post<Body, T>(&self, path: &str, body: Body) -> Result<T, common::Error>
    where
        Body: serde::ser::Serialize,
        T: serde::de::DeserializeOwned,
    {
        self.request(consts::POST, path, body)
    }

    fn delete<Body, T>(&self, path: &str, body: Body) -> Result<T, common::Error>
    where
        Body: serde::ser::Serialize,
        T: serde::de::DeserializeOwned,
    {
        self.request(consts::DELETE, path, body)
    }

    fn request<Body, T>(&self, method: &str, path: &str, body: Body) -> Result<T, common::Error>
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
        let mut req = self
            .agent
            .request(method, &url)
            .set(consts::AEVO_KEY, &self.api_key)
            .set(consts::AEVO_TIMESTAMP, &ts.to_string())
            .set(consts::AEVO_SIGNATURE, &auth_signature);
        if !body.is_empty() && req.header("Content-Type").is_none() {
            req = req.set("Content-Type", "application/json");
        }
        #[cfg(debug_assertions)]
        {
            log::trace!("{:?}", req);
            if !body.is_empty() {
                log::trace!("Request body: {}", body);
            }
        }

        let rsp = if body.is_empty() {
            req.call()
        } else {
            req.send_bytes(body.as_bytes())
        };
        if let Err(err) = rsp {
            return match err {
                ureq::Error::Status(code, resp) => Err(common::Error::new(&resp.into_string()?)),
                _ => Err(common::Error::new(&err.to_string())),
            };
        }

        let rsp = rsp.unwrap();

        #[cfg(debug_assertions)]
        for name in rsp.headers_names() {
            if let Some(value) = rsp.header(&name) {
                log::trace!("Response header, [ {}: {} ]", name, value);
            }
        }

        let rsp = ex_core::body_str(rsp)?;
        log::trace!("Response body: [ {:?} ]", rsp);
        sonic_rs::from_str(&rsp).map_err(|err| Error::new(&format!("{method} {path}? {rsp} {err}")))
    }
}

impl MarketBase for AevoRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    /// 获取服务器时间(ms)
    fn server_time(&self) -> Result<u64, Error> {
        self.get_time()
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        unimplemented!("{:?}", self.exchange())
    }

    /// 获取市场行情自定义交易对
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        unimplemented!("{:?}", self.exchange())
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        unimplemented!("{:?}", self.exchange())
    }

    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        unimplemented!("{:?}", self.exchange())
    }

    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        Ok(self.get_order_book(&symbol.base, depth)?.into())
    }

    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        unimplemented!("{:?}", self.exchange())
    }

    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let instruments = self.get_instruments("", consts::PERPETUAL)?;
        Ok(instruments.into_iter().map(|inst| inst.into()).collect())
    }

    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let mut instruments = self.get_instruments(
            &get_aevo_symbol_prefix(&symbol)
                .ok_or_else(|| common::err!("Can't find instrument of {symbol}"))?,
            consts::PERPETUAL,
        )?;
        if instruments.len() != 1 {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }
        Ok(instruments.remove(0).into())
    }

    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let mut fundings = Vec::new();
        for inst in SWAP_SYMBOLS_TO_INSTRUMENTS.values() {
            fundings.push(self.get_funding(&inst.instrument_name)?.into());
        }
        Ok(fundings)
    }

    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let inst = SWAP_SYMBOLS_TO_INSTRUMENTS.get(&symbol);
        if inst.is_none() {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }
        Ok(self.get_funding(&inst.unwrap().instrument_name)?.into())
    }

    /// 最大持仓量/最大借币量
    fn max_position_amount(
        &self,
        leverage: u8,
    ) -> Result<rustc_hash::FxHashMap<Symbol, MaxPosition>, Error> {
        unimplemented!("{:?}", self.exchange())
    }

    /// 最大持仓量/最大借币量
    fn max_position_amount_by_symbol(
        &self,
        symbol: Symbol,
        leverage: u8,
    ) -> Result<MaxPosition, Error> {
        Ok(self.max_position_amount(10)?.get(&symbol).unwrap().clone())
    }

    /// 全市场杠杠借币日利息
    fn interest_rate(&self) -> Result<Vec<InterestRate>, Error> {
        unimplemented!("{:?}", self.exchange())
    }

    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        unimplemented!("{:?}", self.exchange())
    }
}

impl OrderBase for AevoRest {
    /// 获取挂单列表
    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let orders = self.get_orders()?;
        Ok(orders.into_iter().map(|order| order.into()).collect())
    }

    /// 查询订单详情
    fn get_order_by_id(&self, _symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        Ok(self.get_order(order_id)?.into())
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        Ok(self
            .get_orders()?
            .into_iter()
            .filter(|order| order.symbol.inner == symbol)
            .map(|order| order.into())
            .collect())
    }

    /// 下单接口
    fn post_order(&self, order: Order, params: Option<PostOrderParams>) -> Result<Order, Error> {
        let inst = SWAP_SYMBOLS_TO_INSTRUMENTS.get(&order.symbol);
        if inst.is_none() {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }
        let symbol = order.symbol.clone();
        let order = self.create_order(symbol.clone(), {
            let unsigned_order: UnsignedOrder = order.into();

            if let Some(params) = params {
                unsigned_order.set_close(&params, symbol.clone())?
            } else {
                unsigned_order
            }
        })?;
        Ok(order.into())
    }

    /// 下委托订单
    fn post_plan_order(
        &self,
        order: PlanOrder,
        params: Option<PostOrderParams>,
    ) -> Result<PlanOrder, Error> {
        unimplemented!()
    }

    /// 撤销订单
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        self.cancel_order(order_id)?;
        Ok(())
    }

    /// 撤销委托订单
    fn cancel_plan_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        unimplemented!()
    }

    /// 修改订单
    fn amend_order(&self, order: &Order) -> Result<(), Error> {
        let inst = SWAP_SYMBOLS_TO_INSTRUMENTS.get(&order.symbol);
        if inst.is_none() {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }
        self.edit_order(order.symbol.clone(), UnsignedOrder::new(order))?;
        Ok(())
    }

    /// 是否支持修改订单
    fn support_amend_order(&self) -> bool
    where
        Self: Sized,
    {
        true
    }

    /// 获取用户最近历史成交记录
    fn get_user_trades(
        &self,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        symbol: Symbol,
        order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        unimplemented!()
    }
    // 批量撤销订单
    // 撤销所有订单
}

impl AccountBase for AevoRest {
    /* 账户与持仓相关 */
    fn get_user_id(&self) -> Result<u64, Error> {
        let account = self.get_account()?;
        Ok(hash_string_to_u64(&account.account))
    }

    /// 获取账户余额
    fn get_account(&self) -> Result<Account, Error> {
        Ok(self.get_account()?.into())
    }

    /// 查询账户流水/余额变动
    fn get_incomes(
        &self,
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Vec<Income>, Error> {
        unimplemented!()
    }

    /// return maxNotionalValue 返回当前杠杆倍数下允许的最大名义价值
    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        let inst = SWAP_SYMBOLS_TO_INSTRUMENTS.get(&symbol);
        if inst.is_none() {
            return Err(Error::new("Can't find instrument").reason(ErrReason::InstrumentNotFound));
        }
        self.set_leverage(inst.unwrap().instrument_id, leverage)?;
        Ok(inst.unwrap().max_notional_value)
    }

    /// 是否双向持仓
    fn is_dual_side(&self) -> Result<bool, Error> {
        Ok(false)
    }

    /// 设置双向持仓
    fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
        if in_dual_side {
            Err(common::err!("Not support dual side"))
        } else {
            Ok(())
        }
    }

    /// 获取持仓信息(包含全仓/逐仓信息)
    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
        let positions = self.get_positions()?.positions;
        Ok(positions
            .into_iter()
            .filter(|position| position.asset == symbol.base)
            .map(|position| position.into())
            .collect())
    }

    /// 获取所有持仓
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let positions = self.get_positions()?.positions;
        Ok(positions
            .into_iter()
            .map(|position| position.into())
            .collect())
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let fees = self.get_fee_structures()?.fee_structures;
        let mut fees: Vec<AevoFeeStructure> = fees
            .into_iter()
            .filter(|fee| fee.asset == symbol.base)
            .collect();
        Ok(fees.remove(0).into())
    }

    /// 主账户资金划转
    fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        unimplemented!()
    }

    /// 子母账户资金划转
    fn sub_transfer(&self, transfer: SubTransfer) -> Result<(), Error> {
        unimplemented!()
    }

    /// 提币 返回交易所的提币申请id 后续轮询调用提币记录获取提币状态
    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        unimplemented!()
    }

    /// 获取充值地址
    fn get_deposit_address(&self, currency: &str, chain: Chain) -> Result<String, Error> {
        unimplemented!()
    }

    /// 提币记录
    fn withdraw_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        unimplemented!()
    }

    /// 充币记录
    fn deposit_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        unimplemented!()
    }
}

#[cfg(test)]
mod tests {
    use ethers::types::U256;
    use ex_core::{MarketBase, Order, OrderBase, Side, Symbol};
    use rust_decimal::prelude::FromPrimitive;
    use rust_decimal::Decimal;

    use crate::{
        common::{scale_decimal, scale_f64},
        consts,
        eip712_order::UnsignedOrder,
        prelude::EXCHANGE,
        rest::AevoRest,
    };

    const ETH: &str = "ETH";
    const PERPETUAL: &str = "PERPETUAL";
    const AEVO_CFG: &str = "aevo.toml";

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_post_order() {
        let mut aevo = AevoRest::new_with_config_path(AEVO_CFG);

        let order = Order {
            exchange: EXCHANGE,
            symbol: Symbol::new(ETH),
            price: Some(Decimal::from_f64(2985.0).unwrap()),
            amount: Decimal::from_f64(0.01).unwrap(),
            side: Side::Buy,
            ..Default::default()
        };
        let order = aevo.post_order(order, None);
        println!("{:?}", order);
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_open_orders() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let symbol = Symbol::new(ETH);
        let orders = aevo.get_open_orders_by_symbol(symbol);
        if let Ok(orders) = orders {
            for order in &orders {
                assert!(order.symbol.base == ETH);
            }
        }
    }

    #[test]
    #[ignore]
    fn test_get_market_by_symbol() {
        let aevo = AevoRest::default();
        let symbol = Symbol::new(ETH);
        let market = aevo.get_market_by_symbol(symbol);
        if let Ok(market) = market {
            println!("{:?}", market);
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_assets() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let assets = aevo.get_assets();
        assert!(assets.is_ok());
        println!("assets: {:?}", assets.unwrap());
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_expires() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let expires = aevo.get_expiries(ETH);
        assert!(expires.is_ok());
        println!("expires: {:?}", expires.unwrap());
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_index() {
        let aevo = AevoRest::default();
        let index_price = aevo.get_index(ETH);
        assert!(index_price.is_ok());
        println!("index_price: {:?}", index_price.unwrap());
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_index_history() {
        let aevo = AevoRest::default();
        let now = common::time_ns() as u64;
        let index_histories = aevo.get_index_history(
            ETH,
            30,
            now - 3_600_000_000_000,
            now - 1_800_000_000_000,
            10,
        );
        match index_histories {
            Ok(index_histories) => {
                println!("index_histories: {:?}", index_histories);
            }
            Err(err) => {
                println!("get index history failed: {}", err);
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_mark_history() {
        let aevo = AevoRest::default();
        let now = common::time_ns() as u64;
        let mark_history = aevo.get_mark_history(
            "ETH-30JUN23-1600-C",
            30,
            10,
            now - 3_600_000_000_000,
            now - 1_800_000_000_000,
        );
        assert!(mark_history.is_ok());
        println!("mark_history: {:?}", mark_history.unwrap());
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_settlement_history() {
        let aevo = AevoRest::default();
        let settlement_history =
            aevo.get_settlement_history(ETH, 1672531200000000000, 1675036800000000000, 10);
        println!("settlement_history: {:?}", settlement_history);
        assert!(settlement_history.is_ok());
        println!("settlement_history: {:?}", settlement_history.unwrap());
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_instruments() {
        let aevo = AevoRest::default();
        let instruments = aevo.get_instruments("", PERPETUAL);
        match instruments {
            Ok(instruments) => {
                println!("instruments: {:?}", instruments);
            }
            Err(err) => {
                println!("get instruments failed: {}", err);
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_account() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let account = aevo.get_account();
        match account {
            Ok(account) => {
                println!("{:?}", account);
            }
            Err(err) => {
                println!("get account failed: {}", err);
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_positions() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let positions = aevo.get_positions();
        match positions {
            Ok(positions) => {
                println!("{:?}", positions);
            }
            Err(err) => {
                println!("get positions failed: {}", err);
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_orders() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let orders = aevo.get_orders();
        match orders {
            Ok(orders) => {
                println!("{:?}", orders);
            }
            Err(err) => {
                println!("get orders failed: {}", err);
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_is_eth_address() {
        use crate::common::load_config;
        use ethers_core::types::Address;

        let config = load_config(AEVO_CFG);
        assert!(config.account.is_some());
        assert!(config.account.unwrap().parse::<Address>().is_ok());
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_create_order() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let price = 1200.0;
        let amount = 0.01;

        let limit_price = U256::from(scale_f64(price, consts::SCALE));
        let amount = scale_f64(amount, consts::SCALE);

        let symbol = Symbol::new(consts::ETH);
        let unsigned_order = UnsignedOrder {
            is_buy: true,
            limit_price,
            amount,
            ..Default::default()
        };

        let order = aevo.create_order(symbol, unsigned_order);
        match order {
            Ok(order) => {
                println!("create order success: {:?}", order);
            }
            Err(err) => {
                println!("create order failed: {}", err);
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_cancel_order() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let orders = aevo.get_orders();
        if let Ok(orders) = orders {
            if orders.is_empty() {
                return;
            }
            let order_id = &orders.first().unwrap().order_id;
            let result = aevo.cancel_order(order_id);
            match result {
                Ok(canced_order_id) => {
                    assert_eq!(*order_id, canced_order_id.order_id);
                }
                Err(err) => {
                    println!("cancel order failed: {}", err);
                }
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_get_order() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let orders = aevo.get_orders();
        if let Ok(orders) = orders {
            if orders.is_empty() {
                return;
            }
            let order_id = &orders.first().unwrap().order_id;
            let order = aevo.get_order(order_id);
            match order {
                Ok(order) => {
                    assert_eq!(*order_id, order.order_id);
                }
                Err(err) => {
                    println!("get order failed: {}", err);
                }
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_edit_order() {
        use rust_decimal::prelude::ToPrimitive;

        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let orders = aevo.get_orders();
        if let Ok(orders) = orders {
            if orders.is_empty() {
                return;
            }

            let order = orders.first().unwrap();
            let order_id = &order.order_id;
            let limit_price =
                U256::from(scale_decimal(order.price, consts::SCALE).to_u64().unwrap());
            let amount = scale_f64(0.03, consts::SCALE);

            let symbol = Symbol::new(consts::ETH);
            let unsigned_order = UnsignedOrder {
                order_id: order_id.to_string(),
                is_buy: true,
                limit_price,
                amount,
                ..Default::default()
            };

            let order = aevo.edit_order(symbol, unsigned_order);
            match order {
                Ok(order) => {
                    assert_ne!(*order_id, order.order_id);
                }
                Err(err) => {
                    println!("edit order failed: {}", err);
                }
            }
        }
    }

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_cancel_all_orders() {
        let aevo = AevoRest::new_with_config_path(AEVO_CFG);
        let result = aevo.cancel_all_orders(ETH, PERPETUAL);
        match result {
            Ok(result) => {
                println!("{:?}", result);
            }
            Err(err) => {
                println!("cancel all orders failed: {}", err);
            }
        }
    }
}
