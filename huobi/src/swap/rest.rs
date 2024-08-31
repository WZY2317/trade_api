use std::{collections::BTreeMap, fmt::Debug};

use crate::{spot::HuobiSpotRest, swap::model::*, HuobiSpotAsyncRest};

use self::path::*;

use super::model::{
    from_income_type, ContractInfoReq, ContractInfoRsp, DepthReq, DepthRsp, EmptyRsp,
    FundingPeriodRsp, IncomeRsp, KlineRsp, OrderRsp, OrdersReq, TickerReq, TickerRsp, TradeRsp,
};
use chrono::DateTime;
use common::Error;
use ex_core::*;
use hmac::Mac;
use log::warn;
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, to_value, Value};
use ureq::Agent;
use url::Url;

pub(super) const EXCHANGE: Exchange = Exchange::HuobiSwap;

pub const SIGNATURE_METHOD: &str = "HmacSHA256";
pub const SIGNATURE_VERSION: u8 = 2;
pub const BUSINESS_TYPE: &str = "swap";

mod path {
    pub const MARKET: &str = "/v2/linear-swap-ex/market/detail/batch_merged";
    pub const DEPTH: &str = "/linear-swap-ex/market/depth";
    pub const KLINE: &str = "/index/market/history/linear_swap_mark_price_kline";
    pub const CONTRACT_INFO: &str = "/linear-swap-api/v1/swap_contract_info";
    pub const FUNDING_PERIOD: &str = "/linear-swap-api/v1/swap_query_elements";
    pub const FUNDING_RATE: &str = "/linear-swap-api/v1/swap_batch_funding_rate";
    pub const FUNDING_RATE_BY_SYMBOL: &str = "/linear-swap-api/v1/swap_funding_rate";
    pub const POSITION_LIMIT: &str = "/linear-swap-api/v1/swap_cross_lever_position_limit";
    pub const ACCOUNT_INFO: &str = "/linear-swap-api/v1/swap_cross_account_info";
    pub const INCOME: &str = "/linear-swap-api/v3/swap_financial_record";
    pub const CURRENT_POSITION_LIMIT: &str = "/linear-swap-api/v1/swap_cross_position_limit";
    pub const SWITCH_LEVER_RATE: &str = "/linear-swap-api/v1/swap_cross_switch_lever_rate";
    pub const POSITION_SIDE: &str = "/linear-swap-api/v1/swap_cross_position_side";
    pub const SWITCH_POSITION_SIDE: &str = "/linear-swap-api/v1/swap_cross_switch_position_mode";
    pub const POSITION_INFO: &str = "/linear-swap-api/v1/swap_cross_position_info";
    pub const FEE: &str = "/linear-swap-api/v1/swap_fee";
    pub const ORDER_INFO: &str = "/linear-swap-api/v1/swap_cross_order_info";
    pub const OPEN_ORDERS: &str = "/linear-swap-api/v1/swap_cross_openorders";
    pub const ORDER: &str = "/linear-swap-api/v1/swap_cross_order";
    pub const CANCEL_ORDER: &str = "/linear-swap-api/v1/swap_cross_cancel";
    pub const TRADE: &str = "/linear-swap-api/v3/swap_cross_matchresults";
}

#[allow(dead_code)]
#[derive(Clone)]
pub struct HuobiSwapRest {
    pub(crate) base_url: Url,
    pub(crate) client: Agent,
    pub(crate) config: ExConfig,
}

fn rest_base_url() -> url::Url {
    // Url::parse("https://api.hbdm.com").unwrap()
    Url::parse("https://api.hbdm.vn").unwrap()
}

