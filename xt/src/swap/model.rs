#![allow(dead_code)]

use crate::{base, XtSwapRest};
use ex_core::{Order, OrderType, PosSide, Side};
use once_cell::sync::Lazy;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

use common::serde_aux::de_from_num_or_str;

pub(crate) trait PrefixMulExt {
    fn price2base(self, v: Decimal) -> Decimal;
    fn qty2base(self, v: Decimal) -> Decimal;
    fn price2ex(self, v: Decimal) -> Decimal;
    fn qty2ex(self, v: Decimal) -> Decimal;
}

impl PrefixMulExt for u16 {
    #[inline]
    fn price2base(self, v: Decimal) -> Decimal {
        if self == 1 {
            v
        } else {
            v / Decimal::from(self)
        }
    }
    #[inline]
    fn qty2base(self, v: Decimal) -> Decimal {
        if self == 1 {
            v
        } else {
            v * Decimal::from(self)
        }
    }
    #[inline]
    fn price2ex(self, v: Decimal) -> Decimal {
        if self == 1 {
            v
        } else {
            v * Decimal::from(self)
        }
    }
    #[inline]
    fn qty2ex(self, v: Decimal) -> Decimal {
        if self == 1 {
            v
        } else {
            v / Decimal::from(self)
        }
    }
}

pub(crate) fn split_prefix_mul(base: &str) -> (u16, String) {
    let mut mul: u16 = 0;
    let mut seen_digit = false;
    let mut digit_len: usize = 0;
    for b in base.bytes() {
        if b.is_ascii_digit() {
            seen_digit = true;
            digit_len += 1;
            mul = mul.saturating_mul(10).saturating_add((b - b'0') as u16);
        } else {
            break;
        }
    }
    // Treat leading digits as "prefix mul" only when mul != 1 (same idea as Binance 1INCH).
    if seen_digit && mul > 1 && digit_len < base.len() {
        (mul, base[digit_len..].to_string())
    } else {
        (1, base.to_string())
    }
}

pub(crate) fn base_with_prefix(base: &str) -> String {
    SWAP_SYMBOL_TO_PREFIX_MUL
        .get(base)
        .copied()
        .filter(|x| *x != 1)
        .map(|mul| format!("{mul}{base}"))
        .unwrap_or_else(|| base.to_string())
}

/// base_coin(UPPERCASE, 去掉前缀倍数) -> prefix_mul
pub static SWAP_SYMBOL_TO_PREFIX_MUL: Lazy<FxHashMap<String, u16>> = Lazy::new(|| {
    let mut map = FxHashMap::with_capacity_and_hasher(64, std::hash::BuildHasherDefault::default());
    for s in XtSwapRest::new(base::ExConfig::default())
        .exchange_info()
        .unwrap()
    {
        // Only keep PERPETUAL products. XT symbol list includes dated delivery contracts like
        // `eth_usdt_260626` which may have different contractSize and would otherwise overwrite
        // the perpetual mapping.
        if !s.contract_type.eq_ignore_ascii_case("PERPETUAL") {
            continue;
        }
        let base_coin = s.base_coin.to_ascii_uppercase();
        let (mul, base) = split_prefix_mul(&base_coin);
        if mul != 1 && !base.is_empty() {
            map.insert(base, mul);
        }
    }
    map
});

/// base_coin(UPPERCASE, 去掉前缀倍数) -> contract_size
///
/// XT futures 下单量使用“张数”(整数)，contract_size 用于把“张数”换算为标的数量等场景。
/// 仿照 Binance 的设计：用 Lazy 在首次使用时拉一次交易所 exchange info 缓存。
pub static SWAP_SYMBOL_TO_CONTRACT_SIZE: Lazy<FxHashMap<String, Decimal>> = Lazy::new(|| {
    let mut map = FxHashMap::with_capacity_and_hasher(64, std::hash::BuildHasherDefault::default());
    for s in XtSwapRest::new(base::ExConfig::default())
        .exchange_info()
        .unwrap()
    {
        // Only keep PERPETUAL products. Dated delivery contracts may have different contractSize.
        if !s.contract_type.eq_ignore_ascii_case("PERPETUAL") {
            continue;
        }
        let base_coin = s.base_coin.to_ascii_uppercase();
        let (_mul, base) = split_prefix_mul(&base_coin);
        if s.contract_size != Decimal::ONE {
            map.insert(base, s.contract_size);
        }
    }
    map
});

