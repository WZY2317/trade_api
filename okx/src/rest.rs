use super::model::*;
use super::prelude::*;
use base::rest::*;
use rustc_hash::FxHashMap;
use serde::de::DeserializeOwned;

#[derive(Clone)]
pub struct OkxRest {
    base_url: Url,
    priapi_url: Url,
    client: ureq::Agent,
    config: ExConfig,
    inst_type: InstType,
}

const BASE_URL: &str = const_str::format!("https://www.okx.com{API_PREFIX}");
const PRIAPI_URL: &str = const_str::format!("https://www.okx.com{PRIAPI_PREFIX}");
const API_PREFIX: &str = "/api/v5/";
const PRIAPI_PREFIX: &str = "/priapi/v5/";
const PATH_TIME: &str = "public/time";
const PATH_MARKETS: &str = "public/instruments";
const PATH_TICKERS: &str = "market/tickers";
const PATH_ORDER: &str = "trade/order";
const PATH_ACCOUNT_CONF: &str = "account/config";
const PATH_BALANCE: &str = "account/balance";
const PATH_POSITION: &str = "account/positions";
const PATH_WITHDRAW: &str = "asset/withdrawal";

const TIME_FORMAT: &[::time::format_description::FormatItem<'_>] = time::macros::format_description!(
    "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z"
);

const HEADER_KEY: &str = "OK-ACCESS-KEY";
const HEADER_SIGN: &str = "OK-ACCESS-SIGN";
const HEADER_PASSPHRASE: &str = "OK-ACCESS-PASSPHRASE";
const HEADER_TIME: &str = "OK-ACCESS-TIMESTAMP";
const HEADER_TESTNET: &str = "x-simulated-trading";

impl OkxRest {
    pub fn new(ex: Exchange, config: ExConfig) -> Self {
        let base_url = Url::parse(BASE_URL).unwrap();
        let client = common::agent::new_agent(
            base_url.host().unwrap().to_string(),
            config.proxy.as_deref(),
        );
        let inst_type = ex.into();
        if inst_type == InstType::Swap && config.is_testnet {
            std::env::set_var(OKX_TESTNET_ENV, "1");
        }
        Self {
            base_url,
            priapi_url: Url::parse(PRIAPI_URL).unwrap(),
            client,
            config,
            inst_type,
        }
    }
    fn inst_id(&self, symbol: Symbol) -> InstId {
        InstId {
            family: symbol.into(),
            typ: self.inst_type,
        }
    }
}

impl Default for OkxRest {
    fn default() -> Self {
        Self::new(Exchange::OkxSwap, ExConfig::default())
    }
}

impl OkxRest {
    pub fn req_<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: String,
        query_string: &str,
        required_auth: bool,
        priapi: bool,
    ) -> Result<T, Error> {
        let (mut url, prefix) = if priapi {
            (self.priapi_url.join(path)?, PRIAPI_PREFIX)
        } else {
            (self.base_url.join(path)?, API_PREFIX)
        };
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let mut req = self.client.request_url(method, &url);
        if required_auth {
            let time = time::OffsetDateTime::now_utc().format(TIME_FORMAT).unwrap();
            let sign = rest_gen_sign(
                method,
                prefix,
                path,
                query_string,
                &body,
                &time,
                self.config.secret.as_bytes(),
            );
            req = req
                .set(HEADER_KEY, &self.config.key)
                .set(HEADER_PASSPHRASE, &self.config.passphrase)
                .set(HEADER_TIME, &time)
                .set(HEADER_SIGN, &sign)
                .set(CONTENT_TYPE.as_str(), CONTENT_TYPE_JSON);
        }

        if self.config.is_testnet {
            req = req.set(HEADER_TESTNET, "1");
        }

        let rsp = send_req_get_resp(req, &body)?;
        if rsp.code != Resp::SUCCESS {
            return Err(Error::new(&format!(
                "{method} {path}?{query_string} {body} {rsp:?}",
            )));
        }
        let json = rsp.data.get();
        sonic_rs::from_str(json).map_err(|err| {
            Error::new(&format!(
                "{method} {path}?{query_string} {body} {err} {json}",
            ))
        })
    }
    #[inline]
    pub fn req<T: DeserializeOwned>(
        &self,
        RestReq {
            method,
            path,
            body,
            query_string,
            required_auth,
        }: RestReq<'_>,
    ) -> Result<T, Error> {
        self.req_(method, path, body, query_string, required_auth, false)
    }

    #[inline]
    pub fn get<P: Serialize, T: DeserializeOwned>(
        &self,
        path: &'static str,
        params: P,
    ) -> Result<T, Error> {
        self.req::<T>(RestReq {
            path,
            query_string: &serde_urlencoded::to_string(&params)?,
            required_auth: false,
            ..Default::default()
        })
    }

    #[inline]
    pub fn post<P: Serialize, T: DeserializeOwned>(
        &self,
        path: &'static str,
        params: P,
    ) -> Result<T, Error> {
        self.req::<T>(RestReq {
            method: "POST",
            path,
            body: sonic_rs::to_string(&params)?,
            ..Default::default()
        })
    }
}

