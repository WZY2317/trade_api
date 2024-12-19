use crate::GateSwapRest;

use super::{prelude::*, rest::TimeRangeReq};
use common::serde_aux::{de_from_num_or_str, de_from_str};
use once_cell::sync::Lazy;
use rust_decimal::prelude::ToPrimitive;
use rustc_hash::FxHashMap;

#[derive(Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct GateSymbol(pub Symbol);

impl std::fmt::Debug for GateSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::fmt::Display for GateSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl From<Symbol> for GateSymbol {
    fn from(value: Symbol) -> Self {
        Self(value)
    }
}
impl From<GateSymbol> for Symbol {
    fn from(value: GateSymbol) -> Self {
        value.0
    }
}

impl GateSymbol {
    pub fn multiplier(&self) -> Decimal {
        let base = &self.0.base;
        // contracts 中不存在的合约都是已经下线的
        match MULTIPLIER_CACHE.get(base) {
            Some(x) => *x,
            None => {
                // log::warn!("{base} not found in gate contracts, is a offline symbol");
                Decimal::ONE
            }
        }
    }
}

static MULTIPLIER_CACHE: Lazy<FxHashMap<String, Decimal>> = Lazy::new(|| {
    let mut map =
        FxHashMap::with_capacity_and_hasher(512, std::hash::BuildHasherDefault::default());
    for contract in super::GateSwapRest::new(EXCHANGE, ExConfig::default())
        .contracts()
        .unwrap()
    {
        map.insert(contract.name.0.base, contract.quanto_multiplier);
    }
    map
});

/*
rest only fields: {'pending_orders', 'unrealised_pnl', 'adl_ranking', 'close_order', 'update_time', 'maintenance_margin', 'open_time', 'mark_price', 'initial_margin', 'value'}
ws   only fields: {'update_id', 'time_ms', 'time'}
*/
#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct GatePosition {
    pub contract: GateSymbol,
    /// 开仓价格
    entry_price: Decimal,
    pub size: i32,
    // 仓位价值(rest only)
    // pub value: Decimal,
    pub mode: String,
    pub liq_price: Decimal,
    #[serde(default)]
    pub adl_ranking: u8,
    #[serde(default)]
    pub mark_price: Decimal,

    margin: Decimal,
    initial_margin: Option<Decimal>,
    maintenance_margin: Option<Decimal>,
    unrealised_pnl: Option<Decimal>,
    realised_pnl: Decimal,

    pub risk_limit: Decimal,
    pub leverage_max: Decimal,

    /// 0代表全仓，正数代表逐仓
    #[serde(deserialize_with = "de_from_num_or_str")]
    pub leverage: u8,
    /// 全仓杠杆倍率
    pub cross_leverage_limit: Decimal,

    // user_id is string in ws, int in rest
    // user: u32,
    // mark_price: Decimal,
    last_close_pnl: Decimal,
    #[serde(alias = "time")]
    update_time: u64,
    /// rest only field
    open_time: Option<u64>,
}

impl GatePosition {
    #[inline]
    pub fn is_isolated(&self) -> bool {
        self.leverage > 0
    }
    pub fn leverage(&self) -> u8 {
        if self.is_isolated() {
            self.leverage
        } else {
            self.cross_leverage_limit
                .trunc()
                .to_u8()
                .unwrap_or_default()
        }
    }
}

impl From<GatePosition> for Position {
    fn from(v: GatePosition) -> Self {
        let position_side = if v.mode == "single" {
            if v.size > 0 {
                PosSide::Long
            } else {
                PosSide::Short
            }
        } else if v.mode == "dual_short" {
            PosSide::Short
        } else if v.mode == "dual_long" {
            PosSide::Long
        } else {
            unreachable!("{}", v.mode)
        };
        let is_isolated = v.is_isolated();
        let leverage = v.leverage();
        let multiplier = v.contract.multiplier();
        Self {
            exchange: EXCHANGE,
            symbol: v.contract.into(),
            leverage,
            position_amt: Decimal::from(v.size.abs()) * multiplier,
            entry_price: v.entry_price,
            unrealized_profit: v.unrealised_pnl.unwrap_or_default(),
            position_side,
            mark_price: v.mark_price,
            liq_price: Some(v.liq_price),
            adl: v.adl_ranking,
            initial_margin: v.initial_margin.unwrap_or_default(),
            maint_margin: v.maintenance_margin.unwrap_or_default(),
            isolated: is_isolated,
            open_time: v.open_time.and_then(|x| {
                if x == 0 {
                    None
                } else {
                    chrono::DateTime::from_timestamp(x as _, 0).map(|x| x.naive_utc())
                }
            }),
            tp_price: None,
            sl_price: None,
        }
    }
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct GateAccount {
    currency: String,
    pub total: Decimal,
    pub available: Decimal,
    /// 未完全成交订单的保证金
    pub order_margin: Decimal,
    /// 头寸保证金
    pub position_margin: Decimal,
    pub unrealised_pnl: Decimal,
    /// 点卡数额
    point: Decimal,
    // 是否开启统一账户
    // pub enable_credit: bool,
    pub in_dual_mode: bool,
    /// user_id
    pub user: u32,
}

impl From<GateAccount> for Account {
    fn from(v: GateAccount) -> Self {
        debug_assert_eq!(v.total - v.available, v.order_margin + v.position_margin);
        Self {
            exchange: EXCHANGE,
            balance: v.total + v.unrealised_pnl,
            available_balance: v.available,
            frozen_balance: v.order_margin + v.position_margin,
            unrealized_pnl: v.unrealised_pnl,
            max_withdraw: v.available,
            margin_balance: v.total,
            assets: vec![], // TODO 资产必须一个一个查询
        }
    }
}

#[derive(Deserialize, Debug)]
pub(crate) struct GateIncome {
    /**
    dnw: 转入转出
    pnl: 减仓盈亏
    fee: 交易手续费
    refr: 推荐人返佣
    fund: 资金费用
    point_dnw: 点卡转入转出
    point_fee: 点卡交易手续费
    point_refr: 点卡推荐人返佣
    */
    pub r#type: GateIncomeType,
    /// 如果是账户流水是成交信息，则text的格式是ORDI_USDT:372576989001这样交易对:订单ID
    pub text: String,
    pub change: Decimal,
    #[allow(dead_code)]
    pub balance: Decimal,
    #[serde(with = "chrono::serde::ts_seconds")]
    pub time: chrono::DateTime<chrono::Utc>,

