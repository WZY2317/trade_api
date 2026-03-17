use crate::model::{
    BmSymbol, CancelOrderReq, CommissionRsp, DepositAddressReq, FundingRsp, IncomeReq, IncomeRsp,
    InstrumentParam::*, InstrumentReq, KlineReq, KlineRsp, MarketRsp, MultiplierRsp, OrderBookReq,
    OrderBookRsp, OrderDetailReq, OrderDetailRsp, OrderReq, PositionRsp, SetLeverageReq, TickerRsp,
    TradeReq, TradeRsp, UserId, WithdrawReq,
};
use chrono::{DateTime, Utc};
use common::{time, Error};
use ex_core::{
    req_get_resp, AccountBase, BookTicker, Chain, CommissionRate, ExConfig, Exchange, Funding,
    Income, IncomeType, Kline, Market, MarketBase, Order, OrderBase, OrderBook, OrderId, Position,
    PostOrderParams, Symbol, Ticker, Trade, Withdraw,
};
use hmac::Mac;
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
use sonic_rs::json;
use ureq::Agent;
use url::Url;

const BASE_URL: &str = "https://www.bitmex.com/api/v1/";

#[derive(Clone)]
pub struct BitmexRest {
    pub(crate) base_url: Url,
    pub(crate) client: Agent,
    pub(crate) config: ExConfig,
    pub(crate) exchange: Exchange,
    pub(crate) filter: &'static str,
}

impl Default for BitmexRest {
    fn default() -> Self {
        let config = ExConfig::default();
        Self::new(config, Exchange::CoinexSwap)
    }
}

impl BitmexRest {
    fn base_url(_config: &ExConfig) -> url::Url {
        Url::parse(BASE_URL).unwrap()
    }
    pub fn new(config: ExConfig, exchange: Exchange) -> Self {
        let base_url = Self::base_url(&config);
        let agent = common::agent::new_agent(
            base_url.host().unwrap().to_string(),
            config.proxy.as_deref(),
        );
        let filter = match exchange {
            Exchange::BitmexSpot => r#"{"typ": "IFXXXP", "state": "Open"}"#,
            _ => r#"{"typ": "FFWCSX", "state": "Open"}"#,
        };
        Self {
            base_url,
            client: agent,
            config,
            exchange,
            filter,
        }
    }

    fn tickers(&self) -> Result<Vec<TickerRsp>, Error> {
        let columns = serde_json::to_string(&vec![
            Symbol,
            HighPrice,
            LowPrice,
            LastPrice,
            HomeNotional24h,
            ForeignNotional24h,
            BidPrice,
            AskPrice,
            LastChangePcnt,
        ])?;
        let req = InstrumentReq {
            symbol: None,
            filter: Some(self.filter),
            columns: Some(columns),
        };
        let to_string = serde_urlencoded::to_string(req)?;
        let rsp: Vec<TickerRsp> = self.get("instrument", &to_string)?;
        Ok(rsp)
    }

    fn ticker_by_symbol(&self, symbol: Symbol) -> Result<TickerRsp, Error> {
        let columns = serde_json::to_string(&vec![
            Symbol,
            HighPrice,
            LowPrice,
            LastPrice,
            HomeNotional24h,
            ForeignNotional24h,
            BidPrice,
            AskPrice,
            LastChangePcnt,
        ])?;
        let req = InstrumentReq {
            symbol: Some(self.get_symbol(symbol)),
            filter: Some(self.filter),
            columns: Some(columns),
        };
        let to_string = serde_urlencoded::to_string(req)?;
        let rsp: [TickerRsp; 1] = self.get("instrument", &to_string)?;
        let [rsp] = rsp;
        Ok(rsp)
    }

    fn get_symbol(&self, symbol: Symbol) -> String {
        if self.exchange == Exchange::BitmexSpot {
            symbol.to_string()
        } else {
            BmSymbol(symbol).to_string()
        }
    }
}

#[allow(dead_code)]
impl BitmexRest {
    pub fn req<RSP: serde::de::DeserializeOwned>(
        &self,
        method: &'static str,
        path: &str,
        body: &str,
        query_string: &str,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let mut url = self.base_url.join(path)?;
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let mut req = self.client.request_url(method, &url);
        req = req.set("Content-Type", "application/json");
        let path = if !query_string.is_empty() {
            format!("{}?{}", url.path(), query_string)
        } else {
            url.path().to_string()
        };
        if required_auth {
            let time = (time() + 5).to_string();
            req = req
                .set("api-expires", &time)
                .set("api-key", &self.config.key)
                .set(
                    "api-signature",
                    &generate_signature(method, &path, &time, body, &self.config.secret)?,
                );
        }
        req_get_resp::<RSP>(req, body)
    }

