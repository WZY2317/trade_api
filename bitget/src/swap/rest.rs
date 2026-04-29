use super::{model::*, prelude::*};
use crate::profile::{CLASSIC_API_VERSION, UNIFIED_API_VERSION};
use crate::swap::rest::swap_path::*;
use chrono::DateTime;
use const_str::format as cfmt;
use ex_core::*;
use log::info;
use rand::Rng;
use serde::de::DeserializeOwned;
use ureq::Agent;

// 网页cookie下单 url
const OPEN_CONTRACT_URL: &str = "https://www.bitget.com/v1/mcp/order/openContract";
const CLOSE_CONTRACT_URL: &str = "https://www.bitget.com/v1/mcp/order/closeContract";

const COOKIE: &str = "Cookie";
const CONTENT_TYPE: &str = "Content-Type";
const USER_AGENT: &str = "User-Agent";
const USER_AGENT_DATA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.0.0 Safari/537.36";
const CONTENT_TYPE_DATA: &str = "application/json;charset=UTF-8";

#[derive(Clone)]
pub struct BitgetSwapRest {
    base_url: Url,
    unified_base_url: Url,
    pub(crate) client: Agent,
    pub(crate) config: ExConfig,
    product_type: ProductType,

    device_id: String,
    terminal_code: String,
}

impl Default for BitgetSwapRest {
    fn default() -> Self {
        let config = ExConfig::default();
        Self::new(config)
    }
}

const SWAP: &str = "mix";
pub(crate) mod bitget_path {
    pub const POST_ORDER: &str = "order/place-order";
    pub const GET_TICKER: &str = "market/ticker";
    pub const GET_TICKERS: &str = "market/tickers";
    pub const BOOK_TICKERS: &str = "market/merge-depth";
    pub const CANDLES: &str = "market/candles";
    pub const FUNDING_TIME: &str = "market/funding-time";
    pub const CURRENT_FUNDING_RATE: &str = "market/current-fund-rate";
    pub const INCOMES: &str = "account/bill";
    pub const SET_LEVERAGE: &str = "account/set-leverage";
    pub const SET_POSITION_MODE: &str = "account/set-position-mode";
    pub const SINGLE_POSITION: &str = "position/single-position";
    pub const FEE_RATE: &str = "common/trade-rate";
    pub const ORDER_DETAIL: &str = "order/detail";
    pub const ORDER_LIST: &str = "order/orders-pending";
    pub const CANCEL_ORDER: &str = "order/cancel-order";
    pub const MODIFY_ORDER: &str = "order/modify-order";
    pub const BATCH_CREATE_SUBACC: &str = "user/batch-create-subaccount-and-apikey";
}

mod swap_path {
    use super::{bitget_path, cfmt, SWAP};
    pub const POST_ORDER: &str = cfmt!("{SWAP}/{}", bitget_path::POST_ORDER);
    pub const GET_TICKER: &str = cfmt!("{SWAP}/{}", bitget_path::GET_TICKER);
    pub const GET_TICKERS: &str = cfmt!("{SWAP}/{}", bitget_path::GET_TICKERS);
    pub const BOOK_TICKERS: &str = cfmt!("{SWAP}/{}", bitget_path::BOOK_TICKERS);
    pub const CANDLES: &str = cfmt!("{SWAP}/{}", bitget_path::CANDLES);
    pub const CONTRACTS: &str = "mix/market/contracts";
    pub const FUNDING_TIME: &str = cfmt!("{SWAP}/{}", bitget_path::FUNDING_TIME);
    pub const CURRENT_FUNDING_RATE: &str = cfmt!("{SWAP}/{}", bitget_path::CURRENT_FUNDING_RATE);
    pub const INCOMES: &str = cfmt!("{SWAP}/{}", bitget_path::INCOMES);
    pub const SET_LEVERAGE: &str = cfmt!("{SWAP}/{}", bitget_path::SET_LEVERAGE);
    pub const SET_POSITION_MODE: &str = cfmt!("{SWAP}/{}", bitget_path::SET_POSITION_MODE);
    pub const SINGLE_POSITION: &str = cfmt!("{SWAP}/{}", bitget_path::SINGLE_POSITION);
    pub const FEE_RATE: &str = cfmt!("{}", bitget_path::FEE_RATE);
    pub const ORDER_DETAIL: &str = cfmt!("{SWAP}/{}", bitget_path::ORDER_DETAIL);
    pub const ORDER_LIST: &str = cfmt!("{SWAP}/{}", bitget_path::ORDER_LIST);
    pub const CANCEL_ORDER: &str = cfmt!("{SWAP}/{}", bitget_path::CANCEL_ORDER);
    pub const MODIFY_ORDER: &str = cfmt!("{SWAP}/{}", bitget_path::MODIFY_ORDER);
    pub const SWAP_ACCOUNT: &str = "mix/account/accounts";
    pub const ACCOUNT_INFO: &str = "spot/account/info";
    pub const POSITIONS: &str = "mix/position/all-position";
    pub const PENDING_PLAN_ORDERS: &str = "mix/order/orders-plan-pending";
}

const RANDOM_CHARS: &str = "abcdef0123456789";

fn md5(msg: &str) -> String {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(msg.as_bytes());
    let digest = hasher.finalize();
    format!("{digest:02x}")
}

fn random_chars(len: usize) -> String {
    let mut rng = rand::thread_rng();
    let mut chars = Vec::with_capacity(len);
    for _ in 0..len {
        let idx = rng.gen_range(0..RANDOM_CHARS.len());
        chars.push(RANDOM_CHARS.chars().nth(idx).unwrap());
    }
    chars.into_iter().collect()
}

