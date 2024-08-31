use super::prelude::*;
use super::utils::de_enum_from_lower_to_upper;
use base::TriggerPrice;
use common::serde_aux::de_from_str;
use ex_core::*;
use rustc_hash::FxHashMap;
use serde_repr::{Deserialize_repr, Serialize_repr};

#[derive(Clone, PartialEq, Default, Eq, Hash)]
pub struct CeSymbol(pub Symbol);

impl From<Symbol> for CeSymbol {
    fn from(value: base::Symbol) -> Self {
        Self(value)
    }
}
impl From<CeSymbol> for Symbol {
    fn from(value: CeSymbol) -> Self {
        value.0
    }
}
impl std::fmt::Display for CeSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.0.base, self.0.quote)
    }
}
impl std::fmt::Debug for CeSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::str::FromStr for CeSymbol {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(serde_plain::from_str(s)?)
    }
}

impl Serialize for CeSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for CeSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        let len = symbol.len();
        // TODO 支持币本位合约 BTCUSD
        let mid = len - base::QUOTE_LEN;
        let (base, quote) =
            unsafe { (symbol.get_unchecked(0..mid), symbol.get_unchecked(mid..len)) };
        // TODO 标记价格交易对 SOLUSDT_SIGNPRICE 会转成 SOLUSDT_SIGNP USDT
        let quote = serde_plain::from_str(quote).unwrap_or(QuoteCcy::Other);
        Ok(Self(Symbol {
            base: base.to_string(),
            quote,
        }))
    }
}
#[derive(Serialize, Deserialize, Debug, Copy, Clone)]
#[serde(rename_all = "UPPERCASE")]
pub enum MarketType {
    Spot,
    Margin,
    Futures,
}

impl Into<String> for MarketType {
    fn into(self) -> String {
        format!("{:?}", self).to_uppercase()
    }
}

#[derive(Deserialize, Debug)]
pub struct CeAsset {
    // balance_total=available+frozen
    // pub balance_total: Decimal,
    pub available: Decimal,
    pub frozen: Decimal,
    pub margin: Decimal,
    pub profit_unreal: Decimal,
    pub transfer: Decimal,
}

#[derive(Deserialize, Debug)]
pub struct AccountResp(FxHashMap<String, CeAsset>);
impl Into<Account> for AccountResp {
    fn into(self) -> Account {
        let mut asserts = self.0;
        let mut account = Account {
            exchange: EXCHANGE,
            ..Default::default()
        };
        if let Some(usdt) = asserts.remove(USDT) {
            account.balance = usdt.available + usdt.frozen + usdt.margin + usdt.profit_unreal;
            // 从coinex的文章看(https://www.coinex.com/zh-hans/blog/1101-how-exchanges-calculate-the-margin-rate)，
            // 未实现盈亏可以用作仓位保证金
            account.margin_balance =
                usdt.available + usdt.frozen + usdt.margin + usdt.profit_unreal;
            account.available_balance = usdt.available;
            account.frozen_balance = usdt.frozen;
            account.unrealized_pnl = usdt.profit_unreal;
            account.max_withdraw = usdt.transfer;
        }
        account.assets = asserts
            .into_iter()
            .map(|(k, v)| Asset {
                asset: k,
                balance: v.available + v.frozen + v.margin + v.profit_unreal,
                available_balance: v.available,
                frozen_balance: v.frozen,
                unrealized_pnl: v.profit_unreal,
            })
            .collect();
        account
    }
}

#[derive(Deserialize, Debug)]
pub struct CeAssetV2 {
    /// 币种名称
    pub ccy: QuoteCcy,

    /// 可用余额
    pub available: Decimal,

    /// 冻结余额。不可使用的资产余额，包括委托冻结和其它冻结
    pub frozen: Decimal,

    /// 仓位保证金。被当前仓位使用并锁定的保证金。
    #[serde(default)]
    pub margin: Decimal,

    /// 未实现收益。未平仓合约的当前盈亏，通过标记价格或最新成交价估算得出
    #[serde(default)]
    pub unrealized_pnl: Decimal,

    /// 可转余额。
    /// 可转余额=可用余额-待结算余额
    #[serde(default)]
    pub transferrable: Decimal,
}

#[derive(Deserialize)]
#[allow(dead_code)]
pub struct CoinexMarket {
    pub name: CeSymbol,
    /// 2: 反向合约(币本位)
    pub r#type: u8,
    pub leverages: Vec<String>,
    /// base
    pub stock: String,
    /// quote
    pub money: String,
    pub fee_prec: u8,
    pub stock_prec: u8,
    pub money_prec: u8,
    pub amount_prec: u8,
    pub amount_min: Decimal,
    pub tick_size: Decimal,
    /// 目前coinex所有交易对合约乘数都是 1
    pub multiplier: Decimal,
    pub available: bool,
    pub funding: MarketFunding,
}

impl CoinexMarket {
    pub fn is_open(&self) -> bool {
        self.available && self.r#type == 1 && self.money == USDT
    }
}

#[derive(Deserialize)]
#[allow(dead_code)]
pub struct MarketFunding {
    /// 資金費率收取周期秒數
    pub interval: u32,
    min: Decimal,
    max: Decimal,
}