    pub fn get<RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_params: &str,
    ) -> Result<RSP, Error> {
        self.req("GET", path, "", query_params, false)
    }

    pub fn get_signed<RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_params: &str,
    ) -> Result<RSP, Error> {
        self.req("GET", path, "", query_params, true)
    }

    pub fn post<RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &str,
    ) -> Result<RSP, Error> {
        self.req("POST", path, body, "", true)
    }

    pub fn post_unsigned<RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &str,
    ) -> Result<RSP, Error> {
        self.req("POST", path, body, "", false)
    }

    pub fn put<RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &str,
    ) -> Result<RSP, Error> {
        self.req("PUT", path, body, "", false)
    }

    pub fn delete<RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &str,
    ) -> Result<RSP, Error> {
        self.req("DELETE", path, body, "", true)
    }
}

pub fn generate_signature(
    method: &str,
    path: &str,
    expires: &str,
    body: &str,
    secret_key: &str,
) -> Result<String, Error> {
    let message = format!("{}{}{}{}", method, path, expires, body);
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(secret_key.as_bytes())?;
    mac.update(message.as_bytes());
    let bytes = mac.finalize().into_bytes();
    Ok(hex::encode(bytes))
}

impl MarketBase for BitmexRest {
    fn exchange(&self) -> Exchange {
        self.exchange
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        let rsp = self.tickers()?;
        Ok(rsp.into_iter().map(Ticker::from).collect())
    }

    /// 获取市场行情自定义交易对, bitmex中的btc叫做XBT
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        let rsp = self.ticker_by_symbol(symbol)?;
        Ok(rsp.into())
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let rsp = self.tickers()?;
        Ok(rsp
            .into_iter()
            .map(|rsp| rsp.to_book_ticker(self.exchange()))
            .collect())
    }

    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let rsp = self.ticker_by_symbol(symbol)?;
        Ok(rsp.to_book_ticker(self.exchange()))
    }

    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let req = serde_urlencoded::to_string(OrderBookReq {
            symbol: BmSymbol(symbol),
            depth,
        })?;
        let rsp: Vec<OrderBookRsp> = self.get("orderBook/L2", &req)?;
        let mut order_book = OrderBook::default();
        for rsp in rsp {
            match rsp.side.as_str() {
                "Buy" => {
                    order_book.bids.push((rsp.price, rsp.size));
                }
                "Sell" => {
                    order_book.asks.push((rsp.price, rsp.size));
                }
                _ => unreachable!(),
            }
        }
        Ok(order_book)
    }

    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let req = serde_urlencoded::to_string(KlineReq {
            bin_size: "1m",
            symbol: self.get_symbol(symbol),
            start_time: DateTime::<Utc>::from_timestamp_millis(begin_ms as i64)
                .unwrap()
                .to_rfc3339(),
            end_time: DateTime::<Utc>::from_timestamp_millis(end_ms as i64)
                .unwrap()
                .to_rfc3339(),
        })?;
        let rsp: Vec<KlineRsp> = self.get("trade/bucketed", &req)?;
        Ok(rsp.into_iter().map(Kline::from).collect())
    }

    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let columns = serde_json::to_string(&vec![
            Symbol,
            RootSymbol,
            QuoteCurrency,
            TickSize,
            LotSize,
            MaxOrderQty,
        ])?;
        let req = InstrumentReq {
            symbol: None,
            filter: Some(self.filter),
            columns: Some(columns),
        };
        let to_string = serde_urlencoded::to_string(req)?;
        let rsp: Vec<MarketRsp> = self.get("instrument", &to_string)?;
        Ok(rsp
            .into_iter()
            .map(|mut market| {
                market.set_exchange(self.exchange);
                Market::from(market)
            })
            .collect())
    }

    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let columns = serde_json::to_string(&vec![
            Symbol,
            RootSymbol,
            QuoteCurrency,
            TickSize,
            LotSize,
            MaxOrderQty,
        ])?;
        let req = InstrumentReq {
            symbol: Some(self.get_symbol(symbol)),
            filter: Some(self.filter),
            columns: Some(columns),
        };
        let to_string = serde_urlencoded::to_string(req)?;
        let rsp: [MarketRsp; 1] = self.get("instrument", &to_string)?;
        let [rsp] = rsp;
        Ok(rsp.into())
    }

    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let columns = serde_json::to_string(&vec![
            Symbol,
            FundingRate,
            FundingTimestamp,
            FundingInterval,
            IndicativeFundingRate,
        ])?;
        let req = InstrumentReq {
            symbol: None,
            filter: Some(self.filter),
            columns: Some(columns),
        };
        let to_string = serde_urlencoded::to_string(req)?;
        let rsp: Vec<FundingRsp> = self.get("instrument", &to_string)?;
        Ok(rsp
            .into_iter()
            .map(|r| FundingRsp::to_funbding(r, self.exchange()))
            .collect())
    }

    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let columns = serde_json::to_string(&vec![
            Symbol,
            FundingRate,
            FundingTimestamp,
            FundingInterval,
            IndicativeFundingRate,
        ])?;
        let req = InstrumentReq {
            symbol: Some(self.get_symbol(symbol)),
            filter: Some(self.filter),
            columns: Some(columns),
        };
        let to_string = serde_urlencoded::to_string(req)?;
        let rsp: [FundingRsp; 1] = self.get("instrument", &to_string)?;
        let [rsp] = rsp;
        Ok(rsp.to_funbding(self.exchange()))
    }

    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        let columns = serde_json::to_string(&vec![Multiplier])?;
        let req = InstrumentReq {
            symbol: Some(self.get_symbol(symbol)),
            filter: Some(self.filter),
            columns: Some(columns),
        };
        let to_string = serde_urlencoded::to_string(req)?;
        let rsp: [MultiplierRsp; 1] = self.get("instrument", &to_string)?;
        let [rsp] = rsp;
        Ok(rsp.multiplier)
    }
}

