use super::prelude::*;
use chrono::DateTime;
use common::serde_aux::{de_empty_str_to_default, de_from_str};
use once_cell::sync::Lazy;
use rustc_hash::FxHashMap;
use serde::{de::DeserializeOwned, Deserializer};
use std::ops::Neg;

/// OkxSymbol inst_family e.g. BTC-USDT
#[derive(PartialEq, Default, Clone)]
pub struct InstFamily(pub Symbol);

impl Serialize for InstFamily {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
impl<'de> Deserialize<'de> for InstFamily {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        let (base, quote) = symbol.split_once('-').expect(&symbol);
        debug_assert!(!quote.contains('-'));
        let quote = serde_plain::from_str(quote)
            .map_err(|e| serde::de::Error::custom(format!("{quote} {e}")))?;
        Ok(Self(Symbol {
            base: base.to_string(),
            quote,
        }))
    }
}

impl From<Symbol> for InstFamily {
    fn from(value: Symbol) -> Self {
        Self(value)
    }
}
impl From<InstFamily> for Symbol {
    fn from(value: InstFamily) -> Self {
        value.0
    }
}

impl std::fmt::Display for InstFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-{}", self.0.base, self.0.quote)
    }
}
impl std::fmt::Debug for InstFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

#[derive(PartialEq, Clone, Default)]
pub struct InstId {
    pub family: InstFamily,
    pub typ: InstType,
}

impl Serialize for InstId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
/// TODO 支持反序列化期权    ETH-USD-240110-2250-P: Message("unknown variant `240110`, expected one of `SWAP`, `FUTURES`, `SPOT`, `MARGIN`, `OPTION`")
/// TODO 支持反序列化交割合约 LTC-USDT-240628: Message("unknown variant `240628`, expected one of `SWAP`, `FUTURES`, `SPOT`, `MARGIN`, `OPTION`")
impl<'de> Deserialize<'de> for InstId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        let mut parts = symbol.split('-');
        let base = parts.next().expect(&symbol);
        let quote = parts.next().expect(&symbol);
        let typ = parts
            .next()
            .map(|x| serde_plain::from_str(x).expect(&symbol))
            .unwrap_or(InstType::Spot);

        let quote = serde_plain::from_str(quote).unwrap_or(QuoteCcy::Other);
        let family = InstFamily(Symbol {
            base: base.to_string(),
            quote,
        });

        Ok(Self { family, typ })
    }
}

impl std::fmt::Display for InstId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.typ == InstType::Spot {
            write!(f, "{}-{}", self.family.0.base, self.family.0.quote)
        } else {
            write!(
                f,
                "{}-{}-{}",
                self.family.0.base, self.family.0.quote, self.typ
            )
        }
    }
}
impl std::fmt::Debug for InstId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

impl From<InstId> for Symbol {
    fn from(value: InstId) -> Self {
        value.family.0
    }
}

impl InstId {
    #[inline]
    pub fn multiplier(&self) -> Decimal {
        if matches!(
            self.typ,
            InstType::Swap | InstType::Futures | InstType::Option
        ) {
            let base = &self.family.0.base;
            // okx 模拟盘没有 BONK 交易对
            *MULTIPLIER_CACHE.get(base).unwrap_or(&Decimal::ONE)
        } else {
            Decimal::ONE
        }
    }
    #[inline]
    pub fn exchange(&self) -> Exchange {
        self.typ.exchange()
    }
}

pub(super) const OKX_TESTNET_ENV: &str = "OKX_TESTNET";

/// 张币转换 GET /api/v5/public/convert-contract-coin
/// 有些币种模拟盘和实盘面值不一样
static MULTIPLIER_CACHE: Lazy<FxHashMap<String, Decimal>> = Lazy::new(|| {
    let mut map =
        FxHashMap::with_capacity_and_hasher(256, std::hash::BuildHasherDefault::default());
    let is_testnet = std::env::var(OKX_TESTNET_ENV).is_ok();
    let config = ExConfig {
        is_testnet,
        ..Default::default()
    };
    let rest = OkxRest::new(Exchange::OkxSwap, config);
    for market in rest.symbol_infos().unwrap() {
        debug_assert!(matches!(market.inst_type, InstType::Swap));
        debug_assert!(!market.ct_val.is_zero());
        map.insert(market.inst_id.family.0.base, market.ct_val);
    }
    map
});

#[derive(Serialize, Deserialize, Default, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
pub enum InstType {
    #[default]
    Swap,
    /// 交割合约
    Futures,
    Spot,
    /// 币币杠杠
    Margin,
    /// 期权
    Option,
}

impl std::fmt::Display for InstType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", serde_plain::to_string(self).unwrap())
    }
}

impl From<Exchange> for InstType {
    fn from(value: Exchange) -> Self {
        match value {
            Exchange::OkxSwap => Self::Swap,
            Exchange::OkxFutures => Self::Futures,
            Exchange::OkxSpot => Self::Spot,
            Exchange::OkxMargin => Self::Margin,
            Exchange::OkxOption => Self::Option,
            _ => unreachable!("{value:?}"),
        }
    }
}