impl From<CoinexMarket> for Market {
    fn from(v: CoinexMarket) -> Self {
        Self {
            exchange: Exchange::CoinexSwap,
            symbol: v.name.into(),
            base_asset: v.stock,
            quote_asset: v.money,
            tick_size: v.tick_size,
            amount_size: Decimal::ONE / v.amount_min,
            price_precision: v.money_prec,
            amount_precision: v.amount_prec,
            min_qty: v.amount_min,
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
pub struct TickerAllRsp {
    pub date: u64,
    pub ticker: FxHashMap<CeSymbol, CeTicker>,
}

impl TickerAllRsp {
    pub fn tickers(self) -> impl IntoIterator<Item = (Symbol, CeTicker, u64)> {
        let time_ms = self.date;
        self.ticker
            .into_iter()
            // skip LUNCUSDT_INDEXPRICE LUNCUSDT_SIGNPRICE
            .filter(|x| x.0 .0.quote.is_usdt())
            .map(move |x| (x.0.into(), x.1, time_ms))
    }
}

#[derive(Deserialize)]
pub struct TickerRsp {
    pub ticker: CeTicker,
    pub date: u64,
}

/*
rest only: buy_amount vol sell_amount buy sell
 ws  only: volume close deal
*/
#[derive(Deserialize)]
pub struct CeTicker {
    // TODO api v2 必有 market 字段 v1 没有
    pub market: Option<CeSymbol>,

    pub low: Decimal,
    pub open: Decimal,
    pub high: Decimal,
    pub last: Decimal,
    /// 周期，固定为86400，表示该数据是一天的值
    pub period: Decimal,
    /// 下次收取資金費率剩餘時間, api v1 單位：分鐘
    /// latest_funding_time api v2 单位为 unix timestamp
    #[serde(alias = "latest_funding_time")]
    pub funding_time: u32,
    // open interest
    // pub position_amount: Decimal,
    // pub funding_rate_last: Decimal,
    #[serde(alias = "latest_funding_rate")]
    pub funding_rate_next: Decimal,
    #[serde(alias = "next_funding_rate")]
    pub funding_rate_predict: Decimal,
    // 標記價
    #[serde(alias = "sign_price")]
    #[serde(default)]
    pub mark_price: Decimal,
    #[serde(default)]
    pub index_price: Decimal,

    // pub sell_total: Decimal,
    // 最近1000筆成交中的買單數量
    // pub buy_total: Decimal,

    /* rest Ticker only fields */
    #[serde(default)]
    pub vol: Decimal,
    /// 買一價
    #[serde(default)]
    pub buy: Decimal,
    #[serde(default)]
    pub buy_amount: Decimal,
    #[serde(default)]
    pub sell: Decimal,
    #[serde(default)]
    pub sell_amount: Decimal,
}

impl CeTicker {
    pub fn cvt2funding(&self, interval: u8, symbol: Symbol, time_ms: u64) -> Funding {
        let time = time_ms + self.funding_time as u64 * 60 * 1000;
        let time = chrono::DateTime::from_timestamp_millis(time as _)
            .unwrap()
            .naive_utc();
        // round/ceil hour
        Funding {
            exchange: EXCHANGE,
            symbol,
            funding_rate: self.funding_rate_next,
            funding_interval_hours: interval,
            next_funding_predict: Some(self.funding_rate_predict),
            next_funding_at: time,
        }
    }
    pub fn to_funding_ws(&self, symbol: Symbol) -> FundingWs {
        FundingWs {
            exchange: EXCHANGE,
            symbol,
            funding_rate: self.funding_rate_next,
        }
    }
    pub fn to_mark_price_ws(&self, symbol: Symbol) -> MarkPrice {
        MarkPrice {
            exchange: EXCHANGE,
            symbol,
            time_ms: 0,
            mark_price: self.mark_price,
        }
    }
    pub fn cvt2ticker(self, symbol: Symbol, time_ms: u64) -> Ticker {
        let t = self;
        let price_change = t.last - t.open;
        Ticker {
            symbol,
            end_time: time_ms,
            high_price: t.high,
            low_price: t.low,
            open_price: t.open,
            last_price: t.last,
            volume: t.vol,
            quote_volume: t.vol * t.last,
            price_change,
            price_change_percent: if t.open.is_zero() {
                Decimal::ZERO
            } else {
                (price_change / t.open * Decimal::ONE_HUNDRED).trunc_with_scale(4)
            },
        }
    }
    pub fn cvt2book_ticker(self, symbol: Symbol, time_ms: u64) -> BookTicker {
        let t = self;
        BookTicker {
            exchange: EXCHANGE,
            symbol,
            remote_time_ms: time_ms,
            local_time_ns: common::time_ns(),
            bid_price: t.buy,
            bid_qty: t.buy_amount,
            ask_price: t.sell,
            ask_qty: t.sell_amount,
        }
    }
}

#[derive(Serialize)]
pub struct MarketReq {
    pub market: CeSymbol,
}

impl MarketReq {
    pub fn new(symbol: Symbol) -> Self {
        Self {
            market: symbol.into(),
        }
    }
}

#[derive(Deserialize)]
pub struct CeWsBbo {
    market: CeSymbol,
    /// ms
    pub updated_at: u64,
    best_bid_price: Decimal,
    best_bid_size: Decimal,
    best_ask_price: Decimal,
    best_ask_size: Decimal,
}

impl From<CeWsBbo> for BookTicker {
    fn from(value: CeWsBbo) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: value.market.into(),
            remote_time_ms: value.updated_at,
            local_time_ns: common::time_ns(),
            bid_price: value.best_bid_price,
            bid_qty: value.best_bid_size.normalize(),
            ask_price: value.best_ask_price,
            ask_qty: value.best_ask_size.normalize(),
        }
    }
}

/// 列表类信息分页查询响应
#[derive(Deserialize, Debug)]
pub struct Records<T> {
    pub records: Vec<T>,
    #[serde(default)]
    pub total: u32,
    pub offset: u32,
    pub limit: u32,
}

/// 列表类信息分页查询请求
#[derive(Serialize, Clone)]
pub struct PageParams {
    /// 空字符串查詢所有市場
    pub market: String,
    pub side: CeSide,
    pub offset: u32,
    pub limit: u32,
    /// second
    pub start_time: Option<u64>,
    pub end_time: Option<u64>,
}

impl Default for PageParams {
    fn default() -> Self {
        Self {
            market: String::default(),
            side: CeSide::All,
            offset: 0,
            limit: 10,
            start_time: None,
            end_time: None,
        }
    }
}

#[derive(Serialize_repr, Deserialize_repr, PartialEq, Clone, Default, Debug)]
#[repr(u8)]
pub enum CeSide {
    All = 0,
    #[default]
    Sell = 1,
    Buy = 2,
}
impl From<Side> for CeSide {
    fn from(value: Side) -> Self {
        match value {
            Side::Buy => Self::Buy,
            Side::Sell => Self::Sell,
        }
    }
}
impl From<CeSide> for Side {
    fn from(value: CeSide) -> Self {
        match value {
            CeSide::All => unreachable!("CeSide::All"),
            CeSide::Sell => Side::Sell,
            CeSide::Buy => Side::Buy,
        }
    }
}

#[derive(Serialize_repr, Deserialize_repr, PartialEq, Default, Clone, Debug)]
#[repr(u8)]
pub enum CeOrderType {
    #[default]
    Limit = 1,
    Market = 2,
}
impl From<OrderType> for CeOrderType {
    fn from(value: OrderType) -> Self {
        match value {
            OrderType::Limit => Self::Limit,
            OrderType::Market => Self::Market,
        }
    }
}
impl From<CeOrderType> for OrderType {
    fn from(value: CeOrderType) -> Self {
        match value {
            CeOrderType::Limit => Self::Limit,
            CeOrderType::Market => Self::Market,
        }
    }
}

// 网页上taker市价单effect_type=0
#[derive(Serialize_repr, Deserialize_repr, PartialEq, Clone, Default, Debug)]
#[repr(u8)]
pub enum CeTif {
    None = 0,
    #[default]
    Gtc = 1,
    Ioc = 2,
    Fok = 3,
}
impl From<TimeInForce> for CeTif {
    fn from(value: TimeInForce) -> Self {
        match value {
            TimeInForce::GTC | TimeInForce::MakerOnly => Self::Gtc,
            TimeInForce::IOC => Self::Ioc,
            TimeInForce::FOK => Self::Fok,
        }
    }
}
impl From<CeTif> for TimeInForce {
    fn from(value: CeTif) -> Self {
        match value {
            CeTif::Gtc => Self::GTC,
            CeTif::Ioc | CeTif::None => Self::IOC,
            CeTif::Fok => Self::FOK,
        }
    }
}

#[derive(Serialize_repr, Deserialize_repr, PartialEq, Default, Clone, Debug)]
#[repr(u8)]
pub enum PosType {
    Isolated = 1,
    #[default]
    Cross = 2,
}

impl std::str::FromStr for PosType {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "cross" => Ok(Self::Cross),
            "isolated" => Ok(Self::Isolated),
            _ => unreachable!("Unknown PosType {s}"),
        }
    }
}

