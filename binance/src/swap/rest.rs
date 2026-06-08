pub(super) use super::model::{self, *};
pub(super) use crate::base;
use crate::{
    base::*,
    spot::rest::{BinanceSpotRest, BnSpotAsyncRest},
};
use common::error::{ErrReason, Error};
use log::debug;
use path::*;
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
pub(super) use serde::{de::DeserializeOwned, Serialize};
use url::Url;

const HEADER_KEY: &str = "X-MBX-APIKEY";
const PM_LISTEN_KEY: &str = "/papi/v1/listenKey";
pub trait BnRest: Clone {
    fn new(url: Url) -> Self;
    fn url(&self) -> &Url;
    fn is_spot() -> bool;
    fn is_pm() -> bool;
}
#[derive(Clone)]
pub struct BnSwap(Url);
impl BnRest for BnSwap {
    fn new(url: Url) -> Self {
        Self(url)
    }
    fn url(&self) -> &Url {
        &self.0
    }
    fn is_spot() -> bool {
        false
    }
    fn is_pm() -> bool {
        false
    }
}

pub type BinanceSwapRest = BinanceRest<BnSwap>;

#[derive(Clone)]
pub struct BinanceRest<URL: BnRest> {
    pub host: URL,
    pub client: ureq::Agent,
    pub config: ExConfig,
}

impl<URL: BnRest> BinanceRest<URL> {
    pub fn new(conf: ExConfig) -> Self {
        let is_spot = URL::is_spot();
        let is_testnet = conf.is_testnet;
        let url = bn_rest_url(is_testnet, is_spot, URL::is_pm());
        let agent =
            common::agent::new_agent(url.host().unwrap().to_string(), conf.proxy.as_deref());
        Self {
            host: URL::new(url),
            client: agent,
            config: conf,
        }
    }

    #[inline]
    pub fn req<T: DeserializeOwned, P: Serialize>(
        &self,
        method: &str,
        path: &'static str,
        params: &P,
        with_sign: bool,
    ) -> Result<T, Error> {
        let mut url_ = self.host.url().join(path)?;
        let query = if with_sign {
            gen_sign(params, &self.config.secret)?
        } else {
            serde_urlencoded::to_string(params)?
        };
        url_.set_query(Some(&query));
        let mut req = self.client.request_url(method, &url_);
        if with_sign {
            req = req.set(HEADER_KEY, &self.config.key);
        }
        let (status, resp) = rest::send_req(req, "")?;
        if !status.is_success() {
            let body = body_str(resp)?;
            let err = sonic_rs::from_str::<BinnanceErr>(&body)
                .map_err(|err| Error::new(&format!("{body} {err}")))?;
            let reason = match err.code {
                -5022 => ErrReason::MakerOnlyImmediateFill,
                -2019 => ErrReason::BalanceNotEnough,
                -2011 => ErrReason::OrderNotFound,
                -1111 => ErrReason::BadPrecision,
                _ => ErrReason::None,
            };
            return Err(
                Error::new(&format!("{path} {query} {} {}", err.code, err.msg)).reason(reason),
            );
        }
        let body = body_str(resp)?;
        sonic_rs::from_str(&body)
            .map_err(|err| Error::new(&format!("{method} {path} {query} {err} {body}")))
    }

    #[inline]
    pub fn req_signed<T: DeserializeOwned, P: Serialize>(
        &self,
        method: &str,
        path: &'static str,
        params: &P,
    ) -> Result<T, Error> {
        self.req(method, path, params, true)
    }

    #[inline]
    pub fn get<P: Serialize, R: DeserializeOwned>(
        &self,
        path: &'static str,
        params: &P,
    ) -> Result<R, Error> {
        self.req("GET", path, params, false)
    }

    #[inline]
    pub fn get_signed<P: Serialize, R: DeserializeOwned>(
        &self,
        path: &'static str,
        params: &P,
    ) -> Result<R, Error> {
        self.req("GET", path, params, true)
    }

