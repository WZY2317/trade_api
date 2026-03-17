use std::fmt::Display;
use std::ops::Sub;

use crate::base::{
    AccountSymbol, BookTicker, CommissionRate, Income, IncomeType, Kline, Market, Order, OrderBook,
    OrderId, OrderType, Side, SubTransfer, Symbol, Ticker, TimeInForce, Trade, Transfer, Withdraw,
};
use crate::kucoin_spot::rest::EXCHANGE;
use chrono::DateTime;
use common::serde_aux::{de_default_on_null, de_from_str};
use common::{time_ms, time_ns};
use ex_core::Exchange;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

const ACTIVE: &str = "active";
const MACKER: &str = "maker";

#[derive(Debug)]
pub struct KucoinSpotSymbol(pub Symbol);

impl Display for KucoinSpotSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-{}", self.0.base, self.0.quote)
    }
}

impl Serialize for KucoinSpotSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        String::serialize(&self.to_string(), serializer)
    }
}

impl<'de> Deserialize<'de> for KucoinSpotSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        let mut iter = s.split('-');
        let base = iter
            .next()
            .ok_or_else(|| serde::de::Error::custom("no base"))?
            .to_string();
        let quote = iter
            .next()
            .ok_or_else(|| serde::de::Error::custom("no quote"))?;
        let quote = serde_plain::from_str(quote)
            .map_err(|e| serde::de::Error::custom(format!("{quote} {e}")))?;
        Ok(KucoinSpotSymbol(Symbol { base, quote }))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct PageRsp<T> {
    pub current_page: u32,
    pub page_size: u32,
    pub total_num: u32,
    pub total_page: u32,
    pub items: Vec<T>,
}

#[derive(Debug, Deserialize)]
pub struct OrderBookRsp {
    asks: Vec<(Decimal, Decimal)>,
    bids: Vec<(Decimal, Decimal)>,
    time: u64,
}