impl BitgetSwapRest {
    pub fn new(config: ExConfig) -> Self {
        let base_url = Url::parse("https://api.bitget.com/api/v2/").unwrap();
        let unified_base_url = Url::parse("https://api.bitget.com/api/v3/").unwrap();
        let product_type = if config.is_testnet {
            ProductType::SusdtFutures
        } else {
            ProductType::UsdtFutures
        };
        let agent = common::agent::new_agent(
            base_url.host().unwrap().to_string(),
            config.proxy.as_deref(),
        );
        let terminal_code = if let Some(code) = config.terminal_code.clone() {
            code
        } else {
            md5(&config.key)
        };
        log::debug!("terminal_code {terminal_code}");
        Self {
            base_url,
            unified_base_url,
            client: agent,
            config,
            product_type,
            device_id: random_chars(32),
            terminal_code,
        }
    }

    pub fn req<T: serde::de::DeserializeOwned>(&self, req: RestReq<'_>) -> Result<T, Error> {
        self.req_with_api_version(CLASSIC_API_VERSION, &self.base_url, req)
    }

    pub fn req_with_api_version<T: serde::de::DeserializeOwned>(
        &self,
        api_version: &'static str,
        base_url: &Url,
        RestReq {
            method,
            path,
            body,
            query_string,
            required_auth,
        }: RestReq<'_>,
    ) -> Result<T, Error> {
        let mut url = base_url.join(path)?;
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let mut req = self.client.request_url(method, &url);
        if required_auth {
            let time = common::time_ms().to_string();
            let sign = ex_core::rest_gen_sign(
                method,
                api_version,
                path,
                query_string,
                &body,
                &time,
                self.config.secret.as_bytes(),
            );
            req = req.set("ACCESS-SIGN", &sign);
            req = req.set("ACCESS-KEY", &self.config.key);
            req = req.set("ACCESS-PASSPHRASE", &self.config.passphrase);
            req = req.set("ACCESS-TIMESTAMP", &time);
            req = req.set("Content-Type", "application/json");
        }
        let rsp = send_req_get_resp(req, &body)?;
        if rsp.code != Resp::SUCCESS {
            return Err(Error::new(&format!("{method} {path} {rsp:?}",)));
        }
        let json = rsp.data.get();
        sonic_rs::from_str::<T>(json)
            .map_err(|err| Error::new(&format!("{method} {path} {query_string} {err} {json}")))
    }

    pub(crate) fn get_signed_unified<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_string: &str,
    ) -> Result<T, Error> {
        self.req_with_api_version::<T>(
            UNIFIED_API_VERSION,
            &self.unified_base_url,
            RestReq {
                method: "GET",
                path,
                query_string,
                ..Default::default()
            },
        )
    }

    pub(crate) fn post_unified<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: String,
    ) -> Result<T, Error> {
        self.req_with_api_version::<T>(
            UNIFIED_API_VERSION,
            &self.unified_base_url,
            RestReq {
                method: "POST",
                path,
                body,
                ..Default::default()
            },
        )
    }

    pub fn req_with_cookie<T: serde::de::DeserializeOwned>(
        &self,
        RestReq {
            method,
            body,
            query_string,
            ..
        }: RestReq<'_>,
        url: &'static str,
    ) -> Result<T, Error> {
        let cookie = match self.config.cookie {
            Some(ref x) => x,
            None => return Err(Error::new("cookie is None")),
        };
        let mut url: Url = url.parse()?;
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let mut req = self.client.request_url(method, &url);
        req = req
            .set(COOKIE, cookie)
            .set(CONTENT_TYPE, CONTENT_TYPE_DATA)
            .set("deviceid", &self.device_id)
            .set("terminalcode", &self.terminal_code)
            .set("terminaltype", "1")
            .set("website", "mix")
            .set(USER_AGENT, USER_AGENT_DATA);
        let (status, response) = send_req(req, &body)?;

        if !status.is_success() {
            return Err(Error::new(&format!("{method} {response:?} {status}",)));
        }

        let data: String = body_str(response)?;
        let rsp = sonic_rs::from_str::<CookieRsp<T>>(&data)
            .map_err(|err| Error::new(&format!("{method} {query_string} {err} {body} {data}")))?;
        Ok(rsp.data)
    }

    pub(crate) fn get_signed<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_string: &str,
    ) -> Result<T, Error> {
        self.req::<T>(RestReq {
            method: "GET",
            path,
            query_string,
            ..Default::default()
        })
    }

    pub(crate) fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_string: &str,
    ) -> Result<T, Error> {
        self.req::<T>(RestReq {
            method: "GET",
            path,
            query_string,
            required_auth: false,
            ..Default::default()
        })
    }

    pub(crate) fn post<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: String,
    ) -> Result<T, Error> {
        self.req::<T>(RestReq {
            method: "POST",
            path,
            body,
            ..Default::default()
        })
    }

    pub(crate) fn post_signed_cookie<T: serde::de::DeserializeOwned>(
        &self,
        body: String,
        url: &'static str,
    ) -> Result<T, Error> {
        self.req_with_cookie::<T>(
            RestReq {
                method: "POST",
                body,
                ..Default::default()
            },
            url,
        )
    }

    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<TickerRsp, Error> {
        let req = BaseSymbolReq::new(Some(symbol), Some(self.product_type));
        let rsp: [TickerRsp; 1] = self.get(GET_TICKER, &serde_urlencoded::to_string(req)?)?;
        let [ticker] = rsp;
        Ok(ticker)
    }

    pub fn tickers(&self) -> Result<Vec<TickerRsp>, Error> {
        let req = BaseSymbolReq::new(None, Some(self.product_type));
        let rsp = self.get::<Vec<TickerRsp>>(GET_TICKERS, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp)
    }

    pub fn contracts(&self) -> Result<Vec<MarketRsp>, Error> {
        let req = BaseSymbolReq::new(None, Some(self.product_type));
        let rsp = self.get::<Vec<MarketRsp>>(CONTRACTS, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp)
    }

    fn incomes(
        &self,
        symbol: Option<Symbol>,
        begin_ms: u64,
        end_ms: u64,
        business_type: Option<BusinessType>,
    ) -> Result<Vec<Income>, Error> {
        let req = IncomeReq::new(
            symbol,
            begin_ms,
            end_ms,
            business_type,
            Some(self.product_type),
        );
        let resp = self.get_signed::<IncomeRsp>(INCOMES, &serde_urlencoded::to_string(req)?)?;
        let mut incomes = Vec::with_capacity(200);
        resp.bills.into_iter().for_each(|v| {
            incomes.append(&mut v.into());
        });
        Ok(incomes)
    }

    fn positions(&self) -> Result<Vec<BgPosition>, Error> {
        let query = serde_urlencoded::to_string(SymbolReq::new(None, Some(self.product_type)))?;
        let pos = self.get_signed::<Vec<BgPosition>>(POSITIONS, &query)?;
        Ok(pos)
    }

    fn orders(&self, symbol: Option<Symbol>) -> Result<Vec<Order>, Error> {
        let req = BaseSymbolReq::new(symbol, Some(self.product_type));
        let rsp =
            self.get_signed::<OrderListRsp>(ORDER_LIST, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp.entrusted_list.into_iter().map(Into::into).collect())
    }
}