    #[inline]
    pub fn post<P: Serialize, R: DeserializeOwned>(
        &self,
        path: &'static str,
        params: &P,
    ) -> Result<R, Error> {
        self.req("POST", path, params, true)
    }

    fn list_by_pages<T: DeserializeOwned>(
        &self,
        path: &'static str,
        mut params: model::IncomeParams,
    ) -> Result<Vec<T>, Error> {
        let mut items = Vec::new();

        let limit = params.limit.unwrap_or_else(|| {
            params.limit = Some(1000);
            1000
        });
        for page in 1..255 {
            log::debug!("page: {page}");

            params.page = Some(page);

            let resp: Vec<T> = self.get_signed(path, &params)?;
            let n = resp.len();

            items.extend(resp);

            if n < limit as usize {
                log::debug!("page end at: {page}");
                break;
            }
        }
        Ok(items)
    }
}

fn gen_sign(args: &impl serde::Serialize, api_secret: &str) -> Result<String, Error> {
    use hmac::Mac;
    let query = serde_urlencoded::to_string(args)?;
    let timestamp = common::time_ms();
    let query = format!("{query}&timestamp={timestamp}");
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(api_secret.as_bytes())?;
    mac.update(query.as_bytes());
    let bytes = mac.finalize().into_bytes();
    let signature = format!("{bytes:02x}");

    Ok(format!("{query}&signature={signature}"))
}

impl ExchangeBase for BinanceSwapRest {}

impl<U: BnRest> BinanceRest<U> {
    fn listen_key_req(
        &self,
        method: &'static str,
        query: Option<ArgListenKey>,
    ) -> Result<String, Error> {
        let mut url = self.host.url().join(listen_key_path(U::is_spot()))?;
        if let Some(query) = query {
            url.set_query(Some(&format!("listenKey={}", query.listen_key)));
        }
        let r = self
            .client
            .request_url(method, &url)
            .set(HEADER_KEY, &self.config.key)
            .call()?;
        let body = r.into_string()?;
        Ok(body)
    }

    #[inline]
    pub fn create_listen_key(&self) -> Result<String, Error> {
        let r = self.listen_key_req("POST", None)?;
        let r: RspListenKey = sonic_rs::from_str(&r)?;
        Ok(r.listen_key)
    }
    #[inline]
    pub fn refresh_listen_key(&self, listen_key: &str) -> Result<(), Error> {
        let _r = self.listen_key_req("PUT", Some(ArgListenKey { listen_key }))?;
        Ok(())
    }

    // TODO paging
    pub fn get_trades(
        &self,
        symbol: Symbol,
        order_id: Option<OrderId>,
    ) -> Result<Vec<model::UserTrade>, Error> {
        let symbol = BnSymbol::new(symbol, U::is_spot());
        let params = model::ArgsWithSymbol::new(&symbol);
        // default limit 500
        let params = model::SymbolOrderId {
            order_id,
            args: params,
        };
        self.get_signed(PATH_USER_TRADE, &params)
    }
}

impl Default for BinanceSwapRest {
    fn default() -> Self {
        Self::new(ExConfig::default())
    }
}

impl BinanceSwapRest {
    pub fn get_premium_index_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        let params = BnKlineParams {
            symbol: BnSymbol::new(symbol, false),
            limit: 1,
            ..Default::default()
        };
        let r: [BnKline; 1] = self.get("/fapi/v1/premiumIndexKlines", &params)?;
        Ok(r[0].open())
    }
    pub fn adl_quantile(&self) -> Result<Vec<AdlQuantileItem>, Error> {
        let mut r: Vec<AdlQuantileItem> = self.get_signed("/fapi/v1/adlQuantile", &())?;
        for each in &mut r {
            each.adl_quantile.short += 1;
            each.adl_quantile.long += 1;
            each.adl_quantile.both += 1;
        }
        Ok(r)
    }

    pub fn order_book(&self, symbol: &Symbol, depth: u32) -> Result<Depth, Error> {
        let bn_symbol = BnSymbol::new(symbol.clone(), false);
        let params = OrderBookReq {
            symbol: bn_symbol,
            limit: depth,
        };
        let resp: Depth = self.get(PATH_DEPTH, &params)?;
        Ok(resp)
    }

    pub(crate) fn exchange_info(&self) -> Result<Vec<model::SymbolInfo>, Error> {
        let ret: ExchangeInfo = self.get(PATH_EXCHANGE_INFO, &())?;
        Ok(ret.symbols.into_iter().filter(|x| x.is_open()).collect())
    }

    pub fn get_fund_4hour_interval(&self) -> Result<Vec<BnFundFourHour>, Error> {
        // 模拟盘该接口无法用该接口
        if self.config.is_testnet {
            Ok(Vec::new())
        } else {
            self.get(PATH_FUNDING_INFO, &())
        }
    }
}

