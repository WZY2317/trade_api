use super::prelude::*;
use base::rest::*;
use rustc_hash::FxHashMap;
use serde::de::DeserializeOwned;
use ureq::Agent;

const API_URL: &str = "https://api.coinex.com/perpetual/v1/";
const API_BASE_URL: &str = "https://api.coinex.com";
const PATH_TIME: &str = "time";
const PATH_MARKET: &str = "market/list";
const PATH_ASSET: &str = "asset/query";
const PATH_POS: &str = "position/pending";
const FINISHED_ORDER: &str = "order/finished";
const PATH_ORDER_STATUS: &str = "futures/order-status";
const PATH_CANCEL_ALL_ORDERS: &str = "futures/cancel-all-order";

#[derive(Clone)]
pub struct CoinexSwapRest {
    base_url: Url,
    client: Agent,
    access_id: String,
    secret: String,
}

impl CoinexSwapRest {
    fn base_url(_config: &ExConfig) -> url::Url {
        API_URL.parse().unwrap()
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
            access_id: config.key,
            secret: config.secret,
        }
    }
}

pub(crate) fn sha256(msg: String) -> String {
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    hasher.update(msg.as_bytes());
    let digest = hasher.finalize();
    format!("{digest:02x}")
}

#[derive(Serialize)]
struct Payload<T: Serialize> {
    #[serde(flatten)]
    payload: T,
    /// ms
    timestamp: u64,
}

impl CoinexSwapRest {
    #[inline]
    pub fn get<I: Serialize, O: DeserializeOwned>(
        &self,
        path: &'static str,
        payload: I,
    ) -> Result<O, Error> {
        self.req("GET", path, payload, false)
    }
    #[inline]
    pub fn get_signed<I: Serialize, O: DeserializeOwned>(
        &self,
        path: &'static str,
        payload: I,
    ) -> Result<O, Error> {
        self.req("GET", path, payload, true)
    }
    #[inline]
    pub fn post<I: Serialize, O: DeserializeOwned>(
        &self,
        path: &'static str,
        payload: I,
    ) -> Result<O, Error> {
        self.req("POST", path, payload, true)
    }

    #[inline]
    fn req<REQ: Serialize, RSP: DeserializeOwned>(
        &self,
        method: &'static str,
        path: &'static str,
        query: REQ,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let query = if required_auth {
            serde_urlencoded::to_string(&Payload {
                payload: query,
                timestamp: common::time_ms(),
            })?
        } else {
            serde_urlencoded::to_string(query).unwrap()
        };
        let mut url = self.base_url.join(path)?;
        let body = if method == "GET" {
            if !query.is_empty() {
                url.set_query(Some(&query));
            }
            ""
        } else {
            query.as_str()
        };

        let mut req = self.client.request_url(method, &url);
        if required_auth {
            let sign_msg = format!("{query}&secret_key={}", self.secret);
            let sign = sha256(sign_msg);
            req = req.set("AccessId", &self.access_id);
            req = req.set("Authorization", &sign);
        }

        let rsp = send_req_get_resp(req, body)?;
        if rsp.code != Resp::SUCCESS {
            return Err(Error::new(&format!("{method} {path} {query} {rsp:?}",)));
        }
        let json = rsp.data.get();
        sonic_rs::from_str::<RSP>(json)
            .map_err(|err| Error::new(&format!("{method} {path} {query} {err} {json}")))
    }
}