#[derive(Deserialize_repr, PartialEq, Clone, Default, Debug)]
#[repr(u8)]
pub enum Role {
    #[default]
    None = 0,
    Maker = 1,
    Taker = 2,
}

#[derive(Deserialize, Clone, Default, Debug)]
pub struct CeOrder {
    pub order_id: u64,
    /// 计划委托订单特有(例如止盈止损)
    pub stop_id: u64,
    pub client_id: String,

    pub position_id: u64,
    pub position_type: PosType,
    #[serde(deserialize_with = "de_from_str")]
    pub leverage: u8,

    pub market: CeSymbol,
    pub r#type: CeOrderType,
    pub side: CeSide,
    pub effect_type: CeTif,

    pub user_id: u32,
    pub create_time: f64,
    pub update_time: f64,
    pub source: String,

    pub price: Decimal,
    pub amount: Decimal,

    pub taker_fee: Decimal,
    pub maker_fee: Decimal,

    pub left: Decimal,
    /// 已成交的價值
    pub deal_stock: Decimal,
    pub deal_fee: Decimal,
    pub deal_profit: Decimal,
    #[serde(default)]
    pub last_deal_price: Decimal,
    #[serde(default)]
    pub last_deal_amount: Decimal,
    #[serde(default)]
    pub last_deal_id: u64,
    #[serde(default)]
    pub last_deal_type: LastDealType,
    #[serde(default)]
    pub last_deal_role: Role,
}

/// from ws v2
#[derive(Deserialize, Debug)]
pub struct CeOrderV2 {
    pub order_id: u64,
    #[serde(default)]
    pub stop_id: u64,
    pub market: CeSymbol,
    pub side: Side,
    #[serde(rename = "type")]
    pub type_: CeOrderTypeV2,
    pub amount: Decimal,
    pub price: Decimal,
    pub unfilled_amount: Decimal,
    pub filled_value: Decimal,
    pub filled_amount: Decimal,
    pub client_id: String,
    pub fee: Decimal,
    pub fee_ccy: String,
    // taker_fee_rate
    // maker_fee_rate
    #[serde(default)]
    pub last_filled_amount: Decimal,
    #[serde(default)]
    pub last_filled_price: Decimal,
    // created_at
    pub updated_at: u64,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<CeOrderStatusV2>,
}

