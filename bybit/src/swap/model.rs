#![allow(dead_code)]

use super::GET_SPOT_INFO;
use chrono::DateTime;
use common::Error;
use ex_core::{
    Account, Asset, BookTicker, ExConfig, Exchange, Market, Order, OrderState, OrderType, PosSide,
    Position, PostOrderParams, QuoteCcy, RawValue, Side, Symbol, TimeInForce, TriggerPrice,
};
use hex;
use hmac::{Hmac, Mac};
use once_cell::sync::Lazy;
use regex::Regex;
pub use reqwest::Method;
use ring::hmac as rhmac;
use rust_decimal::Decimal;
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::HashMap;
use std::time::SystemTime;
use std::{fmt::Debug, str::FromStr};

use crate::BybitSwapRest;

#[derive(Serialize, Debug)]
pub struct CancelReq {
    pub category: CategoryType,
    pub symbol: String,
    #[serde(rename = "orderId")]
    pub order_id: String,
}
#[derive(Serialize, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CategoryType {
    #[default]
    Linear,
    Spot,
    Inverse,
    Option,
}

pub struct ProductInfo {
    pub remote_and_remote: HashMap<BybitSymbol, ByBitMarket>,
    pub base_and_remote: HashMap<Symbol, ByBitMarket>, //例如 BTCUSDT:BTC的详细信息,1000PEPEUSDT对应PEPE的详细信息  //例如 BTC:1,PEPE:1000
}
#[warn(dead_code)]
pub fn _find_multiplier(base_coin: &str) -> i64 {
    let re = Regex::new(r"^(\d+)?([A-Z]+)$").unwrap();
    if let Some(caps) = re.captures(base_coin) {
        if let Some(multiplier_str) = caps.get(1) {
            multiplier_str.as_str().parse::<i64>().unwrap_or(1)
        } else {
            1
        }
    } else {
        1
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_multiplier() {
        assert_eq!(_find_multiplier("1000PEPE"), 1000);
        assert_eq!(_find_multiplier("100000AIDOGE"), 100000);
        assert_eq!(_find_multiplier("BTC"), 1);
        assert_eq!(_find_multiplier("ETH"), 1);
        assert_eq!(_find_multiplier("1INCH"), 1);
    }
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DepthResp {
    topic: String,
    r#type: String,
    pub ts: u64,
    pub data: OrderBook,
    cts: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct OrderBook {
    #[serde(rename = "s")]
    pub symbol: BybitSymbol,
    #[serde(rename = "a")]
    pub asks: Vec<[String; 2]>,
    #[serde(rename = "b")]
    pub bids: Vec<[String; 2]>,
    pub u: u64,
    pub seq: u64,
}

#[derive(Debug)]
pub struct OrderBookManager {
    pub asks: (Option<(Decimal, Decimal)>,),
    pub bids: (Option<(Decimal, Decimal)>,),
}

impl OrderBookManager {
    pub fn new() -> Self {
        Self {
            asks: (None,),
            bids: (None,),
        }
    }

    pub fn update(&mut self, data: OrderBook) {
        for ask in data.asks {
            if ask.is_empty() {
                continue;
            } else {
                let price = ask[0].parse().unwrap();
                let amount = ask[1].parse().unwrap();
                self.asks = (Some((price, amount)),);
                break; // 只保留容量为 1 的元组的第一个元素
            }
        }
        for bid in data.bids {
            if bid.is_empty() {
                continue;
            } else {
                let price = bid[0].parse().unwrap();
                let amount = bid[1].parse().unwrap();
                self.bids = (Some((price, amount)),);
                break; // 只保留容量为 1 的元组的第一个元素
            }
        }
    }

    fn get_asks(&self) -> Vec<(Decimal, Decimal)> {
        self.asks
            .0
            .map(|(price, amount)| vec![(price, amount)])
            .unwrap_or_default()
    }

    fn get_bids(&self) -> Vec<(Decimal, Decimal)> {
        self.bids
            .0
            .map(|(price, amount)| vec![(price, amount)])
            .unwrap_or_default()
    }

    pub fn from(&self, symbol: BybitSymbol, time_stamp: u64) -> Result<BookTicker, Error> {
        //origin_base:BTC/PEPE
        let ex_symbol = match GET_PRODUCT_INFO.remote_and_remote.get(&symbol).cloned() {
            Some(product_info) => product_info.symbol,
            None => {
                return Err(Error::new("Symbol not found"));
            }
        };
        let multi = ex_symbol.multiplier;
        let asks = self.get_asks();
        let bids = self.get_bids();
        Ok(BookTicker {
            remote_time_ms: time_stamp,
            local_time_ns: common::time_ns(),
            exchange: Exchange::BybitSwap,
            symbol: Symbol::new(&ex_symbol.base_coin),
            bid_price: bids
                .first()
                .map(|&(price, _)| price)
                .unwrap_or(Decimal::ZERO)
                / Decimal::new(multi, 0),
            bid_qty: bids
                .first()
                .map(|&(_, amount)| amount)
                .unwrap_or(Decimal::ZERO)
                * Decimal::new(multi, 0),
            ask_price: asks
                .first()
                .map(|&(price, _)| price)
                .unwrap_or(Decimal::ZERO)
                / Decimal::new(multi, 0),
            ask_qty: asks
                .first()
                .map(|&(_, amount)| amount)
                .unwrap_or(Decimal::ZERO)
                * Decimal::new(multi, 0),
        })
    }
}

pub static GET_PRODUCT_INFO: Lazy<ProductInfo> = Lazy::new(|| {
    let exchanges = BybitSwapRest::new(ExConfig::default())
        .get_product_info()
        .unwrap();
    let mut remote_and_remote: HashMap<BybitSymbol, ByBitMarket> = HashMap::new();
    let mut base_and_remote: HashMap<Symbol, ByBitMarket> = HashMap::new();
    for item in exchanges.list {
        remote_and_remote.insert(item.symbol.clone(), item.clone());
        base_and_remote.insert(
            Symbol {
                base: item.clone().symbol.base_coin.to_string(),
                quote: item.clone().symbol.quote_coin,
            },
            item.clone(),
        );
    }
    ProductInfo {
        remote_and_remote,
        base_and_remote,
    }
});
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LeverageReq {
    pub category: CategoryType,
    pub symbol: BybitSymbol,
    pub buy_leverage: String,
    pub sell_leverage: String,
}
#[derive(Serialize, Debug)]
pub struct MarketReq {
    category: CategoryType,
    #[serde(skip_serializing_if = "Option::is_none")]
    symbol: Option<BybitSymbol>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<String>,
    #[serde(rename = "baseCoin")]
    #[serde(skip_serializing_if = "Option::is_none")]
    base_coin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cursor: Option<String>,
}
pub trait PrefixMulExt {
    fn price2base(self, price: Decimal) -> Decimal;
    fn qty2base(self, amount: Decimal) -> Decimal;
    fn price2ex(self, price: Decimal) -> Decimal;
    fn qty2ex(self, amount: Decimal) -> Decimal;
}
impl PrefixMulExt for i64 {
    #[inline]
    fn price2base(self, price: Decimal) -> Decimal {
        if self == 1 {
            price
        } else {
            price / Decimal::from(self)
        }
    }
    #[inline]
    fn qty2base(self, amount: Decimal) -> Decimal {
        if self == 1 {
            amount
        } else {
            amount * Decimal::from(self)
        }
    }
    #[inline]
    fn price2ex(self, price: Decimal) -> Decimal {
        if self == 1 {
            price
        } else {
            price * Decimal::from(self)
        }
    }
    #[inline]
    fn qty2ex(self, amount: Decimal) -> Decimal {
        if self == 1 {
            amount
        } else {
            amount / Decimal::from(self)
        }
    }
}

impl PrefixMulExt for u32 {
    #[inline]
    fn price2base(self, price: Decimal) -> Decimal {
        if self == 1 {
            price
        } else {
            price / Decimal::from(self)
        }
    }
    #[inline]
    fn qty2base(self, amount: Decimal) -> Decimal {
        if self == 1 {
            amount
        } else {
            amount * Decimal::from(self)
        }
    }
    #[inline]
    fn price2ex(self, price: Decimal) -> Decimal {
        if self == 1 {
            price
        } else {
            price * Decimal::from(self)
        }
    }
    #[inline]
    fn qty2ex(self, amount: Decimal) -> Decimal {
        if self == 1 {
            amount
        } else {
            amount / Decimal::from(self)
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct BybitSymbol {
    pub multiplier: i64,
    pub base_coin: String,
    pub quote_coin: QuoteCcy,
}

impl BybitSymbol {
    fn parse_from_symbol(symbol: &str) -> (i64, String, QuoteCcy) {
        let mut prefix_str = String::new();
        let mut base_str = String::new();
        let mut quote_str = QuoteCcy::Other; //默认匹配不上是other
        let mut chars = symbol.chars();

        // Parsing prefix (digits)
        for c in chars.by_ref() {
            if c.is_ascii_digit() {
                prefix_str.push(c);
            } else {
                base_str.push(c);
                break;
            }
        }

        // Append remaining characters to base_str
        base_str.push_str(chars.as_str());

        // Currency suffix matching
        let currencies = [
            ("USDT", QuoteCcy::USDT),
            ("USDC", QuoteCcy::USDC),
            ("USD", QuoteCcy::USD),
            ("BTC", QuoteCcy::BTC),
            ("ETH", QuoteCcy::ETH),
            ("EUR", QuoteCcy::EUR),
            ("BUSD", QuoteCcy::BUSD),
            ("FDUSD", QuoteCcy::FDUSD),
            ("DAI", QuoteCcy::DAI),
            ("BRZ", QuoteCcy::BRZ),
            ("BRL", QuoteCcy::BRL),
            ("USDE", QuoteCcy::USDE),
            ("PLN", QuoteCcy::PLN),
            ("TRY", QuoteCcy::TRY),
            ("XRP", QuoteCcy::XRP),
            ("AUD", QuoteCcy::AUD),
            ("ACS", QuoteCcy::ACS),
            ("BIT", QuoteCcy::BIT),
            ("ADA", QuoteCcy::ADA),
            ("TUSD", QuoteCcy::TUSD),
            ("MNT", QuoteCcy::MNT),
            ("ACH", QuoteCcy::ACH),
            ("AGLD", QuoteCcy::AGLD),
            ("ZEC", QuoteCcy::ZEC),
            ("TFUEL", QuoteCcy::TFUEL),
        ];

        for (suffix, quote) in &currencies {
            if base_str.ends_with(suffix) {
                base_str = base_str.trim_end_matches(suffix).to_string();
                quote_str = *quote;
                break;
            }
        }
        // Parsing prefix (default to 1 if parsing fails)
        let prefix = prefix_str.parse::<i64>().unwrap_or(1);

        (prefix, base_str, quote_str)
    }
}

impl<'de> Deserialize<'de> for BybitSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let symbol: String = Deserialize::deserialize(deserializer)?;
        let (prefix, base, quote) = BybitSymbol::parse_from_symbol(&symbol);
        Ok(BybitSymbol {
            multiplier: prefix,
            base_coin: base,
            quote_coin: quote,
        })
    }
}
impl BybitSymbol {
    pub fn from(self) -> String {
        if self.multiplier == 1 {
            format!("{}{}", self.base_coin, self.quote_coin)
        } else {
            format!("{}{}{}", self.multiplier, self.base_coin, self.quote_coin)
        }
    }
}
//实现 Default 特性，并为 multiplier 设置默认值为 1
impl Default for BybitSymbol {
    fn default() -> Self {
        BybitSymbol {
            multiplier: 1,
            base_coin: String::new(),
            quote_coin: QuoteCcy::default(),
        }
    }
}

impl From<Symbol> for BybitSymbol {
    fn from(value: Symbol) -> Self {
        BybitSymbol {
            multiplier: 1,
            base_coin: value.base,
            quote_coin: value.quote,
        }
    }
}

impl From<BybitSymbol> for Symbol {
    fn from(value: BybitSymbol) -> Self {
        Symbol {
            base: value.base_coin,
            quote: value.quote_coin,
        }
    }
}

impl std::fmt::Display for BybitSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.multiplier == 1 {
            write!(f, "{}{}", self.base_coin, self.quote_coin)
        } else {
            write!(
                f,
                "{}{}{}",
                self.multiplier, self.base_coin, self.quote_coin
            )
        }
    }
}

impl std::fmt::Debug for BybitSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "multi:{}--{}{}",
            self.multiplier, self.base_coin, self.quote_coin
        )
    }
}