fn req_paged<T, F: Fn(PageParams) -> Result<Records<T>, Error>>(
    req: F,
    mut params: PageParams,
) -> Result<Vec<T>, Error> {
    let limit = params.limit as usize;
    let mut ret = Vec::with_capacity(limit);
    loop {
        let rsp = req(params.clone())?;
        let len = rsp.records.len();
        ret.extend(rsp.records);
        if len == limit {
            params.offset += limit as u32;
        } else {
            break;
        }
        // 避免coinex限流
        // std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Ok(ret)
}

impl ExchangeBase for CoinexSwapRest {}

impl CoinexSwapRest {
    pub fn markets(&self) -> Result<Vec<CoinexMarket>, Error> {
        let markets = self.get::<_, Vec<CoinexMarket>>(PATH_MARKET, ())?;
        Ok(markets.into_iter().filter(|x| x.is_open()).collect())
    }
    #[inline]
    pub fn ticker(&self, symbol: Symbol) -> Result<TickerRsp, Error> {
        self.get("market/ticker", MarketReq::new(symbol))
    }
    pub fn tickers(&self) -> Result<impl IntoIterator<Item = (Symbol, CeTicker, u64)>, Error> {
        let tickers = self.get::<_, TickerAllRsp>("market/ticker/all", ())?;
        Ok(tickers.tickers())
    }
    #[allow(clippy::type_complexity)]
    pub fn market_limit_config(
        &self,
    ) -> Result<FxHashMap<CeSymbol, Vec<(Decimal, Decimal, Decimal)>>, Error> {
        self.get("market/limit_config", ())
    }
}

impl MarketBase for CoinexSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        self.get(PATH_TIME, ())
    }
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        Ok(self
            .tickers()?
            .into_iter()
            .map(|(s, t, time_ms)| t.cvt2ticker(s, time_ms))
            .collect())
    }
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        let t = self.ticker(symbol.clone())?;
        Ok(t.ticker.cvt2ticker(symbol, t.date))
    }
    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        Ok(self
            .tickers()?
            .into_iter()
            .map(|(s, t, time_ms)| t.cvt2book_ticker(s, time_ms))
            .collect())
    }
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let t = self.ticker(symbol.clone())?;
        Ok(t.ticker.cvt2book_ticker(symbol, t.date))
    }

    #[allow(unused_variables)]
    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let req = OrderBookReq::new(symbol.clone(), depth);
        let time_ms = common::time_ms();
        let ce_order_book: CeDepth = self.get("market/depth", req)?;
        let order_book = OrderBook {
            exchange: EXCHANGE,
            symbol,
            time_ms,
            asks: ce_order_book.asks,
            bids: ce_order_book.bids,
        };
        Ok(order_book)
    }

    #[allow(unused_variables)]
    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        // TODO
        Ok(vec![Kline::default()])
    }
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        Ok(self.markets()?.into_iter().map(Into::into).collect())
    }
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        Ok(self
            .get_markets()?
            .into_iter()
            .find(|x| x.symbol == symbol)
            .unwrap())
    }
    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let market = self
            .markets()?
            .into_iter()
            .map(|m| (m.name.0, (m.funding.interval / 3600) as u8))
            .collect::<FxHashMap<_, _>>();
        Ok(self
            .tickers()?
            .into_iter()
            .map(|(s, t, time_ms)| {
                let fund_interval_hour = market.get(&s).unwrap_or(&8);
                t.cvt2funding(*fund_interval_hour, s, time_ms)
            })
            .collect())
    }
    #[allow(unused_variables)]
    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let ticker = self.ticker(symbol.clone())?;
        let ce_symbol = CeSymbol::from(symbol.clone());
        let market = self
            .markets()?
            .into_iter()
            .find(|x| x.name == ce_symbol)
            .unwrap();
        Ok(ticker
            .ticker
            .cvt2funding((market.funding.interval / 3600) as u8, symbol, ticker.date))
    }

    fn max_position_amount(&self, leverage: u8) -> Result<FxHashMap<Symbol, MaxPosition>, Error> {
        let leverage = Decimal::from(leverage);
        let r = self.market_limit_config()?;
        Ok(r.into_iter()
            .map(|(k, mut v)| {
                v.sort_unstable_by_key(|x| x.1);
                let (max_size, lever, _) = if let Some(x) = v.iter().find(|x| x.1 == leverage) {
                    x
                } else {
                    log::warn!("coinex unsupported leverage {leverage} for {k}");
                    v.iter()
                        .rev()
                        .find(|x| leverage > x.1)
                        .unwrap_or_else(|| v.last().unwrap())
                };
                (
                    Symbol::from(k),
                    MaxPosition {
                        max_leverage: (*lever).try_into().unwrap(),
                        max_sz: MaxSz::Amount(*max_size),
                    },
                )
            })
            .collect())
    }

    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        let symbol = CeSymbol::from(symbol);
        Ok(self
            .markets()?
            .into_iter()
            .find(|x| x.name == symbol)
            .unwrap()
            .multiplier)
    }
}

