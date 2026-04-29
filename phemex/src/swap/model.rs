#![allow(dead_code)]

use super::prelude::*;
use crate::PhemexSwapRest;
use ex_core::{
    Account, ExConfig, Order, OrderType, PosSide, PostOrderParams, RawValue, Side, Symbol,
    TimeInForce, TriggerPrice,
};
use hmac::Mac;
use once_cell::sync::Lazy;
use regex::Regex;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fmt::Debug;
use std::fmt::{self, Display, Formatter};
use std::hash::Hash;
use std::io::{Error, ErrorKind};
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

#[allow(dead_code)]
pub struct RequestReq<'a, R>
where
    R: Serialize + Default,
{
    pub method: &'static str,
    pub path: &'a str,
    pub body: R,
    pub query_string: &'a str,
    pub required_auth: bool,
}

impl<R> Default for RequestReq<'_, R>
where
    R: Serialize + Default,
{
    fn default() -> Self {
        Self {
            method: "GET",
            path: "",
            body: R::default(),
            query_string: "",
            required_auth: true,
        }
    }
}

#[derive(Copy, Clone, PartialEq, Serialize, Deserialize, Debug)]
pub enum PhemexSide {
    Buy,
    Sell,
}

impl Into<Side> for PhemexSide {
    fn into(self) -> Side {
        match self {
            PhemexSide::Buy => Side::Buy,
            PhemexSide::Sell => Side::Sell,
        }
    }
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct FundingRateReq {
    pub symbol: FundingRateSymbol,
    pub start: Option<u64>,
    pub end: Option<u64>,
    pub limit: i32,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct FundingRateSymbol {
    pub prefix: String,
    pub symbol: PhemexSymbol,
    pub suffix: String,
}
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default)]
pub enum PhemexTimeEnforce {
    /// 全部成交为止
    ImmediateOrCancel,
    /// 立即成交，其余部分取消
    #[default]
    GoodTillCancel,
    /// 全部成交否则全部撤销
    FillOrKill,
    /// 被动挂单，不吃单
    PostOnly,
}
#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
pub enum PhemexOrderType {
    Market,
    Limit,
    Stop,
    StopLimit,
    MarketIfTouched,
    LimitIfTouched,
}
impl Into<OrderType> for PhemexOrderType {
    fn into(self) -> OrderType {
        match self {
            PhemexOrderType::Market => OrderType::Market,
            PhemexOrderType::Limit => OrderType::Limit,
            PhemexOrderType::MarketIfTouched => OrderType::Market,
            PhemexOrderType::LimitIfTouched => OrderType::Limit,
            PhemexOrderType::Stop => OrderType::Market,
            PhemexOrderType::StopLimit => OrderType::Limit,
        }
    }
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "lowercase")]
pub enum OffSet {
    Open,
    Close,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Debug)]
