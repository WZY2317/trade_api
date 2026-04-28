use serde::{Deserialize, Serialize};

use common::serde_aux::de_from_num_or_str;

#[derive(Debug, Deserialize)]
pub(crate) struct XtError {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub msg: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct XtResp<T> {
    #[serde(default)]
    pub error: Option<XtError>,
    #[serde(rename = "msgInfo", default)]
    pub msg_info: String,
    pub result: T,
    #[serde(rename = "returnCode")]
    pub return_code: i32,
}

impl<T> XtResp<T> {
    pub(crate) fn into_result(self, context: &str) -> Result<T, common::Error> {
        let (code, msg) = self
            .error
            .as_ref()
            .map(|e| (e.code.as_str(), e.msg.as_str()))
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
    pub client_order_id: String,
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
    pub available_balance: rust_decimal::Decimal,
    pub open_order_margin_frozen: rust_decimal::Decimal,
    pub isolated_margin: rust_decimal::Decimal,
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
}