impl CoinexSwapRest {
    fn last_finished_order(&self) -> Result<CeOrder, Error> {
        // 该接口不能分页
        let mut rsp: Records<CeOrder> = self.get_signed(
            FINISHED_ORDER,
            PageParams {
                limit: 1,
                ..Default::default()
            },
        )?;
        debug_assert!(rsp.records.len() == 1);
        Ok(rsp.records.remove(0))
    }
    pub fn position(&self, symbol: Symbol) -> Result<CePos, Error> {
        let mut rsp: Vec<CePos> = self.get_signed(PATH_POS, MarketReq::new(symbol))?;
        if rsp.is_empty() {
            return Err(Error::new("position empty"));
        }
        Ok(rsp.remove(0))
    }
    pub fn close_order(
        &self,
        order: Order,
        position_id: u64,
        is_close_all: bool,
    ) -> Result<(), Error> {
        let path = if order.typ == OrderType::Limit {
            "order/close_limit"
        } else {
            "order/close_market"
        };
        assert!(order.reduce_only);
        let mut params = PostOrderReq::from(&order);
        params.position_id = Some(position_id);
        if is_close_all {
            params.amount = None;
        }
        let _r: OrderIdRsp = self.post(path, params)?;
        Ok(())
    }
    #[allow(dead_code)]
    pub fn finished_orders(&self, params: PageParams) -> Result<Vec<CeOrder>, Error> {
        req_paged(|p| self.get_signed("order/finished", p), params)
    }
    #[cfg(not)]
    pub fn pos_fund(&self, params: PageParams) -> Result<Vec<PosFund>, Error> {
        req_paged(|p| self.get_signed("position/funding", p), params)
    }
}

#[allow(unused_variables)]
impl AccountBase for CoinexSwapRest {
    /* 账户与持仓相关 */
    fn get_user_id(&self) -> Result<u64, Error> {
        Ok(self.last_finished_order()?.user_id as _)
    }
    /// 获取账户余额
    fn get_account(&self) -> Result<Account, Error> {
        let rsp: AccountResp = self.get_signed(PATH_ASSET, ())?;
        Ok(rsp.into())
    }
    /// 查询账户流水/余额变动
    fn get_incomes(
        &self,
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Vec<Income>, Error> {
        // TODO 聚合资金费率历史和仓位/订单历史的流水记录
        Err(Error::new("unsupported"))
    }
    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        #[derive(Serialize)]
        struct Req {
            leverage: String,
            market: CeSymbol,
            position_type: PosType,
        }
        let position_type = self
            .position(symbol.clone())
            .map(|x| x.r#type)
            .unwrap_or_default();
        let params = Req {
            leverage: leverage.to_string(),
            market: symbol.into(),
            position_type,
        };
        let _r: RawValue = self.post("market/adjust_leverage", params)?;
        Ok(Market::MAX_NOTIONAL)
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
        let pos: Vec<CePos> = self.get_signed(PATH_POS, MarketReq::new(symbol.clone()))?;
        let mut pos: Vec<Position> = pos.into_iter().map(Into::into).collect();
        if pos.is_empty() {
            // 如果仓位为零返回空数组，则填充两个全为零的空多仓位，避免策略通过rest更新单个交易对仓位失败
            let p = Position {
                exchange: EXCHANGE,
                symbol,
                position_side: PosSide::Long,
                leverage: 0,
                ..Default::default()
            };
            pos = vec![
                Position {
                    position_side: PosSide::Short,
                    ..p.clone()
                },
                p,
            ];
        }
        Ok(pos)
    }
    /// 获取所有持仓
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let pos: Vec<CePos> = self.get_signed(PATH_POS, ())?;
        Ok(pos.into_iter().map(Into::into).collect())
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let last_order = self.last_finished_order()?;
        Ok(CommissionRate {
            symbol,
            maker_commission_rate: last_order.maker_fee,
            taker_commission_rate: last_order.taker_fee,
        })
    }
}

#[derive(Deserialize)]
struct OrderIdRsp {
    order_id: u64,
}

#[inline]
fn order_api_path(order_type: OrderType) -> &'static str {
    if order_type == OrderType::Limit {
        "order/put_limit"
    } else {
        "order/put_market"
    }
}