impl base::rest::ExchangeBase for OkxRest {}

impl OkxRest {
    pub fn symbol_infos(&self) -> Result<Vec<SymbolInfo>, Error> {
        let rsp = self.get::<_, Vec<SymbolInfo>>(
            PATH_MARKETS,
            InstArg {
                inst_type: self.inst_type,
                ..Default::default()
            },
        )?;
        // 过滤掉币本位合约，例如 BTC-USD-SWAP 是币本位而 BTC-USDT-SWAP 才是u本位
        Ok(rsp.into_iter().filter(|x| x.online()).collect())
    }
    pub fn tickers(&self) -> Result<Vec<OkxTicker>, Error> {
        let rsp = self.get::<_, Vec<OkxTicker>>(
            PATH_TICKERS,
            &InstArg {
                inst_type: self.inst_type,
                ..Default::default()
            },
        )?;
        Ok(rsp
            .into_iter()
            .filter(|x| x.inst_id.family.0.quote.is_usdt())
            .collect())
    }
    pub fn ticker(&self, symbol: Symbol) -> Result<OkxTicker, Error> {
        let rsp = self
            .get::<_, [OkxTicker; 1]>("market/ticker", &InstArg::new(Some(self.inst_id(symbol))))?;
        let [r] = rsp;
        Ok(r)
    }
}

impl MarketBase for OkxRest {
    fn exchange(&self) -> Exchange {
        self.inst_type.exchange()
    }