impl AccountBase for BitmexRest {
    /* 账户与持仓相关 */
    fn get_user_id(&self) -> Result<u64, Error> {
        let rsp: UserId = self.get_signed("user", "")?;
        Ok(rsp.id)
    }
    // /// 获取账户余额
    // fn get_account(&self) -> Result<Account, Error> {
    //     unimplemented!()
    // }

    /// 查询账户流水/余额变动
    fn get_incomes(
        &self,
        begin_ms: u64,
        _end_ms: u64,
        symbol: Option<Symbol>,
        _income_type: Option<IncomeType>,
    ) -> Result<Vec<Income>, Error> {
        let req = IncomeReq {
            currency: symbol.map(|s| get_currency(s.base)),
            start: begin_ms,
        };
        let req = serde_urlencoded::to_string(req)?;
        let rsp: Vec<IncomeRsp> = self.get_signed("user/walletHistory", &req)?;
        let incomes = rsp
            .into_iter()
            .map(|r| r.to_income(self.exchange()))
            .collect();
        Ok(incomes)
    }

    /// return maxNotionalValue 返回当前杠杆倍数下允许的最大名义价值
    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        let req = SetLeverageReq {
            symbol: BmSymbol(symbol),
            leverage,
        };
        self.post::<()>("position/leverage", &sonic_rs::to_string(&req)?)?;
        Ok(Decimal::MAX)
    }

    // /// 是否双向持仓
    // fn is_dual_side(&self) -> Result<bool, Error> {
    //     unimplemented!()
    // }
    // /// 设置双向持仓
    // fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
    //     unimplemented!()
    // }

    /// 获取持仓信息(包含全仓/逐仓信息)
    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
        let symbol = format!(r#"{{"symbol": "{}"}}"#, BmSymbol(symbol));
        let filter = json!({"filter": symbol});
        let req = serde_urlencoded::to_string(filter)?;
        let rsp: Vec<PositionRsp> = self.get_signed("position", &req)?;
        Ok(rsp
            .into_iter()
            .map(|r| r.to_position(self.exchange()))
            .collect())
    }

    /// 获取所有持仓
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let rsp: Vec<PositionRsp> = self.get_signed("position", "")?;
        Ok(rsp
            .into_iter()
            .map(|r| r.to_position(self.exchange()))
            .collect())
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let mut rsp: FxHashMap<String, CommissionRsp> = self.get_signed("user/commission", "")?;
        Ok(rsp
            .remove(&self.get_symbol(symbol.clone()))
            .map(|r| r.to_commission_rate(symbol))
            .unwrap())
    }

    // /// 主账户资金划转
    // fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
    //     unimplemented!()
    // }

    // /// 子母账户资金划转
    // fn sub_transfer(&self, transfer: SubTransfer) -> Result<(), Error> {
    //     unimplemented!()
    // }

    /// 提现
    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        let req = WithdrawReq::from(withdraw);
        let _: ex_core::RawValue =
            self.post("user/requestWithdrawal", &sonic_rs::to_string(&req)?)?;
        // FIXME get withdraw id
        Ok(String::new())
    }

    /// 获取充值地址
    fn get_deposit_address(&self, currency: &str, chain: Chain) -> Result<String, Error> {
        let currency = get_currency(currency.to_owned());
        let network = match chain {
            Chain::TRX => "tron".to_string(),
            _ => sonic_rs::to_string(&chain)?,
        };
        let req = DepositAddressReq {
            currency: currency.to_string(),
            network,
        };
        let rsp: serde_json::Value =
            self.get_signed("user/depositAddress", &serde_urlencoded::to_string(req)?)?;
        dbg!(&rsp);
        unimplemented!()
    }
}