impl OrderBase for CoinexSwapRest {
    #[allow(unused_variables)]
    fn get_order_by_id(&self, symbol: Symbol, _order_id: OrderId) -> Result<Order, Error> {
        unimplemented!()
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        let params = PageParams {
            market: CeSymbol::from(symbol).to_string(),
            ..Default::default()
        };
        let rsp: Vec<CeOrder> = req_paged(|p| self.get_signed("order/pending", p), params)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取挂单列表
    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let rsp: Vec<CeOrder> = req_paged(
            |p| self.get_signed("order/pending", p),
            PageParams::default(),
        )?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 下单接口
    fn post_order(
        &self,
        mut order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let path = order_api_path(order.typ);
        let rsp: OrderIdRsp = self.post(path, PostOrderReq::from(&order))?;
        order.order_id = rsp.order_id.to_string();
        Ok(order)
    }

    /// 撤销订单
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        #[derive(Serialize)]
        struct Params {
            market: CeSymbol,
            order_id: String,
        }
        let _rsp: OrderIdRsp = self.post(
            "order/cancel",
            Params {
                market: symbol.into(),
                order_id: order_id.to_string(),
            },
        )?;
        Ok(())
    }

    /// 修改订单 coinex 订单id会变，老的订单id会先撤单推送再new订单推送
    fn amend_order(&self, order: &Order) -> Result<(), Error> {
        #[derive(Serialize)]
        struct Params {
            market: CeSymbol,
            order_id: String,
            price: Decimal,
            amount: Decimal,
        }
        let _rsp: OrderIdRsp = self.post(
            "order/modify",
            Params {
                market: order.symbol.clone().into(),
                order_id: order.order_id.clone(),
                price: order.price,
                amount: order.amount,
            },
        )?;
        Ok(())
    }

    /// 获取用户最近历史成交记录(最近在币安指的是7天，在gate指的是半年)
    #[allow(unused_variables)]
    fn get_user_trades(
        &self,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        symbol: Symbol,
        order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        let params = PageParams {
            market: CeSymbol::from(symbol).to_string(),
            start_time: begin_ms.map(|x| x / 1000),
            end_time: begin_ms.map(|x| x / 1000),
            ..Default::default()
        };
        let rsp: Vec<CeTrade> = req_paged(|p| self.get_signed("market/user_deals", p), params)?;

        Ok(rsp.into_iter().map(Into::into).collect())
    }
    // 批量撤销订单
    // 撤销所有订单
}

const V1_PREFIX: ApiVersion = ApiVersion::V1("/perpetual/v1/");
const V2_PREFIX: ApiVersion = ApiVersion::V2("/v2/");

