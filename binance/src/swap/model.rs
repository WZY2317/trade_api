use crate::pm;
use crate::{base, BinanceSwapRest};
use base::*;
use common::error::Error;
use once_cell::sync::Lazy;
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

pub const EXCHANGE: Exchange = Exchange::BinanceSwap;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum BnPosSide {
    Both,
    Long,
    Short,
}

impl BnPosSide {
    pub(crate) fn to_base(self, pos_amt_is_positive: bool) -> PosSide {
        match self {
            BnPosSide::Both => {
                if pos_amt_is_positive {
                    PosSide::Long
                } else {
                    PosSide::Short
                }
            }
            BnPosSide::Long => PosSide::Long,
            BnPosSide::Short => PosSide::Short,
        }
    }
}

#[derive(Debug, Serialize, Default, Deserialize, Clone, Copy)]
#[serde(rename_all = "UPPERCASE")]
pub enum OrderSide {
    #[default]
    Buy,
    Sell,
}

pub static UM_SYMBOL: Lazy<FxHashMap<String, String>> = Lazy::new(|| {
    let mut map = FxHashMap::with_capacity_and_hasher(8, std::hash::BuildHasherDefault::default());
    for info in pm::rest::BinancePmSwapRest::new(ExConfig::default())
        .um_exchange_info()
        .map(|info| info.symbols)
        .unwrap_or_default()
    {
        if info.is_cm_contract() {
            let base_asset = info.base_asset.clone();
            map.insert(base_asset, info.symbol);
        }
    }
    map
});
/// BnSymbol.inner.base -> BnSymbol.prefix_mul
pub static SWAP_SYMBOL_TO_PREFIX_MUL: Lazy<FxHashMap<String, u16>> = Lazy::new(|| {
    let mut map = FxHashMap::with_capacity_and_hasher(8, std::hash::BuildHasherDefault::default());
    for symbol in BinanceSwapRest::default()
        .exchange_info()
        .unwrap_or_default() {
        let symbol = symbol.symbol;
        if symbol.prefix_mul != 1 {
            map.insert(symbol.inner.base, symbol.prefix_mul);
        }
    }
    map
});
pub static SPOT_SYMBOL_TO_PREFIX_MUL: Lazy<FxHashMap<String, u16>> = Lazy::new(|| {
    let mut map = FxHashMap::with_capacity_and_hasher(8, std::hash::BuildHasherDefault::default());
    for symbol in crate::BinanceSpotRest::new(ExConfig::default())
        .spot_exchange_info()
        .map(|info| info.symbols)
        .unwrap_or_default()
    {
        let symbol = symbol.symbol;
        if symbol.prefix_mul != 1 {
            map.insert(symbol.inner.base, symbol.prefix_mul);
        }
    }
    map
});
#[inline]
fn swap_prefix_mul_by_base(base_ccy: &str) -> u16 {
    SWAP_SYMBOL_TO_PREFIX_MUL
        .get(base_ccy)
        .copied()
        .unwrap_or(1)
}
#[test]
#[ignore = "need http proxy"]
fn test_binance_swap_spot_prefix_mul() {
    for swap_symbol_base in [
        "BONK", "XEC", "SATS", "RATS", "SHIB", "LUNC", "PEPE", "FLOKI",
    ] {
        assert_eq!(
            *SWAP_SYMBOL_TO_PREFIX_MUL.get(swap_symbol_base).unwrap(),
            1000
        );
    }
    assert_eq!(*SPOT_SYMBOL_TO_PREFIX_MUL.get("SATS").unwrap(), 1000);
    for spot_symbol_base in ["BONK", "XEC", "RATS", "SHIB", "LUNC", "PEPE", "FLOKI"] {
        assert_eq!(
            SPOT_SYMBOL_TO_PREFIX_MUL
                .get(spot_symbol_base)
                .copied()
                .unwrap_or(1),
            1
        );
    }
}

#[derive(Clone, PartialEq, Default, Eq, Hash)]
pub struct BnSymbol {
    pub inner: Symbol,
    /// e.g. 1000 in 1000BONKUSDT
    pub prefix_mul: u16,
    /// e.g. 240329 in BTCUSD_240329
    /// (year, month, day)
    pub settlement_date: (u8, u8, u8),
}

impl BnSymbol {
    pub fn new(value: Symbol, is_spot: bool) -> Self {
        let prefix_mul = if is_spot {
            SPOT_SYMBOL_TO_PREFIX_MUL
                .get(&value.base)
                .copied()
                .unwrap_or(1)
        } else {
            swap_prefix_mul_by_base(&value.base)
        };
        Self {
            inner: value,
            prefix_mul,
            settlement_date: (0, 0, 0),
        }
    }
}
impl From<BnSymbol> for Symbol {
    fn from(value: BnSymbol) -> Self {
        value.inner
    }
}
impl std::fmt::Display for BnSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let settle_date = if self.settlement_date.0 == 0 {
            String::new()
        } else {
            let (yy, mm, dd) = self.settlement_date;
            format!("_{yy}{mm:02}{dd:02}")
        };
        if self.prefix_mul == 1 {
            write!(f, "{}{}{settle_date}", self.inner.base, self.inner.quote)
        } else {
            write!(
                f,
                "{}{}{}{settle_date}",
                self.prefix_mul, self.inner.base, self.inner.quote
            )
        }
    }
}
impl std::fmt::Debug for BnSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(f)
    }
}

impl FromStr for BnSymbol {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(serde_plain::from_str(s)?)
    }
}

impl Serialize for BnSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

// TODO 支持模拟盘交割合约交易对 "TWTUSDTSETTLED1"
impl<'de> Deserialize<'de> for BnSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        let bytes = symbol.as_bytes();
        let len = bytes.len();

        #[cfg(debug_assertions)]
        if len < 4 {
            // TODO 支持模拟盘有个已下架的交易对名字很短叫 AMB
            return Ok(BnSymbol::new(Symbol::new(&symbol), false));
        }

        let mut prefix_mul = 1;
        let mut start = 0;
        if bytes[0] == b'1' && bytes[1] == b'0' {
            start = 4;
            prefix_mul = 1000;
        }

        let mut settlement_date = (0, 0, 0);
        let mut end = len;
        // 只有最后6字节全是数字才是日期格式，例如 BTCUSDT_231229
        if len >= 6 && bytes[len - 6..].iter().all(|b| b.is_ascii_digit()) {
            let year = (bytes[len - 6] - b'0') * 10 + bytes[len - 5] - b'0';
            let month = (bytes[len - 4] - b'0') * 10 + bytes[len - 3] - b'0';
            let day = (bytes[len - 2] - b'0') * 10 + bytes[len - 1] - b'0';
            settlement_date = (year, month, day);
            // 找到 _ 的位置作为 quote 部分的分界；没有 _ 则保持原长
            if let Some(underscore_pos) = bytes.iter().position(|x| *x == b'_') {
                end = underscore_pos;
            }
        }

        for quote_len in [4, 3] {
            let mid = end - quote_len;
            let (base, quote) = unsafe {
                (
                    symbol.get_unchecked(start..mid),
                    symbol.get_unchecked(mid..end),
                )
            };
            let quote = serde_plain::from_str(quote);
            if let Ok(quote) = quote {
                return Ok(Self {
                    inner: Symbol {
                        base: base.to_string(),
                        quote,
                    },
                    prefix_mul,
                    settlement_date,
                });
            }
            if quote_len == 3 {
                return Ok(Self {
                    inner: Symbol {
                        base: base.to_string(),
                        quote: QuoteCcy::Other,
                    },
                    prefix_mul,
                    settlement_date,
                });
            }
        }
        unreachable!()
    }
}

impl BnSymbol {
    pub(crate) fn mark_price_stream(&self) -> String {
        format!("{}@markPrice", self.to_string().to_ascii_lowercase())
    }
}

#[test]
fn test_get_prefix_multiplier() {
    for (str, prefix_mul, base) in [
        ("1000SHIBUSDT", 1000, "SHIB"),
        ("1000LUNCUSDT", 1000, "LUNC"),
        ("1INCHUSDT", 1, "1INCH"),
        ("BTCUSDT_231229", 1, "BTC"),
    ] {
        let symbol: BnSymbol = str.parse().unwrap();
        assert_eq!(symbol.prefix_mul, prefix_mul);
        assert_eq!(symbol.inner.base, base);
        assert_eq!(symbol.to_string(), str);
    }
}

