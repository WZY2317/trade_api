use super::swap::model::{BnPosSide, BnSymbol, Filter, OrderSide, UM_SYMBOL};
use crate::swap::{
    self,
    model::{BnOrderState, ExecutionType},
};
use ex_core::{Fill, MarginOrderResponse, Order, OrderId, OrderType, PosSide, PrefixMulExt, TimeInForce};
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

// #[derive(Debug, Serialize, Deserialize)]
// pub struct Fill {
//     pub price: Decimal,

//     pub qty: Decimal,

//     pub commission: Decimal,

//     pub commissionAsset: String,
// }
// #[derive(Debug, Serialize, Deserialize)]
// #[serde(rename_all = "camelCase")]
// pub struct MarginOrderResponse
// {
//     pub symbol: Symbol,
//     pub orderId: u64,
//     pub clientOrderId: String,
//     pub transactTime: u64,
//     pub price:Decimal,
//     pub origQty: Decimal,
//     pub executedQty: Decimal,
//     pub cummulativeQuoteQty: Decimal,
//     pub status: String,
//     pub timeInForce: TimeInForce,
//     #[serde(rename = "type")]
//     pub order_type:OrderType,
//     pub side: OrderSide,
//     pub fills: Vec<Fill>,
//     pub margin_buy_borrow_amount: Option<Decimal>,
//     pub margin_buy_borrow_asset: Option<String>,
// }

// #[derive(Clone,Default, Debug, Serialize, Deserialize)]
// #[serde(rename_all = "camelCase")]
// pub struct BnMarginOrderResponse
// {
//     pub symbol: Symbol,
//     pub order_id: u64,
//     pub client_order_id: String,
//     pub transact_time: u64,
//     pub price:Decimal,
//     pub orig_qty: Decimal,
//     pub execute_qty: Decimal,
//     pub cummulative_quote_qty: Decimal,
//     #[serde(rename="UPPERCASE")]
//     pub status: OrderState,
//     pub time_in_force: TimeInForce,
//     #[serde(rename = "type")]
//     pub order_type:BnOrderType,
//     pub side: OrderSide,
//     pub fills: Vec<Fill>,
//     pub margin_buy_borrow_amount: Option<Decimal>,
//     pub margin_buy_borrow_asset: Option<String>,
//     pub executed_qty: Decimal,
// }
// impl Into<MarginOrderResponse> for BnMarginOrderResponse
// {
//     fn into(self) -> MarginOrderResponse {
//         MarginOrderResponse {
//             symbol: self.symbol,
//             order_id: self.order_id,
//             client_order_id: self.client_order_id,
//             transact_time: self.transact_time,
//             price: self.price,
//             orig_qty: self.orig_qty,
//             execute_qty: self.execute_qty,
//             cummulative_quote_qty: self.cummulative_quote_qty,
//             status: self.status.into(),
//             time_in_force: self.time_in_force,
//             order_type: match self.order_type {
//                 BnOrderType::Limit => OrderType::Limit,
//                 BnOrderType::Market => OrderType::Market,
//             },
//             side: self.side.into(),
//             fills: self.fills,
//             margin_buy_borrow_amount: self.margin_buy_borrow_amount,
//             margin_buy_borrow_asset: self.margin_buy_borrow_asset,
//             executed_qty:self.executed_qty
//         }
//     }