pub enum ApiVersion {
    V1(&'static str),
    V2(&'static str),
}

/// CoinEx API
///
/// ### 参见文档：
/// - [V1](https://docs.coinex.com/api/v1/zh-TW/futures/)
/// - [V2](https://docs.coinex.com/api/v2/)
#[derive(Clone)]
pub struct CeSwapAsyncRest {
    base_url: Url,
    client: Client,
    access_id: HeaderValue,
    secret: String,
    market_type: MarketType,
}
impl CeSwapAsyncRest {
    pub fn new(conf: ExConfig) -> Self {
        Self {
            base_url: API_BASE_URL.parse().unwrap(),
            client: new_async_rest_client(None, conf.proxy.as_deref()),
            access_id: HeaderValue::from_str(&conf.key).unwrap(),
            secret: conf.secret,
            market_type: MarketType::Futures,
        }
    }
    pub async fn req<REQ: Serialize, RSP: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        version: ApiVersion,
        path: &'static str,
        query: REQ,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let req = match version {
            ApiVersion::V1(v) => {
                let query = if required_auth {
                    serde_urlencoded::to_string(&Payload {
                        payload: query,
                        timestamp: common::time_ms(),
                    })?
                } else {
                    serde_urlencoded::to_string(query).unwrap()
                };
                let mut url = self.base_url.join(v)?.join(path)?;
                let body = if method == Method::GET {
                    if !query.is_empty() {
                        url.set_query(Some(&query));
                    }
                    ""
                } else {
                    query.as_str()
                };
                let mut req = self.client.request(method.clone(), url);
                req = self.v1_sign(&query, req)?;

                if !body.is_empty() {
                    let body = body.to_string();
                    req = req.body(body);
                }
                req
            }
            ApiVersion::V2(v) => {
                let (query, body) = match method {
                    Method::POST => ("".to_string(), sonic_rs::to_string(&query)?),
                    _ => (serde_urlencoded::to_string(&query)?, "".to_string()),
                };
                let mut url = self.base_url.join(v)?.join(path)?;
                if !query.is_empty() {
                    url.set_query(Some(&query));
                }
                let mut req = self.client.request(method.clone(), url);
                req = self.v2_sign(method, v, path, &query, &body, req)?;

                if !body.is_empty() {
                    req = req.header("Content-Type", "application/json");
                    req = req.body(body);
                }
                req
            }
        };

        let rsp = req.send().await?.error_for_status()?.bytes().await?;
        let rsp = sonic_rs::from_slice::<Resp>(&rsp)?;
        if rsp.code != Resp::SUCCESS {
            return Err(Error::new(&format!("{path} {rsp:?}",)));
        }
        let json = rsp.data.get();
        sonic_rs::from_str::<RSP>(json).map_err(|err| Error::new(&format!("{path} {err} {json}")))
    }

    fn v1_sign(
        &self,
        query: &str,
        mut req: reqwest::RequestBuilder,
    ) -> Result<reqwest::RequestBuilder, Error> {
        let sign_msg = format!("{}&secret_key={}", query, self.secret);
        let sign = sha256(sign_msg);
        req = req.header("AccessId", &self.access_id);
        req = req.header("Authorization", HeaderValue::from_str(&sign)?);
        Ok(req)
    }
    fn v2_sign(
        &self,
        method: Method,
        version: &'static str,
        path: &'static str,
        query: &str,
        body: &str,
        mut req: reqwest::RequestBuilder,
    ) -> Result<reqwest::RequestBuilder, Error> {
        let timestamp = common::time_ms().to_string();
        let mut sign_msg = format!("{}{}{}", method, version, path);
        if !query.is_empty() {
            sign_msg.push('?');
            sign_msg.push_str(query);
        }
        sign_msg.push_str(body);
        sign_msg.push_str(&timestamp);
        sign_msg.push_str(&self.secret);
        let sign = sha256(sign_msg);
        req = req.header("X-COINEX-KEY", &self.access_id);
        req = req.header("X-COINEX-SIGN", &sign);
        req = req.header("X-COINEX-TIMESTAMP", &timestamp);
        Ok(req)
    }
    #[inline]
    pub async fn get<REQ: Serialize, RSP: DeserializeOwned>(
        &self,
        version: ApiVersion,
        path: &'static str,
        query: REQ,
    ) -> Result<RSP, Error> {
        self.req(Method::GET, version, path, query, false).await
    }
    #[inline]
    pub async fn get_signed<REQ: Serialize, RSP: DeserializeOwned>(
        &self,
        version: ApiVersion,
        path: &'static str,
        query: REQ,
    ) -> Result<RSP, Error> {
        self.req(Method::GET, version, path, query, true).await
    }
    #[inline]
    pub async fn post<REQ: Serialize, RSP: DeserializeOwned>(
        &self,
        version: ApiVersion,
        path: &'static str,
        query: REQ,
    ) -> Result<RSP, Error> {
        self.req(Method::POST, version, path, query, true).await
    }
}

impl CeSwapAsyncRest {
    async fn last_finished_order(&self) -> Result<CeOrder, Error> {
        let mut rsp: Records<CeOrder> = self
            .get_signed(
                V1_PREFIX,
                FINISHED_ORDER,
                PageParams {
                    limit: 1,
                    ..Default::default()
                },
            )
            .await?;
        Ok(rsp.records.remove(0))
    }

    async fn markets(&self) -> Result<Vec<CoinexMarket>, Error> {
        let markets = self
            .get::<_, Vec<CoinexMarket>>(V1_PREFIX, PATH_MARKET, ())
            .await?;
        Ok(markets.into_iter().filter(|x| x.is_open()).collect())
    }

    async fn tickers(&self) -> Result<impl IntoIterator<Item = (Symbol, CeTicker, u64)>, Error> {
        let tickers = self
            .get::<_, TickerAllRsp>(V1_PREFIX, "market/ticker/all", ())
            .await?;
        Ok(tickers.tickers())
    }