impl HuobiSwapRest {
    pub fn new(config: ExConfig) -> Self {
        let base_url = rest_base_url();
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

    pub(crate) fn markets(&self) -> Result<Vec<ContractInfoRsp>, Error> {
        let rsp: Vec<ContractInfoRsp> = self.get(CONTRACT_INFO, ())?;
        Ok(rsp)
    }

    fn funding_period(&self) -> Result<Vec<FundingPeriodRsp>, Error> {
        let rsp: Vec<FundingPeriodRsp> = self.get(FUNDING_PERIOD, ())?;
        Ok(rsp)
    }

    fn contract_by_symbol(&self, symbol: Symbol) -> Result<ContractInfoRsp, Error> {
        let req = ContractInfoReq::new(symbol);
        let rsp: [ContractInfoRsp; 1] = self.get(CONTRACT_INFO, req)?;
        let [rsp] = rsp;
        Ok(rsp)
    }

    pub fn swap_unified_account_type(&self) -> Result<UnifiedAccountTypeParams, Error> {
        self.get_signed("/linear-swap-api/v3/swap_unified_account_type", ())
    }
    pub fn swap_switch_unified(&self, is_unified: bool) -> Result<UnifiedAccountTypeParams, Error> {
        let body = sonic_rs::to_string(&UnifiedAccountTypeParams {
            account_type: if is_unified {
                UnifiedAccountType::Unified
            } else {
                UnifiedAccountType::NonUnified
            },
        })?;
        self.post("/linear-swap-api/v3/swap_switch_account_type", &body)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct SignPayload<'a, T: Serialize> {
    #[serde(flatten)]
    query_params: T,
    timestamp: &'a str,
    access_key_id: &'a str,
    signature_method: &'static str,
    signature_version: u8,
}

impl<'a, T: Serialize> SignPayload<'a, T> {
    fn new(query_params: T, access_key_id: &'a str, timestamp: &'a str) -> Self {
        Self {
            query_params,
            timestamp,
            access_key_id,
            signature_method: SIGNATURE_METHOD,
            signature_version: SIGNATURE_VERSION,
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
}

pub fn generate_signature<T: Serialize>(
    query_string: T,
    timestamp: &str,
    method: &str,
    host: &str,
    path: &str,
    config: &ExConfig,
) -> Result<(String, String), Error> {
    let query_string = SignPayload::new(query_string, &config.key, timestamp).sort();
    let sign_msg = format!("{method}\n{host}\n{path}\n{query_string}",);
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(config.secret.as_bytes())?;
    mac.update(sign_msg.as_bytes());
    let digest = mac.finalize().into_bytes();
    let signature = base64::Engine::encode(&base64::prelude::BASE64_STANDARD, digest);
    Ok((query_string, signature))
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Rsp {
    code: Option<i32>,
    #[serde(alias = "message")]
    msg: Option<String>,
    status: Option<String>,
    #[serde(alias = "tick")]
    #[serde(alias = "ticks")]
    data: Option<RawValue>,
    pub ts: Option<u64>,
    // 需要分页的 api /v2/sub-user/user-list
    // next_id: Option<i64>

    // err_code: Option<i32>,
    // err_msg: Option<String>
}

#[allow(dead_code)]
impl HuobiSwapRest {
    pub(crate) fn sign<T: Serialize>(
        &self,
        method: &str,
        url: &Url,
        path: &str,
        query_string: T,
    ) -> Result<String, Error> {
        let timestamp = now();
        let host = url.host_str().unwrap();
        let (mut query_string, signature) =
            generate_signature(query_string, &timestamp, method, host, path, &self.config)?;
        let signature = serde_urlencoded::to_string(json!({"Signature": signature}))?;
        query_string.push_str(&format!("&{}", signature));

        Ok(query_string)
    }

    pub fn req<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        method: &'static str,
        path: &str,
        body: &str,
        query_params: REQ,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let mut url = self.base_url.join(path)?;
        if required_auth {
            let query_string = self.sign(method, &url, path, &query_params)?;
            url.set_query(Some(&query_string));
        } else {
            let query_string = serde_urlencoded::to_string(&query_params)?;
            url.set_query(Some(&query_string));
        }

        let req = self.client.request_url(method, &url);
        let req = req.set("Content-Type", "application/json");
        let (status, rsp) = send_req(req, body)?;
        let rsp_body = body_str(rsp)?;
        if !status.is_success() {
            return Err(Error::new(&format!(
                "{method} {path} {query_params:?} {body} {status} {rsp_body}"
            )));
        }
        let rsp = sonic_rs::from_str::<Rsp>(&rsp_body)?;
        if let Some(status) = rsp.status.as_ref() {
            if status != "ok" {
                return Err(Error::new(&format!(
                    "{method} {path} {query_params:?} {body} {rsp_body}",
                )));
            }
        }
        if let Some(code) = rsp.code {
            if code != 200 {
                return Err(Error::new(&format!(
                    "{method} {path} {query_params:?} {body} {rsp_body}",
                )));
            }
        }
        let json = rsp.data.unwrap_or_default();
        let json = json.get();
        sonic_rs::from_str::<RSP>(json).map_err(|err| {
            Error::new(&format!(
                "{method} {path} {query_params:?} {body} {err} {json}"
            ))
        })
    }

    pub fn get<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_string: REQ,
    ) -> Result<RSP, Error> {
        self.req("GET", path, "", query_string, false)
    }

    pub fn get_signed<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_params: REQ,
    ) -> Result<RSP, Error> {
        self.req("GET", path, "", query_params, true)
    }

    pub fn post<RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &str,
    ) -> Result<RSP, Error> {
        self.req("POST", path, body, (), true)
    }
}

pub fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

impl ExchangeBase for HuobiSwapRest {}

impl MarketBase for HuobiSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        let req = self
            .client
            .request_url("GET", &self.base_url.join("api/v1/timestamp")?);
        let rsp = req_get_resp::<Rsp>(req, "")?;
        Ok(rsp.ts.unwrap())
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        let req = TickerReq {
            contract_code: None,
            business_type: Some(BUSINESS_TYPE.to_owned()),
        };
        let rsp: Vec<TickerRsp> = self.get(MARKET, req)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取市场行情自定义交易对
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        let req = TickerReq {
            contract_code: Some(super::model::ContractCode(symbol)),
            business_type: Some(BUSINESS_TYPE.to_owned()),
        };
        let rsp: [TickerRsp; 1] = self.get(MARKET, req)?;
        let [rsp] = rsp;
        Ok(rsp.into())
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let req = TickerReq {
            contract_code: None,
            business_type: Some(BUSINESS_TYPE.to_owned()),
        };
        let rsp: Vec<TickerRsp> = self.get(MARKET, req)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let req = TickerReq {
            contract_code: Some(super::model::ContractCode(symbol)),
            business_type: Some(BUSINESS_TYPE.to_owned()),
        };
        let rsp: [TickerRsp; 1] = self.get(MARKET, req)?;
        let [rsp] = rsp;
        Ok(rsp.into())
    }

    fn get_order_book(&self, symbol: Symbol, mut depth: u32) -> Result<OrderBook, Error> {
        if depth > 35 {
            warn!("depth {} > max value 35, use 35", depth);
            depth = 35;
        }
        let req = DepthReq::new(symbol.clone(), depth);
        let rsp: DepthRsp = self.get(DEPTH, req)?;
        Ok(rsp.to_base(symbol))
    }

    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let req = KlineReq::new(symbol, begin_ms, end_ms);
        let rsp: Vec<KlineRsp> = self.get(KLINE, req)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let rsp = self.markets()?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let rsp = self.contract_by_symbol(symbol)?;
        Ok(rsp.into())
    }

    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let rsp: Vec<FundingRateRsp> = self.get(FUNDING_RATE, ())?;
        let periods = self.funding_period()?;
        let mut periods = periods
            .into_iter()
            .map(|p| (p.contract_code, p.settle_period as u8))
            .collect::<FxHashMap<_, _>>();
        rsp.into_iter()
            .map(|f| {
                let p = periods.remove(&f.contract_code).unwrap_or(8);
                let f: Funding = Funding {
                    exchange: EXCHANGE,
                    symbol: f.contract_code.0,
                    funding_rate: f.funding_rate,
                    next_funding_at: DateTime::from_timestamp_millis(f.funding_time as i64)
                        .unwrap_or_default()
                        .naive_utc(),
                    funding_interval_hours: p,
                    next_funding_predict: None,
                };
                Ok(f)
            })
            .collect()
    }

    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let req = SymbolReq::new(symbol);
        let period: [FundingPeriodRsp; 1] = self.get(FUNDING_PERIOD, &req)?;
        let [period] = period;
        let rate: FundingRateRsp = self.get(FUNDING_RATE_BY_SYMBOL, &req)?;
        let f: Funding = Funding {
            exchange: EXCHANGE,
            symbol: rate.contract_code.0,
            funding_rate: rate.funding_rate,
            next_funding_at: DateTime::from_timestamp_millis(rate.funding_time as i64)
                .unwrap_or_default()
                .naive_utc(),
            funding_interval_hours: period.settle_period as u8,
            next_funding_predict: None,
        };
        Ok(f)
    }

    /// 最大持仓量/最大借币量
    fn max_position_amount(
        &self,
        leverage: u8,
    ) -> Result<rustc_hash::FxHashMap<Symbol, MaxPosition>, Error> {
        let rsp: Vec<PositionLimitListRsp> = self.post(POSITION_LIMIT, "")?;
        let mut map = rustc_hash::FxHashMap::default();
        for r in rsp {
            let symbol = r.contract_code.0;
            let max_leverage = r.list.last().map(|r| r.lever_rate).unwrap_or(0);
            let max_position = MaxPosition {
                max_sz: MaxSz::Notional(
                    r.list
                        .into_iter()
                        .find_map(|r| {
                            if r.lever_rate == leverage {
                                Some(r.buy_limit_value)
                            } else {
                                None
                            }
                        })
                        .unwrap_or_default(),
                ),
                max_leverage,
            };
            map.insert(symbol, max_position);
        }
        Ok(map)
    }

    /// 最大持仓量/最大借币量
    fn max_position_amount_by_symbol(
        &self,
        symbol: Symbol,
        leverage: u8,
    ) -> Result<MaxPosition, Error> {
        let req = SymbolReq::new(symbol);
        let rsp: [PositionLimitListRsp; 1] =
            self.post(POSITION_LIMIT, &sonic_rs::to_string(&req)?)?;
        let [rsp] = rsp;
        let max_leverage = rsp.list.last().map(|r| r.lever_rate).unwrap_or(0);
        let max_position = MaxPosition {
            max_sz: MaxSz::Notional(
                rsp.list
                    .into_iter()
                    .find_map(|r| {
                        if r.lever_rate == leverage {
                            Some(r.buy_limit_value)
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default(),
            ),
            max_leverage,
        };

        Ok(max_position)
    }

    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        let rsp = self.contract_by_symbol(symbol)?;
        Ok(rsp.contract_size)
    }
}

impl AccountBase for HuobiSwapRest {
    /* 账户与持仓相关 */
    fn get_user_id(&self) -> Result<u64, Error> {
        HuobiSpotRest::new(self.config.clone()).get_user_id()
    }

    /// 获取账户余额
    fn get_account(&self) -> Result<Account, Error> {
        let rsp: [AccountRsp; 1] = self.post(ACCOUNT_INFO, "")?;
        let [rsp] = rsp;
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
        let types = income_type.map(from_income_type).map(|t| {
            t.into_iter()
                .map(|t| t.to_string())
                .collect::<Vec<String>>()
                .join(",")
        });
        let req = IncomeReq::new(symbol, begin_ms, end_ms, types);
        let rsp: Vec<IncomeRsp> = self.post(INCOME, &sonic_rs::to_string(&req)?)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// return maxNotionalValue 返回当前杠杆倍数下允许的最大名义价值
    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        if leverage >= 1 {
            return Ok(Decimal::MAX);
        }
        let req = LeverageReq::new(symbol, leverage);
        let req = sonic_rs::to_string(&req)?;
        let _: EmptyRsp = self.post(SWITCH_LEVER_RATE, &req)?;
        let current_position_limit: [CurrentPositionLimit; 1] =
            self.post(CURRENT_POSITION_LIMIT, &req)?;
        let [current_position_limit] = current_position_limit;
        Ok(current_position_limit.buy_limit)
    }

    /// 是否双向持仓
    fn is_dual_side(&self) -> Result<bool, Error> {
        let req = AccountReq::default();
        let rsp: PositionModeRsp = self.get_signed(POSITION_SIDE, req)?;
        Ok(rsp.is_dual_side())
    }

    /// 设置双向持仓
    fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
        let req = SwitchPositionModeReq::new(in_dual_side);
        let _: EmptyRsp = self.post(SWITCH_POSITION_SIDE, &sonic_rs::to_string(&req)?)?;
        Ok(())
    }

    /// 获取持仓信息(包含全仓/逐仓信息)
    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
        let req = SymbolReq::new(symbol);
        let req = sonic_rs::to_string(&req)?;
        let rsp: Vec<PositionRsp> = self.post(POSITION_INFO, &req)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取所有持仓
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let rsp: Vec<PositionRsp> = self.post(POSITION_INFO, "")?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let req = SymbolReq::new(symbol);
        let req = sonic_rs::to_string(&req)?;
        let rsp: [FeeRsp; 1] = self.post(FEE, &req)?;
        let [rsp] = rsp;
        Ok(rsp.into())
    }
}

