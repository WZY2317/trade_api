use std::{collections::BTreeMap, fmt::Debug};

use common::{time_ms, Error};
use ex_core::{
    req_get_resp, Account, AccountBase, Asset, BookTicker, ExConfig, Exchange, Kline, Market,
    MarketBase, Order, OrderBase, OrderBook, OrderId, PostOrderParams, RawValue, Symbol, Ticker,
    Trade,
};
use md5::{Digest, Md5};
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
use serde::Serialize;
use serde_json::{to_value, Value};
use ureq::Agent;
use url::Url;

use crate::model::{
    Command, CurrencyData, CwAccount, CwOrderBook, CwTicker, CwTickerRsp, CwTrade, OpenOrders,
    OpenOrdersReq, OrderBookReq, OrderRsp, PlaceOrderReq, TradeReq,
};

use super::model::{CurrencyPair, CwKline, CwOrder, KlineReq, OrderReq};

pub const EXCHANGE: Exchange = Exchange::CoinWSpot;
const PUBLIC_API: &str = "/api/v1/public";
const PRIVATE_API: &str = "/api/v1/private";

#[allow(dead_code)]
#[derive(Clone)]
pub struct CoinWRest {
    pub(crate) base_url: Url,
    pub(crate) client: Agent,
    pub(crate) config: ExConfig,
    pub(crate) exchange: Exchange,
}

impl Default for CoinWRest {
    fn default() -> Self {
        let config = ExConfig::default();
        Self::new(config, Exchange::CoinexSwap)
    }
}

impl CoinWRest {
    fn base_url(_config: &ExConfig) -> url::Url {
        Url::parse("https://api.coinw.com").unwrap()
    }
    pub fn new(config: ExConfig, exchange: Exchange) -> Self {
        let base_url = Self::base_url(&config);
        let agent = common::agent::new_agent(
            base_url.host().unwrap().to_string(),
            config.proxy.as_deref(),
        );
        Self {
            base_url,
            client: agent,
            config,
            exchange,
        }
    }
}

#[allow(dead_code)]
#[derive(serde::Deserialize, Debug)]
struct Rsp {
    code: String,
    msg: String,
    data: Option<RawValue>,
}

#[allow(dead_code)]
impl CoinWRest {
    pub fn req<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        method: &'static str,
        path: &str,
        body: &str,
        query_params: Command<REQ>,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let mut url = self.base_url.join(path)?;
        if required_auth {
            let query_string = SignPayload::new(&query_params.params, &self.config.key)
                .sign(&self.config.secret)?;
            let query_string = format!("command={}&{}", &query_params.command, query_string);
            url.set_query(Some(&query_string));
        } else {
            let query_string = serde_urlencoded::to_string(&query_params)?;
            url.set_query(Some(&query_string));
        }

        let req = self.client.request_url(method, &url);
        let req = req.set("Content-Type", "application/json");
        let rsp = req_get_resp::<Rsp>(req, body)?;
        if rsp.code != "200" {
            return Err(Error::new(&format!(
                "{method} {path} {query_params:?} {rsp:?}",
                method = method,
                path = path,
                query_params = query_params,
                rsp = rsp
            )));
        }

        let json = rsp.data.unwrap_or_default();
        let json = json.get();
        sonic_rs::from_str::<RSP>(json)
            .map_err(|err| Error::new(&format!("{method} {path} {query_params:?} {err} {json}")))
    }

    pub fn get<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_params: Command<REQ>,
    ) -> Result<RSP, Error> {
        self.req("GET", path, "", query_params, false)
    }

    pub fn get_signed<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_params: Command<REQ>,
    ) -> Result<RSP, Error> {
        self.req("GET", path, "", query_params, true)
    }

    pub fn post<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_params: Command<REQ>,
    ) -> Result<RSP, Error> {
        self.req("POST", path, "", query_params, true)
    }

    pub fn post_unsigned<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_params: Command<REQ>,
    ) -> Result<RSP, Error> {
        self.req("POST", path, "", query_params, false)
    }
}

#[derive(Serialize)]
struct SignPayload<'a, T: Serialize> {
    #[serde(flatten)]
    query_params: T,
    api_key: &'a str,
}

