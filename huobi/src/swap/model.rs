use std::{
    fmt::{self, Display, Formatter},
    str::FromStr,
    vec,
};

use crate::generate_unique_id;
use crate::swap::ws::SubRspSucceced;
use chrono::Utc;
use common::{
    serde_aux::{de_default_on_null, de_from_str},
    Error,
};
use ex_core::{
    Account, Asset, BalanceWs, BookTicker, CommissionRate, ExConfig, Execution, ExecutionType,
    FundingWs, Income, IncomeType, Kline, MarkPrice, Market, Order, OrderBook, OrderId, OrderState,
    OrderType, PosSide, Position, QuoteCcy, Side, Subscribe, Symbol, Ticker, TimeInForce, Trade,
    QUOTE_LEN, USDT,
};
use once_cell::sync::Lazy;
use rust_decimal::{prelude::ToPrimitive, Decimal};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Deserializer, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};
use sonic_rs::{json, Value};

use super::{
    rest::{generate_signature, now, HuobiSwapRest, EXCHANGE, SIGNATURE_METHOD, SIGNATURE_VERSION},
    ws::{
        GenerateSubMsg, Pong, BBO, DEPTH_UPDATE_EX, FUNDING_RATE, MARKET, MARK_PRICE, ORDERS_CROSS,
        POSITIONS_CROSS, PUBLIC,
    },
};

pub static MULTIPLIER_CACHE: Lazy<FxHashMap<Symbol, Decimal>> = Lazy::new(|| {
    let mut map = FxHashMap::default();
    for contract in HuobiSwapRest::new(ExConfig::default()).markets().unwrap() {
        map.insert(contract.pair.0, contract.contract_size);
    }
    map
});

/// 币数转换成张数
fn base_to_qty(symbol: &Symbol, amount: Decimal) -> Result<u64, common::Error> {
    let multiplier = MULTIPLIER_CACHE.get(symbol).unwrap_or(&Decimal::ONE);
    let volume = amount / multiplier;
    if volume.is_integer() {
        Ok(volume.to_u64().unwrap_or_default())
    } else {
        Err(Error::reason(
            common::err!("Invalid volume:{volume},the volume should be integer"),
            common::error::ErrReason::BadPrecision,
        ))
    }
}

/// 张数转换成币数
pub fn qty_to_base(symbol: &Symbol, volume: Decimal) -> Decimal {
    let multiplier = MULTIPLIER_CACHE.get(symbol).unwrap_or(&Decimal::ONE);
    volume * multiplier
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HbSymbol(pub Symbol);

impl Display for HbSymbol {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            self.0.base.to_lowercase(),
            self.0.quote.to_string().to_lowercase()
        )
    }
}

impl Serialize for HbSymbol {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        String::serialize(&self.to_string(), serializer)
    }
}

impl<'de> Deserialize<'de> for HbSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        if symbol.len() <= QUOTE_LEN {
            return Ok(Self(Symbol::new(&symbol)));
        }

        for quote_len in [4, 3] {
            let len = symbol.len();
            let mid = len - quote_len;
            let (base, quote) =
                unsafe { (symbol.get_unchecked(0..mid), symbol.get_unchecked(mid..len)) };
            let quote = serde_plain::from_str(&quote.to_uppercase());
            if let Ok(quote) = quote {
                return Ok(Self(Symbol {
                    base: base.to_string().to_uppercase(),
                    quote,
                }));
            }
            if quote_len == 3 {
                return Ok(Self(Symbol {
                    base: base.to_string().to_uppercase(),
                    quote: QuoteCcy::Other,
                }));
            }
        }
        unreachable!()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContractCode(pub Symbol);

impl Display for ContractCode {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}-{}",
            self.0.base.to_lowercase(),
            self.0.quote.to_string().to_lowercase()
        )
    }
}

impl Serialize for ContractCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        String::serialize(&self.to_string(), serializer)
    }
}

impl<'de> Deserialize<'de> for ContractCode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        let mut iter = symbol.split('-');
        let base = iter
            .next()
            .ok_or_else(|| serde::de::Error::custom("invalid symbol"))?;
        let quote = iter
            .next()
            .ok_or_else(|| serde::de::Error::custom("invalid symbol"))?;
        Ok(Self(Symbol {
            base: base.to_string().to_uppercase(),
            quote: serde_plain::from_str(&quote.to_uppercase())
                .map_err(serde::de::Error::custom)?,
        }))
    }
}

impl ContractCode {
    fn multiplier(&self) -> Decimal {
        MULTIPLIER_CACHE
            .get(&self.0)
            .copied()
            .unwrap_or(Decimal::ONE)
    }
}