impl OrderBase for HuobiSwapRest {
    /* 订单成交相关 */
    /// 查询订单详情
    fn get_order_by_id(&self, symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        let req = OrderReq::new(symbol, order_id);
        let body = sonic_rs::to_string(&req)?;
        let rsp: [Orders; 1] = self.post(ORDER_INFO, &body)?;
        let [rsp] = rsp;
        Ok(rsp.into())
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        let req = OrdersReq::new(Some(symbol));
        let rsp: OrderRsp = self.post(OPEN_ORDERS, &sonic_rs::to_string(&req)?)?;
        Ok(rsp.orders.into_iter().map(Into::into).collect())
    }

    /// 获取挂单列表
    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let req = OrdersReq::new(None);
        let req = sonic_rs::to_string(&req)?;
        let rsp: OrderRsp = self.post(OPEN_ORDERS, &req)?;
        Ok(rsp.orders.into_iter().map(Into::into).collect())
    }

    /// 下单接口
    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = PlaceOrderReq::from(
            &order,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .leverage,
        )?;
        let rsp: PlaceOrderRsp = self.post(ORDER, &sonic_rs::to_string(&req)?)?;
        order.order_id = rsp.order_id_str;

        log::info!("post order: {:?}", order);
        Ok(order)
    }

    /// 撤销订单
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let req = OrderReq::new(symbol, order_id);
        let _: EmptyRsp = self.post(CANCEL_ORDER, &sonic_rs::to_string(&req)?)?;
        Ok(())
    }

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
        order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        let req = TradeReq::new(symbol, begin_ms, end_ms);
        let rsp: Vec<TradeRsp> = self.post(TRADE, &sonic_rs::to_string(&req)?)?;
        if let Some(order_id) = order_id {
            let rsp = rsp.into_iter().find(|r| r.order_id_str == order_id);
            if let Some(rsp) = rsp {
                Ok(vec![rsp.into()])
            } else {
                Ok(vec![])
            }
        } else {
            Ok(rsp.into_iter().map(Into::into).collect())
        }
    }
}

