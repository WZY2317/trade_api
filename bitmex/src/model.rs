use chrono::{DateTime, Duration, NaiveDateTime, Timelike, Utc};
use common::Error;
use ex_core::{
    BalanceWs, BookTicker, CommissionRate, Exchange, Funding, FundingWs, Income, Kline, Order,
    OrderId, OrderState, QuoteCcy, Side, Symbol, Ticker, TimeInForce, Trade, Withdraw, QUOTE_LEN,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rest::get_currency;

#[derive(Clone, PartialEq, Default, Eq, Hash)]
pub struct BmSymbol(pub Symbol);

impl From<Symbol> for BmSymbol {
    fn from(value: Symbol) -> Self {
        Self(value)
    }
}

impl From<BmSymbol> for Symbol {
    fn from(value: BmSymbol) -> Self {
        value.0
    }
}

impl std::fmt::Display for BmSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.0.base, self.0.quote)
    }
}

impl std::fmt::Debug for BmSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::str::FromStr for BmSymbol {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(serde_plain::from_str(s)?)
    }
}

impl Serialize for BmSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        String::serialize(&self.to_string(), serializer)
    }
}

impl<'de> Deserialize<'de> for BmSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        if symbol.len() <= QUOTE_LEN {
            return Ok(Self(Symbol::new(&symbol)));
        }

        if symbol.contains('_') {
            let (base, quote) = symbol.split_once('_').unwrap();
            let quote = serde_plain::from_str(quote);
            if let Ok(quote) = quote {
                return Ok(Self(Symbol {
                    base: base.to_string(),
                    quote,
                }));
            }
        }

        for quote_len in [4, 3] {
            let len = symbol.len();
            let mid = len - quote_len;
            let (base, quote) =
                unsafe { (symbol.get_unchecked(0..mid), symbol.get_unchecked(mid..len)) };
            let quote = serde_plain::from_str(quote);
            if let Ok(quote) = quote {
                return Ok(Self(Symbol {
                    base: base.to_string(),
                    quote,
                }));
            }
            if quote_len == 3 {
                return Ok(Self(Symbol {
                    base: base.to_string(),
                    quote: QuoteCcy::Other,
                }));
            }
        }
        unreachable!()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InstrumentParam {
    Symbol,
    RootSymbol,
    QuoteCurrency,
    MaxOrderQty,
    LotSize,
    TickSize,
    Multiplier,
    FundingTimestamp,
    FundingInterval,
    FundingRate,
    IndicativeFundingRate,
    HomeNotional24h,
    ForeignNotional24h,
    HighPrice,
    LowPrice,
    LastPrice,
    LastChangePcnt,
    BidPrice,
    AskPrice,
}

