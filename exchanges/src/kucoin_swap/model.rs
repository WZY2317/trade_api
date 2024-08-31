use crate::base::{Account, BookTicker, Funding, Market, OrderBook, Symbol, Ticker, USDT};
use crate::kucoin_swap::prelude::EXCHANGE;
use common::serde_aux::{de_default_on_null, de_from_str};
use ex_core::{Asset, Exchange, Income, IncomeType};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::fmt::{Display, Formatter};

#[derive(Debug)]
pub struct KucoinSymbol(pub Symbol);

impl Display for KucoinSymbol {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}M", self.0.base, self.0.quote)
    }
}

impl Serialize for KucoinSymbol {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for KucoinSymbol {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        let v: Vec<&str> = s.split(USDT).collect();
        Ok(Self(Symbol::new(v[0])))
    }
}

#[derive(Debug, Deserialize)]
pub struct OrderBookRsp {
    symbol: KucoinSymbol,
    asks: Vec<(Decimal, Decimal)>,
    bids: Vec<(Decimal, Decimal)>,
    ts: u64,
}

impl Into<OrderBook> for OrderBookRsp {
    fn into(self) -> OrderBook {
        OrderBook {
            exchange: EXCHANGE,
            symbol: self.symbol.0,
            asks: self.asks,
            bids: self.bids,
            time_ms: self.ts,
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
pub struct AccountRsp {
    #[serde(deserialize_with = "de_from_str")]
    pub id: u64,
    currency: String,
    r#type: String,
    balance: Decimal,
    available: Decimal,
    holds: Decimal,
}

impl Into<Account> for AccountRsp {
    fn into(self) -> Account {
        Account {
            exchange: EXCHANGE,
            balance: self.balance,
            margin_balance: self.balance,
            available_balance: self.available,
            frozen_balance: self.holds,
            unrealized_pnl: Decimal::ZERO,
            assets: vec![],
            max_withdraw: self.available,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AccountReq {
    #[serde(skip_serializing_if = "Option::is_none")]
    currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    r#type: Option<String>,
}

impl AccountReq {
    pub fn new(typ: &str, symbol: Option<Symbol>) -> Self {
        Self {
            currency: symbol.map(|s| s.base),
            r#type: Some(typ.to_string()),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TickerRsp {
    symbol: KucoinSymbol,
    base_currency: String,
    quote_currency: String,
    max_order_qty: Decimal,
    max_price: Decimal,
    lot_size: Decimal,
    tick_size: Decimal,
    pub(crate) multiplier: Decimal,
    #[serde(deserialize_with = "de_default_on_null")]
    funding_fee_rate: Decimal,
    #[serde(deserialize_with = "de_default_on_null")]
    predicted_funding_fee_rate: Decimal,
    turnover_of_24h: Decimal,
    volume_of_24h: Decimal,
    last_trade_price: Decimal,
    #[serde(deserialize_with = "de_default_on_null")]
    next_funding_rate_time: u64,
    low_price: Decimal,
    high_price: Decimal,
    price_chg_pct: Decimal,
    price_chg: Decimal,
}

impl Into<Ticker> for TickerRsp {
    fn into(self) -> Ticker {
        Ticker {
            symbol: self.symbol.0,
            end_time: common::time_ms(),
            high_price: self.high_price,
            low_price: self.low_price,
            open_price: self.last_trade_price + self.price_chg,
            last_price: self.last_trade_price,
            volume: self.volume_of_24h,
            quote_volume: self.turnover_of_24h,
            price_change: self.price_chg,
            price_change_percent: self.price_chg_pct,
        }
    }
}

impl Into<Market> for TickerRsp {
    fn into(self) -> Market {
        Market {
            exchange: Exchange::KucoinSwap,
            symbol: self.symbol.0,
            base_asset: self.base_currency,
            quote_asset: self.quote_currency,
            tick_size: self.tick_size,
            amount_size: self.lot_size,
            price_precision: self.tick_size.scale() as u8,
            amount_precision: self.lot_size.scale() as u8,
            min_qty: Decimal::ZERO,
            max_qty: self.max_order_qty,
            min_notional: Decimal::ZERO,
            max_notional: self.max_order_qty * self.max_price,
        }
    }
}

impl Into<Funding> for TickerRsp {
    fn into(self) -> Funding {
        Funding {
            exchange: EXCHANGE,
            symbol: self.symbol.0,
            funding_rate: self.funding_fee_rate,
            next_funding_at: chrono::DateTime::from_timestamp_millis(
                self.next_funding_rate_time as i64,
            )
            .unwrap()
            .naive_utc(),
            funding_interval_hours: 8,
            next_funding_predict: Some(self.predicted_funding_fee_rate),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookTickerRsp {
    symbol: KucoinSymbol,
    best_bid_size: Decimal,
    best_bid_price: Decimal,
    best_ask_size: Decimal,
    best_ask_price: Decimal,
    ts: u64,
}

impl Into<BookTicker> for BookTickerRsp {
    fn into(self) -> BookTicker {
        BookTicker {
            exchange: EXCHANGE,
            symbol: self.symbol.0,
            remote_time_ms: self.ts / 1_000_000,
            local_time_ns: common::time_ns(),
            bid_price: self.best_bid_price,
            bid_qty: self.best_bid_size,
            ask_price: self.best_ask_price,
            ask_qty: self.best_ask_size,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KlineReq {
    symbol: KucoinSymbol,
    granularity: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<u64>,
}

impl KlineReq {
    pub fn new(symbol: Symbol, granularity: u64, from: Option<u64>, to: Option<u64>) -> Self {
        Self {
            symbol: KucoinSymbol(symbol),
            granularity,
            from,
            to,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FundingRateRsp {
    symbol: KucoinSymbol,
    granularity: u64,
    time_point: u64,
    value: Decimal,
    predicted_value: Decimal,
}

impl Into<Funding> for FundingRateRsp {
    fn into(self) -> Funding {
        Funding {
            exchange: EXCHANGE,
            symbol: self.symbol.0,
            funding_rate: self.value,
            next_funding_at: chrono::DateTime::from_timestamp_millis(self.time_point as i64)
                .unwrap()
                .naive_utc(),
            funding_interval_hours: std::cmp::min((self.granularity / 3600 / 1000) as u8, u8::MAX),
            next_funding_predict: Some(self.predicted_value),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    account_equity_total: Decimal,
    unrealised_pnl_total: Decimal,
    frozen_funds_total: Decimal,
    available_balance_total: Decimal,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDetailRsp {
    account_equity: Decimal,
    unrealised_pnl: Decimal,
    frozen_funds: Decimal,
    available_balance: Decimal,
    currency: String,
}

impl Into<Asset> for AccountDetailRsp {
    fn into(self) -> Asset {
        Asset {
            balance: self.account_equity,
            available_balance: self.available_balance,
            frozen_balance: self.frozen_funds,
            unrealized_pnl: self.unrealised_pnl,
            asset: self.currency,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwapAccountRsp {
    summary: Summary,
    accounts: Vec<AccountDetailRsp>,
}

impl Into<Account> for SwapAccountRsp {
    fn into(self) -> Account {
        let summary = self.summary;
        Account {
            exchange: EXCHANGE,
            balance: summary.account_equity_total,
            margin_balance: summary.account_equity_total,
            available_balance: summary.available_balance_total,
            frozen_balance: summary.frozen_funds_total,
            unrealized_pnl: summary.unrealised_pnl_total,
            assets: self.accounts.into_iter().map(|a| a.into()).collect(),
            max_withdraw: summary.available_balance_total,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub enum KcIncomeType {
    RealisedPNL,
    Deposit,
    Withdrawal,
    TransferIn,
    TransferOut,
}

impl TryFrom<IncomeType> for KcIncomeType {
    type Error = common::Error;
    fn try_from(t: IncomeType) -> Result<Self, Self::Error> {
        match t {
            IncomeType::RealizedPnl => Ok(Self::RealisedPNL),
            IncomeType::Transfer => Ok(Self::TransferIn),
            _ => Err(Self::Error::new("not support")),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomeReq {
    #[serde(skip_serializing_if = "Option::is_none")]
    start_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    r#type: Option<KcIncomeType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    currency: Option<String>,
}

impl IncomeReq {
    pub fn new(
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Self {
        let start_at = Some(begin_ms);
        let end_at = Some(end_ms);
        let r#type = income_type.and_then(|t| KcIncomeType::try_from(t).ok());
        let currency = symbol.map(|s| s.base);
        Self {
            start_at,
            end_at,
            r#type,
            currency,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomeRsp {
    pub has_more: bool,
    pub data_list: Vec<IncomeDetail>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomeDetail {
    #[serde(deserialize_with = "de_from_str")]
    time: i64,
    amount: Decimal,
    currency: String,
}

impl Into<Income> for IncomeDetail {
    fn into(self) -> Income {
        Income {
            exchange: EXCHANGE,
            symbol: Some(Symbol::new(&self.currency)),
            asset: self.currency,
            income: self.amount,
            income_type: IncomeType::RealizedPnl,
            time: chrono::DateTime::from_timestamp_millis(self.time).unwrap(),
            trade_id: None,
            info: "".to_string(),
        }
    }
}