    async fn position(&self, symbol: Symbol) -> Result<CePos, Error> {
        let mut rsp: Vec<CePos> = self
            .get_signed(V1_PREFIX, PATH_POS, MarketReq::new(symbol))
            .await?;
        if rsp.is_empty() {
            return Err(Error::new("position empty"));
        }
        Ok(rsp.remove(0))
    }

    pub async fn server_time_v2(&self) -> Result<u64, Error> {
        #[derive(Deserialize, Debug)]
        struct Data {
            timestamp: u64,
        }
        let result: Data = self.get(V2_PREFIX, PATH_TIME, ()).await?;
        Ok(result.timestamp)
    }

    pub async fn server_time_v1(&self) -> Result<u64, Error> {
        self.get(V1_PREFIX, PATH_TIME, ()).await
    }

    /// 根据市场价平仓
    pub async fn close_position_by_market(
        &self,
        symbol: Symbol,
        amount: Option<Decimal>,
    ) -> Result<Order, Error> {
        #[derive(Serialize, Debug)]
        struct Params {
            market: CeSymbol,
            market_type: MarketType,
            r#type: CeOrderTypeV2,
            /// 委托数量，不传则为全平
            #[serde(skip_serializing_if = "Option::is_none")]
            amount: Option<Decimal>,
        }

        let order: CeOrderV2 = self
            .post(
                V2_PREFIX,
                "futures/close-position",
                Params {
                    market: CeSymbol::from(symbol),
                    market_type: self.market_type,
                    r#type: CeOrderTypeV2::market,
                    amount,
                },
            )
            .await?;

        Ok(order.into())
    }

    /// 获取当前持仓(V2)
    /// 默认10条
    pub async fn get_positions_v2(&self) -> Result<Vec<CePos2>, Error> {
        self.get_signed(
            V2_PREFIX,
            "futures/pending-position",
            (("market_type", self.market_type),),
        )
        .await
    }

    /// 获取当前持仓(V1)
    pub async fn get_positions_v1(&self) -> Result<Vec<CePos>, Error> {
        self.get_signed(V1_PREFIX, PATH_POS, ()).await
    }

    /// 下单接口V2
    pub async fn post_order_v2(&self, mut order: Order) -> Result<Order, Error> {
        #[derive(Serialize)]
        struct PostOrderReqV2 {
            market: CeSymbol,
            market_type: MarketType,
            side: Side,
            r#type: CeOrderTypeV2,
            price: Decimal,
            amount: Decimal,
            #[serde(skip_serializing_if = "Option::is_none")]
            client_id: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            is_hide: Option<bool>,
        }

        let res: CeOrderV2 = self
            .post(
                V2_PREFIX,
                "futures/order",
                PostOrderReqV2 {
                    market: CeSymbol(order.symbol.clone()),
                    market_type: MarketType::Futures,
                    side: order.side,
                    r#type: CeOrderTypeV2::try_from((order.typ, order.time_in_force))?,
                    price: order.price,
                    amount: order.amount,
                    client_id: order.custom_order_id.clone(),
                    is_hide: None,
                },
            )
            .await?;
        order.order_id = res.order_id.to_string();
        Ok(order)
    }

    /// 下单接口V1
    pub async fn post_order_v1(&self, mut order: Order) -> Result<Order, Error> {
        let path = order_api_path(order.typ);
        let rsp: OrderIdRsp = self
            .post(V1_PREFIX, path, PostOrderReq::from(&order))
            .await?;
        order.order_id = rsp.order_id.to_string();
        Ok(order)
    }

    /// 获取现货账户余额
    pub async fn get_assets_spot_balance(&self) -> Result<Option<Vec<CeAssetV2>>, Error> {
        self.get_signed(V2_PREFIX, "assets/spot/balance", ()).await
    }

    /// 获取合约账户余额
    pub async fn get_assets_futures_balance(&self) -> Result<Option<Vec<CeAssetV2>>, Error> {
        self.get_signed(V2_PREFIX, "assets/futures/balance", ())
            .await
    }

    /// 获取理财账户余额
    pub async fn get_assets_financial_balance(&self) -> Result<Option<Vec<CeAssetV2>>, Error> {
        self.get_signed(V2_PREFIX, "assets/financial/balance", ())
            .await
    }