impl MarketBase for BinanceSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        Ok(self.get::<_, RspTime>(PATH_TIME, &())?.server_time)
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let resp: Vec<RestBookTicker> = self.get(PATH_BOOK_TICKER, &())?;
        Ok(resp.into_iter().map(|x| x.to_base(EXCHANGE)).collect())
    }
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let symbol: BnSymbol = BnSymbol::new(symbol, false);
        let params = model::SymbolArg { symbol };

        let resp: RestBookTicker = self.get(PATH_BOOK_TICKER, &params)?;
        Ok(resp.to_base(EXCHANGE))
    }
    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let resp = self.order_book(&symbol, depth)?;
        Ok(resp.to_base(symbol))
    }
    fn get_kline(
        &self,
        symbol: Symbol,
        limit: u32,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        interval: &'static str,
    ) -> Result<Vec<Kline>, Error> {
        let params = BnKlineParams {
            start_time: begin_ms,
            end_time: end_ms,
            symbol: BnSymbol::new(symbol, false),
            limit,
            interval,
        };
        let data: Vec<BnKline> = self.get(PATH_KLINE, &params)?;
        Ok(data.into_iter().map(From::from).collect())
    }
    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let params = BnKlineParams {
            start_time: Some(begin_ms),
            end_time: Some(end_ms),
            symbol: BnSymbol::new(symbol, false),
            limit: 1500,
            ..Default::default()
        };
        let data: Vec<BnKline> = self.get(PATH_KLINE, &params)?;
        Ok(data.into_iter().map(From::from).collect())
    }

    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        Ok(self.exchange_info()?.into_iter().map(Into::into).collect())
    }

    fn get_market_by_symbol(&self, base_symbol: Symbol) -> Result<Market, Error> {
        Ok(self
            .get_markets()?
            .into_iter()
            .find(|m| m.symbol == base_symbol)
            .unwrap())
    }

    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let r: Vec<BnFunding> = self.get(PATH_FUNDING, &())?;
        let symbol_4hour = self
            .get_fund_4hour_interval()?
            .into_iter()
            .map(|x| (x.symbol, x.funding_interval_hours))
            .collect::<FxHashMap<_, _>>();
        Ok(r.into_iter()
            // 过滤掉交割合约
            .filter(|x| x.next_funding_time != 0)
            .map(|f| {
                let interval = symbol_4hour.get(&f.symbol).copied().unwrap_or(8);
                f.to_fund(interval)
            })
            .collect())
    }
    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let params = SymbolArg {
            symbol: BnSymbol::new(symbol, false),
        };
        let r: BnFunding = self.get(PATH_FUNDING, &params)?;
        let interval = self
            .get_fund_4hour_interval()?
            .into_iter()
            .find(|x| x.symbol == r.symbol)
            .map(|x| x.funding_interval_hours)
            .unwrap_or(8);
        Ok(r.to_fund(interval))
    }

    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        let tickers_response: Vec<BnTicker> = self.get(PATH_TICKER_24H, &())?;
        Ok(tickers_response.into_iter().map(Into::into).collect())
    }

    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<base::Ticker, Error> {
        let symbol: BnSymbol = BnSymbol::new(symbol, false);
        let params = SymbolArg { symbol };
        let ticker: BnTicker = self.get(PATH_TICKER_24H, &params)?;
        Ok(ticker.into())
    }

    fn max_position_amount(
        &self,
        leverage: u8,
    ) -> Result<rustc_hash::FxHashMap<Symbol, MaxPosition>, Error> {
        let bracket: Vec<Bracket> = self.get_signed("/fapi/v1/leverageBracket", &())?;

        let mut ret = FxHashMap::default();
        for mut pos_tier in bracket {
            if let Some(mul) = pos_tier.notional_coef {
                pos_tier
                    .brackets
                    .iter_mut()
                    .for_each(|x| x.notional_cap *= mul);
            }
            let b = match pos_tier
                .brackets
                .iter()
                .rev()
                .find(|x| x.initial_leverage >= leverage)
            {
                Some(x) => x,
                None => continue,
            };
            let max_leverage = pos_tier
                .brackets
                .iter()
                .map(|x| x.initial_leverage)
                .max()
                .unwrap();
            ret.insert(
                pos_tier.symbol.inner,
                MaxPosition {
                    max_leverage,
                    max_sz: MaxSz::Notional(b.notional_cap),
                },
            );
        }
        Ok(ret)
    }
}

