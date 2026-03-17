use crate::base::MarketBase;

use super::model::*;
use super::prelude::*;
use base::rest::*;
use const_str::format as const_fmt;

/// web: dydx.trade or v4.testnet.dydx.exchange
#[derive(Clone)]
pub struct DydxSwapRest {
    base_url: Url,
    client: ureq::Agent,
    config: ExConfig,
    // cache base64 decode secret
    secret: Vec<u8>, // pub address: String,
}

const API_VERSION: &str = "/v3/";

impl DydxSwapRest {
    pub fn new(config: ExConfig) -> Self {
        let base_url = Self::base_url(&config);
        let agent = common::agent::new_agent(
            base_url.host().unwrap().to_string(),
            config.proxy.as_deref(),
        );
        let secret =
            base64::Engine::decode(&base64::prelude::BASE64_URL_SAFE, &config.secret).unwrap();
        Self {
            base_url,
            client: agent,
            config,
            secret,
        }
    }

    fn base_url(config: &ExConfig) -> Url {
        Url::parse(if config.is_testnet {
            const_fmt!("https://api.stage.dydx.exchange{API_VERSION}")
        } else {
            const_fmt!("https://api.dydx.exchange{API_VERSION}")
        })
        .unwrap()
    }
}

impl DydxSwapRest {
    pub fn req<T: serde::de::DeserializeOwned>(
        &self,
        RestReq {
            method,
            path,
            body,
            query_string,
            required_auth,
        }: RestReq<'_>,
    ) -> Result<T, Error> {
        let mut url = self.base_url.join(path)?;
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let mut req = self.client.request_url(method, &url);
        if required_auth {
            let time = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Iso8601::DEFAULT)
                .unwrap();
            let sign = rest_gen_sign(
                method,
                API_VERSION,
                path,
                query_string,
                &body,
                &time,
                &self.secret,
            );
            req = req.set("DYDX-PASSPHRASE", &self.config.passphrase);
            req = req.set("DYDX-API-KEY", &self.config.key);
            req = req.set("DYDX-TIMESTAMP", &time);
            req = req.set("DYDX-SIGNATURE", &sign);
        }
        let (status, resp) = send_req(req, &body)?;
        if !status.is_success() {
            let url = resp.get_url().to_string();
            let body = body_str(resp)?;
            return Err(Error::new(&format!("{url} {status} {body}")));
        }
        let body = body_str(resp)?;
        sonic_rs::from_str(&body)
            .map_err(|err| Error::new(&format!("{method} {path} {query_string} {err} {body}")))
    }
}

impl Default for DydxSwapRest {
    fn default() -> Self {
        Self::new(ExConfig::default())
    }
}

impl base::rest::ExchangeBase for DydxSwapRest {}

impl DydxSwapRest {
    pub fn markets(&self) -> Result<Vec<DydxMarket>, Error> {
        let rsp = self.req::<MarketsRsp>(RestReq {
            path: "markets",
            required_auth: false,
            ..Default::default()
        })?;
        Ok(rsp.markets.into_values().collect())
    }
    pub fn get_market(&self, symbol: DydxSymbol) -> Result<DydxMarket, Error> {
        let mut rsp = self.req::<MarketsRsp>(RestReq {
            path: "markets",
            query_string: &format!("market={symbol}"),
            required_auth: false,
            ..Default::default()
        })?;
        Ok(rsp.markets.remove(&symbol).unwrap())
    }
    /// https://api.dydx.exchange/v3/candles/ETH-USD?resolution=1DAY&limit=1
    /// return order by startedAt desc
    pub fn klines(&self, symbol: DydxSymbol, mut req: KlineQuery) -> Result<Vec<DydxKline>, Error> {
        let path = format!("candles/{symbol}");
        let limit = if let Some(limit) = req.limit {
            limit
        } else {
            req.limit = Some(100);
            100
        };
        let mut ret = Vec::with_capacity(limit as usize);
        loop {
            let rsp = self.req::<KlineRsp>(RestReq {
                path: &path,
                query_string: &serde_urlencoded::to_string(&req)?,
                required_auth: false,
                ..Default::default()
            })?;
            if rsp.candles.len() < limit as usize || req.to.is_none() {
                ret.extend(rsp.candles);
                break;
            }
            req.to = Some(rsp.candles.last().unwrap().started_at);
            ret.extend(rsp.candles);
        }
        // sort by time asc before convert back to base::Kline
        ret.reverse();
        Ok(ret)
    }
}