#[derive(Serialize)]
pub struct InstrumentReq {
    pub symbol: Option<String>,
    pub filter: Option<&'static str>,
    pub columns: Option<String>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TickerRsp {
    pub symbol: BmSymbol,
    pub home_notional24h: Decimal,
    pub foreign_notional24h: Decimal,
    pub high_price: Option<Decimal>,
    pub low_price: Option<Decimal>,
    pub last_price: Decimal,
    pub last_change_pcnt: Decimal,
    pub bid_price: Decimal,
    pub ask_price: Decimal,
    pub timestamp: String,
}

impl From<TickerRsp> for Ticker {
    fn from(rsp: TickerRsp) -> Self {
        let volume = rsp.home_notional24h;
        let open_price =
            rsp.last_price / (Decimal::from(1) + rsp.last_change_pcnt / Decimal::from(100));
        let date = DateTime::parse_from_rfc3339(&rsp.timestamp)
            .unwrap()
            .with_timezone(&Utc);
        let time_ms = date.timestamp_millis() as u64;

        Ticker {
            symbol: rsp.symbol.0,
            volume,
            end_time: time_ms,
            high_price: rsp.high_price.unwrap_or_default(),
            low_price: rsp.low_price.unwrap_or_default(),
            open_price,
            last_price: rsp.last_price,
            quote_volume: rsp.foreign_notional24h,
            price_change: rsp.last_price - open_price,
            price_change_percent: rsp.last_change_pcnt,
        }
    }
}

impl TickerRsp {
    pub fn to_book_ticker(self, ex: Exchange) -> BookTicker {
        let date = DateTime::parse_from_rfc3339(&self.timestamp)
            .unwrap()
            .with_timezone(&Utc);
        let time_ms = date.timestamp_millis() as u64;
        BookTicker {
            exchange: ex,
            symbol: self.symbol.0,
            remote_time_ms: time_ms,
            local_time_ns: common::time_ns(),
            bid_price: self.bid_price,
            bid_qty: Decimal::ZERO,
            ask_price: self.ask_price,
            ask_qty: Decimal::ZERO,
        }
    }
}

#[derive(Serialize)]
pub struct OrderBookReq {
    pub symbol: BmSymbol,
    pub depth: u32,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct OrderBookRsp {
    pub symbol: BmSymbol,
    pub side: String,
    pub size: Decimal,
    pub price: Decimal,
    pub timestamp: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct KlineReq {
    pub symbol: String,
    pub start_time: String,
    pub end_time: String,
    pub bin_size: &'static str,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct KlineRsp {
    pub timestamp: String,
    pub symbol: BmSymbol,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    pub close: Option<Decimal>,
    pub trades: Option<u64>,
    pub volume: Option<Decimal>,
    pub vwap: Option<Decimal>,
    pub last_size: Option<Decimal>,
    pub turnover: Option<Decimal>,
    pub home_notional: Option<Decimal>,
    pub foreign_notional: Option<Decimal>,
}

impl From<KlineRsp> for Kline {
    fn from(value: KlineRsp) -> Self {
        let date = DateTime::parse_from_rfc3339(&value.timestamp)
            .unwrap()
            .with_timezone(&Utc);
        let time_ms = date.timestamp_millis() as u64;
        Kline {
            start_ms: time_ms,
            end_ms: time_ms + 60_000,
            high: value.high.unwrap_or_default(),
            low: value.low.unwrap_or_default(),
            open: value.open.unwrap_or_default(),
            close: value.close.unwrap_or_default(),
            volume: value.volume.unwrap_or_default(),
            turnover: value.turnover.unwrap_or_default(),
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarketRsp {
    exchange: Exchange,
    symbol: BmSymbol,
    root_symbol: String,
    quote_currency: String,
    tick_size: Decimal,
    lot_size: Decimal,
    max_order_qty: Decimal,
}

impl MarketRsp {
    pub fn set_exchange(&mut self, ex: Exchange) {
        self.exchange = ex;
    }
}

impl From<MarketRsp> for ex_core::Market {
    fn from(value: MarketRsp) -> Self {
        ex_core::Market {
            exchange: Exchange::BitmexSwap,
            symbol: value.symbol.0,
            base_asset: value.root_symbol,
            quote_asset: value.quote_currency,
            tick_size: value.tick_size,
            amount_size: value.lot_size,
            price_precision: value.tick_size.scale() as u8,
            amount_precision: value.lot_size.scale() as u8,
            min_qty: Decimal::ZERO,
            max_qty: value.max_order_qty,
            ..Default::default()
        }
    }
}

// pub exchange: Exchange,
// pub symbol: Symbol,
// pub funding_rate: Decimal,
// pub next_funding_at: chrono::NaiveDateTime,
// /// 资金费率周期: ok/gate/bn 8小时, dydx_v3 1小时
// /// 币安资金费率有的交易对不是默认的8小时结算周期要去 /fundingInfo 查询结算周期
// pub funding_interval_hours: u8,
// /// 下轮资金费率预测
// pub next_funding_predict: Option<Decimal>,
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FundingRsp {
    pub symbol: BmSymbol,
    pub funding_rate: Decimal,
    pub funding_timestamp: String,
    pub funding_interval: String,
    pub indicative_funding_rate: Decimal,
}

impl FundingRsp {
    pub fn to_funbding(self, exchange: Exchange) -> Funding {
        let interval: NaiveDateTime = DateTime::parse_from_rfc3339(&self.funding_interval)
            .unwrap()
            .with_timezone(&Utc)
            .naive_utc();
        let interval = interval.hour() as u8;
        let next: NaiveDateTime = DateTime::parse_from_rfc3339(&self.funding_timestamp)
            .unwrap()
            .with_timezone(&Utc)
            .naive_utc();
        let next = next + Duration::try_hours(interval as i64).unwrap();
        Funding {
            symbol: self.symbol.0,
            funding_rate: self.funding_rate,
            exchange,
            next_funding_at: next,
            funding_interval_hours: interval,
            next_funding_predict: Some(self.indicative_funding_rate),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiplierRsp {
    pub multiplier: Decimal,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserId {
    pub id: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomeReq {
    pub currency: Option<String>,
    pub start: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct IncomeRsp {
    pub transact_id: String,
    pub currency: String,
    pub transact_type: String,
    pub amount: Decimal,
    pub transact_time: String,
}

impl IncomeRsp {
    pub fn to_income(self, exchange: Exchange) -> Income {
        Income {
            exchange,
            symbol: Some(Symbol::new(&self.currency.to_uppercase())),
            asset: self.currency.to_uppercase(),
            income: self.amount,
            // TODO: 文档上没写transact_type有哪些类型，需要实际测试
            income_type: ex_core::IncomeType::Transfer,
            time: DateTime::parse_from_rfc3339(&self.transact_time)
                .unwrap()
                .to_utc(),
            trade_id: Some(self.transact_id),
            info: "".to_string(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetLeverageReq {
    pub symbol: BmSymbol,
    pub leverage: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionRsp {
    symbol: BmSymbol,
    current_qty: Decimal,
    leverage: u8,
    cross_margin: bool,
    init_margin_req: Decimal,
    maint_margin_req: Decimal,
    mark_price: Decimal,
    avg_entry_price: Decimal,
    liquidation_price: Decimal,
    deleverage_percentile: u8,
    unrealised_pnl: Decimal,
    open_order_buy_qty: Decimal,
    timestamp: String,
}

impl PositionRsp {
    pub fn to_position(self, exchange: Exchange) -> ex_core::Position {
        let position_side = if self.open_order_buy_qty > Decimal::ZERO {
            ex_core::PositionSide::Long
        } else {
            ex_core::PositionSide::Short
        };
        ex_core::Position {
            exchange,
            symbol: self.symbol.0,
            position_side,
            leverage: self.leverage,
            entry_price: self.avg_entry_price,
            position_amt: self.current_qty,
            unrealized_profit: self.unrealised_pnl,
            mark_price: self.mark_price,
            liq_price: Some(self.liquidation_price),
            adl: self.deleverage_percentile,
            initial_margin: self.init_margin_req,
            maint_margin: self.maint_margin_req,
            isolated: !self.cross_margin,
            open_time: Some(
                DateTime::parse_from_rfc3339(&self.timestamp)
                    .unwrap()
                    .naive_utc(),
            ),
            tp_price: None,
            sl_price: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommissionRsp {
    pub maker_fee: Decimal,
    pub taker_fee: Decimal,
}
impl CommissionRsp {
    pub(crate) fn to_commission_rate(&self, symbol: Symbol) -> ex_core::CommissionRate {
        CommissionRate {
            symbol,
            maker_commission_rate: self.maker_fee,
            taker_commission_rate: self.taker_fee,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawReq {
    pub currency: String,
    pub amount: Decimal,
    pub network: String,
    pub address: String,
}

impl From<Withdraw> for WithdrawReq {
    fn from(w: Withdraw) -> Self {
        Self {
            currency: get_currency(w.coin),
            amount: w.amount,
            network: "TRX".to_string(),
            address: w.address,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepositAddressReq {
    pub currency: String,
    pub network: String,
}

#[derive(Serialize, Deserialize)]
pub enum BmSide {
    Buy,
    Sell,
}

impl From<Side> for BmSide {
    fn from(side: Side) -> Self {
        match side {
            Side::Buy => BmSide::Buy,
            Side::Sell => BmSide::Sell,
        }
    }
}

impl From<BmSide> for Side {
    fn from(side: BmSide) -> Self {
        match side {
            BmSide::Buy => Side::Buy,
            BmSide::Sell => Side::Sell,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub enum BmTimeInForce {
    Day,
    GoodTillCancel,
    ImmediateOrCancel,
    FillOrKill,
}

impl From<BmTimeInForce> for TimeInForce {
    fn from(tif: BmTimeInForce) -> Self {
        match tif {
            BmTimeInForce::Day => TimeInForce::MakerOnly,
            BmTimeInForce::GoodTillCancel => TimeInForce::GTC,
            BmTimeInForce::ImmediateOrCancel => TimeInForce::IOC,
            BmTimeInForce::FillOrKill => TimeInForce::FOK,
        }
    }
}

impl From<TimeInForce> for BmTimeInForce {
    fn from(tif: TimeInForce) -> Self {
        match tif {
            TimeInForce::MakerOnly => BmTimeInForce::Day,
            TimeInForce::GTC => BmTimeInForce::GoodTillCancel,
            TimeInForce::IOC => BmTimeInForce::ImmediateOrCancel,
            TimeInForce::FOK => BmTimeInForce::FillOrKill,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct OrderDetailRsp {
    #[serde(rename = "orderID")]
    pub order_id: String,
    pub cl_ord_id: String,
    pub cl_ord_link_id: String,
    pub account: u64,
    pub symbol: BmSymbol,
    pub side: BmSide,
    pub order_qty: Decimal,
    pub price: Decimal,
    pub display_qty: Decimal,
    pub stop_px: Decimal,
    pub peg_offset_value: Decimal,
    pub peg_price_type: String,
    pub currency: String,
    pub settl_currency: String,
    pub ord_type: String,
    pub time_in_force: BmTimeInForce,
    pub exec_inst: String,
    pub contingency_type: String,
    pub ord_status: OrderState,
    pub triggered: String,
    pub working_indicator: bool,
    pub ord_rej_reason: String,
    pub leaves_qty: Decimal,
    pub cum_qty: Decimal,
    pub avg_px: Decimal,
    pub text: String,
    pub transact_time: String,
    pub timestamp: String,
}

impl OrderDetailRsp {
    pub fn to_order(self, exchange: Exchange) -> Order {
        // let date = DateTime::parse_from_rfc3339(&self.timestamp)
        //     .unwrap()
        //     .with_timezone(&Utc);
        // let time_ms = date.timestamp_millis() as u64;
        let (position_side, reduce_only) = match (&self.side, self.order_qty.is_sign_positive()) {
            (BmSide::Buy, true) => (ex_core::PositionSide::Long, true),
            (BmSide::Buy, false) => (ex_core::PositionSide::Short, true),
            (BmSide::Sell, true) => (ex_core::PositionSide::Long, false),
            (BmSide::Sell, false) => (ex_core::PositionSide::Short, false),
        };
        Order {
            exchange,
            symbol: self.symbol.0,
            side: self.side.into(),
            price: Some(self.price),
            amount: self.order_qty,
            position_side,
            reduce_only,
            typ: if self.ord_type == "Limit" {
                ex_core::OrderType::Limit
            } else {
                ex_core::OrderType::Market
            },
            time_in_force: self.time_in_force.into(),
            order_id: self.order_id,
            custom_order_id: Some(self.cl_ord_id),
            user_id: self.account,
            state: self.ord_status,
            filled_amount: self.cum_qty,
            avg_price: self.avg_px,
            last_amount: self.leaves_qty,
            last_price: self.price,
            pnl: Decimal::ZERO,
            fee: Decimal::ZERO,
            fee_ccy: "".to_string(),
            cum_filled_amount: Decimal::ZERO,
            entry_price: Decimal::ZERO,
            ..Default::default()
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderDetailReq {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    pub filter: String,
}

impl OrderDetailReq {
    pub fn new(symbol: String, order_id: OrderId) -> Self {
        Self {
            symbol: Some(symbol),
            filter: format!(r#"{{"orderID": "{}"}}"#, order_id),
        }
    }

    pub fn new_with_open(symbol: Option<String>) -> Self {
        Self {
            symbol,
            filter: r#"{"open": true}"#.to_string(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderReq {
    pub symbol: String,
    pub side: BmSide,
    pub order_qty: Decimal,
    pub price: Option<Decimal>,
    pub cl_ord_id: Option<String>,
    pub ord_type: String,
    pub time_in_force: BmTimeInForce,
}

impl OrderReq {
    pub fn from(order: &Order, symbol: String) -> Self {
        let order_qty = if order.position_side == ex_core::PositionSide::Long {
            order.amount
        } else {
            -order.amount
        };
        Self {
            symbol,
            side: order.side.into(),
            order_qty,
            price: Some(order.price.unwrap_or(Decimal::ZERO)),
            cl_ord_id: order.custom_order_id.to_owned(),
            ord_type: match order.typ {
                ex_core::OrderType::Limit => "Limit",
                ex_core::OrderType::Market => "Market",
            }
            .to_string(),
            time_in_force: order.time_in_force.into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct OrderRsp {
    #[serde(rename = "orderID")]
    pub order_id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelOrderReq<'a> {
    #[serde(rename = "orderID")]
    pub order_id: Option<OrderId<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cl_ord_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeReq {
    pub symbol: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct TradeRsp {
    pub timestamp: String,
    pub symbol: String,
    pub side: BmSide,
    pub size: Decimal,
    pub price: Decimal,
    pub tick_direction: String,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub trd_match_id: u64,
    pub gross_value: Decimal,
    pub home_notional: Decimal,
    pub foreign_notional: Decimal,
    pub trd_type: String,
}

impl TradeRsp {
    pub fn to_trade(self, exchange: Exchange) -> Trade {
        let date = DateTime::parse_from_rfc3339(&self.timestamp)
            .unwrap()
            .with_timezone(&Utc);
        let time_ms = date.timestamp_millis() as u64;
        let symbol = if exchange == Exchange::BitgetSwap {
            serde_plain::from_str::<BmSymbol>(&self.symbol).unwrap().0
        } else {
            serde_plain::from_str::<Symbol>(&self.symbol).unwrap()
        };
        ex_core::Trade {
            exchange,
            id: self.trd_match_id,
            time_ms,
            symbol,
            price: self.price,
            amount: self.size,
            // TODO parse from trd_type or tick_direction
            is_buyer_maker: false,
            count: 1,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Hash, Clone)]
#[serde(rename_all = "camelCase")]
pub enum SubscribeChannel {
    // 无需身份验证即可在主端点上使用以下订阅主题：
    Funding,
    Instrument,
    Insurance,
    Liquidation,
    OrderBookL2_25,
    OrderBookL2,
    OrderBook10,
    Quote,
    QuoteBin1m,
    QuoteBin5m,
    QuoteBin1h,
    QuoteBin1d,
    Settlement,
    Trade,
    TradeBin1m,
    TradeBin5m,
    TradeBin1h,
    TradeBin1d,
    // 以下订阅主题需要身份验证，并且在主要端点上也可用：
    Affiliate,
    Execution,
    Order,
    Margin,
    Position,
    Transact,
    Wallet,
    // 以下订阅仅在 /realtimePlatform 端点上可用：
    Announcement,
    Chat,
    Connected,
    PublicNotifications,
    PrivateNotifications,
}

impl std::fmt::Display for SubscribeChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        serde_plain::to_string(self).unwrap().fmt(f)
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Subscribe,
    Unsubscribe,
    AuthKeyExpires,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct SubscribeReq {
    pub op: Op,
    pub args: Vec<Value>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct SubscribeRsp {
    pub success: bool,
    pub request: SubscribeReq,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Partial,
    Update,
}

#[derive(Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WsResponse {
    pub action: Action,
    pub table: String,
    pub data: Vec<Value>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FundingWsRsp {
    pub symbol: BmSymbol,
    pub funding_rate: Decimal,
}

impl FundingWsRsp {
    pub fn to_funding(self, exchange: Exchange) -> FundingWs {
        FundingWs {
            symbol: self.symbol.0,
            funding_rate: self.funding_rate,
            exchange,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MarkPriceWs {
    pub mark_price: Decimal,
    pub symbol: BmSymbol,
    pub timestamp: String,
}

impl MarkPriceWs {
    pub fn to_mark_ws(self, exchange: Exchange) -> ex_core::MarkPrice {
        let date = DateTime::parse_from_rfc3339(&self.timestamp)
            .unwrap()
            .with_timezone(&Utc);
        let time_ms = date.timestamp_millis() as u64;
        ex_core::MarkPrice {
            exchange,
            symbol: self.symbol.0,
            time_ms,
            mark_price: self.mark_price,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BookTickerWs {
    pub symbol: BmSymbol,
    pub bid_price: Decimal,
    pub ask_price: Decimal,
    pub timestamp: String,
}

impl BookTickerWs {
    pub fn to_book_ticker_ws(self, exchange: Exchange) -> BookTicker {
        let date = DateTime::parse_from_rfc3339(&self.timestamp)
            .unwrap()
            .with_timezone(&Utc);
        let time_ms = date.timestamp_millis() as u64;
        BookTicker {
            exchange,
            symbol: self.symbol.0,
            remote_time_ms: time_ms,
            local_time_ns: common::time_ns(),
            bid_price: self.bid_price,
            bid_qty: Decimal::ZERO,
            ask_price: self.ask_price,
            ask_qty: Decimal::ZERO,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WalletWs {
    available_margin: Decimal,
    wallet_balance: Decimal,
}

impl From<WalletWs> for BalanceWs {
    fn from(value: WalletWs) -> Self {
        BalanceWs {
            total: value.wallet_balance,
            available: Some(value.available_margin),
        }
    }
}
