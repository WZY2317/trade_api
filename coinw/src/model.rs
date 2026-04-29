use common::{time_ms, time_ns, time_us};
use ex_core::{
    BookTicker, Exchange, Kline, Market, Order, OrderId, OrderState, OrderType, Side, Symbol,
    Ticker, Trade,
};
use once_cell::sync::Lazy;
use rust_decimal::{prelude::FromPrimitive, Decimal};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use serde_repr::Deserialize_repr;

use crate::CoinWRest;

use super::rest::EXCHANGE;

#[derive(Serialize, Debug)]
pub struct Command<T: Serialize> {
    pub command: String,
    #[serde(flatten)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<T>,
}

#[derive(Serialize, Debug)]
#[allow(dead_code)]
pub struct SymbolReq {
    pub symbol: Symbol,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyPair {
    currency_pair: Symbol,
    currency_base: String,
    currency_quote: String,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    max_buy_count: f64,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    min_buy_count: f64,
    price_precision: u8,
    count_precision: u8,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    min_buy_amount: f64,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    max_buy_amount: f64,
}

impl From<CurrencyPair> for Market {
    fn from(currencypair: CurrencyPair) -> Self {
        Market {
            exchange: Exchange::CoinWSpot,
            symbol: currencypair.currency_pair,
            base_asset: currencypair.currency_base,
            quote_asset: currencypair.currency_quote,
            tick_size: Decimal::new(1, u32::from(currencypair.price_precision)),
            amount_size: Decimal::new(1, u32::from(currencypair.count_precision)),
            price_precision: currencypair.price_precision,
            amount_precision: currencypair.count_precision,
            min_qty: Decimal::from_f64(currencypair.min_buy_count).unwrap(),
            max_qty: Decimal::from_f64(currencypair.max_buy_count).unwrap(),
            min_notional: Decimal::from_f64(currencypair.min_buy_amount).unwrap(),
            max_notional: Decimal::from_f64(currencypair.max_buy_amount).unwrap(),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CwTicker {
    last: Decimal,
    percent_change: Decimal,
    high_24hr: Decimal,
    low_24hr: Decimal,
    base_volume: Decimal,
}

impl From<CwTicker> for Ticker {
    fn from(cwticker: CwTicker) -> Self {
        let open_price = (cwticker.last
            / (Decimal::from(1) + cwticker.percent_change / Decimal::from(100)))
        .round_dp(cwticker.last.scale());
        Ticker {
            symbol: Default::default(),
            end_time: time_ms(),
            high_price: cwticker.high_24hr,
            low_price: cwticker.low_24hr,
            open_price,
            last_price: cwticker.last,
            volume: cwticker.base_volume,
            quote_volume: Default::default(),
            price_change: cwticker.last - open_price,
            price_change_percent: cwticker.percent_change,
        }
    }
}

#[derive(Serialize, Debug)]
pub struct OrderBookReq {
    pub symbol: Symbol,
    pub size: u32,
}

#[derive(Deserialize, Debug)]
pub struct CwOrderBook {
    // pub asks: Vec<(String, String)>,
    pub asks: Vec<(Decimal, Decimal)>,
    pub bids: Vec<(Decimal, Decimal)>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct KlineReq {
    pub currency_pair: Symbol,
    pub period: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
}

#[derive(Deserialize, Debug)]
pub struct CwKline {
    pub date: u64,
    pub high: Decimal,
    pub low: Decimal,
    pub open: Decimal,
    pub close: Decimal,
    pub volume: Decimal,
}

impl From<CwKline> for Kline {
    fn from(cwkline: CwKline) -> Self {
        let start_ms = cwkline.date;
        Kline {
            start_ms,
            end_ms: start_ms + 6000,
            high: cwkline.high,
            low: cwkline.low,
            open: cwkline.open,
            close: cwkline.close,
            volume: cwkline.volume,
            ..Default::default()
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderReq<'a> {
    pub order_number: OrderId<'a>,
}

#[derive(Deserialize_repr, Debug)]
#[repr(u8)]
pub enum CwOrderStatus {
    Unfinished = 1,
    Partial,
    Filled,
    Canceled,
}

impl From<CwOrderStatus> for OrderState {
    fn from(cworderstatus: CwOrderStatus) -> Self {
        match cworderstatus {
            CwOrderStatus::Unfinished => OrderState::New,
            CwOrderStatus::Partial => OrderState::PartiallyFilled,
            CwOrderStatus::Filled => OrderState::Filled,
            CwOrderStatus::Canceled => OrderState::Cancelled,
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct CwOrder {
    currency_pair: Symbol,
    r#type: Side,
    success_amount: Decimal,
    total: Decimal,
    success_total: Decimal,
    fee: Decimal,
    // #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    // date: u64,
    status: CwOrderStatus,
}

impl From<CwOrder> for Order {
    fn from(cworder: CwOrder) -> Self {
        Order {
            exchange: EXCHANGE,
            symbol: cworder.currency_pair,
            side: cworder.r#type,
            price: Some(cworder.fee),
            amount: cworder.total,
            state: cworder.status.into(),
            filled_amount: cworder.success_total,
            avg_price: cworder.success_amount / cworder.success_total,
            ..Default::default()
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OpenOrdersReq {
    pub currency_pair: Symbol,
}

#[derive(Deserialize, Debug)]
pub struct OpenOrders {
    order_number: String,
    // date: u64,
    total: Decimal,
    r#type: Side,
    prize: Decimal,
    success_count: Decimal,
    success_amount: Decimal,
    status: CwOrderStatus,
}

impl From<OpenOrders> for Order {
    fn from(openorders: OpenOrders) -> Self {
        Order {
            exchange: EXCHANGE,
            symbol: Default::default(),
            side: openorders.r#type,
            price: Some(openorders.prize),
            amount: openorders.total,
            order_id: openorders.order_number,
            state: openorders.status.into(),
            filled_amount: openorders.success_amount,
            avg_price: openorders.success_count,
            ..Default::default()
        }
    }
}

#[derive(Serialize, Debug)]
pub struct PlaceOrderReq {
    pub symbol: Symbol,
    pub r#type: u8,
    pub amount: Decimal,
    pub rate: Decimal,
    pub is_market: bool,
    pub out_trade_no: String,
}

impl From<&Order> for PlaceOrderReq {
    fn from(order: &Order) -> Self {
        PlaceOrderReq {
            symbol: order.symbol.to_owned(),
            r#type: order.side as u8,
            amount: order.amount,
            rate: order.price.unwrap_or_default(),
            is_market: order.typ == OrderType::Market,
            out_trade_no: order
                .custom_order_id
                .clone()
                .unwrap_or_else(|| time_us().to_string()),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderRsp {
    pub order_number: String,
}

#[derive(Serialize, Debug)]
pub struct TradeReq {
    pub symbol: Symbol,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_at: Option<u64>,
    pub limit: u32,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CwTrade {
    trade_id: u64,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    price: f64,
    size: Decimal,
    side: Side,
    time: u64,
}

impl From<CwTrade> for Trade {
    fn from(cwtrade: CwTrade) -> Self {
        Trade {
            exchange: EXCHANGE,
            id: cwtrade.trade_id,
            time_ms: cwtrade.time,
            symbol: Default::default(),
            price: Decimal::from_f64(cwtrade.price).unwrap(),
            amount: cwtrade.size,
            is_buyer_maker: cwtrade.side == Side::Buy,
            count: 1,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CwAccount {
    pub available: Decimal,
    pub on_orders: Decimal,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PublicTokenRsp {
    pub data: PublicTokenData,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PublicTokenData {
    pub token: String,
    pub endpoint: String,
    pub protocol: String,
    pub timestamp: u64,
    pub expired_time: u64,
    pub ping_interval: u64,
}

#[derive(Serialize, Debug)]
pub struct Event<T> {
    pub event: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct Auth {
    pub api_key: String,
    pub passphrase: String,
}

#[derive(Serialize, Debug)]
pub struct AuthSubscribe {
    pub biz: String,
    pub r#type: String,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Order,
    Assets,
    BookTicker,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct WsRsp<T> {
    pub r#type: Channel,
    pub data: T,
}

#[derive(Deserialize, Debug)]
pub struct CurrencyData {
    pub symbol: String,
    pub symbol_id: String,
}

pub static CURRENCYS: Lazy<FxHashMap<String, Symbol>> = Lazy::new(|| {
    let mut map = FxHashMap::default();
    for currency in CoinWRest::default().currencies().unwrap() {
        map.insert(currency.symbol_id, Symbol::new(&currency.symbol));
    }
    map
});

#[derive(Deserialize, Debug)]
pub struct WsOrderData {
    // time: u64,
    product_id: String,
    order_id: u64,
    size: Decimal,
    remaining_size: Decimal,
    price: Decimal,
    side: String,
    order_type: String,
}

impl From<WsOrderData> for Order {
    fn from(wsorderdata: WsOrderData) -> Self {
        Order {
            exchange: EXCHANGE,
            symbol: CURRENCYS.get(&wsorderdata.product_id).unwrap().to_owned(),
            side: if wsorderdata.side == "BUY" {
                Side::Buy
            } else {
                Side::Sell
            },
            typ: if wsorderdata.order_type == "LIMIT" {
                OrderType::Limit
            } else {
                OrderType::Market
            },
            price: Some(wsorderdata.price),
            amount: wsorderdata.size,
            order_id: wsorderdata.order_id.to_string(),
            // TODO: wsorderdata.reason, 文档中信息不全，需要测试
            state: OrderState::Filled,
            filled_amount: wsorderdata.size - wsorderdata.remaining_size,
            avg_price: wsorderdata.price,
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct AssetData {
    pub amount: Decimal,
    pub available: Decimal,
    pub account: String,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct WsOrderBook {
    pub channel: String,
    pub subject: String,
    pub data: WsOrderBookData,
}

#[derive(Deserialize, Debug)]
pub struct WsOrderBookData {
    pub start_seq: String,
    pub end_seq: String,
    pub asks: Vec<(Decimal, Decimal, String)>,
    pub bids: Vec<(Decimal, Decimal, String)>,
}

impl From<WsOrderBookData> for BookTicker {
    fn from(wsorderbookdata: WsOrderBookData) -> Self {
        BookTicker {
            exchange: EXCHANGE,
            symbol: Default::default(),
            ask_price: wsorderbookdata.asks[0].0,
            ask_qty: wsorderbookdata.asks[0].1,
            bid_price: wsorderbookdata.bids[0].0,
            bid_qty: wsorderbookdata.bids[0].1,
            remote_time_ms: time_ms(),
            local_time_ns: time_ns(),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CwTickerRsp {
    lowest_ask: Decimal,
    highest_bid: Decimal,
}

impl CwTickerRsp {
    pub fn to_book_ticker(&self, symbol: Symbol, time_ms: u64) -> BookTicker {
        BookTicker {
            exchange: EXCHANGE,
            symbol,
            ask_price: self.lowest_ask,
            ask_qty: Decimal::ZERO,
            bid_price: self.highest_bid,
            bid_qty: Decimal::ZERO,
            remote_time_ms: time_ms,
            local_time_ns: time_ns(),
        }
    }
}