impl ExchangeBase for BitgetSwapRest {}

impl MarketBase for BitgetSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        Ok(self
            .req::<ServerTime>(RestReq {
                path: "public/time",
                required_auth: false,
                ..Default::default()
            })?
            .server_time)
    }

    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        let rsp = self.tickers()?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        let ticker = self.get_ticker_by_symbol(symbol)?;
        Ok(ticker.into())
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let rsp = self.tickers()?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let ticker = self.get_ticker_by_symbol(symbol)?;
        Ok(ticker.into())
    }

    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let req = OrderBookReq::new(symbol.clone(), depth, Some(self.product_type));
        let rsp = self.get::<OrderBookRsp>(BOOK_TICKERS, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp.to_base(symbol))
    }

    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let req = KlineReq::new(symbol, begin_ms, end_ms, Some(self.product_type));
        let rsp = self.get::<Vec<KlineRsp>>(CANDLES, &serde_urlencoded::to_string(req)?)?;
        let klines = rsp
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?;
        Ok(klines)
    }

    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let rsp = self.contracts()?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let req = BaseSymbolReq::new(Some(symbol), Some(self.product_type));
        let rsp = self.get::<[MarketRsp; 1]>(CONTRACTS, &serde_urlencoded::to_string(req)?)?;
        let [market] = rsp;
        Ok(market.into())
    }

    /// 网页上有批量查资金费率和结算周期时间的表格 https://www.bitget.com/zh-CN/futures/introduction/funding-rate 数据来源是 wss://stream.bitget.com/mix/v1/stream?compress=true&terminalType=1 {"op":"subscribe","args":[{"channel":"tickersGroup","instType":"mc","instId":"default"}]}
    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let tickers = self.tickers()?;
        let contracts = self.contracts()?;
        Ok(get_fundings_by_tickers_and_contracts(tickers, contracts))
    }

    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let req = BaseSymbolReq::new(Some(symbol), Some(self.product_type));
        let symbol_req = serde_urlencoded::to_string(req)?;

        let time_rsp = self.get::<[FundingTimeRsp; 1]>(FUNDING_TIME, &symbol_req)?;
        let [time] = time_rsp;
        let rate_rsp = self.get::<[FundingRateRsp; 1]>(CURRENT_FUNDING_RATE, &symbol_req)?;
        let [rate] = rate_rsp;
        Ok(Funding {
            exchange: EXCHANGE,
            symbol: rate.symbol.into(),
            funding_rate: rate.funding_rate,
            next_funding_at: DateTime::from_timestamp_millis(time.next_funding_time as _)
                .ok_or_else(|| Error::new("next_funding_time is invalid"))?
                .naive_utc(),
            funding_interval_hours: time.rate_period as _,
            next_funding_predict: None,
        })
    }

    /// 最大持仓量/最大借币量
    fn max_position_amount(
        &self,
        _leverage: u8,
    ) -> Result<rustc_hash::FxHashMap<Symbol, MaxPosition>, Error> {
        let contracts = self.contracts()?;
        let mut map = rustc_hash::FxHashMap::default();
        for contract in contracts {
            let symbol = contract.symbol.clone().into();
            map.insert(symbol, contract.into());
        }
        Ok(map)
    }

    /// 最大持仓量/最大借币量
    fn max_position_amount_by_symbol(
        &self,
        symbol: Symbol,
        _leverage: u8,
    ) -> Result<MaxPosition, Error> {
        let contracts = self.contracts()?;
        let max = contracts
            .into_iter()
            .find_map(|contract| {
                if contract.symbol.inner == symbol {
                    Some(contract.into())
                } else {
                    None
                }
            })
            .ok_or_else(|| Error::new("symbol not found"))?;
        Ok(max)
    }

    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        let req = BaseSymbolReq::new(Some(symbol), Some(self.product_type));
        let rsp = self.get::<[MarketRsp; 1]>(CONTRACTS, &serde_urlencoded::to_string(req)?)?;
        let [market] = rsp;
        Ok(market.size_multiplier)
    }
}