    /// 获取服务器时间(ms)
    fn server_time(&self) -> Result<u64, Error> {
        Ok(self.get::<_, [ServerTimeRsp; 1]>(PATH_TIME, ())?[0].ts)
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        Ok(self.tickers()?.into_iter().map(Into::into).collect())
    }
    /// 获取市场行情自定义交易对
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        Ok(self.ticker(symbol)?.into())
    }
    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        Ok(self.tickers()?.into_iter().map(Into::into).collect())
    }
    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        Ok(self.ticker(symbol)?.into())
    }
    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let rsp = self.req::<[OkxOrderBook; 1]>(RestReq {
            path: "market/books",
            query_string: &format!("instId={}&sz={depth}", self.inst_id(symbol.clone())),
            required_auth: false,
            ..Default::default()
        })?;
        let [rsp] = rsp;
        let mut book = OrderBook::from(rsp);
        book.symbol = symbol;
        Ok(book)
    }
    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let limit = 300;
        let mut req = KlineReq {
            inst_id: self.inst_id(symbol),
            bar: "1m",
            before: begin_ms,
            after: end_ms,
            limit,
        };
        let mut ret = Vec::with_capacity(limit);
        // return order by time desc
        loop {
            let rsp = self.req::<Vec<OkxKline>>(RestReq {
                path: "market/candles",
                query_string: &serde_urlencoded::to_string(&req)?,
                required_auth: false,
                ..Default::default()
            })?;
            if rsp.len() < limit {
                ret.extend(rsp);
                break;
            }
            req.after = rsp.last().unwrap().0;
            ret.extend(rsp);
        }
        // sort by time asc before convert back to base::Kline
        ret.reverse();
        Ok(ret.into_iter().map(Into::into).collect())
    }
    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        Ok(self.symbol_infos()?.into_iter().map(Into::into).collect())
    }
    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let rsp = self.req::<[SymbolInfo; 1]>(RestReq {
            path: PATH_MARKETS,
            query_string: &InstArg::new(Some(self.inst_id(symbol))).ser(),
            required_auth: false,
            ..Default::default()
        })?;
        let [rsp] = rsp;
        Ok(rsp.into())
    }
    /// ok rest无批量查资金费接口，只能用ws批量查
    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        if self.inst_type.is_spot() {
            return Ok(Vec::new());
        }
        let r: [PriapiFundingRateWrapper; 1] = self.req_(
            "GET",
            "public/funding-rate-all",
            "".to_owned(),
            // or ccyType=USDT ccyType=USDC ccyType=USD
            "currencyType=1",
            false,
            true,
        )?;
        let [r] = r;
        Ok(r.funding_list.into_iter().map(Into::into).collect())
    }
    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let inst_id = self.inst_id(symbol);
        let rsp = self.req::<[PriapiFundingRate; 1]>(RestReq {
            path: "public/funding-rate",
            query_string: &InstArg::new(Some(inst_id)).ser(),
            required_auth: false,
            ..Default::default()
        })?;
        let [rsp] = rsp;
        Ok(rsp.into())
    }

    /// https://www.okx.com/cn/trade-market/position/swap
    /// okx 不支持批量查询最大持仓量
    /// 在组合保证金账户(不可设双向持仓)的全仓模式下(api account/position-tiers) 最大可开限制不区分挡位
    fn max_position_amount(&self, _leverage: u8) -> Result<FxHashMap<Symbol, MaxPosition>, Error> {
        Ok(FxHashMap::default())
    }

    fn max_position_amount_by_symbol(
        &self,
        symbol: Symbol,
        leverage: u8,
    ) -> Result<MaxPosition, Error> {
        let symbol = InstFamily(symbol);
        let query = format!(
            "instType={}&tdMode=cross&instFamily={symbol}",
            self.inst_type
        );
        let rsp = self.req::<Vec<PosTier>>(RestReq {
            path: "public/position-tiers",
            query_string: &query,
            required_auth: false,
            ..Default::default()
        })?;
        let leverage = Decimal::from(leverage);
        let tier = rsp
            .into_iter()
            .rev()
            .find(|x| x.max_lever >= leverage)
            .unwrap();
        Ok(MaxPosition {
            max_leverage: tier.max_lever.floor().try_into().unwrap(),
            max_sz: MaxSz::Amount(tier.max_sz),
        })
    }

    fn interest_rate(&self) -> Result<Vec<InterestRate>, Error> {
        let r: [InterestRateLoanRsp; 1] = self.get("public/interest-rate-loan-quota", ())?;
        let [r] = r;
        Ok(r.basic.into_iter().map(Into::into).collect())
    }

    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        Ok(self.inst_id(symbol).multiplier())
    }
}

impl OkxRest {
    fn positions(&self, inst_id: Option<InstId>) -> Result<Vec<Position>, Error> {
        let pos = self.req::<Vec<OkxPosition>>(RestReq {
            path: PATH_POSITION,
            query_string: &InstArg::new(inst_id).ser(),
            ..Default::default()
        })?;
        Ok(pos.into_iter().map(Into::into).collect())
    }
    fn account_config(&self) -> Result<AccountConfigRsp, Error> {
        let rsp = self.req::<[AccountConfigRsp; 1]>(RestReq {
            path: PATH_ACCOUNT_CONF,
            ..Default::default()
        })?;
        let [rsp] = rsp;
        if !matches!(rsp.acct_lv, MarginType::SingleCcy) {
            log::warn!(
                "注意 okx 账号保证金为 {:?}，不是常用的单币种保证金交易模式",
                rsp.acct_lv
            );
        }
        Ok(rsp)
    }
    fn account_balance(&self) -> Result<BalanceRsp, Error> {
        let rsp = self.req::<[BalanceRsp; 1]>(RestReq {
            path: PATH_BALANCE,
            ..Default::default()
        })?;
        let [r] = rsp;
        Ok(r)
    }
}

impl AccountBase for OkxRest {
    fn get_user_id(&self) -> Result<u64, Error> {
        Ok(self.account_config()?.uid)
    }
    // 资金账户余额: asset/balances
    fn get_account(&self) -> Result<Account, Error> {
        let r = self.account_balance()?;
        Ok(r.account(self.inst_type))
    }

    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        let req = WithdrawalReq::from(withdraw);

        let rsp: [WithdrawRspData; 1] = self.post(PATH_WITHDRAW, req)?;