impl InstType {
    #[inline]
    pub fn is_spot(self) -> bool {
        matches!(self, Self::Spot)
    }
    #[inline]
    pub fn exchange(self) -> Exchange {
        match self {
            Self::Swap => Exchange::OkxSwap,
            Self::Futures => Exchange::OkxFutures,
            Self::Spot => Exchange::OkxSpot,
            Self::Margin => Exchange::OkxMargin,
            Self::Option => Exchange::OkxOption,
        }
    }
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SymbolInfo {
    /// 合约是像InstId三段     BTC-USDT-SWAP
    /// 现货是像InstFamily两段 BTC-USDT
    /// 现货的InstId没有-SPOT后缀
    inst_id: InstId,
    // 仅适用于交割/永续/期权
    #[serde(deserialize_with = "de_empty_str_to_none")]
    inst_family: Option<InstFamily>,
    inst_type: InstType,

    pub state: String,
    // base/quote 仅适用于币币/币币杠杆
    base_ccy: String,
    quote_ccy: String,
    pub settle_ccy: String,

    // linear/inverse
    // ct_type: String,
    /// 合约面值 仅适用于交割/永续/期权
    #[serde(deserialize_with = "de_empty_str_to_default")]
    ct_val: Decimal,
    // 合约面值, 一般是 None
    // ct_mul: Option<Decimal>,
    /// 价格精度
    tick_sz: Decimal,
    /// 数量精度
    lot_sz: Decimal,
    min_sz: Decimal,

    /// 限价单的单笔最大委托数量,
    max_lmt_sz: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_none")]
    max_mkt_sz: Option<Decimal>,
}
impl From<SymbolInfo> for Market {
    fn from(v: SymbolInfo) -> Self {
        let mut s = Self {
            symbol: v.inst_id.family.0.clone(),
            base_asset: v.inst_id.family.0.base,
            quote_asset: v.inst_id.family.0.quote.to_string(),
            tick_size: v.tick_sz,
            amount_size: v.lot_sz,
            price_precision: v.tick_sz.scale() as u8,
            max_qty: v.max_lmt_sz.min(v.max_mkt_sz.unwrap_or(Decimal::MAX)),
            ..Default::default()
        };
        if matches!(
            v.inst_type,
            InstType::Swap | InstType::Futures | InstType::Option
        ) {
            let mul = v.ct_val;
            let min_amount = mul * v.min_sz;
            s.amount_precision = min_amount.scale() as u8;
            s.min_qty = min_amount;
            s.max_qty *= mul;
        } else {
            s.amount_precision = v.min_sz.scale() as u8;
            s.min_qty = v.min_sz;
        }
        s
    }
}
impl SymbolInfo {
    pub(crate) fn online(&self) -> bool {
        self.state == "live" && (self.settle_ccy.is_empty() || self.settle_ccy == USDT)
    }
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
pub struct OkxTicker {
    pub inst_id: InstId,
    inst_type: InstType,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    ask_px: Decimal,
    ask_sz: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    bid_px: Decimal,
    bid_sz: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    last: Decimal,
    last_sz: Decimal,

    open24h: Decimal,
    high24h: Decimal,
    low24h: Decimal,
    vol24h: Decimal,
    vol_ccy24h: Decimal,
    /// UTC 0 时开盘价，okx 网页用 sod_utc0 为基准算的涨跌幅而我们是以 open24h 算涨跌幅跟币安/gate一致3
    sod_utc0: Decimal,
    sod_utc8: Decimal,

