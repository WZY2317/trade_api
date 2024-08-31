#![allow(unused)]

use std::{collections::HashMap, default, hash::DefaultHasher, str::FromStr};

use crate::swap::common::{deserialize_decimal_or_zero, deserialize_vec_with_null};
use crate::swap::rest::ApexSwapRest;
use common::{serde_aux::de_from_str, Error};
use ex_core::{
    Account, ExConfig, Exchange, Funding, Market, Order, Position, PrefixMulExt, QuoteCcy,
    RawValue, Symbol, Ticker,
};
use once_cell::sync::Lazy;
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

pub const EXCHANGE: Exchange = Exchange::ApexSwap;

pub static APEX_LAZY_GLOBALS: Lazy<(
    FxHashMap<String, u16>,
    FxHashMap<String, ApexPerpetualContract>,
)> = Lazy::new(init_lazy_globals);

pub(crate) fn init_lazy_globals() -> (
    FxHashMap<String, u16>,
    FxHashMap<String, ApexPerpetualContract>,
) {
    let mut prefix_mul_map =
        FxHashMap::with_capacity_and_hasher(8, std::hash::BuildHasherDefault::default());
    let (mut contracts, currencies) = ApexSwapRest::new(&ExConfig::default())
        .perpetual_contracts()
        .expect("Load perpetual contracts failed");
    let mut currencies_map = HashMap::new();
    for currency in currencies {
        currencies_map.insert(currency.token.clone(), currency);
    }

    let mut contracts_map =
        FxHashMap::with_capacity_and_hasher(8, std::hash::BuildHasherDefault::default());
    for mut contract in contracts.into_iter() {
        let symbol = contract.symbol.clone();
        if symbol.prefix_mul != 1 {
            prefix_mul_map.insert(symbol.inner.base, symbol.prefix_mul);
        }
        let settle_currency = currencies_map
            .get(&contract.settle_currency_id)
            .expect("Can't find settle currency");
        contract.settle_currency = settle_currency.clone();
        let inner = &contract.symbol.inner;
        let symbol = format!("{}-{}", inner.base, inner.quote);
        contracts_map.insert(symbol, contract);
    }
    (prefix_mul_map, contracts_map)
}

pub(crate) fn swap_prefix_mul_by_base(base_ccy: &str) -> u16 {
    APEX_LAZY_GLOBALS.0.get(base_ccy).copied().unwrap_or(1)
}

pub(crate) fn get_contract_by_symbol(symbol: &str) -> Option<&ApexPerpetualContract> {
    APEX_LAZY_GLOBALS.1.get(symbol)
}

#[derive(Debug, Clone)]
pub(crate) struct ApexSymbol {
    pub inner: Symbol,
    pub prefix_mul: u16,
}

impl ApexSymbol {
    pub fn new(value: Symbol) -> Self {
        let prefix_mul = swap_prefix_mul_by_base(&value.base);
        ApexSymbol {
            inner: value,
            prefix_mul,
        }
    }
}

impl From<ApexSymbol> for Symbol {
    fn from(value: ApexSymbol) -> Self {
        value.inner
    }
}

impl std::fmt::Display for ApexSymbol {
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

impl FromStr for ApexSymbol {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(serde_plain::from_str(s)?)
    }
}

impl Serialize for ApexSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

/// 既支持有-的Symbol，也支持无-的Symbol
/// 见测试用例：test_parse_apex_symbol_prefix_mul
impl<'de> Deserialize<'de> for ApexSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        fn parse_concated_symbol(symbol: &str, start: usize) -> (&str, QuoteCcy) {
            let end = symbol.len();
            let mut quote = QuoteCcy::USDT;
            let mut quote_len = 4;
            let bytes = symbol.as_bytes();
            if bytes[end - 1] == b'T' {
            } else if bytes[end - 1] == b'H' {
                quote = QuoteCcy::ETH;
                quote_len = 3;
            } else if bytes[end - 1] == b'C' {
                if bytes[end - 2] == b'D' {
                    quote = QuoteCcy::USDC;
                } else if bytes[end - 2] == b'T' {
                    quote = QuoteCcy::BTC;
                    quote_len = 3;
                }
            } else if bytes[end - 1] == b'D' {
                if bytes[end - 4] == b'B' {
                    quote = QuoteCcy::BUSD;
                } else if bytes[end - 4] == b'D' {
                    quote = QuoteCcy::FDUSD;
                    quote_len = 5;
                } else {
                    quote = QuoteCcy::USD;
                    quote_len = 3;
                }
            } else if bytes[end - 1] == b'R' {
                quote = QuoteCcy::EUR;
                quote_len = 3;
            } else {
                quote = QuoteCcy::Other;
            }
            (&symbol[start..(end - quote_len)], quote)
        }

        fn parse_symbol(symbol: &str, start: usize) -> Symbol {
            let end = symbol.len();
            let (base, quote) = match symbol.find('-') {
                Some(index) => {
                    let quote = &symbol[(index + 1)..end];
                    (&symbol[start..index], QuoteCcy::from_str(quote).unwrap())
                }
                None => parse_concated_symbol(symbol, start),
            };
            Symbol {
                base: base.to_string(),
                quote,
            }
        }

        let symbol = String::deserialize(deserializer)?;

        let mut prefix_mul = 1;
        if !symbol.as_bytes()[0].is_ascii_digit() {
            let inner = parse_symbol(&symbol, 0);
            return Ok(Self { inner, prefix_mul });
        }

        let bytes = symbol.as_bytes();
        prefix_mul = (bytes[0] - b'0') as u16;
        let mut i = 1;
        while i < bytes.len() {
            if bytes[i].is_ascii_digit() {
                prefix_mul = prefix_mul * 10 + (bytes[i] - b'0') as u16;
                i += 1;
            } else {
                break;
            }
        }
        let inner = parse_symbol(&symbol, i);
        Ok(Self { inner, prefix_mul })
    }
}