#[allow(dead_code)]
#[derive(Clone)]
pub struct HuobiSwapAsyncRest {
    pub(crate) base_url: Url,
    pub(crate) client: Client,
    pub(crate) config: ExConfig,
}

impl HuobiSwapAsyncRest {
    pub fn new(config: ExConfig) -> Self {
        let base_url = rest_base_url();
        Self {
            base_url,
            client: new_async_rest_client(None, config.proxy.as_deref()),
            config,
        }
    }

    pub(crate) async fn markets(&self) -> Result<Vec<ContractInfoRsp>, Error> {
        let rsp: Vec<ContractInfoRsp> = self.get(CONTRACT_INFO, ()).await?;
        Ok(rsp)
    }

    async fn funding_period(&self) -> Result<Vec<FundingPeriodRsp>, Error> {
        let rsp: Vec<FundingPeriodRsp> = self.get(FUNDING_PERIOD, ()).await?;
        Ok(rsp)
    }

    // async fn contract_by_symbol(&self, symbol: Symbol) -> Result<ContractInfoRsp, Error> {
    //     let req = ContractInfoReq::new(symbol);
    //     let rsp: [ContractInfoRsp; 1] = self.get(CONTRACT_INFO, req).await?;
    //     let [rsp] = rsp;
    //     Ok(rsp)
    // }
}