#[inline]
pub(crate) fn contract_size_by_base(base: &str) -> Decimal {
    SWAP_SYMBOL_TO_CONTRACT_SIZE
        .get(base)
        .copied()
        .unwrap_or(Decimal::ONE)
}

#[inline]
pub(crate) fn contracts_to_qty(base: &str, contracts: Decimal) -> Decimal {
    contracts * contract_size_by_base(base)
}

#[inline]
pub(crate) fn qty_to_contracts_exact(base: &str, qty: Decimal) -> Result<i64, common::Error> {
    let cs = contract_size_by_base(base);
    let contracts = (qty / cs).normalize();
    let truncated = contracts.trunc();
  
    if truncated != contracts {
        return Err(common::Error::new(
            "xt futures qty must convert to integer contracts (qty/contract_size)",
        ));
    }
    truncated
        .to_i64()
        .ok_or_else(|| common::Error::new("xt futures origQty overflow"))
}

/// 类似 Binance 的 `BnSymbol`：把 XT 的「prefix_mul + contract_size」收敛到一个类型里。
///
/// - `inner`: 统一使用去前缀后的 base（例如 `SHIB`），quote 为 `USDT`
/// - `prefix_mul`: 例如 1000（对应 `1000SHIB`）
/// - `contract_size`: 用于 qty <-> contracts 换算
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub struct XtSymbol {
    pub inner: base::Symbol,
    pub prefix_mul: u16,
    pub contract_size: Decimal,
}

impl XtSymbol {
    pub fn new(inner: base::Symbol) -> Self {
        let prefix_mul = SWAP_SYMBOL_TO_PREFIX_MUL
            .get(&inner.base)
            .copied()
            .unwrap_or(1);
        let contract_size = SWAP_SYMBOL_TO_CONTRACT_SIZE
            .get(&inner.base)
            .copied()
            .unwrap_or(Decimal::ONE);
        Self {
            inner,
            prefix_mul,
            contract_size,
        }
    }

    /// XT 实际订阅/请求用的 symbol 字符串（lowercase, `base_quote`，base 可能带前缀倍数）。
    pub fn to_xt_string(&self) -> String {
        let base = if self.prefix_mul == 1 {
            self.inner.base.clone()
        } else {
            format!("{}{}", self.prefix_mul, self.inner.base)
        };
        format!("{}_{}", base, self.inner.quote).to_ascii_lowercase()
    }
}

impl From<XtSymbol> for base::Symbol {
    fn from(value: XtSymbol) -> Self {
        value.inner
    }
}

impl std::fmt::Display for XtSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_xt_string())
    }
}

impl std::fmt::Debug for XtSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.fmt(f)
    }
}

impl FromStr for XtSymbol {
    type Err = common::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let parts = s.split('_').collect::<Vec<_>>();
        let base_raw = parts.first().copied().unwrap_or("").to_ascii_uppercase();
        let (prefix_mul, base) = split_prefix_mul(&base_raw);
        let quote = parts.get(1).copied().unwrap_or("USDT").to_ascii_uppercase();
        let quote = quote.parse().unwrap_or(base::QuoteCcy::Other);
        let inner = base::Symbol { base, quote };
        Ok(Self::new(inner).with_prefix(prefix_mul))
    }
}

impl XtSymbol {
    fn with_prefix(mut self, prefix_mul: u16) -> Self {
        self.prefix_mul = prefix_mul;
        self
    }
}

impl Serialize for XtSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_xt_string())
    }
}

