use super::swap::model::{BnPosSide, BnSymbol, Filter, OrderSide, UM_SYMBOL};
use ex_core::{Order, OrderType, PosSide, TimeInForce};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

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
    pub contract_status: String,
    pub symbol: String,
    pub pair: BnSymbol,
    pub price_precision: u8,
    pub quantity_precision: u8,
    pub filters: Vec<Filter>,
}

impl SymbolInfo {
    pub fn is_open(&self) -> bool {
        self.contract_type == "PERPETUAL" && self.contract_status == "TRADING"
    }
    pub fn is_cm_contract(&self) -> bool {
        self.contract_type == "PERPETUAL" && self.quote_asset == "USD"
    }
    pub fn is_cm_current_quarter(&self) -> bool {
        self.contract_type == "CURRENT_QUARTER"
    }
    pub fn is_cm_next_quarter(&self) -> bool {
        self.contract_type == "NEXT_QUARTER"
    }
}
#[derive(Debug, Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum BnOrderType {
    Limit,
    #[default]
    Market,
}
#[derive(Serialize, Debug)]
pub struct OrderRequest {
    pub symbol: String,
    pub side: OrderSide,
    pub price: Option<Decimal>,
    pub quantity: Decimal,

    /// 现货无该字段
    #[serde(rename = "positionSide")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_side: Option<BnPosSide>,

    #[serde(rename = "type")]
    pub order_type: BnOrderType,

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
}
impl OrderRequest {
    pub(crate) fn new_cm_order(order: &Order, is_dual_side: bool) -> Self {
        let symbol = UM_SYMBOL.get(&order.symbol.base).cloned().unwrap();
        Self {
            symbol,
            side: order.side.into(),
            order_type: match order.typ {
                OrderType::Limit => BnOrderType::Limit,
                OrderType::Market => BnOrderType::Market,
            },
            price: match order.typ {
                OrderType::Limit => Some(order.price),
                _ => None,
            },
            quantity: order.amount,
            position_side: if is_dual_side {
                Some(match order.position_side {
                    PosSide::Long => BnPosSide::Long,
                    PosSide::Short => BnPosSide::Short,
                })
            } else {
                None
            },
            time_in_force: match order.typ {
                OrderType::Limit => Some(order.time_in_force),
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
#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CancelOrderReq<'a> {
    pub symbol: String,
    pub order_id: &'a str,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PmAccountInfo {
    pub asset: String,
    pub total_wallet_balance: Decimal,
    pub cross_margin_asset: Decimal,
    pub cross_margin_borrowed: Decimal,
    pub cross_margin_free: Decimal,
    pub cross_margin_interest: Decimal,
    pub cross_margin_locked: Decimal,
    pub um_wallet_balance: Decimal,
    #[serde(rename = "umUnrealizedPNL")]
    pub um_unrealized_pnl: Decimal,
    pub cm_wallet_balance: Decimal,
    #[serde(rename = "cmUnrealizedPNL")]
    pub cm_unrealized_pnl: Option<Decimal>,
    pub update_time: i64,
    pub negative_balance: String,
}