// }
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelOrderRes {
    pub symbol: BnSymbol,
    pub order_id: u64,
    pub client_order_id: String,
    pub price: Decimal,
    pub orig_qty: Decimal,
    pub executed_qty: Decimal,
    pub cummulative_quote_qty: Decimal,
    pub status: String,
    pub time_in_force: swap::model::TimeInForce,
    #[serde(rename = "type")]
    pub order_type: BnOrderType,
    pub side: OrderSide,
}
impl Into<Order> for CancelOrderRes {
    fn into(self) -> Order {
        Order {
            exchange: ex_core::Exchange::BinancePm,
            symbol: self.symbol.into(),
            order_id: self.order_id.to_string(),
            custom_order_id: Some(self.client_order_id),
            price: Some(self.price),
            amount: self.orig_qty,
            filled_amount: self.executed_qty,
            typ: match self.order_type {
                BnOrderType::Limit => OrderType::Limit,
                BnOrderType::Market => OrderType::Market,
            },
            time_in_force: self.time_in_force.into(),
            side: self.side.into(),
            state: match self.status.as_str() {
                "NEW" => ex_core::model::OrderState::New,
                "PARTIALLY_FILLED" => ex_core::model::OrderState::PartiallyFilled,
                "FILLED" => ex_core::model::OrderState::Filled,
                "CANCELED" => ex_core::model::OrderState::Cancelled,
                "REJECTED" => ex_core::model::OrderState::Cancelled,
                "EXPIRED" => ex_core::model::OrderState::Expired,
                _ => ex_core::model::OrderState::Cancelled,
            },
            ..Default::default()
        }
    }
}
#[derive(Debug, Serialize, Deserialize)]
pub struct MarginLoanOrder {
    pub asset: String,
    pub amount: Decimal,
}
impl MarginLoanOrder {
    pub fn new(asset: &str, amount: Decimal) -> Self {
        Self {
            asset: asset.to_string(),
            amount,
        }
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanResponse {
    pub tran_id: u64,
}
#[derive(Debug, Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum BnOrderType {
    Limit,
    #[default]
    Market,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MarginOrderRequest {
    pub symbol: String,
    pub side: OrderSide,
    #[serde(rename = "type")]
    pub typ: BnOrderType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Decimal>,
    pub quantity: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote_order_qty: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ice_berg_qty: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_in_force: Option<TimeInForce>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_client_order_id: Option<String>,
}
impl MarginOrderRequest {
    pub fn new(order: &Order) -> Self {
        let bn_symbol: BnSymbol = BnSymbol::new(order.symbol.clone(), false);
        let prefix_mul = bn_symbol.prefix_mul;
        Self {
            symbol: bn_symbol.to_string(),
            side: order.side.into(),
            typ: match order.typ {
                OrderType::Limit => BnOrderType::Limit,
                OrderType::Market => BnOrderType::Market,
            },
            price: match order.typ {
                OrderType::Limit => Some(prefix_mul.price2ex(order.price.unwrap_or(Decimal::ZERO))),
                _ => None,
            },
            quantity: order.amount,
            quote_order_qty: None,
            ice_berg_qty: None,
            time_in_force: if order.typ == OrderType::Limit {
                Some(order.time_in_force)
            } else {
                None
            },
            new_client_order_id: order.custom_order_id.clone(),
        }
    }
}
#[derive(Deserialize, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BnMarginOrderResponse {
    pub symbol: BnSymbol,
    pub order_id: u64,
    pub client_order_id: String,
    pub transact_time: u64,
    pub price: Decimal,
    pub orig_qty: Decimal,
    pub executed_qty: Decimal,
    pub cummulative_quote_qty: Decimal,
    pub status: String,
    pub time_in_force: TimeInForce,
    #[serde(rename = "type")]
    pub order_type: BnOrderType,
    pub side: OrderSide,
    pub fills: Vec<Fill>,
    pub margin_buy_borrow_amount: Option<Decimal>,
    pub margin_buy_borrow_asset: Option<String>,
}
impl Into<MarginOrderResponse> for BnMarginOrderResponse {
    fn into(self) -> MarginOrderResponse {
        MarginOrderResponse {
            symbol: self.symbol.into(),
            order_id: self.order_id,
            client_order_id: self.client_order_id,
            transact_time: self.transact_time,
            price: self.price,
            orig_qty: self.orig_qty,
            execute_qty: self.executed_qty,
            cummulative_quote_qty: self.cummulative_quote_qty,
            status: match self.status.as_str() {
                "NEW" => ex_core::model::OrderState::New,
                "PARTIALLY_FILLED" => ex_core::model::OrderState::PartiallyFilled,
                "FILLED" => ex_core::model::OrderState::Filled,
                "CANCELED" => ex_core::model::OrderState::Cancelled,
                "REJECTED" => ex_core::model::OrderState::Cancelled,
                "EXPIRED" => ex_core::model::OrderState::Expired,
                _ => ex_core::model::OrderState::Cancelled,
            },
            time_in_force: self.time_in_force,
            order_type: match self.order_type {
                BnOrderType::Limit => OrderType::Limit,
                BnOrderType::Market => OrderType::Market,
            },
            side: self.side.into(),
            fills: self.fills,
            margin_buy_borrow_amount: self.margin_buy_borrow_amount,
            margin_buy_borrow_asset: self.margin_buy_borrow_asset,
            executed_qty: self.executed_qty,
        }
    }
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
    pub(crate) fn new_cm_order(
        order: &Order,
        is_dual_side: bool,
        category: Option<ex_core::model::PriceMatch>,
    ) -> Self {
        let symbol = UM_SYMBOL.get(&order.symbol.base).cloned().unwrap();
        let bn_symbol: BnSymbol = BnSymbol::new(order.symbol.clone(), false);
        let prefix_mul = bn_symbol.prefix_mul;
        Self {
            symbol,
            side: order.side.into(),
            order_type: match order.typ {
                OrderType::Limit => BnOrderType::Limit,
                OrderType::Market => BnOrderType::Market,
            },
            price: if category.is_some() {
                None // 如果 category 有值（`Some`），则 `price` 被设置为 `None`
            } else {
                match order.typ {
                    OrderType::Limit => {
                        Some(prefix_mul.price2ex(order.price.unwrap_or(Decimal::ZERO)))
                        // 如果是 Limit 类型，使用 `price2ex` 转换价格
                    }
                    _ => None, // 其他类型的 `order.typ` 都返回 `None`
                }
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

/// /papi/v1/account 账户信息
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PmAccountInfoV2 {
    /// 统一账户维持保证金率
    #[serde(rename = "uniMMR")]
    pub uni_mmr: Decimal,
    /// 以USD计价的账户权益
    #[serde(rename = "accountEquity")]
    pub account_equity: Decimal,
    /// 不考虑质押率的以USD计价账户权益
    #[serde(rename = "actualEquity")]
    pub actual_equity: Decimal,
    /// 以USD计价的所需起始保证金
    #[serde(rename = "accountInitialMargin")]
    pub account_initial_margin: Decimal,
    /// 以USD计价统一账户维持保证金
    #[serde(rename = "accountMaintMargin")]
    pub account_maint_margin: Decimal,
    /// 统一账户账户状态
    #[serde(rename = "accountStatus")]
    pub account_status: String,
    /// 以USD计价的最大可转出金额
    #[serde(rename = "virtualMaxWithdrawAmount")]
    pub virtual_max_withdraw_amount: Decimal,
    #[serde(rename = "totalAvailableBalance")]
    #[serde(default)]
    pub total_available_balance: String,
    #[serde(rename = "totalMarginOpenLoss")]
    #[serde(default)]
    pub total_margin_open_loss: String,
    /// 更新时间 (ms)
    #[serde(rename = "updateTime")]
    pub update_time: u64,
}

/// /papi/v1/um/positionRisk 或 /papi/v1/cm/positionRisk
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PmPositionRisk {
    /// 交易对
    pub symbol: String,
    /// 开仓均价
    #[serde(rename = "entryPrice")]
    pub entry_price: Decimal,
    /// 当前标记价格
    #[serde(rename = "markPrice")]
    pub mark_price: Decimal,
    /// 持仓未实现盈亏
    #[serde(rename = "unRealizedProfit")]
    pub un_realized_profit: Decimal,
    /// 爆仓价
    #[serde(rename = "liquidationPrice")]
    pub liquidation_price: Decimal,
    /// 当前杠杆倍数
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub leverage: u8,
    /// 头寸数量，符号代表多空方向, 正数为多, 负数为空
    #[serde(rename = "positionAmt")]
    pub position_amt: Decimal,
    /// 持仓方向 (BOTH, LONG, SHORT)
    #[serde(rename = "positionSide")]
    pub position_side: BnPosSide,
    /// 当前杠杆倍数允许的名义价值上限 (仅UM有)
    #[serde(rename = "maxNotionalValue")]
    #[serde(default)]
    pub max_notional_value: Decimal,
    /// 名义价值 (USD)
    #[serde(default)]
    pub notional: Decimal,
    /// 更新时间 (ms)
    #[serde(rename = "updateTime")]
    pub update_time: u64,
}

impl From<PmPositionRisk> for ex_core::Position {
    fn from(v: PmPositionRisk) -> Self {
        let bn_symbol: BnSymbol = v
            .symbol
            .parse()
            .unwrap_or_else(|_| BnSymbol::new(ex_core::Symbol::new("UNKNOWN"), false));
        let prefix_mul = bn_symbol.prefix_mul;
        let position_side = v.position_side.to_base(v.position_amt.is_sign_positive());
        ex_core::Position {
            exchange: ex_core::Exchange::BinancePm,
            symbol: bn_symbol.into(),
            position_side,
            leverage: v.leverage,
            entry_price: prefix_mul.price2base(v.entry_price),
            position_amt: prefix_mul.qty2base(v.position_amt).abs(),
            unrealized_profit: v.un_realized_profit,
            mark_price: prefix_mul.price2base(v.mark_price),
            liq_price: Some(prefix_mul.price2base(v.liquidation_price)),
            isolated: false, // PM 均为全仓
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccountEventType {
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
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
#[serde(tag = "e", rename_all = "SCREAMING_SNAKE_CASE")] // 以 `e` 字段区分变体
pub enum PmStream {
    OrderTradeUpdate(OrderTradeUpdate),
    #[serde(rename = "executionReport")]
    MarginOrderUpdate(MarginOrderDetail),
    #[serde(rename = "RISK_LEVEL_CHANGE")]
    RiskLevelChange,
    AccountUpdate(AccountUpdate),
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct AccountUpdateV2 {
    #[serde(rename = "e")]
    pub event_type: String,
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(rename = "T")]
    pub transaction_time: u64,
    #[serde(rename = "a")]
    pub account: AccountUpdateData,
}
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct RiskLevelChange {
    #[serde(rename = "riskLevelChange")]
    pub event_type: String, // 事件类型: RISK_LEVEL_CHANGE
    #[serde(rename = "E")]
    pub event_time: u64, // 事件时间

    #[serde(rename = "u")]
    pub uni_mmr: Decimal, // 统一保证金率

    #[serde(rename = "s")]
    pub status: String, // 状态类型: MARGIN_CALL, REDUCE_ONLY, FORCE_LIQUIDATION

    #[serde(rename = "eq")]
    pub equity: Decimal, // 保证金总额（美元）

    #[serde(rename = "ae")]
    pub actual_equity: Decimal, // 未计算抵押率的真实权益（美元）

    #[serde(rename = "m")]
    pub maintenance_margin: Decimal, // 维持保证金（美元）
}
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct AccountUpdate {
    pub fs: String,
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(rename = "T", default)]
    pub trans_time: u64,
    #[serde(default)]
    pub i: Option<String>,
    pub a: AccountUpdateData,
}
#[derive(Debug, Deserialize, Clone)]
#[allow(dead_code)]
pub struct AccountUpdateData {
    #[serde(rename = "m")]
    pub reason: AccountEventType,
    #[serde(rename = "B")]
    pub balance: Vec<Balance>,
    #[serde(rename = "P")]
    pub pos: Vec<PmPosition>,
}

/// /papi/v1/balance 查询参数
#[derive(Debug, Serialize)]
pub struct BalanceQuery<'a> {
    #[serde(skip_serializing_if = "str::is_empty")]
    pub asset: &'a str,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CMAccountRes
{
    pub assets: Vec<CMAsset>,
    pub positions: Vec<CMPosition>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CMAsset
{
    pub asset: String,
    /// 全仓账户余额
    pub cross_wallet_balance: Decimal,
    /// 全仓持仓未实现盈亏
    pub cross_un_pnl: Decimal,
    /// 维持保证金
    pub maint_margin: Decimal,
    /// 当前所需起始保证金
    pub initial_margin: Decimal,
    /// 持仓所需起始保证金(基于最新标记价格)
    pub position_initial_margin: Decimal,
    /// 当前挂单所需起始保证金(基于最新标记价格)
    pub open_order_initial_margin: Decimal,
    /// 更新时间
    pub update_time: i64,
}
impl From<CMAsset> for ex_core::model::Asset {
    fn from(v: CMAsset) -> Self {
        ex_core::model::Asset {
            asset: v.asset,
            balance: v.cross_wallet_balance,
            available_balance: v.cross_wallet_balance - v.initial_margin - v.open_order_initial_margin,
            frozen_balance: v.initial_margin + v.open_order_initial_margin,
            unrealized_pnl: v.cross_un_pnl,
        }
    }
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CMPosition
{
    pub symbol: BnSymbol,
    pub position_amt: Decimal,
    /// 起始保证金
    pub initial_margin: Decimal,
    /// 维持保证金
    pub maint_margin: Decimal,
    /// 未实现盈亏
    pub unrealized_profit: Decimal,
    /// 持仓所需起始保证金(基于最新标记价格)
    pub position_initial_margin: Decimal,
    /// 当前挂单所需起始保证金(基于最新标记价格)
    pub open_order_initial_margin: Decimal,
    /// 杠杆倍数
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub leverage: u8,
    /// 持仓方向
    pub position_side: BnPosSide,
    /// 开仓均价
    pub entry_price: Decimal,
    /// 最大可开数量
    pub max_qty: Decimal,
    /// 更新时间
    pub update_time: i64,
}
#[derive(Debug, Deserialize, Clone)]
pub struct Balance {
    #[serde(rename = "a")]
    pub asset: String,

    #[serde(rename = "wb")]
    pub wallet_balance: Decimal, // 钱包余额

    #[serde(rename = "cw")]
    pub cross_wallet_balance: Decimal, // 交叉保证金余额

    #[serde(rename = "bc")]
    pub balance_change: Decimal, // 余额变动
}
impl From<Balance> for ex_core::model::Account {
    fn from(b: Balance) -> Self {
        ex_core::model::Account {
            exchange: ex_core::Exchange::BinancePm,
            balance: b.wallet_balance,
            available_balance: b.cross_wallet_balance,
            max_withdraw: b.balance_change, //其实是余额变动
            ..Default::default()
        }
    }
}
#[derive(Debug, Deserialize, Clone)]
pub struct PmPosition {
    #[serde(rename = "s")]
    pub symbol: BnSymbol, // 合约交易对

    #[serde(rename = "pa")]
    pub position_amt: Decimal, // 持仓数量（正表示多头，负表示空头）

    #[serde(rename = "ep")]
    pub entry_price: Decimal, // 开仓均价

    #[serde(rename = "cr")]
    pub realized_profit: Decimal, // 已实现收益

    #[serde(rename = "up")]
    pub unrealized_profit: Decimal, // 未实现收益

    #[serde(rename = "ps")]
    pub position_side: BnPosSide, // 持仓方向（LONG、SHORT、BOTH）

    #[serde(rename = "bep")]
    pub breakeven_price: Option<Decimal>, // 盈亏平衡价格（部分情况下为 null）
}
impl From<PmPosition> for ex_core::model::Position {
    fn from(pos: PmPosition) -> Self {
        let bn_symbol = pos.symbol;
        let prefix_mul = bn_symbol.prefix_mul;
        ex_core::model::Position {
            exchange: ex_core::Exchange::BinancePm,
            symbol: bn_symbol.into(),
            position_side: pos
                .position_side
                .to_base(pos.position_amt.is_sign_positive()),
            entry_price: prefix_mul.price2ex(pos.entry_price),
            unrealized_profit: pos.unrealized_profit,
            liq_price: pos.breakeven_price.map(|x| prefix_mul.price2ex(x)),
            isolated: false,
            position_amt: prefix_mul.qty2base(pos.position_amt),
            ..Default::default()
        }
    }
}
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct OrderTradeUpdate {
    #[serde(rename = "E")]
    pub event_time: u64,
    #[serde(rename = "T")]
    pub tran_time: u64,
    pub fs: String,
    pub o: OrderDetail,
}
#[derive(Debug, Deserialize)]
pub struct OrderDetail {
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

    #[serde(rename = "p")]
    pub price: Decimal,

    #[serde(rename = "q")]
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

    /// 手续费资产类型 (可选)
    #[serde(rename = "N")]
    #[serde(default)]
    pub fee_ccy: String,

    /// 手续费金额 (可选)
    #[serde(rename = "n")]
    #[serde(default)]
    pub fee: Decimal,

    #[serde(rename = "R")]
    pub reduce_only: bool,

    #[serde(rename = "f")]
    pub time_in_force: TimeInForce,

    #[serde(rename = "m")]
    pub is_maker: bool,

    /// 策略单类型 (可选)
    #[serde(rename = "st")]
    #[serde(default)]
    pub strategy_type: Option<String>,

    /// 策略单ID (可选)
    #[serde(rename = "si")]
    #[serde(default)]
    pub strategy_id: Option<u64>,

    /// STP模式 (可选)
    #[serde(rename = "V")]
    #[serde(default)]
    pub stp_mode: Option<String>,

    /// gtd字段 (可选)
    #[serde(rename = "gtd")]
    #[serde(default)]
    pub gtd: Option<u64>,
}
impl From<OrderDetail> for Order {
    fn from(detail: OrderDetail) -> Self {
        let bn_symbol = detail.symbol;
        let prefix_mul = bn_symbol.prefix_mul;
        Order {
            exchange: ex_core::Exchange::BinancePm,
            symbol: bn_symbol.into(),
            order_id: detail.order_id.to_string(),
            custom_order_id: Some(detail.client_order_id),
            price: Some(prefix_mul.price2ex(detail.price)),
            amount: prefix_mul.qty2base(detail.amount),
            filled_amount: prefix_mul.qty2base(detail.filled_amount),
            typ: if detail.is_maker {
                OrderType::Limit
            } else {
                OrderType::Market
            },
            time_in_force: detail.time_in_force,
            side: detail.side.into(),
            position_side: detail
                .position_side
                .to_base(detail.amount.is_sign_positive()),
            state: match detail.order_state {
                BnOrderState::New => ex_core::model::OrderState::New,
                BnOrderState::PartiallyFilled => ex_core::model::OrderState::PartiallyFilled,
                BnOrderState::Filled => ex_core::model::OrderState::Filled,
                BnOrderState::Canceled => ex_core::model::OrderState::Cancelled,
                BnOrderState::Expired => ex_core::model::OrderState::Expired,
                _ => ex_core::model::OrderState::Cancelled, // 默认处理
            },
            reduce_only: detail.reduce_only,
            fee_ccy: detail.fee_ccy,
            fee: detail.fee,
            pnl: detail.pnl,
            ..Default::default()
        }
    }
}

/// 杠杆账户订单事件 (executionReport)
/// https://developers.binance.com/docs/zh-CN/derivatives/portfolio-margin/user-data-streams/Event-Margin-Order-Update
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct MarginOrderDetail {
    /// 事件时间
    #[serde(rename = "E")]
    pub event_time: u64,

    /// 交易对
    #[serde(rename = "s")]
    pub symbol: BnSymbol,

    /// clientOrderId
    #[serde(rename = "c")]
    pub client_order_id: String,

    /// 订单方向
    #[serde(rename = "S")]
    pub side: OrderSide,

    /// 订单类型 (LIMIT, MARKET, STOP_LOSS, STOP_LOSS_LIMIT, TAKE_PROFIT, TAKE_PROFIT_LIMIT, LIMIT_MAKER)
    #[serde(rename = "o")]
    pub order_type: String,

    /// 有效方式 (GTC, IOC, FOK)
    #[serde(rename = "f")]
    pub time_in_force: String,

    /// 订单原始数量
    #[serde(rename = "q")]
    pub orig_qty: Decimal,

    /// 订单原始价格
    #[serde(rename = "p")]
    pub price: Decimal,

    /// 止盈止损单触发价格
    #[serde(rename = "P")]
    #[serde(default)]
    pub stop_price: Decimal,

    /// OCO订单 OrderListId (-1 表示非OCO)
    #[serde(rename = "g")]
    #[serde(default)]
    pub order_list_id: i64,

    /// 原始订单自定义ID (撤单场景下可见)
    #[serde(rename = "C")]
    #[serde(default)]
    pub orig_client_order_id: String,

    /// 冰山订单数量
    #[serde(rename = "F")]
    #[serde(default)]
    pub iceberg_qty: Decimal,

    /// 本次事件的具体执行类型 (NEW, CANCELED, REPLACED, REJECTED, TRADE, EXPIRED)
    #[serde(rename = "x")]
    pub execution_type: String,

    /// 订单的当前状态 (NEW, PARTIALLY_FILLED, FILLED, CANCELED, REJECTED, EXPIRED)
    #[serde(rename = "X")]
    pub order_status: String,

    /// 订单被拒绝的原因 (可选，仅在 rejection 时有值)
    #[serde(rename = "r")]
    #[serde(default)]
    pub reject_reason: String,

    /// orderId
    #[serde(rename = "i")]
    pub order_id: u64,

    /// 订单末次成交量
    #[serde(rename = "l")]
    pub last_filled_qty: Decimal,

    /// 订单累计已成交量
    #[serde(rename = "z")]
    pub cum_filled_qty: Decimal,

    /// 订单末次成交价格
    #[serde(rename = "L")]
    pub last_filled_price: Decimal,

    /// 手续费数量
    #[serde(rename = "n")]
    pub commission: String,

    /// 手续费资产类别
    #[serde(rename = "N")]
    #[serde(default)]
    pub commission_asset: String,

    /// 成交时间
    #[serde(rename = "T")]
    pub trade_time: u64,

    /// 成交ID
    #[serde(rename = "t")]
    #[serde(default)]
    pub trade_id: i64,

    /// IGNORE
    #[serde(rename = "I")]
    #[serde(default)]
    pub ignore: i64,

    /// 订单是否在订单簿上?
    #[serde(rename = "w")]
    pub is_working: bool,

    /// 该成交是作为挂单成交吗?
    #[serde(rename = "m")]
    pub is_maker: bool,

    /// 订单创建时间
    #[serde(rename = "O")]
    pub order_create_time: u64,

    /// 订单累计已成交金额
    #[serde(rename = "Z")]
    pub cum_filled_quote_qty: Decimal,

    /// 订单末次成交金额
    #[serde(rename = "Y")]
    pub last_filled_quote_qty: Decimal,

    /// Quote Order Quantity
    #[serde(rename = "Q")]
    #[serde(default)]
    pub quote_order_qty: Decimal,

    /// Working Time; 订单被添加到 order book 的时间
    #[serde(rename = "W")]
    #[serde(default)]
    pub working_time: u64,

    /// SelfTradePreventionMode
    #[serde(rename = "V")]
    #[serde(default)]
    pub stp_mode: String,
}

impl From<MarginOrderDetail> for Order {
    fn from(detail: MarginOrderDetail) -> Self {
        let bn_symbol: BnSymbol = detail.symbol;
        let prefix_mul = bn_symbol.prefix_mul;
        Order {
            exchange: ex_core::Exchange::BinancePm,
            symbol: bn_symbol.into(),
            order_id: detail.order_id.to_string(),
            custom_order_id: if detail.client_order_id.is_empty() {
                None
            } else {
                Some(detail.client_order_id)
            },
            price: Some(prefix_mul.price2ex(detail.price)),
            amount: prefix_mul.qty2base(detail.orig_qty),
            filled_amount: prefix_mul.qty2base(detail.cum_filled_qty),
            typ: match detail.order_type.as_str() {
                "LIMIT" | "LIMIT_MAKER" | "STOP_LOSS_LIMIT" | "TAKE_PROFIT_LIMIT" => {
                    OrderType::Limit
                }
                _ => OrderType::Market,
            },
            time_in_force: match detail.time_in_force.as_str() {
                "GTC" => TimeInForce::GTC,
                "IOC" => TimeInForce::IOC,
                "FOK" => TimeInForce::FOK,
                _ => TimeInForce::GTC,
            },
            side: detail.side.into(),
            state: match detail.order_status.as_str() {
                "NEW" => ex_core::model::OrderState::New,
                "PARTIALLY_FILLED" => ex_core::model::OrderState::PartiallyFilled,
                "FILLED" => ex_core::model::OrderState::Filled,
                "CANCELED" | "REJECTED" => ex_core::model::OrderState::Cancelled,
                "EXPIRED" => ex_core::model::OrderState::Expired,
                _ => ex_core::model::OrderState::Cancelled,
            },
            ..Default::default()
        }
    }
}

/// 查当前挂单请求参数 GET /papi/v1/um/openOrder
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GetOrderRequest<'a> {
    pub symbol: BnSymbol,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_id: Option<OrderId<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orig_client_order_id: Option<&'a str>,
}

/// 查当前挂单响应 GET /papi/v1/um/openOrder
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenOrderResponse {
    pub symbol: BnSymbol,
    pub order_id: u64,
    pub client_order_id: String,
    pub price: Decimal,
    pub avg_price: Decimal,
    pub orig_qty: Decimal,
    pub executed_qty: Decimal,
    #[serde(rename = "cumQuote")]
    pub cum_quote: Decimal,
    pub status: String,
    pub time_in_force: TimeInForce,
    #[serde(rename = "type")]
    pub order_type: BnOrderType,
    pub side: OrderSide,
    #[serde(rename = "positionSide")]
    pub position_side: BnPosSide,
    pub reduce_only: bool,
    pub time: u64,
    pub update_time: u64,
    #[serde(rename = "origType")]
    #[serde(default)]
    pub orig_type: String,
    #[serde(rename = "selfTradePreventionMode")]
    #[serde(default)]
    pub stp_mode: String,
    #[serde(rename = "goodTillDate")]
    #[serde(default)]
    pub good_till_date: u64,
    #[serde(rename = "priceMatch")]
    #[serde(default)]
    pub price_match: String,
}

impl From<OpenOrderResponse> for Order {
    fn from(resp: OpenOrderResponse) -> Self {
        let bn_symbol = resp.symbol;
        let prefix_mul = bn_symbol.prefix_mul;
        Order {
            exchange: ex_core::Exchange::BinancePm,
            symbol: bn_symbol.into(),
            order_id: resp.order_id.to_string(),
            custom_order_id: Some(resp.client_order_id),
            price: Some(prefix_mul.price2ex(resp.price)),
            amount: resp.orig_qty,
            filled_amount: resp.executed_qty,
            typ: match resp.order_type {
                BnOrderType::Limit => OrderType::Limit,
                BnOrderType::Market => OrderType::Market,
            },
            time_in_force: resp.time_in_force,
            side: resp.side.into(),
            position_side: resp.position_side.to_base(resp.orig_qty.is_sign_positive()),
            state: match resp.status.as_str() {
                "NEW" => ex_core::model::OrderState::New,
                "PARTIALLY_FILLED" => ex_core::model::OrderState::PartiallyFilled,
                "FILLED" => ex_core::model::OrderState::Filled,
                "CANCELED" | "REJECTED" => ex_core::model::OrderState::Cancelled,
                "EXPIRED" => ex_core::model::OrderState::Expired,
                _ => ex_core::model::OrderState::Cancelled,
            },
            reduce_only: resp.reduce_only,
            ..Default::default()
        }
    }
}

/// 查询杠杆账户订单响应 GET /papi/v1/margin/order
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarginOrderQueryResp {
    pub client_order_id: String,
    pub order_id: u64,
    pub symbol: BnSymbol,
    pub price: Decimal,
    pub orig_qty: Decimal,
    pub executed_qty: Decimal,
    #[serde(rename = "cummulativeQuoteQty")]
    pub cummulative_quote_qty: Decimal,
    pub status: String,
    #[serde(rename = "type")]
    pub order_type: String,
    pub side: String,
    #[serde(rename = "timeInForce")]
    pub time_in_force: String,
    #[serde(rename = "isWorking")]
    pub is_working: bool,
    #[serde(rename = "icebergQty")]
    #[serde(default)]
    pub iceberg_qty: Decimal,
    #[serde(rename = "stopPrice")]
    #[serde(default)]
    pub stop_price: Decimal,
    pub time: u64,
    pub update_time: u64,
    #[serde(rename = "accountId")]
    #[serde(default)]
    pub account_id: u64,
    #[serde(rename = "selfTradePreventionMode")]
    #[serde(default)]
    pub stp_mode: String,
}

impl From<MarginOrderQueryResp> for Order {
    fn from(resp: MarginOrderQueryResp) -> Self {
        let bn_symbol: BnSymbol = resp.symbol;
        let prefix_mul = bn_symbol.prefix_mul;
        Order {
            exchange: ex_core::Exchange::BinancePm,
            symbol: bn_symbol.into(),
            order_id: resp.order_id.to_string(),
            custom_order_id: Some(resp.client_order_id),
            price: Some(prefix_mul.price2ex(resp.price)),
            amount: resp.orig_qty,
            filled_amount: resp.executed_qty,
            typ: match resp.order_type.as_str() {
                "LIMIT" | "LIMIT_MAKER" => OrderType::Limit,
                _ => OrderType::Market,
            },
            time_in_force: match resp.time_in_force.as_str() {
                "GTC" => TimeInForce::GTC,
                "IOC" => TimeInForce::IOC,
                "FOK" => TimeInForce::FOK,
                _ => TimeInForce::GTC,
            },
            side: match resp.side.as_str() {
                "BUY" => ex_core::Side::Buy,
                "SELL" => ex_core::Side::Sell,
                _ => ex_core::Side::Buy,
            },
            state: match resp.status.as_str() {
                "NEW" => ex_core::model::OrderState::New,
                "PARTIALLY_FILLED" => ex_core::model::OrderState::PartiallyFilled,
                "FILLED" => ex_core::model::OrderState::Filled,
                "CANCELED" | "REJECTED" => ex_core::model::OrderState::Cancelled,
                "EXPIRED" => ex_core::model::OrderState::Expired,
                _ => ex_core::model::OrderState::Cancelled,
            },
            ..Default::default()
        }
    }
}
