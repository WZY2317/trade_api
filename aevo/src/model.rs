#![allow(unused)]

use std::str::FromStr;

use crate::{
    common::{
        deserialize_decimal_or_default, deserialize_option_num, hash_string_to_u64,
        unwrap_or_default,
    },
    consts,
    prelude::*,
    rest::AevoRest,
    SWAP_SYMBOLS_TO_INSTRUMENTS,
};
use common::{serde_aux::de_from_str, time_ms};
use ex_core::{BookTicker, Market, Order, OrderState, OrderType, Position, Side, Symbol, Trade};
use once_cell::sync::Lazy;
use rustc_hash::FxHashMap;
use serde::Deserialize;

pub static SWAP_SYMBOL_TO_PREFIX_MUL: Lazy<FxHashMap<String, u32>> = Lazy::new(|| {
    let mut map = FxHashMap::with_capacity_and_hasher(8, std::hash::BuildHasherDefault::default());
    for symbol in AevoRest::default()
        .get_instruments("", consts::PERPETUAL)
        .unwrap()
    {
        let symbol = symbol.symbol;
        if symbol.prefix_mul != 1 {
            map.insert(symbol.inner.base, symbol.prefix_mul);
        }
    }
    map
});

pub(crate) fn swap_prefix_mul_by_base(base_ccy: &str) -> u32 {
    SWAP_SYMBOL_TO_PREFIX_MUL
        .get(base_ccy)
        .copied()
        .unwrap_or(1)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct AevoSymbol {
    pub inner: Symbol,
    /// e.g. 1000 in 1000BONKUSDT
    pub prefix_mul: u32,
}

impl AevoSymbol {
    pub fn new(value: Symbol) -> Self {
        let prefix_mul = swap_prefix_mul_by_base(&value.base);
        AevoSymbol {
            inner: value,
            prefix_mul,
        }
    }
}

impl From<AevoSymbol> for Symbol {
    fn from(value: AevoSymbol) -> Self {
        value.inner
    }
}

impl std::fmt::Display for AevoSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.prefix_mul == 1 {
            write!(f, "{}_{}", self.inner.base, self.inner.quote)
        } else {
            write!(
                f,
                "{}{}_{}",
                self.prefix_mul, self.inner.base, self.inner.quote
            )
        }
    }
}

impl FromStr for AevoSymbol {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(serde_plain::from_str(s)?)
    }
}

impl Serialize for AevoSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for AevoSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;

        fn get_base(symbol: &str, start: usize) -> &str {
            let index = symbol.find('-');
            match index {
                Some(index) => &symbol[start..index],
                None => &symbol[start..symbol.len()],
            }
        }

        let mut prefix_mul = 1;
        if !symbol.as_bytes()[0].is_ascii_digit() {
            let inner = Symbol::new(get_base(&symbol, 0));
            return Ok(Self { inner, prefix_mul });
        }

        let bytes = symbol.as_bytes();
        prefix_mul = (bytes[0] - b'0') as u32;
        let mut i = 1;
        while i < bytes.len() {
            if bytes[i].is_ascii_digit() {
                prefix_mul = prefix_mul * 10 + (bytes[i] - b'0') as u32;
                i += 1;
            } else {
                break;
            }
        }
        let inner = Symbol::new(get_base(&symbol, i));
        Ok(Self { inner, prefix_mul })
    }
}

// https://api-docs.aevo.xyz/v1.0.2/reference/gettime
#[derive(Deserialize)]
pub(crate) struct AevoServerTime {
    #[serde(deserialize_with = "de_from_str")]
    pub timestamp: u64,
}

// https://api-docs.aevo.xyz/v1.0.2/reference/getorderbook
#[derive(Deserialize)]
pub(crate) struct AevoRestPriceAmountIV {
    price: Decimal,  // price in USD
    amount: Decimal, // contract amount
}