impl Serialize for BybitSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        String::serialize(&self.to_string(), serializer)
    }
}

impl MarketReq {
    pub fn new(symbol: Option<BybitSymbol>) -> Self {
        MarketReq {
            category: CategoryType::default(),
            symbol,
            status: None,
            base_coin: None,
            limit: None,
            cursor: None,
        }
    }
}
pub fn generate_signature(
    time_stamp: &str,
    api_key: &str,
    recv_window: &str,
    query_string: &str,
    secret: &[u8],
    method: Method,
    body: &str,
) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC can take key of any size");
    mac.update(time_stamp.as_bytes());
    mac.update(api_key.as_bytes());
    mac.update(recv_window.as_bytes());
    if method == Method::GET {
        mac.update(query_string.as_bytes());
    } else if method == Method::POST {
        mac.update(body.as_bytes());
    }
    let digest = mac.finalize().into_bytes();
    hex::encode(digest)
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ByBitMarket {
    pub symbol: BybitSymbol,
    pub contract_type: String,
    pub status: String,
    pub base_coin: String,
    pub quote_coin: String,
    pub launch_time: String,
    pub delivery_time: String,
    pub delivery_fee_rate: String,
    pub price_scale: String,
    pub leverage_filter: LeverageFilter,
    pub price_filter: PriceFilter,
    pub lot_size_filter: LotSizeFilter,
    pub unified_margin_trade: bool,
    pub funding_interval: u32,
    pub settle_coin: String,
    pub copy_trading: String,
    pub upper_funding_rate: Decimal,
    pub lower_funding_rate: Decimal,
    pub is_pre_listing: bool,
    pub pre_listing_info: Option<String>,
}
impl Into<ex_core::Market> for ByBitMarket {
    fn into(self) -> ex_core::Market {
        let multi = self.symbol.multiplier;
        Market {
            exchange: Exchange::BybitSwap,
            symbol: Symbol::new(&self.symbol.base_coin),
            base_asset: self.base_coin.clone(),
            quote_asset: self.quote_coin.clone(),
            tick_size: multi.price2base(self.price_filter.tick_size),
            amount_size: multi.qty2base(self.lot_size_filter.max_order_qty),
            price_precision: self.price_filter.min_price.scale() as u8,
            amount_precision: self.lot_size_filter.qty_step.scale() as u8, //这个暂时还没写完,对于有放大系数的要另行考虑
            min_qty: multi.qty2base(self.lot_size_filter.min_order_qty),
            max_qty: multi.qty2base(self.lot_size_filter.max_order_qty),
            min_notional: self.lot_size_filter.min_notional_value,
            max_notional: Decimal::default(),
        }
    }
}
impl From<&ByBitMarket> for Market {
    fn from(market: &ByBitMarket) -> Self {
        //base_coin:BTC/1000PEPE
        let multi = market.symbol.multiplier;
        Market {
            exchange: Exchange::BybitSwap,
            symbol: Symbol::new(&market.symbol.base_coin),
            base_asset: market.base_coin.clone(),
            quote_asset: market.quote_coin.clone(),
            tick_size: multi.price2base(market.price_filter.tick_size),
            amount_size: multi.qty2base(market.lot_size_filter.max_order_qty),
            price_precision: market.price_filter.min_price.scale() as u8,
            amount_precision: market.lot_size_filter.qty_step.scale() as u8,
            min_qty: multi.qty2base(market.lot_size_filter.min_order_qty),
            max_qty: multi.qty2base(market.lot_size_filter.max_order_qty),
            min_notional: market.lot_size_filter.min_notional_value,
            max_notional: Decimal::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LotSizeFilter {
    pub max_order_qty: Decimal,
    pub min_order_qty: Decimal,
    pub qty_step: Decimal,
    pub post_only_max_order_qty: Decimal,
    pub max_mkt_order_qty: Decimal,
    pub min_notional_value: Decimal,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PriceFilter {
    pub min_price: Decimal,
    pub max_price: Decimal,
    pub tick_size: Decimal,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LeverageFilter {
    pub min_leverage: Decimal,
    pub max_leverage: Decimal,
    pub leverage_step: Decimal,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AllMarkets {
    category: String,
    pub list: Vec<ByBitMarket>,
    next_page_cursor: String,
}
#[derive(Serialize, Debug, Default, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AccountType {
    #[default]
    Unified,
    Contract,
    Spot,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AccountReq {
    pub account_type: AccountType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coin: Option<String>,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub list: Vec<BybitAccount>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BybitAccount {
    pub total_equity: Decimal,
    pub account_i_m_rate: Decimal,
    pub total_margin_balance: Decimal,
    pub total_initial_margin: Decimal,
    pub account_type: String,
    pub total_available_balance: Decimal,
    pub account_m_m_rate: Decimal,
    pub total_perp_u_p_l: Decimal,
    pub total_wallet_balance: Decimal,
    pub account_l_t_v: Decimal,
    pub total_maintenance_margin: Decimal,
    pub coin: Option<Vec<Coin>>,
}
impl Into<Account> for BybitAccount {
    fn into(self) -> Account {
        Account {
            exchange: Exchange::BybitSwap,
            balance: self.total_equity,
            available_balance: self.total_available_balance,
            frozen_balance: self.total_initial_margin,
            unrealized_pnl: self.total_perp_u_p_l,
            margin_balance: self.total_margin_balance,
            assets: self
                .coin
                .unwrap_or_default()
                .into_iter()
                .map(Into::into)
                .collect(),
            ..Default::default()
        }
    }
}
impl Into<Asset> for Coin {
    fn into(self) -> Asset {
        Asset {
            asset: self.coin,
            balance: self.wallet_balance,
            available_balance: self.available_to_withdraw,
            frozen_balance: self.locked,
            unrealized_pnl: self.unrealised_pnl,
        }
    }
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Coin {
    pub available_to_borrow: String,
    pub bonus: String,
    pub accrued_interest: String,
    pub available_to_withdraw: Decimal,
    pub total_order_i_m: String,
    pub equity: String,
    pub total_position_m_m: String,
    pub usd_value: String,
    pub spot_hedging_qty: String,
    pub unrealised_pnl: Decimal,
    pub collateral_switch: bool,
    pub borrow_amount: String,
    pub total_position_i_m: String,
    pub wallet_balance: Decimal,
    pub cum_realised_pnl: String,
    pub locked: Decimal,
    pub margin_collateral: bool,
    pub coin: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionReq {
    pub category: CategoryType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<BybitSymbol>,
    pub settle_coin: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionList {
    pub list: Option<Vec<BybitPosition>>,
    next_page_cursor: String,
    category: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BybitPosition {
    pub position_idx: u32,
    pub risk_id: u32,
    pub risk_limit_value: String,
    pub symbol: BybitSymbol,
    pub side: String,
    pub size: Decimal,
    pub avg_price: Decimal,
    pub position_value: Decimal,
    pub trade_mode: u32,
    pub position_status: String,
    pub auto_add_margin: u32,
    pub adl_rank_indicator: u8,
    pub leverage: u8,
    pub position_balance: Decimal,
    pub mark_price: Decimal,
    pub liq_price: Decimal,
    pub bust_price: String,
    #[serde(rename = "position_MM")]
    pub position_mm: String,
    #[serde(rename = "position_IM")]
    pub position_im: String,
    pub tpsl_mode: String,
    pub take_profit: Decimal,
    pub stop_loss: Decimal,
    pub trailing_stop: String,
    pub unrealised_pnl: Decimal,
    pub session_avg_price: String,
    pub cur_realised_pnl: String,
    pub cum_realised_pnl: String,
    pub seq: u64,
    pub is_reduce_only: bool,
    pub mmr_sys_update_time: String,
    pub leverage_sys_updated_time: String,
    pub created_time: String,
    pub updated_time: String,
}
impl From<BybitPosition> for Result<Position, Error> {
    fn from(v: BybitPosition) -> Result<Position, Error> {
        let ex_symbol = match GET_PRODUCT_INFO.remote_and_remote.get(&v.symbol) {
            Some(bybit_market) => &bybit_market.symbol,
            None => {
                return Err(Error::new("symbol not found"));
            }
        };
        //base_coin:BTC/1000PEPE
        let multi = ex_symbol.multiplier;
        let symbol = Symbol::new(&ex_symbol.base_coin);
        Ok(Position {
            exchange: Exchange::BybitSwap,
            symbol,
            position_side: match v.side.as_str() {
                "Buy" => PosSide::Long,
                "Sell" => PosSide::Short,
                _ => PosSide::default(),
            },
            leverage: v.leverage,
            entry_price: multi.price2base(v.avg_price),
            position_amt: multi.qty2base(v.size),
            unrealized_profit: v.unrealised_pnl,
            mark_price: multi.price2base(v.mark_price),
            liq_price: Some(multi.price2base(v.liq_price)),
            adl: v.adl_rank_indicator,
            initial_margin: v.position_value,
            maint_margin: v.position_balance,
            isolated: match v.trade_mode {
                0u32 => false,
                1u32 => true,
                _ => false,
            },
            open_time: Some(
                DateTime::from_timestamp_millis(i64::from_str(&v.created_time).unwrap())
                    .unwrap()
                    .naive_utc(),
            ),
            tp_price: Some(multi.price2base(v.take_profit)),
            sl_price: Some(multi.price2base(v.stop_loss)),
        })
    }
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum TriggerDirection {
    #[serde(rename = "1")]
    Up,
    #[serde(rename = "2")]
    Down,
}
#[derive(Debug, Deserialize, Serialize, Default)]
pub enum OrderFilter {
    #[default]
    Order,
    #[serde(rename = "tpslOrder")]
    TpslOrder,
    StopOrder,
}
#[derive(Debug, Deserialize, Serialize)]
pub enum PriceType {
    #[serde(rename = "LastPrice")]
    Last,
    #[serde(rename = "IndexPrice")]
    Index,
    #[serde(rename = "MarkPrice")]
    Mark,
}
#[derive(Debug, Deserialize, Serialize)]
pub enum BybitPosMode {
    #[serde(rename = "0")]
    OneWay,
    #[serde(rename = "1")]
    TwoWayBuy,
    #[serde(rename = "2")]
    TwoWaySell,
}
#[derive(Debug, Deserialize, Serialize)]
pub enum TSMode {
    Full,
    Partial,
}
#[derive(Debug, Deserialize, Serialize, Default)]
pub enum BybitSide {
    #[default]
    Buy,
    Sell,
}
#[derive(Debug, Deserialize, Serialize)]
pub struct BybitOrderReq {
    pub category: CategoryType,
    pub symbol: BybitSymbol,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_leverage: Option<u8>,
    pub side: BybitSide,
    pub order_type: OrderType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qty: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark_unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_direction: Option<TriggerDirection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_filter: Option<OrderFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_by: Option<PriceType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_in_force: Option<TimeInForce>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_link_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take_profit: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_loss: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tp_trigger_by: Option<PriceType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sl_trigger_by: Option<PriceType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduce_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_on_trigger: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mmp: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tpsl_mode: Option<TSMode>, //全部倉位止盈止損. 此時, tpOrderType或者slOrderType必須傳Market, 創建限價止盈止損時, tpslMode必傳且為Partial
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tp_limit_price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sl_limit_mode: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tp_order_type: Option<CategoryType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sl_order_type: Option<CategoryType>,
}
impl BybitOrderReq {
    pub fn from(order: &Order, params: Option<PostOrderParams>) -> Result<Self, Error> {
        let param = params.ok_or_else(|| common::Error::new("missing params"))?;
        let ex_symbol = match GET_PRODUCT_INFO.base_and_remote.get(&order.symbol).cloned() {
            Some(product_info) => product_info.symbol,
            None => {
                return Err(Error::new("Symbol not found"));
            }
        };
        let multi = ex_symbol.multiplier;
        let (tp_price, tp_type) = match param.take_profit.as_ref() {
            Some(t) => {
                let (price, typ) = match t.trigger_price {
                    TriggerPrice::MarkPrice(price) => (price, PriceType::Mark),
                    TriggerPrice::ContractPrice(price) => (price, PriceType::Last),
                };
                (Some(price), Some(typ))
            }
            None => (None, None),
        };
        let (sl_price, sl_type) = match param.stop_loss.as_ref() {
            Some(t) => {
                let (price, typ) = match t.trigger_price {
                    TriggerPrice::MarkPrice(price) => (price, PriceType::Mark),
                    TriggerPrice::ContractPrice(price) => (price, PriceType::Last),
                };
                (Some(price), Some(typ))
            }
            None => (None, None),
        };

        Ok(BybitOrderReq {
            category: CategoryType::default(),
            symbol: BybitSymbol {
                multiplier: multi,
                base_coin: order.symbol.base.clone(),
                quote_coin: order.symbol.quote,
            },
            is_leverage: None,
            side: match order.side {
                Side::Buy => BybitSide::Buy,
                Side::Sell => BybitSide::Sell,
            },
            order_type: order.typ,
            qty: Some(order.amount / Decimal::new(multi, 0)),
            mark_unit: None,
            price: Some(order.price.unwrap_or(Decimal::ZERO) * Decimal::new(multi, 0)),
            trigger_direction: None,
            order_filter: None,
            trigger_price: None,
            trigger_by: None,
            time_in_force: Some(order.time_in_force),
            order_link_id: None,
            take_profit: tp_price,
            stop_loss: sl_price,
            tp_trigger_by: tp_type,
            sl_trigger_by: sl_type,
            reduce_only: Some(order.reduce_only),
            close_on_trigger: None,
            mmp: None,
            tpsl_mode: None,
            tp_limit_price: None,
            sl_limit_mode: None,
            tp_order_type: None,
            sl_order_type: None,
        })
    }
    pub fn from_spot_order(order: &Order, params: Option<PostOrderParams>) -> Result<Self, Error> {
        let param = params.ok_or_else(|| common::Error::new("missing params"))?;
        let ex_symbol = match GET_SPOT_INFO.base_and_remote.get(&order.symbol).cloned() {
            Some(product_info) => product_info.symbol,
            None => {
                return Err(Error::new("Symbol not found"));
            }
        };
        let multi = ex_symbol.multiplier;
        let (tp_price, tp_type) = match param.take_profit.as_ref() {
            Some(t) => {
                let (price, typ) = match t.trigger_price {
                    TriggerPrice::MarkPrice(price) => (price, PriceType::Mark),
                    TriggerPrice::ContractPrice(price) => (price, PriceType::Last),
                };
                (Some(price), Some(typ))
            }
            None => (None, None),
        };
        let (sl_price, sl_type) = match param.stop_loss.as_ref() {
            Some(t) => {
                let (price, typ) = match t.trigger_price {
                    TriggerPrice::MarkPrice(price) => (price, PriceType::Mark),
                    TriggerPrice::ContractPrice(price) => (price, PriceType::Last),
                };
                (Some(price), Some(typ))
            }
            None => (None, None),
        };
        Ok(BybitOrderReq {
            category: CategoryType::Spot,
            symbol: BybitSymbol {
                multiplier: multi,
                base_coin: order.symbol.base.clone(),
                quote_coin: order.symbol.quote,
            },
            is_leverage: None,
            side: match order.side {
                Side::Buy => BybitSide::Buy,
                Side::Sell => BybitSide::Sell,
            },
            order_type: order.typ,
            qty: Some(multi.qty2ex(order.amount)),
            mark_unit: None,
            price: Some(multi.price2ex(order.price.unwrap_or_default())),
            trigger_direction: None,
            order_filter: None,
            trigger_price: None,
            trigger_by: None,
            time_in_force: Some(order.time_in_force),
            order_link_id: None,
            take_profit: tp_price,
            stop_loss: sl_price,
            tp_trigger_by: tp_type,
            sl_trigger_by: sl_type,
            reduce_only: Some(order.reduce_only),
            close_on_trigger: None,
            mmp: None,
            tpsl_mode: None,
            tp_limit_price: None,
            sl_limit_mode: None,
            tp_order_type: None,
            sl_order_type: None,
        })
    }
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BybitOrderRsp {
    pub order_id: String,
    pub order_link_id: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetPosModeReq {
    pub category: CategoryType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<BybitSymbol>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coin: Option<QuoteCcy>,
    //两者必须有其一,symbol优先级更高
    pub mode: u16,
}
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy, Default)]
pub enum WsEvent {
    #[default]
    #[serde(rename = "auth")]
    Login,
    #[serde(rename = "subscribe")]
    Subscribe,
    #[serde(rename = "unsubscribe")]
    UnSubscribe,
}

#[derive(Serialize, Deserialize, Default, Debug, Clone, Copy, PartialEq)]
pub enum WsType {
    #[default]
    Public,
    Private,
    Trade,
}
impl WsType {}
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct WsLoginArg {
    pub key: String,
    pub expires: u128,
    pub signature: String,
}
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct WsResp {
    pub topic: String,
    #[serde(flatten)]
    pub other: serde_json::Value,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(untagged)]
pub enum Arg {
    Key(String),
    Expires(u128),
    Signature(String),
}
#[derive(Debug, Deserialize, Serialize)]
pub struct WsLoginParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub req_id: Option<String>,
    pub op: WsEvent,
    pub args: Vec<Arg>,
}
impl WsLoginParams {
    pub fn req(&self) -> String {
        let req_id = self.req_id.clone();
        let key = self.args[0].clone();
        let expires = self.args[1].clone();
        let signature = self.args[2].clone();
        let req = WsLoginParams {
            req_id,
            op: WsEvent::Login,
            args: vec![key, expires, signature],
        };
        sonic_rs::to_string(&req).unwrap()
    }
    pub fn new(conf: ExConfig) -> Self {
        let expires = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis()
            + 5000;
        let val = format!("GET/realtime{}", expires);
        WsLoginParams {
            req_id: Some("test".to_string()),
            op: WsEvent::Login,
            args: vec![
                Arg::Key(conf.clone().key),
                Arg::Expires(expires),
                Arg::Signature(sign(&conf.secret, &val)),
            ],
        }
    }
}
pub fn sign(secret: &str, msg: &str) -> String {
    let key = rhmac::Key::new(rhmac::HMAC_SHA256, secret.as_bytes());
    let tag = rhmac::sign(&key, msg.as_bytes());
    hex::encode(tag.as_ref())
}
#[derive(Debug, Serialize, Deserialize)]
pub struct WsBeginResp {
    pub success: bool,
    pub ret_msg: Option<String>,
    pub req_id: Option<String>,
    pub op: WsEvent,
    pub conn_id: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct WsSubRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub req_id: Option<String>,
    pub op: WsEvent,
    pub args: Vec<String>,
}
#[derive(Debug, Serialize)]
pub enum Topic {
    #[serde(rename = "order")]
    Order,
    OrderBook,
}
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct WsRsp {
    pub topic: Topic,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(rename = "creationTime")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creation_time: Option<u64>,
    pub data: RawValue,
}
impl<'de> Deserialize<'de> for Topic {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct TopicVisitor;
        impl Visitor<'_> for TopicVisitor {
            type Value = Topic;
            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a valid topic string")
            }
            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                match value {
                    "order" => Ok(Topic::Order),
                    topic if topic.starts_with("orderbook.") => Ok(Topic::OrderBook),
                    _ => Err(de::Error::unknown_variant(value, &["order", "orderbook.*"])),
                }
            }
        }
        deserializer.deserialize_str(TopicVisitor)
    }
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum BybitTimeEnforce {
    Gtc,
    Ioc,
    Fok,
    PostOnly,
}
#[derive(Serialize, Deserialize, Debug)]
pub enum BybitOrderState {
    New,
    PartiallyFilled,
    Untriggered,
    Rejected,
    PartiallyFilledCanceled,
    Filled,
    Triggered,
    Deactivated,
}
impl Into<OrderState> for BybitOrderState {
    fn into(self) -> OrderState {
        match self {
            Self::New => OrderState::New,
            Self::PartiallyFilled => OrderState::PartiallyFilled,
            Self::Untriggered => OrderState::Cancelled,
            Self::Rejected => OrderState::Cancelled,
            Self::PartiallyFilledCanceled => OrderState::PartiallyFilled,
            Self::Filled => OrderState::Filled,
            Self::Triggered => OrderState::PendingNew,
            Self::Deactivated => OrderState::New,
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BybitOrder {
    category: String,
    pub symbol: BybitSymbol,
    order_id: String,
    order_link_id: Option<String>,
    block_trade_id: Option<String>,
    pub side: BybitSide,
    position_idx: u32,
    order_status: BybitOrderState,
    cancel_type: String,
    reject_reason: String,
    time_in_force: BybitTimeEnforce,
    is_leverage: Option<String>,
    pub price: Option<String>,
    pub qty: Option<String>,
    pub avg_price: Option<String>,
    leaves_qty: String,
    leaves_value: Decimal,
    cum_exec_qty: Option<String>,
    cum_exec_value: Option<String>,
    cum_exec_fee: String,
    order_type: OrderType,
    stop_order_type: Option<String>,
    order_iv: Option<String>,
    trigger_price: Option<String>,
    take_profit: Option<String>,
    stop_loss: Option<String>,
    trigger_by: Option<String>,
    tp_trigger_by: Option<String>,
    sl_trigger_by: Option<String>,
    trigger_direction: i32,
    last_price_on_created: Option<String>,
    close_on_trigger: bool,
    reduce_only: bool,
    smp_group: u32,
    smp_type: Option<String>,
    smp_order_id: Option<String>,
    sl_limit_price: Option<String>,
    tp_limit_price: Option<String>,
    tpsl_mode: Option<String>,
    create_type: Option<String>,
    market_unit: Option<String>,
    created_time: String,
    updated_time: String,
    fee_currency: Option<String>,
}
impl BybitOrder {
    pub fn to_order(self) -> Result<Order, Error> {
        let ex_symbol = match GET_PRODUCT_INFO
            .remote_and_remote
            .get(&self.symbol)
            .cloned()
        {
            Some(bybit_market) => bybit_market.symbol,
            None => {
                return Err(Error::new("symbol not found"));
            }
        };
        //base_coin:BTC/1000PEPE
        let multi = ex_symbol.multiplier;

        Ok(Order {
            exchange: Exchange::BybitSwap,
            symbol: Symbol::new(&ex_symbol.base_coin),
            side: match self.side {
                BybitSide::Buy => Side::Buy,
                BybitSide::Sell => Side::Sell,
            },
            time_in_force: match self.time_in_force {
                BybitTimeEnforce::Fok => TimeInForce::FOK,
                BybitTimeEnforce::Gtc => TimeInForce::GTC,
                BybitTimeEnforce::Ioc => TimeInForce::IOC,
                BybitTimeEnforce::PostOnly => TimeInForce::MakerOnly,
            },
            price: Some(
                Decimal::from_str(&self.price.unwrap_or_default()).unwrap()
                    / Decimal::new(multi, 0),
            ),
            amount: Decimal::from_str(&self.qty.unwrap_or_default()).unwrap()
                * Decimal::new(multi, 0),
            position_side: match (self.side, self.reduce_only) {
                (BybitSide::Buy, false) => PosSide::Long,
                (BybitSide::Sell, false) => PosSide::Short,
                (BybitSide::Buy, true) => PosSide::Short,
                (BybitSide::Sell, true) => PosSide::Long,
            },
            reduce_only: self.reduce_only,
            typ: self.order_type,
            order_id: self.order_id,
            custom_order_id: self.order_link_id,
            last_price: Decimal::from_str(&self.last_price_on_created.unwrap_or_default())
                .unwrap_or_default()
                / Decimal::new(multi, 0),
            state: self.order_status.into(),
            avg_price: Decimal::from_str(&self.avg_price.unwrap_or_default()).unwrap_or_default()
                / Decimal::new(multi, 0),
            filled_amount: Decimal::from_str(&self.cum_exec_qty.unwrap_or_default())
                .unwrap_or_default()
                * Decimal::new(multi, 0),
            fee_ccy: self.fee_currency.unwrap_or_default(),
            ..Default::default()
        })
    }
}
#[derive(Debug, Serialize, Deserialize)]
pub struct BybitTickerData {
    category: CategoryType,
    pub list: Vec<BybitTicker>,
}
fn string_to_u64<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let s: String = Deserialize::deserialize(deserializer)?;
    s.parse::<u64>().map_err(de::Error::custom)
}
fn string_to_decimal<'de, D>(deserializer: D) -> Result<Decimal, D::Error>
where
    D: Deserializer<'de>,
{
    let s: String = Deserialize::deserialize(deserializer)?;
    s.parse::<Decimal>().map_err(de::Error::custom)
}
fn string_to_option_decimal<'de, D>(deserializer: D) -> Result<Option<Decimal>, D::Error>
where
    D: Deserializer<'de>,
{
    let s: Option<String> = Option::deserialize(deserializer)?;
    if let Some(val) = s {
        if val.is_empty() {
            return Ok(None); // 处理空字符串，返回 None
        }
        val.parse::<Decimal>().map(Some).map_err(de::Error::custom) // 正常转换
    } else {
        Ok(None) // 如果是 None 也返回 None
    }
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BybitTicker {
    pub symbol: BybitSymbol,
    pub last_price: Decimal,     // 用 Decimal 表示价格
    pub index_price: Decimal,    // 用 Decimal 表示指数价格
    pub mark_price: Decimal,     // 用 Decimal 表示标记价格
    pub prev_price_24h: Decimal, // 用 Decimal 表示前24小时的价格
    pub price_24h_pcnt: Decimal, // 用 Decimal 表示24小时价格百分比变化
    pub high_price_24h: Decimal, // 用 Decimal 表示24小时最高价
    pub low_price_24h: Decimal,  // 用 Decimal 表示24小时最低价
    pub prev_price_1h: Decimal,  // 用 Decimal 表示前1小时的价格
    #[serde(deserialize_with = "string_to_decimal")]
    pub open_interest: Decimal, // 用 u64 表示未平仓合约量
    #[serde(deserialize_with = "string_to_decimal")]
    pub open_interest_value: Decimal, // 用 Decimal 表示未平仓合约价值
    pub turnover_24h: Decimal,   // 用 Decimal 表示24小时成交量
    pub volume_24h: Decimal,     // 用 Decimal 表示24小时成交额
    #[serde(deserialize_with = "string_to_option_decimal")]
    pub funding_rate: Option<Decimal>, // 用 Decimal 表示资金费率
    #[serde(deserialize_with = "string_to_u64")]
    pub next_funding_time: u64, // 用 u64 表示下次资金费率时间（时间戳）
    pub predicted_delivery_price: Option<String>, // 可能为空的字段用 Option<String>
    pub basis_rate: Option<String>, // 用 Option<String> 表示可能为空的基差率
    pub delivery_fee_rate: Option<String>, // 用 Option<String> 表示可能为空的交割费率
    #[serde(deserialize_with = "string_to_u64")]
    pub delivery_time: u64, // 用 u64 表示交割时间
    pub ask1_size: Decimal,      // 用 Decimal 表示卖1量
    pub bid1_price: Decimal,     // 用 Decimal 表示买1价
    pub ask1_price: Decimal,     // 用 Decimal 表示卖1价
    pub bid1_size: Decimal,      // 用 Decimal 表示买1量
    pub basis: Option<String>,   // 用 Option<String> 表示可能为空的基差
    pub pre_open_price: Option<String>, // 用 Option<String> 表示可能为空的开盘价
    pub pre_qty: Option<String>, // 用 Option<String> 表示可能为空的数量
    pub cur_pre_listing_phase: Option<String>, // 用 Option<String> 表示可能为空的上市阶段
}
#[derive(Debug, Serialize)]
pub struct TickerReq {
    pub category: CategoryType,
    pub symbol: BybitSymbol,
}