        Ok(rsp
            .first()
            .as_ref()
            .map(|d| d.wd_id.clone())
            .unwrap_or_default())
    }

    #[cfg(not)]
    fn get_leverage(&self, symbol: Symbol) -> Result<u8, Error> {
        let inst_family = InstFamily(symbol);
        let mut positions = self.positions(Some(InstId(inst_family.clone())))?;
        if !positions.is_empty() {
            Ok(positions[0].lever)
        } else {
            let body = LeverageInfoReq::new(inst_family, MgnMode::Cross);
            let mut rsp = self.req::<Vec<LeverageInfo>>(RestReq {
                path: "account/leverage-info",
                query_string: &serde_urlencoded::to_string(body)?,
                ..Default::default()
            })?;
            Ok(rsp[0].lever)
        }
    }

    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        if self.inst_type.is_spot() {
            return Ok(Market::MAX_NOTIONAL);
        }
        let params = SetLeverage {
            inst_id: self.inst_id(symbol),
            lever: leverage.to_string(),
            mgn_mode: MgnMode::Cross,
        };
        let _r: Vec<RawValue> = self.post("account/set-leverage", params)?;
        Ok(Market::MAX_NOTIONAL)
    }
    fn is_dual_side(&self) -> Result<bool, Error> {
        if self.inst_type.is_spot() {
            return Ok(false);
        }
        Ok(matches!(
            self.account_config()?.pos_mode,
            PosMode::LongShortMode
        ))
    }
    fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
        let pos_mode = if in_dual_side {
            PosMode::LongShortMode
        } else {
            PosMode::NetMode
        };
        let params = SetDualSide { pos_mode };
        let _r: Vec<RawValue> = self.post("account/set-position-mode", params)?;
        Ok(())
    }
    /// 获取持仓信息(包含全仓/逐仓信息)
    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
        self.positions(Some(self.inst_id(symbol)))
    }
    /// 获取所有持仓
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        if self.inst_type.is_spot() {
            return Ok(self
                .account_balance()?
                .details
                .into_iter()
                .filter(|x| x.ccy != USDT)
                .map(|x| x.position())
                .collect());
        }
        self.positions(None)
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let params = if self.inst_type == InstType::Spot {
            InstArg::new(Some(self.inst_id(symbol.clone())))
        } else {
            InstArg {
                inst_type: self.inst_type,
                inst_family: Some(symbol.clone().into()),
                inst_id: None,
            }
        };
        let rsp = self.req::<[TradeRateRsp; 1]>(RestReq {
            path: "account/trade-fee",
            query_string: &serde_urlencoded::to_string(params)?,
            ..Default::default()
        })?;
        let [r] = rsp;
        let mut r: CommissionRate = r.into();
        r.symbol = symbol;
        Ok(r)
    }
}

impl OkxRest {
    fn open_orders(&self, symbol: Option<Symbol>) -> Result<Vec<Order>, Error> {
        let params = InstArg::new(symbol.map(|s| self.inst_id(s)));
        let ret: Vec<OkxOrder> = self.req(RestReq {
            path: "trade/orders-pending",
            query_string: &params.ser(),
            ..Default::default()
        })?;
        Ok(ret.into_iter().map(Into::into).collect())
    }
}

impl OrderBase for OkxRest {
    fn get_order_by_id(&self, symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        let req = OrderDetailReq {
            ord_id: order_id.to_string(),
            inst_id: self.inst_id(symbol),
        };
        let req = serde_urlencoded::to_string(req)?;
        let rsp = self.req::<[OkxOrder; 1]>(RestReq {
            path: PATH_ORDER,
            query_string: &req,
            ..Default::default()
        })?;
        let [order] = rsp;
        Ok(order.into())
    }

    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        self.open_orders(None)
    }

    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        self.open_orders(Some(symbol))
    }

    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let params = OrderReq::new(
            &order,
            self.inst_type,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
        )?;
        let rsp: [OrderRsp; 1] = self.post(PATH_ORDER, params)?;
        let [rsp] = rsp;

        order.order_id = rsp.ord_id;
        order.custom_order_id = Some(rsp.cl_ord_id);
        // log::info!("post_order {:?}", order);
        Ok(order)
    }

    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let params = CancelOrderParams {
            ord_id: order_id.to_string(),
            inst_id: self.inst_id(symbol),
        };
        let _r: [OrderRsp; 1] = self.post("trade/cancel-order", params)?;
        Ok(())
    }

    fn amend_order(&self, order: &Order) -> Result<(), Error> {
        let params = AmendOrderParams {
            ord_id: order.order_id.clone(),
            inst_id: self.inst_id(order.symbol.clone()),
            new_px: order.price,
            new_sz: order.amount,
        };
        let _r: [OrderRsp; 1] = self.post("trade/amend-order", params)?;
        Ok(())
    }
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InstArg {
    inst_type: InstType,
    inst_family: Option<InstFamily>,
    inst_id: Option<InstId>,
}