impl From<base::Side> for OrderSide {
    fn from(value: base::Side) -> Self {
        match value {
            base::Side::Sell => Self::Sell,
            base::Side::Buy => Self::Buy,
        }
    }
}
impl From<OrderSide> for base::Side {
    fn from(value: OrderSide) -> Self {
        match value {
            OrderSide::Sell => Self::Sell,
            OrderSide::Buy => Self::Buy,
        }
    }
}

#[derive(Debug, Serialize, Default, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum OrderType {
    #[default]
    Limit,
    Market,
}

impl From<base::OrderType> for OrderType {
    fn from(s: base::OrderType) -> Self {
        match s {
            base::OrderType::Limit => Self::Limit,
            base::OrderType::Market => Self::Market,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Default, PartialEq, Clone)]
#[serde(rename_all = "UPPERCASE")]
pub enum TimeInForce {
    #[default]
    Gtc,
    Ioc,
    Fok,
    Gtx,
}

impl From<base::TimeInForce> for TimeInForce {
    fn from(value: base::TimeInForce) -> Self {
        match value {
            base::TimeInForce::GTC => Self::Gtc,
            base::TimeInForce::IOC => Self::Ioc,
            base::TimeInForce::FOK => Self::Fok,
            base::TimeInForce::MakerOnly => Self::Gtx,
        }
    }
}

impl From<TimeInForce> for base::TimeInForce {
    fn from(value: TimeInForce) -> Self {
        match value {
            TimeInForce::Gtc => Self::GTC,
            TimeInForce::Ioc => Self::IOC,
            TimeInForce::Fok => Self::FOK,
            TimeInForce::Gtx => Self::MakerOnly,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct StreamData {
    pub stream: String,
    pub data: RawValue,
}
#[derive(Debug, Default, PartialEq, Clone, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum UppperOrderState {
    #[default]
    New,
    PartiallyFilled,
    Filled,
    Canceled,
    PendingCancel,
    PendingNew,
    PendingAmend,
}

#[derive(Debug, Deserialize)]
pub struct ForceOrderdata {
    #[serde(rename = "s")]
    pub symbol: BnSymbol,
    #[serde(rename = "S")]
    pub side: OrderSide,
    #[serde(rename = "o")]
    pub type_: OrderType,
    #[serde(rename = "f")]
    pub time_in_force: TimeInForce,
    #[serde(rename = "q")]
    pub amount: Decimal,
    #[serde(rename = "p")]
    pub price: Decimal,
    #[serde(rename = "ap")]
    pub avg_price: Decimal,
    #[serde(rename = "X")]
    pub order_state: UppperOrderState,
    #[serde(rename = "l")]
    pub recent_filled: Decimal,
    #[serde(rename = "z")]
    pub total_filled: Decimal,
    #[serde(rename = "T")]
    pub time: u64,
}
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct ForceOrderPayload {
    #[serde(rename = "e")]
    pub event: String,
    #[serde(rename = "E")]
    pub event_time_ms: u64,
    #[serde(rename = "o")]
    pub data: ForceOrderdata,
}
impl Into<ForceOrder> for ForceOrderPayload {
    fn into(self) -> ForceOrder {
        let v = self.data;
        ForceOrder {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            side: v.side.into(),
            typ: match v.type_ {
                OrderType::Limit => base::OrderType::Limit,
                OrderType::Market => base::OrderType::Market,
            },
            time_in_force: v.time_in_force.into(),
            price: v.price,
            amount: v.amount,
            recent_filled: v.recent_filled,
            total_filled: v.total_filled,
            avg_price: v.avg_price,
            state: match v.order_state {
                UppperOrderState::Canceled => OrderState::Cancelled,
                UppperOrderState::Filled => OrderState::Filled,
                UppperOrderState::New => OrderState::New,
                UppperOrderState::PartiallyFilled => OrderState::PartiallyFilled,
                UppperOrderState::PendingAmend => {
                    OrderState::PendingAmend(Box::new(OrderState::PendingNew))
                }
                UppperOrderState::PendingCancel => OrderState::PendingCancel,
                UppperOrderState::PendingNew => OrderState::PendingNew,
            },
            time_ms: v.time,
        }
    }
}
/// websocket bookticker
#[derive(Debug, Deserialize)]
pub struct BookTickerPayload {
    // "e":"bookTicker"
    // #[serde(rename = "u")]
    // update_id: u64,
    // #[serde(rename = "E")]
    // event_push_time: u64,
    /// 现货无该字段
    #[serde(rename = "T")]
    #[serde(default)]
    trade_time: u64,
    #[serde(rename = "s")]
    symbol: BnSymbol,
    #[serde(rename = "b")]
    bid_price: Decimal,
    #[serde(rename = "B")]
    bid_qty: Decimal,
    #[serde(rename = "a")]
    ask_price: Decimal,
    #[serde(rename = "A")]
    ask_qty: Decimal,
}

impl BookTickerPayload {
    pub fn to_base(self, exchange: Exchange) -> BookTicker {
        let v = self;
        let bid_price;
        let bid_qty;
        let ask_price;
        let ask_qty;
        if v.symbol.prefix_mul == 1 {
            bid_price = v.bid_price;
            bid_qty = v.bid_qty;
            ask_price = v.ask_price;
            ask_qty = v.ask_qty;
        } else {
            let mul = Decimal::from(v.symbol.prefix_mul);
            bid_price = v.bid_price / mul;
            bid_qty = v.bid_qty * mul;
            ask_price = v.ask_price / mul;
            ask_qty = v.ask_qty * mul;
        }
        let ns = common::time_ns();
        BookTicker {
            exchange,
            symbol: v.symbol.into(),
            remote_time_ms: if v.trade_time != 0 {
                v.trade_time
            } else {
                (ns / 1_000_000) as _
            },
            local_time_ns: ns,
            bid_price,
            bid_qty,
            ask_price,
            ask_qty,
        }
    }
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct BnWsKline {
    #[serde(rename = "t")]
    #[serde(default)]
    start_time: u64,

    #[serde(rename = "T")]
    #[serde(default)]
    end_time: u64,

    #[serde(rename = "s")]
    symbol: BnSymbol,
    #[serde(rename = "i")]
    interval: String,

    #[serde(rename = "f")]
    first_trade_id: u64,
    #[serde(rename = "L")]
    last_trade_id: u64,

    #[serde(rename = "o")]
    first_price: Decimal,
    #[serde(rename = "c")]
    last_price: Decimal,
    #[serde(rename = "h")]
    high_price: Decimal,
    #[serde(rename = "l")]
    low_price: Decimal,
    #[serde(rename = "v")]
    qty: Decimal,
    #[serde(rename = "n")]
    number: u64,
    #[serde(rename = "x")]
    finish: bool,
    //成交额
    #[serde(rename = "q")]
    amount: Decimal,
    #[serde(rename = "V")]
    buy_qty: Decimal,
    #[serde(rename = "Q")]
    buy_amount: Decimal,
    #[serde(rename = "B")]
    unfill: String,
}

#[derive(Debug, Deserialize)]
pub struct KlinePayload {
    #[serde(rename = "e")]
    pub event_type: String,
    #[serde(rename = "E")]
    pub event_time_ms: u64,
    #[serde(rename = "s")]
    symbol: BnSymbol,

    #[serde(rename = "k")]
    kline: BnWsKline,
}

impl From<KlinePayload> for base::SyKline {
    fn from(value: KlinePayload) -> Self {
        let symbol: Symbol = value.symbol.into();
        Self {
            exchange: EXCHANGE,
            symbol,
            event_ms: Some(value.event_time_ms),
            kline: Kline {
                start_ms: value.kline.start_time * 1000,
                end_ms: value.kline.end_time * 1000,
                high: value.kline.high_price,
                low: value.kline.low_price,
                open: value.kline.first_price,
                close: value.kline.first_price,
                volume: value.kline.qty,
                turnover: value.kline.amount,
                buyer_taker_volume: Some(value.kline.buy_qty),
                buyer_taker_turnover: Some(value.kline.buy_amount),
                trades: Some(value.kline.number as u32),
                is_finish: Some(value.kline.finish),
            },
        }
    }
}
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct MarkPricePayload {
    #[serde(rename = "E")]
    pub event_time_ms: u64,

    #[serde(rename = "s")]
    symbol: BnSymbol,

    #[serde(rename = "p")]
    mark_price: Decimal,
    /// 现货指数价格(用于资金费率计算公式)
    #[serde(rename = "i")]
    index_price: Decimal,

    #[serde(rename = "r")]
    fund_rate: Decimal,
    #[serde(rename = "T")]
    next_fund_time_ms: u64,
}

impl From<MarkPricePayload> for base::MarkPrice {
    fn from(value: MarkPricePayload) -> Self {
        let mark_price = value.symbol.prefix_mul.price2base(value.mark_price);
        Self {
            exchange: EXCHANGE,
            symbol: value.symbol.into(),
            mark_price,
            time_ms: value.event_time_ms,
        }
    }
}

impl From<&MarkPricePayload> for base::FundingWs {
    fn from(value: &MarkPricePayload) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: value.symbol.clone().into(),
            funding_rate: value.fund_rate,
        }
    }
}
impl From<&MarkPricePayload> for base::Funding {
    fn from(value: &MarkPricePayload) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: value.symbol.clone().into(),
            funding_rate: value.fund_rate,
            next_funding_at: chrono::DateTime::from_timestamp_millis(
                value.next_fund_time_ms as i64,
            )
            .unwrap_or_default()
            .naive_utc(),
            funding_interval_hours: 8,
            next_funding_predict: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SubscriptionRequest {
    pub id: u64,
    pub method: SubReqMethod,
    pub params: Vec<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum SubReqMethod {
    Subscribe,
    Unsubscribe,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct WsResponse {
    pub id: u64,
    pub result: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderResponse {
    pub order_id: u64,
    pub client_order_id: String,
    pub avg_price: Decimal,
    pub executed_qty: Decimal,
    pub orig_qty: Decimal,
    pub price: Decimal,
    pub status: SystemOrderState,
    pub time_in_force: TimeInForce,
}
#[derive(Default, Serialize, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum OrderResp {
    #[default]
    Ack,
    Result,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Category {
    Opponent,
    #[serde(rename = "OPPONENT_5")]
    Opponent5,
    #[serde(rename = "OPPONENT_10")]
    Opponent10,
    #[serde(rename = "OPPONENT_20")]
    Opponent20,
    Queue,
    #[serde(rename = "QUEUE_5")]
    Queue5,
    #[serde(rename = "QUEUE_10")]
    Queue10,
    #[serde(rename = "QUEUE_20")]
    Queue20,
}
#[derive(Serialize, Debug)]
pub struct NewOrderRequest {
    pub symbol: BnSymbol,
    pub side: OrderSide,
    pub price: Option<Decimal>,
    pub quantity: Decimal,

    /// 现货无该字段
    #[serde(rename = "positionSide")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_side: Option<BnPosSide>,

    #[serde(rename = "type")]
    pub order_type: OrderType,
    #[serde(rename = "newOrderRespType")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_resp: Option<OrderResp>,
    #[serde(rename = "timeInForce")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_in_force: Option<TimeInForce>,

    #[serde(rename = "newClientOrderId")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_order_id: Option<String>,

    /// true, false; 非双开模式下默认false 双开模式下不接受此参数。
    #[serde(rename = "reduceOnly")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduce_only: Option<bool>,

    #[serde(rename = "priceMatch")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_match: Option<Category>,
}

impl NewOrderRequest {
    pub(crate) fn new(
        order: &Order,
        is_dual_side: bool,
        category: Option<ex_core::model::PriceMatch>,
    ) -> Self {
        let symbol: BnSymbol = BnSymbol::new(order.symbol.clone(), false);
        let prefix_mul = symbol.prefix_mul;
        Self {
            symbol,
            side: order.side.into(),
            order_type: order.typ.into(),
            order_resp: Some(OrderResp::Result),
            price: if category.is_some() {
                None // 如果 category 有值（`Some`），则 `price` 被设置为 `None`
            } else {
                match order.typ {
                    base::OrderType::Limit => order.price.map(|price| prefix_mul.price2ex(price)),
                    _ => None, // 其他类型的 `order.typ` 都返回 `None`
                }
            },
            price_match: match category {
                Some(PriceMatch::Opponent) => Some(Category::Opponent),
                Some(PriceMatch::Opponent5) => Some(Category::Opponent5),
                Some(PriceMatch::Opponent10) => Some(Category::Opponent10),
                Some(PriceMatch::Opponent20) => Some(Category::Opponent20),
                Some(PriceMatch::Queue) => Some(Category::Queue),
                Some(PriceMatch::Queue5) => Some(Category::Queue5),
                Some(PriceMatch::Queue10) => Some(Category::Queue10),
                Some(PriceMatch::Queue20) => Some(Category::Queue20),
                None => None,
            },
            quantity: prefix_mul.qty2ex(order.amount),
            position_side: if is_dual_side {
                Some(match order.position_side {
                    PosSide::Long => BnPosSide::Long,
                    PosSide::Short => BnPosSide::Short,
                })
            } else {
                None
            },
            time_in_force: match order.typ {
                base::OrderType::Limit => Some(order.time_in_force.into()),
                _ => None,
            },
            client_order_id: order.custom_order_id.clone(),
            reduce_only: if order.reduce_only && !is_dual_side && !order.exchange.is_spot() {
                Some(true)
            } else {
                None
            },
        }
    }
}

#[derive(Deserialize)]
pub struct TrivialResponse {}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CancelOrderRequest<'a> {
    pub symbol: BnSymbol,

    pub order_id: &'a str,
}

#[derive(Serialize, serde::Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RestBookTicker {
    symbol: BnSymbol,
    bid_price: Decimal,
    bid_qty: Decimal,
    ask_price: Decimal,
    ask_qty: Decimal,
    // swap only fields
    #[serde(default)]
    last_update_id: u64,
    #[serde(default)]
    time: u64,
}

impl RestBookTicker {
    pub fn to_base(self, exchange: Exchange) -> BookTicker {
        let resp = self;
        let prefix_mul = resp.symbol.prefix_mul;
        BookTicker {
            exchange,
            symbol: resp.symbol.into(),
            bid_price: prefix_mul.price2base(resp.bid_price),
            bid_qty: prefix_mul.qty2base(resp.bid_qty),
            ask_price: prefix_mul.price2base(resp.ask_price),
            ask_qty: prefix_mul.qty2base(resp.ask_qty),
            remote_time_ms: resp.time,
            local_time_ns: common::time_ns(),
        }
    }
}

#[derive(Serialize)]
pub struct SymbolArg {
    pub symbol: BnSymbol,
}

#[derive(Serialize)]
pub struct ArgsWithSymbol<'a> {
    symbol: &'a BnSymbol,
}

impl<'a> ArgsWithSymbol<'a> {
    pub fn new(symbol: &'a BnSymbol) -> Self {
        Self { symbol }
    }
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct IncomeParams {
    pub start_time: u64,
    pub end_time: u64,
    pub page: Option<u32>,
    pub limit: Option<u32>,
    pub symbol: Option<BnSymbol>,
    pub income_type: Option<IncomeType>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BnAsset {
    /// 资产名称
    asset: String,

    /// 钱包余额
    wallet_balance: Decimal,

    /// 未实现盈亏
    unrealized_profit: Decimal,

    /// 保证金余额
    margin_balance: Decimal,
    //
    // /// 维持保证金
    // maint_margin: String,
    //
    // /// 当前所需起始保证金
    // initial_margin: String,
    //
    // /// 持仓所需起始保证金(基于最新标记价格)
    // position_initial_margin: String,
    //
    // /// 当前挂单所需起始保证金(基于最新标记价格)
    // open_order_initial_margin: String,
    //
    // /// 全仓账户余额
    // cross_wallet_balance: String,
    //
    // /// 全仓持仓未实现盈亏
    // cross_un_pnl: String,
    /// 可用余额
    available_balance: Decimal,
    //
    // /// 最大可转出余额
    // max_withdraw_amount: String,
    //
    // /// 是否可用作联合保证金
    // margin_available: bool,
    //
    // /// 更新时间
    // update_time: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(debug_assertions, derive(Debug))]
pub struct AccountRsp {
    assets: Vec<BnAsset>,
    // pub fee_tier: u8,
    pub total_wallet_balance: Decimal,
    /// 实际上就是总余额+pnl
    pub total_margin_balance: Decimal,
    pub available_balance: Decimal,
    pub total_unrealized_profit: Decimal,
    pub total_open_order_initial_margin: Decimal,
    pub total_position_initial_margin: Decimal,
    pub positions: Vec<QueryPosition>,
    pub max_withdraw_amount: Decimal,
}

impl Into<Account> for AccountRsp {
    fn into(self) -> Account {
        Account {
            exchange: EXCHANGE,
            balance: self.total_wallet_balance + self.total_unrealized_profit,
            frozen_balance: self.total_open_order_initial_margin
                + self.total_position_initial_margin,
            available_balance: self.available_balance,
            unrealized_pnl: self.total_unrealized_profit,
            max_withdraw: self.max_withdraw_amount,
            margin_balance: self.total_margin_balance,
            assets: self
                .assets
                .into_iter()
                .filter(|x| x.wallet_balance > Decimal::ZERO)
                .map(Into::into)
                .collect(),
        }
    }
}

impl Into<Asset> for BnAsset {
    fn into(self) -> Asset {
        Asset {
            asset: self.asset,
            balance: self.wallet_balance + self.unrealized_profit,
            unrealized_pnl: self.unrealized_profit,
            frozen_balance: self.margin_balance,
            available_balance: self.available_balance,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryPosition {
    pub symbol: BnSymbol,
    pub position_side: BnPosSide,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub leverage: u8,
    pub entry_price: Decimal,
    pub position_amt: Decimal,
    pub unrealized_profit: Decimal,
    pub initial_margin: Decimal,
    pub maint_margin: Decimal,
    pub isolated: bool,
    /// ms
    pub update_time: u64,
}
impl From<QueryPosition> for base::Position {
    fn from(v: QueryPosition) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        let position_side = v.position_side.to_base(v.position_amt.is_sign_positive());
        Self {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            position_side,
            leverage: v.leverage,
            entry_price: prefix_mul.price2base(v.entry_price),
            position_amt: prefix_mul.qty2base(v.position_amt).abs(),
            unrealized_profit: v.unrealized_profit,
            initial_margin: v.initial_margin,
            maint_margin: v.maint_margin,
            isolated: v.isolated,
            ..Default::default()
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PosRisk {
    pub symbol: BnSymbol,
    pub position_side: BnPosSide,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub leverage: u8,
    pub max_notional_value: Decimal,
    pub entry_price: Decimal,
    pub position_amt: Decimal,
    pub margin_type: String,

    pub un_realized_profit: Decimal,
    pub mark_price: Decimal,
    pub liquidation_price: Decimal,

    pub notional: Decimal,
    /// ms
    pub update_time: u64,
}

impl From<PosRisk> for Position {
    fn from(v: PosRisk) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        let position_side = v.position_side.to_base(v.position_amt.is_sign_positive());
        Self {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            position_side,
            leverage: v.leverage,
            entry_price: prefix_mul.price2base(v.entry_price),
            position_amt: prefix_mul.qty2base(v.position_amt).abs(),
            unrealized_profit: v.un_realized_profit,
            mark_price: prefix_mul.price2base(v.mark_price),
            liq_price: Some(prefix_mul.price2base(v.liquidation_price)),
            isolated: v.margin_type != "cross",
            ..Default::default()
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestSetLeverage<'a> {
    pub leverage: u8,
    #[serde(flatten)]
    pub args: ArgsWithSymbol<'a>,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RequestDualSidePosition {
    pub dual_side_position: bool,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExchangeInfo {
    pub symbols: Vec<SymbolInfo>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SymbolInfo {
    pub base_asset: String,
    pub quote_asset: String,
    pub contract_type: String,
    pub status: String,
    pub symbol: BnSymbol,
    pub price_precision: u8,
    pub quantity_precision: u8,
    pub filters: Vec<Filter>,
}

impl SymbolInfo {
    pub fn is_open(&self) -> bool {
        (self.contract_type == "PERPETUAL" || self.contract_type == "TRADIFI_PERPETUAL")
            && self.status == "TRADING"
    }
}

#[derive(Deserialize, Debug)]
#[serde(tag = "filterType", rename_all = "SCREAMING_SNAKE_CASE")]
#[allow(clippy::enum_variant_names)]
pub enum Filter {
    PriceFilter(PriceFilter),
    LotSize(LotSize),
    MarketLotSize(MarketLotSize),
    MaxNumOrders(MaxNumOrders),
    MaxNumOrderLists(MaxNumOrderLists),
    MaxNumAlgoOrders(MaxNumAlgoOrders),
    MaxNumIcebergOrders(MaxNumIcebergOrders),
    MinNotional(MinNotional),
    PercentPrice(PercentPrice),
    PercentPriceBySide(PercentPriceBySide),
    TrailingDelta(TrailingDelta),
    IcebergParts(IcebergParts),
    #[serde(rename = "T_PLUS_SELL")]
    TPlusSell(TPlusSell),
    #[serde(other)]
    Unknown,
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct PositionRiskControl {
    #[serde(rename = "positionControlSide")]
    position_control_side: String, // 方向
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PriceFilter {
    pub min_price: Decimal,
    pub max_price: Decimal,
    pub tick_size: Decimal,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LotSize {
    pub min_qty: Decimal,
    pub max_qty: Decimal,
    pub step_size: Decimal,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MarketLotSize {
    pub min_qty: Decimal,
    pub max_qty: Decimal,
    pub step_size: Decimal,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MaxNumOrders {
    pub limit: usize,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MaxNumAlgoOrders {
    pub limit: usize,
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MaxNumOrderLists {
    pub limit: usize,
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MaxNumIcebergOrders {
    pub limit: usize,
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PercentPriceBySide {
    pub bid_multiplier_up: Decimal,
    pub bid_multiplier_down: Decimal,
    pub ask_multiplier_up: Decimal,
    pub ask_multiplier_down: Decimal,
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrailingDelta {
    pub min_trailing_above_delta: u32,
    pub max_trailing_above_delta: u32,
    pub min_trailing_below_delta: u32,
    pub max_trailing_below_delta: u32,
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct IcebergParts {
    pub limit: usize,
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TPlusSell {
    #[serde(rename = "T_plus_sell_status")]
    pub t_plus_sell_status: String,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MinNotional {
    pub notional: Decimal,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PercentPrice {
    pub multiplier_up: Decimal,
    pub multiplier_down: Decimal,
    pub multiplier_decimal: Decimal,
}

impl From<SymbolInfo> for base::Market {
    fn from(value: SymbolInfo) -> Self {
        let (min_amount, max_amount) = value
            .filters
            .iter()
            .find_map(|f| match f {
                Filter::LotSize(lot_size) => Some((lot_size.min_qty, lot_size.max_qty)),
                _ => None,
            })
            .unwrap();
        let (_min_market_amount, _max_market_amount) = value
            .filters
            .iter()
            .find_map(|f| match f {
                Filter::MarketLotSize(lot_size) => Some((lot_size.min_qty, lot_size.max_qty)),
                _ => None,
            })
            .unwrap();

        // TODO tick_size consider prefix_mul
        let tick_size = value
            .filters
            .iter()
            .find_map(|f| match f {
                Filter::PriceFilter(price_filter) => Some(price_filter.tick_size),
                _ => None,
            })
            .unwrap();

        let prefix_mul = value.symbol.prefix_mul;
        Self {
            exchange: Exchange::BinanceSwap,
            base_asset: value.base_asset,
            quote_asset: value.quote_asset,
            symbol: value.symbol.into(),
            min_qty: prefix_mul.qty2base(min_amount),
            max_qty: prefix_mul.qty2base(max_amount),
            // min_market_amount,
            // max_market_amount,
            min_notional: value
                .filters
                .iter()
                .find_map(|f| match f {
                    Filter::MinNotional(min_notional) => Some(min_notional.notional),
                    _ => None,
                })
                .unwrap(),
            max_notional: Decimal::MAX,
            price_precision: value.price_precision + (if prefix_mul == 1000 { 3 } else { 0 }),
            amount_precision: value.quantity_precision,
            tick_size,
            amount_size: value
                .filters
                .iter()
                .find_map(|f| match f {
                    Filter::LotSize(lot_size) => Some(lot_size.step_size),
                    _ => None,
                })
                .unwrap(),
        }
    }
}

pub type ResponseCommissionRate = base::CommissionRate;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SystemOrderState {
    New,
    PartiallyFilled,
    Filled,
    Canceled,
    Expired,
    ExpiredInMatch,
}

impl From<SystemOrderState> for base::OrderState {
    fn from(value: SystemOrderState) -> Self {
        match value {
            SystemOrderState::New => Self::New,
            SystemOrderState::PartiallyFilled => Self::PartiallyFilled,
            SystemOrderState::Filled => Self::Filled,
            SystemOrderState::Canceled => Self::Cancelled,
            SystemOrderState::Expired => Self::Expired,
            SystemOrderState::ExpiredInMatch => Self::Expired,
        }
    }
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SystemOrder {
    avg_price: Decimal,
    client_order_id: String,
    cum_quote: Decimal,
    executed_qty: Decimal,
    order_id: u64,
    orig_qty: Decimal,

    price: Decimal,
    reduce_only: bool,
    side: OrderSide,
    position_side: BnPosSide,
    symbol: BnSymbol,
    time: u64,
    time_in_force: TimeInForce,
    update_time: u64,
    status: SystemOrderState,
}

impl From<SystemOrder> for base::Order {
    fn from(value: SystemOrder) -> Self {
        let prefix_mul = value.symbol.prefix_mul;
        Self {
            amount: prefix_mul.qty2base(value.orig_qty),
            price: Some(prefix_mul.price2base(value.price)),
            order_id: value.order_id.to_string(),
            exchange: EXCHANGE,
            symbol: value.symbol.into(),
            avg_price: prefix_mul.price2base(value.avg_price),
            filled_amount: prefix_mul.qty2base(value.executed_qty),
            cum_filled_amount: Decimal::ZERO,
            position_side: value.position_side.to_base(true),
            reduce_only: value.reduce_only,
            side: value.side.into(),
            typ: base::OrderType::Limit,
            state: value.status.into(),
            time_in_force: value.time_in_force.into(),
            custom_order_id: Some(value.client_order_id),
            ..Default::default()
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BnTicker {
    pub symbol: BnSymbol,
    price_change: Decimal,
    price_change_percent: Decimal,
    weighted_avg_price: Decimal,
    pub last_price: Decimal,
    last_qty: Decimal,
    open_price: Decimal,
    high_price: Decimal,
    low_price: Decimal,
    volume: Decimal,
    quote_volume: Decimal,
    open_time: u64,
    close_time: u64,
}

impl From<BnTicker> for base::Ticker {
    fn from(value: BnTicker) -> Self {
        let prefix_mul = value.symbol.prefix_mul;
        Self {
            symbol: value.symbol.into(),
            // start_time: value.open_time,
            end_time: value.close_time,
            high_price: prefix_mul.price2base(value.high_price),
            low_price: prefix_mul.price2base(value.low_price),
            open_price: prefix_mul.price2base(value.open_price),
            // last_qty: value.last_qty,
            last_price: prefix_mul.price2base(value.last_price),
            volume: prefix_mul.qty2base(value.volume),
            quote_volume: prefix_mul.qty2base(value.quote_volume),
            price_change: value.price_change,
            price_change_percent: value.price_change_percent,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RspTime {
    pub server_time: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArgListenKey<'a> {
    pub listen_key: &'a str,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RspListenKey {
    pub listen_key: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "e", rename_all = "SCREAMING_SNAKE_CASE")]
#[allow(dead_code)]
pub enum AccountPayload {
    ListenKeyExpired,
    MarginCall,
    AccountConfigUpdate,
    StrategyUpdate,
    GridUpdate,
    ConditionalOrderTriggerReject,
    AccountUpdate(AccountUpdate),
    OrderTradeUpdate(OrderTradeUpdate),
    TradeLite(TradeLite),
    TradeUpdate(TradeUpdate),
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct AccountUpdate {
    #[serde(rename = "E")]
    pub event_time: u64,

    #[serde(rename = "T")]
    pub trans_time: u64,

    #[serde(rename = "a")]
    pub data: AccountUpdateData,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct AccountUpdateData {
    #[serde(rename = "m")]
    pub reason: AccountUpdateReason,

    #[serde(rename = "B")]
    pub balance: Vec<BalanceItem>,

    #[serde(rename = "P")]
    pub position: Option<Vec<PositionItem>>,
}

#[derive(Deserialize, Debug)]
pub struct PositionItem {
    #[serde(rename = "s")]
    pub symbol: BnSymbol,

    /// 仓位
    #[serde(rename = "pa")]
    pub position_amount: Decimal,

    /// 入仓价格
    #[serde(rename = "ep")]
    pub entry_price: Decimal,

    /// 盈亏平衡价
    #[serde(rename = "bep")]
    pub break_even_price: Decimal,

    /// 累计实现盈亏
    #[serde(rename = "cr")]
    pub cumulative_realized: Decimal,

    /// 未实现盈亏
    #[serde(rename = "up")]
    pub unrealized_profit: Decimal,

    /// 保证金类型
    #[serde(rename = "mt")]
    pub margin_type: String,

    /// 仓位保证金
    #[serde(rename = "iw")]
    pub isolated_wallet: Decimal,

    /// 持仓方向
    #[serde(rename = "ps")]
    pub position_side: BnPosSide,
    // pub side: binance::OrderSide,
}

impl From<PositionItem> for base::Position {
    fn from(v: PositionItem) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        Self {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            position_side: v
                .position_side
                .to_base(v.position_amount.is_sign_positive()),
            entry_price: prefix_mul.price2base(v.entry_price),
            position_amt: prefix_mul.qty2base(v.position_amount).abs(),
            unrealized_profit: v.unrealized_profit,
            isolated: false,
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct OrderTradeUpdate {
    #[serde(rename = "E")]
    pub event_time: u64,

    #[serde(rename = "T")]
    pub trans_time: u64,

    #[serde(rename = "o")]
    pub data: OrderTradeUpdateData,
}
#[derive(Deserialize, Clone, Debug)]
#[allow(dead_code)]
pub struct TradeUpdate {
    #[serde(rename = "e")]
    pub event_type: String, // 事件类型，如 trade

    #[serde(rename = "E")]
    pub event_timestamp: u64, // 事件发生的时间戳

    #[serde(rename = "s")]
    pub symbol: BnSymbol, // 交易对

    #[serde(rename = "t")]
    pub trade_id: u64, // 交易ID

    #[serde(rename = "p")]
    pub price: Decimal, // 成交价格

    #[serde(rename = "q")]
    pub quantity: Decimal, // 成交量

    #[serde(rename = "T")]
    pub trade_time: u64, // 成交时间

    #[serde(rename = "m")]
    pub is_buyer_maker: bool, // 买卖方向，True 表示买入，False 表示卖出

    #[serde(rename = "X")]
    pub is_market_maker: Typ,
}
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum Typ {
    Limit,
    Market,
    Na,
    #[serde(rename = "INSURANCE_FUND")]
    InsuranceFund,
}
impl Into<SingleTrade> for TradeUpdate {
    fn into(self) -> SingleTrade {
        SingleTrade {
            exchange: Exchange::BinanceSwap,
            time_ms: self.event_timestamp,
            symbol: self.symbol.into(),
            id: self.trade_id,
            price: self.price,
            amount: self.quantity,
            trade_ms: self.trade_time,
            is_buy: self.is_buyer_maker,
            is_maker: match self.is_market_maker {
                Typ::Market => false,
                Typ::Limit => true,
                Typ::Na => true,
                Typ::InsuranceFund => true,
            },
        }
    }
}
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExecutionType {
    #[default]
    New,
    Canceled,
    Calculated,
    Expired,
    Trade,
    Amendment,
}

impl From<ExecutionType> for base::ExecutionType {
    fn from(value: ExecutionType) -> Self {
        match value {
            ExecutionType::New => base::ExecutionType::New,
            ExecutionType::Canceled => base::ExecutionType::Canceled,
            ExecutionType::Calculated => base::ExecutionType::Calculated,
            ExecutionType::Expired => base::ExecutionType::Expired,
            ExecutionType::Trade => base::ExecutionType::Trade,
            ExecutionType::Amendment => base::ExecutionType::Amendment,
        }
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BnOrderState {
    #[default]
    New,
    PartiallyFilled,
    Filled,
    Expired,
    Canceled,
    ExpiredInMatch,
}

impl From<BnOrderState> for OrderState {
    fn from(value: BnOrderState) -> Self {
        match value {
            BnOrderState::New => Self::New,
            BnOrderState::PartiallyFilled => Self::PartiallyFilled,
            BnOrderState::Filled => Self::Filled,
            BnOrderState::Expired => Self::Expired,
            BnOrderState::Canceled | BnOrderState::ExpiredInMatch => Self::Cancelled,
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct OrderTradeUpdateData {
    #[serde(rename = "s")]
    pub symbol: BnSymbol,

    #[serde(rename = "S")]
    pub side: OrderSide,
    #[serde(rename = "ps")]
    pub position_side: BnPosSide,

    #[serde(rename = "X")]
    pub order_state: BnOrderState,
    #[serde(rename = "x")]
    pub execution_type: ExecutionType,

    #[serde(rename = "L")]
    pub price: Decimal,
    #[serde(rename = "l")]
    pub amount: Decimal,

    #[serde(rename = "i")]
    pub order_id: u64,
    #[serde(rename = "c")]
    pub client_order_id: String,
    #[serde(rename = "z")]
    pub filled_amount: Decimal,
    #[serde(rename = "ap")]
    pub average_price: Decimal,
    /// 该交易实现盈亏
    #[serde(rename = "rp")]
    pub pnl: Decimal,
    /// 手续费资产类型
    #[serde(rename = "N")]
    pub fee_ccy: String,
    #[serde(rename = "n")]
    pub fee: Decimal,
    #[serde(rename = "R")]
    pub reduce_only: bool,
    #[serde(rename = "f")]
    pub time_in_force: TimeInForce,
    #[serde(rename = "m")]
    pub is_maker: bool,
}

#[derive(Deserialize, Clone, Debug)]
pub struct TradeLite {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(rename = "T")]
    pub trans_time: u64,
    #[serde(rename = "s")]
    pub symbol: BnSymbol,
    #[serde(rename = "q")]
    pub quantity: Decimal,
    #[serde(rename = "S")]
    pub side: OrderSide,
    #[serde(rename = "L")]
    pub last_price: Decimal,
    #[serde(rename = "l")]
    pub last_amount: Decimal,
    #[serde(rename = "i")]
    pub order_id: u64,
    #[serde(rename = "c")]
    pub client_order_id: String,
    #[serde(rename = "m")]
    pub is_maker: bool,
}

impl From<OrderTradeUpdate> for base::Execution {
    fn from(value: OrderTradeUpdate) -> Self {
        let prefix_mul = value.data.symbol.prefix_mul;
        Self {
            time_ms: value.trans_time,
            local_time_ms: common::time_ms(),
            exchange: EXCHANGE,
            symbol: value.data.symbol.into(),
            execution_type: value.data.execution_type.into(),
            last_price: prefix_mul.price2base(value.data.price),
            last_amount: prefix_mul.qty2base(value.data.amount),

            order_id: value.data.order_id.to_string(),
            filled_amount: prefix_mul.qty2base(value.data.filled_amount),
            average_price: prefix_mul.price2base(value.data.average_price),
            custom_order_id: value.data.client_order_id,
            side: Some(value.data.side.into()),
            fee: None,
        }
    }
}

impl From<OrderTradeUpdate> for Order {
    fn from(value: OrderTradeUpdate) -> Self {
        let v = value.data;
        let prefix_mul = v.symbol.prefix_mul;
        Self {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            state: v.order_state.into(),
            position_side: v.position_side.to_base(v.amount.is_sign_positive()),
            last_price: prefix_mul.price2base(v.price),
            last_amount: prefix_mul.qty2base(v.amount),
            pnl: v.pnl,
            fee: v.fee,
            fee_ccy: v.fee_ccy,
            side: v.side.into(),
            order_id: v.order_id.to_string(),
            filled_amount: prefix_mul.qty2base(v.filled_amount),
            avg_price: prefix_mul.price2base(v.average_price),
            custom_order_id: Some(v.client_order_id),
            reduce_only: v.reduce_only,
            price: Some(prefix_mul.price2base(v.price)),
            trade_ns: value.trans_time as i64 * 1_000_000, //撮合时间
            tick_ns: value.event_time as i64 * 1_000_000,  //事件时间
            amount: v.amount,
            time_in_force: v.time_in_force.into(),
            ..Default::default()
        }
    }
}

impl From<TradeLite> for Order {
    fn from(v: TradeLite) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        let amount = prefix_mul.qty2base(v.quantity);
        let last_amount = prefix_mul.qty2base(v.last_amount);
        let state = if !amount.is_zero() && last_amount >= amount {
            OrderState::Filled
        } else {
            OrderState::PartiallyFilled
        };
        Self {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            state,
            side: v.side.into(),
            order_id: v.order_id.to_string(),
            custom_order_id: Some(v.client_order_id),
            amount,
            filled_amount: last_amount,
            last_amount,
            last_price: prefix_mul.price2base(v.last_price),
            avg_price: prefix_mul.price2base(v.last_price),
            ..Default::default()
        }
    }
}

impl From<TradeLite> for base::Execution {
    fn from(v: TradeLite) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        let amount = prefix_mul.qty2base(v.quantity);
        let last_amount = prefix_mul.qty2base(v.last_amount);
        Self {
            time_ms: v.trans_time,
            local_time_ms: common::time_ms(),
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            execution_type: base::ExecutionType::Trade,
            last_price: prefix_mul.price2base(v.last_price),
            last_amount,
            order_id: v.order_id.to_string(),
            custom_order_id: v.client_order_id,
            filled_amount: last_amount.min(amount),
            average_price: prefix_mul.price2base(v.last_price),
            side: Some(v.side.into()),
            fee: None,
        }
    }
}

#[derive(Deserialize, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccountUpdateReason {
    Deposit,
    Withdraw,
    Order,
    FundingFee,
    WithdrawReject,
    Adjustment,
    InsuranceClear,
    AdminDeposit,
    AdminWithdraw,
    MarginTransfer,
    MarginTypeChange,
    AssetTransfer,
    OptionsPremiumFee,
    OptionsSettleProfit,
    AutoExchange,
    CoinSwapDeposit,
    CoinSwapWithdraw,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct BalanceItem {
    #[serde(rename = "a")]
    pub asset: String,

    #[serde(rename = "wb")]
    pub wallet_balance: Decimal,
    /// 除去逐仓仓位保证金的钱包余额
    /// 全仓模式下，current_wallet_balance跟wallet_balance一样
    #[serde(rename = "cw")]
    pub current_wallet_balance: Decimal,
    #[serde(rename = "bc")]
    pub balance_change: Decimal,
}

#[derive(Serialize)]
pub struct BnKlineParams {
    pub symbol: BnSymbol,
    #[serde(rename = "startTime")]
    pub start_time: Option<u64>,
    #[serde(rename = "endTime")]
    pub end_time: Option<u64>,
    pub interval: &'static str,
    pub limit: u32,
}

impl Default for BnKlineParams {
    fn default() -> Self {
        Self {
            symbol: BnSymbol::default(),
            start_time: None,
            end_time: None,
            interval: "1m",
            limit: 500,
        }
    }
}

#[derive(Deserialize)]
pub struct BnKline(
    u64,
    Decimal,
    Decimal,
    Decimal,
    Decimal,
    Decimal,
    u64,
    Decimal,
    u32,
    Decimal,
    Decimal,
    #[allow(dead_code)] Decimal,
);
impl From<BnKline> for base::Kline {
    fn from(v: BnKline) -> Self {
        // FIXME handle prefix_mul
        Self {
            start_ms: v.0,
            open: v.open(),
            high: v.2,
            low: v.3,
            close: v.4,
            volume: v.5,
            end_ms: v.6,
            turnover: v.7,
            trades: Some(v.8),
            buyer_taker_volume: Some(v.9),
            buyer_taker_turnover: Some(v.10),
            is_finish: None,
        }
    }
}

impl BnKline {
    pub fn open(&self) -> Decimal {
        self.1
    }
}

#[derive(Serialize, Deserialize)]
pub struct Depth {
    #[serde(rename = "lastUpdateId")]
    last_update_id: u64,

    #[serde(rename = "E")]
    event_time: Option<u64>,

    #[serde(rename = "T")]
    trade_time: Option<u64>,

    bids: Vec<(Decimal, Decimal)>,
    asks: Vec<(Decimal, Decimal)>,
}
impl Depth {
    pub fn last_update_id(&self) -> u64 {
        self.last_update_id
    }

    pub fn to_base(self, symbol: Symbol) -> OrderBook {
        let dep = self;
        let prefix_mul = swap_prefix_mul_by_base(&symbol.base);
        OrderBook {
            exchange: EXCHANGE,
            symbol,
            time_ms: dep.event_time.unwrap_or_else(common::time_ms),
            asks: dep
                .asks
                .into_iter()
                .map(|(p, a)| (prefix_mul.price2base(p), prefix_mul.qty2base(a)))
                .collect(),
            bids: dep
                .bids
                .into_iter()
                .map(|(p, a)| (prefix_mul.price2base(p), prefix_mul.qty2base(a)))
                .collect(),
        }
    }
}

#[derive(Deserialize)]
#[allow(non_snake_case)]
pub struct AggTrade {
    /// 被归集的首个交易ID
    f: u64,
    /// 被归集的末次交易ID
    l: u64,
    /// 成交时间
    T: u64,
    p: Decimal,
    q: Decimal,
    /// isBuyerMaker 买方是否是做市方。如true，则此次成交是一个主动卖出单，否则是一个主动买入单
    m: bool,
}

impl AggTrade {
    pub(crate) fn to_trade(self, s: BnSymbol) -> Trade {
        let prefix_mul = s.prefix_mul;
        let v = self;
        Trade {
            exchange: EXCHANGE,
            id: v.l,
            time_ms: v.T,
            symbol: s.into(),
            price: prefix_mul.price2base(v.p),
            amount: prefix_mul.qty2base(v.q),
            is_buyer_maker: v.m,
            count: (v.l - v.f) as u32 + 1,
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserTrade {
    pub buyer: bool,
    pub commission: Decimal,
    pub commission_asset: String,

    pub id: u64,
    pub order_id: u64,
    pub maker: bool,

    pub price: Decimal,
    pub qty: Decimal,
    pub quote_qty: Decimal,

    /// 不包含开仓和平仓手续费
    pub realized_pnl: Decimal,
    pub side: OrderSide,
    pub position_side: BnPosSide,
    pub symbol: BnSymbol,
    pub time: u64,
}

impl From<UserTrade> for base::Trade {
    fn from(value: UserTrade) -> Self {
        let prefix_mul = value.symbol.prefix_mul;
        Self {
            exchange: EXCHANGE,
            id: value.id,
            time_ms: value.time,
            symbol: value.symbol.into(),
            price: prefix_mul.price2base(value.price),
            amount: prefix_mul.qty2base(value.qty),
            is_buyer_maker: value.buyer && !value.maker,
            count: 1,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolOrderId<'a> {
    pub order_id: Option<&'a str>,
    #[serde(flatten)]
    pub args: ArgsWithSymbol<'a>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BnIncome {
    // 划转/提币等操作没有 symbol 的时候 symbol 为空
    pub symbol: String,
    pub asset: String,
    pub income: Decimal,
    pub income_type: String,
    #[serde(with = "chrono::serde::ts_milliseconds")]
    pub time: chrono::DateTime<chrono::Utc>,
    pub trade_id: String,
    pub tran_id: u64,
    /// 备注信息
    pub info: String,
}

impl From<BnIncome> for base::Income {
    fn from(v: BnIncome) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: if v.symbol.is_empty() {
                None
            } else {
                Some(v.symbol.parse::<BnSymbol>().unwrap().into())
            },
            asset: v.asset,
            income: v.income,
            income_type: serde_plain::from_str(&v.income_type).unwrap_or_default(),
            time: v.time,
            trade_id: if v.trade_id.is_empty() {
                None
            } else {
                Some(v.trade_id)
            },
            info: v.info,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct BnFunding {
    pub symbol: BnSymbol,
    pub index_price: Decimal,
    pub mark_price: Decimal,
    pub last_funding_rate: Decimal,
    // 资金费率周期: ok/gate/bn 8小时, dydx_v3 1小时
    // 币安资金费率有的交易对不是默认的8小时结算周期要去 /fundingInfo 查询结算周期
    // funding_interval_hours: u8,
    /// ms
    pub next_funding_time: u64,
    /// ms
    pub time: u64,
}

impl BnFunding {
    pub(crate) fn to_fund(self, funding_interval_hour: u8) -> Funding {
        let value = self;
        Funding {
            exchange: EXCHANGE,
            symbol: value.symbol.into(),
            funding_rate: value.last_funding_rate,
            funding_interval_hours: funding_interval_hour,
            next_funding_predict: None,
            next_funding_at: chrono::DateTime::from_timestamp_millis(value.next_funding_time as _)
                .unwrap()
                .naive_utc(),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BnFundFourHour {
    pub symbol: BnSymbol,
    pub funding_interval_hours: u8,
    // 资金费率上限的系数
    pub adjusted_funding_rate_cap: Decimal,
    pub adjusted_funding_rate_floor: Decimal,
}

/// 查询资金费率历史 请求参数
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FundingRateHistoryParams {
    pub symbol: BnSymbol,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// 查询资金费率历史 响应
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct BnFundingRateHistory {
    pub symbol: BnSymbol,
    pub funding_rate: Decimal,
    /// 资金费时间 (ms)
    pub funding_time: u64,
    /// 资金费对应标记价格
    pub mark_price: Decimal,
}

impl BnFundingRateHistory {
    pub fn to_funding(self) -> Funding {
        Funding {
            exchange: EXCHANGE,
            symbol: self.symbol.into(),
            funding_rate: self.funding_rate,
            funding_interval_hours: 8, // 默认8小时
            next_funding_predict: None,
            next_funding_at: chrono::DateTime::from_timestamp_millis(self.funding_time as i64)
                .unwrap()
                .naive_utc(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bracket {
    pub symbol: BnSymbol,
    pub notional_coef: Option<Decimal>,
    pub brackets: Vec<BracketItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BracketItem {
    pub notional_cap: Decimal,
    // #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub initial_leverage: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdlQuantileItem {
    pub symbol: BnSymbol,
    pub adl_quantile: AdlQuantile,
}

#[derive(Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub struct AdlQuantile {
    pub long: u8,
    pub short: u8,
    #[serde(default)]
    pub both: u8,
}

#[derive(Deserialize, Debug)]
pub struct BinnanceErr {
    pub code: i32,
    pub msg: String,
}

#[derive(Debug, Default, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AmendOrderRequest {
    pub(crate) order_id: String,
    pub(crate) symbol: BnSymbol,
    pub(crate) side: OrderSide,
    pub(crate) quantity: Decimal,
    pub(crate) price: Decimal,
}

impl TryFrom<&base::Order> for AmendOrderRequest {
    type Error = Error;
    fn try_from(ord: &base::Order) -> Result<Self, Self::Error> {
        if ord.typ != base::OrderType::Limit {
            return Err(Error::new("support amending limit order only"));
        }
        let symbol: BnSymbol = BnSymbol::new(ord.symbol.clone(), false);
        let prefix_mul = symbol.prefix_mul;
        Ok(Self {
            order_id: ord.order_id.clone(),
            symbol,
            side: ord.side.into(),
            quantity: prefix_mul.qty2ex(ord.amount),
            price: prefix_mul.price2ex(ord.price.unwrap_or(Decimal::ZERO)),
        })
    }
}

#[derive(Serialize)]
pub struct OrderBookReq {
    pub symbol: BnSymbol,
    pub limit: u32,
}

#[derive(Default)]
pub struct LocalOrderBook {
    pub order_book: OrderBook,
    pub order_book_is_initialized: bool,
    pub is_initialized: bool,
    pub last_update_id: u64,
    pub prev_final_update_id: u64,
    /// 异步路径收到 pu 不匹配或快照过旧时设为 true，
    /// 由调用方（ws.rs）负责异步拉新快照后调用 set_snapshot() 清除此标志
    pub needs_reinit: bool,
}

impl LocalOrderBook {
    /// 由 ws.rs 在异步路径拿到新快照后调用
    pub fn set_snapshot(&mut self, last_update_id: u64, order_book: OrderBook) {
        self.last_update_id = last_update_id;
        self.order_book = order_book;
        self.order_book_is_initialized = true;
        self.is_initialized = false;
        self.prev_final_update_id = 0;
        self.needs_reinit = false;
    }

    pub fn update(&mut self, update: DepthUpdate) -> Result<Option<OrderBook>, Error> {
        if !self.order_book_is_initialized {
            // 快照尚未就绪，由调用方异步初始化后再调 update()
            return Ok(None);
        }
        if !self.is_initialized {
            if update.u < self.last_update_id {
                return Ok(None);
            }
            if update.U > self.last_update_id {
                // 快照已过旧，通知调用方需要重新拉取
                self.needs_reinit = true;
                return Ok(None);
            } else {
                self.is_initialized = true;
                // 不设置 prev_final_update_id，保持为 0
                // 这样第一条有效消息（pu 指向快照前某批次，必然 != lastUpdateId）
                // 不会触发 pu 检查，而是从第二条消息开始建立 pu 链
            }
        }
        self.order_book_update(update)
    }

    fn order_book_update(&mut self, update: DepthUpdate) -> Result<Option<OrderBook>, Error> {
        let prefix_mul = update.s.prefix_mul;
        let prev_final_update_id = update.pu;
        if self.prev_final_update_id != 0 && prev_final_update_id != self.prev_final_update_id {
            log::warn!(
                "ws depth update pu not match, expected previous u: {}, actual pu: {}",
                self.prev_final_update_id,
                prev_final_update_id
            );
            // 不重置 order_book_is_initialized，避免触发阻塞 REST 调用
            // 置 needs_reinit 由上层异步路径处理重新初始化
            self.needs_reinit = true;
            self.is_initialized = false;
            self.prev_final_update_id = 0;
            return Ok(None);
        }
        self.prev_final_update_id = update.u;
        self.order_book.time_ms = update.E;
        self.order_book.update(
            update
                .a
                .into_iter()
                .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
                .collect(),
            update
                .b
                .into_iter()
                .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
                .collect(),
        );
        Ok(Some(self.order_book.clone()))
    }
}

#[derive(Deserialize, Clone, Debug)]
#[allow(non_snake_case)]
pub struct DepthUpdate {
    pub E: u64,
    pub s: BnSymbol,
    pub U: u64,
    pub u: u64,
    pub pu: u64,
    pub b: Vec<(Decimal, Decimal)>,
    pub a: Vec<(Decimal, Decimal)>,
}

impl From<DepthUpdate> for OrderBook {
    fn from(v: DepthUpdate) -> Self {
        let prefix_mul = v.s.prefix_mul;
        Self {
            exchange: EXCHANGE,
            time_ms: v.E,
            symbol: v.s.into(),
            asks: v
                .a
                .into_iter()
                .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
                .collect(),
            bids: v
                .b
                .into_iter()
                .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_bn_symbol() -> BnSymbol {
        BnSymbol {
            inner: Symbol::new("BTC"),
            prefix_mul: 1,
            settlement_date: (0, 0, 0),
        }
    }

    fn dec(value: i64) -> Decimal {
        Decimal::new(value, 0)
    }

    fn test_depth_update(
        u_first: u64,
        u_last: u64,
        pu: u64,
        ask: Decimal,
        bid: Decimal,
    ) -> DepthUpdate {
        DepthUpdate {
            E: 123456789,
            s: test_bn_symbol(),
            U: u_first,
            u: u_last,
            pu,
            b: vec![(bid, dec(2))],
            a: vec![(ask, dec(3))],
        }
    }

    #[test]
    fn test_symbol_serialize() {
        for symbol in [
            "BTCUSDT", "ETHBTC", // "BTCUSDT_231229",
            "BTCUSD",
            // TODO 支持模拟盘交割合约交易对 "TWTUSDTSETTLED1",
            // "BTCUSD_231229",
        ] {
            assert_eq!(
                serde_plain::to_string(&serde_plain::from_str::<BnSymbol>(symbol).unwrap())
                    .unwrap(),
                symbol
            );
        }
    }

    #[test]
    fn test_deserialize_kline() {
        let json = r#"[[1700473020000,"37168.50","37176.30","37161.10","37168.30","100.486",1700473079999,"3734752.24520",1040,"33.895","1259684.28090","0"]]"#;
        sonic_rs::from_str::<Vec<BnKline>>(json).unwrap();
    }

    #[test]
    fn test_depth_snapshot_to_base_keeps_symbol() {
        let symbol = Symbol::new("BTC");
        let book = Depth {
            last_update_id: 10,
            event_time: Some(123),
            trade_time: None,
            bids: vec![(dec(100), dec(2))],
            asks: vec![(dec(101), dec(3))],
        }
        .to_base(symbol.clone());

        assert_eq!(book.symbol, symbol);
        assert_eq!(book.exchange, EXCHANGE);
        assert_eq!(book.time_ms, 123);
    }

    #[test]
    fn test_local_order_book_initialization_matches_binance_docs() {
        let symbol = Symbol::new("BTC");
        let mut local = LocalOrderBook {
            order_book: OrderBook {
                exchange: EXCHANGE,
                symbol,
                time_ms: 1,
                asks: vec![(dec(101), dec(1))],
                bids: vec![(dec(100), dec(1))],
            },
            order_book_is_initialized: true,
            is_initialized: false,
            last_update_id: 100,
            prev_final_update_id: 0,
            needs_reinit: false,
        };

        assert!(local
            .update(test_depth_update(90, 99, 89, dec(102), dec(99)))
            .unwrap()
            .is_none());
        assert!(local.order_book_is_initialized);
        assert!(!local.is_initialized);

        let first = local
            .update(test_depth_update(99, 101, 100, dec(102), dec(99)))
            .unwrap()
            .unwrap();
        assert!(local.is_initialized);
        assert_eq!(local.prev_final_update_id, 101);
        assert_eq!(first.time_ms, 123456789);
        assert_eq!(first.symbol.base, "BTC");

        let second = local
            .update(test_depth_update(102, 103, 101, dec(103), dec(98)))
            .unwrap()
            .unwrap();
        assert_eq!(local.prev_final_update_id, 103);
        assert!(second
            .asks
            .iter()
            .any(|level| level.0 == dec(103) && level.1 == dec(3)));
        assert!(second
            .bids
            .iter()
            .any(|level| level.0 == dec(98) && level.1 == dec(2)));
    }

    #[test]
    fn test_local_order_book_reinitializes_on_pu_gap() {
        let symbol = Symbol::new("BTC");
        let mut local = LocalOrderBook {
            order_book: OrderBook {
                exchange: EXCHANGE,
                symbol,
                time_ms: 1,
                asks: vec![(dec(101), dec(1))],
                bids: vec![(dec(100), dec(1))],
            },
            order_book_is_initialized: true,
            is_initialized: true,
            last_update_id: 100,
            prev_final_update_id: 105,
            needs_reinit: false,
        };

        let result = local
            .update(test_depth_update(106, 107, 104, dec(102), dec(99)))
            .unwrap();
        assert!(result.is_none());
        assert!(!local.is_initialized);
        // order_book_is_initialized 保持 true，避免触发阻塞 REST；由调用方异步处理重新初始化
        assert!(local.order_book_is_initialized);
        assert!(local.needs_reinit);
    }

    /// 验证初始化后第一条消息的 pu < lastUpdateId 不会触发 warn 循环
    /// （Binance 快照的 lastUpdateId 永远不等于第一条有效消息的 pu）
    #[test]
    fn test_first_message_pu_less_than_last_update_id_no_reinit() {
        let symbol = Symbol::new("BTC");
        let mut local = LocalOrderBook {
            order_book: OrderBook {
                exchange: EXCHANGE,
                symbol,
                time_ms: 1,
                asks: vec![(dec(101), dec(1))],
                bids: vec![(dec(100), dec(1))],
            },
            order_book_is_initialized: true,
            is_initialized: false,
            last_update_id: 100,
            prev_final_update_id: 0,
            needs_reinit: false,
        };

        // pu=85 < lastUpdateId=100：真实 Binance 场景下第一条有效消息的 pu 总是 < lastUpdateId
        let first = local
            .update(test_depth_update(95, 105, 85, dec(102), dec(99)))
            .unwrap()
            .unwrap();
        assert!(local.is_initialized);
        assert!(
            !local.needs_reinit,
            "first message with pu < lastUpdateId should NOT trigger needs_reinit"
        );
        assert_eq!(local.prev_final_update_id, 105);
        assert_eq!(first.symbol.base, "BTC");

        // 第二条消息 pu=105 = 上一条 u=105，应该正常处理不报 warn
        let second = local
            .update(test_depth_update(106, 110, 105, dec(103), dec(98)))
            .unwrap()
            .unwrap();
        assert!(!local.needs_reinit);
        assert_eq!(local.prev_final_update_id, 110);
        let _ = second;
    }

    #[test]
    fn test_partial_depth_into_orderbook_applies_prefix_mul() {
        let prefix_mul = 1000u16;
        let raw_bid = (Decimal::new(1000, 0), Decimal::new(2000, 0));
        let raw_ask = (Decimal::new(3000, 0), Decimal::new(4000, 0));
        let update = DepthUpdate {
            E: 123,
            s: BnSymbol {
                inner: Symbol::new("SHIB"),
                prefix_mul,
                settlement_date: (0, 0, 0),
            },
            U: 1,
            u: 2,
            pu: 0,
            b: vec![raw_bid],
            a: vec![raw_ask],
        };

        let order_book: OrderBook = update.into();

        assert_eq!(order_book.symbol.base, "SHIB");
        assert_eq!(order_book.bids[0].0, prefix_mul.price2base(raw_bid.0));
        assert_eq!(order_book.bids[0].1, prefix_mul.qty2base(raw_bid.1));
        assert_eq!(order_book.asks[0].0, prefix_mul.price2base(raw_ask.0));
        assert_eq!(order_book.asks[0].1, prefix_mul.qty2base(raw_ask.1));
    }
}