impl<'a, T: Serialize> SignPayload<'a, T> {
    fn new(query_params: T, access_key_id: &'a str) -> Self {
        Self {
            query_params,
            api_key: access_key_id,
        }
    }

    fn sort(&self) -> String {
        let payload = self;

        // 将Payload序列化为Value
        let value = to_value(payload).unwrap();
        if let Value::Object(map) = value {
            let mut query = BTreeMap::new();
            // 将value按照key的字典序进行排列
            for (key, value) in map {
                query.insert(key, value);
            }
            serde_urlencoded::to_string(&query).unwrap()
        } else {
            panic!("payload not a map");
        }
    }

    fn sign(&self, secret_key: &str) -> Result<String, Error> {
        let query_string = self.sort();
        let sign_msg = format!("{query_string}&secret_key={secret_key}");
        let mut hasher = Md5::new();
        hasher.update(sign_msg.as_bytes());
        let sign = hasher.finalize();
        let sign = format!("{:32X}", sign);
        let query_string = format!("{}&sign={sign}", serde_urlencoded::to_string(self)?);
        Ok(query_string)
    }
}

impl CoinWRest {
    pub fn currencies(&self) -> Result<Vec<CurrencyData>, Error> {
        let req = Command {
            command: "returnCurrencies".to_string(),
            params: None::<()>,
        };
        let rsp: Vec<CurrencyData> = self.get(PUBLIC_API, req)?;
        Ok(rsp)
    }

    pub fn symbols(&self) -> Result<Vec<CurrencyPair>, Error> {
        let req = Command {
            command: "returnSymbol".to_string(),
            params: None::<()>,
        };
        let rsp: Vec<CurrencyPair> = self.get(PUBLIC_API, req)?;
        Ok(rsp)
    }
}

impl MarketBase for CoinWRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        let req = Command {
            command: "returnTicker".to_string(),
            params: None::<()>,
        };
        let rsp: FxHashMap<Symbol, CwTicker> = self.get(PUBLIC_API, req)?;
        Ok(rsp
            .into_iter()
            .map(|(symbol, cw)| {
                let mut ticker = Ticker::from(cw);
                ticker.symbol = symbol;
                ticker
            })
            .collect())
    }

    /// 获取市场行情自定义交易对
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        self.get_tickers()?
            .into_iter()
            .find(|ticker| ticker.symbol == symbol)
            .ok_or_else(|| Error::new("symbol not found"))
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let req = Command {
            command: "returnTicker".to_string(),
            params: None::<()>,
        };
        let rsp: FxHashMap<Symbol, CwTickerRsp> = self.get(PUBLIC_API, req)?;
        let time = time_ms();
        Ok(rsp
            .into_iter()
            .map(|(symbol, cw)| cw.to_book_ticker(symbol.clone(), time))
            .collect())
    }

    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        self.get_book_tickers()?
            .into_iter()
            .find(|book_ticker| book_ticker.symbol == symbol)
            .ok_or_else(|| Error::new("symbol not found"))
    }

    fn get_order_book(&self, symbol: Symbol, mut depth: u32) -> Result<OrderBook, Error> {
        if depth > 20 {
            depth = 20;
        }
        let req = Command {
            command: "returnOrderBook".to_string(),
            params: Some(OrderBookReq {
                symbol: symbol.clone(),
                size: depth,
            }),
        };

        let rsp: CwOrderBook = self.get(PUBLIC_API, req)?;
        Ok(OrderBook {
            exchange: EXCHANGE,
            symbol,
            time_ms: time_ms(),
            asks: rsp.asks,
            bids: rsp.bids,
        })
    }

    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let req = Command {
            command: "returnChartData".to_string(),
            params: Some(KlineReq {
                currency_pair: symbol,
                period: 60,
                start: Some(begin_ms.to_string()),
                end: Some(end_ms.to_string()),
            }),
        };
        let rsp: Vec<CwKline> = self.get(PUBLIC_API, req)?;
        Ok(rsp.into_iter().map(Kline::from).collect())
    }

    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let rsp = self.symbols()?;
        Ok(rsp.into_iter().map(Market::from).collect())
    }

    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        self.get_markets()?
            .into_iter()
            .find(|market| market.symbol == symbol)
            .ok_or_else(|| Error::new("symbol not found"))
    }

    // /// 查询合约面值/乘数
    // fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
    //     unimplemented!("{:?}", self.exchange())
    // }
}