impl base::AccountBase for BinanceSwapRest {
    fn get_user_id(&self) -> Result<u64, Error> {
        if self.config.is_testnet {
            return Ok(1);
        }
        BinanceSpotRest::new(self.config.clone()).get_user_id()
    }

    fn get_incomes(
        &self,
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Vec<base::Income>, Error> {
        let symbol = symbol.map(|symbol| BnSymbol::new(symbol, false));
        let params = IncomeParams {
            start_time: begin_ms,
            end_time: end_ms,
            symbol,
            income_type,
            ..Default::default()
        };
        Ok(self
            .list_by_pages::<model::BnIncome>(PATH_INCOME, params)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        #[derive(serde::Deserialize)]
        struct Rsp {
            #[serde(rename = "maxNotionalValue")]
            max_notional_value: String,
        }
        let symbol = BnSymbol::new(symbol, false);
        let params = model::RequestSetLeverage {
            leverage,
            args: model::ArgsWithSymbol::new(&symbol),
        };
        let r: Rsp = self.post(PATH_LEVERAGE, &params)?;
        let max = if r.max_notional_value == "INF" {
            Decimal::MAX
        } else {
            r.max_notional_value.parse()?
        };

        Ok(max)
    }

    fn is_dual_side(&self) -> Result<bool, Error> {
        #[derive(serde::Deserialize)]
        struct Rsp {
            #[serde(rename = "dualSidePosition")]
            dual_side_position: bool,
        }
        let resp: Rsp = self.get_signed(PATH_DUAL_SIDE, &())?;

        Ok(resp.dual_side_position)
    }

    fn set_dual_side(&self, use_dual: bool) -> Result<(), Error> {
        let _: RawValue = self.post(
            PATH_DUAL_SIDE,
            &RequestDualSidePosition {
                dual_side_position: use_dual,
            },
        )?;

        Ok(())
    }

    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<base::Position>, Error> {
        let resp: AccountRsp = self.get_signed(PATH_ACCOUNT, &())?;
        let binance_symbol = BnSymbol::new(symbol, false);
        Ok(resp
            .positions
            .into_iter()
            .filter(|p| p.symbol == binance_symbol)
            .map(Into::into)
            .collect())
    }

    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let resp: Vec<PosRisk> = self.get_signed(PATH_POS_RISK, &())?;

        Ok(resp.into_iter().map(Into::into).collect())
    }

    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<base::CommissionRate, Error> {
        let symbol = BnSymbol::new(symbol, false);
        let params = model::ArgsWithSymbol::new(&symbol);

        let resp: model::ResponseCommissionRate = self.get_signed(PATH_COMMISSION_RATE, &params)?;

        Ok(resp)
    }

    fn get_account(&self) -> Result<Account, Error> {
        Ok(self.get_signed::<_, AccountRsp>(PATH_ACCOUNT, &())?.into())
    }
}

impl base::OrderBase for BinanceSwapRest {
    fn get_order_by_id(
        &self,
        symbol: Symbol,
        order_id: base::OrderId,
    ) -> Result<base::Order, Error> {
        let symbol = BnSymbol::new(symbol, false);
        let params = model::ArgsWithSymbol::new(&symbol);
        let req = SymbolOrderId {
            order_id: Some(order_id),
            args: params,
        };
        let rsp: SystemOrder = self.get_signed(PATH_ORDER, &req)?;
        Ok(rsp.into())
    }