impl CeOrderV2 {
    pub fn to_order(self, update_kind: OrderUpdateKind) -> Order {
        let amount = self.amount - self.unfilled_amount;
        let avg_price = if amount.is_zero() {
            Decimal::ZERO
        } else {
            self.filled_value / amount
        };
        Order {
            exchange: EXCHANGE,
            order_id: self.order_id.to_string(),
            symbol: self.market.into(),
            side: self.side,
            typ: match self.type_ {
                CeOrderTypeV2::limit => OrderType::Limit,
                CeOrderTypeV2::market => OrderType::Market,
                _ => {
                    if self.price.is_zero() {
                        OrderType::Market
                    } else {
                        OrderType::Limit
                    }
                }
            },
            time_in_force: match self.type_ {
                CeOrderTypeV2::limit => TimeInForce::GTC,
                CeOrderTypeV2::market => TimeInForce::IOC,
                CeOrderTypeV2::maker_only => TimeInForce::MakerOnly,
                CeOrderTypeV2::ioc => TimeInForce::IOC,
                CeOrderTypeV2::fok => TimeInForce::FOK,
            },
            amount: self.amount,
            price: self.price,
            filled_amount: self.amount - self.unfilled_amount,
            custom_order_id: Some(self.client_id),
            fee: self.fee,
            fee_ccy: self.fee_ccy,
            last_amount: self.last_filled_amount,
            last_price: self.last_filled_price,
            state: match update_kind {
                OrderUpdateKind::Put => OrderState::New,
                OrderUpdateKind::Update => {
                    if self.filled_amount == self.amount {
                        OrderState::Filled
                    } else {
                        OrderState::PartiallyFilled
                    }
                }
                OrderUpdateKind::Finish => {
                    if self.filled_amount == self.amount {
                        OrderState::Filled
                    } else {
                        OrderState::Expired
                    }
                }
            },
            avg_price,
            ..Default::default()
        }
    }
}

impl From<CeOrderV2> for Order {
    fn from(value: CeOrderV2) -> Self {
        let status = value.status.clone();
        let mut order = value.to_order(OrderUpdateKind::Put);
        order.state = match status {
            Some(s) => match s {
                CeOrderStatusV2::Open => OrderState::New,
                CeOrderStatusV2::PartFilled => OrderState::PartiallyFilled,
                CeOrderStatusV2::Filled => OrderState::Filled,
                CeOrderStatusV2::PartCanceled => OrderState::Cancelled,
                CeOrderStatusV2::Canceled => OrderState::Cancelled,
            },
            _ => OrderState::PendingNew,
        };
        order
    }
}

// impl Into<Order> for CeOrderV2 {
//     fn into(self) -> Order {
//         Order::from(self)
//     }
// }

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub enum CeOrderStatusV2 {
    /// 已提交，等待成交;
    Open,
    /// 部分成交(订单仍在挂单中);
    PartFilled,
    /// 完全成交(订单已完成);
    Filled,
    /// 已撤销部分成交(订单成交部分后被撤销);
    PartCanceled,
    /// 订单已取消
    Canceled,
}

/*
limit: 限价单，一直生效，GTC 订单
market: 市价单
maker_only: 只做 maker 单，post_only 订单
ioc: 立即成交或取消
fok: 全部成交或全部取消
*/
#[derive(Clone, Serialize, Deserialize, Debug)]
#[allow(non_camel_case_types)]
pub enum CeOrderTypeV2 {
    limit,
    market,
    maker_only,
    ioc,
    fok,
}

impl TryFrom<(OrderType, TimeInForce)> for CeOrderTypeV2 {
    type Error = Error;
    fn try_from((typ, time_in_force): (OrderType, TimeInForce)) -> Result<Self, Self::Error> {
        match (typ, time_in_force) {
            (OrderType::Limit, TimeInForce::IOC) => Ok(CeOrderTypeV2::ioc),
            (OrderType::Limit, TimeInForce::GTC) => Ok(CeOrderTypeV2::limit),
            (OrderType::Limit, TimeInForce::MakerOnly) => Ok(CeOrderTypeV2::maker_only),
            (OrderType::Market, TimeInForce::IOC) => Ok(CeOrderTypeV2::market),
            (OrderType::Market, _) => Err(common::err!(
                "Coinex api v2 not support Market with {:?}",
                time_in_force
            )),
            (_, TimeInForce::FOK) => Err(common::err!("Coinex api v2 not support FOK")),
        }
    }
}

/// 1: 開倉2: 加倉3: 減倉4: 平倉5: 減倉8: 減倉(系統強平) 9: 減倉(自動減倉)
#[derive(Serialize_repr, Deserialize_repr, PartialEq, Default, Clone, Debug)]
#[repr(u8)]
pub enum LastDealType {
    #[default]
    None = 0,
    Open = 1,
    AddPos = 2,
    Close = 3,
    CloseAll = 4,
    Close2 = 5,
    Liquidation = 8,
    Adl = 9,
    StopProfit = 10,
    StopLoss = 11,
    CloseAllLiquidation = 12,
    CloseAllAdl = 13,
    StopProfitAll = 14,
    StopLossAll = 15,
}

impl LastDealType {
    fn is_liquidation(&self) -> bool {
        matches!(
            self,
            Self::Liquidation | Self::CloseAllLiquidation | Self::Adl | Self::CloseAllAdl
        )
    }
}

impl CeOrder {
    #[inline]
    pub fn filled_amount(&self) -> Decimal {
        self.amount - self.left
    }
    #[inline]
    fn avg_price(&self) -> Decimal {
        let fill_amount = self.filled_amount();
        if fill_amount.is_zero() {
            return Decimal::ZERO;
        }
        (self.deal_stock / fill_amount).normalize()
    }

    #[inline]
    fn execution(&self, execution_type: ExecutionType) -> Execution {
        let filled_amount = self.filled_amount();
        let avg_price = self.avg_price();
        Execution {
            time_ms: (self.update_time * 1000.0) as u64,
            local_time_ms: common::time_ms(),
            exchange: EXCHANGE,
            symbol: self.market.clone().into(),
            execution_type,
            order_id: self.order_id.to_string(),
            custom_order_id: self.client_id.clone(),
            filled_amount,
            average_price: avg_price,
            ..Default::default()
        }
    }