impl<'de> Deserialize<'de> for XtSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        XtSymbol::from_str(&symbol).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_split_prefix_mul() {
        assert_eq!(split_prefix_mul("BTC"), (1, "BTC".to_string()));
        assert_eq!(split_prefix_mul("1000SHIB"), (1000, "SHIB".to_string()));
        assert_eq!(split_prefix_mul("1INCH"), (1, "1INCH".to_string())); // leading digit is part of symbol
        assert_eq!(split_prefix_mul("0ABC"), (1, "0ABC".to_string()));
    }

    #[test]
    fn test_xt_symbol_parse_and_display() {
        let s: XtSymbol = "btc_usdt".parse().unwrap();
        assert_eq!(s.inner.base, "BTC");
        assert_eq!(s.to_string(), "btc_usdt");

        let s: XtSymbol = "1000shib_usdt".parse().unwrap();
        assert_eq!(s.prefix_mul, 1000);
        assert_eq!(s.inner.base, "SHIB");
        assert_eq!(s.to_string(), "1000shib_usdt");

        let s: XtSymbol = "1inch_usdt".parse().unwrap();
        assert_eq!(s.prefix_mul, 1);
        assert_eq!(s.inner.base, "1INCH");
        assert_eq!(s.to_string(), "1inch_usdt");
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct XtError {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub msg: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct XtResp<T> {
    #[serde(default)]
    pub error: Option<XtError>,
    #[serde(rename = "msgInfo", default)]
    pub msg_info: String,
    pub result: T,
    #[serde(rename = "returnCode", default)]
    pub return_code: i32,
}

impl<T> XtResp<T> {
    pub(crate) fn into_result(self, context: &str) -> Result<T, common::Error> {
        let (code, msg) = self
            .error
            .as_ref()
            .map(|e| (e.code.as_str(), e.msg.as_deref().unwrap_or("")))
            .unwrap_or(("", ""));
        if self.return_code == 0 && code.is_empty() {
            Ok(self.result)
        } else {
            Err(common::Error::new(&format!(
                "xt api error: context={context} returnCode={} code={} msg={}",
                self.return_code, code, msg
            )))
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SymbolListResult {
    pub symbols: Vec<SymbolInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SymbolInfo {
    pub contract_type: String,
    pub base_coin: String,
    pub quote_coin: String,
    pub symbol: String,
    pub trade_switch: bool,
    pub is_open_api: bool,

    #[serde(deserialize_with = "de_from_num_or_str")]
    pub contract_size: rust_decimal::Decimal,

    pub price_precision: u8,
    pub quantity_precision: u8,

    #[serde(deserialize_with = "de_from_num_or_str")]
    pub min_notional: rust_decimal::Decimal,
    #[serde(deserialize_with = "de_from_num_or_str")]
    pub max_notional: rust_decimal::Decimal,
    #[serde(deserialize_with = "de_from_num_or_str")]
    pub min_qty: rust_decimal::Decimal,

    #[serde(deserialize_with = "de_from_num_or_str")]
    pub min_step_price: rust_decimal::Decimal,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateOrderReq {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_order_id: Option<String>,
    pub symbol: String,
    pub order_side: String,
    pub order_type: String,
    pub orig_qty: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<rust_decimal::Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_in_force: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_profit_price: Option<rust_decimal::Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_stop_price: Option<rust_decimal::Decimal>,
    pub position_side: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CancelOrderReq<'a> {
    pub order_id: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CancelAllReq<'a> {
    pub symbol: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OrderListReq<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_order_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OrderListResp {
    pub items: Vec<OrderItem>,
    pub page: u32,
    pub ps: u32,
    pub total: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OrderItem {
    pub client_order_id: String,
    pub order_id: u64,
    pub symbol: String,
    pub order_side: String,
    pub order_type: String,
    #[serde(deserialize_with = "de_from_num_or_str")]
    pub orig_qty: i64,
    #[serde(deserialize_with = "de_from_num_or_str")]
    pub executed_qty: i64,
    pub avg_price: rust_decimal::Decimal,
    pub price: rust_decimal::Decimal,
    pub state: String,
    pub time_in_force: String,
    pub created_time: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OrderDetail {
    pub client_order_id: String,
    pub order_id: u64,
    pub symbol: String,
    pub order_side: String,
    pub order_type: String,
    #[serde(deserialize_with = "de_from_num_or_str")]
    pub orig_qty: i64,
    #[serde(deserialize_with = "de_from_num_or_str")]
    pub executed_qty: i64,
    pub avg_price: rust_decimal::Decimal,
    pub price: rust_decimal::Decimal,
    pub state: String,
    pub time_in_force: String,
    pub created_time: u64,
    #[serde(default)]
    pub trigger_profit_price: rust_decimal::Decimal,
    #[serde(default)]
    pub trigger_stop_price: rust_decimal::Decimal,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenOrderItem {
    pub order_id: String,
    pub client_order_id: Option<String>,
    pub symbol: String,
    pub order_type: String,
    pub order_side: String,
    pub position_side: String,
    pub time_in_force: String,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    pub price: rust_decimal::Decimal,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    pub orig_qty: rust_decimal::Decimal,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    pub executed_qty: rust_decimal::Decimal,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    pub avg_price: rust_decimal::Decimal,
    pub state: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OrderDetailReq<'a> {
    pub order_id: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenOrdersReq<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<&'a str>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdjustLeverageReq<'a> {
    pub symbol: &'a str,
    pub position_side: &'a str,
    pub leverage: u8,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChangePositionTypeReq<'a> {
    pub symbol: &'a str,
    pub position_side: &'a str,
    pub position_type: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateOrderReq {
    pub order_id: String,
    pub price: rust_decimal::Decimal,
    pub orig_qty: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_profit_price: Option<rust_decimal::Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_stop_price: Option<rust_decimal::Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_price_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profit_delegate_order_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profit_delegate_time_in_force: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profit_delegate_price: Option<rust_decimal::Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_delegate_order_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_delegate_time_in_force: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_delegate_price: Option<rust_decimal::Decimal>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BalanceItem {
    pub coin: String,
    pub wallet_balance: rust_decimal::Decimal,
    #[serde(default)]
    pub available_balance: rust_decimal::Decimal,
    #[serde(default)]
    pub open_order_margin_frozen: rust_decimal::Decimal,
    #[serde(default)]
    pub isolated_margin: rust_decimal::Decimal,
    #[serde(default)]
    pub crossed_margin: rust_decimal::Decimal,
    #[serde(default)]
    pub amount: rust_decimal::Decimal,
    #[serde(default)]
    pub total_amount: rust_decimal::Decimal,
    #[serde(default)]
    pub profit: rust_decimal::Decimal,
    #[serde(default)]
    pub not_profit: rust_decimal::Decimal,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PositionItem {
    pub symbol: String,
    pub position_side: String,
    pub position_type: String,
    pub leverage: u8,
    pub entry_price: rust_decimal::Decimal,
    pub position_size: rust_decimal::Decimal,
    pub realized_profit: rust_decimal::Decimal,
    pub isolated_margin: rust_decimal::Decimal,
    #[serde(default)]
    pub mark_price: rust_decimal::Decimal,
    #[serde(default)]
    pub unrealized_profit: rust_decimal::Decimal,
    #[serde(default)]
    pub liquidation_price: rust_decimal::Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XtOrderReq {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_order_id: Option<String>,
    pub symbol: XtSymbol,
    #[serde(serialize_with = "ser_side_upper")]
    pub order_side: Side,
    #[serde(serialize_with = "ser_order_type_upper")]
    pub order_type: OrderType,
    /// Quantity in contracts (张)
    pub orig_qty: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<rust_decimal::Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_in_force: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_profit_price: Option<rust_decimal::Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_stop_price: Option<rust_decimal::Decimal>,
    pub position_side: PosSide,
    /// CROSSED / ISOLATED
    pub position_type: String,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn ser_side_upper<S>(v: &Side, s: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    let out = match v {
        Side::Buy => "BUY",
        Side::Sell => "SELL",
    };
    s.serialize_str(out)
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn ser_order_type_upper<S>(v: &OrderType, s: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    let out = match v {
        OrderType::Limit => "LIMIT",
        OrderType::Market => "MARKET",
    };
    s.serialize_str(out)
}

impl XtOrderReq {
    pub fn new(order: Order, is_cross: bool) -> Self {
        let cs = contract_size_by_base(&order.symbol.base);
        let orig_qty = qty_to_contracts_exact(&order.symbol.base, order.amount)
            .unwrap_or_else(|_| {
                let contracts = (order.amount / cs).round();
                contracts.to_i64().unwrap_or_default()
            });
        let time_in_force = Some(
            match order.time_in_force {
                base::TimeInForce::GTC => "GTC",
                base::TimeInForce::IOC => "IOC",
                base::TimeInForce::FOK => "FOK",
                base::TimeInForce::MakerOnly => "GTX",
            }
            .to_string(),
        );
        let position_type = if is_cross {
            "CROSSED"
        } else {
            "ISOLATED"
        };

        Self {
            client_order_id: order.custom_order_id,
            symbol: XtSymbol::new(order.symbol),
            order_side: order.side,
            order_type: order.typ,
            orig_qty,
            price: order.price,
            time_in_force,
            trigger_profit_price: None,
            trigger_stop_price: None,
            position_side: order.position_side,
            position_type: position_type.to_string(),
        }
    }
}