    /// 获取资产划转记录
    pub async fn get_assets_transfer_history(
        &self,
        ccy: QuoteCcy,
        transfer_type: MarketType,
    ) -> Result<Vec<AssetsTransferHistory>, Error> {
        #[derive(Serialize)]
        struct Params {
            transfer_type: MarketType,
            ccy: QuoteCcy,
        }
        self.get_signed(
            V2_PREFIX,
            "assets/transfer-history",
            Params { ccy, transfer_type },
        )
        .await
    }

    /// 资产划转
    pub async fn post_assets_transfer(
        &self,
        from_account_type: MarketType,
        to_account_type: MarketType,
        ccy: QuoteCcy,
        amount: Decimal,
    ) -> Result<(), Error> {
        #[derive(Serialize)]
        struct Params {
            ccy: QuoteCcy,
            from_account_type: MarketType,
            to_account_type: MarketType,
            amount: Decimal,
        }

        self.post::<_, ()>(
            V2_PREFIX,
            "assets/transfer",
            Params {
                ccy,
                from_account_type,
                to_account_type,
                amount,
            },
        )
        .await?;
        Ok(())
    }

    /// 合约 - 查询订单状态
    pub async fn get_futures_order_status(
        &self,
        symbol: CeSymbol,
        order_id: OrderId<'_>,
    ) -> Result<Order, Error> {
        let order: CeOrderV2 = self
            .get_signed(
                V2_PREFIX,
                "futures/order-status",
                (("market", symbol), ("order_id", order_id)),
            )
            .await?;
        Ok(order.into())
    }

    /// 合约 - 取消订单
    pub async fn cancel_order_v2(
        &self,
        symbol: Symbol,
        order_id: OrderId<'_>,
    ) -> Result<Order, Error> {
        #[derive(Serialize)]
        struct Params {
            market: CeSymbol,
            market_type: MarketType,
            order_id: u64,
        }
        let params = Params {
            market: symbol.into(),
            market_type: self.market_type,
            order_id: order_id.parse::<u64>().unwrap(),
        };
        let mut order: CeOrderV2 = self.post(V2_PREFIX, "futures/cancel-order", params).await?;
        if order.status.is_none() {
            order.status = Some(CeOrderStatusV2::Canceled);
        }

        Ok(order.into())
    }

    /// 撤销订单
    pub async fn cancel_order_v1(
        &self,
        symbol: Symbol,
        order_id: OrderId<'_>,
    ) -> Result<(), Error> {
        #[derive(Serialize)]
        struct Params<'a> {
            market: CeSymbol,
            order_id: OrderId<'a>,
        }
        let _rsp: OrderIdRsp = self
            .post(
                V1_PREFIX,
                "order/cancel",
                Params {
                    market: symbol.into(),
                    order_id,
                },
            )
            .await?;
        Ok(())
    }

    /// 获取已完成委托单
    pub async fn get_futures_finished_orders(&self) -> Result<Vec<Order>, Error> {
        let orders: Vec<CeOrderV2> = self
            .get_signed(
                V2_PREFIX,
                "futures/finished-order",
                (("market_type", self.market_type),),
            )
            .await?;
        Ok(orders.into_iter().map(Into::into).collect())
    }
}