#[derive(Default)]
pub(crate) struct AuthParams {
    pub key: String,
    pub secret: String,
    pub passphrase: String,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexAccount {
    pub created_at: u64,
    pub token: String,
    pub status: String,
    pub taker_fee_rate: Decimal,
    pub maker_fee_rate: Decimal,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexAccountResponse {
    pub stark_key: String,
    #[serde(deserialize_with = "de_from_str")]
    pub position_id: u64,
    pub ethereum_address: String,
    pub accounts: Vec<ApexAccount>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexCurrency {
    #[serde(rename = "id")]
    pub token: String,
    pub step_size: Decimal,
    pub stark_ex_asset_id: String,
    #[serde(deserialize_with = "deserialize_decimal_or_zero", default)]
    pub stark_ex_resolution: Decimal,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexPerpetualContract {
    pub symbol: ApexSymbol,
    pub settle_currency_id: String,
    #[serde(skip)]
    pub settle_currency: ApexCurrency,
    #[serde(deserialize_with = "deserialize_decimal_or_zero", default)]
    pub stark_ex_resolution: Decimal,
    pub stark_ex_synthetic_asset_id: String,
}

impl From<ApexPerpetualContract> for Market {
    fn from(v: ApexPerpetualContract) -> Self {
        Market {
            exchange: Exchange::ApexSwap,
            symbol: v.symbol.inner,
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexAllSymbols {
    pub usdc_config: ApexTokenConfig,
    pub usdt_config: ApexTokenConfig,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexTokenConfig {
    pub currency: Vec<ApexCurrency>,
    pub perpetual_contract: Vec<ApexPerpetualContract>,
}

#[derive(Deserialize)]
pub(crate) struct ApexRestRsp {
    #[serde(default)]
    pub data: Option<RawValue>,
    pub code: Option<u32>,
    #[serde(default)]
    pub msg: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub detail: Option<RawValue>,
}

#[derive(Deserialize, Debug)]
pub(crate) struct ApexRestUser {
    #[serde(rename = "ethereumAddress")]
    ethereum_address: String,
    #[serde(rename = "isRegistered")]
    is_registered: bool,
    #[serde(deserialize_with = "de_from_str")]
    id: u64,
    email: String,
    username: String,
}

#[derive(Serialize)]
pub(crate) struct GetFundingParam {
    pub token: String,
    pub symbol: Option<String>,
}

impl GetFundingParam {
    pub fn usdt() -> Self {
        Self {
            token: QuoteCcy::USDT.to_string(),
            symbol: None,
        }
    }

    pub fn usdc() -> Self {
        Self {
            token: QuoteCcy::USDC.to_string(),
            symbol: None,
        }
    }

    pub fn symbol(symbol: Symbol) -> Self {
        Self {
            token: symbol.quote.to_string(),
            symbol: Some(format!("{}-{}", symbol.base, symbol.quote)),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct ApexFunding {}

impl From<ApexFunding> for Funding {
    fn from(v: ApexFunding) -> Self {
        Funding {
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexFundingRsp {
    #[serde(deserialize_with = "deserialize_vec_with_null")]
    pub funding_values: Vec<ApexFunding>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Balance {
    pub total_equity_value: Decimal,
    pub available_balance: Decimal,
    pub initial_margin: Decimal,
    pub maintenance_margin: Decimal,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexAccountBalance {
    pub usdt_balance: Balance,
    pub usdc_balance: Balance,
}

impl From<ApexAccountBalance> for Account {
    fn from(v: ApexAccountBalance) -> Self {
        Account {
            exchange: EXCHANGE,
            balance: v.usdc_balance.available_balance,
            ..Default::default()
        }
    }
}

/// https://api-docs.pro.apex.exchange/?shell#publicapi_v2-get-ticker-data-v2
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexRestTicker {
    pub symbol: ApexSymbol,
    high_price_24h: Decimal,
    low_price_24h: Decimal,
    last_price: Decimal,
    volume_24h: Decimal,
}

impl From<ApexRestTicker> for Ticker {
    fn from(v: ApexRestTicker) -> Self {
        Ticker {
            symbol: v.symbol.inner,
            end_time: 0,
            high_price: v.high_price_24h,
            low_price: v.low_price_24h,
            open_price: Decimal::ZERO,
            last_price: v.last_price,
            volume: v.volume_24h,
            quote_volume: Decimal::ZERO,
            price_change: Decimal::ZERO,
            price_change_percent: Decimal::ZERO,
        }
    }
}

/// https://api-docs.pro.apex.exchange/?shell#privateapi_v2-get-order-id-v2
#[derive(Serialize)]
pub(crate) struct OrderParam {
    pub id: String,
    pub token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexRestOrder {
    /// Order id
    id: String,
    /// Client create the Randomized id
    client_order_id: String,
    account_id: String,
    pub symbol: ApexSymbol,
    side: String,
    price: Decimal,
    trigger_price: Decimal,
    size: Decimal,
    #[serde(rename = "type")]
    typ: String,
    created_at: u64,
    expires_at: u64,
    status: String,
    time_in_force: String,
    #[serde(default)]
    post_only: Option<bool>,
    #[serde(default)]
    unfillable_at: Option<u64>,
    #[serde(default)]
    cancel_reason: Option<String>,
    #[serde(default)]
    trailing_percent: Option<Decimal>,
}

impl From<ApexRestOrder> for Order {
    fn from(v: ApexRestOrder) -> Self {
        let prefix_mutl = v.symbol.prefix_mul;
        Order {
            exchange: EXCHANGE,
            symbol: v.symbol.inner,
            price: prefix_mutl.price2base(v.price),
            amount: prefix_mutl.qty2base(v.size),
            order_id: v.id,
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexWsTickerSnapshot {
    symbol: ApexSymbol,
    last_price: Decimal,
    index_price: Decimal,
    price_24h_pcnt: Decimal,
    high_price_24h: Decimal,
    low_price_24h: Decimal,
    turnover_24h: Decimal,
    volume_24h: Decimal,
    funding_rate: Decimal,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApexWsTickerDelta {
    symbol: ApexSymbol,
    #[serde(default)]
    last_price: Option<Decimal>,
    #[serde(default)]
    index_price: Option<Decimal>,
    #[serde(default)]
    price_24h_pcnt: Option<Decimal>,
    #[serde(default)]
    high_price_24h: Option<Decimal>,
    #[serde(default)]
    low_price_24h: Option<Decimal>,
    #[serde(default)]
    turnover_24h: Option<Decimal>,
    #[serde(default)]
    volume_24h: Option<Decimal>,
    #[serde(default)]
    funding_rate: Option<Decimal>,
}

#[derive(Deserialize)]
pub(crate) struct ApexWsOrder {
    symbol: ApexSymbol,
    #[serde(rename = "type")]
    typ: String,
    price: Decimal,
    // time_in_force: u8,
    // limit_fee: Decimal,
    side: String,
    size: Decimal,
    // reduce_only: bool,
    status: String,
    // is_liquidate: bool,
    // trigger_price: Decimal,
}

impl From<ApexWsOrder> for Order {
    fn from(v: ApexWsOrder) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        Order {
            price: prefix_mul.price2base(v.price),
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct ApexWsOrderList {
    pub orders: Vec<ApexWsOrder>,
}

#[derive(Deserialize, Debug)]
pub(crate) struct ApexWsPosition {}

impl From<ApexWsPosition> for Position {
    fn from(v: ApexWsPosition) -> Self {
        Position {
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct ApexWsPositionList {
    pub positions: Vec<ApexWsPosition>,
}

#[cfg(test)]
mod tests {
    use ex_core::QuoteCcy;

    use crate::swap::model::ApexSymbol;

    // https://pro.apex.exchange/api/v2/symbols
    #[test]
    fn test_parse_apex_symbol_prefix_mul() {
        for (str, prefix_mul, base, quote) in [
            ("ETHUSD", 1, "ETH", QuoteCcy::USD),
            ("BTCUSDC", 1, "BTC", QuoteCcy::USDC),
            ("BTC-USDC", 1, "BTC", QuoteCcy::USDC),
            ("1000SATSUSDT", 1000, "SATS", QuoteCcy::USDT),
            ("1000SATS-USDT", 1000, "SATS", QuoteCcy::USDT),
            ("1000BONKUSDT", 1000, "BONK", QuoteCcy::USDT),
            ("1000PEPEUSD", 1000, "PEPE", QuoteCcy::USD),
        ] {
            let symbol: ApexSymbol = str.parse().unwrap();
            assert_eq!(symbol.prefix_mul, prefix_mul);
            assert_eq!(symbol.inner.base, base);
            assert_eq!(symbol.inner.quote, quote);
        }
    }
}