impl AccountBase for CoinWRest {
    /// 获取账户余额
    fn get_account(&self) -> Result<Account, Error> {
        let req = Command {
            command: "returnCompleteBalances".to_string(),
            params: None::<()>,
        };
        let rsp: FxHashMap<String, CwAccount> = self.post(PRIVATE_API, req)?;
        let asserts: Vec<Asset> = rsp
            .iter()
            .map(|(currency, cw)| Asset {
                asset: currency.to_owned(),
                balance: cw.available + cw.on_orders,
                available_balance: cw.available,
                frozen_balance: cw.on_orders,
                unrealized_pnl: Decimal::ZERO,
            })
            .collect();
        let (available, locked) = rsp.into_iter().fold(
            (Decimal::ZERO, Decimal::ZERO),
            |(mut available, mut locked), (_, cw)| {
                available += cw.available;
                locked += cw.on_orders;
                (available, locked)
            },
        );
        Ok(Account {
            exchange: EXCHANGE,
            balance: available + locked,
            margin_balance: available + locked,
            available_balance: available,
            frozen_balance: locked,
            unrealized_pnl: Decimal::ZERO,
            max_withdraw: available,
            assets: asserts,
        })
    }
}

impl OrderBase for CoinWRest {
    /* 订单成交相关 */
    /// 查询订单详情
    fn get_order_by_id(&self, _symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        let req = Command {
            command: "returnOrderTrades".to_string(),
            params: Some(OrderReq {
                order_number: order_id,
            }),
        };

        let rsp: CwOrder = self.post(PRIVATE_API, req)?;
        let mut order = Order::from(rsp);
        order_id.clone_into(&mut order.order_id);
        Ok(order)
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        let req = Command {
            command: "returnOpenOrders".to_string(),
            params: Some(OpenOrdersReq {
                currency_pair: symbol,
            }),
        };
        let rsp: Vec<OpenOrders> = self.post(PRIVATE_API, req)?;
        Ok(rsp.into_iter().map(Order::from).collect())
    }

    // /// 获取挂单列表
    // fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
    //     unimplemented!()
    // }

    /// 下单接口
    fn post_order(
        &self,
        mut order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = Command {
            command: "doTrade".to_string(),
            params: Some(PlaceOrderReq::from(&order)),
        };
        let rsp: OrderRsp = self.post(PRIVATE_API, req)?;
        order.order_id = rsp.order_number;

        log::info!("{:?}", order);
        Ok(order)
    }

    /// 撤销订单
    fn cancel_order(&self, _symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let req = Command {
            command: "cancelOrder".to_string(),
            params: Some(OrderReq {
                order_number: order_id,
            }),
        };
        let _: Value = self.post(PRIVATE_API, req)?;
        Ok(())
    }

    // /// 修改订单
    // fn amend_order(&self, order: &Order) -> Result<(), Error> {
    //     unimplemented!()
    // }

    /// 是否支持修改订单
    fn support_amend_order(&self) -> bool
    where
        Self: Sized,
    {
        false
    }

    /// 获取用户最近历史成交记录(最近在币安指的是7天，在gate指的是半年)
    fn get_user_trades(
        &self,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        symbol: Symbol,
        _order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        let req = Command {
            command: "getUserTrades".to_string(),
            params: Some(TradeReq {
                symbol: symbol.clone(),
                start_at: begin_ms,
                end_at: end_ms,
                limit: 100,
            }),
        };
        let rsp: Vec<CwTrade> = self.post(PRIVATE_API, req)?;
        Ok(rsp
            .into_iter()
            .map(|t| {
                let mut trade = Trade::from(t);
                trade.symbol = symbol.clone();
                trade
            })
            .collect())
    }
}