impl AccountBase for BitgetSwapRest {
    fn get_user_id(&self) -> Result<u64, Error> {
        if self.config.is_unified {
            let rsp = self.get_signed_unified::<UtaSettingsRsp>("account/settings", "")?;
            return Ok(rsp.uid);
        }
        Ok(self.get_signed::<AccountInfoRsp>(ACCOUNT_INFO, "")?.user_id)
    }
    fn get_account(&self) -> Result<Account, Error> {
        if self.config.is_unified {
            let rsp = self.get_signed_unified::<UtaAccountRsp>("account/assets", "")?;
            return Ok(rsp.into_account());
        }
        let query = serde_urlencoded::to_string(SymbolReq::new(None, Some(self.product_type)))?;
        let resp = self.get_signed::<Vec<AccountRsp>>(SWAP_ACCOUNT, &query)?;
        Ok(AccountRsp::convert(resp))
    }

    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        if self.config.is_unified {
            let query =
                serde_urlencoded::to_string(UtaPositionReq::new(None, None, self.product_type))?;
            let rsp =
                self.get_signed_unified::<UtaPositionListRsp>("position/current-position", &query)?;
            return Ok(rsp.list.into_iter().map(Into::into).collect());
        }
        let pos = self.positions()?;
        Ok(pos.into_iter().map(Into::into).collect())
    }

    /// 查询账户流水/余额变动
    fn get_incomes(
        &self,
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Vec<Income>, Error> {
        if let Some(income_type) = income_type {
            let business_types = BusinessType::from(income_type);
            let mut incomes = Vec::with_capacity(200);
            for business_type in business_types {
                incomes.append(&mut self.incomes(
                    symbol.clone(),
                    begin_ms,
                    end_ms,
                    Some(business_type),
                )?);
            }
            Ok(incomes)
        } else {
            self.incomes(symbol, begin_ms, end_ms, None)
        }
    }

    /// return maxNotionalValue 返回当前杠杆倍数下允许的最大名义价值
    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        if self.config.is_unified {
            let req = UtaSetLeverageReq::new(symbol, leverage, self.product_type);
            let body = sonic_rs::to_string(&req)?;
            let _ = self.post_unified::<EmptyRsp>("account/set-leverage", body)?;
            return Ok(Market::MAX_NOTIONAL);
        }
        let req = SetLeverageReq::new(symbol, leverage, Some(self.product_type));
        let body = sonic_rs::to_string(&req)?;
        let _ = self.post::<EmptyRsp>(SET_LEVERAGE, body)?;
        Ok(Market::MAX_NOTIONAL)
    }

    /// 是否双向持仓
    fn is_dual_side(&self) -> Result<bool, Error> {
        if self.config.is_unified {
            let rsp = self.get_signed_unified::<UtaSettingsRsp>("account/settings", "")?;
            return Ok(matches!(rsp.hold_mode, PosMode::Hedge));
        }
        #[derive(Deserialize)]
        struct Rsp {
            #[serde(rename = "posMode")]
            pos_mode: PosMode,
        }
        let query = serde_urlencoded::to_string(SymbolReq::new(
            Some(Symbol::new("BTC")),
            Some(self.product_type),
        ))?;
        let resp = self.get_signed::<Rsp>("mix/account/account", &query)?;

        Ok(matches!(resp.pos_mode, PosMode::Hedge))
    }

    /// 设置双向持仓
    fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
        if self.config.is_unified {
            let req = UtaSetHoldModeReq::new(in_dual_side);
            let body = sonic_rs::to_string(&req)?;
            let _ = self.post_unified::<String>("account/set-hold-mode", body)?;
            return Ok(());
        }
        let req = SetPosModeReq::new(in_dual_side, self.product_type);
        let body = sonic_rs::to_string(&req)?;
        let _ = self.post::<EmptyRsp>(SET_POSITION_MODE, body)?;
        Ok(())
    }

    /// 获取持仓信息(包含全仓/逐仓信息)
    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
        if self.config.is_unified {
            let query = serde_urlencoded::to_string(UtaPositionReq::new(
                Some(symbol),
                None,
                self.product_type,
            ))?;
            let rsp =
                self.get_signed_unified::<UtaPositionListRsp>("position/current-position", &query)?;
            return Ok(rsp.list.into_iter().map(Into::into).collect());
        }
        let req = SymbolReq::new(Some(symbol), Some(self.product_type));
        let query = serde_urlencoded::to_string(req)?;
        let pos = self.get_signed::<Vec<BgPosition>>(SINGLE_POSITION, &query)?;
        Ok(pos.into_iter().map(Into::into).collect())
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let req = CommissionRateReq::new(symbol.clone(), "mix");
        let rsp = self.get_signed::<FeeRateRsp>(FEE_RATE, &serde_urlencoded::to_string(req)?)?;
        Ok(CommissionRate {
            symbol,
            maker_commission_rate: rsp.maker_fee_rate,
            taker_commission_rate: rsp.taker_fee_rate,
        })
    }
}

impl BitgetSwapRest {
    #[allow(dead_code)]
    pub fn post_order_with_api(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        if self.config.is_unified {
            let req = UtaPlaceOrderReq::from(&order, params.clone(), self.product_type);
            let resp =
                self.post_unified::<UtaOrderRsp>("trade/place-order", sonic_rs::to_string(&req)?)?;
            order.order_id = resp.order_id;
            order.custom_order_id = resp.client_oid.or(order.custom_order_id);
            order.posted_ns = common::time_ns();
            log::info!("bitget post order {order:?}");
            return Ok(order);
        }
        let req = OrderReq::from(&order, params, Some(self.product_type));
        let resp = self.post::<OrderRsp>(POST_ORDER, sonic_rs::to_string(&req)?)?;

        order.order_id = resp.order_id;
        order.posted_ns = common::time_ns();

        log::info!("bitget post order {order:?}");
        Ok(order)
    }
}