impl InstArg {
    fn new(inst_id: Option<InstId>) -> Self {
        let inst_type = inst_id.as_ref().map(|x| x.typ).unwrap_or_default();
        Self {
            inst_type,
            inst_id,
            ..Default::default()
        }
    }
    fn ser(&self) -> String {
        serde_urlencoded::to_string(self).unwrap()
    }
}

#[derive(Clone)]
pub struct OkxAsyncRest {
    base_url: Url,
    priapi_url: Url,
    client: Client,
    config: ExConfig,
    key: HeaderValue,
    passphrase: HeaderValue,
    inst_type: InstType,
}

impl OkxAsyncRest {
    pub fn new(ex: Exchange, config: ExConfig) -> Self {
        let base_url = Url::parse(BASE_URL).unwrap();
        let default_header = if config.is_testnet {
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(HEADER_TESTNET, HeaderValue::from_static("1"));
            Some(headers)
        } else {
            None
        };
        let client = new_async_rest_client(default_header, config.proxy.as_deref());
        let inst_type = ex.into();
        let key = HeaderValue::from_str(&config.key).unwrap();
        let passphrase = HeaderValue::from_str(&config.passphrase).unwrap();
        Self {
            base_url,
            priapi_url: Url::parse(PRIAPI_URL).unwrap(),
            client,
            config,
            key,
            passphrase,
            inst_type,
        }
    }

    #[inline]
    pub async fn req<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &'static str,
        query_string: &str,
        body: &str,
        required_auth: bool,
        priapi: bool,
    ) -> Result<T, Error> {
        let (mut url, prefix) = if priapi {
            (self.priapi_url.join(path)?, PRIAPI_PREFIX)
        } else {
            (self.base_url.join(path)?, API_PREFIX)
        };
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let mut req = self.client.request(method.clone(), url);
        if required_auth {
            let time = time::OffsetDateTime::now_utc().format(TIME_FORMAT).unwrap();
            let sign = rest_gen_sign(
                method.as_str(),
                prefix,
                path,
                query_string,
                body,
                &time,
                self.config.secret.as_bytes(),
            );
            req = req
                .header(HEADER_KEY, &self.key)
                .header(HEADER_PASSPHRASE, &self.passphrase)
                .header(HEADER_TIME, &time)
                .header(HEADER_SIGN, &sign)
                .header(CONTENT_TYPE, CONTENT_TYPE_JSON);
        }
        if !body.is_empty() {
            let body = body.to_owned();
            req = req.body(body);
        }

        let rsp = req.send().await?;
        let status = rsp.status();
        let rsp = rsp.text().await?;
        if !status.is_success() {
            return Err(Error::new(&format!(
                "{method} {path}?{query_string} {body} {rsp}",
            )));
        }
        let rsp = sonic_rs::from_str::<Resp>(&rsp)?;
        if rsp.code != Resp::SUCCESS {
            return Err(Error::new(&format!(
                "{method} {path}?{query_string} {body} {rsp:?}",
            )));
        }
        let json = rsp.data.get();
        sonic_rs::from_str(json).map_err(|err| {
            Error::new(&format!(
                "{method} {path}?{query_string} {body} {err} {json}",
            ))
        })
    }

    #[inline]
    async fn get<P: Serialize, R: DeserializeOwned>(
        &self,
        path: &'static str,
        params: P,
    ) -> Result<R, Error> {
        let query = serde_urlencoded::to_string(params)?;
        self.req(Method::GET, path, &query, "", false, false).await
    }

    #[inline]
    async fn get_signed<P: Serialize, RSP: DeserializeOwned>(
        &self,
        path: &'static str,
        params: P,
    ) -> Result<RSP, Error> {
        let query = serde_urlencoded::to_string(params)?;
        self.req(Method::GET, path, &query, "", true, false).await
    }
}