impl OrderBase for BitmexRest {
    /* 订单成交相关 */
    /// 查询订单详情
    fn get_order_by_id(&self, symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        let req = OrderDetailReq::new(self.get_symbol(symbol), order_id);
        let rsp: [OrderDetailRsp; 1] =
            self.get_signed("order", &serde_urlencoded::to_string(req)?)?;
        let [rsp] = rsp;
        Ok(rsp.to_order(self.exchange()))
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        let req = OrderDetailReq::new_with_open(Some(self.get_symbol(symbol)));
        let rsp: Vec<OrderDetailRsp> =
            self.get_signed("order", &serde_urlencoded::to_string(req)?)?;
        Ok(rsp
            .into_iter()
            .map(|r| r.to_order(self.exchange()))
            .collect())
    }

    /// 获取挂单列表
    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let req = OrderDetailReq::new_with_open(None);
        let rsp: Vec<OrderDetailRsp> =
            self.get_signed("order", &serde_urlencoded::to_string(req)?)?;
        Ok(rsp
            .into_iter()
            .map(|r| r.to_order(self.exchange()))
            .collect())
    }

    /// 下单接口
    fn post_order(
        &self,
        mut order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let symbol = self.get_symbol(order.symbol.clone());
        let req = OrderReq::from(&order, symbol);
        let rsp: OrderDetailRsp = self.post_unsigned("order", &sonic_rs::to_string(&req)?)?;
        order.order_id = rsp.order_id;
        Ok(order)
    }

    /// 撤销订单, 不支持通过symbol撤销订单
    fn cancel_order(&self, _symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let req = CancelOrderReq {
            order_id: Some(order_id),
            cl_ord_id: None,
        };

        let body = sonic_rs::to_string(&req)?;
        self.delete("order", &body)
    }

    /// 修改订单
    fn amend_order(&self, order: &Order) -> Result<(), Error> {
        let req = OrderReq::from(order, self.get_symbol(order.symbol.clone()));
        let body = sonic_rs::to_string(&req)?;
        self.put("order", &body)
    }

    /// 是否支持修改订单
    fn support_amend_order(&self) -> bool
    where
        Self: Sized,
    {
        true
    }

    /// 获取用户最近历史成交记录(最近在币安指的是7天，在gate指的是半年)
    fn get_user_trades(
        &self,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        symbol: Symbol,
        _order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        let req = TradeReq {
            symbol: self.get_symbol(symbol),
            start_time: begin_ms.map(|ms| {
                DateTime::<Utc>::from_timestamp_millis(ms as i64)
                    .unwrap()
                    .to_rfc3339()
            }),
            end_time: end_ms.map(|ms| {
                DateTime::<Utc>::from_timestamp_millis(ms as i64)
                    .unwrap()
                    .to_rfc3339()
            }),
        };
        let rsp: Vec<TradeRsp> = self.get_signed("trades", &serde_urlencoded::to_string(req)?)?;
        Ok(rsp
            .into_iter()
            .map(|r| r.to_trade(self.exchange()))
            .collect())
    }
    // // 批量撤销订单
    // // 撤销所有订单
}

pub fn get_currency(symbol: String) -> String {
    let mut chars: Vec<char> = symbol.chars().collect();
    if let Some(last) = chars.last_mut() {
        *last = last.to_ascii_lowercase();
    }

    chars.into_iter().collect::<String>()
}