impl OrderBase for BitgetSwapRest {
    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        order.trade_ns = common::time_ns();
        if self.config.is_unified {
            return self.post_order_with_api(order, params);
        }
        if self.config.cookie.is_none() || params.as_ref().is_some_and(|x| x.forbid_cookie) {
            return self.post_order_with_api(order, params);
        }
        // 开仓和平仓用的url以及请求会不一样
        let url = if order.reduce_only {
            CLOSE_CONTRACT_URL
        } else {
            OPEN_CONTRACT_URL
        };

        let req = CookieOrderReq::new(&order, params)?;

        let body = sonic_rs::to_string(&req)?;
        let resp = self.post_signed_cookie::<CookieOrderRsp>(body, url)?;

        order.custom_order_id = resp.client_oid;
        order.order_id = resp.order_id;
        order.posted_ns = common::time_ns();

        log::info!("post_order {order:?}");
        Ok(order)
    }

    /// 查询订单详情
    fn get_order_by_id(&self, symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        if self.config.is_unified {
            let req = UtaOrderInfoReq::new(symbol, order_id);
            let rsp = self.get_signed_unified::<UtaOrderInfoRsp>(
                "trade/order-info",
                &serde_urlencoded::to_string(req)?,
            )?;
            return Ok(rsp.into());
        }
        let req = OrderIdReq::new(symbol, order_id, Some(self.product_type));
        let rsp =
            self.get_signed::<OrderDetailRsp>(ORDER_DETAIL, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp.into())
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        if self.config.is_unified {
            let req = UtaPendingOrdersReq::new(Some(symbol), self.product_type);
            let rsp = self.get_signed_unified::<UtaOrderListRsp>(
                "trade/unfilled-orders",
                &serde_urlencoded::to_string(req)?,
            )?;
            return Ok(rsp.into_orders().into_iter().map(Into::into).collect());
        }
        self.orders(Some(symbol))
    }

    /// 获取挂单列表
    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        if self.config.is_unified {
            let req = UtaPendingOrdersReq::new(None, self.product_type);
            let rsp = self.get_signed_unified::<UtaOrderListRsp>(
                "trade/unfilled-orders",
                &serde_urlencoded::to_string(req)?,
            )?;
            return Ok(rsp.into_orders().into_iter().map(Into::into).collect());
        }
        self.orders(None)
    }

    /// 撤销订单
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        if self.config.is_unified {
            let req = UtaCancelOrderReq::new(symbol, order_id, self.product_type);
            let _ =
                self.post_unified::<EmptyRsp>("trade/cancel-order", sonic_rs::to_string(&req)?)?;
            return Ok(());
        }
        let req = OrderIdReq::new(symbol, order_id, Some(self.product_type));
        let _ = self.post::<EmptyRsp>(CANCEL_ORDER, sonic_rs::to_string(&req)?)?;
        Ok(())
    }

    /// 修改订单
    fn amend_order(&self, order: &Order) -> Result<(), Error> {
        if self.config.is_unified {
            let req = UtaAmendOrderReq::from(order, self.product_type);
            let _ =
                self.post_unified::<EmptyRsp>("trade/modify-order", sonic_rs::to_string(&req)?)?;
            return Ok(());
        }
        let req = AmendOrderReq::from(order, Some(self.product_type));
        let _ = self.post::<EmptyRsp>(MODIFY_ORDER, sonic_rs::to_string(&req)?)?;
        Ok(())
    }
}

#[allow(dead_code)]
#[derive(Clone)]
pub struct BgSwapAsyncRest {
    base_url: Url,
    unified_base_url: Url,
    pub(crate) client: Client,
    pub(crate) config: ExConfig,
    product_type: ProductType,

    device_id: String,
    terminal_code: String,
}