#[derive(Debug, Serialize)]
pub struct TickerReq {
    pub contract_code: Option<ContractCode>,
    pub business_type: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TickerRsp {
    contract_code: ContractCode,
    amount: Decimal,
    #[serde[deserialize_with = "de_default_on_null"]]
    bid: (Decimal, Decimal),
    #[serde[deserialize_with = "de_default_on_null"]]
    ask: (Decimal, Decimal),
    open: Decimal,
    close: Decimal,
    low: Decimal,
    high: Decimal,
    vol: Decimal,
    ts: u64,
}

impl Into<Ticker> for TickerRsp {
    fn into(self) -> Ticker {
        Ticker {
            symbol: self.contract_code.0,
            end_time: self.ts,
            high_price: self.high,
            low_price: self.low,
            open_price: self.open,
            last_price: self.close,
            volume: self.amount,
            quote_volume: self.vol,
            price_change: self.close - self.open,
            price_change_percent: if self.open.is_zero() {
                Decimal::ZERO
            } else {
                (self.close - self.open) / self.open
            },
        }
    }
}

impl Into<BookTicker> for TickerRsp {
    fn into(self) -> BookTicker {
        let mul = self.contract_code.multiplier();
        let symbol = self.contract_code.0;
        BookTicker {
            bid_qty: self.bid.1 * mul,
            ask_qty: self.ask.1 * mul,
            exchange: EXCHANGE,
            symbol,
            remote_time_ms: self.ts,
            local_time_ns: common::time_ns(),
            bid_price: self.bid.0,
            ask_price: self.ask.0,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct DepthReq {
    pub contract_code: ContractCode,
    #[serde(rename = "type")]
    pub depth_type: String,
}

impl DepthReq {
    pub fn new(symbol: Symbol, depth_type: u32) -> Self {
        let depth_type = format!("step{}", depth_type);
        Self {
            contract_code: ContractCode(symbol),
            depth_type,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct DepthRsp {
    asks: Vec<(Decimal, Decimal)>,
    bids: Vec<(Decimal, Decimal)>,
    ts: u64,
}

impl DepthRsp {
    pub fn to_base(self, symbol: Symbol) -> OrderBook {
        let symbol = ContractCode(symbol);
        let mul = symbol.multiplier();
        OrderBook {
            exchange: EXCHANGE,
            symbol: Default::default(),
            time_ms: self.ts,
            asks: self.asks.into_iter().map(|x| (x.0, x.1 * mul)).collect(),
            bids: self.bids.into_iter().map(|x| (x.0, x.1 * mul)).collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct KlineReq {
    pub contract_code: ContractCode,
    pub period: &'static str,
    pub size: u64,
}

impl KlineReq {
    pub fn new(symbol: Symbol, from: u64, to: u64) -> Self {
        Self {
            contract_code: ContractCode(symbol),
            period: "1min",
            size: (to - from) / 60_000,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct KlineRsp {
    id: u64,
    #[serde(deserialize_with = "de_from_str")]
    count: u32,
    open: Decimal,
    close: Decimal,
    low: Decimal,
    high: Decimal,
    vol: Decimal,
    trade_turnover: Decimal,
}

impl Into<Kline> for KlineRsp {
    fn into(self) -> Kline {
        let start_ms = self.id * 1000;
        Kline {
            start_ms,
            end_ms: start_ms + 60_000,
            high: self.high,
            low: self.low,
            open: self.open,
            close: self.close,
            volume: self.vol,
            turnover: self.trade_turnover,
            trades: Some(self.count),
            buyer_taker_volume: None,
            buyer_taker_turnover: None,
            is_finish: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ContractInfoReq {
    pub pair: ContractCode,
}

impl ContractInfoReq {
    pub fn new(symbol: Symbol) -> Self {
        Self {
            pair: ContractCode(symbol),
        }
    }
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct ContractInfoRsp {
    pub symbol: String,
    pub contract_size: Decimal,
    price_tick: Decimal,
    pair: ContractCode,
}

impl Into<Market> for ContractInfoRsp {
    fn into(self) -> Market {
        let symbol = self.pair.0;
        Market {
            symbol: symbol.clone(),
            base_asset: symbol.base,
            quote_asset: symbol.quote.to_string(),
            tick_size: self.price_tick,
            amount_size: self.contract_size,
            price_precision: self.price_tick.scale() as u8,
            amount_precision: self.contract_size.scale() as u8,
            min_qty: self.contract_size,
            ..Default::default()
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SymbolReq {
    pub contract_code: ContractCode,
}

impl SymbolReq {
    pub fn new(symbol: Symbol) -> Self {
        Self {
            contract_code: ContractCode(symbol),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct FundingRateRsp {
    pub contract_code: ContractCode,
    #[serde(deserialize_with = "de_default_on_null")]
    pub funding_rate: Decimal,
    #[serde(deserialize_with = "de_from_str_plus")]
    pub funding_time: u64,
}

pub fn de_from_str_plus<'de, T, D>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: FromStr + Default + serde::Deserialize<'de>,
    <T as FromStr>::Err: Display,
{
    let s = Option::<String>::deserialize(deserializer)?;
    Ok(s.map(|s| s.parse::<T>().unwrap_or_default())
        .unwrap_or_default())
}

#[derive(Debug, Deserialize)]
pub struct FundingPeriodRsp {
    pub contract_code: ContractCode,
    pub settle_period: u32,
}

#[derive(Debug, Deserialize)]
pub struct PositionLimitListRsp {
    pub contract_code: ContractCode,
    pub list: Vec<PositionLimitRsp>,
}

#[derive(Debug, Deserialize)]
pub struct PositionLimitRsp {
    pub lever_rate: u8,
    pub buy_limit_value: Decimal,
}

#[derive(Debug, Deserialize)]
pub struct AccountRsp {
    margin_balance: Decimal,
    margin_frozen: Decimal,
    profit_unreal: Decimal,
    withdraw_available: Decimal,
    contract_detail: Vec<ContractDetail>,
}

impl Into<Account> for AccountRsp {
    fn into(self) -> Account {
        Account {
            exchange: EXCHANGE,
            balance: self.margin_balance,
            margin_balance: self.margin_balance,
            available_balance: self.withdraw_available,
            frozen_balance: self.margin_frozen,
            unrealized_pnl: self.profit_unreal,
            assets: self
                .contract_detail
                .into_iter()
                .filter(|c| !c.margin_position.is_zero())
                .map(Into::into)
                .collect(),
            max_withdraw: self.withdraw_available,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ContractDetail {
    symbol: String,
    margin_position: Decimal,
    margin_frozen: Decimal,
    margin_available: Decimal,
    profit_unreal: Decimal,
}

impl Into<Asset> for ContractDetail {
    fn into(self) -> Asset {
        Asset {
            asset: self.symbol,
            balance: self.margin_position,
            available_balance: self.margin_available,
            frozen_balance: self.margin_frozen,
            unrealized_pnl: self.profit_unreal,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct IncomeReq {
    pub mar_acct: String,
    pub contract: Option<ContractCode>,
    pub start_time: Option<u64>,
    pub end_time: Option<u64>,
    pub r#type: Option<String>,
}

impl IncomeReq {
    pub fn new(symbol: Option<Symbol>, start_ms: u64, end_ms: u64, r#type: Option<String>) -> Self {
        Self {
            mar_acct: USDT.to_string(),
            contract: symbol.map(ContractCode),
            start_time: Some(start_ms),
            end_time: Some(end_ms),
            r#type,
        }
    }
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct IncomeRsp {
    pub id: u64,
    pub ts: u64,
    pub asset: String,
    pub contract_code: Option<ContractCode>,
    pub margin_account: String,
    pub face_margin_account: String,
    pub r#type: u32,
    pub amount: Decimal,
}

impl Into<Income> for IncomeRsp {
    fn into(self) -> Income {
        Income {
            exchange: EXCHANGE,
            symbol: self.contract_code.map(|c| c.0),
            asset: self.asset,
            income: self.amount,
            income_type: into_income_type(self.r#type),
            time: Utc::now(),
            trade_id: Some(self.id.to_string()),
            info: "".to_string(),
        }
    }
}

pub fn from_income_type(income_type: IncomeType) -> Vec<u8> {
    match income_type {
        IncomeType::Transfer => vec![14, 15, 34, 35, 36, 37, 38, 39],
        IncomeType::Commission => vec![5, 6, 7, 8, 11],
        IncomeType::FundingFee => vec![30, 31],
        IncomeType::CommissionRebate => vec![29],
        IncomeType::InsuranceClear => vec![12, 13, 19],
        IncomeType::ReferralKickback => vec![29],
        IncomeType::RealizedPnl => vec![],
        IncomeType::Other => vec![3, 4, 9, 10, 26, 28],
    }
}

fn into_income_type(income_type: u32) -> IncomeType {
    match income_type {
        14 | 15 | 34 | 35 | 36 | 37 | 38 | 39 => IncomeType::Transfer,
        5 | 6 | 7 | 8 | 11 => IncomeType::Commission,
        30 | 31 => IncomeType::FundingFee,
        29 => IncomeType::CommissionRebate,
        12 | 13 | 19 => IncomeType::InsuranceClear,
        3 | 4 | 9 | 10 | 26 | 28 => IncomeType::Other,
        _ => IncomeType::Other,
    }
}

#[derive(Debug, Serialize)]
pub struct LeverageReq {
    pub pair: ContractCode,
    pub contract_type: &'static str,
    pub lever_rate: u8,
}

impl LeverageReq {
    pub fn new(pair: Symbol, lever_rate: u8) -> Self {
        Self {
            pair: ContractCode(pair),
            contract_type: "swap",
            lever_rate,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CurrentPositionLimit {
    pub buy_limit: Decimal,
}

#[derive(Debug, Serialize)]
pub struct AccountReq {
    pub margin_account: &'static str,
}

impl Default for AccountReq {
    fn default() -> Self {
        Self {
            margin_account: USDT,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
enum PositionMode {
    #[serde(rename = "single_side")]
    SingleSide,
    #[serde(rename = "dual_side")]
    DualSide,
}

impl PositionMode {
    pub fn is_dual_side(&self) -> bool {
        self == &Self::DualSide
    }
}

#[derive(Debug, Deserialize)]
pub struct PositionModeRsp {
    position_mode: PositionMode,
}

impl PositionModeRsp {
    pub fn is_dual_side(&self) -> bool {
        self.position_mode.is_dual_side()
    }
}

#[derive(Debug, Serialize)]
pub struct SwitchPositionModeReq {
    pub margin_account: &'static str,
    position_mode: PositionMode,
}

impl SwitchPositionModeReq {
    pub fn new(in_dual_side: bool) -> Self {
        let position_mode = if in_dual_side {
            PositionMode::DualSide
        } else {
            PositionMode::SingleSide
        };
        Self {
            margin_account: USDT,
            position_mode,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct EmptyRsp {}

#[derive(Debug, Deserialize)]
pub struct PositionRsp {
    contract_code: ContractCode,
    margin_mode: String,
    volume: Decimal,
    cost_open: Decimal,
    profit_unreal: Decimal,
    position_margin: Decimal,
    lever_rate: u8,
    direction: String,
    last_price: Decimal,
    liquidation_price: Option<Decimal>,
    adl_risk_percent: Option<u8>,
}

impl Into<Position> for PositionRsp {
    fn into(self) -> Position {
        let symbol = self.contract_code.0;
        Position {
            exchange: EXCHANGE,
            position_amt: qty_to_base(&symbol, self.volume),
            symbol,
            position_side: if self.direction == "buy" {
                PosSide::Long
            } else {
                PosSide::Short
            },
            leverage: self.lever_rate,
            entry_price: self.cost_open,
            unrealized_profit: self.profit_unreal,
            mark_price: self.last_price,
            liq_price: self.liquidation_price,
            adl: self.adl_risk_percent.unwrap_or_default(),
            initial_margin: self.position_margin,
            maint_margin: self.position_margin,
            isolated: self.margin_mode != "cross",
            open_time: None,
            tp_price: None,
            sl_price: None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct FeeRsp {
    contract_code: ContractCode,
    open_maker_fee: Decimal,
    open_taker_fee: Decimal,
}

impl Into<CommissionRate> for FeeRsp {
    fn into(self) -> CommissionRate {
        CommissionRate {
            symbol: self.contract_code.0,
            maker_commission_rate: self.open_maker_fee,
            taker_commission_rate: self.open_taker_fee,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct OrderReq<'a> {
    pub contract_code: ContractCode,
    pub order_id: OrderId<'a>,
}

impl<'a> OrderReq<'a> {
    pub fn new(symbol: Symbol, order_id: OrderId<'a>) -> Self {
        Self {
            contract_code: ContractCode(symbol),
            order_id,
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

impl OffSet {
    fn get_pos_side(&self, side: Side) -> PosSide {
        match (self, side) {
            (Self::Open, Side::Buy) | (Self::Close, Side::Sell) | (Self::Both, Side::Buy) => {
                PosSide::Long
            }
            (Self::Open, Side::Sell) | (Self::Close, Side::Buy) | (Self::Both, Side::Sell) => {
                PosSide::Short
            }
        }
    }

    fn from_sides(pos_side: PosSide, side: Side) -> Self {
        match (pos_side, side) {
            (PosSide::Long, Side::Buy) | (PosSide::Short, Side::Sell) => Self::Open,
            (PosSide::Long, Side::Sell) | (PosSide::Short, Side::Buy) => Self::Close,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum HbOrderType {
    Market,
    Limit,
    Opponent,
    PostOnly,
    Optimal5,
    Optimal10,
    Optimal20,
    Ioc,
    Fok,
    OpponentIoc,
    Optimal5Ioc,
    Optimal10Ioc,
    Optimal20Ioc,
    OpponentFok,
    Optimal5Fok,
    Optimal10Fok,
    Optimal20Fok,
}

impl Into<OrderType> for HbOrderType {
    fn into(self) -> OrderType {
        match self {
            Self::Market => OrderType::Market,
            _ => OrderType::Limit,
        }
    }
}

impl From<(OrderType, TimeInForce)> for HbOrderType {
    fn from((typ, tif): (OrderType, TimeInForce)) -> Self {
        match (typ, tif) {
            (OrderType::Limit, TimeInForce::GTC) => Self::Limit,
            (OrderType::Limit, TimeInForce::MakerOnly) => Self::PostOnly,
            (OrderType::Limit, TimeInForce::IOC) => Self::Ioc,
            (OrderType::Limit, TimeInForce::FOK) => Self::Fok,
            _ => Self::Market,
        }
    }
}

impl Into<TimeInForce> for HbOrderType {
    fn into(self) -> TimeInForce {
        match self {
            Self::Market
            | Self::Opponent
            | Self::Limit
            | Self::Optimal10
            | Self::Optimal20
            | Self::Optimal5 => TimeInForce::GTC,
            Self::Ioc
            | Self::OpponentIoc
            | Self::Optimal5Ioc
            | Self::Optimal10Ioc
            | Self::Optimal20Ioc => TimeInForce::IOC,
            Self::Fok
            | Self::OpponentFok
            | Self::Optimal5Fok
            | Self::Optimal10Fok
            | Self::Optimal20Fok => TimeInForce::FOK,
            Self::PostOnly => TimeInForce::MakerOnly,
        }
    }
}

#[derive(Serialize_repr, Deserialize_repr, Debug, Clone)]
#[repr(u8)]
pub enum HbOrderState {
    Ready = 1,
    Submitting,
    Submitted,
    PartialFilled,
    PartialCanceled,
    Filled,
    Canceled,
    Canceling = 11,
}

impl Into<OrderState> for HbOrderState {
    fn into(self) -> OrderState {
        match self {
            Self::Ready | Self::Submitting | Self::Submitted => OrderState::New,
            Self::PartialFilled | Self::PartialCanceled => OrderState::PartiallyFilled,
            Self::Filled => OrderState::Filled,
            Self::Canceled | Self::Canceling => OrderState::Cancelled,
        }
    }
}

impl From<HbOrderState> for ExecutionType {
    fn from(state: HbOrderState) -> Self {
        match state {
            HbOrderState::Ready | HbOrderState::Submitting | HbOrderState::Submitted => Self::New,
            HbOrderState::PartialFilled | HbOrderState::PartialCanceled | HbOrderState::Filled => {
                Self::Trade
            }
            HbOrderState::Canceled | HbOrderState::Canceling => Self::Canceled,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct OrdersReq {
    pub pair: Option<ContractCode>,
    pub page_size: u8,
}

impl OrdersReq {
    pub fn new(symbol: Option<Symbol>) -> Self {
        Self {
            pair: symbol.map(ContractCode),
            page_size: 50,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct OrderRsp {
    pub orders: Vec<Orders>,
}

#[derive(Debug, Deserialize)]
pub struct Orders {
    contract_code: ContractCode,
    volume: Decimal,
    price: Decimal,
    order_price_type: HbOrderType,
    direction: Side,
    order_id: u64,
    client_order_id: Option<String>,
    offset: OffSet,
    status: HbOrderState,
    trade_volume: Decimal,
    #[serde(deserialize_with = "de_default_on_null")]
    trade_avg_price: Decimal,
    last_price: Option<Decimal>,
    profit: Decimal,
    reduce_only: u8,
    fee: Decimal,
    fee_asset: String,
    // created_at: u64,
}

impl Into<Order> for Orders {
    fn into(self) -> Order {
        let mul = self.contract_code.multiplier();
        Order {
            exchange: EXCHANGE,
            amount: self.volume * mul,
            symbol: self.contract_code.0,
            side: self.direction,
            price: Some(self.price),
            position_side: self.offset.get_pos_side(self.direction),
            reduce_only: self.reduce_only == 1,
            typ: self.order_price_type.into(),
            time_in_force: self.order_price_type.into(),
            order_id: self.order_id.to_string(),
            custom_order_id: self.client_order_id,
            user_id: Default::default(),
            state: self.status.into(),
            filled_amount: self.trade_volume * mul,
            avg_price: self.trade_avg_price,
            // TODO huobi rest 无法获取上次成交价格数量
            last_amount: self.trade_volume * mul,
            last_price: self.last_price.unwrap_or_default(),
            pnl: self.profit,
            fee: self.fee,
            fee_ccy: self.fee_asset,
            ..Default::default()
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PlaceOrderReq {
    pub contract_code: ContractCode,
    pub reduce_only: u8,
    pub client_order_id: Option<u64>,
    pub price: Decimal,
    pub volume: u64,
    pub direction: Side,
    pub offset: OffSet,
    pub lever_rate: u8,
    pub order_price_type: HbOrderType,
}

impl PlaceOrderReq {
    pub fn from(order: &Order, lever_rate: u8) -> Result<Self, common::Error> {
        let contract_code = ContractCode(order.symbol.to_owned());
        let volume = base_to_qty(&contract_code.0, order.amount)?;
        Ok(Self {
            contract_code,
            reduce_only: order.reduce_only as u8,
            client_order_id: order
                .custom_order_id
                .to_owned()
                .map(|id| id.parse().unwrap_or_default()),
            price: order.price.unwrap_or(Decimal::ZERO),
            volume,
            direction: order.side,
            offset: OffSet::from_sides(order.position_side, order.side),
            lever_rate,
            order_price_type: (order.typ, order.time_in_force).into(),
        })
    }
}

#[derive(Debug, Deserialize)]
pub struct PlaceOrderRsp {
    pub order_id_str: String,
}

#[derive(Debug, Serialize)]
pub struct TradeReq {
    pub pair: ContractCode,
    pub start_time: Option<u64>,
    pub end_time: Option<u64>,
    pub trade_type: u8,
}

impl TradeReq {
    pub fn new(symbol: Symbol, start_ms: Option<u64>, end_ms: Option<u64>) -> Self {
        Self {
            pair: ContractCode(symbol),
            start_time: start_ms,
            end_time: end_ms,
            trade_type: 0,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct TradeRsp {
    pub order_id_str: String,
    match_id: u64,
    contract_code: ContractCode,
    trade_volume: Decimal,
    trade_price: Decimal,
    create_date: u64,
    role: String,
}

impl Into<Trade> for TradeRsp {
    fn into(self) -> Trade {
        Trade {
            exchange: EXCHANGE,
            id: self.match_id,
            time_ms: self.create_date,
            amount: qty_to_base(&self.contract_code.0, self.trade_volume),
            symbol: self.contract_code.0,
            price: self.trade_price,
            is_buyer_maker: self.role == "maker",
            count: 1,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AuthReq {
    op: &'static str,
    #[serde(rename = "type")]
    auth_type: &'static str,
    #[serde(rename = "AccessKeyId")]
    access_key_id: String,
    #[serde(rename = "SignatureMethod")]
    signature_method: &'static str,
    #[serde(rename = "SignatureVersion")]
    signature_version: String,
    #[serde(rename = "Timestamp")]
    timestamp: String,
    #[serde(rename = "Signature")]
    signature: String,
}

impl AuthReq {
    pub fn new(host: &str, path: &str, config: &ExConfig) -> Result<Self, Error> {
        let timestamp = now();
        let (_, signature) = generate_signature((), &timestamp, "GET", host, path, config)?;
        Ok(Self {
            op: "auth",
            auth_type: "api",
            access_key_id: config.key.clone(),
            signature_method: SIGNATURE_METHOD,
            signature_version: SIGNATURE_VERSION.to_string(),
            timestamp,
            signature,
        })
    }
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct AuthRsp {
    pub op: String,
    pub r#type: String,
    pub ts: u64,
    #[serde(rename = "err-code")]
    pub err_code: u16,
    pub data: Option<AuthData>,
    #[serde(rename = "err-msg")]
    pub err_msg: Option<String>,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct AuthData {
    #[serde(rename = "user-id")]
    pub user_id: String,
}

#[derive(Debug, Serialize, Clone)]
pub struct PubSubscribe {
    #[serde(skip_serializing_if = "Option::is_none")]
    unsub: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub: Option<String>,
    id: String,
}

impl PubSubscribe {
    pub fn new(symbol: Symbol, typ: &str, is_sub: bool, id: String) -> Self {
        let msg = format!(
            "{}.{}.{}",
            MARKET,
            ContractCode(symbol).to_string().to_uppercase(),
            typ
        );
        let (sub, unsub) = if is_sub {
            (Some(msg), None)
        } else {
            (None, Some(msg))
        };
        Self { id, sub, unsub }
    }
}

impl GenerateSubMsg for PubSubscribe {
    fn generate(sub: &Subscribe, is_sub: bool) -> Result<Vec<String>, Error>
    where
        Self: std::marker::Sized,
    {
        let symbols = sub.symbols.to_owned();
        if sub.book_ticker_cb.is_some() {
            return symbols
                .clone()
                .into_iter()
                .map(|s| {
                    let sub = Self::new(s, BBO, is_sub, generate_unique_id());
                    sonic_rs::to_string(&sub).map_err(common::Error::from)
                })
                .collect::<Result<Vec<String>, common::Error>>();
        }
        if sub.depth_cb.is_some() {
            return symbols
                .clone()
                .into_iter()
                .map(|s| {
                    let sub = Self::new(s, DEPTH_UPDATE_EX, is_sub, generate_unique_id());
                    sonic_rs::to_string(&sub).map_err(common::Error::from)
                })
                .collect::<Result<Vec<String>, common::Error>>();
        }
        if sub.mark_price_cb.is_some() {
            return symbols
                .into_iter()
                .map(|s| {
                    let sub = Self::new(
                        s,
                        &format!("{}.1min", MARK_PRICE),
                        is_sub,
                        generate_unique_id(),
                    );
                    sonic_rs::to_string(&sub).map_err(common::Error::from)
                })
                .collect::<Result<Vec<String>, common::Error>>();
        }

        Err(Error::new(&format!("Huobi unsupported sub: {}", sub)))
    }
}

#[derive(Debug, Serialize, Clone)]
pub struct PriSubscribe {
    pub op: &'static str,
    pub cid: String,
    pub topic: String,
}

impl PriSubscribe {
    pub fn new(
        pre_typ: &str,
        symbol: Option<Symbol>,
        typ: Option<&str>,
        is_sub: bool,
        cid: String,
        is_all_symbol: bool,
    ) -> Self {
        let symbol = if is_all_symbol {
            ".*".to_string()
        } else {
            symbol
                .map(ContractCode)
                .map(|s| format!(".{}", s.to_string().to_uppercase()))
                .unwrap_or_default()
        };
        let topic = format!(
            "{}{}{}",
            pre_typ,
            symbol,
            typ.map(|t| format!(".{}", t)).unwrap_or_default()
        );
        let op = if is_sub { "sub" } else { "unsub" };
        Self { op, cid, topic }
    }
}

impl GenerateSubMsg for PriSubscribe {
    fn generate(sub: &Subscribe, is_sub: bool) -> Result<Vec<String>, Error>
    where
        Self: std::marker::Sized,
    {
        let (pre_tpy, typ) = if sub.funding_rate_cb.is_some() {
            (PUBLIC, Some(FUNDING_RATE))
        } else if sub.pos_update_cb.is_some() {
            (POSITIONS_CROSS, None)
        } else if sub.order_update_cb.is_some() {
            (ORDERS_CROSS, None)
        } else {
            return Ok(vec![]);
        };
        if sub.is_all_symbol {
            let sub = Self::new(pre_tpy, None, typ, is_sub, generate_unique_id(), true);
            sonic_rs::to_string(&sub)
                .map_err(common::Error::from)
                .map(|s| vec![s])
        } else {
            let symbols = sub.symbols.to_owned();
            symbols
                .into_iter()
                .map(|s| {
                    let sub = Self::new(pre_tpy, Some(s), typ, is_sub, generate_unique_id(), false);
                    sonic_rs::to_string(&sub).map_err(common::Error::from)
                })
                .collect()
        }
    }
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct PubSubRsp {
    pub id: String,
    pub status: Option<String>,
    pub subbed: Option<String>,
    pub unsubbed: Option<String>,
    pub ts: Option<u64>,
    #[serde(rename = "err-code")]
    pub err_code: Option<Value>,
    #[serde(rename = "err-msg")]
    pub err_msg: Option<String>,
}

impl SubRspSucceced for PubSubRsp {
    fn succeeded(&self) -> bool {
        self.err_code.is_none()
    }
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct PriSubRsp {
    pub op: String,
    pub cid: String,
    pub topic: String,
    pub ts: u64,
    #[serde(rename = "err-code")]
    pub err_code: u16,
    #[serde(rename = "err-msg")]
    pub err_msg: Option<String>,
}

impl SubRspSucceced for PriSubRsp {
    fn succeeded(&self) -> bool {
        self.err_code == 0
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountHeartbeat {
    pub op: String,
    pub ts: String,
}

impl Pong for AccountHeartbeat {
    fn pong(&mut self) -> String {
        sonic_rs::to_string(&json!(
            {
                "op": "pong",
                "ts": self.ts,
            }
        ))
        .unwrap()
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneralHeartbeat {
    pub ping: u64,
}

impl Pong for GeneralHeartbeat {
    fn pong(&mut self) -> String {
        sonic_rs::to_string(&json!({
            "pong": self.ping,
        }))
        .unwrap()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Channel {
    BookTicker,
    MarkPrice,
    Funding,
    Order,
    Position,
    Account,
    Depth,
}

#[derive(Debug, Deserialize)]
pub struct WsBboRsp {
    #[serde(deserialize_with = "de_default_on_null")]
    ask: (Decimal, Decimal),
    #[serde(deserialize_with = "de_default_on_null")]
    bid: (Decimal, Decimal),
}

impl WsBboRsp {
    pub fn to_base(self, symbol: Symbol, time_ms: u64) -> BookTicker {
        let symbol = ContractCode(symbol);
        let mul = symbol.multiplier();
        BookTicker {
            exchange: EXCHANGE,
            symbol: symbol.0,
            remote_time_ms: time_ms,
            local_time_ns: common::time_ns(),
            bid_price: self.bid.0,
            bid_qty: self.bid.1 * mul,
            ask_price: self.ask.0,
            ask_qty: self.ask.1 * mul,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct MarkPriceRspWs {
    close: Decimal,
}

impl MarkPriceRspWs {
    pub fn to_base(self, symbol: Symbol, time_ms: u64) -> MarkPrice {
        MarkPrice {
            exchange: EXCHANGE,
            mark_price: self.close,
            symbol,
            time_ms,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct FundingRspWs {
    contract_code: ContractCode,
    funding_rate: Decimal,
}

impl Into<FundingWs> for FundingRspWs {
    fn into(self) -> FundingWs {
        FundingWs {
            exchange: EXCHANGE,
            symbol: self.contract_code.0,
            funding_rate: self.funding_rate,
        }
    }
}

#[derive(Debug, Deserialize, Clone, Default)]
pub struct TradeRspWs {
    trade_id: u64,
    trade_volume: Decimal,
    trade_price: Decimal,
    created_at: u64,
    role: String,
}

impl TradeRspWs {
    pub fn to_base(self, symbol: Symbol) -> Trade {
        let symbol = ContractCode(symbol);
        let trade = self;
        Trade {
            exchange: EXCHANGE,
            id: trade.trade_id,
            time_ms: trade.created_at,
            amount: trade.trade_volume * symbol.multiplier(),
            symbol: symbol.0,
            price: trade.trade_price,
            is_buyer_maker: trade.role == "maker",
            count: 1,
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
pub struct OrdersRspWs {
    pub contract_code: ContractCode,
    #[serde(deserialize_with = "de_from_str")]
    uid: u64,
    order_id: u64,
    client_order_id: Option<u64>,
    trade_volume: Decimal,
    volume: Decimal,
    direction: Side,
    offset: OffSet,
    price: Decimal,
    created_at: u64,
    order_price_type: HbOrderType,
    reduce_only: u8,
    status: HbOrderState,
    profit: Decimal,
    fee: Decimal,
    fee_asset: String,
    trade_avg_price: Decimal,
    pub trade: Vec<TradeRspWs>,
}

impl OrdersRspWs {
    fn last_trade_price(&self) -> Decimal {
        self.trade.last().map(|x| x.trade_price).unwrap_or_default()
    }
    fn last_trade_amount(&self) -> Decimal {
        self.trade
            .last()
            .map(|x| qty_to_base(&self.contract_code.0, x.trade_volume))
            .unwrap_or_default()
    }
}

impl From<OrdersRspWs> for Order {
    fn from(order: OrdersRspWs) -> Self {
        let mul = order.contract_code.multiplier();
        Order {
            exchange: EXCHANGE,
            last_amount: order.last_trade_amount(),
            last_price: order.last_trade_price(),
            filled_amount: order.trade_volume * mul,
            side: order.direction,
            price: Some(order.price),
            amount: order.volume * mul,
            position_side: order.offset.get_pos_side(order.direction),
            reduce_only: order.reduce_only == 1,
            typ: order.order_price_type.into(),
            time_in_force: order.order_price_type.into(),
            order_id: order.order_id.to_string(),
            custom_order_id: order.client_order_id.map(|id| id.to_string()),
            user_id: order.uid,
            state: order.status.into(),
            avg_price: order.price,
            pnl: order.profit,
            fee: order.fee,
            fee_ccy: order.fee_asset,
            symbol: order.contract_code.0,
            ..Default::default()
        }
    }
}

impl From<OrdersRspWs> for Execution {
    fn from(order: OrdersRspWs) -> Self {
        Execution {
            exchange: EXCHANGE,
            last_amount: order.last_trade_amount(),
            last_price: order.last_trade_price(),
            filled_amount: qty_to_base(&order.contract_code.0, order.trade_volume),
            time_ms: order.created_at,
            local_time_ms: common::time_ms(),
            symbol: order.contract_code.0,
            execution_type: order.status.into(),
            order_id: order.order_id.to_string(),
            custom_order_id: order
                .client_order_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            average_price: order.trade_avg_price,
            side: None,
            fee: None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct PositionRspWs {
    pub data: Vec<PositionRspWsData>,
}

#[derive(Debug, Deserialize)]
pub struct PositionRspWsData {
    contract_code: ContractCode,
    volume: Decimal,
    cost_open: Decimal,
    profit_unreal: Decimal,
    position_margin: Decimal,
    lever_rate: u8,
    direction: Side,
    last_price: Decimal,
    position_mode: PositionMode,
    adl_risk_percent: Option<u8>,
}

impl From<PositionRspWsData> for Position {
    fn from(data: PositionRspWsData) -> Self {
        Position {
            exchange: EXCHANGE,
            position_amt: qty_to_base(&data.contract_code.0, data.volume),
            symbol: data.contract_code.0,
            position_side: if data.direction == Side::Buy {
                PosSide::Long
            } else {
                PosSide::Short
            },
            leverage: data.lever_rate,
            entry_price: data.cost_open,
            unrealized_profit: data.profit_unreal,
            mark_price: data.last_price,
            liq_price: None,
            adl: data.adl_risk_percent.unwrap_or_default(),
            initial_margin: data.position_margin,
            maint_margin: data.position_margin,
            isolated: data.position_mode.is_dual_side(),
            open_time: None,
            tp_price: None,
            sl_price: None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct AccountRspWs {
    margin_balance: Decimal,
    withdraw_available: Decimal,
}

impl From<AccountRspWs> for BalanceWs {
    fn from(account: AccountRspWs) -> Self {
        BalanceWs {
            total: account.margin_balance,
            available: Some(account.withdraw_available),
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DepthUpdateEvent {
    Snapshot,
    Incremental,
}

#[derive(Debug, Deserialize)]
pub struct DepthUpdateRspWs {
    asks: Vec<(Decimal, Decimal)>,
    bids: Vec<(Decimal, Decimal)>,
    ch: String,
    event: DepthUpdateEvent,
    ts: u64,
}

impl TryFrom<DepthUpdateRspWs> for OrderBook {
    type Error = Error;
    fn try_from(depth: DepthUpdateRspWs) -> Result<Self, Self::Error> {
        let symbol = depth
            .ch
            .split('.')
            .nth(1)
            .ok_or_else(|| Error::new("Huobi ws depth rsp missing symbol"))?
            .to_string();
        let symbol = serde_plain::from_str::<Symbol>(&symbol)?;
        let mul = ContractCode(symbol.clone()).multiplier();
        Ok(OrderBook {
            exchange: EXCHANGE,
            symbol,
            time_ms: depth.ts,
            asks: depth
                .asks
                .into_iter()
                .map(|(price, qty)| (price, qty * mul))
                .collect(),
            bids: depth
                .bids
                .into_iter()
                .map(|(price, qty)| (price, qty * mul))
                .collect(),
        })
    }
}

#[derive(Default)]
pub struct LocalOrderBook {
    pub order_book: OrderBook,
}

impl LocalOrderBook {
    pub fn update(&mut self, update: DepthUpdateRspWs) -> Result<Option<OrderBook>, Error> {
        match update.event {
            DepthUpdateEvent::Snapshot => {
                self.order_book = update.try_into()?;
            }
            DepthUpdateEvent::Incremental => {
                self.order_book_update(update)?;
            }
        }
        Ok(Some(self.order_book.clone()))
    }

    fn order_book_update(&mut self, update: DepthUpdateRspWs) -> Result<(), Error> {
        let symbol = update
            .ch
            .split('.')
            .nth(1)
            .ok_or_else(|| Error::new("Huobi ws depth rsp missing symbol"))?
            .to_string();
        let symbol = serde_plain::from_str::<Symbol>(&symbol)?;
        let mul = MULTIPLIER_CACHE.get(&symbol).ok_or_else(|| {
            Error::new(&format!(
                "Huobi ws depth rsp missing multiplier for symbol: {}",
                symbol
            ))
        })?;
        let asks = update
            .asks
            .into_iter()
            .map(|(price, qty)| (price, qty * mul))
            .collect();
        let bids = update
            .bids
            .into_iter()
            .map(|(price, qty)| (price, qty * mul))
            .collect();
        self.order_book.update(asks, bids);

        Ok(())
    }
}

#[derive(Serialize_repr, Deserialize_repr, Debug)]
#[repr(u8)]
pub enum UnifiedAccountType {
    NonUnified = 1,
    Unified = 2,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct UnifiedAccountTypeParams {
    pub account_type: UnifiedAccountType,
}