    #[serde(deserialize_with = "de_from_str")]
    /// timestamp ms
    pub ts: u64,
}
impl From<OkxTicker> for BookTicker {
    fn from(value: OkxTicker) -> Self {
        let mul = value.inst_id.multiplier();
        Self {
            remote_time_ms: value.ts,
            local_time_ns: common::time_ns(),
            exchange: value.inst_type.exchange(),
            symbol: value.inst_id.family.into(),
            bid_price: value.bid_px,
            bid_qty: value.bid_sz * mul,
            ask_price: value.ask_px,
            ask_qty: value.ask_sz * mul,
        }
    }
}
impl From<OkxTicker> for Ticker {
    fn from(v: OkxTicker) -> Self {
        // let mul = v.inst_id.multiplier();
        let price_change = v.last - v.open24h;
        Self {
            symbol: v.inst_id.family.into(),
            end_time: v.ts,
            high_price: v.high24h,
            low_price: v.low24h,
            open_price: v.open24h,
            last_price: v.last,
            // last_qty: v.last_sz * mul,
            volume: v.vol_ccy24h,
            quote_volume: v.vol_ccy24h * v.last,
            price_change,
            price_change_percent: (price_change / v.open24h * Decimal::ONE_HUNDRED)
                .trunc_with_scale(4),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OkxMarkPrice {
    #[allow(dead_code)]
    inst_type: InstType,
    inst_id: InstId,
    mark_px: Decimal,
    /// ms
    #[serde(deserialize_with = "de_from_str")]
    pub ts: u64,
}
impl From<OkxMarkPrice> for MarkPrice {
    fn from(value: OkxMarkPrice) -> Self {
        Self {
            exchange: value.inst_id.typ.exchange(),
            symbol: value.inst_id.family.into(),
            time_ms: value.ts,
            mark_price: value.mark_px,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeWs {
    inst_id: InstId,
    #[serde(deserialize_with = "de_from_str")]
    trade_id: u64,
    px: Decimal,
    sz: Decimal,
    side: Side,
    #[serde(deserialize_with = "de_from_str")]
    pub ts: u64,
    #[serde(deserialize_with = "de_from_str")]
    count: u32,
}

impl From<TradeWs> for Trade {
    fn from(value: TradeWs) -> Self {
        let mul = value.inst_id.multiplier();
        Self {
            exchange: value.inst_id.exchange(),
            id: value.trade_id,
            time_ms: value.ts,
            symbol: value.inst_id.family.into(),
            price: value.px,
            amount: value.sz * mul,
            is_buyer_maker: value.side == Side::Buy,
            count: value.count,
        }
    }
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OkxPosition {
    // #[serde(deserialize_with = "de_from_str")]
    pos_id: String,
    pub inst_id: InstId,
    inst_type: InstType,
    pos_side: OkxPosSide,
    /// 持仓数量
    pos: Decimal,

    /// 浮动收益
    #[serde(deserialize_with = "de_empty_str_to_default")]
    upl: Decimal,
    /// 浮动收益率
    #[serde(deserialize_with = "de_empty_str_to_default")]
    upl_ratio: Decimal,

    /// cross：全仓, isolated：逐仓，初始保证金仅适用于全仓
    mgn_mode: MgnMode,
    /// 仅用于逐仓
    #[serde(deserialize_with = "de_empty_str_to_default")]
    margin: Decimal,
    /// 初始保证金，仅适用于全仓
    #[serde(deserialize_with = "de_empty_str_to_default")]
    imr: Decimal,
    /// 维持保证金
    #[serde(deserialize_with = "de_empty_str_to_default")]
    mmr: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    liq_px: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    mark_px: Decimal,
    /// 从1到5，数字越小代表adl强度越弱
    #[serde(deserialize_with = "de_empty_str_to_default")]
    adl: u8,

    /// 开仓平均价
    #[serde(deserialize_with = "de_empty_str_to_default")]
    avg_px: Decimal,
    // 盈亏平衡价
    // be_px: Decimal,
    /// 杠杆倍数
    #[serde(deserialize_with = "de_empty_str_to_default")]
    pub lever: u8,

    #[serde(deserialize_with = "de_from_str")]
    c_time: u64,
    #[serde(deserialize_with = "de_from_str")]
    pub u_time: u64,
}

#[derive(Serialize, Deserialize, PartialEq, Default, Debug, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum OkxPosSide {
    Long,
    Short,
    #[default]
    Net,
}
impl OkxPosSide {
    pub fn to_pos_side(self, pos_amt_is_positive: bool) -> PosSide {
        match self {
            OkxPosSide::Long => PosSide::Long,
            OkxPosSide::Short => PosSide::Short,
            OkxPosSide::Net => {
                if pos_amt_is_positive {
                    PosSide::Long
                } else {
                    PosSide::Short
                }
            }
        }
    }
}
impl From<PosSide> for OkxPosSide {
    fn from(value: PosSide) -> Self {
        match value {
            PosSide::Long => Self::Long,
            PosSide::Short => Self::Short,
        }
    }
}
impl std::str::FromStr for OkxPosSide {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "long" => Self::Long,
            "short" => Self::Short,
            "net" => Self::Net,
            _ => unreachable!("unknown posSide {s}"),
        })
    }
}

impl From<OkxPosition> for Position {
    fn from(v: OkxPosition) -> Self {
        let mul = v.inst_id.multiplier();
        Self {
            exchange: v.inst_id.typ.exchange(),
            symbol: v.inst_id.into(),
            position_side: v.pos_side.to_pos_side(v.pos.is_sign_positive()),
            leverage: v.lever,
            entry_price: v.avg_px,
            position_amt: v.pos.abs() * mul,
            unrealized_profit: v.upl,
            mark_price: v.mark_px,
            liq_price: Some(v.liq_px),
            adl: v.adl,
            initial_margin: v.imr,
            maint_margin: v.mmr,
            isolated: v.mgn_mode == MgnMode::Isolated,
            open_time: Some(
                DateTime::from_timestamp_millis(v.c_time as _)
                    .unwrap()
                    .naive_utc(),
            ),
            tp_price: None,
            sl_price: None,
        }
    }
}

type OrderBookItem = (Decimal, Decimal, String, String);

#[derive(Deserialize)]
pub struct OkxOrderBook {
    asks: Vec<OrderBookItem>,
    bids: Vec<OrderBookItem>,
    #[serde(deserialize_with = "de_from_str")]
    ts: u64,
}

impl From<OkxOrderBook> for OrderBook {
    fn from(value: OkxOrderBook) -> Self {
        Self {
            asks: value.asks.into_iter().map(|x| (x.0, x.1)).collect(),
            bids: value.bids.into_iter().map(|x| (x.0, x.1)).collect(),
            time_ms: value.ts,
            ..Default::default()
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KlineReq {
    pub inst_id: InstId,
    /// 1m
    pub bar: &'static str,
    pub before: u64,
    pub after: u64,
    /// default 100 max 300
    pub limit: usize,
}

#[derive(Deserialize, Debug)]
pub struct OkxKline(
    #[serde(deserialize_with = "de_from_str")] pub u64,
    /// open
    Decimal,
    /// high
    Decimal,
    /// low
    Decimal,
    /// close
    Decimal,
    /// 交易量，以张为单位
    #[allow(dead_code)]
    Decimal,
    Decimal,
    Decimal,
    /// 0 代表 K 线未完结，1 代表 K 线已完结
    pub String,
);

impl From<OkxKline> for Kline {
    fn from(v: OkxKline) -> Self {
        Self {
            start_ms: v.0,
            end_ms: v.0 + 60 * 1000,
            high: v.2,
            low: v.3,
            open: v.1,
            close: v.4,
            volume: v.6,
            turnover: v.7,
            trades: None,
            buyer_taker_volume: None,
            buyer_taker_turnover: None,
            is_finish: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriapiFundingRateWrapper {
    // funding_time: u64,
    pub funding_list: Vec<PriapiFundingRate>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct PriapiFundingRate {
    pub inst_id: InstId,
    pub funding_rate: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    funding_time: u64,
    #[serde(deserialize_with = "de_empty_str_to_none")]
    next_funding_rate: Option<Decimal>,
    min_funding_rate: Decimal,
    max_funding_rate: Decimal,
    // method: String,
}

/// 如果是跨期收取就不是八小时而是16小时收一次
impl From<PriapiFundingRate> for Funding {
    fn from(value: PriapiFundingRate) -> Self {
        Self {
            funding_rate: value.funding_rate,
            next_funding_at: DateTime::from_timestamp_millis(value.funding_time as _)
                .unwrap()
                .naive_utc(),
            exchange: value.inst_id.exchange(),
            symbol: value.inst_id.into(),
            funding_interval_hours: 8,
            next_funding_predict: value.next_funding_rate,
        }
    }
}

impl From<PriapiFundingRate> for FundingWs {
    fn from(value: PriapiFundingRate) -> Self {
        FundingWs {
            exchange: value.inst_id.exchange(),
            symbol: value.inst_id.into(),
            funding_rate: value.funding_rate,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct OkxFundingRate {
    #[serde(flatten)]
    pub inner: PriapiFundingRate,
    /* 以下字段是私有api没有的 */
    inst_type: InstType,
    #[serde(deserialize_with = "de_from_str")]
    next_funding_time: u64,
    sett_funding_rate: Option<Decimal>,
    sett_state: String,
    #[serde(deserialize_with = "de_from_str")]
    pub ts: u64,
}

impl From<OkxFundingRate> for Funding {
    fn from(v: OkxFundingRate) -> Self {
        let interval = v.next_funding_time - v.inner.funding_time;
        let mut s: Funding = v.inner.into();
        s.next_funding_at = DateTime::from_timestamp_millis(v.next_funding_time as _)
            .unwrap()
            .naive_utc();
        s.funding_interval_hours = (interval / 3600000).try_into().unwrap();
        s
    }
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BalanceRsp {
    /// 总资产
    pub total_eq: Decimal,
    /// 逐仓仓位权益
    #[serde(deserialize_with = "de_empty_str_to_default")]
    iso_eq: Decimal,
    /// 有效保证金
    #[serde(deserialize_with = "de_empty_str_to_default")]
    adj_eq: Decimal,
    /// 全仓挂单占用保证金
    #[serde(deserialize_with = "de_empty_str_to_default")]
    ord_froz: Decimal,
    /// 占用保证金
    #[serde(deserialize_with = "de_empty_str_to_default")]
    imr: Decimal,
    /// 维持保证金
    #[serde(deserialize_with = "de_empty_str_to_default")]
    mmr: Decimal,
    /// 借币占用保证金
    #[serde(deserialize_with = "de_empty_str_to_default")]
    borrow_froz: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    mgn_ratio: Decimal,
    /// 仓位价值
    #[serde(deserialize_with = "de_empty_str_to_default")]
    notional_usd: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    u_time: u64,
    pub details: Vec<CurrencyBalance>,
}

impl BalanceRsp {
    pub fn account(self, inst_type: InstType) -> Account {
        let mut account = Account {
            exchange: inst_type.exchange(),
            balance: self.total_eq,
            margin_balance: self.total_eq,
            available_balance: Decimal::ZERO,
            frozen_balance: Decimal::ZERO,
            unrealized_pnl: Decimal::ZERO,
            assets: Default::default(),
            max_withdraw: Decimal::ZERO,
        };
        account.assets = self
            .details
            .into_iter()
            .map(|x| {
                let asset = Asset {
                    asset: x.ccy,
                    balance: x.eq,
                    available_balance: x.avail_bal,
                    frozen_balance: x.frozen_bal,
                    unrealized_pnl: x.upl + x.iso_upl,
                };
                if asset.asset == USDT {
                    account.available_balance = asset.available_balance;
                    account.frozen_balance = asset.frozen_balance;
                    account.unrealized_pnl = asset.unrealized_pnl;
                    account.max_withdraw = asset.available_balance;
                }
                asset
            })
            .collect();
        account
    }
}

/**
单币种全仓模式下
初始保证金 imr=frozen_bal (如果ord_frozen=0)
可用保证金 avail_eq=avail_bal 包含未实现盈亏
eq=cash_bal+upl
*/
#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyBalance {
    /// currency
    #[serde(deserialize_with = "de_empty_str_to_default")]
    pub ccy: String,
    /// 余额
    #[serde(deserialize_with = "de_empty_str_to_default")]
    cash_bal: Decimal,
    /// 用当前市价估算出的资产价值
    #[serde(deserialize_with = "de_empty_str_to_default")]
    eq_usd: Decimal,
    /// 总资产(包括未实现盈亏)
    #[serde(deserialize_with = "de_empty_str_to_default")]
    pub eq: Decimal,
    /// 可用余额
    #[serde(deserialize_with = "de_empty_str_to_default")]
    avail_bal: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    ord_frozen: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    frozen_bal: Decimal,
    /// 逐仓模式下等于 frozen_bal
    #[serde(deserialize_with = "de_empty_str_to_default")]
    iso_eq: Decimal,
    /// 保证金率 数值低于1就爆仓 USDT保证金率低于100%就触发爆仓
    #[serde(deserialize_with = "de_empty_str_to_default")]
    mgn_ratio: Decimal,
    /// 未扣利息
    #[serde(deserialize_with = "de_empty_str_to_default")]
    interest: Decimal,
    /// 最大可借
    #[serde(deserialize_with = "de_empty_str_to_default")]
    max_loan: Decimal,
    /// 币种负债额(为正数)
    #[serde(deserialize_with = "de_empty_str_to_default")]
    liab: Decimal,
    /// 逐仓负债
    #[serde(deserialize_with = "de_empty_str_to_default")]
    iso_liab: Decimal,
    /// 币种杠杆倍数
    notional_lever: String,
    // eq: Decimal,
    /// 可用保证金
    #[serde(deserialize_with = "de_empty_str_to_default")]
    avail_eq: Decimal,
    /// 全仓未实现盈亏
    #[serde(deserialize_with = "de_empty_str_to_default")]
    upl: Decimal,
    /// 逐仓未实现盈亏
    #[serde(deserialize_with = "de_empty_str_to_default")]
    iso_upl: Decimal,
    imr: String,
    mmr: String,
}

impl CurrencyBalance {
    /// okx的现货余额接口包含每种现货当前价格，可以转换成"虚拟的多仓"，建议还是拉取历史订单成交记录推算出当前现货的平均持仓价格
    pub fn position(self) -> Position {
        assert!(self.ccy != USDT);
        Position {
            exchange: Exchange::OkxSpot,
            symbol: Symbol::new(&self.ccy),
            position_side: PosSide::Long,
            leverage: 1,
            entry_price: self.eq_usd.checked_div(self.cash_bal).unwrap_or_default(),
            position_amt: self.cash_bal,
            ..Default::default()
        }
    }
}

/// 保证金模式
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum MgnMode {
    /// 全仓
    Cross,
    /// 逐仓
    Isolated,
}

#[cfg(test)]
#[allow(dead_code)]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeverageInfoReq {
    inst_id: InstFamily,
    mgn_mode: MgnMode,
}
#[cfg(test)]
impl LeverageInfoReq {
    #[allow(dead_code)]
    pub fn new(inst_id: InstFamily, mgn_mode: MgnMode) -> Self {
        Self { inst_id, mgn_mode }
    }
}
#[cfg(test)]
#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LeverageInfo {
    inst_id: InstId,
    mgn_mode: MgnMode,
    pos_side: OkxPosSide,
    #[serde(deserialize_with = "de_from_str")]
    pub lever: u8,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountConfigRsp {
    #[serde(deserialize_with = "de_from_str")]
    pub uid: u64,
    /// 母账号uid，如果 uid = mainUid，代表当前账号为母账户
    #[serde(deserialize_with = "de_from_str")]
    pub main_uid: u64,
    pub pos_mode: PosMode,
    /// 单币种保证金模式
    pub acct_lv: MarginType,
    /// 自动借币
    pub auto_loan: bool,
    /// vip等级
    pub level: String,
    ip: String,
    /// 当前请求的 API key权限
    perm: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PosMode {
    /// 双向持仓
    LongShortMode,
    /// 单向持仓
    NetMode,
}

/// 账户层级
#[derive(Deserialize, Debug)]
pub enum MarginType {
    /// 简单模式只支持现货
    #[serde(rename = "1")]
    Simple,
    /// 单币种保证金模式，因为我们只做u本位策略，所以所有ok账号都用这种交易模式
    /// 后两种保证金模式保证金率和风险控制太复杂故不考虑
    #[serde(rename = "2")]
    SingleCcy,
    /// 跨币种保证金模式，合约/现货可用btc当保证金，现货可自动借币开空(负数余额)
    #[serde(rename = "3")]
    CrossCcy,
    /// 组合保证金模式
    #[serde(rename = "4")]
    Combine,
}

/// 交易模式
#[derive(Serialize, Deserialize, PartialEq, Default, Debug, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum TdMode {
    // 保证金模式-全仓
    #[default]
    Cross,
    // 保证金模式-逐仓
    Isolated,
    // 非保证金
    Cash,
    // 现货逐仓(仅适用于现货带单)
    SpotIsolated,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "snake_case")]
pub enum OrdType {
    Limit,
    Market,
    /// maker only
    PostOnly,
    /// 全部成交或立即取消
    Fok,
    /// 立即成交并取消剩余未成交部分
    Ioc,
    /// 市价委托立即成交并取消剩余（仅适用交割、永续）
    #[default]
    OptimalLimitIoc,
}

impl From<&Order> for OrdType {
    fn from(v: &Order) -> Self {
        match (v.typ, v.time_in_force) {
            (OrderType::Limit, TimeInForce::GTC) => Self::Limit,
            (OrderType::Limit, TimeInForce::IOC) => Self::Ioc,
            (OrderType::Limit, TimeInForce::FOK) => Self::Fok,
            (OrderType::Limit, TimeInForce::MakerOnly) => Self::PostOnly,
            (OrderType::Market, TimeInForce::GTC) => panic!("market order not support gtc"),
            (OrderType::Market, TimeInForce::IOC) => Self::Market,
            (OrderType::Market, TimeInForce::FOK) => Self::Market,
            (OrderType::Market, TimeInForce::MakerOnly) => unreachable!(),
        }
    }
}

impl Into<(OrderType, TimeInForce)> for OrdType {
    fn into(self) -> (OrderType, TimeInForce) {
        match self {
            Self::Limit => (OrderType::Limit, TimeInForce::GTC),
            Self::Ioc => (OrderType::Limit, TimeInForce::IOC),
            Self::Fok => (OrderType::Limit, TimeInForce::FOK),
            Self::PostOnly => (OrderType::Limit, TimeInForce::MakerOnly),
            Self::Market => (OrderType::Market, TimeInForce::IOC),
            Self::OptimalLimitIoc => unreachable!(),
        }
    }
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct OrderReq {
    pub inst_id: InstId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cl_ord_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pos_side: Option<OkxPosSide>,
    pub side: Side,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub px: Option<Decimal>,
    pub sz: Decimal,
    /// 市价单委托数量sz的单位，仅适用于币币市价订单
    /// base_ccy: 交易货币 ；quote_ccy：计价货币
    /// 买单默认quote_ccy， 卖单默认base_ccy
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tgt_ccy: Option<&'static str>,
    /// 自动借币/自动还币
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick_mgn_type: Option<&'static str>,
    pub ord_type: OrdType,
    pub td_mode: TdMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    reduce_only: Option<bool>,
}

impl OrderReq {
    pub fn new(
        v: &Order,
        inst_type: InstType,
        is_dual_side: bool,
        is_cross: bool,
    ) -> Result<Self, Error> {
        let inst_id = InstId {
            family: v.symbol.clone().into(),
            typ: inst_type,
        };

        let mul = inst_id.multiplier();
        let sz = v.amount / mul;

        let mut params = Self {
            inst_id,
            cl_ord_id: v.custom_order_id.clone(),
            side: v.side,

            pos_side: None,
            sz,

            px: if v.price.unwrap_or(Decimal::ZERO).is_zero() {
                None
            } else {
                Some(v.price.unwrap_or(Decimal::ZERO))
            },
            ord_type: v.into(),
            td_mode: if is_cross {
                TdMode::Cross
            } else {
                TdMode::Isolated
            },
            ..Default::default()
        };

        match inst_type {
            InstType::Swap => {
                // 24年03月14日合约下单数量精度改动公告，某些合约张数最小数量从1张改成0.1张，例如实盘BTC即将改成0.1张合约也就是0.001BTC，模拟盘(如ETC)提前上线改动
                // if !sz.is_integer() {
                if is_dual_side {
                    params.pos_side = Some(v.position_side.into());
                }
                params.reduce_only = if !v.reduce_only {
                    None
                } else {
                    Some(v.reduce_only)
                };
            }
            InstType::Spot => {
                params.td_mode = TdMode::Cash;
                if matches!(params.ord_type, OrdType::Market) && params.side == Side::Buy {
                    // 当币币杠杆以市价买入时，默认指计价货币的数量。
                    params.tgt_ccy = Some("base_ccy");
                }
                // 跨币种保证金模式下才能现货自动借币开空仓
                // params.quick_mgn_type = Some("auto_borrow");
            }
            InstType::Margin => {
                // 币币杠杆不支持tgtCcy参数
            }
            _ => todo!("{inst_type:?}"),
        }
        Ok(params)
    }
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderRsp {
    pub ord_id: String,
    pub cl_ord_id: String,
    pub ts: String,
    // tag: String,
    s_code: String,
    s_msg: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CancelOrderParams {
    pub ord_id: String,
    pub inst_id: InstId,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AmendOrderParams {
    pub ord_id: String,
    pub inst_id: InstId,
    pub new_px: Decimal,
    pub new_sz: Decimal,
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TradeRateRsp {
    inst_type: InstType,
    level: String,
    // 正数，代表是返佣的费率；负数，代表平台扣除的费率。

    // 市场制造者费率
    #[serde(deserialize_with = "de_empty_str_to_default")]
    maker_u: Decimal,
    /// USDT 合约吃单手续费率，仅适用于交割/永续
    #[serde(deserialize_with = "de_empty_str_to_default")]
    taker_u: Decimal,

    #[serde(deserialize_with = "de_empty_str_to_default")]
    #[serde(rename = "makerUSDC")]
    maker_usdc: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    #[serde(rename = "takerUSDC")]
    taker_usdc: Decimal,

    /// 币币/杠杠/币本位合约
    #[serde(deserialize_with = "de_empty_str_to_default")]
    maker: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    taker: Decimal,
}

// TODO 支持 USDC合约和币本位合约的费率查询
impl Into<CommissionRate> for TradeRateRsp {
    fn into(self) -> CommissionRate {
        let (maker_fee, taker_fee) = if matches!(self.inst_type, InstType::Spot | InstType::Margin)
        {
            (self.maker.neg(), self.taker.neg())
        } else {
            (self.maker_u.neg(), self.taker_u.neg())
        };
        debug_assert!(taker_fee > Decimal::ZERO);
        CommissionRate {
            symbol: Default::default(),
            maker_commission_rate: maker_fee,
            taker_commission_rate: taker_fee,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderDetailReq {
    pub ord_id: String,
    pub inst_id: InstId,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "snake_case")]
pub enum OkxOrderState {
    Live,
    PartiallyFilled,
    Filled,
    Canceled,
    NmpCanceled,
}

impl Into<OrderState> for OkxOrderState {
    fn into(self) -> OrderState {
        match self {
            OkxOrderState::Live => OrderState::New,
            OkxOrderState::PartiallyFilled => OrderState::PartiallyFilled,
            OkxOrderState::Filled => OrderState::Filled,
            OkxOrderState::Canceled => OrderState::Cancelled,
            OkxOrderState::NmpCanceled => OrderState::Cancelled,
        }
    }
}

impl Into<ExecutionType> for OkxOrderState {
    fn into(self) -> ExecutionType {
        match self {
            OkxOrderState::Live => ExecutionType::New,
            OkxOrderState::PartiallyFilled => ExecutionType::Trade,
            OkxOrderState::Filled => ExecutionType::Trade,
            OkxOrderState::Canceled => ExecutionType::Canceled,
            OkxOrderState::NmpCanceled => ExecutionType::Canceled,
        }
    }
}

/*
print(set(rest_order.keys())-set(ws_order.keys()))
{'cancelSourceReason'}

print(set(ws_order.keys())-set(rest_order.keys()))
{'fillPxUsd', 'fillMarkPx', 'fillPxVol', 'execType', 'code', 'fillFwdPx', 'fillPnl', 'fillNotionalUsd', 'amendResult', 'lastPx', 'amendSource', 'reqId', 'fillMarkVol', 'fillFee', 'fillFeeCcy', 'msg', 'notionalUsd'}
*/
#[allow(dead_code)]
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OkxOrder {
    /// 合约ID，如 "BTC-USD-200329"
    inst_id: InstId,
    inst_type: InstType,
    /// 订单ID
    ord_id: String,
    /// 客户端订单ID
    cl_ord_id: Option<String>,

    // 价格
    #[serde(deserialize_with = "de_empty_str_to_default")]
    px: Decimal,

    // 数量
    sz: Decimal,

    // 订单类型，如 "limit"
    ord_type: OrdType,

    // 交易方向，如 "buy"
    side: Side,

    // 仓位方向，如 "long" 现货为空字符串
    #[serde(deserialize_with = "de_empty_str_to_default")]
    pos_side: OkxPosSide,

    // 状态，如 "live"
    state: OkxOrderState,
    /// 订单种类 例如强制平仓订单
    category: OrderCategory,
    /// 订单取消来源的对应具体原因
    #[serde(default)]
    cancel_source_reason: String,

    // 手续费
    fee: Decimal,
    fee_ccy: String,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    rebate: Decimal,
    rebate_ccy: String,

    /// 最新成交价格
    #[serde(deserialize_with = "de_empty_str_to_default")]
    fill_px: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    fill_sz: Decimal,
    trade_id: String,
    /// 累计成交数量
    acc_fill_sz: Decimal,
    /// 平均成交价格
    #[serde(deserialize_with = "de_empty_str_to_default")]
    avg_px: Decimal,
    /// ws only field
    fill_pnl: Option<Decimal>,
    /// ws only field
    fill_notional_usd: Option<String>,
    /// ws only field
    /// 订单上次成交是否为maker
    // #[serde(deserialize_with = "de_empty_str_to_none")]
    // exec_type: Option<TradeExecType>,

    // 是否只减仓
    #[serde(deserialize_with = "de_from_str")]
    reduce_only: bool,

    // 创建时间
    #[serde(deserialize_with = "de_from_str")]
    c_time: u64,
    #[serde(deserialize_with = "de_from_str")]
    pub u_time: u64,
}

impl Into<Order> for OkxOrder {
    fn into(self) -> Order {
        let mul = self.inst_id.multiplier();
        let (typ, time_in_force) = self.ord_type.into();
        let price = if self.px.is_zero() {
            self.avg_px
        } else {
            self.px
        };
        debug_assert!(self.fill_sz >= Decimal::ZERO);
        Order {
            exchange: self.inst_id.exchange(),
            order_id: self.ord_id,
            custom_order_id: self.cl_ord_id,
            state: self.state.into(),
            symbol: self.inst_id.into(),
            position_side: self.pos_side.to_pos_side(self.sz.is_sign_positive()),
            side: self.side,
            typ,
            time_in_force,
            price: Some(price),
            amount: self.sz * mul,
            filled_amount: self.acc_fill_sz * mul,
            avg_price: self.avg_px,
            last_price: self.fill_px,
            last_amount: self.fill_sz * mul,
            pnl: self.fill_pnl.unwrap_or_default(),
            fee: -self.fee,
            fee_ccy: self.fee_ccy,
            reduce_only: self.reduce_only,
            ..Default::default()
        }
    }
}

impl OkxOrder {
    pub(crate) fn execution(self) -> Execution {
        let mul = self.inst_id.multiplier();
        Execution {
            time_ms: self.u_time,
            local_time_ms: common::time_ms(),
            exchange: self.inst_id.exchange(),
            symbol: self.inst_id.into(),
            execution_type: if self.category.is_liquidation() {
                ExecutionType::Calculated
            } else {
                self.state.into()
            },
            last_price: self.fill_px,
            last_amount: self.fill_sz * mul,
            order_id: self.ord_id,
            custom_order_id: self.cl_ord_id.unwrap_or_default(),
            filled_amount: self.acc_fill_sz * mul,
            average_price: self.avg_px,
            side: None,
            fee: None,
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "snake_case")]
pub enum OrderCategory {
    Normal,
    Twap,
    Adl,
    FullLiquidation,
    PartialLiquidation,
    Delivery,
    Ddh,
}

impl OrderCategory {
    fn is_liquidation(&self) -> bool {
        matches!(
            self,
            Self::Adl | Self::FullLiquidation | Self::PartialLiquidation
        )
    }
}

#[derive(Deserialize, Clone, Debug)]
#[allow(dead_code)]
pub enum TradeExecType {
    #[serde(rename = "M")]
    Maker,
    #[serde(rename = "T")]
    Taker,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PosTier {
    /// okx 仓位挡位里面杠杠倍率可能是小数
    #[serde(deserialize_with = "de_from_str")]
    pub max_lever: Decimal,
    pub max_sz: Decimal,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetLeverage {
    pub inst_id: InstId,
    pub lever: String,
    pub mgn_mode: MgnMode,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetDualSide {
    pub pos_mode: PosMode,
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum WsEvent {
    Subscribe,
    Unsubscribe,
    Login,
    Error,
    /// 订阅每个私有 WebSocket 频道的最大连接数为 20 个
    /// 当链接数量有更新时，平台将向有订阅该频道的 WebSocket 连接发channel-conn-count的消息同步链接数量
    /// 当超出限制时，一般最新订阅的链接会收到拒绝。用户会先收到平时的订阅成功信息然后收到channel-conn-count-error消息
    #[serde(rename = "channel-conn-count")]
    ConnCount,
    #[serde(rename = "channel-conn-count-error")]
    ConnCountError,
}

#[derive(Serialize)]
pub struct WsLoginParams {
    pub op: WsEvent,
    pub args: [WsLoginArg; 1],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WsLoginArg {
    pub api_key: String,
    pub passphrase: String,
    pub timestamp: String,
    pub sign: String,
}

impl WsLoginParams {
    pub fn new(conf: &ExConfig) -> Self {
        let time = common::time().to_string();
        let sign = ex_core::rest_gen_sign(
            "GET",
            "",
            "/users/self/verify",
            "",
            "",
            &time,
            conf.secret.as_bytes(),
        );
        let arg = WsLoginArg {
            api_key: conf.key.clone(),
            passphrase: conf.passphrase.clone(),
            timestamp: time,
            sign,
        };
        Self {
            op: WsEvent::Login,
            args: [arg],
        }
    }
}

#[derive(Deserialize)]
pub struct ServerTimeRsp {
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub ts: u64,
}

#[derive(Deserialize)]
pub struct InterestRateLoanRsp {
    pub basic: Vec<BasicLoanItem>,
}

#[derive(Deserialize)]
pub struct BasicLoanItem {
    ccy: String,
    quota: Decimal,
    rate: Decimal,
}

impl Into<InterestRate> for BasicLoanItem {
    fn into(self) -> InterestRate {
        InterestRate {
            current: self.ccy,
            daily_interest_rate: self.rate,
            quota: self.quota,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WsBalAndPos {
    // p_time: String,
    #[allow(dead_code)]
    event_type: String,
    // bal_data: Vec<BalData>,
    pub pos_data: Vec<PosData>, // trades:
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct BalData {
    ccy: String,
    /// 可用余额+仓位保证金
    cash_bal: Decimal,
    // u_time: String
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PosData {
    // pos_id: String,
    // trade_id: String,
    inst_id: InstId,
    // inst_type: InstType,
    // mgn_mode: MgnMode,
    pos_side: OkxPosSide,
    pos: Decimal,
    // ccy: String,
    // pos_ccy: String
    avg_px: Decimal, // u_time: String
}

impl From<PosData> for Position {
    fn from(v: PosData) -> Self {
        let mul = v.inst_id.multiplier();
        Self {
            exchange: v.inst_id.typ.exchange(),
            symbol: v.inst_id.into(),
            entry_price: v.avg_px,
            position_amt: v.pos.abs() * mul,
            position_side: v.pos_side.to_pos_side(v.pos.is_sign_positive()),
            // isolated: v.mgn_mode == MgnMode::Isolated,
            ..Default::default()
        }
    }
}

fn de_empty_str_to_none<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let s = Option::<String>::deserialize(deserializer)?;
    match s {
        Some(s) if s.is_empty() => Ok(None),
        Some(s) => serde_plain::from_str(&s).map_err(serde::de::Error::custom),
        None => Ok(None),
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DepthUpdateRsp {
    pub asks: Vec<[Decimal; 4]>,
    pub bids: Vec<[Decimal; 4]>,
    #[serde(deserialize_with = "de_from_str")]
    pub ts: u64,
    pub prev_seq_id: i64,
    pub seq_id: i64,
}

impl DepthUpdateRsp {
    pub fn try_to_order_book(self, exchange: Exchange, symbol: Symbol) -> Result<OrderBook, Error> {
        let mul = MULTIPLIER_CACHE.get(&symbol.base).ok_or_else(|| {
            Error::new(&format!(
                "Okx ws depth rsp missing multiplier for symbol: {}",
                symbol
            ))
        })?;
        let asks = self
            .asks
            .into_iter()
            .map(|[price, qty, ..]| (price, qty * mul))
            .collect();
        let bids = self
            .bids
            .into_iter()
            .map(|[price, qty, ..]| (price, qty * mul))
            .collect();

        Ok(OrderBook {
            exchange,
            symbol,
            time_ms: self.ts,
            asks,
            bids,
        })
    }
}

#[derive(Default)]
pub struct LocalOrderBook {
    pub order_book: OrderBook,
    pub prev_seq_id: i64,
}

impl LocalOrderBook {
    pub fn update(
        &mut self,
        action: &str,
        update: DepthUpdateRsp,
        exchange: Exchange,
        symbol: Symbol,
    ) -> Result<Option<OrderBook>, Error> {
        match action {
            "snapshot" => {
                self.order_book = update.try_to_order_book(exchange, symbol)?;
            }
            "update" => {
                self.order_book_update(update)?;
            }
            _ => unreachable!(),
        }
        Ok(Some(self.order_book.clone()))
    }

    fn order_book_update(&mut self, update: DepthUpdateRsp) -> Result<(), Error> {
        if self.prev_seq_id != 0 && update.prev_seq_id != self.prev_seq_id {
            return Err(Error::new(&format!(
                "Okx ws depth rsp prev_seq_id not matched rsp: {}, pre: {}",
                update.prev_seq_id, self.prev_seq_id
            )));
        }
        self.prev_seq_id = update.seq_id;
        let symbol = &self.order_book.symbol;
        let mul = MULTIPLIER_CACHE.get(&symbol.base).ok_or_else(|| {
            Error::new(&format!(
                "Okx ws depth rsp missing multiplier for symbol: {}",
                symbol
            ))
        })?;

        let asks = update
            .asks
            .into_iter()
            .map(|[price, qty, ..]| (price, qty * mul))
            .collect();
        let bids = update
            .bids
            .into_iter()
            .map(|[price, qty, ..]| (price, qty * mul))
            .collect();

        self.order_book.update(asks, bids);

        Ok(())
    }
}
#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawalReq {
    pub ccy: String,
    pub amt: Decimal,
    pub dest: String,
    pub to_addr: String,
    pub chain: String,
    pub fee: Decimal,
}

impl From<Withdraw> for WithdrawalReq {
    fn from(value: Withdraw) -> Self {
        Self {
            ccy: value.coin,
            amt: value.amount,
            dest: "4".to_string(),
            to_addr: value.address,
            chain: match value.network {
                Chain::TRX => "USDT-TRC20".to_string(),
                _ => {
                    unimplemented!()
                }
            },
            fee: Decimal::ONE,
        }
    }
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawRspData {
    pub wd_id: String,
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct OkxWithdrawRsp {
    pub data: Vec<WithdrawRspData>,
}