impl BgSwapAsyncRest {
    pub fn new(config: ExConfig) -> Self {
        let base_url = Url::parse("https://api.bitget.com/api/v2/").unwrap();
        let unified_base_url = Url::parse("https://api.bitget.com/api/v3/").unwrap();
        let terminal_code = if let Some(code) = config.terminal_code.clone() {
            code
        } else {
            md5(&config.key)
        };
        log::debug!("terminal_code {terminal_code}");
        Self {
            base_url,
            unified_base_url,
            client: new_async_rest_client(None, config.proxy.as_deref()),
            product_type: if config.is_testnet {
                ProductType::SusdtFutures
            } else {
                ProductType::UsdtFutures
            },
            config,
            device_id: random_chars(32),
            terminal_code,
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
    ) -> Result<T, Error> {
        self.req_with_api_version(
            CLASSIC_API_VERSION,
            &self.base_url,
            method,
            path,
            query_string,
            body,
            required_auth,
        )
        .await
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub async fn req_with_api_version<T: DeserializeOwned>(
        &self,
        api_version: &'static str,
        base_url: &Url,
        method: Method,
        path: &'static str,
        query_string: &str,
        body: &str,
        required_auth: bool,
    ) -> Result<T, Error> {
        let mut url = base_url.join(path)?;
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let mut req = self.client.request(method.clone(), url);
        if required_auth {
            let time = common::time_ms().to_string();
            let sign = ex_core::rest_gen_sign(
                method.as_str(),
                api_version,
                path,
                query_string,
                body,
                &time,
                self.config.secret.as_bytes(),
            );
            req = req.header("ACCESS-SIGN", &sign);
            req = req.header("ACCESS-KEY", &self.config.key);
            req = req.header("ACCESS-PASSPHRASE", &self.config.passphrase);
            req = req.header("ACCESS-TIMESTAMP", &time);
            req = req.header("Content-Type", "application/json");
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
        log::trace!("req {method} {path}?{query_string} {body} {json}");
        sonic_rs::from_str(json).map_err(|err| {
            Error::new(&format!(
                "{method} {path}?{query_string} {body} {err} {json}",
            ))
        })
    }

    #[inline]
    pub async fn get_signed_unified<P: Serialize, RSP: DeserializeOwned>(
        &self,
        path: &'static str,
        params: P,
    ) -> Result<RSP, Error> {
        let query = serde_urlencoded::to_string(params)?;
        self.req_with_api_version(
            UNIFIED_API_VERSION,
            &self.unified_base_url,
            Method::GET,
            path,
            &query,
            "",
            true,
        )
        .await
    }

    #[inline]
    pub async fn get<P: Serialize, R: DeserializeOwned>(
        &self,
        path: &'static str,
        params: P,
    ) -> Result<R, Error> {
        let query = serde_urlencoded::to_string(params)?;
        self.req(Method::GET, path, &query, "", false).await
    }

    #[inline]
    pub async fn get_signed<P: Serialize, RSP: DeserializeOwned>(
        &self,
        path: &'static str,
        params: P,
    ) -> Result<RSP, Error> {
        let query = serde_urlencoded::to_string(params)?;
        self.req(Method::GET, path, &query, "", true).await
    }

    #[inline]
    pub async fn post<RSP: DeserializeOwned>(
        &self,
        path: &'static str,
        body: String,
    ) -> Result<RSP, Error> {
        self.req(Method::POST, path, "", &body, true).await
    }

    #[inline]
    pub async fn post_unified<RSP: DeserializeOwned>(
        &self,
        path: &'static str,
        body: String,
    ) -> Result<RSP, Error> {
        self.req_with_api_version(
            UNIFIED_API_VERSION,
            &self.unified_base_url,
            Method::POST,
            path,
            "",
            &body,
            true,
        )
        .await
    }

    async fn tickers(&self) -> Result<Vec<TickerRsp>, Error> {
        let req = BaseSymbolReq::new(None, Some(self.product_type));
        self.get(GET_TICKERS, &req).await
    }

    async fn contracts(&self) -> Result<Vec<MarketRsp>, Error> {
        let req = BaseSymbolReq::new(None, Some(self.product_type));
        self.get(CONTRACTS, &req).await
    }

    async fn post_order_with_api(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        if self.config.is_unified {
            let req = UtaPlaceOrderReq::from(&order, params.clone(), self.product_type);
            let body = sonic_rs::to_string(&req)?;
            let resp = self
                .post_unified::<UtaOrderRsp>("trade/place-order", body)
                .await?;

            order.posted_ns = common::time_ns();
            order.order_id = resp.order_id;
            order.custom_order_id = resp.client_oid.or(order.custom_order_id);

            log::info!("bitget post order {order:?}");
            return Ok(order);
        }
        let req = OrderReq::from(&order, params, Some(self.product_type));
        let resp = self
            .post::<OrderRsp>(POST_ORDER, sonic_rs::to_string(&req)?)
            .await?;

        order.posted_ns = common::time_ns();
        order.order_id = resp.order_id;

        log::info!("bitget post order {order:?}");
        Ok(order)
    }

    pub async fn get_pending_plan_orders(
        &self,
        req: GetPlanOrderRequest,
    ) -> Result<Vec<QueryPlanOrder>, Error> {
        let rsp: QueryPlanOrderData = self.get_signed(PENDING_PLAN_ORDERS, req).await?;

        Ok(rsp.entrusted_list)
    }

    async fn orders(&self, symbol: Option<Symbol>) -> Result<Vec<Order>, Error> {
        if self.config.is_unified {
            let req = UtaPendingOrdersReq::new(symbol, self.product_type);
            let rsp: UtaOrderListRsp = self
                .get_signed_unified("trade/unfilled-orders", req)
                .await?;
            let orders = rsp.into_orders();
            log::debug!("orders {:?}", orders);
            return Ok(orders.into_iter().map(Into::into).collect());
        }
        let req = BaseSymbolReq::new(symbol, Some(self.product_type));
        let rsp = self
            .get_signed::<BaseSymbolReq, OrderListRsp>(ORDER_LIST, req)
            .await?;

        log::debug!("orders {:?}", rsp.entrusted_list);
        Ok(rsp.entrusted_list.into_iter().map(Into::into).collect())
    }

    pub(crate) async fn make_cookie_request<
        Req: std::fmt::Debug + Serialize,
        Rsp: DeserializeOwned,
    >(
        &self,
        method: Method,
        request_body: Req,
        url: &str,
    ) -> Result<Rsp, Error> {
        let cookie = match self.config.cookie {
            Some(ref x) => x,
            None => return Err(Error::new("cookie is None")),
        };

        let url = Url::parse(url).unwrap();
        let req = self
            .client
            .request(method, url)
            .json(&request_body)
            .header(COOKIE, cookie)
            .header("deviceid", &self.device_id)
            .header("terminalcode", &self.terminal_code)
            .header("terminaltype", "1")
            .header("website", "mix")
            .header(USER_AGENT, USER_AGENT_DATA);

        let rsp = req.send().await?;
        let status = rsp.status();
        let rsp = rsp.text().await?;

        if !status.is_success() {
            return Err(Error::new(&format!(
                "cookie post_order {request_body:?} {status} {rsp}",
            )));
        }

        let resp = sonic_rs::from_str::<CookieRsp<Rsp>>(&rsp)
            .map_err(|err| {
                let err = Error::new(&format!("make cookie request {request_body:?} {err} {rsp}"));

                if let Ok(err_rsp) = sonic_rs::from_str::<CookieErrorRsp>(&rsp) {
                    if err_rsp.group == "common_token" {
                        err.reason(ErrReason::CookieExpired)
                    } else {
                        err
                    }
                } else {
                    err
                }
            })?
            .data;

        Ok(resp)
    }

    async fn get_user_id_cookie(&self) -> Result<u64, Error> {
        #[derive(Serialize, Debug)]
        #[serde(rename_all = "camelCase")]
        struct Req {
            language_type: u8,
        }
        let request_body = Req { language_type: 1 };
        let url = "https://www.bitget.com/v1/user/overview/simpleUserInfo";
        let method = Method::POST;

        // #[derive(Debug, Deserialize)]
        // struct CookieSimpleUserInfo {
        //     #[serde(deserialize_with = "de_from_str")]
        //     user_id: u64,
        // }

        let resp: AccountInfoRsp = self.make_cookie_request(method, request_body, url).await?;

        Ok(resp.user_id)
    }
}

impl AsyncRest for BgSwapAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    async fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        self.orders(None).await
    }

    async fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        if self.config.is_unified {
            let req = UtaSetLeverageReq::new(symbol, leverage, self.product_type);
            let body = sonic_rs::to_string(&req)?;
            let _ = self
                .post_unified::<EmptyRsp>("account/set-leverage", body)
                .await?;
            return Ok(Market::MAX_NOTIONAL);
        }
        let req = SetLeverageReq::new(symbol, leverage, Some(self.product_type));
        let body = sonic_rs::to_string(&req)?;
        let _ = self.post::<EmptyRsp>(SET_LEVERAGE, body).await?;
        Ok(Market::MAX_NOTIONAL)
    }