pub enum PhemexPosSide {
    #[default]
    Long,
    Short,
    Merged,
}
impl Into<PosSide> for PhemexPosSide {
    fn into(self) -> PosSide {
        match self {
            PhemexPosSide::Long => PosSide::Long,
            PhemexPosSide::Merged => PosSide::Long,
            PhemexPosSide::Short => PosSide::Short,
        }
    }
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PlaceOrderReq {
    pub symbol: String,
    pub cl_ord_id: Option<String>,
    pub pos_side: PhemexPosSide,
    pub side: PhemexSide,
    pub order_qty_rq: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_type: Option<OrderType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_rp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_force: Option<PhemexTimeEnforce>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduce_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_profit_rp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_loss_rp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tp_trigger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sl_trigger: Option<String>,
}

pub fn generate_symbol(symbol: String) -> Result<String, Error> {
    assert!(symbol.len() >= 5, "wrong symbol");
    let exchange_info: HashMap<String, PerpProduct> = GET_PRODUCT_INFO.perp_products_map.clone();
    let found_key = exchange_info
        .keys()
        .find(|key| {
            if key.starts_with('u') {
                if let Some(remaining) = key.strip_prefix('u') {
                    let remaining = remaining.trim_start_matches(|c: char| c.is_numeric());
                    return remaining.starts_with(&symbol) && remaining.ends_with(&symbol);
                }
            }
            key.starts_with(&symbol) && key.ends_with(&symbol)
        })
        .map(|key| key.to_owned());
    let res = match found_key {
        Some(key) => exchange_info.get(&key),
        None => None,
    };
    let target_symbol = match res {
        Some(res) => res.symbol.to_owned(),
        None => return Err(Error::new(ErrorKind::Other, "Symbol not found")),
    };
    Ok(target_symbol)
}
impl PlaceOrderReq {
    pub fn from(order: &Order, params: Option<PostOrderParams>) -> Result<Self, common::Error> {
        let param = params.ok_or_else(|| common::Error::new("missing params"))?;
        let (tp_price, tp_type) = match param.take_profit.as_ref() {
            Some(t) => {
                let (price, typ) = match t.trigger_price {
                    TriggerPrice::MarkPrice(price) => {
                        (price.to_string(), String::from("ByMarkPrice"))
                    }
                    TriggerPrice::ContractPrice(price) => {
                        (price.to_string(), String::from("LastPrice"))
                    }
                };
                (Some(price), Some(typ))
            }
            None => (None, None),
        };
        let (sl_price, sl_type) = match param.stop_loss.as_ref() {
            Some(t) => {
                let (price, typ) = match t.trigger_price {
                    TriggerPrice::MarkPrice(price) => {
                        (price.to_string(), String::from("ByMarkPrice"))
                    }
                    TriggerPrice::ContractPrice(price) => {
                        (price.to_string(), String::from("LastPrice"))
                    }
                };
                (Some(price), Some(typ))
            }
            None => (None, None),
        };

        let tf = match order.time_in_force {
            TimeInForce::FOK => PhemexTimeEnforce::FillOrKill,
            TimeInForce::IOC => PhemexTimeEnforce::ImmediateOrCancel,
            TimeInForce::GTC => PhemexTimeEnforce::GoodTillCancel,
            TimeInForce::MakerOnly => PhemexTimeEnforce::PostOnly,
        };

        let side = match order.side {
            Side::Buy => PhemexSide::Buy,
            Side::Sell => PhemexSide::Sell,
        };
        let symbol = PhemexSymbol(order.symbol.clone()).to_string();
        let symbol = match generate_symbol(symbol) {
            Ok(symbol) => symbol,
            Err(err) => {
                println!("Error: {}", err);
                return Err(common::Error::new("symbol generation failed"));
            }
        };
        let pos_side = match order.position_side {
            PosSide::Long => PhemexPosSide::Long,
            PosSide::Short => PhemexPosSide::Short,
        };

        Ok(Self {
            symbol,
            cl_ord_id: order.custom_order_id.clone(),
            side,
            order_qty_rq: Some(order.amount.to_string()),
            order_type: Some(order.typ),
            price_rp: Some(order.price.unwrap_or(Decimal::ZERO).to_string()),
            time_force: Some(tf),
            reduce_only: Some(order.reduce_only),
            pos_side,
            take_profit_rp: tp_price,
            tp_trigger: tp_type,
            stop_loss_rp: sl_price,
            sl_trigger: sl_type,
        })
    }
}
#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LeverageReq {
    symbol: PhemexSymbol,
    pub long_leverage_rr: String,
    pub short_leverage_rr: String,
}
impl LeverageReq {
    pub fn new(pair: Symbol, leverage: u8) -> Self {
        Self {
            symbol: PhemexSymbol(pair),
            long_leverage_rr: leverage.to_string(),
            short_leverage_rr: leverage.to_string(),
            //这里默认是双向持仓的杠杆设置,所以在设置杠杆之前要确认这个交易品种是双向持仓
        }
    }
}
impl Default for LeverageReq {
    fn default() -> LeverageReq {
        Self {
            symbol: PhemexSymbol(Symbol::default()),
            long_leverage_rr: "5".to_string(),
            short_leverage_rr: "5".to_string(),
            //默认是5倍杠杆
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct PlaceOrderRsp {
    pub action_time_ns: u64,
    pub biz_error: u32,
    pub cl_ord_id: Option<String>,
    pub closed_pnl_rv: String,
    pub closed_size_rq: String,
    pub cum_qty_rq: String,
    pub cum_value_rv: String,
    pub display_qty_rq: String,
    pub exec_inst: String,
    pub exec_status: String,
    pub leaves_qty_rq: String,
    pub leaves_value_rv: String,
    pub ord_status: String,
    #[serde(rename = "orderID")]
    pub order_id: String,
    pub order_qty_rq: String,
    pub order_type: String,
    pub peg_offset_value_rp: String,
    pub peg_price_type: String,
    pub price_rp: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduce_only: Option<bool>,
    pub side: String,
    pub stop_direction: String,
    pub stop_px_rp: String,
    pub symbol: String,
    pub time_in_force: String,
    pub transact_time_ns: u64,
    pub trigger: String,
}
pub fn generate_signature(
    path: &str,
    query_string: &str,
    body: &str,
    expiry: &str,
    secret: &[u8],
) -> String {
    let s: String = if query_string.is_empty() {
        format!("{path}{expiry}{body}")
    } else {
        format!("{path}{query_string}{expiry}{body}")
    };
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(secret).unwrap();
    mac.update(s.as_bytes());
    let digest = mac.finalize().into_bytes();
    hex::encode(digest)
}
#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Rsp {
    pub code: Option<i32>,
    pub msg: Option<String>,
    pub data: Option<RawValue>,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
pub struct PhemexSymbol(pub Symbol);

impl Display for PhemexSymbol {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            self.0.base.to_uppercase(),
            self.0.quote.to_string().to_uppercase()
        )
    }
}
impl Serialize for PhemexSymbol {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        String::serialize(&self.to_string(), serializer)
    }
}