    fn post_order(
        &self,
        mut order: base::Order,
        params: Option<PostOrderParams>,
    ) -> Result<base::Order, Error> {
        #[cfg(debug_assertions)]
        if order.exchange != EXCHANGE {
            return Err(Error::new("only supports binance futures"));
        }

        let order_request = NewOrderRequest::new(
            &order,
            params
                .clone()
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
            params
                .clone()
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .price_match,
        );
        log::debug!("post binance order: {:?}", &order_request);

        let order_resp: OrderResponse = self.post(PATH_ORDER, &order_request)?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);
        order.amount = order_resp.orig_qty;
        order.price = Some(order_resp.price);
        order.avg_price = order_resp.avg_price;
        order.filled_amount = order_resp.executed_qty;
        order.state = order_resp.status.into();
        order.time_in_force = order_resp.time_in_force.into();

        log::info!("post_order {order:?}");

        Ok(order)
    }

    fn cancel_order(&self, symbol: Symbol, order_id: base::OrderId) -> Result<(), Error> {
        let cancel_request = model::CancelOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
        };

        let _: TrivialResponse = self.req_signed("DELETE", PATH_ORDER, &cancel_request)?;

        Ok(())
    }

    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<base::Order>, Error> {
        let symbol = BnSymbol::new(symbol, false);
        let params = model::ArgsWithSymbol::new(&symbol);

        let resp: Vec<SystemOrder> = self.get_signed(PATH_OPEN_ORDERS, &params)?;

        Ok(resp.into_iter().map(Into::into).collect())
    }

    fn get_open_orders(&self) -> Result<Vec<base::Order>, Error> {
        let resp: Vec<SystemOrder> = self.get_signed(PATH_OPEN_ORDERS, &())?;

        Ok(resp.into_iter().map(Into::into).collect())
    }

    fn amend_order(&self, order: &base::Order) -> Result<(), Error> {
        let amend_request: AmendOrderRequest = order.try_into()?;
        let _: RawValue = self.req_signed("PUT", PATH_ORDER, &amend_request)?;

        Ok(())
    }

    fn get_user_trades(
        &self,
        _begin_ms: Option<u64>,
        _end_ms: Option<u64>,
        symbol: Symbol,
        order_id: Option<base::OrderId>,
    ) -> Result<Vec<base::Trade>, Error> {
        Ok(self
            .get_trades(symbol, order_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }
}

#[derive(Clone)]
pub struct BnAsyncRest<URL: BnRest> {
    pub host: URL,
    pub client: Client,
    pub key: HeaderValue,
    pub secret: String,
    pub is_testnet: bool,
}

#[inline]
const fn listen_key_path(is_spot: bool) -> &'static str {
    if is_spot {
        crate::spot::rest::PATH_LISTEN_KEY
    } else {
        PATH_LISTEN_KEY
    }
}

impl<URL: BnRest> BnAsyncRest<URL> {
    pub fn new(conf: ExConfig) -> Self {
        let is_spot = URL::is_spot();
        let is_testnet = conf.is_testnet;
        let url = bn_rest_url(is_testnet, is_spot, URL::is_pm());
        Self {
            host: URL::new(url),
            client: new_async_rest_client(None, conf.proxy.as_deref()),
            key: HeaderValue::from_str(&conf.key).unwrap(),
            secret: conf.secret,
            is_testnet: conf.is_testnet,
        }
    }