    pub fn executions(
        self,
        kind: OrderUpdateKind,
        last_kind: Option<&OrderUpdateKind>,
    ) -> Vec<Execution> {
        let mut e = self.execution(ExecutionType::New);
        if kind == OrderUpdateKind::Put {
            return vec![e];
        }
        let mut executions = Vec::with_capacity(2);
        if self.last_deal_amount > Decimal::ZERO {
            if self.last_deal_type.is_liquidation() {
                e.execution_type = ExecutionType::Calculated;
            } else {
                e.execution_type = ExecutionType::Trade;
            }
            let filled_amount = self.filled_amount();
            // coinex有时会出现订单有两次成交但是只推送最后一次成交的order_update
            // 例如订单两次成交数量分别是0.7,1.3 但是只有一次推送left=0,last_deal_amount=1.3
            if kind == OrderUpdateKind::Finish
                && filled_amount > self.last_deal_amount
                && last_kind.is_none()
            {
                e.last_price = (self.deal_stock / filled_amount).normalize();
                e.last_amount = filled_amount;
            } else {
                e.last_price = self.last_deal_price;
                e.last_amount = self.last_deal_amount;
            }
            executions.push(e);
        }
        if kind == OrderUpdateKind::Finish && self.left > Decimal::ZERO {
            let execution = self.execution(ExecutionType::Canceled);
            executions.push(execution);
        }
        executions
    }
}

impl From<CeOrder> for Order {
    fn from(v: CeOrder) -> Self {
        let filled_amount = v.filled_amount();
        let avg_price = v.avg_price();
        Self {
            exchange: EXCHANGE,
            symbol: v.market.into(),
            side: v.side.clone().into(),
            price: v.price,
            amount: v.amount,
            // 单向持仓无法知道持仓方向
            position_side: match v.side {
                CeSide::All => unreachable!("CeSide::All"),
                CeSide::Sell => PosSide::Short,
                CeSide::Buy => PosSide::Long,
            },
            typ: v.r#type.into(),
            time_in_force: v.effect_type.into(),
            order_id: v.order_id.to_string(),
            custom_order_id: if v.client_id.is_empty() {
                None
            } else {
                Some(v.client_id)
            },
            user_id: v.user_id as _,
            state: if filled_amount.is_zero() {
                OrderState::New
            } else if v.left.is_zero() {
                OrderState::Filled
            } else {
                OrderState::PartiallyFilled
            },
            filled_amount,
            last_price: v.last_deal_price,
            last_amount: v.last_deal_amount,
            pnl: v.deal_profit,
            avg_price,
            fee: v.deal_fee,
            fee_ccy: USDT.to_string(),
            ..Default::default()
        }
    }
}

#[allow(dead_code)]
#[derive(Serialize_repr)]
#[repr(u8)]
pub enum OrderOption {
    None = 0,
    MakerOnly = 1,
    /// 隐藏委托
    IceBerg = 2,
    MakerOnlyIceBerg = 3,
}

#[derive(Serialize)]
pub struct PostOrderReq {
    pub market: CeSymbol,
    pub side: CeSide,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option: Option<OrderOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect_type: Option<CeTif>,
    /// 用于只减仓平仓单，平仓数量不会有数量限制
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_id: Option<u64>,
}

impl From<&Order> for PostOrderReq {
    fn from(v: &Order) -> Self {
        Self {
            market: v.symbol.clone().into(),
            side: v.side.into(),
            price: if v.price.is_zero() {
                None
            } else {
                Some(v.price)
            },
            amount: Some(v.amount),
            client_id: v.custom_order_id.clone(),
            option: if v.time_in_force == TimeInForce::MakerOnly {
                Some(OrderOption::MakerOnly)
            } else {
                None
            },
            effect_type: Some(v.time_in_force.into()),
            position_id: None,
        }
    }
}

/// user trade
#[derive(Deserialize)]
pub struct CeTrade {
    pub id: u64,
    pub user_id: u32,
    pub market: CeSymbol,
    pub side: CeSide,
    pub time: f64,
    pub role: Role,
    pub price: Decimal,
    pub amount: Decimal,
}