    async fn server_time(&self) -> Result<u64, Error> {
        let time: ServerTime = self.get("public/time", ()).await?;
        Ok(time.server_time)
    }

    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let contracts = self.contracts().await?;
        Ok(contracts.into_iter().map(Into::into).collect())
    }

    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let (tickers, contracts) = tokio::try_join!(self.tickers(), self.contracts())?;
        Ok(get_fundings_by_tickers_and_contracts(tickers, contracts))
    }

    async fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let req = BaseSymbolReq::new(Some(symbol), Some(self.product_type));

        let time_rsp: [FundingTimeRsp; 1] = self.get(FUNDING_TIME, &req).await?;
        let rate_rsp: [FundingRateRsp; 1] = self.get(CURRENT_FUNDING_RATE, req).await?;
        let [time] = time_rsp;
        let [rate] = rate_rsp;
        Ok(Funding {
            exchange: EXCHANGE,
            symbol: rate.symbol.into(),
            funding_rate: rate.funding_rate,
            next_funding_at: DateTime::from_timestamp_millis(time.next_funding_time as _)
                .ok_or_else(|| Error::new("next_funding_time is invalid"))?
                .naive_utc(),
            funding_interval_hours: time.rate_period as _,
            next_funding_predict: None,
        })
    }

    async fn get_user_id(&self) -> Result<u64, Error> {
        if self.config.is_unified {
            let rsp: UtaSettingsRsp = self.get_signed_unified("account/settings", ()).await?;
            return Ok(rsp.uid);
        }
        if self.config.cookie.is_some() {
            self.get_user_id_cookie().await
        } else {
            let r: AccountInfoRsp = self.get_signed(ACCOUNT_INFO, ()).await?;
            Ok(r.user_id)
        }
    }

    async fn get_account(&self) -> Result<Account, Error> {
        if self.config.is_unified {
            let rsp: UtaAccountRsp = self.get_signed_unified("account/assets", ()).await?;
            return Ok(rsp.into_account());
        }
        let query = SymbolReq::new(None, Some(self.product_type));
        let resp: Vec<AccountRsp> = self.get_signed(SWAP_ACCOUNT, &query).await?;
        Ok(AccountRsp::convert(resp))
    }

    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        if self.config.is_unified {
            let query = UtaPositionReq::new(None, None, self.product_type);
            let rsp: UtaPositionListRsp = self
                .get_signed_unified("position/current-position", query)
                .await?;
            return Ok(rsp.list.into_iter().map(Into::into).collect());
        }
        let query = SymbolReq::new(None, Some(self.product_type));
        let pos: Vec<BgPosition> = self.get_signed(POSITIONS, &query).await?;
        Ok(pos.into_iter().map(Into::into).collect())
    }

    async fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        if self.config.is_unified {
            return self.post_order_with_api(order, params).await;
        }
        if self.config.cookie.is_none() || params.as_ref().is_some_and(|x| x.forbid_cookie) {
            return self.post_order_with_api(order, params.clone()).await;
        }

        let params = CookieOrderReq::new(&order, params)?;
        let url = if order.reduce_only {
            CLOSE_CONTRACT_URL
        } else {
            OPEN_CONTRACT_URL
        };
        let method = Method::POST;
        let resp: CookieOrderRsp = self.make_cookie_request(method, params, url).await?;

        order.custom_order_id = resp.client_oid;
        order.order_id = resp.order_id;

        Ok(order)
    }
    async fn post_plan_order(
        &self,
        mut order: PlanOrder,
        params: Option<PostOrderParams>,
    ) -> Result<PlanOrder, Error> {
        let is_dual_side = params
            .ok_or_else(|| Error::new("params is None"))?
            .is_dual_side;
        let req = PlacePlanOrderReq::new(&order, self.product_type, is_dual_side);
        let body = sonic_rs::to_string(&req)?;
        let rsp: PlacePlanOrderRsp = self.post("mix/order/place-plan-order", body).await?;

        order.order_id = rsp.order_id;

        info!("post_plan_order {order:?}");

        Ok(order)
    }
    async fn cancel_plan_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        let req = CancelPlanOrderReq::new(Some(symbol), self.product_type, order_id);
        let _ = self
            .post::<EmptyRsp>("mix/order/cancel-plan-order", sonic_rs::to_string(&req)?)
            .await?;
        Ok(())
    }

    async fn is_dual_side(&self) -> Result<bool, Error> {
        if self.config.is_unified {
            let rsp: UtaSettingsRsp = self.get_signed_unified("account/settings", ()).await?;
            return Ok(matches!(rsp.hold_mode, PosMode::Hedge));
        }
        #[derive(Deserialize)]
        struct Rsp {
            #[serde(rename = "posMode")]
            pos_mode: PosMode,
        }
        let query = SymbolReq::new(Some(Symbol::new("BTC")), Some(self.product_type));
        let resp = self
            .get_signed::<_, Rsp>("mix/account/account", query)
            .await?;

        Ok(matches!(resp.pos_mode, PosMode::Hedge))
    }

    // https://www.bitget.com/api-doc/contract/trade/Get-Order-Details
    async fn get_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<Order, Error> {
        if self.config.is_unified {
            let params = UtaOrderInfoReq::new(symbol, order_id);
            let rsp: UtaOrderInfoRsp = self.get_signed_unified("trade/order-info", params).await?;
            return Ok(rsp.into());
        }
        let params = GetOrderParam {
            symbol: BgSymbol::new(symbol, false),
            product_type: self.product_type,
            order_id: order_id.to_string(),
        };
        let rsp: OrderDetailRsp = self.get_signed("mix/order/detail", params).await?;
        Ok(rsp.into())
    }

    async fn cancel_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        if self.config.is_unified {
            let params = UtaCancelOrderReq::new(symbol, order_id, self.product_type);
            let _: EmptyRsp = self
                .post_unified("trade/cancel-order", sonic_rs::to_string(&params)?)
                .await?;
            return Ok(());
        }
        let req = OrderIdReq::new(symbol, order_id, Some(self.product_type));
        let _: EmptyRsp = self.post(CANCEL_ORDER, sonic_rs::to_string(&req)?).await?;
        Ok(())
    }

    // https://www.bitget.com/api-doc/contract/trade/Cancel-All-Orders
    async fn cancel_all_orders(&self, symbol: Symbol) -> Result<(), Error> {
        if self.config.is_unified {
            let params = UtaPendingOrdersReq::new(Some(symbol), self.product_type);
            let _: RawValue = self
                .post_unified("trade/cancel-symbol-order", sonic_rs::to_string(&params)?)
                .await?;
            return Ok(());
        }
        let params = BaseSymbolReq::new(Some(symbol), Some(self.product_type));
        let _: RawValue = self
            .post("mix/order/cancel-all-orders", sonic_rs::to_string(&params)?)
            .await?;
        Ok(())
    }

    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let rsp = self.tickers().await?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }
}