#[derive(Clone, Debug)]
pub struct ProductInfo {
    pub currencies_map: HashMap<String, CurrencyData>,
    pub products_map: HashMap<String, ProductPair>,
    pub perp_products_map: HashMap<String, PerpProduct>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PerpProduct {
    pub symbol: String,
    pub code: u32,
    #[serde(rename = "type")]
    pub pair_type: String,
    pub display_symbol: String,
    pub index_symbol: String,
    pub mark_symbol: String,
    pub funding_rate_symbol: String,
    pub funding_rate_8h_symbol: String,
    pub contract_underlying_assets: String,
    pub settle_currency: String,
    pub tick_size: String,
    pub quote_currency: String,
    pub price_scale: u32,
    pub ratio_scale: u32,
    pub price_precision: u8,
    pub base_currency: String,
    pub description: String,
    pub status: String,
    pub tip_order_qty: u32,
    pub list_time: u64,
    pub major_symbol: bool,
    pub default_leverage: String,
    pub funding_interval: u32,
    pub max_leverage: u32,
    pub leverage_margin: u32,
    pub max_order_qty_rq: String,
    pub max_price_rp: String,
    pub min_order_value_rv: String,
    pub min_price_rp: String,
    pub qty_precision: u8,
    pub qty_step_size: String,
    pub tip_order_qty_rq: String,
    pub max_open_pos_leverage: f64,
}
impl Into<Market> for PerpProduct {
    fn into(self) -> Market {
        let base_symbol = get_base_symbol(&self.base_currency);
        let tick_size = Decimal::from_str(&self.tick_size).unwrap_or(Decimal::ZERO);
        let amount_size = Decimal::from_str(&self.min_order_value_rv).unwrap_or(Decimal::ZERO);
        let min_price_rp = Decimal::from_str(&self.min_price_rp).unwrap_or(Decimal::ZERO);
        let max_price_rp = Decimal::from_str(&self.max_price_rp).unwrap_or(Decimal::ZERO);
        let _min_order_value_rv =
            Decimal::from_str(&self.min_order_value_rv).unwrap_or(Decimal::ZERO);
        let max_qty = Decimal::from_str(&self.max_order_qty_rq).unwrap_or(Decimal::ZERO);
        Market {
            exchange: Exchange::PhemexSwap,
            symbol: Symbol::new(&base_symbol),
            base_asset: self.settle_currency,
            quote_asset: self.qty_step_size,
            tick_size,
            amount_size,
            price_precision: self.price_precision,
            amount_precision: self.qty_precision,
            min_qty: amount_size,
            max_qty,
            min_notional: min_price_rp,
            max_notional: max_price_rp,
        }
    }
}
pub fn get_base_symbol(input: &str) -> String {
    let re = Regex::new(r"\b[A-Z]+\b").unwrap();
    re.find(input)
        .map_or(String::new(), |mat| mat.as_str().to_string())
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProductPair {
    pub base_currency: Option<String>,
    pub base_qty_precision: Option<u32>,
    pub base_tick_size: Option<String>,
    pub base_tick_size_ev: Option<u64>,
    pub buy_price_upper_limit_pct: Option<u32>,
    pub code: u32,
    pub default_maker_fee: Option<String>,
    pub default_maker_fee_er: Option<u64>,
    pub default_taker_fee: Option<String>,
    pub default_taker_fee_er: Option<u64>,
    pub description: String,
    pub display_symbol: String,
    pub ieo_init_duration_ms: Option<u64>,
    pub ieo_open_price_ep: Option<u64>,
    pub list_time: u64,
    pub max_base_order_size: Option<String>,
    pub max_base_order_size_ev: Option<u64>,
    pub max_order_value: Option<String>,
    pub max_order_value_ev: Option<u64>,
    pub min_order_value: Option<String>,
    pub min_order_value_ev: Option<u64>,
    pub price_precision: u32,
    pub price_scale: u32,
    pub quote_currency: String,
    pub quote_qty_precision: Option<u32>,
    pub quote_tick_size: Option<String>,
    pub quote_tick_size_ev: Option<u64>,
    pub ratio_scale: u32,
    pub sell_price_lower_limit_pct: Option<u32>,
    pub status: String,
    pub symbol: String,
    pub tip_order_qty: u64,
    pub leverage: Option<u32>,
    pub r#type: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct CurrencyData {
    pub currency: String,
    pub name: String,
    pub code: u32,
    #[serde(rename = "valueScale")]
    pub value_scale: u32,
    #[serde(rename = "minValueEv")]
    pub min_value_ev: u64,
    #[serde(rename = "maxValueEv")]
    pub max_value_ev: u64,
    #[serde(rename = "needAddrTag")]
    pub need_addr_tag: u32,
    pub status: String,
    #[serde(rename = "displayCurrency")]
    pub display_currency: String,
    #[serde(rename = "inAssetsDisplay")]
    pub in_assets_display: u32,
    pub perpetual: u32,
    #[serde(rename = "stableCoin")]
    pub stable_coin: u32,
    #[serde(rename = "assetsPrecision")]
    pub assets_precision: Option<u32>,
}

pub static GET_PRODUCT_INFO: Lazy<ProductInfo> = Lazy::new(|| {
    let json_data = PhemexSwapRest::new(ExConfig::default())
        .get_product_info()
        .unwrap();
    let parsed_data: Value = serde_json::from_str(&json_data).unwrap();
    let currencies_data = parsed_data["data"]["currencies"].as_array().unwrap();
    let products_data = parsed_data["data"]["products"].as_array().unwrap();
    let perp_products = parsed_data["data"]["perpProductsV2"].as_array().unwrap();
    let mut currencies_map: HashMap<String, CurrencyData> = HashMap::new();
    let mut products_map: HashMap<String, ProductPair> = HashMap::new();
    let mut perp_products_map: HashMap<String, PerpProduct> = HashMap::new();
    for currency_data in currencies_data {
        let currency: CurrencyData = serde_json::from_value(currency_data.clone()).unwrap();
        currencies_map.insert(currency.currency.clone(), currency);
    }

    for product_data in products_data {
        let symbol: ProductPair = serde_json::from_value(product_data.clone()).unwrap();
        products_map.insert(symbol.symbol.clone(), symbol);
    }
    for perp_product_data in perp_products {
        let symbol: PerpProduct = serde_json::from_value(perp_product_data.clone()).unwrap();
        perp_products_map.insert(symbol.symbol.clone(), symbol);
    }
    ProductInfo {
        currencies_map,
        products_map,
        perp_products_map,
    }
});
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct QueryPositionReq {
    #[serde(default = "default_currency")]
    pub currency: String,
}

pub fn default_currency() -> String {
    "USDT".to_string()
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PositionResp {
    #[serde(rename = "accountID")]
    pub account_id: u64,
    pub symbol: String,
    pub currency: String,
    pub side: String,
    pub position_status: String,
    pub leverage_rr: String,
    pub init_margin_req_rr: String,
    pub maint_margin_req_rr: String,
    pub risk_limit_rv: String,
    pub size_rq: String,
    pub value_rv: String,
    pub avg_entry_price_rp: String,
    pub pos_cost_rv: String,
    pub assigned_pos_balance_rv: String,
    pub bankrupt_comm_rv: String,
    pub bankrupt_price_rp: String,
    pub position_margin_rv: String,
    pub liquidation_price_rp: String,
    pub deleverage_percentile_rr: String,
    pub buy_value_to_cost_rr: String,
    pub sell_value_to_cost_rr: String,
    pub mark_price_rp: String,
    pub mark_value_ev: i32,
    pub un_realised_pos_loss_ev: i32,
    pub estimated_ord_loss_rv: String,
    pub used_balance_rv: String,
    pub take_profit_ep: i32,
    pub stop_loss_ep: i32,
    pub cum_closed_pnl_rv: String,
    pub cum_funding_fee_rv: String,
    pub cum_transact_fee_rv: String,
    pub realised_pnl_ev: i32,
    pub un_realised_pnl_rv: String,
    pub cum_realised_pnl_ev: i32,
    pub term: i32,
    pub last_term_end_time_ns: i64,
    pub last_funding_time_ns: i64,
    pub cur_term_realised_pnl_rv: String,
    pub exec_seq: u64,
    pub pos_side: String,
    pub pos_mode: String,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AccountResp {
    #[serde(rename = "userID")]
    user_id: u64,
    account_id: u64,
    currency: String,
    account_balance_rv: Decimal,
    total_used_balance_rv: Decimal,
    bonus_balance_rv: Decimal,
}
impl AccountResp {
    pub fn convert(self, all_coin_list: Vec<PositionResp>) -> Account {
        let mut unrealized_pnl = Decimal::new(0, 0);
        for item in all_coin_list {
            if item.size_rq != "0" {
                match Decimal::from_str(&item.un_realised_pnl_rv) {
                    Ok(decimal) => {
                        unrealized_pnl += decimal;
                    }
                    Err(err) => {
                        println!("Failed to convert size_rq to Decimal: {:?}", err);
                    }
                }
            }
        }
        Account {
            exchange: EXCHANGE,
            balance: self.account_balance_rv,
            available_balance: self.account_balance_rv - self.total_used_balance_rv,
            max_withdraw: self.account_balance_rv - self.total_used_balance_rv,
            frozen_balance: Decimal::new(0, 0),
            unrealized_pnl,
            margin_balance: Decimal::new(0, 0),
            assets: Vec::new(),
        }
    }
}
#[derive(Debug, Deserialize, Serialize)]
pub struct PositionsResp {
    pub account: AccountResp,
    pub positions: Vec<PositionResp>,
}
#[derive(Debug, Deserialize, Serialize)]
pub struct OrderReq {
    pub symbol: String,
    #[serde(rename = "orderID")]
    pub order_id: String,
    #[serde(rename = "posSide")]
    pub pos_side: PhemexPosSide,
}
impl OrderReq {
    pub fn new(symbol: Symbol, order_id: String, pos_side: PosSide) -> Self {
        let side = match pos_side {
            PosSide::Long => PhemexPosSide::Long,
            PosSide::Short => PhemexPosSide::Short,
        };
        let phemex_symbol = generate_symbol(PhemexSymbol(symbol).to_string()).unwrap_or_default();
        Self {
            symbol: phemex_symbol,
            order_id,
            pos_side: side,
        }
    }
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CancelOrderRsp {
    pub biz_error: u32,
    #[serde(rename = "orderID")]
    pub order_id: String,
    pub cl_ord_id: Option<String>,
    pub symbol: String,
    pub side: String,
    pub action_time_ns: u64,
    pub transact_time_ns: u64,
    pub order_type: String,
    pub price_rp: String,
    pub order_qty_rq: String,
    pub display_qty_rq: String,
    pub time_in_force: String,
    pub closed_pnl_rv: String,
    pub closed_size_rq: String,
    pub cum_qty_rq: String,
    pub cum_value_rv: String,
    pub leaves_qty_rq: String,
    pub leaves_value_rv: String,
    pub stop_direction: String,
    pub stop_px_rp: String,
    pub trigger: String,
    pub peg_offset_value_rp: String,
    pub peg_offset_proportion_rr: String,
    pub exec_status: String,
    pub peg_price_type: String,
    pub ord_status: String,
    pub exec_inst: String,
    pub take_profit_rp: String,
    pub stop_loss_rp: String,
    pub sl_px_rp: String,
    pub tp_px_rp: String,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub enum PhemexPosMode {
    OneWay,
    Hedged,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SetModeReq {
    symbol: String,
    #[serde(rename = "targetPosMode")]
    mode: PhemexPosMode,
}
impl SetModeReq {
    pub fn new(symbol: String, is_dual_side: bool) -> Self {
        let mode = if is_dual_side {
            PhemexPosMode::Hedged
        } else {
            PhemexPosMode::OneWay
        };
        Self { symbol, mode }
    }
}

#[derive(Serialize, Deserialize, Default, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
pub enum InstType {
    #[default]
    Swap,
    Spot,
}
impl InstType {
    #[inline]
    pub fn _is_spot(self) -> bool {
        matches!(self, Self::Spot)
    }
    #[inline]
    pub fn exchange(self) -> Exchange {
        match self {
            Self::Swap => Exchange::PhemexSwap,
            Self::Spot => Exchange::PhemexSwap,
        }
    }
}
impl std::fmt::Display for InstType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", serde_plain::to_string(self).unwrap())
    }
}
impl From<Exchange> for InstType {
    fn from(value: Exchange) -> Self {
        match value {
            Exchange::PhemexSwap => Self::Swap,
            _ => unreachable!("{value:?}"),
        }
    }
}
#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum WsEvent {
    Subscribe,
    Unsubscribe,
    #[serde(rename = "user.auth")]
    Login,
    Error,
    /// 订阅每个私有 WebSocket 频道的最大连接数为 20 个
    /// 当链接数量有更新时，平台将向有订阅该频道的 WebSocket 连接发channel-conn-count的消息同步链接数量
    /// 当超出限制时，一般最新订阅的链接会收到拒绝。用户会先收到平时的订阅成功信息然后收到channel-conn-count-error消息
    #[serde(rename = "channel-conn-count")]
    ConnCount,
    #[serde(rename = "channel-conn-count-error")]
    ConnCountError,
}

#[derive(Serialize, Debug)]
pub struct WsLoginParams {
    pub method: WsEvent,
    pub params: Vec<String>,
    pub id: u64,
}
impl WsLoginParams {
    pub fn generate_req(&self) -> String {
        let method = sonic_rs::to_string(&self.method).unwrap();
        let way = "API".to_string();
        let key = &self.params[1];
        let token = &self.params[2];
        let expiry = u64::from_str(&self.params[3]).unwrap();
        let request = format!(
            r#"{{"method": {}, "params": ["{}","{}","{}",{}],"id":{}}}"#,
            method, way, key, token, expiry, self.id
        );
        request
    }
}
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
pub enum Channel {
    Login,
    #[serde(rename = "orderbook_p.subscribe")]
    Tickers,
    #[serde(rename = "orderbook_p.unsubscribe")]
    UnSubTickers,
    #[serde(rename = "aop_p.subscribe")]
    Orders,
    #[serde(rename = "aop_p.unsubscribe")]
    UnSubOrders,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WsLoginArg {
    pub msg: String,
    pub api_key: String,
    pub token: String,
    pub expiry: String,
}

#[allow(dead_code)]
fn ws_signature(api_key: String, secret: &[u8], expiry: String) -> String {
    let s: String = format!("{api_key}{expiry}");
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(secret).unwrap();
    mac.update(s.as_bytes());
    let digest = mac.finalize().into_bytes();
    hex::encode(digest)
}

impl WsLoginParams {
    #[allow(dead_code)]
    pub fn new(conf: &ExConfig) -> Self {
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("Failed to get duration since UNIX epoch");
        let expiry = (epoch.as_secs() + 300).to_string();
        let signature = ws_signature(conf.key.clone(), conf.secret.as_bytes(), expiry.clone());
        let arg = vec!["API".to_string(), conf.key.to_string(), signature, expiry];
        Self {
            method: WsEvent::Login,
            params: arg,
            id: 6666u64,
        }
    }
}
#[derive(Serialize, Deserialize, Debug)]
pub struct ErrorRes {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct WsResp {
    pub error: Option<ErrorRes>, // 使用 Option 和 serde_json::Value 表示可选值
    pub id: Option<u32>,
    pub result: Option<ResultStatus>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ResultStatus {
    pub status: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct SubscribeParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<PhemexSymbol>,
}
#[derive(Serialize, Debug, Deserialize)]
pub struct WsReq {
    pub method: Channel,
    pub params: Vec<SubscribeParams>,
    pub id: u32,
}

#[derive(Serialize, Debug, Deserialize)]
pub struct TickerData {
    pub last: String,
    pub symbol: String,
    pub timestamp: u64,
}

#[derive(Serialize, Debug, Deserialize)]
pub struct PhemexTicker {
    #[serde(rename = "tick")]
    pub ticker: TickerData,
}
#[derive(Serialize, Debug, Deserialize)]
pub struct PhemexPosition {
    #[serde(rename = "tick")]
    pub ticker: TickerData,
}

#[derive(Serialize, Debug, Deserialize)]
pub enum Event {
    #[serde(rename = "incremental")]
    IncrementalDepth {
        depth: u32,
        orderbook_p: OrderBook,
        sequence: u64,
        symbol: String,
        timestamp: u64,
    },
    #[serde(rename = "index_market24h")]
    IndexMarket24h {
        index_market24h: IndexMarket24h,
        timestamp: u64,
    },
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DepthSnapShot {
    depth: u32,
    pub orderbook_p: OrderBook,
    sequence: u64,
    pub symbol: String,
    pub timestamp: u64,
    r#type: String,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DepthIncremental {
    depth: u32,
    pub orderbook_p: OrderBook,
    sequence: u64,
    pub symbol: String,
    pub timestamp: u64,
    r#type: String,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct OrderBook {
    pub asks: Vec<[String; 2]>,
    pub bids: Vec<[String; 2]>,
}
#[derive(Debug)]
pub struct OrderBookManager {
    pub asks: BTreeMap<Decimal, Decimal>,
    pub bids: BTreeMap<Decimal, Decimal>,
}
impl OrderBookManager {
    pub fn new() -> Self {
        Self {
            asks: BTreeMap::new(),
            bids: BTreeMap::new(),
        }
    }
    pub fn update(&mut self, data: OrderBook) {
        for ask in data.asks {
            let price = ask[0].parse().unwrap();
            let amount: Decimal = ask[1].parse().unwrap();
            if amount.is_zero() {
                self.asks.remove(&price);
            } else {
                self.asks.insert(price, amount);
            }
        }
        for bid in data.bids {
            let price: Decimal = bid[0].parse().unwrap();
            let amount: Decimal = bid[1].parse().unwrap();
            if amount.is_zero() {
                self.bids.remove(&price);
            } else {
                self.bids.insert(price, amount);
            }
        }
    }
    fn get_asks(&self) -> Vec<(Decimal, Decimal)> {
        self.asks
            .iter()
            .map(|(&price, &amount)| (price, amount))
            .collect()
    }

    fn get_bids(&self) -> Vec<(Decimal, Decimal)> {
        self.bids
            .iter()
            .map(|(&price, &amount)| (price, amount))
            .collect()
    }
    pub fn from(&self, symbol: Symbol, time_stamp: u64, multiplier: i64) -> BookTicker {
        let asks = self.get_asks();
        let bids = self.get_bids();

        BookTicker {
            remote_time_ms: time_stamp,
            local_time_ns: common::time_ns(),
            exchange: Exchange::PhemexSwap,
            symbol,
            bid_price: bids
                .first()
                .map(|&(price, _)| price)
                .unwrap_or(Decimal::ZERO)
                / Decimal::new(multiplier, 0),
            bid_qty: bids
                .first()
                .map(|&(_, amount)| amount)
                .unwrap_or(Decimal::ZERO)
                * Decimal::new(multiplier, 0),
            ask_price: asks
                .first()
                .map(|&(price, _)| price)
                .unwrap_or(Decimal::ZERO)
                / Decimal::new(multiplier, 0),
            ask_qty: asks
                .first()
                .map(|&(_, amount)| amount)
                .unwrap_or(Decimal::ZERO)
                * Decimal::new(multiplier, 0),
        }
    }
}

#[derive(Serialize, Debug, Deserialize)]
pub struct IndexMarketData {
    pub index_market24h: IndexMarket24h,
}

#[derive(Serialize, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexMarket24h {
    high_ep: u64,
    last_ep: u64,
    low_ep: u64,
    open_ep: u64,
    symbol: String,
}
#[derive(Serialize, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Accounts {
    account_balance_rv: String,
    #[serde(rename = "accountID")]
    account_id: u64,
    bonus_balance_rv: String,
    currency: String,
    #[serde(rename = "totalUsedBalanceRv")]
    total_used_balance_rv: String,
    #[serde(rename = "userID")]
    user_id: u64,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct OrdersData {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<u64>,
    #[serde(rename = "type")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typ: Option<MsgType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orders_p: Vec<PhemexOrder>,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
pub enum MsgType {
    #[serde(rename = "snapshot")]
    Snapshot,
    #[serde(rename = "incremental")]
    Incremental,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PhemexOrder {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_time_ns: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_seq: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ap_rp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bonus_changed_amount_rv: Option<String>,
    pub bp_rp: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cl_ord_id: Option<String>,
    pub closed_pnl_rv: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cum_fee_rv: Option<String>,
    pub cum_qty: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cum_value_rv: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_acc_balance_rv: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_assigned_pos_balance_rv: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_bonus_balance_rv: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_leverage_rr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_pos_side: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_pos_size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_pos_term: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_pos_value_rv: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_risk_limit_rv: Option<String>,
    pub currency: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cxl_rej_reason: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_qty: Option<String>,
    pub exec_fee_rv: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exec_id: Option<String>,
    pub exec_price_rp: Decimal, //实际成交价格
    pub exec_qty: Decimal,      //实际成交数量
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exec_seq: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exec_status: Option<String>,
    pub exec_value_rv: Decimal,
    pub fee_rate_rr: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaves_qty: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaves_value_rv: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub ord_status: PhemexOrderStatus,
    pub ord_type: PhemexOrderType,
    pub order_i_d: String,
    pub order_qty: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peg_offset_value_rp: Option<String>,
    pub pos_side: PhemexPosSide,
    pub price_rp: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related_pos_term: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related_req_num: Option<u64>,
    pub side: PhemexSide,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sl_trigger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_loss_rp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_px_rp: Option<String>,
    pub symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_profit_rp: Option<String>,
    pub time_in_force: PhemexTimeEnforce,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tp_trigger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trade_type: Option<String>,
    pub transact_time_ns: u64,
    pub user_i_d: u64,
}

#[derive(Deserialize, Clone, Debug, Serialize)]
pub enum PhemexOrderStatus {
    New,
    PartiallyFilled,
    Untriggered,
    Filled,
    Canceled,
    Deactivated,
    Rejected,
    Created,
}

impl Into<OrderState> for PhemexOrderStatus {
    fn into(self) -> OrderState {
        match self {
            PhemexOrderStatus::New => OrderState::New,
            PhemexOrderStatus::Created => OrderState::New,
            PhemexOrderStatus::PartiallyFilled => OrderState::PartiallyFilled,
            PhemexOrderStatus::Filled => OrderState::Filled,
            PhemexOrderStatus::Canceled => OrderState::Cancelled,
            PhemexOrderStatus::Untriggered => OrderState::Cancelled,
            PhemexOrderStatus::Deactivated => OrderState::Cancelled,
            PhemexOrderStatus::Rejected => OrderState::Cancelled,
        }
    }
}
#[derive(Debug)]
pub struct SymbolInfo {
    pub symbol: String,
    pub multiplier: i64,
}

pub fn extract_symbol_info(input: &str) -> Option<SymbolInfo> {
    // 检查输入是否以 "u" 开头
    if input.starts_with('u') {
        let re = Regex::new(r"^u(\d+)([A-Z]+)USDT$").unwrap();
        if let Some(caps) = re.captures(input) {
            let multiplier = caps.get(1)?.as_str().parse::<i64>().ok()?;
            let symbol = caps.get(2)?.as_str().to_string();
            return Some(SymbolInfo { symbol, multiplier });
        }
    } else if input.ends_with("USDT") {
        let symbol = input.strip_suffix("USDT")?.to_string();
        return Some(SymbolInfo {
            symbol,
            multiplier: 1,
        });
    }
    None
}

impl Into<Order> for PhemexOrder {
    fn into(self) -> Order {
        let symbol_info: Option<SymbolInfo> = extract_symbol_info(&self.symbol);
        let (symbol, multiplier) = match symbol_info {
            Some(info) => (info.symbol, info.multiplier),
            None => ("UNKNOWN".to_string(), 0),
        };
        let time_in_force = match self.time_in_force {
            PhemexTimeEnforce::ImmediateOrCancel => TimeInForce::IOC,
            PhemexTimeEnforce::GoodTillCancel => TimeInForce::GTC,
            PhemexTimeEnforce::FillOrKill => TimeInForce::FOK,
            PhemexTimeEnforce::PostOnly => TimeInForce::MakerOnly,
        };
        Order {
            exchange: Exchange::PhemexSwap,
            symbol: Symbol::new(&symbol),
            side: self.side.into(),
            price: Some(self.price_rp / Decimal::new(multiplier, 0)),
            amount: self.order_qty * Decimal::new(multiplier, 0),
            position_side: self.pos_side.into(),
            reduce_only: false, //没找到这个字段,暂且先这样写吧
            typ: self.ord_type.into(),
            time_in_force,
            order_id: self.order_i_d,
            custom_order_id: None,
            user_id: self.user_i_d,
            state: self.ord_status.into(),
            filled_amount: self.cum_qty * Decimal::new(multiplier, 0),
            avg_price: self.bp_rp.unwrap_or_default(), //??
            last_amount: self.exec_qty * Decimal::new(multiplier, 0),
            last_price: self.exec_price_rp / Decimal::new(multiplier, 0),
            pnl: self.closed_pnl_rv,
            fee: -self.exec_fee_rv,
            fee_ccy: self.currency,
            trade_ns: (self.transact_time_ns / 1000000) as i64,
            ..Default::default()
        }
    }
}