impl From<CeTrade> for Trade {
    fn from(value: CeTrade) -> Self {
        Self {
            exchange: EXCHANGE,
            id: value.id,
            time_ms: 0,
            symbol: value.market.into(),
            price: value.price,
            amount: value.amount,
            is_buyer_maker: value.side == CeSide::Buy && value.role == Role::Maker,
            count: 1,
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct CePos2 {
    pub position_id: u64,
    pub market: CeSymbol,

    /// 未实现收益。未平仓合约的当前盈亏，通过标记价格或最新成交价估算得出
    pub unrealized_pnl: Decimal,

    /// 持仓数量
    pub open_interest: Decimal,

    /// 止盈价格
    pub take_profit_price: Option<Decimal>,

    /// 止损价格
    pub stop_loss_price: Option<Decimal>,
    pub market_type: MarketType,

    #[serde(deserialize_with = "de_enum_from_lower_to_upper")]
    pub side: PositionSide,

    #[serde(deserialize_with = "de_from_str")]
    pub margin_mode: PosType,

    /// 可平仓数量。剩余可平仓的仓位数量
    pub close_avbl: Decimal,

    /// 历史最大仓位数量
    pub ath_position_amount: Decimal,

    /// 已实现盈亏
    pub realized_pnl: Decimal,

    /// 平均开仓价格
    pub avg_entry_price: Decimal,

    /// 累计仓位价值
    pub cml_position_value: Decimal,

    /// 最大仓位价值
    pub max_position_value: Decimal,

    /// 杠杆倍数
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub leverage: u8,

    /// 可用保证金。当前保证金数量=起始保证金+追加保证金-减少保证金​
    pub margin_avbl: Decimal,

    /// 历史最大保证金数量
    pub ath_margin_size: Decimal,

    /// 仓位保证金率
    pub position_margin_rate: Decimal,

    /// 维持保证金率。CoinEx采用阶梯维持保证金制度。
    /// 仓位数量越多，维持保证金率越高，用户可选择的杠杆倍数越低；
    /// 仓位数量越少，维持保证金率越低，用户可选择的杠杆倍数越高
    pub maintenance_margin_rate: Decimal,

    /// 维持保证金数量。维持保证金：维持当前仓位所需的最低保证金水平。
    /// （正向合约）维持保证金=开仓标记价格*仓位数量*维持保证金率
    /// （反向合约）维持保证金=（合约面值*合约张数/开仓标记价格）*维持保证金率
    pub maintenance_margin_value: Decimal,

    /// 强平价格。
    /// （多仓）强平价=结算价格 *（1-强平保证金率）/（1-维持保证金率）
    /// （空仓）强平价=结算价格*（1+强平保证金率）/（1+维持保证金率）
    pub liq_price: Decimal,

    /// 破产价格。
    /// （多仓）破产价=结算价格 *（1-强平保证金率）
    /// （空仓）破产价=结算价格*（1+强平保证金率）
    pub bkr_price: Decimal,

    /// 自动减仓风险等级，为 [1, 5] 范围内的数字，数字越小等级越低，反之越高
    pub adl_level: u8,

    /// 结算价格，按标记价格计算
    pub settle_price: Decimal,

    /// 结算价值，按标记价格计算
    pub settle_value: Decimal,
    pub created_at: u64,
    pub updated_at: u64,
}

impl From<CePos2> for Position {
    fn from(v: CePos2) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: v.market.into(),
            position_side: v.side,
            leverage: v.leverage,
            entry_price: v.avg_entry_price,
            position_amt: v.open_interest,
            unrealized_profit: v.unrealized_pnl,
            mark_price: Decimal::ZERO,
            liq_price: Some(v.liq_price),
            adl: v.adl_level,
            initial_margin: v.margin_avbl - v.maintenance_margin_value,
            maint_margin: v.maintenance_margin_value,
            isolated: v.margin_mode == PosType::Isolated,
            open_time: Some(
                chrono::DateTime::from_timestamp_millis(v.created_at as i64)
                    .unwrap()
                    .naive_utc(),
            ),
            tp_price: v.take_profit_price,
            sl_price: v.stop_loss_price,
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct CePos {
    pub position_id: u64,
    pub create_time: f64,
    pub update_time: f64,
    pub market: CeSymbol,
    pub user_id: u32,
    pub r#type: PosType,
    pub side: CeSide,
    pub profit_unreal: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    pub leverage: u8,
    mainten_margin_amount: Decimal,
    margin_amount: Decimal,

    pub open_price: Decimal,
    // pub settle_price: Decimal,
    pub amount: Decimal,

    /// 強平價格,當強平價格大於1000000000000時, 返回Infinity
    pub liq_price: Decimal,
    /// 破產價格,當破產價格大於1000000000000時, 返回Infinity
    pub bkr_price: Decimal,
    /// coinex的adl 1-5档网页上可查，但api查不到要转换下
    /// 如果保險基金資金不足或市場流動性不足導致強平委託無法完全成交時，系統將啓用自動減倉流程
    /// 盈利越多、槓桿越大的倉位，被自動減倉的優先級越高
    pub adl_sort: u32,
    /// 该仓位方向持仓人数，用于估算adl挡位
    pub total: u32,
    // pub insurance: Decimal,
    // pub adl_sort_val: Decimal
    pub take_profit_price: Option<Decimal>,
    pub stop_loss_price: Option<Decimal>,
}

impl From<CePos> for Position {
    fn from(v: CePos) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: v.market.into(),
            position_side: if v.side == CeSide::Sell {
                PosSide::Short
            } else {
                PosSide::Long
            },
            leverage: v.leverage,
            entry_price: v.open_price,
            position_amt: v.amount,
            unrealized_profit: v.profit_unreal,
            // mark_price: v,
            mark_price: Decimal::ZERO,
            liq_price: Some(v.liq_price),
            adl: 0,
            initial_margin: v.margin_amount - v.mainten_margin_amount,
            maint_margin: v.mainten_margin_amount,
            isolated: v.r#type == PosType::Isolated,
            open_time: Some(
                chrono::DateTime::from_timestamp_millis((v.create_time * 1000.0) as _)
                    .unwrap()
                    .naive_utc(),
            ),
            tp_price: v.take_profit_price,
            sl_price: v.stop_loss_price,
        }
    }
}

#[allow(dead_code)]
#[derive(Deserialize)]
pub struct TradeUpdate {
    id: u64,
    order_id: u64,
    client_id: String,
    r#type: Side,
    time: f64,
    price: Decimal,
    amount: Decimal,
}

#[derive(Deserialize, PartialEq, Debug, Clone)]
#[serde(rename_all = "lowercase")]
pub enum OrderUpdateKind {
    Put,
    Update,
    Finish,
}

#[allow(dead_code)]
#[derive(Serialize)]
enum Merge {
    #[serde(rename = "10")]
    Ten,
    #[serde(rename = "1")]
    One,
    #[serde(rename = "0")]
    Zero,
    #[serde(rename = "0.1")]
    PointOne,
    #[serde(rename = "0.01")]
    PointZeroOne,
}

#[derive(Serialize)]
pub struct OrderBookReq {
    market: CeSymbol,
    merge: Merge,
    limit: u32,
}

impl OrderBookReq {
    pub fn new(symbol: Symbol, depth: u32) -> Self {
        Self {
            market: symbol.into(),
            merge: Merge::Zero,
            limit: depth,
        }
    }
}

#[allow(dead_code)]
#[derive(Deserialize)]
pub struct CeDepth {
    #[serde(default)]
    pub asks: Vec<(Decimal, Decimal)>,
    #[serde(default)]
    pub bids: Vec<(Decimal, Decimal)>,
    last: Decimal,
    sign_price: Decimal,
    pub index_price: Decimal,
    // ws only fields
    /// ms
    #[serde(default)]
    pub time: u64,
    // crc32 checksum ws only fields
    #[serde(default)]
    checksum: u32,
}

#[derive(Deserialize)]
pub struct WsMarketState {
    pub state_list: Vec<CeTicker>,
}

#[derive(Deserialize)]
pub struct WsOrderUpdate {
    pub event: OrderUpdateKind,
    pub order: CeOrderV2,
}

#[derive(Deserialize)]
pub struct WsStopOrderUpdate {
    pub event: StopOrderEvent,
    pub stop: StopOrder,
}

#[cfg(not)]
impl CeDepth {
    pub fn checksum_verify(&self) -> bool {
        let mut msg = String::new();
        for (price, amount) in self.bids.iter().chain(self.asks.iter()) {
            msg.push_str(&format!("{}:{}:", price, amount));
        }
        if msg.ends_with(':') {
            msg.pop().unwrap();
        }

        let mut hasher = crc32fast::Hasher::new();
        hasher.update(msg.as_bytes());
        let checksum = hasher.finalize();
        checksum == self.checksum
    }
}

#[cfg(not)]
#[derive(Deserialize)]
pub struct CePubTrade {
    pub id: u64,
    pub r#type: Side,
    pub price: Decimal,
    pub amount: Decimal,
    pub date: u64,
    pub date_ms: u64,
}

#[cfg(not)]
/// 仓位已收取资金费用流水
#[derive(Deserialize)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub struct PosFund {
    pub user_id: u32,
    // second
    pub time: f64,
    pub market: CeSymbol,
    pub asset: String,
    pub r#type: PosType,
    pub position_id: u64,
    pub side: CeSide,
    pub amount: Decimal,
    pub funding_rate: Decimal,
    pub funding: Decimal,
}

#[cfg(not)]
impl From<PosFund> for Income {
    fn from(v: PosFund) -> Self {
        let base = v.market.0.base.clone();
        let time = chrono::NaiveDateTime::from_timestamp_millis((v.time * 1000.0) as _).unwrap();
        Self {
            exchange: EXCHANGE,
            symbol: Some(v.market.into()),
            asset: base,
            income: v.funding,
            income_type: IncomeType::FundingFee,
            time: time.and_utc(),
            trade_id: Some(v.position_id.to_string()),
            info: format!("rate={},amount={}", v.funding_rate, v.amount),
        }
    }
}

#[allow(dead_code)]
#[allow(clippy::enum_variant_names)]
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum TriggerPriceType {
    LatestPrice,
    MarkPrice,
    IndexPrice,
}

#[derive(Serialize, Debug)]
pub struct PostPlanOrderReq {
    market: CeSymbol,
    market_type: MarketType,
    side: Side,
    r#type: CeOrderTypeV2,
    amount: Decimal,
    price: Decimal,
    trigger_price_type: TriggerPriceType,
    trigger_price: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    client_id: Option<String>,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum TpslType {
    LatestPrice,
    MarkPrice,
}

#[derive(Serialize, Debug)]
pub struct PositionSlReq {
    pub market: CeSymbol,
    pub market_type: MarketType,
    pub stop_loss_type: TpslType,
    pub stop_loss_price: Decimal,
}

#[derive(Serialize, Debug)]
pub struct PositionTpReq {
    pub market: CeSymbol,
    pub market_type: MarketType,
    pub take_profit_type: TpslType,
    pub take_profit_price: Decimal,
}

impl PostPlanOrderReq {
    pub fn new(v: &PlanOrder, market_type: MarketType) -> Self {
        let (typ, price) = match v.action {
            base::TriggerAction::Limit(price) => (CeOrderTypeV2::limit, price),
            base::TriggerAction::Market => (CeOrderTypeV2::market, Decimal::ZERO),
        };
        let (trigger_price, trigger_price_type) = match v.price {
            // TODO: API问题：IndexPrice和MarkPrice反了
            TriggerPrice::MarkPrice(price) => (price, TriggerPriceType::IndexPrice),
            TriggerPrice::ContractPrice(price) => (price, TriggerPriceType::LatestPrice),
        };
        Self {
            market: v.symbol.clone().into(),
            market_type,
            side: v.side,
            r#type: typ,
            amount: v.amount,
            price,
            trigger_price_type,
            trigger_price,
            client_id: v.custom_order_id.clone(),
        }
    }
}

#[derive(Deserialize)]
pub struct PlanOrderRsp {
    pub stop_id: u64,
}

#[derive(Serialize)]
pub struct CancelPlanOrderReq {
    market: CeSymbol,
    market_type: MarketType,
    stop_id: u64,
}

impl CancelPlanOrderReq {
    pub fn new(symbol: Symbol, order_id: OrderId, market_type: MarketType) -> Result<Self, Error> {
        let stop_id = order_id.parse()?;
        Ok(Self {
            market: symbol.into(),
            market_type,
            stop_id,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StopOrderEvent {
    Put,
    Active,
    Cancel,
}

#[derive(Deserialize, Debug)]
pub struct StopOrder {
    pub stop_id: u64,
    pub client_id: String,
    pub market: CeSymbol,
    pub side: Side,
    pub r#type: CeOrderTypeV2,
    pub amount: Decimal,
    pub price: Decimal,
    pub trigger_price_type: TriggerPriceType,
    pub trigger_price: Decimal,
    pub trigger_direction: String,
    /// ms
    pub created_at: u64,
    pub updated_at: u64,
}

// {"event":"active","stop":{"stop_id":133044483155,"market":"EOSUSDT","side":"sell","type":"market","price":"0.00000000000000000000","amount":"5","trigger_price":"1.0905","trigger_direction":"lower","trigger_price_type":"mark_price","taker_fee_rate":"0.00050","maker_fee_rate":"0.00030","client_id":"","created_at":1711440401782,"updated_at":1711440441320}}
impl WsStopOrderUpdate {
    pub fn to_plan_order(self) -> PlanOrder {
        let order = self.stop;
        let evt = self.event;
        PlanOrder {
            exchange: EXCHANGE,
            symbol: order.market.into(),
            side: order.side,
            price: match order.trigger_price_type {
                TriggerPriceType::LatestPrice => TriggerPrice::ContractPrice(order.price),
                TriggerPriceType::MarkPrice => TriggerPrice::MarkPrice(order.price),
                TriggerPriceType::IndexPrice => TriggerPrice::MarkPrice(order.price),
            },
            action: if order.price.is_zero() {
                TriggerAction::Market
            } else {
                TriggerAction::Limit(order.price)
            },
            amount: order.amount,
            position_side: PosSide::default(),
            order_id: order.stop_id.to_string(),
            custom_order_id: Some(order.client_id),
            state: match evt {
                StopOrderEvent::Put => OrderState::New,
                StopOrderEvent::Active => {
                    // TODO don't know order state
                    OrderState::Expired
                }
                StopOrderEvent::Cancel => OrderState::Cancelled,
            },
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct AssetsTransferHistory {
    pub margin_market: Option<String>,
    pub created_at: u64,
    pub from_account_type: String,
    pub to_account_type: String,
    pub ccy: QuoteCcy,
    pub amount: String,
    pub status: String,
}

#[derive(Serialize)]
pub struct GetOrderParam {
    pub market: CeSymbol,
    pub order_id: u64,
}

#[derive(Deserialize)]
pub struct GetOrderResult {
    pub order_id: u64,
    pub market: CeSymbol,
    pub side: Side,
    pub r#type: CeOrderTypeV2,
    pub amount: Decimal,
    pub price: Decimal,
    pub unfilled_amount: Decimal,
    pub filled_amount: Decimal,
    pub filled_value: Decimal,
    pub client_id: String,
    pub fee: Decimal,
    pub fee_ccy: String,
    pub maker_fee_rate: Decimal,
    pub taker_fee_rate: Decimal,
    pub last_filled_amount: Decimal,
    pub last_filled_price: Decimal,
    pub realized_pnl: Decimal,
    pub created_at: u64,
    pub updated_at: u64,
    pub status: Option<CeOrderStatusV2>,
}

#[allow(clippy::collapsible_else_if)]
fn get_order_type(type_: CeOrderTypeV2, price_is_zero: bool) -> OrderType {
    match type_ {
        CeOrderTypeV2::limit => OrderType::Limit,
        CeOrderTypeV2::market => OrderType::Market,
        _ => {
            if price_is_zero {
                OrderType::Market
            } else {
                OrderType::Limit
            }
        }
    }
}

fn get_time_in_force(type_: CeOrderTypeV2) -> TimeInForce {
    match type_ {
        CeOrderTypeV2::ioc => TimeInForce::IOC,
        CeOrderTypeV2::fok => TimeInForce::FOK,
        CeOrderTypeV2::maker_only => TimeInForce::MakerOnly,
        CeOrderTypeV2::market => TimeInForce::IOC,
        CeOrderTypeV2::limit => TimeInForce::GTC,
    }
}

fn get_order_state(status: Option<CeOrderStatusV2>) -> OrderState {
    match status {
        Some(s) => match s {
            CeOrderStatusV2::Open => OrderState::New,
            CeOrderStatusV2::PartFilled => OrderState::PartiallyFilled,
            CeOrderStatusV2::Filled => OrderState::Filled,
            CeOrderStatusV2::PartCanceled => OrderState::Cancelled,
            CeOrderStatusV2::Canceled => OrderState::Cancelled,
        },
        _ => OrderState::PendingNew,
    }
}

fn get_avg_price(amount: Decimal, unfilled_amount: Decimal, filled_value: Decimal) -> Decimal {
    let amount = amount - unfilled_amount;
    if amount.is_zero() {
        Decimal::ZERO
    } else {
        filled_value / amount
    }
}

impl From<GetOrderResult> for Order {
    fn from(v: GetOrderResult) -> Self {
        let position_side = if v.side == Side::Buy {
            PosSide::Long
        } else {
            PosSide::Short
        };
        let order_type = get_order_type(v.r#type.clone(), v.price.is_zero());
        let time_in_force = get_time_in_force(v.r#type);
        Order {
            exchange: EXCHANGE,
            symbol: v.market.into(),
            side: v.side,
            price: v.price,
            amount: v.amount,
            position_side,
            reduce_only: false,
            typ: order_type,
            time_in_force,
            order_id: v.order_id.to_string(),
            custom_order_id: Some(v.client_id),
            user_id: 0,
            state: get_order_state(v.status),
            filled_amount: v.filled_amount,
            avg_price: get_avg_price(v.amount, v.unfilled_amount, v.filled_value),
            last_amount: v.last_filled_amount,
            last_price: v.last_filled_price,
            pnl: v.realized_pnl,
            fee: v.fee,
            fee_ccy: v.fee_ccy,
            ..Default::default()
        }
    }
}