#[allow(deprecated)]
fn next_funding_time(hour: u8) -> chrono::NaiveDateTime {
    let now_timestamp = common::time();
    let hour = u64::from(hour);
    // Calculate the number of seconds since the last settlement
    let seconds_since_last_settlement = now_timestamp % (hour * 3600);
    // Calculate the number of seconds to the next settlement
    let seconds_to_next_settlement = (hour * 3600) - seconds_since_last_settlement;
    // Add the number of seconds to the current time to get the next settlement time
    let next_funding_time = now_timestamp + seconds_to_next_settlement;
    chrono::NaiveDateTime::from_timestamp(next_funding_time as _, 0)
}

// tickers 接口会包含下架的交易对，所以比 contracts 多交易对
fn get_fundings_by_tickers_and_contracts(
    tickers: Vec<TickerRsp>,
    contracts: Vec<MarketRsp>,
) -> Vec<Funding> {
    use rustc_hash::FxHashMap;
    // if tickers.len() != contracts.len() {
    let symbol2funding_rate: FxHashMap<_, _> = tickers
        .into_iter()
        .map(|x| (x.symbol, x.funding_rate.unwrap_or_default()))
        .collect();
    let mut fund_interval2next_time =
        FxHashMap::with_capacity_and_hasher(2, std::hash::BuildHasherDefault::default());
    contracts
        .into_iter()
        .map(|contract| {
            let funding_rate = match symbol2funding_rate.get(&contract.symbol) {
                Some(hour) => *hour,
                None => {
                    log::warn!(
                        "symbol {} not in tickers no funding rate, fallback to 0",
                        contract.symbol
                    );
                    Decimal::ZERO
                }
            };
            let next_fund_time = *fund_interval2next_time
                .entry(funding_rate)
                .or_insert_with(|| next_funding_time(contract.fund_interval));
            Funding {
                exchange: EXCHANGE,
                symbol: contract.symbol.into(),
                funding_rate,
                next_funding_at: next_fund_time,
                funding_interval_hours: contract.fund_interval,
                next_funding_predict: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::swap::rest::md5;

    #[test]
    fn test_md5() {
        let rs = md5("123123");

        assert_eq!(rs, "4297f44b13955235245b2497399d7a93");
    }
}