impl Into<OrderBook> for OrderBookRsp {
    fn into(self) -> OrderBook {
        OrderBook {
            exchange: EXCHANGE,
            symbol: Default::default(),
            asks: self.asks,
            bids: self.bids,
            time_ms: self.time,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TickerRsp {
    time: Option<u64>,
    symbol: KucoinSpotSymbol,
    #[serde(deserialize_with = "de_default_on_null")]
    buy: Decimal,
    #[serde(deserialize_with = "de_default_on_null")]
    sell: Decimal,
    change_rate: Decimal,
    #[serde(deserialize_with = "de_default_on_null")]
    change_price: Decimal,
    high: Decimal,
    low: Decimal,
    vol: Decimal,
    vol_value: Decimal,
    #[serde(deserialize_with = "de_default_on_null")]
    last: Decimal,
}

impl Into<Ticker> for TickerRsp {
    fn into(self) -> Ticker {
        Ticker {
            symbol: self.symbol.0,
            end_time: self.time.unwrap_or_default(),
            high_price: self.high,
            low_price: self.low,
            open_price: self.last.sub(self.change_price),
            last_price: self.last,
            volume: self.vol,
            quote_volume: self.vol_value,
            price_change: self.change_price,
            price_change_percent: self.change_rate,
        }
    }
}

impl Into<BookTicker> for TickerRsp {
    fn into(self) -> BookTicker {
        BookTicker {
            exchange: EXCHANGE,
            symbol: self.symbol.0,
            bid_price: self.buy,
            ask_price: self.sell,
            remote_time_ms: self.time.unwrap_or_default(),
            local_time_ns: time_ns(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct TickersRsp {
    pub time: u64,
    pub ticker: Vec<TickerRsp>,
}

impl Into<Vec<Ticker>> for TickersRsp {
    fn into(self) -> Vec<Ticker> {
        self.ticker
            .into_iter()
            .map(|t| {
                let mut t: Ticker = t.into();
                t.end_time = self.time;
                t
            })
            .collect()
    }
}

impl Into<Vec<BookTicker>> for TickersRsp {
    fn into(self) -> Vec<BookTicker> {
        self.ticker
            .into_iter()
            .map(|t| {
                let mut t: BookTicker = t.into();
                t.remote_time_ms = self.time;
                t
            })
            .collect()
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct BookTickerRsp {
    pub size: Decimal,
    pub best_ask: Decimal,
    pub best_ask_size: Decimal,
    pub best_bid: Decimal,
    pub best_bid_size: Decimal,
    pub time: u64,
}

impl Into<BookTicker> for BookTickerRsp {
    fn into(self) -> BookTicker {
        BookTicker {
            exchange: EXCHANGE,
            symbol: Default::default(),
            bid_price: self.best_bid,
            bid_qty: self.best_bid_size,
            ask_price: self.best_ask,
            ask_qty: self.best_ask_size,
            remote_time_ms: self.time,
            local_time_ns: common::time_ns(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KlineReq {
    #[serde(rename = "type")]
    pub interval: &'static str,
    pub symbol: KucoinSpotSymbol,
    pub start_at: u64,
    pub end_at: u64,
}

impl KlineReq {
    pub fn new(symbol: Symbol, interval: Option<&'static str>, start_at: u64, end_at: u64) -> Self {
        Self {
            interval: interval.unwrap_or("1min"),
            symbol: KucoinSpotSymbol(symbol),
            start_at: start_at / 1000,
            end_at: end_at / 1000,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct KlineRsp(String, Decimal, Decimal, Decimal, Decimal, Decimal, Decimal);

impl TryInto<Kline> for KlineRsp {
    type Error = common::Error;
    fn try_into(self) -> Result<Kline, Self::Error> {
        let start_ms = self.0.parse::<u64>()? * 1000;
        Ok(Kline {
            start_ms,
            end_ms: start_ms + 60 * 1000,
            high: self.3,
            low: self.4,
            open: self.1,
            close: self.2,
            volume: self.5,
            turnover: self.6,
            ..Default::default()
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketRsp {
    pub symbol: KucoinSpotSymbol,
    pub base_currency: String,
    pub quote_currency: String,
    pub base_min_size: Decimal,
    pub base_max_size: Decimal,
    pub base_increment: Decimal,
    pub price_increment: Decimal,
    pub quote_min_size: Decimal,
    pub quote_max_size: Decimal,
}

impl Into<Market> for MarketRsp {
    fn into(self) -> Market {
        Market {
            exchange: Exchange::KucoinSpot,
            symbol: self.symbol.0,
            base_asset: self.base_currency,
            quote_asset: self.quote_currency,
            tick_size: self.price_increment,
            amount_size: self.base_increment,
            min_qty: self.base_min_size,
            max_qty: self.base_max_size,
            price_precision: self.price_increment.scale() as u8,
            amount_precision: self.base_increment.scale() as u8,
            min_notional: self.quote_min_size,
            max_notional: self.quote_max_size,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct OrderDetailRsp {
    pub id: String,
    pub symbol: KucoinSpotSymbol,
    #[serde(rename = "type")]
    pub order_type: OrderType,
    pub side: Side,
    pub price: Decimal,
    pub size: Decimal,
    pub deal_funds: Decimal,
    pub deal_size: Decimal,
    pub fee: Decimal,
    pub time_in_force: TimeInForce,
    pub client_oid: String,
    pub is_active: bool,
    pub created_at: u64,
}

impl Into<Order> for OrderDetailRsp {
    fn into(self) -> Order {
        let state = match (self.deal_size.is_zero(), self.is_active) {
            (true, false) => crate::base::OrderState::Cancelled,
            (true, true) => crate::base::OrderState::New,
            (false, true) => crate::base::OrderState::PartiallyFilled,
            (false, false) => crate::base::OrderState::Filled,
        };
        let reduce_only = self.side != Side::Buy;
        Order {
            exchange: EXCHANGE,
            symbol: self.symbol.0,
            side: self.side,
            price: Some(self.price),
            amount: self.size,
            position_side: crate::base::PosSide::Long,
            reduce_only,
            typ: self.order_type,
            time_in_force: self.time_in_force,
            order_id: self.id,
            custom_order_id: Some(self.client_oid),
            user_id: 0,
            state,
            filled_amount: self.deal_size,
            avg_price: self.deal_funds / self.deal_size,
            cum_filled_amount: self.deal_funds,
            entry_price: Decimal::ZERO,
            fee: self.fee,
            ..Default::default()
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderListReq {
    pub status: Option<&'static str>,
    pub symbol: Option<KucoinSpotSymbol>,
    pub current_page: u32,
    pub page_size: u32,
}

impl OrderListReq {
    pub fn new(symbol: Option<Symbol>) -> Self {
        let symbol = symbol.map(KucoinSpotSymbol);
        Self {
            status: Some(ACTIVE),
            symbol,
            current_page: 1,
            page_size: 500,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostOrderReq {
    pub client_oid: String,
    pub side: Side,
    pub symbol: KucoinSpotSymbol,
    #[serde(rename = "type")]
    pub order_type: OrderType,
    #[serde(flatten)]
    pub market_params: Option<MarketParam>,
    #[serde(flatten)]
    pub limit_params: Option<LimitParam>,
}

impl From<&Order> for PostOrderReq {
    fn from(order: &Order) -> Self {
        let (market_params, limit_params) = match order.typ {
            OrderType::Limit => {
                let (post_only, time_in_force) = match order.time_in_force {
                    TimeInForce::MakerOnly => (Some(true), Some(TimeInForce::GTC)),
                    _ => (None, Some(order.time_in_force)),
                };
                (
                    None,
                    Some(LimitParam {
                        price: order.price.unwrap_or(Decimal::ZERO),
                        size: order.amount,
                        time_in_force,
                        post_only,
                    }),
                )
            }
            OrderType::Market => (
                Some(MarketParam {
                    size: Some(order.amount),
                    funds: None,
                }),
                None,
            ),
        };
        Self {
            client_oid: order.custom_order_id.clone().unwrap_or_default(),
            side: order.side,
            symbol: KucoinSpotSymbol(order.symbol.clone()),
            order_type: order.typ,
            market_params,
            limit_params,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitParam {
    pub price: Decimal,
    pub size: Decimal,
    pub time_in_force: Option<TimeInForce>,
    pub post_only: Option<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketParam {
    pub size: Option<Decimal>,
    pub funds: Option<Decimal>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostOrderRsp {
    pub order_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct CancelOrderRsp {
    pub cancelled_order_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeHistoryReq<'a> {
    pub order_id: Option<OrderId<'a>>,
    pub symbol: Option<KucoinSpotSymbol>,
    pub start_at: Option<u64>,
    pub end_at: Option<u64>,
}

impl<'a> TradeHistoryReq<'a> {
    pub fn new(
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        symbol: Symbol,
        order_id: Option<OrderId<'a>>,
    ) -> Self {
        Self {
            order_id,
            symbol: Some(KucoinSpotSymbol(symbol)),
            start_at: begin_ms,
            end_at: end_ms,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeRsp {
    pub symbol: KucoinSpotSymbol,
    #[serde(deserialize_with = "de_from_str")]
    pub trade_id: u64,
    pub liquidity: String,
    pub price: Decimal,
    pub size: Decimal,
    pub created_at: u64,
}

impl Into<Trade> for TradeRsp {
    fn into(self) -> Trade {
        Trade {
            exchange: EXCHANGE,
            id: self.trade_id,
            time_ms: self.created_at,
            symbol: self.symbol.0,
            price: self.price,
            amount: self.size,
            is_buyer_maker: self.liquidity == MACKER,
            count: 1,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "UPPERCASE")]
enum Direction {
    In,
    Out,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccountType {
    // Main,
    Trade,
    // TradeHf,
    Margin,
    Contract,
    Isolated,
    // IsolatedV2,
    // MarginV2,
}

impl From<AccountSymbol> for AccountType {
    fn from(v: AccountSymbol) -> Self {
        match v {
            AccountSymbol::Spot => Self::Trade,
            AccountSymbol::UsdtFuture => Self::Contract,
            AccountSymbol::CoinFuture => Self::Contract,
            AccountSymbol::Margin => Self::Margin,
            AccountSymbol::IsolatedMargin => Self::Isolated,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubTransferReq {
    client_oid: String,
    currency: String,
    amount: Decimal,
    direction: Direction,
    account_type: Option<AccountType>,
    sub_account_type: Option<AccountType>,
    sub_user_id: String,
}

impl TryFrom<SubTransfer> for SubTransferReq {
    type Error = common::Error;

    fn try_from(value: SubTransfer) -> Result<Self, Self::Error> {
        let (sub, direction, account_type, sub_account_type) =
            match (value.to_account, value.from_account) {
                (Some(sub), None) => (
                    sub,
                    Direction::Out,
                    value.from_account_type.into(),
                    value.to_account_type.into(),
                ),
                (None, Some(sub)) => (
                    sub,
                    Direction::In,
                    value.to_account_type.into(),
                    value.from_account_type.into(),
                ),
                _ => {
                    return Err(common::Error::new(
                        "to_account and from_account only one can be set",
                    ))
                }
            };
        Ok(Self {
            client_oid: time_ms().to_string(),
            currency: value.asset,
            amount: value.amount,
            direction,
            sub_user_id: sub,
            account_type: Some(account_type),
            sub_account_type: Some(sub_account_type),
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct SubTransferRsp {
    pub order_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferReq {
    client_oid: String,
    currency: String,
    amount: Decimal,
    from: String,
    to: String,
    from_tag: Option<String>,
    to_tag: Option<String>,
}

impl From<Transfer> for TransferReq {
    fn from(value: Transfer) -> Self {
        let from: AccountType = value.from.into();
        let to: AccountType = value.to.into();
        Self {
            client_oid: time_ms().to_string(),
            currency: value.asset,
            amount: value.amount,
            from: sonic_rs::to_string(&from).unwrap().to_lowercase(),
            to: sonic_rs::to_string(&to).unwrap().to_lowercase(),
            from_tag: None,
            to_tag: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct TransferRsp {
    pub order_id: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AccountDirection {
    In,
    Out,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum BusinessType {
    Deposit,
    Withdraw,
    Transfer,
    SubTransfer,
    TradeExchange,
    MarginExchange,
    KucoinBonus,
}

impl From<IncomeType> for BusinessType {
    fn from(v: IncomeType) -> Self {
        match v {
            IncomeType::Transfer => Self::Transfer,
            IncomeType::InsuranceClear => Self::TradeExchange,
            IncomeType::ReferralKickback => Self::KucoinBonus,
            IncomeType::CommissionRebate => Self::KucoinBonus,
            _ => Self::TradeExchange,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountHistoryReq {
    currency: Option<String>,
    direction: Option<AccountDirection>,
    biz_type: Option<BusinessType>,
    start_at: Option<u64>,
    end_at: Option<u64>,
}

impl AccountHistoryReq {
    pub fn new(
        currency: Option<String>,
        biz_type: Option<IncomeType>,
        start_at: Option<u64>,
        end_at: Option<u64>,
    ) -> Self {
        Self {
            currency,
            direction: Some(AccountDirection::In),
            biz_type: biz_type.map(Into::into),
            start_at,
            end_at,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct AccountHistoryRsp {
    pub id: String,
    pub currency: String,
    pub amount: Decimal,
    pub fee: Decimal,
    pub balance: Decimal,
    pub account_type: AccountType,
    pub biz_type: String,
    pub direction: String,
    pub created_at: u64,
    pub context: String,
}

impl Into<Income> for AccountHistoryRsp {
    fn into(self) -> Income {
        Income {
            exchange: EXCHANGE,
            symbol: Default::default(),
            asset: self.currency,
            income: self.amount,
            income_type: IncomeType::Transfer,
            time: DateTime::from_timestamp_millis(self.created_at as i64).unwrap(),
            trade_id: Some(self.id),
            info: "".to_string(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommissionRateRsp {
    pub taker_fee_rate: Decimal,
    pub maker_fee_rate: Decimal,
}

impl Into<CommissionRate> for CommissionRateRsp {
    fn into(self) -> CommissionRate {
        CommissionRate {
            symbol: Default::default(),
            maker_commission_rate: self.maker_fee_rate,
            taker_commission_rate: self.taker_fee_rate,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawReq {
    pub currency: String,
    pub address: String,
    pub amount: Decimal,
    pub memo: Option<String>,
    pub is_inner: Option<bool>,
    pub chain: Option<String>,
}

impl From<Withdraw> for WithdrawReq {
    fn from(_value: Withdraw) -> Self {
        unimplemented!()
        // Self {
        //     currency: value.coin,
        //     address: value.address,
        //     amount: value.amount,
        //     memo: value.address_tag,
        //     is_inner: Some(value.is_local),
        //     chain: todo!(),
        // }
    }
}