#[allow(unused_variables)]
impl MarketBase for DydxSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    /// 获取服务器时间(ms)
    fn server_time(&self) -> Result<u64, Error> {
        #[derive(Deserialize)]
        struct Rsp {
            epoch: f64,
        }
        let ret = self.req::<Rsp>(RestReq {
            path: "time",
            required_auth: false,
            ..Default::default()
        })?;
        Ok((ret.epoch * 1000.0) as u64)
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        Ok(self.markets()?.into_iter().map(Into::into).collect())
    }
    /// 获取市场行情自定义交易对
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        Ok(self.get_market(symbol.into())?.into())
    }
    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        Ok((&self.get_order_book(symbol, 1)?).into())
    }
    fn get_order_book(&self, symbol: Symbol, _depth: u32) -> Result<OrderBook, Error> {
        let dydx_symbol = DydxSymbol::from(symbol.clone());
        let rsp = self.req::<OrderBookRest>(RestReq {
            path: &format!("orderbook/{dydx_symbol}"),
            required_auth: false,
            ..Default::default()
        })?;
        let mut rsp = OrderBook::from(rsp);
        rsp.symbol = symbol;
        Ok(rsp)
    }
    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let from = DateTime::from_timestamp_millis(begin_ms as _).unwrap();
        let to = DateTime::<Utc>::from_timestamp(
            end_ms as i64 / 1000,
            (end_ms as u32 % 1000) * 1000 * 1000,
        )
        .unwrap();
        let ret = self.klines(
            symbol.into(),
            KlineQuery {
                resolution: "1MIN",
                from: Some(from),
                to: Some(to),
                limit: Some(100),
            },
        )?;
        Ok(ret.into_iter().map(Into::into).collect())
    }
    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        Ok(self.markets()?.into_iter().map(Into::into).collect())
    }
    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        Ok(self.get_market(symbol.into())?.into())
    }
    /// TODO
    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        Ok(Vec::new())
    }
    /// TODO
    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        Ok(Funding::default())
    }
    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        Ok(Decimal::ONE)
    }
}

impl DydxSwapRest {
    pub fn account(&self) -> Result<DydxAccount, Error> {
        let rsp = self
            .req::<[AccountsRsp; 1]>(RestReq {
                path: "accounts",
                ..Default::default()
            })
            .unwrap();
        let [rsp] = rsp;
        let [r] = rsp.accounts;
        Ok(r)
    }
    pub fn positions(&self, symbol: Option<Symbol>) -> Result<Vec<DydxPosition>, Error> {
        let query = if let Some(symbol) = symbol {
            format!("market={}", DydxSymbol::from(symbol))
        } else {
            "".to_string()
        };
        Ok(self
            .req::<PositionsRsp>(RestReq {
                path: "positions",
                query_string: &query,
                ..Default::default()
            })?
            .positions)
    }
}

#[allow(unused_variables)]
impl base::rest::AccountBase for DydxSwapRest {
    /// TODO should parse uuid and % u64::MAX
    fn get_user_id(&self) -> Result<u64, Error> {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let uuid = self.account()?.id;
        let mut hasher = DefaultHasher::new();
        uuid.hash(&mut hasher);
        let hash = hasher.finish();
        Ok(hash)
    }
    fn get_account(&self) -> Result<Account, Error> {
        Ok(self.account()?.into())
    }
    fn is_dual_side(&self) -> Result<bool, Error> {
        Ok(false)
    }
    fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
        if !in_dual_side {
            return Ok(());
        }
        Err(Error::new("doesn't support set_dual_side"))
    }
    /// 获取持仓信息(包含全仓/逐仓信息)
    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
        Ok(self
            .positions(Some(symbol))?
            .into_iter()
            .map(Into::into)
            .collect())
    }
    /// 获取所有持仓
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        Ok(self.positions(None)?.into_iter().map(Into::into).collect())
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        unimplemented!()
    }
}

#[allow(unused_variables)]
impl base::rest::OrderBase for DydxSwapRest {
    /* 订单成交相关 */
    /// 查询订单详情
    fn get_order_by_id(&self, symbol: Symbol, _order_id: OrderId) -> Result<Order, Error> {
        unimplemented!()
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        unimplemented!()
    }

    fn post_order(&self, order: Order, _params: Option<PostOrderParams>) -> Result<Order, Error> {
        unimplemented!()
    }

    /// 撤销订单
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        unimplemented!()
    }

    /// 修改订单
    fn amend_order(&self, order: &Order) -> Result<(), Error> {
        unimplemented!()
    }

    /// 是否支持修改订单
    fn support_amend_order(&self) -> bool
    where
        Self: Sized,
    {
        false
    }

    // 批量撤销订单
    // 撤销所有订单
}