    #[inline]
    pub async fn req<T: DeserializeOwned, P: Serialize>(
        &self,
        method: Method,
        path: &'static str,
        params: &P,
        with_sign: bool,
    ) -> Result<T, Error> {
        let mut url_ = self.host.url().join(path)?;
        let query = if with_sign {
            gen_sign(params, &self.secret)?
        } else {
            serde_urlencoded::to_string(params)?
        };
        url_.set_query(Some(&query));
        let mut req = self.client.request(method.clone(), url_);
        if with_sign {
            req = req.header(HEADER_KEY, &self.key);
        }
        let rsp = req.send().await?;
        let status = rsp.status();
        let rsp = rsp.bytes().await?;
        if !status.is_success() {
            let err = sonic_rs::from_slice::<BinnanceErr>(&rsp)?;
            debug!("binance error: {err:?}");
            let reason = match err.code {
                -5022 => ErrReason::MakerOnlyImmediateFill,
                -2019 => ErrReason::BalanceNotEnough,
                -2011 => ErrReason::OrderNotFound,
                -1111 => ErrReason::BadPrecision,
                _ => ErrReason::None,
            };
            return Err(
                Error::new(&format!("{method} {path}?{query} {} {}", err.code, err.msg))
                    .reason(reason),
            );
        }
        sonic_rs::from_slice(&rsp).map_err(|err| {
            Error::new(&format!(
                "{method} {path}?{query} {err} {}",
                std::str::from_utf8(&rsp).unwrap()
            ))
        })
    }

    #[inline]
    pub(crate) async fn get<P: Serialize, R: DeserializeOwned>(
        &self,
        path: &'static str,
        params: &P,
    ) -> Result<R, Error> {
        self.req(Method::GET, path, params, false).await
    }

    #[inline]
    pub(crate) async fn get_signed<P: Serialize, R: DeserializeOwned>(
        &self,
        path: &'static str,
        params: &P,
    ) -> Result<R, Error> {
        self.req(Method::GET, path, params, true).await
    }

    #[inline]
    pub(crate) async fn post<P: Serialize, R: DeserializeOwned>(
        &self,
        path: &'static str,
        params: &P,
    ) -> Result<R, Error> {
        self.req(Method::POST, path, params, true).await
    }

    async fn listen_key_req(&self, method: Method, query: Option<&str>) -> Result<String, Error> {
        let mut url = self.host.url().join(listen_key_path(URL::is_spot()))?;
        if let Some(query) = query {
            url.set_query(Some(&format!("listenKey={query}")));
        }
        let r = self
            .client
            .request(method, url)
            .header(HEADER_KEY, &self.key)
            .send()
            .await?;
        let status = r.status();
        let body = r.text().await?;
        if !status.is_success() {
            return Err(Error::new(&body));
        }
        Ok(body)
    }
    pub async fn listen_key_req_create_pm(
        &self,
        method: Method,
        query: Option<&str>,
    ) -> Result<String, Error> {
        let raw_url = "https://papi.binance.com";
        let url_full = format!("{}{}", raw_url, PM_LISTEN_KEY);
        let mut url = Url::parse(&url_full)?;
        if let Some(query) = query {
            url.set_query(Some(&format!("listenKey={query}")));
        }
        let r = self
            .client
            .request(method, url)
            .header(HEADER_KEY, &self.key)
            .send()
            .await?;
        // log::info!("listen_key_req response: {r:?}");
        let status = r.status();
        let body = r.text().await?;
        if !status.is_success() {
            return Err(Error::new(&body));
        }
        let r: RspListenKey = sonic_rs::from_str(&body)?;
        Ok(r.listen_key)
    }