#[derive(Deserialize)]
pub(crate) struct AevoRestOrderBook {
    type_: String,      // For REST API, the value is always set to snapshot. Eg. snapshot
    instrument_id: u64, // Instrument ID number. Eg. 12
    #[serde(rename = "instrument_name")]
    symbol: AevoSymbol, // Instrument name. Eg. ETH-30JUN23-1600-C
    instrument_type: String, // Type of instrument. Eg. OPTION PERPETUAL SPOT
    last_updated: u64, // Last updated timestamp in UNIX timestamp in nanoseconds. Eg. 1680249600000000000
    checksum: u64,     // Payload checksum. Eg. 8479283742
    pub bids: Vec<AevoRestPriceAmountIV>,
    pub asks: Vec<AevoRestPriceAmountIV>,
}

impl From<AevoRestOrderBook> for OrderBook {
    fn from(v: AevoRestOrderBook) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        OrderBook {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            time_ms: v.last_updated / (1e6 as u64),
            bids: v
                .bids
                .into_iter()
                .map(|pa| {
                    (
                        prefix_mul.price2base(pa.price),
                        prefix_mul.qty2base(pa.amount),
                    )
                })
                .collect(),
            asks: v
                .asks
                .into_iter()
                .map(|pa| {
                    (
                        prefix_mul.price2base(pa.price),
                        prefix_mul.qty2base(pa.amount),
                    )
                })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct AevoRestFunding {
    funding_rate: Decimal, // Funding rate in decimals. Eg. 0.00122
    next_epoch: u64,       // Next epoch in nanoseconds. Eg. 1680249600000000000
}

impl From<AevoRestFunding> for Funding {
    fn from(v: AevoRestFunding) -> Self {
        Funding {
            exchange: EXCHANGE,
            funding_rate: v.funding_rate,
            ..Funding::default()
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct IndexPrice {
    #[serde(deserialize_with = "de_from_str")]
    pub timestamp: u64,
    #[serde(deserialize_with = "de_from_str")]
    pub price: f64,
}

pub(crate) type MarkPrice = IndexPrice;

#[derive(Deserialize)]
pub(crate) struct IndexPriceHistory {
    pub history: Vec<IndexPrice>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct HistoricalSettlementPrice {
    pub asset: String,
    #[serde(deserialize_with = "de_from_str")]
    pub expiry: u64,
    #[serde(deserialize_with = "de_from_str", rename = "settlement_price")]
    pub price: f64,
    #[serde(deserialize_with = "de_from_str", rename = "settlement_timestamp")]
    pub timestamp: u64,
}

// https://api-docs.aevo.xyz/v1.0.2/reference/getmarkets
#[derive(Debug, Deserialize, Clone)]
pub(crate) struct Instrument {
    #[serde(deserialize_with = "de_from_str")]
    pub instrument_id: u64,
    pub instrument_name: String,
    pub instrument_type: String,
    #[serde(rename = "underlying_asset")]
    pub symbol: AevoSymbol,
    pub quote_asset: String,
    #[serde(deserialize_with = "de_from_str")]
    pub price_step: Decimal, // Allowed increments in price. Eg. 0.05
    #[serde(deserialize_with = "de_from_str")]
    pub amount_step: Decimal, // Allowed increments in contract amount. Eg. 0.1
    #[serde(deserialize_with = "de_from_str")]
    pub min_order_value: Decimal, // Minimum allowed order value Eg. 0.1
    #[serde(deserialize_with = "de_from_str")]
    pub max_order_value: Decimal, // Maximum allowed order value Eg. 0.1
    #[serde(deserialize_with = "de_from_str")]
    pub max_notional_value: Decimal, // Maximum allowed notional value Eg. 0.1
    pub mark_price: Decimal, // Mark price of the instrument. Eg. 12.23
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub forward_price: Option<f64>, // Current forward price of the asset. Eg. 12.23
    #[serde(deserialize_with = "de_from_str")]
    pub index_price: f64, // Current index price of the asset. Eg. 12.23
    pub is_active: bool,     // True if instrument is active and tradable. Eg. true
    pub option_type: Option<String>, // Type of option contract. Eg. call put
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub expiry: Option<u64>, // Option expiry in UNIX timestamp in nanoseconds. Eg. 1680249600000000000
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub strike: Option<u64>, // Option strike price. Eg. 2500
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub max_leverage: Option<f64>, // The maximum leverage multiplier for an instrument. Eg. 12
}

impl From<Instrument> for Market {
    fn from(v: Instrument) -> Self {
        let base = v.symbol.inner.base.clone();
        let prefix_mul = v.symbol.prefix_mul;
        let price_tick = prefix_mul.price2base(v.price_step);
        let amount_step = prefix_mul.qty2base(v.amount_step);
        Market {
            exchange: Exchange::Aevo,
            symbol: v.symbol.into(),
            base_asset: base,
            quote_asset: v.quote_asset,
            tick_size: price_tick,
            amount_size: amount_step,
            price_precision: price_tick.scale() as u8,
            amount_precision: amount_step.scale() as u8,
            min_qty: prefix_mul.qty2base(
                ((v.min_order_value / v.mark_price) / v.amount_step).ceil() * v.amount_step,
            ),
            max_qty: prefix_mul.qty2base(
                ((v.max_order_value / v.mark_price) / v.amount_step).ceil() * v.amount_step,
            ),

            max_notional: v.max_notional_value,
            min_notional: v.min_order_value,
        }
    }
}

// https://api-docs.aevo.xyz/v1.0.2/reference/getaccount
#[derive(Debug, Deserialize)]
pub(crate) struct AevoAccount {
    pub account: String,  // Account's Ethereum address.
    pub username: String, // Account's auto-generated username based on their Ethereum address.
    #[serde(deserialize_with = "de_from_str")]
    pub equity: f64,
    #[serde(deserialize_with = "de_from_str")]
    pub available_balance: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    pub balance: Decimal,
}

impl From<AevoAccount> for Account {
    fn from(v: AevoAccount) -> Self {
        Account {
            exchange: EXCHANGE,
            balance: v.balance,
            available_balance: v.available_balance,
            ..Default::default()
        }
    }
}

// https://api-docs.aevo.xyz/v1.0.2/reference/getaccount
#[derive(Debug, Deserialize)]
pub(crate) struct AevoFeeStructure {
    pub asset: String, // Name of underlying asset. Eg. ETH
    pub instrument_type: String,
    #[serde(deserialize_with = "de_from_str")]
    pub taker_fee: Decimal, // Account's taker fee structure Eg. 0.0005
    #[serde(deserialize_with = "de_from_str")]
    pub maker_fee: Decimal, // Account's maker fee structure Eg. 0.0003
}

impl From<AevoFeeStructure> for CommissionRate {
    fn from(v: AevoFeeStructure) -> Self {
        CommissionRate {
            symbol: Symbol::new(&v.asset),
            maker_commission_rate: v.maker_fee,
            taker_commission_rate: v.taker_fee,
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct AevoFeeStructures {
    pub fee_structures: Vec<AevoFeeStructure>,
}

// https://api-docs.aevo.xyz/v1.0.2/reference/getpositions
#[derive(Debug, Deserialize)]
pub(crate) struct AevoRestPosition {
    pub instrument_id: String,
    #[serde(rename = "instrument_name")]
    pub symbol: AevoSymbol,
    pub instrument_type: String,
    pub asset: String,
    #[serde(deserialize_with = "de_from_str")]
    pub amount: Decimal, // Number of contracts. In 6 decimals fixed number. Eg. 1000000
    pub side: String, // Trade side. Eg. buy, sell
    #[serde(deserialize_with = "de_from_str")]
    pub mark_price: Decimal, // Mark price of the instrument.
    #[serde(deserialize_with = "de_from_str")]
    pub avg_entry_price: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    pub unrealized_pnl: Decimal, //
    pub maintenance_margin: Decimal, // Maintenance margin.
    pub margin_type: String,         // The margin type. Eg. CROSS ISOLATED
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub liquidation_price: Option<Decimal>, // Liquidation price of the order/position. Eg. 1288.23
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub isolated_margin: Option<f64>, // The isolated margin of the position. Eg. 1288.23
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub leverage: Option<u8>, // The leverage of the position, will be shown if the position is isolated. Eg. 3.5
}

impl From<AevoRestPosition> for Position {
    fn from(v: AevoRestPosition) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        Self {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            position_side: get_position_side(&v.side),
            leverage: unwrap_or_default(v.leverage),
            entry_price: prefix_mul.price2base(v.avg_entry_price),
            position_amt: prefix_mul.qty2base(v.amount),
            unrealized_profit: v.unrealized_pnl,
            mark_price: prefix_mul.price2base(v.mark_price),
            liq_price: Some(prefix_mul.price2base(unwrap_or_default(v.liquidation_price))),
            // adl:
            // initial_margin: ,
            maint_margin: v.maintenance_margin,
            // isolated: ,
            // open_time: ,
            ..Default::default()
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct AevoRestPositions {
    pub account: String,
    pub positions: Vec<AevoRestPosition>,
}

// 忽略期权
#[derive(Debug, Deserialize)]
pub(crate) struct AevoWsOption {
    #[serde(deserialize_with = "de_from_str")]
    pub strike: f64, // Option strike price. Eg. 2500
    pub option_type: String, // Type of option contract. Allowed values: call put
    #[serde(deserialize_with = "de_from_str")]
    pub expiry: u64, // Option expiry in UNIX timestamp in nanoseconds. Eg. 1680249600000000000
    #[serde(deserialize_with = "de_from_str")]
    pub iv: f64, // Implied volatility. Eg. 0.23
    #[serde(deserialize_with = "de_from_str")]
    pub delta: f64, // Option's Delta. Eg. 0.23
    #[serde(deserialize_with = "de_from_str")]
    pub theta: f64, // Option's Theta. Eg. 0.23
    #[serde(deserialize_with = "de_from_str")]
    pub rho: f64, // Option's Rho. Eg. 0.23
    #[serde(deserialize_with = "de_from_str")]
    pub vega: f64, // Option's Vega. Eg. 0.23
}

// https://api-docs.aevo.xyz/v1.0.2/reference/subcribe-positions
#[derive(Debug, Deserialize)]
pub(crate) struct AevoWsPosition {
    pub instrument_id: String,
    #[serde(rename = "instrument_name")]
    pub symbol: AevoSymbol,
    pub instrument_type: String,
    #[serde(deserialize_with = "de_from_str")]
    pub amount: Decimal, // Amount of contracts. Negative amount means the position is net short. Eg. 12.23
    #[serde(deserialize_with = "de_from_str")]
    pub mark_price: Decimal, // Mark price of the instrument.
    pub asset: String,
    pub side: String, // Trade side. Eg. buy, sell
    #[serde(deserialize_with = "de_from_str")]
    pub avg_entry_price: Decimal, // Average entry price. Eg. 12.23
    #[serde(deserialize_with = "de_from_str")]
    pub unrealized_pnl: Decimal, // Unrealized PNL. Eg. 12.23
    #[serde(deserialize_with = "de_from_str")]
    pub maintenance_margin: f64, // Maintenance margin. Eg. 12.23
    #[serde(deserialize_with = "deserialize_option_num")]
    pub liquidation_price: Option<Decimal>, // 文档上没有的字段
}

#[derive(Debug, Deserialize)]
pub(crate) struct AevoWsPositionList {
    #[serde(deserialize_with = "de_from_str")]
    pub timestamp: u64,
    pub positions: Vec<AevoWsPosition>,
}

fn get_position_side(side: &str) -> PositionSide {
    if side == "buy" {
        return PositionSide::Long;
    }
    PositionSide::Short
}

impl From<AevoWsPosition> for Position {
    fn from(v: AevoWsPosition) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        Position {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            position_side: get_position_side(&v.side),
            // leverage: ,
            entry_price: prefix_mul.price2base(v.avg_entry_price),
            position_amt: prefix_mul.qty2base(v.amount),
            unrealized_profit: v.unrealized_pnl,
            mark_price: prefix_mul.price2base(v.mark_price),
            liq_price: Some(prefix_mul.price2base(unwrap_or_default(v.liquidation_price))),
            ..Position::default()
        }
    }
}

// https://api-docs.aevo.xyz/v1.0.2/reference/getorders
#[derive(Debug, Deserialize, Default)]
pub(crate) struct AevoRestOrder {
    pub order_id: String, // Order ID is the hash of the order payload Eg. 0x4c43e0ab72a4edb72dfe4b129148899815d816837b9a7e22d964b884834639f8
    pub account: String, // Account's Ethereum address. Eg. 0xE9b3a48d15BE316A8e34FAd53fFDFDddf0C3D24b
    #[serde(rename = "instrument_name")]
    pub symbol: AevoSymbol,
    #[serde(deserialize_with = "de_from_str")]
    pub instrument_id: u64, // Instrument ID number. Eg. 12
    pub instrument_type: String, // Type of instrument. Eg. OPTION PERPETUAL SPOT
    pub order_type: AevoOrderType, // Order type. Eg. limit market
    pub order_status: AevoOrderStatus, // Order status. Eg. filled partial opened cancelled expired rejected stop_order
    pub side: String,                  // Trade side. Eg. buy
    #[serde(deserialize_with = "de_from_str")]
    pub amount: Decimal, // Number of contracts. In 6 decimals fixed number. Eg. 1000000
    #[serde(deserialize_with = "deserialize_decimal_or_default")]
    pub price: Decimal, // Limit price for the order. Eg. 12.34
    #[serde(deserialize_with = "de_from_str")]
    pub filled: Decimal, // Amount filled. Eg. 12.23
    #[serde(deserialize_with = "de_from_str")]
    pub timestamp: u64, // Timestamp in UNIX in nanoseconds. Eg. 1680249600000000000
    pub system_type: String,           // Can be set to API or WEB (API is set by default) Eg. API
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub avg_price: Option<Decimal>, // Average entry price of the position. Eg. 12.23
    pub post_only: Option<bool>, // True for post-only maker orders, false for standard orders. Eg. false
    pub reduce_only: Option<bool>, // True for reduce-only orders, false for standard orders. Eg. false
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub created_timestamp: Option<u64>, // Created timestamp in UNIX timestamp in nanoseconds. Eg. 1680249600000000000
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub initial_margin: Option<f64>, // Margin required to keep an open order. Eg. 12.23
    pub time_in_force: Option<String>, // Can be set to GTC or IOC (GTC is set by default) Eg. GTC IOC
    pub option_type: Option<String>,   // Type of option contract. Eg. put call
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub iv: Option<f64>, // Option's implied volatility. Eg. 0.23
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub expiry: Option<u64>, // Option expiry in UNIX timestamp in nanoseconds. Eg. 1680249600000000000
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub strike: Option<f64>, // Option strike price. Eg. 2500
    pub stop: Option<String>, // Type of stop order. Eg. STOP_LOSS TAKE_PROFIT
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub trigger: Option<f64>, // The price to trigger the stop order at. stop is required when trigger is specified. Eg. 1836.74
    pub close_position: Option<bool>, // Is order a close position TPSL order. Eg. true
    pub partial_position: Option<bool>, // Is order a partial position TPSL order. Eg. false
    #[serde(deserialize_with = "deserialize_option_num", default)]
    pub isolated_margin: Option<f64>, // The isolated margin of the position. Eg. 1288.23
    pub parent_order_id: Option<String>, // Order ID of the order which when cancelled, cancels this order as well Eg. 0x4c43e0ab72a4edb72dfe4b129148899815d816837b9a7e22d964b884834639f8
}

fn get_time_in_force(tif: Option<String>) -> TimeInForce {
    match tif {
        Some(s) => TimeInForce::from_str(&s).unwrap(),
        None => TimeInForce::GTC,
    }
}

impl From<AevoRestOrder> for Order {
    fn from(v: AevoRestOrder) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        Order {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            side: get_side(&v.side),
            price: Some(prefix_mul.price2base(v.price)),
            amount: prefix_mul.qty2base(v.amount),
            position_side: get_position_side(&v.side),
            reduce_only: unwrap_or_default(v.reduce_only),
            typ: v.order_type.into(),
            time_in_force: get_time_in_force(v.time_in_force),
            order_id: v.order_id,
            state: v.order_status.into(),
            filled_amount: prefix_mul.price2base(v.filled),
            avg_price: prefix_mul.price2base(unwrap_or_default(v.avg_price)),
            // timestamp_ms: v.timestamp / (1e6 as u64),
            // after_post_ms: common::time_ms(),
            ..Order::default()
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AevoOrderSide {
    #[default]
    Buy,
    Sell,
}

impl From<AevoOrderSide> for Side {
    fn from(v: AevoOrderSide) -> Self {
        match v {
            AevoOrderSide::Buy => Side::Buy,
            AevoOrderSide::Sell => Side::Sell,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum AevoInstrumentType {
    #[default]
    Perpetual,
    Option,
    Spot,
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AevoOrderType {
    #[default]
    Limit,
    Market,
}

impl From<AevoOrderType> for OrderType {
    fn from(v: AevoOrderType) -> Self {
        match v {
            AevoOrderType::Limit => OrderType::Limit,
            AevoOrderType::Market => OrderType::Market,
        }
    }
}

// https://api-docs.aevo.xyz/v1.0.2/reference/subcribe-orders
#[derive(Debug, Deserialize, Default, Clone)]
pub(crate) struct AevoWsOrder {
    pub order_id: String,
    pub account: String,
    #[serde(rename = "instrument_name")]
    pub symbol: AevoSymbol,
    #[serde(deserialize_with = "de_from_str")]
    pub instrument_id: u64,
    pub instrument_type: AevoInstrumentType,
    pub order_type: AevoOrderType,
    pub order_status: AevoOrderStatus,
    pub side: AevoOrderSide,
    #[serde(deserialize_with = "de_from_str")]
    pub amount: Decimal,
    #[serde(deserialize_with = "deserialize_decimal_or_default")]
    pub price: Decimal, // Limit price for the order. Eg. 12.34
    #[serde(rename = "filled")]
    pub filled_amount: Decimal,

    #[serde(deserialize_with = "de_from_str", rename = "created_timestamp")]
    pub create_time_ns: u64,
}

fn get_base_asset(instrument: &str) -> String {
    match instrument.find('-') {
        Some(index) => instrument[..index].to_string(),
        None => instrument.to_string(),
    }
}

fn get_side(side: &str) -> Side {
    if side == "sell" {
        return Side::Sell;
    }
    Side::Buy
}

fn get_order_type(order_type: &str) -> OrderType {
    if order_type == "limit" {
        return OrderType::Limit;
    }
    OrderType::Market
}

#[derive(Debug, Copy, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AevoOrderStatus {
    #[default]
    Opened,
    Cancelled,
    Filled,
    Partial,
    Expired,
    Rejected,
    StopOrder,
}

impl AevoOrderStatus {
    pub(crate) fn is_finished(self) -> bool {
        matches!(
            self,
            AevoOrderStatus::Cancelled
                | AevoOrderStatus::Filled
                | AevoOrderStatus::Expired
                | AevoOrderStatus::Rejected
        )
    }
}

impl From<AevoOrderStatus> for OrderState {
    fn from(v: AevoOrderStatus) -> Self {
        match v {
            AevoOrderStatus::Opened => OrderState::New,
            AevoOrderStatus::Cancelled => OrderState::Cancelled,
            AevoOrderStatus::Filled => OrderState::Filled,
            AevoOrderStatus::Partial => OrderState::PartiallyFilled,
            AevoOrderStatus::Expired => OrderState::Expired,
            AevoOrderStatus::Rejected => OrderState::Cancelled,
            AevoOrderStatus::StopOrder => OrderState::New,
        }
    }
}

impl From<AevoWsOrder> for Order {
    fn from(v: AevoWsOrder) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        Order {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            side: v.side.into(),
            price: Some(prefix_mul.price2base(v.price)),
            amount: prefix_mul.qty2base(v.amount),
            typ: v.order_type.into(),
            order_id: v.order_id,
            state: v.order_status.into(),
            filled_amount: prefix_mul.qty2base(v.filled_amount),
            // timestamp_ms: v.create_time_ns / 1e6 as u64,
            ..Order::default()
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct AevoWsOrderList {
    #[serde(deserialize_with = "de_from_str")]
    pub timestamp: u64,
    pub orders: Vec<AevoWsOrder>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CancelOrderResult {
    pub order_id: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CancelAllOrdersResult {
    pub success: bool,
    pub order_ids: Vec<String>,
}

// https://api-docs.aevo.xyz/v1.0.2/reference/subcribe-trades
#[derive(Debug, Deserialize)]
pub(crate) struct AevoWsTrade {
    trade_id: String,
    #[serde(deserialize_with = "de_from_str")]
    instrument_id: u64,
    #[serde(rename = "instrument_name")]
    pub symbol: AevoSymbol,
    instrument_type: String,
    side: String,
    #[serde(deserialize_with = "de_from_str")]
    price: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    amount: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    created_timestamp: u64, // Timestamp in UNIX timestamp in nanoseconds. Eg. 1680249600000000000
}

impl From<AevoWsTrade> for Trade {
    fn from(v: AevoWsTrade) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        Trade {
            exchange: EXCHANGE,
            id: hash_string_to_u64(&v.trade_id),
            time_ms: v.created_timestamp / (1e6 as u64),
            symbol: v.symbol.into(),
            price: prefix_mul.price2base(v.price),
            amount: prefix_mul.qty2base(v.amount),
            is_buyer_maker: v.side == "buy",
            count: 0,
        }
    }
}

// https://api-docs.aevo.xyz/v1.0.2/reference/subcribe-fills
#[derive(Debug, Deserialize, Clone)]
pub(crate) struct AevoWsFill {
    pub(crate) trade_id: String, // Unique ID of the trade. If the subscribed account is the taker, this is the same as taker_trade_id. Eg. DwmDn5XnEyiqx5AB5CM4W8bgD137ASX4Lz1XWBYqvpX2
    pub(crate) taker_trade_id: String, // Unique ID of the taker trade. Eg. DwmDn5XnEyiqx5AB5CM4W8bgD137ASX4Lz1XWBYqvpX2
    pub(crate) order_id: String, // Order ID. Eg. 0x4c43e0ab72a4edb72dfe4b129148899815d816837b9a7e22d964b884834639f8
    #[serde(deserialize_with = "de_from_str")]
    pub(crate) instrument_id: u64, // Instrument ID number. Eg. 12
    #[serde(rename = "instrument_name")]
    pub(crate) symbol: AevoSymbol,
    pub(crate) instrument_type: AevoInstrumentType, // Type of instrument. Allowed values: OPTION PERPETUAL
    pub(crate) side: AevoOrderSide,                 // Trade side. Allowed values: buy sell
    pub(crate) fees: Decimal,                       // Fees in USD. Eg. 12.23

    #[serde(rename = "filled")]
    pub(crate) last_amount: Decimal,
    #[serde(rename = "price")]
    pub(crate) last_price: Decimal, // Price in USD. Eg. 12.23

    pub(crate) order_status: AevoOrderStatus, // Order status. Allowed values: partial filled
    pub(crate) liquidity: Liquidity,          // Liquidity side. Allowed values: taker maker
    #[serde(deserialize_with = "de_from_str")]
    pub(crate) created_timestamp: u64, // Created timestamp in UNIX timestamp in nanoseconds. Eg. 1680249600000000000
    pub(crate) system_type: String, // System type for the order. Allowed values: API WEB
}

impl From<AevoWsFill> for Execution {
    fn from(value: AevoWsFill) -> Self {
        let prefix_mul = value.symbol.prefix_mul;
        Self {
            exchange: EXCHANGE,
            symbol: value.symbol.into(),
            last_price: prefix_mul.price2base(value.last_price),
            last_amount: prefix_mul.qty2base(value.last_amount),
            order_id: value.order_id,
            time_ms: value.created_timestamp / 1_000_000,
            local_time_ms: time_ms(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Liquidity {
    #[default]
    Maker,
    Taker,
}

impl From<AevoWsFill> for Trade {
    fn from(v: AevoWsFill) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        Trade {
            exchange: EXCHANGE,
            id: 0,
            time_ms: v.created_timestamp / (1e6 as u64),
            symbol: v.symbol.into(),
            price: prefix_mul.price2base(v.last_price),
            amount: prefix_mul.qty2base(v.last_amount),
            is_buyer_maker: v.side == AevoOrderSide::Buy && v.liquidity == Liquidity::Maker,
            count: 0,
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct AevoWsFillResult {
    #[serde(deserialize_with = "de_from_str")]
    pub timestamp: u64,
    pub fill: AevoWsFill,
}

// https://api-docs.aevo.xyz/v1.0.2/reference/sub-ticker
#[derive(Deserialize, Serialize, Debug, Clone)]
pub(crate) struct AevoWsPriceLevel {
    #[serde(default, deserialize_with = "de_from_str")]
    pub price: Decimal, // Price in USD.
    #[serde(default, deserialize_with = "de_from_str")]
    pub amount: Decimal, // Amount of contracts.
}

#[derive(Deserialize, Serialize, Debug, Clone)]
pub(crate) struct AevoWsTicker {
    #[serde(deserialize_with = "de_from_str")]
    pub(crate) instrument_id: u64,
    #[serde(rename = "instrument_name")]
    pub(crate) symbol: AevoSymbol,
    pub(crate) instrument_type: String,
    #[serde(deserialize_with = "de_from_str")]
    pub(crate) funding_rate: f64,
    pub(crate) mark: AevoWsPriceLevel,
    pub(crate) bid: AevoWsPriceLevel,
    pub(crate) ask: AevoWsPriceLevel,
}

#[derive(Deserialize, Serialize, Debug)]
pub(crate) struct AevoWsTickerList {
    #[serde(deserialize_with = "de_from_str")]
    pub timestamp: u64, // Update timestamp in UNIX timestamp in nanoseconds. Eg. 1680249600000000000
    pub tickers: Vec<AevoWsTicker>,
}

impl From<AevoWsTicker> for BookTicker {
    fn from(v: AevoWsTicker) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        BookTicker {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            // time_ms: 0, // fill in later
            // local_time_ms: common::time_ms(),
            bid_price: prefix_mul.price2base(v.bid.price),
            bid_qty: prefix_mul.qty2base(v.bid.amount),
            ask_price: prefix_mul.price2base(v.ask.price),
            ask_qty: prefix_mul.qty2base(v.ask.amount),
            local_time_ns: common::time_ns(),
            remote_time_ms: 0,
        }
    }
}

impl From<AevoWsTicker> for ex_core::model::MarkPrice {
    fn from(value: AevoWsTicker) -> Self {
        let prefix_mul = value.symbol.prefix_mul;
        Self {
            exchange: EXCHANGE,
            symbol: value.symbol.into(),
            mark_price: prefix_mul.price2base(value.mark.price),
            time_ms: 0,
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct TrivialResponse {}

pub(crate) fn get_aevo_symbol_prefix(symbol: &Symbol) -> Option<String> {
    SWAP_SYMBOLS_TO_INSTRUMENTS.get(symbol).map(|ins| {
        format!(
            "{}{}",
            if ins.symbol.prefix_mul > 1 {
                ins.symbol.prefix_mul.to_string()
            } else {
                "".to_string()
            },
            ins.symbol.inner.base
        )
    })
}

#[cfg(test)]
mod tests {
    use crate::model::AevoSymbol;

    // https://api.aevo.xyz/markets?instrument_type=PERPETUAL
    #[test]
    fn test_parse_aevo_symbol_prefix_mul() {
        for (str, prefix_mul, base) in [
            ("ETH", 1, "ETH"),
            ("10000SATS", 10000, "SATS"),
            ("1000BONK", 1000, "BONK"),
            ("1000BONK-PERP", 1000, "BONK"),
            ("1000PEPE", 1000, "PEPE"),
        ] {
            let symbol: AevoSymbol = str.parse().unwrap();
            assert_eq!(symbol.prefix_mul, prefix_mul);
            assert_eq!(symbol.inner.base, base);
        }
    }
}