#[allow(dead_code)]
impl HuobiSwapAsyncRest {
    pub(crate) fn sign<T: Serialize>(
        &self,
        method: &str,
        url: &Url,
        path: &str,
        query_string: T,
    ) -> Result<String, Error> {
        let timestamp = now();
        let host = url.host_str().unwrap();
        let (mut query_string, signature) =
            generate_signature(query_string, &timestamp, method, host, path, &self.config)?;
        let signature = serde_urlencoded::to_string(json!({"Signature": signature}))?;
        query_string.push_str(&format!("&{}", signature));

        Ok(query_string)
    }

    pub async fn req<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &str,
        query_params: REQ,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let mut url = self.base_url.join(path)?;
        if required_auth {
            let query_string = self.sign(method.as_str(), &url, path, &query_params)?;
            url.set_query(Some(&query_string));
        } else {
            let query_string = serde_urlencoded::to_string(&query_params)?;
            url.set_query(Some(&query_string));
        }
        let mut req = self.client.request(method.clone(), url);

        req = req.header(CONTENT_TYPE, "application/json");
        if !body.is_empty() {
            req = req.body(body.to_owned());
        }

        let rsp = req.send().await?;
        let status = rsp.status();
        let rsp_body = rsp.text().await?;
        if !status.is_success() {
            return Err(Error::new(&format!(
                "{method} {path} {query_params:?} {body} {rsp_body}",
            )));
        }

        let rsp = match sonic_rs::from_str::<Rsp>(&rsp_body) {
            Ok(rsp) => rsp,
            Err(err) => {
                return Err(Error::new(&format!(
                    "{method} {path} {query_params:?} {body} {err} {rsp_body}",
                )))
            }
        };