    async fn listen_key_req_pm(
        &self,
        method: Method,
        query: Option<&str>,
    ) -> Result<String, Error> {
        let raw_url: Url = "https://papi.binance.com".parse().unwrap();
        let mut url = raw_url.join(PM_LISTEN_KEY)?;
        if let Some(query) = query {
            url.set_query(Some(&format!("listenKey={query}")));
        }
        // log::info!("listen_key_req: {method} {url}");
        let r = self
            .client
            .request(method, url)
            .header(HEADER_KEY, &self.key)
            .send()
            .await?;
        // log::info!("listen_key_req response: {r:?}");
        let status = r.status();
        let body = r.text().await?;
        if !status.is_success() {
            return Err(Error::new(&body));
        }
        Ok(body)
    }
    #[inline]
    pub async fn create_listen_key(&self) -> Result<String, Error> {
        let r = self.listen_key_req(Method::POST, None).await?;
        let r: RspListenKey = sonic_rs::from_str(&r)?;
        Ok(r.listen_key)
    }
    #[inline]
    pub async fn refresh_listen_key(&self, listen_key: &str) -> Result<(), Error> {
        let _r = self.listen_key_req(Method::PUT, Some(listen_key)).await?;
        Ok(())
    }
    #[inline]
    pub async fn refresh_listen_key_pm(&self, listen_key: &str) -> Result<(), Error> {
        let _r = self
            .listen_key_req_pm(Method::PUT, Some(listen_key))
            .await?;
        Ok(())
    }
    pub async fn get_fund_4hour_interval(&self) -> Result<Vec<BnFundFourHour>, Error> {
        // 模拟盘该接口无法用该接口
        if self.is_testnet {
            Ok(Vec::new())
        } else {
            self.get(PATH_FUNDING_INFO, &()).await
        }
    }
    pub async fn get_funding_history_by_symbol(
        &self,
        symbol: Symbol,
        start_time: Option<u64>,
        end_time: Option<u64>,
        limit: Option<u32>,
    ) -> Result<Vec<Funding>, Error> {
        let params = model::FundingRateHistoryParams {
            symbol: BnSymbol::new(symbol, false),
            start_time,
            end_time,
            limit,
        };
        let history: Vec<model::BnFundingRateHistory> = self.get(PATH_FUNDING_RATE, &params).await?;
        Ok(history.into_iter().map(|h| h.to_funding()).collect())
    }
}

pub type BnSwapAsyncRest = BnAsyncRest<BnSwap>;

impl AsyncRest for BnSwapAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let resp: Vec<RestBookTicker> = self.get(PATH_BOOK_TICKER, &()).await?;
        Ok(resp.into_iter().map(|x| x.to_base(EXCHANGE)).collect())
    }
    async fn server_time(&self) -> Result<u64, Error> {
        Ok(self.get::<_, RspTime>(PATH_TIME, &()).await?.server_time)
    }
    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let ret: ExchangeInfo = self.get(PATH_EXCHANGE_INFO, &()).await?;
        Ok(ret
            .symbols
            .into_iter()
            .filter(|x| x.is_open())
            .map(Into::into)
            .collect())
    }
    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let r: Vec<BnFunding> = self.get(PATH_FUNDING, &()).await?;
        let symbol_4hour = self
            .get_fund_4hour_interval()
            .await?
            .into_iter()
            .map(|x| (x.symbol, x.funding_interval_hours))
            .collect::<FxHashMap<_, _>>();
        Ok(r.into_iter()
            // 过滤掉交割合约
            .filter(|x| x.next_funding_time != 0)
            .map(|f| {
                let interval = symbol_4hour.get(&f.symbol).copied().unwrap_or(8);
                f.to_fund(interval)
            })
            .collect())
    }
    async fn get_user_id(&self) -> Result<u64, Error> {
        BnSpotAsyncRest::new(ExConfig {
            key: self.key.to_str().unwrap().to_string(),
            secret: self.secret.clone(),
            is_testnet: self.is_testnet,
            ..Default::default()
        })
        .get_user_id()
        .await
    }
    async fn get_account(&self) -> Result<Account, Error> {
        Ok(self
            .get_signed::<_, AccountRsp>(PATH_ACCOUNT, &())
            .await?
            .into())
    }
    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let resp: Vec<PosRisk> = self.get_signed(PATH_POS_RISK, &()).await?;
        Ok(resp.into_iter().map(Into::into).collect())
    }
    async fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let order_request = NewOrderRequest::new(
            &order,
            params
                .clone()
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
            params
                .clone()
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .price_match,
        );
        log::info!("req = {order_request:?}");
        let rsp: RawValue = self.post(PATH_ORDER, &order_request).await?;
        log::debug!("rsp = {rsp}");

        let order_resp: OrderResponse = sonic_rs::from_str(rsp.get())?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);
        order.amount = order_resp.orig_qty;
        order.price = Some(order_resp.price);
        order.avg_price = order_resp.avg_price;
        order.filled_amount = order_resp.executed_qty;
        order.state = order_resp.status.into();
        order.time_in_force = order_resp.time_in_force.into();
        Ok(order)
    }

    async fn cancel_order(&self, symbol: Symbol, order_id: base::OrderId<'_>) -> Result<(), Error> {
        let cancel_request = model::CancelOrderRequest {
            symbol: BnSymbol::new(symbol, false),
            order_id,
        };

        let _: TrivialResponse = self
            .req(Method::DELETE, PATH_ORDER, &cancel_request, true)
            .await?;

        Ok(())
    }

    async fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        #[derive(serde::Deserialize)]
        struct Rsp {
            #[serde(rename = "maxNotionalValue")]
            max_notional_value: String,
        }
        let symbol = BnSymbol::new(symbol, false);
        let params = model::RequestSetLeverage {
            leverage,
            args: model::ArgsWithSymbol::new(&symbol),
        };
        let r: Rsp = self.req(Method::POST, PATH_LEVERAGE, &params, true).await?;
        let max = if r.max_notional_value == "INF" {
            Decimal::MAX
        } else {
            r.max_notional_value.parse()?
        };

        Ok(max)
    }
}