impl OkxAsyncRest {
    fn inst_id(&self, symbol: Symbol) -> InstId {
        InstId {
            family: symbol.into(),
            typ: self.inst_type,
        }
    }
    async fn tickers(&self) -> Result<Vec<OkxTicker>, Error> {
        let rsp = self
            .get::<_, Vec<OkxTicker>>(
                PATH_TICKERS,
                &InstArg {
                    inst_type: self.inst_type,
                    ..Default::default()
                },
            )
            .await?;
        Ok(rsp
            .into_iter()
            .filter(|x| x.inst_id.family.0.quote.is_usdt())
            .collect())
    }
    /* private */
    async fn account_config(&self) -> Result<AccountConfigRsp, Error> {
        let r: [AccountConfigRsp; 1] = self.get_signed(PATH_ACCOUNT_CONF, ()).await?;
        let [r] = r;
        Ok(r)
    }
    async fn account_balance(&self) -> Result<BalanceRsp, Error> {
        let rsp = self.get_signed(PATH_BALANCE, ()).await?;
        let [r] = rsp;
        Ok(r)
    }
    async fn positions(&self, inst_id: Option<InstId>) -> Result<Vec<Position>, Error> {
        if self.inst_type.is_spot() {
            let r = self.account_balance().await?.details;
            return Ok(r
                .into_iter()
                .filter(|x| x.ccy != USDT)
                .map(|x| x.position())
                .collect());
        }
        let params = InstArg::new(inst_id);
        let pos: Vec<OkxPosition> = self.get_signed(PATH_POSITION, params).await?;
        Ok(pos.into_iter().map(Into::into).collect())
    }
    async fn open_orders(&self, symbol: Option<Symbol>) -> Result<Vec<Order>, Error> {
        let params = InstArg::new(symbol.map(|s| self.inst_id(s)));
        let ret: Vec<OkxOrder> = self.get_signed("trade/orders-pending", &params).await?;
        Ok(ret.into_iter().map(Into::into).collect())
    }
    async fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let params = OrderReq::new(
            &order,
            self.inst_type,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .is_dual_side,
        )?;
        let rsp: [OrderRsp; 1] = self
            .req(
                Method::POST,
                PATH_ORDER,
                "",
                &sonic_rs::to_string(&params)?,
                true,
                false,
            )
            .await?;
        let [rsp] = rsp;

        order.order_id = rsp.ord_id;
        order.custom_order_id = Some(rsp.cl_ord_id);
        Ok(order)
    }
}

impl AsyncRest for OkxAsyncRest {
    fn exchange(&self) -> Exchange {
        self.inst_type.exchange()
    }

    async fn server_time(&self) -> Result<u64, Error> {
        Ok(self.get::<_, [ServerTimeRsp; 1]>(PATH_TIME, ()).await?[0].ts)
    }

    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let params = InstArg {
            inst_type: self.inst_type,
            ..Default::default()
        };
        let r: Vec<SymbolInfo> = self.get(PATH_MARKETS, params).await?;
        Ok(r.into_iter()
            .filter(|x| x.online())
            .map(Into::into)
            .collect())
    }

    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        Ok(self.tickers().await?.into_iter().map(Into::into).collect())
    }

    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let r: [PriapiFundingRateWrapper; 1] = self
            .req(
                Method::GET,
                "public/funding-rate-all",
                "currencyType=1",
                "",
                false,
                true,
            )
            .await?;
        let [r] = r;
        Ok(r.funding_list.into_iter().map(Into::into).collect())
    }

    /* private api */
    async fn get_user_id(&self) -> Result<u64, Error> {
        Ok(self.account_config().await?.uid)
    }

    async fn get_account(&self) -> Result<Account, Error> {
        let r = self.account_balance().await?;
        Ok(r.account(self.inst_type))
    }

    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        self.positions(None).await
    }

    async fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        self.open_orders(None).await
    }

    async fn is_dual_side(&self) -> Result<bool, Error> {
        if self.inst_type.is_spot() {
            return Ok(false);
        }
        Ok(matches!(
            self.account_config().await?.pos_mode,
            PosMode::LongShortMode
        ))
    }

    async fn post_order(
        &self,
        order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        self.post_order(order, params).await
    }
}