        if let Some(status) = rsp.status {
            if status != "ok" {
                return Err(Error::new(&format!(
                    "{method} {path} {query_params:?} {body} {rsp_body}",
                )));
            }
        }
        if let Some(code) = rsp.code {
            if code != 200 {
                return Err(Error::new(&format!(
                    "{method} {path} {query_params:?} {body} {rsp_body}",
                )));
            }
        }
        let json = rsp.data.unwrap_or_default();
        let json = json.get();
        sonic_rs::from_str::<RSP>(json).map_err(|err| {
            Error::new(&format!(
                "{method} {path} {query_params:?} {body} {err} {json}"
            ))
        })
    }

    pub async fn get<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_string: REQ,
    ) -> Result<RSP, Error> {
        self.req(Method::GET, path, "", query_string, false).await
    }

    pub async fn get_signed<REQ: Serialize + Debug, RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_params: REQ,
    ) -> Result<RSP, Error> {
        self.req(Method::GET, path, "", query_params, true).await
    }

    pub async fn post<RSP: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &str,
    ) -> Result<RSP, Error> {
        self.req(Method::POST, path, body, (), true).await
    }
}

impl AsyncRest for HuobiSwapAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    /* public api */
    async fn server_time(&self) -> Result<u64, Error> {
        let rsp = self
            .client
            .request(Method::GET, self.base_url.join("api/v1/timestamp")?)
            .send()
            .await?
            .json::<Rsp>()
            .await?;
        Ok(rsp.ts.unwrap())
    }
    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let rsp = self.markets().await?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }
    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let req = TickerReq {
            contract_code: None,
            business_type: Some(BUSINESS_TYPE.to_owned()),
        };
        let rsp: Vec<TickerRsp> = self.get(MARKET, req).await?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }
    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let rsp: Vec<FundingRateRsp> = self.get(FUNDING_RATE, ()).await?;
        let periods = self.funding_period().await?;
        let mut periods = periods
            .into_iter()
            .map(|p| (p.contract_code, p.settle_period as u8))
            .collect::<FxHashMap<_, _>>();
        rsp.into_iter()
            .map(|f| {
                let p = periods.remove(&f.contract_code).unwrap_or(8);
                let f: Funding = Funding {
                    exchange: EXCHANGE,
                    symbol: f.contract_code.0,
                    funding_rate: f.funding_rate,
                    next_funding_at: DateTime::from_timestamp_millis(f.funding_time as i64)
                        .unwrap_or_default()
                        .naive_utc(),
                    funding_interval_hours: p,
                    next_funding_predict: None,
                };
                Ok(f)
            })
            .collect()
    }
    /* private api */
    async fn get_user_id(&self) -> Result<u64, Error> {
        HuobiSpotAsyncRest::new(self.config.clone())
            .get_user_id()
            .await
    }
    async fn get_account(&self) -> Result<Account, Error> {
        let rsp: [AccountRsp; 1] = self.post(ACCOUNT_INFO, "").await?;
        let [rsp] = rsp;
        Ok(rsp.into())
    }
    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let rsp: Vec<PositionRsp> = self.post(POSITION_INFO, "").await?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }
    async fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let req = OrdersReq::new(None);
        let rsp: OrderRsp = self.post(OPEN_ORDERS, &sonic_rs::to_string(&req)?).await?;
        Ok(rsp.orders.into_iter().map(Into::into).collect())
    }
    async fn is_dual_side(&self) -> Result<bool, Error> {
        let req = AccountReq::default();
        let rsp: PositionModeRsp = self.get_signed(POSITION_SIDE, req).await?;
        Ok(rsp.is_dual_side())
    }
    async fn post_order(
        &self,
        order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = PlaceOrderReq::from(
            &order,
            params
                .ok_or_else(|| Error::new("post order params can't be empty"))?
                .leverage,
        )?;
        let rsp: PlaceOrderRsp = self.post(ORDER, &sonic_rs::to_string(&req)?).await?;
        let mut order = order;
        order.order_id = rsp.order_id_str;
        Ok(order)
    }
    async fn cancel_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        let req = OrderReq::new(symbol, order_id);
        let _: EmptyRsp = self.post(CANCEL_ORDER, &sonic_rs::to_string(&req)?).await?;
        Ok(())
    }
    async fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        HuobiSpotRest::new(self.config.clone()).transfer(transfer)
    }
}