mod path {
    /// public api
    pub const PATH_TIME: &str = "/fapi/v1/time";
    pub const PATH_BOOK_TICKER: &str = "/fapi/v1/ticker/bookTicker";
    pub const PATH_EXCHANGE_INFO: &str = "/fapi/v1/exchangeInfo";
    pub const PATH_TICKER_24H: &str = "/fapi/v1/ticker/24hr";
    pub const PATH_DEPTH: &str = "/fapi/v1/depth";
    pub const PATH_KLINE: &str = "/fapi/v1/klines";
    pub const PATH_FUNDING: &str = "/fapi/v1/premiumIndex";
    pub const PATH_FUNDING_INFO: &str = "/fapi/v1/fundingInfo";
    pub const PATH_FUNDING_RATE: &str = "/fapi/v1/fundingRate";

    /// private api
    pub const PATH_USER_TRADE: &str = "/fapi/v1/userTrades";
    pub const PATH_ORDER: &str = "/fapi/v1/order";
    pub const PATH_OPEN_ORDERS: &str = "/fapi/v1/openOrders";
    pub const PATH_ACCOUNT: &str = "/fapi/v2/account";
    pub const PATH_INCOME: &str = "/fapi/v1/income";
    pub const PATH_COMMISSION_RATE: &str = "/fapi/v1/commissionRate";
    pub const PATH_DUAL_SIDE: &str = "/fapi/v1/positionSide/dual";
    pub const PATH_LEVERAGE: &str = "/fapi/v1/leverage";
    pub const PATH_POS_RISK: &str = "/fapi/v2/positionRisk";
    pub const PATH_LISTEN_KEY: &str = "/fapi/v1/listenKey";
}

#[test]
#[ignore = "require proxy to connect binance exchangeInfo query mul"]
fn test_serialize_amend_order_request() {
    let req = super::model::AmendOrderRequest {
        order_id: "123".to_string(),
        symbol: BnSymbol::new(Symbol::new("BTC"), false),
        side: OrderSide::Buy,
        quantity: Decimal::ONE,
        price: Decimal::ONE,
    };
    let _ = serde_urlencoded::to_string(req).unwrap();
}

#[inline(always)]
pub(crate) fn bn_rest_url(is_testnet: bool, is_spot: bool, is_pm: bool) -> Url {
    let url = if is_pm {
        "https://papi.binance.com"
    } else {
        match (is_testnet, is_spot) {
            (false, false) => "https://fapi.binance.com",
            (false, true) => "https://api.binance.com",
            (true, false) => "https://testnet.binancefuture.com",
            (true, true) => "https://testnet.binance.vision",
        }
    };
    url.parse().unwrap()
}