    /// rest only
    pub contract: Option<String>,
    /// rest only
    trade_id: Option<String>,
    /// ws only
    currency: Option<String>,
    /// ws only
    time_ms: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum GateIncomeType {
    Dnw,
    Pnl,
    Fee,
    Refr,
    Fund,
    PointDnw,
    /// 点卡 交易手续费
    PointFee,
    PointRefr,
    BonusOffset,
}

impl From<IncomeType> for GateIncomeType {
    fn from(value: IncomeType) -> Self {
        match value {
            IncomeType::RealizedPnl => Self::Pnl,
            IncomeType::Transfer => Self::Dnw,
            IncomeType::Commission => Self::Fee,
            IncomeType::FundingFee => Self::Fund,
            IncomeType::ReferralKickback | IncomeType::CommissionRebate => Self::Refr,
            _ => unreachable!("{value:?}"),
        }
    }
}
impl From<GateIncomeType> for IncomeType {
    fn from(value: GateIncomeType) -> Self {
        match value {
            GateIncomeType::Dnw | GateIncomeType::PointDnw => Self::Transfer,
            GateIncomeType::Pnl => Self::RealizedPnl,
            GateIncomeType::Fee | GateIncomeType::PointFee => Self::Commission,
            GateIncomeType::Refr => Self::ReferralKickback,
            GateIncomeType::Fund => Self::FundingFee,
            GateIncomeType::PointRefr => IncomeType::CommissionRebate,
            _ => Self::Other,
        }
    }
}

impl From<GateIncome> for Income {
    fn from(v: GateIncome) -> Self {
        let symbol = if let Some(ref x) = v.contract {
            if x.len() < 4 {
                log::warn!("gate Income symbol convert fail {v:?}");
                None
            } else {
                Some(x.parse().expect(x))
            }
        } else {
            None
        };
        let asset = if let Some(ccy) = v.currency {
            ccy
        } else if symbol.is_some() {
            USDT.to_string()
        } else {
            v.text.clone()
        };
        Self {
            exchange: EXCHANGE,
            symbol,
            asset,
            income: v.change,
            income_type: v.r#type.into(),
            time: if let Some(time) = v.time_ms {
                chrono::DateTime::from_timestamp_millis(time as _).unwrap()
            } else {
                v.time
            },
            trade_id: v.trade_id,
            info: v.text,
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct GateBookTiker {
    #[serde(rename = "s")]
    pub symbol: GateSymbol,
    #[serde(rename = "b")]
    bid_price: Decimal,
    #[serde(rename = "B")]
    bid_qty: Decimal,
    #[serde(rename = "a")]
    ask_price: Decimal,
    #[serde(rename = "A")]
    ask_qty: Decimal,
    #[serde(rename = "t")]
    pub timestamp_ms: u64,
}
impl From<GateBookTiker> for BookTicker {
    fn from(v: GateBookTiker) -> Self {
        let multiplier = v.symbol.multiplier();
        Self {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            remote_time_ms: v.timestamp_ms,
            local_time_ns: common::time_ns(),
            bid_price: v.bid_price,
            bid_qty: v.bid_qty * multiplier,
            ask_price: v.ask_price,
            ask_qty: v.ask_qty * multiplier,
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct OrderBookWs {
    id: u64,
    contract: GateSymbol,
    #[serde(rename = "t")]
    pub time_ms: u64,
    pub asks: Vec<OrderBookItem>,
    pub bids: Vec<OrderBookItem>,
}
impl From<OrderBookWs> for base::OrderBook {
    fn from(v: OrderBookWs) -> Self {
        let multiplier = v.contract.multiplier();
        Self {
            exchange: EXCHANGE,
            symbol: v.contract.0,
            time_ms: v.time_ms,
            bids: v.bids.into_iter().map(|x| x.convert(multiplier)).collect(),
            asks: v.asks.into_iter().map(|x| x.convert(multiplier)).collect(),
        }
    }
}
#[derive(Serialize)]
pub struct OrderBookReq {
    pub contract: GateSymbol,
    pub with_id: bool,
    pub limit: Option<u32>,
}
#[derive(Deserialize, serde::Serialize)]
pub(crate) struct OrderBookRest {
    pub id: u64,
    pub update: f64,
    pub asks: Vec<OrderBookItem>,
    pub bids: Vec<OrderBookItem>,
}
impl OrderBookRest {
    pub fn convert(self, symbol: GateSymbol) -> base::OrderBook {
        let multiplier = symbol.multiplier();
        base::OrderBook {
            exchange: EXCHANGE,
            symbol: symbol.into(),
            time_ms: (self.update * 1000.0) as _,
            bids: self
                .bids
                .into_iter()
                .map(|x| x.convert(multiplier))
                .collect(),
            asks: self
                .asks
                .into_iter()
                .map(|x| x.convert(multiplier))
                .collect(),
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Default)]
#[cfg_attr(test, derive(PartialEq, Debug))]
pub struct OrderBookItem {
    /// price
    pub(crate) p: Decimal,
    // size
    pub(crate) s: i64,
}
impl OrderBookItem {
    pub fn convert(self, multiplier: Decimal) -> (Decimal, Decimal) {
        (self.p, Decimal::from(self.s) * multiplier)
    }
}

#[derive(Deserialize, serde::Serialize)]
pub struct OrderBookUpdate {
    #[serde(rename = "s")]
    pub symbol: GateSymbol,
    #[serde(rename = "t")]
    time_ms: u64,
    #[serde(rename = "U")]
    pub first_id: u64,
    #[serde(rename = "u")]
    pub last_id: u64,
    pub a: Vec<OrderBookItem>,
    pub b: Vec<OrderBookItem>,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct Contract {
    pub name: GateSymbol,
    pub quanto_multiplier: Decimal,
    /// inverse 反向合约, direct 正向合约
    /// 目前gate查询settle固定传入USDT只返回u本位正向合约所以代码没有过滤
    pub r#type: String,

    order_size_min: u32,
    order_size_max: u32,
    order_price_round: Decimal,
    last_price: Decimal,
    pub mark_price: Decimal,

    pub funding_rate: Decimal,
    /// in second
    pub funding_interval: u32,
    pub funding_next_apply: f64,

    /// 最大价格偏离比例，类似币安 marketTakeBound 字段
    pub order_price_deviate: Decimal,

    // 在没有调用 更新仓位风险限额/更新双仓模式下的风险限额 接口前，仓位的默认最大下单+持仓价值就是 risk_limit_base
    // 通常 risk_limit_base < risk_limit_max < 10倍率杠杆的risk_limit_tiers
    pub risk_limit_base: Decimal,
    // pub risk_limit_step: Decimal,
    pub risk_limit_max: Decimal,
    /// 合约已下线
    pub in_delisting: bool,

    #[serde(deserialize_with = "de_from_str")]
    pub leverage_max: u8,

    // fee should query from wallet api
    // maker_fee_rate: Decimal,
    // taker_fee_rate: Decimal,
    /// max 100 BtcUsdt opening orders
    orders_limit: u32,
}
impl From<Contract> for Market {
    fn from(v: Contract) -> Self {
        let min_amount = Decimal::from(v.order_size_min) * v.quanto_multiplier;
        let max_amount = Decimal::from(v.order_size_max) * v.quanto_multiplier;
        let base = v.name.0.base.clone();
        let quote = v.name.0.quote.to_string();

        Self {
            exchange: Exchange::GateSwap,
            symbol: v.name.into(),
            base_asset: base,
            quote_asset: quote,
            tick_size: v.order_price_round,
            amount_size: v.quanto_multiplier,
            price_precision: v.order_price_round.scale() as u8,
            amount_precision: v.quanto_multiplier.scale() as u8,
            min_qty: min_amount,
            max_qty: max_amount,
            max_notional: v.risk_limit_max,
            ..Default::default()
        }
    }
}

impl From<Contract> for Funding {
    fn from(v: Contract) -> Self {
        let time = chrono::DateTime::from_timestamp_millis((v.funding_next_apply * 1000.0) as _)
            .unwrap()
            .naive_utc();
        Funding {
            exchange: EXCHANGE,
            symbol: v.name.into(),
            funding_rate: v.funding_rate,
            next_funding_at: time,
            funding_interval_hours: (v.funding_interval / 3600) as u8,
            // query in ticker api
            next_funding_predict: None,
        }
    }
}

impl From<Contract> for MaxPosition {
    fn from(value: Contract) -> Self {
        Self {
            max_leverage: value.leverage_max,
            max_sz: MaxSz::Notional(value.risk_limit_base),
        }
    }
}

impl Contract {
    pub fn is_open(&self) -> bool {
        !self.in_delisting
    }
}

#[derive(Deserialize)]
#[allow(dead_code)]
pub struct GateTicker {
    pub contract: GateSymbol,
    high_24h: Decimal,
    low_24h: Decimal,
    last: Decimal,
    /// 成交量(合约张数)
    volume_24h: Decimal,
    volume_24h_base: Decimal,
    volume_24h_quote: Decimal,
    volume_24h_settle: Decimal,
    change_percentage: Decimal,

    mark_price: Decimal,
    /// rest only 字段，ws 无该字段
    #[serde(default)]
    pub highest_bid: Decimal,
    #[serde(default)]
    pub lowest_ask: Decimal,

    pub funding_rate: Decimal,
    /// 下一周期预测资金费率
    funding_rate_indicative: Decimal,
    index_price: Decimal,
    total_size: Decimal,
}
impl From<GateTicker> for Ticker {
    fn from(v: GateTicker) -> Self {
        let price_change =
            (v.last * v.change_percentage / Decimal::ONE_HUNDRED).trunc_with_scale(8);
        Self {
            symbol: v.contract.into(),
            high_price: v.high_24h,
            low_price: v.low_24h,
            open_price: v.last - price_change,
            last_price: v.last,
            volume: v.volume_24h_base,
            quote_volume: v.volume_24h_quote,
            price_change,
            price_change_percent: v.change_percentage,
            ..Default::default()
        }
    }
}
impl From<GateTicker> for MarkPrice {
    fn from(value: GateTicker) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: value.contract.into(),
            time_ms: 0,
            mark_price: value.mark_price,
        }
    }
}
impl GateTicker {
    pub(crate) fn to_book_ticker(self, time_ms: u64) -> BookTicker {
        BookTicker {
            exchange: EXCHANGE,
            symbol: self.contract.into(),
            bid_price: self.highest_bid,
            ask_price: self.lowest_ask,
            remote_time_ms: time_ms,
            local_time_ns: common::time_ns(),
            ..Default::default()
        }
    }
}

impl From<&GateTicker> for FundingWs {
    fn from(value: &GateTicker) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: value.contract.clone().into(),
            funding_rate: value.funding_rate,
        }
    }
}

#[derive(Serialize, Deserialize, Default, Debug, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum GateTimeInForce {
    /// GoodTillCancelled 直到全部成交, 合约市价单不能用 Gtc
    Gtc,
    /// ImmediateOrCancelled 立即成交或者取消，只吃单不挂单，无法立即成交的部分就撤销
    #[default]
    Ioc,
    /// PendingOrCancelled，被动委托，只挂单不吃单
    Poc,
    // 合约市价下单不能用, 市价下单时能够全部撮合成交，否则整个订单将被取消
    Fok,
}
impl From<TimeInForce> for GateTimeInForce {
    fn from(value: TimeInForce) -> Self {
        match value {
            TimeInForce::GTC => Self::Gtc,
            TimeInForce::IOC => Self::Ioc,
            TimeInForce::FOK => Self::Ioc,
            TimeInForce::MakerOnly => Self::Poc,
        }
    }
}
impl From<GateTimeInForce> for TimeInForce {
    fn from(value: GateTimeInForce) -> Self {
        match value {
            GateTimeInForce::Gtc => Self::GTC,
            GateTimeInForce::Ioc => Self::IOC,
            GateTimeInForce::Poc => Self::MakerOnly,
            GateTimeInForce::Fok => Self::FOK,
        }
    }
}

#[derive(Serialize, Debug)]
pub struct GateOrderReq {
    pub contract: GateSymbol,
    /// 单位为多少张合约，目前一张合约等于万分之一个 btc。正数为买入，负数为卖出。平仓委托则设置为0
    pub size: i32,
    pub price: Decimal,
    pub tif: GateTimeInForce,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduce_only: Option<bool>,
    #[serde(rename = "text")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_order_id: Option<String>,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum FinishAs {
    /// rest接口当前委托没有finish_as字段，给一个默认值
    #[default]
    Open,

    #[serde(rename = "_new")]
    New,
    #[serde(rename = "_update")]
    Update,

    Filled,
    Cancelled,
    Liquidated,
    Ioc,
    AutoDeleveraged,
    ReduceOnly,
    PositionClosed,
    ReduceOut,
    Stp,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum OrderStatus {
    Open,
    Finished,
}

/*
rest only fields: {'biz_info', 'stp_id', 'auto_size', 'amend_text', 'reduce_only', 'stp_act', 'close'}
ws only fields:   {'finish_time_ms', 'create_time_ms', 'refr'}
*/
#[derive(Deserialize, Clone, Debug)]
pub struct GateOrder {
    pub contract: GateSymbol,
    /// 单位为多少张合约，目前一张合约等于万分之一个 btc。正数为买入，负数为卖出。平仓委托则设置为0
    pub size: i32,
    pub price: Decimal,
    pub tif: GateTimeInForce,

    #[serde(rename = "text")]
    pub custom_order_id: Option<String>,
    pub id: u64,
    pub left: i32,
    /// 订单完成原因
    #[serde(default)]
    pub finish_as: FinishAs,
    pub status: OrderStatus,
    pub create_time: f64,
    // pub finish_time: f64,
    // ws only
    // #[serde(default)]
    // pub finish_time_ms: u64,
    pub is_liq: bool,
    pub is_close: bool,
    pub is_reduce_only: bool,
    pub fill_price: Decimal,
    // pub user: String,
}
impl GateOrder {
    #[inline]
    fn is_close(&self) -> bool {
        self.is_close || self.is_reduce_only
    }
    #[inline]
    pub fn filled_size(&self) -> i32 {
        self.size - self.left
    }
    #[must_use]
    pub fn order(self) -> Order {
        let v = self;
        let mul = v.contract.multiplier();
        let amount = Decimal::new(v.size.abs().into(), 0) * mul;
        let filled_amount = Decimal::new((v.size - v.left).abs().into(), 0) * mul;
        let (side, pos_side) = if v.size < 0 {
            if v.is_close() {
                (Side::Sell, PosSide::Long)
            } else {
                (Side::Sell, PosSide::Short)
            }
        } else if v.is_close() {
            (Side::Buy, PosSide::Short)
        } else {
            (Side::Buy, PosSide::Long)
        };
        Order {
            exchange: EXCHANGE,
            symbol: v.contract.into(),
            order_id: v.id.to_string(),
            price: v.price,
            avg_price: v.fill_price,
            amount,
            filled_amount,
            side,
            position_side: pos_side,
            // 策略的订单和仓位不要出现 PosSide::BOTH 否则没法计算资金费率
            #[cfg(not)]
            position_side: if in_dual_mode {
                pos_side
            } else {
                PosSide::Both
            },
            time_in_force: v.tif.into(),
            state: if v.status == OrderStatus::Open {
                if v.left == v.size {
                    OrderState::New
                } else {
                    OrderState::PartiallyFilled
                }
            } else {
                match v.finish_as {
                    FinishAs::Cancelled => OrderState::Cancelled,
                    FinishAs::Ioc => {
                        if v.left != 0 {
                            OrderState::Expired
                        } else {
                            OrderState::Filled
                        }
                    }
                    _ => {
                        debug_assert!(v.left != v.size);
                        if v.left != 0 {
                            log::warn!(
                                "order {} is finish but left!=0, finish_as={:?}",
                                v.id,
                                v.finish_as
                            );
                            OrderState::Cancelled
                        } else {
                            OrderState::Filled
                        }
                    }
                }
            },
            custom_order_id: v.custom_order_id,
            cum_filled_amount: Decimal::from(v.size - v.left) * mul,
            typ: if v.price.is_zero() {
                OrderType::Market
            } else {
                OrderType::Limit
            },
            fee_ccy: USDT.to_string(),
            // user_id: v.user,
            reduce_only: v.is_reduce_only,
            ..Default::default()
        }
    }
    #[must_use]
    pub fn executions(self, cur_fill_price: Decimal, cur_fill_size: i32) -> Vec<Execution> {
        let finish_as = self.finish_as.clone();
        let left = self.left;
        let mul = self.contract.multiplier();
        let is_liq = self.is_liq;
        let order = self.order();
        let mut e = Execution {
            exchange: EXCHANGE,
            symbol: order.symbol,
            // last_price: cur_fill_price,
            // last_amount: Decimal::from(cur_fill_size.abs()) * mul,
            average_price: order.avg_price,
            order_id: order.order_id,
            custom_order_id: order.custom_order_id.unwrap_or_default(),
            filled_amount: order.filled_amount,
            execution_type: ExecutionType::New,
            local_time_ms: common::time_ms(),
            // side: order.side,
            ..Default::default()
        };
        let mut executions = Vec::with_capacity(2);
        if cur_fill_size != 0 {
            let mut e = e.clone();
            if is_liq || matches!(finish_as, FinishAs::AutoDeleveraged | FinishAs::Liquidated) {
                e.execution_type = ExecutionType::Calculated;
            } else {
                e.execution_type = ExecutionType::Trade;
            }
            e.last_price = cur_fill_price;
            e.last_amount = Decimal::from(cur_fill_size.abs()) * mul;
            executions.push(e);
        }
        match finish_as {
            FinishAs::New | FinishAs::Open => {
                executions.push(e);
            }
            FinishAs::Update => {}
            FinishAs::Cancelled => {
                e.execution_type = ExecutionType::Canceled;
                // e.last_price = cur_fill_price;
                // e.last_amount = Decimal::from(cur_fill_size.abs()) * mul;
                executions.push(e);
            }
            FinishAs::Ioc => {
                if left != 0 {
                    e.execution_type = ExecutionType::Expired;
                    // e.last_price = cur_fill_price;
                    // e.last_amount = Decimal::from(cur_fill_size.abs()) * mul;
                    executions.push(e);
                }
            }
            _ => {}
        }
        executions
    }
}

/*
例子
开空: size=-4, reduce_only=false
平空: size=6 , reduce_only=true
开多: {"contract":"ETH_USDT","price":0,"size":"6","reduce_only":false}:
平多: {"contract":"ETH_USDT","price":0,"size":"-9","reduce_only":true}:

market order without IOC or FOK
*/
impl GateOrderReq {
    pub(crate) fn new(v: &Order, is_dual_side: bool) -> Result<Self, common::Error> {
        debug_assert!(v.amount > Decimal::ZERO, "Order.amount should > 0");

        let symbol = GateSymbol::from(v.symbol.clone());
        let mul = symbol.multiplier();
        let size = if v.position_side == PosSide::Short || (!is_dual_side && v.side == Side::Sell) {
            v.amount / mul * Decimal::NEGATIVE_ONE
        } else {
            v.amount / mul
        };

        if !size.is_integer() {
            return Err(Error::reason(
                common::err!("amount must be multiple of contract size {mul}"),
                common::error::ErrReason::BadPrecision,
            ));
        }

        let mut self_ = Self {
            contract: symbol,
            size: size.try_into().unwrap(),
            price: if v.typ == OrderType::Market {
                Decimal::ZERO
            } else {
                v.price
            },
            custom_order_id: v.custom_order_id.clone(),
            tif: v.time_in_force.into(),
            reduce_only: None,
        };
        // debug_assert!(
        //     (v.typ == OrderType::Limit && !v.price.is_zero())
        //         || (v.typ == OrderType::Market && v.price.is_zero())
        // );

        if v.reduce_only {
            self_.reduce_only = Some(true);
            // 平空仓要传正的张数，平多要传负的张数
            if (v.side == Side::Buy && self_.size < 0) || (v.side == Side::Sell && self_.size > 0) {
                self_.size *= -1;
            }
        }

        Ok(self_)
    }
}

#[derive(Serialize)]
pub struct AmendOrderReq {
    pub price: Option<Decimal>,
    pub size: Option<i32>,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct CloseOrderHistory {
    pub contract: GateSymbol,
    side: String,
    #[serde(default)]
    long_price: Decimal,
    #[serde(default)]
    short_price: Decimal,
    #[serde(default)]
    #[serde(deserialize_with = "de_from_str")]
    accum_size: i32,
    /// 包含开仓和平仓手续费
    pnl: Decimal,
    #[serde(with = "chrono::serde::ts_seconds")]
    pub time: chrono::DateTime<chrono::Utc>,
}

#[derive(Serialize)]
pub(crate) struct UserTradeReq {
    pub contract: Option<GateSymbol>,
    pub order: Option<String>,
    pub offset: u32,
    #[serde(flatten)]
    pub time_range: TimeRangeReq,
    pub r#type: Option<GateIncomeType>,
}
/*
2023-11-06 07:01:47.660  INFO gate: 212: futures.usertrades [{"amend_text":"-","biz_info":"-","contract":"BTC_USDT","create_time":1699254107,"create_time_ms":1699254107645,"fee":0.1593607176,"id":"236795131","order_id":"358927733787","point_fee":0,"price":"34855.8","role":"taker","size":127,"text":"api"}]
2023-11-06 07:01:47.660  INFO gate: 212: futures.usertrades [{"amend_text":"-","biz_info":"-","contract":"BTC_USDT","create_time":1699254107,"create_time_ms":1699254107645,"fee":0.3174666264,"id":"236795132","order_id":"358927733787","point_fee":0,"price":"34855.8","role":"taker","size":253,"text":"api"}]
2023-11-06 07:01:47.670  INFO gate: 215: futures.orders [{"amend_text":"-","biz_info":"-","contract":"BTC_USDT","create_time":1699254107,"create_time_ms":1699254107645,"fill_price":34855.8,"finish_as":"filled","finish_time":1699254107,"finish_time_ms":1699254107645,"iceberg":0,"id":358927733787,"is_close":false,"is_liq":false,"is_reduce_only":false,"left":0,"mkfr":0.0001,"price":0,"refr":0,"refu":0,"size":380,"status":"finished","stop_loss_price":"","stop_profit_price":"","stp_act":"-","stp_id":"0","text":"api","tif":"ioc","tkfr":0.00036,"user":"14137951"}]
*/
/// 用户私有成交
#[derive(Deserialize, PartialEq, Debug)]
pub(crate) struct UserTrade {
    contract: GateSymbol,
    #[serde(alias = "id")]
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    trade_id: u64,
    #[serde(deserialize_with = "de_from_str")]
    pub order_id: u64,
    pub price: Decimal,
    pub size: i32,
    fee: Decimal,
    // taker maker
    role: String,
    create_time: f64,
    #[serde(default)]
    create_time_ms: u64,
    #[serde(rename = "text")]
    custom_order_id: String,
}
impl UserTrade {
    #[must_use]
    fn time_ms(&self) -> u64 {
        if self.create_time_ms != 0 {
            self.create_time_ms
        } else {
            (self.create_time * 1000.0) as u64
        }
    }
    #[must_use]
    #[cfg(not)]
    pub fn execution(self, filled_size: i32, in_dual_mode: bool) -> Execution {
        let v = self;
        let multiplier = v.contract.multiplier();
        Execution {
            time_ms: v.time_ms(),
            local_time_ms: common::time_ms(),
            exchange: EXCHANGE,
            symbol: v.contract.into(),
            last_price: v.price,
            last_amount: Decimal::from(v.size.abs()) * multiplier,
            filled_amount: Decimal::from((v.size + filled_size).abs()) * multiplier,
            order_id: v.order_id.to_string(),
            custom_order_id: v.custom_order_id,
            average_price: v.price,
            execution_type: ExecutionType::Trade,
            position_side: if in_dual_mode {
                // if is_close need invert
                if v.size < 0 {
                    PosSide::Short
                } else {
                    PosSide::Long
                }
            } else {
                PosSide::Both
            },
            side: None,
        }
    }
}

impl From<UserTrade> for Trade {
    fn from(v: UserTrade) -> Self {
        let time_ms = v.time_ms();
        let mul = v.contract.multiplier();
        Self {
            exchange: EXCHANGE,
            symbol: v.contract.0,
            price: v.price,
            amount: Decimal::from(v.size) * mul,
            id: v.trade_id,
            time_ms,
            is_buyer_maker: if v.size > 0 {
                v.role == "maker"
            } else {
                v.role == "taker"
            },
            count: 1,
        }
    }
}

/// 公共成交推送
#[derive(Deserialize)]
pub struct TradeWs {
    id: u64,
    create_time_ms: u64,
    contract: GateSymbol,
    price: Decimal,
    /// size正数表示(maker)买家，负数表示卖家
    size: i32,
}

impl From<TradeWs> for Trade {
    fn from(v: TradeWs) -> Self {
        let mul = v.contract.multiplier();
        Self {
            exchange: EXCHANGE,
            id: v.id,
            time_ms: v.create_time_ms,
            symbol: v.contract.into(),
            price: v.price,
            amount: Decimal::from(v.size.abs()) * mul,
            is_buyer_maker: v.size > 0,
            count: 1,
        }
    }
}

#[derive(Deserialize)]
pub struct GateKline {
    pub t: u64,
    o: Decimal,
    c: Decimal,
    h: Decimal,
    l: Decimal,
    pub v: u32,
    /// turnover
    sum: Decimal,
}
impl GateKline {
    #[must_use]
    pub fn convert(self, mul: Decimal, interval: u64) -> Kline {
        let v = self;
        Kline {
            start_ms: v.t * 1000,
            end_ms: (v.t + interval) * 1000,
            high: v.h,
            low: v.l,
            open: v.o,
            close: v.c,
            volume: Decimal::from(v.v) * mul,
            turnover: v.sum,
            trades: None,
            buyer_taker_volume: None,
            buyer_taker_turnover: None,
            is_finish: None,
        }
    }
}

#[derive(Deserialize)]
pub struct ServerTime {
    pub server_time: u64,
}

#[derive(Serialize, Debug)]
pub struct WithDrawParams {
    pub amount: Decimal,
    pub currency: String,
    pub address: String,
    pub chain: GateChain,
    pub memo: Option<String>,
}

impl From<Withdraw> for WithDrawParams {
    fn from(value: Withdraw) -> Self {
        Self {
            amount: value.amount,
            currency: value.coin,
            address: value.address,
            chain: value.network.into(),
            memo: value.address_tag,
        }
    }
}

/// gate USDT's ETH,BSC,AVAX_C is same address
/// TODO current only support all USDT network, not consider other chain
#[allow(clippy::upper_case_acronyms)]
#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub enum GateChain {
    TRX,
    #[allow(non_camel_case_types)]
    AVAX_C,
    ETH,
    BSC,
    SOL,
    MATIC,
    NEAR,
    EOS,
    GTEVM,
    KAVAEVM,
    XTZ,
    ALGO,
    ARBEVM,
    OPETH,
    DOTSM,
    OKT,
}
impl From<Chain> for GateChain {
    fn from(value: Chain) -> Self {
        match value {
            Chain::TRX => Self::TRX,
            Chain::AVAX => Self::AVAX_C,
            Chain::ETH => Self::ETH,
            Chain::BSC => Self::BSC,
            Chain::SOL => Self::SOL,
        }
    }
}
impl Into<Chain> for GateChain {
    fn into(self) -> Chain {
        match self {
            Self::TRX => Chain::TRX,
            Self::AVAX_C => Chain::AVAX,
            Self::ETH => Chain::ETH,
            Self::BSC => Chain::BSC,
            Self::SOL => Chain::SOL,
            _ => unimplemented!("{self:?}"),
        }
    }
}

#[allow(dead_code)]
#[derive(Deserialize)]
pub struct AccountDetail {
    ip_whitelist: Vec<String>,
    /// 交易对白名单
    currency_pairs: Vec<GateSymbol>,
    pub user_id: u32,
    /// 用户vip等级
    pub tier: u8,
    pub key: AccountDetailKey,
}

#[derive(Deserialize)]
pub struct AccountDetailKey {
    /// 1 - 经典模式 2 - 统一账户unified
    pub mode: u8,
}

#[derive(Deserialize)]
pub struct SpotCcy {
    pub currency: String,
    pub available: Decimal,
    pub locked: Decimal,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum TransferAccount {
    Spot,
    Futures,
}

impl From<AccountSymbol> for TransferAccount {
    fn from(value: AccountSymbol) -> Self {
        match value {
            AccountSymbol::Spot => Self::Spot,
            AccountSymbol::UsdtFuture => Self::Futures,
            AccountSymbol::CoinFuture => todo!(),
            AccountSymbol::Margin => todo!(),
            AccountSymbol::IsolatedMargin => todo!(),
        }
    }
}

#[derive(Serialize)]
pub struct TransferParams {
    from: TransferAccount,
    to: TransferAccount,
    currency: String,
    amount: Decimal,
    /// 合约结算币种。 转入转出合约账户时必填
    settle: Option<String>,
    /// 杠杆交易对。转入或转出杠杆账户时必填
    currency_pair: Option<GateSymbol>,
}

impl From<Transfer> for TransferParams {
    fn from(v: Transfer) -> Self {
        let mut settle = None;
        if matches!(
            v.from,
            AccountSymbol::UsdtFuture | AccountSymbol::CoinFuture
        ) || matches!(v.to, AccountSymbol::UsdtFuture | AccountSymbol::CoinFuture)
        {
            settle = Some(v.asset.to_ascii_lowercase());
        }

        Self {
            from: v.from.into(),
            to: v.to.into(),
            currency: v.asset,
            amount: v.amount,
            settle,
            currency_pair: None,
        }
    }
}

#[derive(Serialize)]
pub struct SubTransferParams {
    direction: &'static str,
    sub_account: String,
    sub_account_type: TransferAccount,
    currency: String,
    amount: Decimal,
}

impl From<SubTransfer> for SubTransferParams {
    fn from(v: SubTransfer) -> Self {
        match (v.from_account, v.to_account) {
            (None, Some(sub_account_id)) => Self {
                direction: "to",
                sub_account: sub_account_id,
                sub_account_type: v.to_account_type.into(),
                currency: v.asset,
                amount: v.amount,
            },
            (Some(sub_account_id), None) => Self {
                direction: "from",
                sub_account: sub_account_id,
                sub_account_type: v.from_account_type.into(),
                currency: v.asset,
                amount: v.amount,
            },
            _ => panic!("from_account/to_account invalid"),
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct DepositAddress {
    pub multichain_addresses: Vec<MultiChainAddressItem>,
}

#[derive(Deserialize, Debug)]
pub struct MultiChainAddressItem {
    pub chain: GateChain,
    pub address: String,
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
pub struct PosTier {
    tier: u8,
    pub risk_limit: Decimal,
    initial_rate: Decimal,
    maintenance_rate: Decimal,
    pub leverage_max: Decimal,
}

#[derive(Debug, Deserialize, Clone)]
pub struct GateLiqOrder {
    pub time: i64,
    pub contract: GateSymbol,
    pub order_id: u64,

    /// 仓位大小
    pub size: Decimal,

    pub leverage: Decimal,
    pub margin: Decimal,

    /// 开仓价
    pub entry_price: Decimal,
    /// 标记价格
    pub mark_price: Decimal,

    /// 平均吃单成交价
    pub fill_price: Decimal,

    /// 强平价格
    pub liq_price: Decimal,

    pub left: i64,
}

#[derive(Debug, Deserialize, Clone)]
pub struct GateAdlOrder {
    pub time: i32,
    pub contract: GateSymbol,
    pub order_id: u64,
    pub entry_price: Decimal,
    pub fill_price: Decimal,
    pub position_size: Decimal,
    pub trade_size: Decimal,
}

#[derive(Debug, Deserialize, Clone)]
pub struct AccountInfo {
    balances: FxHashMap<String, UnifiedBalance>,
    total: Decimal,
    total_margin_balance: Decimal,
    total_available_margin: Decimal,
    unified_account_total: Decimal,
}

#[derive(Debug, Deserialize, Clone)]
pub struct UnifiedBalance {
    available: Decimal,
    equity: Decimal,
    total_freeze: Decimal,
}

impl AccountInfo {
    pub fn to_account(self) -> Account {
        Account {
            exchange: EXCHANGE,
            balance: self.unified_account_total,
            available_balance: self.total_available_margin,
            frozen_balance: self.total - self.total_available_margin,
            unrealized_pnl: Decimal::ZERO,
            max_withdraw: self.total_available_margin,
            margin_balance: self.total_margin_balance,

            assets: self
                .balances
                .into_iter()
                .map(|(k, v)| Asset {
                    asset: k,
                    balance: v.equity,
                    available_balance: v.available,
                    frozen_balance: v.total_freeze,
                    unrealized_pnl: Decimal::ZERO,
                })
                .collect(),
        }
    }
}

#[derive(Default)]
pub struct LocalOrderBook {
    pub order_book: OrderBook,
    pub order_book_is_initialized: bool,
    pub is_initialized: bool,
    pub last_update_id: u64,
}

impl LocalOrderBook {
    pub fn update(&mut self, update: OrderBookUpdate) -> Result<Option<OrderBook>, Error> {
        if !self.order_book_is_initialized {
            let depth = GateSwapRest::new(Exchange::GateSwap, ExConfig::default())
                .order_book(update.symbol.clone().0, Some(50))?;
            self.last_update_id = depth.id;
            self.order_book = depth.convert(update.symbol.clone());
            self.order_book_is_initialized = true;
        }
        if !self.is_initialized {
            if update.last_id <= self.last_update_id {
                return Ok(None);
            } else {
                self.is_initialized = true;
            }
        }
        self.order_book_update(update)
    }

    fn order_book_update(&mut self, update: OrderBookUpdate) -> Result<Option<OrderBook>, Error> {
        let first_id = update.first_id;
        if self.last_update_id != 0 && first_id > self.last_update_id + 1 {
            self.is_initialized = false;
            self.order_book_is_initialized = false;
            return Ok(None);
        }
        self.last_update_id = update.last_id;
        let multiplier = update.symbol.multiplier();

        let asks = update
            .a
            .into_iter()
            .map(|x| x.convert(multiplier))
            .collect();
        let bids = update
            .b
            .into_iter()
            .map(|x| x.convert(multiplier))
            .collect();
        self.order_book.update(asks, bids);

        Ok(Some(self.order_book.clone()))
    }
}

#[derive(Deserialize, Debug)]
pub struct GateWithdrawRsp {
    pub id: String,
}

#[derive(Deserialize, Debug)]
pub struct GtDepositWithdrawItem {
    pub id: String,
    pub txid: String,
    pub currency: String,
    pub address: String,
    pub amount: Decimal,
    pub fee: Option<Decimal>,
    pub chain: GateChain,
    /// DONE, CANCEL, FAIL/INVALID
    pub status: String,
    /// second
    #[serde(deserialize_with = "de_from_str")]
    pub timestamp: u64,
}
#[allow(deprecated)]
impl From<GtDepositWithdrawItem> for DepositWithdrawRecord {
    fn from(v: GtDepositWithdrawItem) -> Self {
        let mut from_address = String::new();
        let mut to_address = String::new();
        if v.fee.is_some() {
            to_address = v.address;
        } else {
            from_address = v.address;
        }
        let now = chrono::NaiveDateTime::from_timestamp(v.timestamp as _, 0);
        Self {
            coin: v.currency,
            chain: v.chain.into(),
            id: v.id,
            tx_id: v.txid,
            amount: v.amount,
            fee: v.fee,
            from_address,
            to_address,
            status: match v.status.as_str() {
                "DONE" => DepositWithdrawStatus::Success,
                "CANCEL" => DepositWithdrawStatus::Cancel,
                "FAIL" | "INVALID" => DepositWithdrawStatus::Fail,
                _ => DepositWithdrawStatus::Pending,
            },
            create_time: now,
            is_local: false,
        }
    }
}