impl AsyncRest for CeSwapAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    async fn force_close_position(
        &self,
        position: &Position,
        _params: Option<PostOrderParams>,
    ) -> Result<Option<Order>, Error> {
        self.close_position_by_market(position.symbol.clone(), None)
            .await?;
        Ok(None)
    }

    async fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        #[derive(Serialize)]
        struct Req {
            leverage: String,
            market: CeSymbol,
            position_type: PosType,
        }

        let position_type = self
            .position(symbol.clone())
            .await
            .map(|x| x.r#type)
            .unwrap_or_default();
        let params = Req {
            leverage: leverage.to_string(),
            market: symbol.into(),
            position_type,
        };

        let _r: RawValue = self
            .post(V1_PREFIX, "market/adjust_leverage", params)
            .await?;
        Ok(Market::MAX_NOTIONAL)
    }

    #[inline]
    async fn server_time(&self) -> Result<u64, Error> {
        self.server_time_v2().await
    }

    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let markets = self
            .get::<_, Vec<CoinexMarket>>(V1_PREFIX, PATH_MARKET, ())
            .await?;
        Ok(markets
            .into_iter()
            .filter(|x| x.is_open())
            .map(Into::into)
            .collect())
    }
    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let market = self
            .markets()
            .await?
            .into_iter()
            .map(|m| (m.name.0, (m.funding.interval / 3600) as u8))
            .collect::<FxHashMap<_, _>>();
        Ok(self
            .tickers()
            .await?
            .into_iter()
            .map(|(s, t, time_ms)| {
                let fund_interval_hour = market.get(&s).unwrap_or(&8);
                t.cvt2funding(*fund_interval_hour, s, time_ms)
            })
            .collect())
    }
    /* private api */
    async fn get_user_id(&self) -> Result<u64, Error> {
        Ok(self.last_finished_order().await?.user_id as _)
    }
    async fn get_account(&self) -> Result<Account, Error> {
        let rsp: AccountResp = self.get_signed(V1_PREFIX, PATH_ASSET, ()).await?;
        Ok(rsp.into())
    }
    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let pos = self.get_positions_v2().await?;
        Ok(pos.into_iter().map(Into::into).collect())
    }

    #[inline]
    async fn post_order(
        &self,
        order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        self.post_order_v2(order).await
    }

    #[inline]
    async fn cancel_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        self.cancel_order_v2(symbol, order_id).await?;
        Ok(())
    }
    async fn post_plan_order(
        &self,
        mut order: PlanOrder,
        _params: Option<PostOrderParams>,
    ) -> Result<PlanOrder, Error> {
        let req = PostPlanOrderReq::new(&order, self.market_type);
        let rsp: PlanOrderRsp = self.post(V2_PREFIX, "futures/stop-order", req).await?;

        order.order_id = rsp.stop_id.to_string();

        Ok(order)
    }

    async fn set_position_tpsl(&self, symbol: Symbol, arg: TpslArg) -> Result<(), Error> {
        let rsp: CePos2 = match arg {
            TpslArg::Tp(price_arg) => {
                let req = PositionTpReq {
                    market: symbol.into(),
                    market_type: MarketType::Futures,
                    take_profit_price: price_arg.price(),
                    take_profit_type: tpsl_type(&price_arg),
                };
                self.post(V2_PREFIX, "futures/set-position-take-profit", req)
                    .await?
            }
            TpslArg::Sl(price_arg) => {
                let req = PositionSlReq {
                    market: symbol.into(),
                    market_type: MarketType::Futures,
                    stop_loss_price: price_arg.price(),
                    stop_loss_type: tpsl_type(&price_arg),
                };
                self.post(V2_PREFIX, "futures/set-position-stop-loss", req)
                    .await?
            }
        };
        log::info!("coinex tpsl response: {:?}", rsp);
        Ok(())
    }

    async fn cancel_plan_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        let req = CancelPlanOrderReq::new(symbol, order_id, self.market_type)?;

        let _rsp: RawValue = self
            .post(V2_PREFIX, "futures/cancel-stop-order", req)
            .await?;
        Ok(())
    }

    // https://docs.coinex.com/api/v2/futures/order/http/get-order-status
    async fn get_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<Order, Error> {
        let params = GetOrderParam {
            market: CeSymbol::from(symbol),
            order_id: order_id.parse::<u64>().unwrap(),
        };
        let rsp: GetOrderResult = self
            .get_signed(V2_PREFIX, PATH_ORDER_STATUS, &params)
            .await?;
        Ok(rsp.into())
    }

    // https://docs.coinex.com/api/v2/futures/order/http/cancel-all-order
    async fn cancel_all_orders(&self, symbol: Symbol) -> Result<(), Error> {
        let body = sonic_rs::json!({"market": CeSymbol::from(symbol), "market_type": "FUTURES"});
        let _: RawValue = self.post(V2_PREFIX, PATH_CANCEL_ALL_ORDERS, body).await?;
        Ok(())
    }

    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        Ok(self
            .tickers()
            .await?
            .into_iter()
            .map(|(s, t, time_ms)| t.cvt2book_ticker(s, time_ms))
            .collect())
    }
}

fn tpsl_type(trigger_price: &TriggerPrice) -> TpslType {
    match trigger_price {
        TriggerPrice::MarkPrice(_) => TpslType::MarkPrice,
        TriggerPrice::ContractPrice(_) => TpslType::LatestPrice,
    }
}
