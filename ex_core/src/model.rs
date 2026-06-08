use rand::Rng;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::fmt::{self, Formatter};

use crate::{TriggerAction, TriggerPrice};

pub type OrderId<'a> = &'a str;

#[derive(Deserialize)]
pub struct RawValue(sonic_rs::OwnedLazyValue);

impl RawValue {
    #[inline(always)]
    pub fn get(&self) -> &str {
        self.0.as_raw_str()
    }
}

impl Default for RawValue {
    fn default() -> Self {
        Self(sonic_rs::LazyValue::default().into())
    }
}

impl std::fmt::Display for RawValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.as_raw_str())
    }
}

impl std::fmt::Debug for RawValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.as_raw_str())
    }
}

// serde_json和sonic的RawValue互相不兼容，LazyValue被serde_json反序列化也会报错
#[test]
fn test_raw_value_deserialize() {
    #[derive(Deserialize, Debug)]
    struct Sonic {
        data: sonic_rs::OwnedLazyValue,
    }
    let json = r#"{"data":{"asks":[],"bids":[],"exchange":"OkxSwap"}}"#;
    serde_json::from_str::<Sonic>(json).unwrap_err();
    assert!(sonic_rs::from_str::<Sonic>(json)
        .unwrap()
        .data
        .as_raw_str()
        .contains("Okx"));
}

pub const USDT: &str = "USDT";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Exchange {
    #[default]
    BinanceSwap,
    BinancePm,
    XtSwap,
    GateSwap,
    OkxSwap,
    OkxFutures,
    OkxSpot,
    OkxMargin,
    OkxOption,
    DydxSwap,
    BitgetSwap,
    BitgetSpot,
    KucoinSwap,
    HuobiSpot,
    KucoinSpot,
    CoinexSwap,
    HuobiSwap,
    MexcSwap,
    BybitSwap,
    BinanceSpot,
    CoinexSpot,
    GateSpot,
    BybitSpot,
    MexcSpot,
    BitmexSwap,
    BitmexSpot,
    CoinWSpot,
    PhemexSwap,
    PhemexSpot,
    Aevo,
}

impl std::fmt::Display for Exchange {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        format!("{self:?}").fmt(f)
    }
}

impl std::str::FromStr for Exchange {
    type Err = serde_plain::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        serde_plain::from_str(s)
    }
}

/// Exchange config
#[derive(Default, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ExConfig {
    pub key: String,
    pub secret: String,
    #[serde(default)]
    pub passphrase: String,
    #[serde(default)]
    pub cookie: Option<String>,

    // for AEVO
    pub account: Option<String>,
    pub signing_key: Option<String>,

    #[serde(default)]
    pub is_colo: bool,
    #[serde(default)]
    pub is_testnet: bool,
    #[serde(default)]
    pub is_unified: bool,

    #[serde(default)]
    pub is_vip: Option<bool>,
    //for phemex
    pub proxy: Option<String>,

    // for bitget
    pub terminal_code: Option<String>,
}

#[derive(Default, Serialize, Deserialize, Clone, Debug)]
pub struct ExAndConfig {
    // 中控上该字段叫 exchange_name
    #[serde(alias = "exchange", alias = "exchange_name")]
    pub ex: Exchange,
    #[serde(flatten)]
    #[serde(alias = "apikey_data")]
    pub config: ExConfig,
}

impl Exchange {
    pub fn is_spot(self) -> bool {
        matches!(
            self,
            Self::BinanceSpot
                | Self::OkxSpot
                | Self::CoinexSpot
                | Self::KucoinSpot
                | Self::GateSpot
                | Self::BitgetSpot
                | Self::HuobiSpot
        )
    }

    pub fn to_spot(self) -> Self {
        match self {
            Self::OkxSwap
            | Self::OkxSpot
            | Self::OkxFutures
            | Self::OkxMargin
            | Self::OkxOption => Self::OkxSpot,
            Self::BinanceSpot | Self::BinanceSwap | Self::BinancePm => Self::BinanceSpot,
            Self::XtSwap => unimplemented!("xt spot unsupported yet"),
            Self::CoinexSpot | Self::CoinexSwap => Self::CoinexSpot,
            Self::KucoinSpot | Self::KucoinSwap => Self::KucoinSpot,
            Self::GateSwap | Self::GateSpot => Self::GateSpot,
            Self::HuobiSwap | Self::HuobiSpot => Self::HuobiSpot,
            Self::BybitSwap | Self::BybitSpot => Self::BybitSpot,
            Self::MexcSwap | Self::MexcSpot => Self::MexcSpot,
            Self::BitgetSwap | Self::BitgetSpot => Self::BitgetSpot,
            Self::BitmexSwap | Self::BitmexSpot => Self::BitmexSpot,
            Self::CoinWSpot => Self::CoinWSpot,
            Self::DydxSwap => unreachable!("dydx spot unsupported"),
            Self::Aevo => unreachable!("aevo spot unsupported"),
            Self::PhemexSwap | Self::PhemexSpot => Self::PhemexSpot,
        }
    }

    pub fn to_swap(self) -> Self {
        match self {
            Self::OkxSwap
            | Self::OkxSpot
            | Self::OkxFutures
            | Self::OkxMargin
            | Self::OkxOption => Self::OkxSwap,
            Self::BinanceSpot | Self::BinanceSwap | Self::BinancePm => Self::BinanceSwap,
            Self::XtSwap => Self::XtSwap,
            Self::CoinexSpot | Self::CoinexSwap => Self::CoinexSwap,
            Self::KucoinSpot | Self::KucoinSwap => Self::KucoinSwap,
            Self::GateSwap | Self::GateSpot => Self::GateSwap,
            Self::HuobiSwap | Self::HuobiSpot => Self::HuobiSwap,
            Self::BybitSwap | Self::BybitSpot => Self::BybitSwap,
            Self::MexcSwap | Self::MexcSpot => Self::MexcSwap,
            Self::BitgetSwap | Self::BitgetSpot => Self::BitgetSwap,
            Self::DydxSwap => Self::DydxSwap,
            Self::BitmexSwap | Self::BitmexSpot => Self::BitmexSwap,
            Self::CoinWSpot => unreachable!("coinw swap unsupported"),
            Self::Aevo => Self::Aevo,
            Self::PhemexSwap | Self::PhemexSpot => Self::PhemexSwap,
        }
    }

    pub fn iter() -> [Exchange; 22] {
        [
            Exchange::BinanceSwap,
            Exchange::BinancePm,
            Exchange::XtSwap,
            Exchange::GateSwap,
            Exchange::OkxSwap,
            Exchange::OkxFutures,
            Exchange::OkxSpot,
            Exchange::OkxMargin,
            Exchange::OkxOption,
            Exchange::DydxSwap,
            Exchange::BitgetSwap,
            Exchange::BitgetSpot,
            Exchange::KucoinSwap,
            Exchange::KucoinSpot,
            Exchange::CoinexSwap,
            Exchange::HuobiSwap,
            Exchange::HuobiSpot,
            Exchange::MexcSwap,
            Exchange::BybitSwap,
            Exchange::BinanceSpot,
            Exchange::CoinexSpot,
            Exchange::Aevo,
        ]
    }

    pub fn supported_client_id(self) -> bool {
        !matches!(self, Exchange::Aevo)
    }

    pub fn create_client_id(self, secret: Option<u64>) -> String {
        match self {
            Exchange::Aevo => secret
                .map(|s| format!("AEVO_{s}"))
                .unwrap_or_else(|| format!("AEVO_{}", random_suffix_datetime(27))),
            Exchange::BinanceSwap => secret
                .map(|s| format!("BN_{s}"))
                .unwrap_or_else(|| format!("BN_{}", random_suffix_datetime(29))),
            Exchange::XtSwap => secret
                // XT futures `/future/trade/v1/order/create` rejects '_' in `clientOrderId`.
                // Keep it strictly alphanumeric and within 32 chars.
                .map(|s| format!("XT{s}"))
                .unwrap_or_else(|| format!("XT{}", random_suffix_datetime(30))),
            Exchange::CoinexSwap => secret
                .map(|s| format!("CX_{s}"))
                .unwrap_or_else(|| format!("CX_{}", random_suffix_datetime(29))),
            Exchange::GateSwap => secret
                .map(|s| format!("t-{s}"))
                .unwrap_or_else(|| format!("t-{}", random_suffix_datetime(28))),
            Exchange::OkxSwap | Exchange::OkxSpot => secret
                .map(|s| format!("OK{s}"))
                .unwrap_or_else(|| format!("OK{}", random_suffix_datetime(30))),
            Exchange::HuobiSwap | Exchange::HuobiSpot => secret
                .unwrap_or_else(|| rand::thread_rng().gen_range(1..=i64::MAX) as u64)
                .to_string(),
            Exchange::BitgetSwap | Exchange::BitgetSpot => secret
                .map(|s| format!("BG_{s}"))
                .unwrap_or_else(|| format!("BG_{}", random_suffix_datetime(29))),
            Exchange::PhemexSwap => secret
                .map(|s| format!("PMX_{s}"))
                .unwrap_or_else(|| format!("PMX_{}", random_suffix_datetime(29))),
            Exchange::BybitSpot | Exchange::BybitSwap => secret
                .map(|s| format!("Byb_{s}"))
                .unwrap_or_else(|| format!("Byb__{}", random_suffix_datetime(29))),
            _ => unimplemented!("{self} not impl create_client_id"),
        }
    }
}

fn random_suffix_datetime(len: usize) -> String {
    const FORMAT: &[time::format_description::FormatItem<'_>] =
        time::macros::format_description!("[year repr:last_two][month][day][hour][minute][second]");

    if len == 0 {
        return "".to_string();
    }

    let dt = time::OffsetDateTime::now_utc().format(&FORMAT).unwrap();
    #[allow(clippy::comparison_chain)]
    if len > dt.len() {
        let len = len - dt.len();
        let rng = rand::thread_rng();

        dt + &rng
            .sample_iter(&rand::distributions::Alphanumeric)
            .take(len)
            .map(char::from)
            .collect::<String>()
    } else if len < dt.len() {
        dt[..len].to_string()
    } else {
        dt
    }
}

pub const QUOTE_LEN: usize = USDT.len();

/// e.g. BTC_USDT consist of uppercase letters only
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Symbol {
    /// `base` should consist of uppercase letters only
    pub base: String,
    /// e.g USDT, BUSD
    pub quote: QuoteCcy,
}

impl Serialize for Symbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
/// e.g. BTC_USDT -> base:BTC,quote:USDT
impl<'de> Deserialize<'de> for Symbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        let len = symbol.len();
        #[cfg(debug_assertions)]
        {
            if len <= QUOTE_LEN {
                panic!("{symbol}");
            }
        }
        // TODO 支持 gate 交割合约
        let mut mid = len - QUOTE_LEN;
        if symbol.as_bytes()[mid] == b'_' {
            mid = len - "USD".len();
        }
        let (base, quote) = unsafe {
            (
                symbol.get_unchecked(0..mid - 1),
                symbol.get_unchecked(mid..len),
            )
        };
        let quote = serde_plain::from_str(quote).unwrap_or(QuoteCcy::Other);
        Ok(Self {
            base: base.to_string(),
            quote,
        })
    }
}

impl std::fmt::Debug for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}_{}", self.base, self.quote)
    }
}
impl std::fmt::Display for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}_{}", self.base, self.quote)
    }
}
impl Default for Symbol {
    fn default() -> Self {
        Self::new("BTC")
    }
}
impl Symbol {
    pub fn new(base: &str) -> Self {
        Self {
            base: base.to_string(),
            quote: QuoteCcy::USDT,
        }
    }
}

impl From<&str> for Symbol {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl std::str::FromStr for Symbol {
    type Err = serde_plain::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        serde_plain::from_str(s)
    }
}

/// quote in symbol
#[derive(Serialize, Deserialize, Copy, Clone, PartialEq, Eq, Hash, Default, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum QuoteCcy {
    #[default]
    USDT,
    USDC,
    /// 币本位合约
    USD,
    BTC,
    ETH,
    EUR,
    /// binance
    BUSD,
    FDUSD,
    DAI,
    /// bybit_spot
    BRZ,
    ///bybit_spot
    BRL,
    ///bybit_spot
    USDE,
    ///bybit_spot
    PLN,
    ///bybit_spot
    TRY,
    ///bybit_spot
    XRP,
    AUD,
    ACS,
    BIT,
    ADA,
    TUSD,
    MNT,
    ACH,
    AGLD,
    ZEC,
    TFUEL,
    /// quote解析失败或者交割合约
    Other,
}

impl std::fmt::Display for QuoteCcy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", serde_plain::to_string(self).unwrap())
    }
}
impl QuoteCcy {
    pub fn is_usdt(self) -> bool {
        matches!(self, Self::USDT)
    }
}
impl std::str::FromStr for QuoteCcy {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "USDC" => Ok(QuoteCcy::USDC),
            "USDT" => Ok(QuoteCcy::USDT),
            // 币本位合约
            "USD" => Ok(QuoteCcy::USD),
            "BTC" => Ok(QuoteCcy::BTC),
            "ETH" => Ok(QuoteCcy::ETH),
            "EUR" => Ok(QuoteCcy::EUR),
            // binance
            "BUSD" => Ok(QuoteCcy::BUSD),
            "FDUSD" => Ok(QuoteCcy::FDUSD),
            // quote解析失败或者交割合约
            _ => Err(()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Asset {
    /// 资产 e.g. BUSD
    pub asset: String,
    /// 总余额+浮动盈亏
    pub balance: Decimal,
    /// 可用余额
    /// (official doc: "The balance that can be withdrawn or transferred or used on spot trading")
    pub available_balance: Decimal,
    /// 冻结余额
    pub frozen_balance: Decimal,
    /// 浮动盈亏
    pub unrealized_pnl: Decimal,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Account {
    pub exchange: Exchange,

    /// USDT asset
    /// 总余额+浮动盈亏
    pub balance: Decimal,
    /// 可用余额
    pub available_balance: Decimal,
    /// 冻结余额
    pub frozen_balance: Decimal,
    /// 浮动盈亏
    pub unrealized_pnl: Decimal,
    /// 可转出额度
    pub max_withdraw: Decimal,

    /// 可用于 当作保证金的余额
    pub margin_balance: Decimal,

    /// 其他币种
    pub assets: Vec<Asset>,
}

#[derive(Default, Debug, Clone)]
pub struct Position {
    pub exchange: Exchange,
    pub symbol: Symbol,
    /// 禁止出现 PosSide::Both
    pub position_side: PosSide,
    pub leverage: u8,
    /// 平均开仓价格
    pub entry_price: Decimal,
    /// 持仓数量统一成正数且仓位方向不能是单仓
    pub position_amt: Decimal,
    pub unrealized_profit: Decimal,
    /// 标记价格
    pub mark_price: Decimal,
    /// 预计强平价格
    pub liq_price: Option<Decimal>,
    pub adl: u8,
    /// 初始保证金
    pub initial_margin: Decimal,
    /// 维持保证金
    pub maint_margin: Decimal,
    pub isolated: bool,
    /// 开仓时间(目前仅 ok/coinex/gate/dydx 支持)
    pub open_time: Option<chrono::NaiveDateTime>,
    // pub update_time: u64,
    pub tp_price: Option<Decimal>,
    pub sl_price: Option<Decimal>,
}

impl Position {
    #[inline(always)]
    pub fn notional(&self) -> Decimal {
        self.entry_price * self.position_amt.abs()
    }
}

#[derive(Default, Debug, Clone)]
pub struct DualSidePositions {
    pub long: Position,
    pub short: Position,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Market {
    pub exchange: Exchange,
    pub symbol: Symbol,
    /// 基础币 如 ETHUSDT 中，特指ETH
    pub base_asset: String,
    /// 计价币 如 ETHUSDT 中，特指USDT
    pub quote_asset: String,
    /// 价格步长(基础币)/最小价格间隔
    pub tick_size: Decimal,
    /// 最小开仓数量(基础币)
    pub amount_size: Decimal,
    /// 价格小数位
    pub price_precision: u8,
    /// 数量小数位
    pub amount_precision: u8,
    /// 数量下限, 最小数量
    pub min_qty: Decimal,
    /// 数量上限, 最大数量
    pub max_qty: Decimal,
    /// 最小名义价值(USDT)
    pub min_notional: Decimal,
    /// 最大名义价值(USDT)
    pub max_notional: Decimal,
}

impl Default for Market {
    fn default() -> Self {
        Self {
            exchange: Exchange::default(),
            symbol: Symbol::default(),
            base_asset: "BTC".to_string(),
            quote_asset: USDT.to_string(),
            tick_size: Decimal::ZERO,
            amount_size: Decimal::ZERO,
            price_precision: 0,
            amount_precision: 0,
            min_qty: Decimal::ZERO,
            max_qty: Decimal::MAX,
            min_notional: Decimal::ZERO,
            max_notional: Self::MAX_NOTIONAL,
        }
    }
}
impl Market {
    pub const MAX_NOTIONAL: Decimal = dec!(100_0000);
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PriceMatch {
    Opponent,
    Opponent5,
    Opponent10,
    Opponent20,
    Queue,
    Queue5,
    Queue10,
    Queue20,
}

#[derive(Default, Debug, Serialize)]
pub struct Ticker {
    pub symbol: Symbol,
    pub end_time: u64,
    pub high_price: Decimal,
    pub low_price: Decimal,
    pub open_price: Decimal,
    pub last_price: Decimal,
    pub volume: Decimal,
    pub quote_volume: Decimal,
    pub price_change: Decimal,
    pub price_change_percent: Decimal,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MaxPosition {
    pub max_leverage: u8,
    /// 最大持仓量/最大借币量
    pub max_sz: MaxSz,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum MaxSz {
    Amount(Decimal),
    Notional(Decimal),
}

impl Default for MaxPosition {
    fn default() -> Self {
        Self {
            max_leverage: 1,
            max_sz: MaxSz::Amount(Decimal::MAX),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum PosSide {
    #[default]
    Long,
    Short,
}

impl std::ops::Neg for PosSide {
    type Output = Self;

    fn neg(self) -> Self::Output {
        match self {
            PosSide::Long => PosSide::Short,
            PosSide::Short => PosSide::Long,
        }
    }
}

impl PosSide {
    pub fn get_open_side(&self) -> Side {
        match self {
            PosSide::Long => Side::Buy,
            PosSide::Short => Side::Sell,
        }
    }

    pub fn get_close_side(&self) -> Side {
        match self {
            PosSide::Long => Side::Sell,
            PosSide::Short => Side::Buy,
        }
    }

    /// 资金费用 费率为正，做多仓位支付做空仓位
    #[inline(always)]
    pub fn funding_rate(&self, funding_rate: Decimal) -> Decimal {
        match self {
            PosSide::Long => -funding_rate,
            PosSide::Short => funding_rate,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ForceOrder {
    pub exchange: Exchange,
    pub symbol: Symbol,
    pub side: Side,
    pub price: Decimal,
    pub avg_price: Decimal,
    pub typ: OrderType,
    pub time_in_force: TimeInForce,
    pub amount: Decimal,
    pub state: OrderState,
    pub recent_filled: Decimal,
    pub total_filled: Decimal,
    pub time_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct BookTicker {
    pub exchange: Exchange,
    pub symbol: Symbol,
    pub bid_price: Decimal,
    pub bid_qty: Decimal,
    pub ask_price: Decimal,
    pub ask_qty: Decimal,

    #[serde(rename = "rt", default)]
    pub remote_time_ms: u64,
    #[serde(rename = "lt", default)]
    pub local_time_ns: i64,
}

impl BookTicker {
    pub fn get_making_price(&self, side: Side) -> Decimal {
        match side {
            Side::Buy => self.bid_price,
            Side::Sell => self.ask_price,
        }
    }
    pub fn get_taking_price(&self, side: Side) -> Decimal {
        match side {
            Side::Buy => self.ask_price,
            Side::Sell => self.bid_price,
        }
    }

    pub fn get_taking_qty(&self, side: Side) -> Decimal {
        match side {
            Side::Buy => self.ask_qty,
            Side::Sell => self.bid_qty,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct MarkPrice {
    pub exchange: Exchange,
    pub symbol: Symbol,
    pub time_ms: u64,
    pub mark_price: Decimal,
}

#[derive(PartialEq, Debug, Clone, Default, Serialize)]
pub struct OrderBook {
    pub exchange: Exchange,
    pub symbol: Symbol,
    pub time_ms: u64,
    pub asks: Vec<(Decimal, Decimal)>,
    pub bids: Vec<(Decimal, Decimal)>,
}

impl OrderBook {
    #[inline]
    pub fn book_ticker(&self) -> ((Decimal, Decimal), (Decimal, Decimal)) {
        (self.asks[0], self.bids[0])
    }
    /// 订单簿深度增量更新(假设asks和bids有序)
    pub fn update(&mut self, asks: Vec<(Decimal, Decimal)>, bids: Vec<(Decimal, Decimal)>) {
        use std::cmp::Reverse;

        for ask in asks {
            match self.asks.binary_search_by_key(&ask.0, |x| x.0) {
                Ok(idx) => {
                    if ask.1.is_zero() {
                        // delete
                        self.asks.remove(idx);
                    } else {
                        // update
                        self.asks[idx].1 = ask.1;
                    }
                }
                Err(idx) => {
                    // insert
                    if ask.1 > Decimal::ZERO {
                        self.asks.insert(idx, ask);
                    }
                }
            }
        }
        for bid in bids {
            match self
                .bids
                .binary_search_by_key(&Reverse(bid.0), |x| Reverse(x.0))
            {
                Ok(idx) => {
                    if bid.1.is_zero() {
                        // delete
                        self.bids.remove(idx);
                    } else {
                        // update
                        self.bids[idx].1 = bid.1;
                    }
                }
                Err(idx) => {
                    // insert
                    if bid.1 > Decimal::ZERO {
                        self.bids.insert(idx, bid);
                    }
                }
            }
        }

        // check is_sorted
        debug_assert!(self.asks.windows(2).all(|w| w[0].0 <= w[1].0));
        debug_assert!(self.bids.windows(2).all(|w| w[0].0 >= w[1].0));

        debug_assert!(self.asks.iter().all(|x| x.1 > Decimal::ZERO));
        debug_assert!(self.bids.iter().all(|x| x.1 > Decimal::ZERO));
    }
}

impl From<&OrderBook> for BookTicker {
    fn from(value: &OrderBook) -> Self {
        let (ask, bid) = value.book_ticker();
        let now = common::time_ns();
        BookTicker {
            exchange: value.exchange,
            symbol: value.symbol.clone(),
            remote_time_ms: (now / 1_000_000).try_into().unwrap(),
            local_time_ns: now,
            bid_price: bid.0,
            bid_qty: bid.1,
            ask_price: ask.0,
            ask_qty: ask.1,
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CommissionRate {
    pub symbol: Symbol,
    pub maker_commission_rate: Decimal,
    pub taker_commission_rate: Decimal,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Income {
    pub exchange: Exchange,
    // 划转/提币等操作没有 symbol 的时候 symbol 为空
    pub symbol: Option<Symbol>,
    pub asset: String,
    pub income: Decimal,
    pub income_type: IncomeType,
    pub time: chrono::DateTime<chrono::Utc>,
    pub trade_id: Option<String>,
    /// 备注信息
    pub info: String,
    // tranId
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IncomeType {
    /// 已实现盈亏
    RealizedPnl,
    /// 转账
    Transfer,
    /// 手续费
    Commission,
    /// 资金费用
    FundingFee,
    /// 强平
    InsuranceClear,
    /// 推荐人返佣
    ReferralKickback,
    /// 被推荐人返佣
    CommissionRebate,

    #[default]
    Other,
}

impl std::fmt::Display for IncomeType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let s = serde_plain::to_string(self).unwrap();
        write!(f, "{}", s)
    }
}
impl std::str::FromStr for IncomeType {
    type Err = serde_plain::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        serde_plain::from_str(s)
    }
}

#[derive(Default, Copy, Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Buy,
    Sell,
}

impl std::ops::Neg for Side {
    type Output = Self;

    fn neg(self) -> Self::Output {
        match self {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        }
    }
}

#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct PlanOrder {
    pub exchange: Exchange,
    pub symbol: Symbol,

    pub side: Side,

    pub price: TriggerPrice,
    pub action: TriggerAction,

    pub amount: Decimal,
    pub position_side: PositionSide,

    pub order_id: String,
    pub custom_order_id: Option<String>,

    pub state: OrderState,
}

#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fill {
    pub price: Decimal,

    pub qty: Decimal,

    pub commission: Decimal,

    #[serde(rename = "commissionAsset")]
    pub commission_asset: String,
}

#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarginOrderResponse {
    pub symbol: Symbol,
    pub order_id: u64,
    pub client_order_id: String,
    pub transact_time: u64,
    pub price: Decimal,
    pub orig_qty: Decimal,
    pub execute_qty: Decimal,
    pub cummulative_quote_qty: Decimal,
    #[serde(rename = "UPPERCASE")]
    pub status: OrderState,
    pub time_in_force: TimeInForce,
    #[serde(rename = "type")]
    pub order_type: OrderType,
    pub side: Side,
    pub fills: Vec<Fill>,
    pub margin_buy_borrow_amount: Option<Decimal>,
    pub margin_buy_borrow_asset: Option<String>,
    pub executed_qty: Decimal,
}
#[derive(Clone, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Order {
    pub exchange: Exchange,
    pub symbol: Symbol,
    pub side: Side,
    pub price: Option<Decimal>,
    pub amount: Decimal,
    pub position_side: PosSide,
    pub reduce_only: bool,

    pub typ: OrderType,
    pub time_in_force: TimeInForce,

    pub order_id: String,
    pub custom_order_id: Option<String>,
    #[serde(default)]
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    pub user_id: u64,

    // 订单状态相关
    pub state: OrderState,

    /* 订单成交(trade)相关字段 */
    pub filled_amount: Decimal,
    pub avg_price: Decimal,
    /// 上次成交数量，必须转换成正数
    pub last_amount: Decimal,
    /// 上次成交价格
    pub last_price: Decimal,
    /// 平仓订单成交盈亏
    pub pnl: Decimal,
    /// 手续费
    pub fee: Decimal,
    /// 手续费币种
    pub fee_ccy: String,
    /// (已弃用字段)累计成交价值(usd)
    /// #[deprecated]
    pub cum_filled_amount: Decimal,

    /* 策略订单管理订单额外上下文信息相关字段 */
    /// #[deprecated]
    pub entry_price: Decimal,

    #[serde(default)]
    pub tick_ns: i64,

    #[serde(default)]
    /// 策略开始处理的时间戳
    pub stra_ns: i64,

    #[serde(default)]
    /// time before posting order
    pub trade_ns: i64,
    #[serde(default)]
    /// time after posting order
    pub posted_ns: i64,
}

pub trait AsOrder {
    fn order(&self) -> &Order;
    fn order_mut(&mut self) -> &mut Order;
}

impl AsOrder for Order {
    fn order(&self) -> &Order {
        self
    }

    fn order_mut(&mut self) -> &mut Order {
        self
    }
}

impl Order {
    pub fn timestamp_ms(&self) -> u64 {
        (self.trade_ns / 1_000_000) as u64
    }
    pub fn posted_time_ms(&self) -> u64 {
        (self.posted_ns / 1_000_000) as u64
    }
    #[inline]
    pub fn is_open(&self) -> bool {
        !self.reduce_only
    }

    #[inline]
    pub fn is_open_str(&self) -> &'static str {
        if self.is_open() {
            "开"
        } else {
            "平"
        }
    }

    pub fn unfilled_amount(&self) -> Decimal {
        self.amount - self.filled_amount
    }

    pub fn commission(&self, commission_rate: Decimal) -> Decimal {
        self.filled_amount * self.avg_price * commission_rate
    }

    pub fn pnl(&self) -> Decimal {
        if self.reduce_only {
            if self.side == Side::Buy {
                self.filled_amount * (self.entry_price - self.avg_price)
            } else {
                self.filled_amount * (self.avg_price - self.entry_price)
            }
        } else {
            Decimal::ZERO
        }
    }

    pub fn real_pos_side(&self) -> PosSide {
        match (self.reduce_only, self.side) {
            (true, Side::Buy) | (false, Side::Sell) => PosSide::Short,
            (true, Side::Sell) | (false, Side::Buy) => PosSide::Long,
        }
    }

    pub fn finished(&self) -> bool {
        matches!(
            self.state,
            OrderState::Filled | OrderState::Cancelled | OrderState::Expired
        )
    }
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub enum OrderType {
    Limit,
    #[default]
    Market,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum TimeInForce {
    #[default]
    /// 全部成交为止
    GTC,
    /// 立即成交，其余部分取消
    IOC,
    /// 全部成交否则全部撤销
    FOK,
    /// 被动挂单，不吃单
    MakerOnly,
}

impl std::str::FromStr for TimeInForce {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "GTC" => Ok(TimeInForce::GTC),
            "IOC" => Ok(TimeInForce::IOC),
            "FOK" => Ok(TimeInForce::FOK),
            "MakerOnly" => Ok(TimeInForce::MakerOnly),
            _ => Err(()),
        }
    }
}

impl std::fmt::Display for TimeInForce {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match *self {
            TimeInForce::GTC => write!(f, "GTC"),
            TimeInForce::IOC => write!(f, "IOC"),
            TimeInForce::FOK => write!(f, "FOK"),
            TimeInForce::MakerOnly => write!(f, "MakerOnly"),
        }
    }
}

#[derive(Debug, Default, PartialEq, Clone, Serialize, Deserialize)]
pub enum OrderState {
    #[default]
    PendingNew,
    New,
    PartiallyFilled,
    Filled,
    Expired,
    PendingCancel,
    Cancelled,
    PendingAmend(Box<OrderState>),
}

impl OrderState {
    pub fn is_finished(&self) -> bool {
        matches!(self, Self::Filled | Self::Cancelled | Self::Expired)
    }
}

pub type PositionSide = PosSide;

#[derive(Default, PartialEq, Clone, Serialize, Deserialize, Copy)]
pub enum ExecutionType {
    #[default]
    New,
    Canceled,
    /// 订单ADL或爆仓
    Calculated,
    Expired,
    /// 部分成交 或者 完全成交
    Trade,
    Amendment,
}

impl fmt::Debug for ExecutionType {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::New => write!(f, "下单成功"),
            Self::Canceled => write!(f, "已取消"),
            Self::Calculated => write!(f, "强平"),
            Self::Expired => write!(f, "已过期"),
            Self::Trade => write!(f, "成交"),
            Self::Amendment => write!(f, "已修改"),
        }
    }
}

#[derive(Default, PartialEq, Clone, Serialize, Deserialize)]
pub struct Execution {
    pub time_ms: u64,
    pub local_time_ms: u64,

    pub exchange: Exchange,
    pub symbol: Symbol,

    pub execution_type: ExecutionType,

    pub last_price: Decimal,
    pub last_amount: Decimal,

    pub order_id: String,
    pub custom_order_id: String,

    /// 累计成交数量
    pub filled_amount: Decimal,
    pub average_price: Decimal,
    /// 成交方向(买/卖)，部分交易所可能不提供
    #[serde(default)]
    pub side: Option<Side>,
    pub fee: Option<Fee>,
}

#[derive(Default, PartialEq, Clone, Serialize, Deserialize)]
pub struct Fee {
    pub fee: Decimal,
    /// 手续费币种
    pub fee_ccy: String,
}

impl fmt::Debug for Execution {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Execution {
            exchange,
            symbol,
            order_id,
            custom_order_id,
            filled_amount,
            average_price,
            last_price,
            last_amount,
            execution_type,
            side,
            ..
        } = self;
        fmt::Display::fmt(&format!("订单 {execution_type:?} 推送 {symbol} {exchange} ID {order_id} Custom ID {custom_order_id} 成交价格 {last_price} \
                                   成交数量 {last_amount} 平均成交价格 {average_price} 累计成交数量 {filled_amount} 成交方向 {side:?}"), f)
    }
}

#[derive(Serialize, Debug)]
pub struct Trade {
    pub exchange: Exchange,
    /// 聚合的多笔交易中最新一笔交易的成交ID，被归集的末个成交ID
    pub id: u64,
    pub time_ms: u64,
    pub symbol: Symbol,
    pub price: Decimal,
    pub amount: Decimal,
    /// 主动去适应卖方的价格而成交的 就是红色 叫外盘(is_buyer_maker=false)
    /// 主动迎合买方的价格而成交的   就是绿色 叫内盘(is_buyer_maker=true)
    pub is_buyer_maker: bool,
    /// 聚合的订单匹配数量
    pub count: u32,
}

#[derive(Serialize, Debug, Clone)]
pub struct SingleTrade {
    pub exchange: Exchange,
    pub time_ms: u64,    // 事件发生的时间戳
    pub symbol: Symbol,  // 交易对
    pub id: u64,         // 交易ID
    pub price: Decimal,  // 成交价格
    pub amount: Decimal, // 成交量
    pub trade_ms: u64,   // 成交时间
    pub is_buy: bool,    // 买卖方向，True 表示买入，False 表示卖出
    pub is_maker: bool,  // 是否是市价单，True 表示是市价单，False 表示不是市价单
}

#[derive(Debug, Default, Clone)]
pub struct Kline {
    pub start_ms: u64,
    pub end_ms: u64,
    pub high: Decimal,
    pub low: Decimal,
    pub open: Decimal,
    pub close: Decimal,
    pub volume: Decimal,
    pub turnover: Decimal,
    /// 交易次数
    pub trades: Option<u32>,
    pub buyer_taker_volume: Option<Decimal>,
    pub buyer_taker_turnover: Option<Decimal>,
    pub is_finish: Option<bool>,
}
impl Kline {
    pub fn avg_price(&self) -> Decimal {
        if self.volume.is_zero() {
            return Decimal::ZERO;
        }
        self.turnover / self.volume
    }
}

#[derive(Debug, Default, Clone)]
pub struct SyKline {
    pub exchange: Exchange,
    pub event_ms: Option<u64>,
    pub symbol: Symbol,
    pub kline: Kline,
}

pub mod order_manage {

    use super::*;
    use common::error::Error;
    use order_state_machine::ExecResult;
    use rustc_hash::FxHashMap;
    use serde::{Deserializer, Serializer};

    type Res<T> = std::result::Result<T, Error>;

    pub type FuturesOrderManage = ManageBase<Order>;

    #[derive(Default)]
    pub struct ManageBase<T> {
        orders: FxHashMap<String, T>,
    }

    impl<T: std::fmt::Debug> std::fmt::Debug for ManageBase<T> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.orders.fmt(f)
        }
    }

    impl<T: std::fmt::Debug + Default> ManageBase<T> {
        #[track_caller]
        pub fn add_order(&mut self, order_id: &str, order: T) -> Res<()> {
            if order_id.is_empty() {
                return Err(Error::new("client_order_id is_empty, add_order() caller"));
            }
            if self.orders.contains_key(order_id) {
                Err(Error::new(
                    format!("order id {} already exists", order_id).as_str(),
                ))
            } else {
                self.orders.insert(order_id.to_string(), order);
                Ok(())
            }
        }

        pub fn find_order(&mut self, order_id: &str) -> Option<&mut T> {
            self.orders.get_mut(order_id)
        }

        pub fn remove_order(&mut self, order_id: &str) -> Option<T> {
            self.orders.remove(order_id)
        }

        pub fn orders(&self) -> impl Iterator<Item = (&str, &T)> {
            self.orders.iter().map(|(k, v)| (k.as_str(), v))
        }

        pub fn mut_orders(&mut self) -> impl Iterator<Item = (&str, &mut T)> {
            self.orders.iter_mut().map(|(k, v)| (k.as_str(), v))
        }

        pub fn is_empty(&self) -> bool {
            self.orders.is_empty()
        }
    }

    impl<T: AsOrder> ManageBase<T> {
        /// If the order should be deleted, return the order as `Ok(Some(Order))`,
        /// otherwise return `Ok(None)`.
        pub fn on_execution(&mut self, order_id: &str, exec: &Execution) -> Res<Option<T>> {
            let order = self
                .orders
                .get_mut(order_id)
                .ok_or_else(|| Error::new(format!("order id {} not found", order_id).as_str()))?;

            let res = order.order_mut().exec(exec).unwrap();

            if res.should_delete() {
                Ok(self.orders.remove(order_id))
            } else {
                Ok(None)
            }
        }

        /// Accept an execution and then call the callback to handle the updated order
        /// and the execution.
        /// If the order should be deleted, return the order as `Ok(Some(Order))`,
        /// otherwise return `Ok(None)`.
        pub fn on_execution_and_then<F: FnOnce(&T, Execution, &ExecResult)>(
            &mut self,
            order_id: &str,
            exec: Execution,
            cb: F,
        ) -> Res<Option<T>> {
            let order = self
                .orders
                .get_mut(order_id)
                .ok_or_else(|| Error::new(format!("order id {} not found", order_id).as_str()))?;

            let res = order.order_mut().exec(&exec)?;
            cb(order, exec, &res);

            if res.should_delete() {
                Ok(self.orders.remove(order_id))
            } else {
                Ok(None)
            }
        }
    }

    impl<'de, T: Deserialize<'de>> Deserialize<'de> for ManageBase<T> {
        fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            let orders = FxHashMap::deserialize(deserializer)?;
            Ok(Self { orders })
        }
    }

    impl<T: Serialize> Serialize for ManageBase<T> {
        fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
        where
            S: Serializer,
        {
            self.orders.serialize(serializer)
        }
    }

    impl<T: Clone> Clone for ManageBase<T> {
        fn clone(&self) -> Self {
            Self {
                orders: self.orders.clone(),
            }
        }
    }

    pub struct OrdersVisitor<T: std::fmt::Debug + Default> {
        manage: *const ManageBase<T>,
    }

    impl<T: std::fmt::Debug + Default> OrdersVisitor<T> {
        pub fn new(manage: &ManageBase<T>) -> Self {
            Self {
                manage: manage as *const ManageBase<T>,
            }
        }

        pub fn iter_orders(&self) -> impl Iterator<Item = &T> {
            unsafe { (*self.manage).orders.values() }
        }

        pub fn find_order(&self, order_id: &str) -> Option<&T> {
            unsafe { (*self.manage).orders.get(order_id) }
        }
    }
}

pub mod order_state_machine {
    use std::cmp::Ordering;

    use super::*;
    use common::error::{Error, Res};

    #[derive(Debug, PartialEq, Clone, Copy)]
    pub enum ExecResult {
        Delete,
        Retain,
    }

    impl ExecResult {
        pub fn should_delete(&self) -> bool {
            matches!(self, ExecResult::Delete)
        }
    }

    impl Order {
        pub fn turn_pending_amend(&mut self) {
            match self.state {
                OrderState::PendingAmend(_) => {}
                _ => {
                    self.state = OrderState::PendingAmend(Box::new(self.state.clone()));
                }
            }
        }

        pub fn exec(&mut self, exec: &Execution) -> Res<ExecResult> {
            if self.order_id.is_empty() {
                self.order_id.clone_from(&exec.order_id);
            }

            // if self.after_post_ms == 0 {
            //     self.after_post_ms = time_ms();
            // }
            match self.state {
                OrderState::PendingNew => self.pending_new_exec_(exec),
                OrderState::New => self.new_exec_(exec),
                OrderState::PartiallyFilled => self.partial_filled_exec_(exec),
                OrderState::PendingCancel => self.pending_cancel_exec_(exec),
                OrderState::PendingAmend(_) => self.pending_amend_exec_(exec),
                _ => Err(Error::new(&format!("order {:?} state illegal", self))),
            }
        }

        fn _exec_trade(&mut self, exec: &Execution) -> Res<ExecResult> {
            log::debug!("order {:?} exec {:?}", self, exec);
            self.filled_amount += exec.last_amount;
            self.cum_filled_amount += exec.last_amount * exec.last_price;
            if !self.filled_amount.is_zero() {
                self.avg_price = self.cum_filled_amount / self.filled_amount;
            }
            match self.filled_amount.cmp(&self.amount) {
                Ordering::Less => {
                    self.state = OrderState::PartiallyFilled;
                    Ok(ExecResult::Retain)
                }
                Ordering::Equal => {
                    self.state = OrderState::Filled;
                    Ok(ExecResult::Delete)
                }
                Ordering::Greater => Err(Error::new(&format!(
                    "order {} filled amount {} greater than original amount {}",
                    self.order_id, self.filled_amount, self.amount
                ))),
            }
        }

        fn _exec_new(&mut self) -> Res<ExecResult> {
            log::debug!("order {:?} exec new", self);
            self.state = OrderState::New;
            Ok(ExecResult::Retain)
        }

        fn _exec_cancel(&mut self) -> Res<ExecResult> {
            log::debug!("order {:?} exec cancelled", self);
            self.state = OrderState::Cancelled;
            Ok(ExecResult::Delete)
        }

        fn _exec_expired(&mut self) -> Res<ExecResult> {
            log::debug!("order {:?} exec expired", self);
            self.state = OrderState::Expired;
            Ok(ExecResult::Delete)
        }

        fn _exec_amend(&mut self, _exec: &Execution) -> Res<ExecResult> {
            log::debug!("order {:?} exec expired", self);

            if let OrderState::PendingAmend(s) = self.state.to_owned() {
                self.state = *s;
            } else {
                log::warn!(
                    "order {:?} received Amend execution when the state is {:?}",
                    self,
                    self.state
                );
            }

            Ok(ExecResult::Retain)
        }

        fn partial_filled_exec_(&mut self, exec: &Execution) -> Res<ExecResult> {
            match exec.execution_type {
                ExecutionType::Canceled => self._exec_cancel(),
                ExecutionType::Trade => self._exec_trade(exec),
                ExecutionType::Expired => self._exec_expired(),
                ExecutionType::Amendment => self._exec_amend(exec),
                ExecutionType::Calculated => todo!(),
                _ => Err(Error::new(
                    format!("exec {:?} not supported for {:?}", exec, self).as_str(),
                )),
            }
        }

        fn pending_new_exec_(&mut self, exec: &Execution) -> Res<ExecResult> {
            match exec.execution_type {
                ExecutionType::New => self._exec_new(),
                ExecutionType::Canceled => self._exec_cancel(),
                ExecutionType::Trade => self._exec_trade(exec),
                ExecutionType::Expired => self._exec_expired(),
                ExecutionType::Calculated => todo!(),
                _ => Err(Error::new(
                    format!("exec {:?} not supported for {:?}", exec, self).as_str(),
                )),
            }
        }

        fn new_exec_(&mut self, exec: &Execution) -> Res<ExecResult> {
            match exec.execution_type {
                ExecutionType::Canceled => self._exec_cancel(),
                ExecutionType::Trade => self._exec_trade(exec),
                ExecutionType::Expired => self._exec_expired(),
                ExecutionType::Amendment => self._exec_amend(exec),
                ExecutionType::Calculated => todo!(),
                _ => Err(Error::new(
                    format!("exec {:?} not supported for {:?}", exec, self).as_str(),
                )),
            }
        }

        fn pending_cancel_exec_(&mut self, exec: &Execution) -> Res<ExecResult> {
            match exec.execution_type {
                ExecutionType::Canceled => self._exec_cancel(),
                ExecutionType::Expired => self._exec_expired(),
                ExecutionType::Trade => self._exec_trade(exec),
                _ => Err(Error::new(
                    format!("exec {:?} not supported for {:?}", exec, self).as_str(),
                )),
            }
        }

        fn pending_amend_exec_(&mut self, exec: &Execution) -> Res<ExecResult> {
            match exec.execution_type {
                ExecutionType::Canceled => self._exec_cancel(),
                ExecutionType::Trade => {
                    log::warn!("pending-amend order {:?} received Trade execution", self);
                    self._exec_trade(exec)
                }
                ExecutionType::Expired => self._exec_expired(),
                ExecutionType::Amendment => self._exec_amend(exec),
                ExecutionType::Calculated => todo!(),
                _ => Err(Error::new(
                    format!("exec {:?} not supported for {:?}", exec, self).as_str(),
                )),
            }
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Funding {
    pub exchange: Exchange,
    pub symbol: Symbol,
    pub funding_rate: Decimal,
    pub next_funding_at: chrono::NaiveDateTime,
    /// 资金费率周期: ok/gate/bn 8小时, dydx_v3 1小时
    /// 币安资金费率有的交易对不是默认的8小时结算周期要去 /fundingInfo 查询结算周期
    pub funding_interval_hours: u8,
    /// 下轮资金费率预测
    pub next_funding_predict: Option<Decimal>,
    // pub time_ms: u64,
}

/// 资金费率(精简版)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct FundingWs {
    pub exchange: Exchange,
    pub symbol: Symbol,
    pub funding_rate: Decimal,

}

#[derive(Debug, Clone, Serialize, Eq, PartialEq, Default, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccountSymbol {
    /// 现货钱包
    #[default]
    Spot,
    /// U本位合约钱包
    UsdtFuture,
    /// 币本位合约钱包
    CoinFuture,
    /// 杠杆全仓钱包
    Margin,
    /// 杠杆逐仓钱包
    IsolatedMargin,
}

/// 主账户资金划转结构体
#[derive(Debug, Clone, Serialize, Default)]
pub struct Transfer {
    /// 币种
    pub asset: String,
    /// 转账数量
    pub amount: Decimal,
    /// 转出账户
    pub from: AccountSymbol,
    /// 转入账户
    pub to: AccountSymbol,
    // 转账ID
    // pub transfer_id: u64,
}

/// 子母资金划转结构体
#[derive(Debug, Clone, Serialize, Default, Deserialize)]
pub struct SubTransfer {
    /// 是否是管理子账户，目前只有币安为true，其他交易所都是false
    pub is_manage: bool,
    /// 转出子账户类型
    pub from_account_type: AccountSymbol,
    /// 转入子账户类型
    pub to_account_type: AccountSymbol,
    /// 转出账户, 为空时默认为母账户
    pub from_account: Option<String>,
    /// 转入账户, 为空时默认为母账户
    pub to_account: Option<String>,
    /// 币种
    pub asset: String,
    /// 转账数量
    pub amount: Decimal,
    // 转账ID
    // pub transfer_id: u64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Withdraw {
    // 自定义提币id
    // pub client_id: String,
    pub coin: String,
    /// chain
    pub network: Chain,
    pub address: String,
    /// 某些链需要的额外信息
    pub address_tag: Option<String>,
    pub amount: Decimal,
    pub is_local: bool,
}

/// 杠杠借币日利率
pub struct InterestRate {
    pub current: String,
    /// 日利息
    pub daily_interest_rate: Decimal,
    /// 最大可借量
    pub quota: Decimal,
}

#[derive(Default, PartialEq, Debug)]
pub enum DepositWithdrawStatus {
    #[default]
    Pending,
    Fail,
    Cancel,
    Success,
}

/// 充提币记录 交易所的充提历史数据结构差不多的例如huobi充提记录是同一个接口
#[derive(Default, Debug)]
pub struct DepositWithdrawRecord {
    pub coin: String,
    pub chain: Chain,
    pub id: String,
    // 自定义ID
    // pub client_id: String,
    /// 区块转账哈希记录
    pub tx_id: String,
    pub amount: Decimal,
    /// 交易充币记录一般会有转账人被扣除的交易费用，如果交易所不支持就是 None
    pub fee: Option<Decimal>,
    /// 转账发起地址 空字符串表示交易所不支持
    pub from_address: String,
    /// 到账地址
    pub to_address: String,
    // 区块确认数 仅提币记录有该信息
    // pub confirm: Option<u32>,
    pub status: DepositWithdrawStatus,
    pub create_time: chrono::NaiveDateTime,
    pub is_local: bool,
}
#[derive(Default, Debug, Deserialize, Serialize)]
pub struct SubTransferRecord {
    #[serde(flatten)]
    pub subtransfer: SubTransfer,
    pub create_time: chrono::NaiveDateTime,
    pub trans_id: Option<String>,
}

/// 链名
#[derive(Serialize, Deserialize, Debug, Default, Clone, Copy)]
pub enum Chain {
    /// TRC20 TRON 波场
    #[default]
    TRX,
    /// Avalanche C-Chain
    AVAX,
    /// ETH ERC20
    ETH,
    /// BNB Smart Chain (BEP20)
    BSC,
    SOL,
}

#[derive(Debug)]
pub struct BalanceWs {
    /// 注意：不包含未实现盈亏
    pub total: Decimal,
    /// 仅okx/coinex交易所ws会推送可用余额
    pub available: Option<Decimal>,
}

/// e.g. 1000 in 1000BONKUSDT
/// binance/bitget only
pub trait PrefixMulExt {
    fn price2base(self, price: Decimal) -> Decimal;
    fn qty2base(self, amount: Decimal) -> Decimal;
    fn price2ex(self, price: Decimal) -> Decimal;
    fn qty2ex(self, amount: Decimal) -> Decimal;
}
impl PrefixMulExt for u16 {
    #[inline]
    fn price2base(self, price: Decimal) -> Decimal {
        if self == 1 {
            price
        } else {
            price / Decimal::from(self)
        }
    }
    #[inline]
    fn qty2base(self, amount: Decimal) -> Decimal {
        if self == 1 {
            amount
        } else {
            amount * Decimal::from(self)
        }
    }
    #[inline]
    fn price2ex(self, price: Decimal) -> Decimal {
        if self == 1 {
            price
        } else {
            price * Decimal::from(self)
        }
    }
    #[inline]
    fn qty2ex(self, amount: Decimal) -> Decimal {
        if self == 1 {
            amount
        } else {
            amount / Decimal::from(self)
        }
    }
}

impl PrefixMulExt for u32 {
    #[inline]
    fn price2base(self, price: Decimal) -> Decimal {
        if self == 1 {
            price
        } else {
            price / Decimal::from(self)
        }
    }
    #[inline]
    fn qty2base(self, amount: Decimal) -> Decimal {
        if self == 1 {
            amount
        } else {
            amount * Decimal::from(self)
        }
    }
    #[inline]
    fn price2ex(self, price: Decimal) -> Decimal {
        if self == 1 {
            price
        } else {
            price * Decimal::from(self)
        }
    }
    #[inline]
    fn qty2ex(self, amount: Decimal) -> Decimal {
        if self == 1 {
            amount
        } else {
            amount / Decimal::from(self)
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum WebsocketEvent {
    Connected(Exchange),
    Disconnected(Exchange),
}

#[cfg(test)]
mod tests {
    use crate::model::order_state_machine::ExecResult;

    use super::{order_manage::FuturesOrderManage, *};

    #[test]
    fn test_symbol_serialize() {
        for symbol in [
            "BTC_USDT", "BTC_USD", // "ETH_USD_20230101"
        ] {
            assert_eq!(
                serde_plain::to_string(&serde_plain::from_str::<Symbol>(symbol).unwrap()).unwrap(),
                symbol
            );
        }
    }

    #[test]
    fn test_order_book_update() {
        const ZERO: Decimal = Decimal::ZERO;
        const ONE: Decimal = Decimal::ONE;
        const TWO: Decimal = Decimal::TWO;
        const THREE: Decimal = dec!(3);
        const FOUR: Decimal = dec!(4);

        let mut order_book_snapshot = OrderBook {
            asks: vec![(ONE, ONE), (TWO, ONE), (THREE, ONE)],
            bids: vec![(THREE, ONE), (TWO, ONE), (ONE, ONE)],
            ..Default::default()
        };
        order_book_snapshot.update(
            vec![(ONE, ZERO), (TWO, TWO), (FOUR, ONE)],
            vec![(FOUR, ONE), (TWO, TWO), (ONE, ZERO)],
        );
        assert_eq!(
            order_book_snapshot.asks,
            vec![(TWO, TWO), (THREE, ONE), (FOUR, ONE),]
        );
        assert_eq!(
            order_book_snapshot.bids,
            vec![(FOUR, ONE), (THREE, ONE), (TWO, TWO),]
        );
    }

    #[test]
    fn test_pending_amend_order() {
        {
            let mut ord = Order {
                state: OrderState::PartiallyFilled,
                ..Default::default()
            };

            ord.turn_pending_amend();

            assert_eq!(
                ord.state,
                OrderState::PendingAmend(Box::new(OrderState::PartiallyFilled))
            );

            let exec = Execution {
                execution_type: ExecutionType::Amendment,
                ..Default::default()
            };

            let res = ord.exec(&exec).unwrap();
            assert_eq!(res, ExecResult::Retain);
            assert_eq!(ord.state, OrderState::PartiallyFilled);
        }

        {
            let mut ord = Order {
                state: OrderState::New,
                ..Default::default()
            };

            ord.turn_pending_amend();

            assert_eq!(
                ord.state,
                OrderState::PendingAmend(Box::new(OrderState::New))
            );

            let exec = Execution {
                execution_type: ExecutionType::Amendment,
                ..Default::default()
            };

            let res = ord.exec(&exec).unwrap();
            assert_eq!(res, ExecResult::Retain);
            assert_eq!(ord.state, OrderState::New);
        }

        {
            let mut ord = Order {
                state: OrderState::New,
                ..Default::default()
            };

            let exec = Execution {
                execution_type: ExecutionType::Amendment,
                ..Default::default()
            };

            let res = ord.exec(&exec).unwrap();
            assert_eq!(res, ExecResult::Retain);
            assert_eq!(ord.state, OrderState::New);
        }

        {
            let mut ord = Order {
                state: OrderState::PartiallyFilled,
                ..Default::default()
            };

            let exec = Execution {
                execution_type: ExecutionType::Amendment,
                ..Default::default()
            };

            let res = ord.exec(&exec).unwrap();
            assert_eq!(res, ExecResult::Retain);
            assert_eq!(ord.state, OrderState::PartiallyFilled);
        }
    }

    #[test]
    fn test_futures_order_manage() {
        let mut manage = FuturesOrderManage::default();

        let _ = manage.on_execution("", &Execution::default());

        let orders = (1..10)
            .map(|_| Order {
                custom_order_id: Some(Exchange::BinanceSwap.create_client_id(None)),
                ..Default::default()
            })
            .collect::<Vec<_>>();

        for ord in orders.iter() {
            manage
                .add_order(ord.custom_order_id.as_ref().unwrap(), ord.clone())
                .unwrap();
        }

        for ord in orders.iter() {
            assert_eq!(
                manage.find_order(ord.custom_order_id.as_ref().unwrap()),
                Some(&mut ord.clone())
            );

            let exec = Execution {
                custom_order_id: ord.custom_order_id.clone().unwrap(),
                execution_type: ExecutionType::New,
                ..Default::default()
            };

            manage
                .on_execution_and_then(&exec.custom_order_id.clone(), exec, |ord_, _exec, _res| {
                    assert_eq!(ord_.custom_order_id, ord.custom_order_id);
                })
                .unwrap();
        }
    }
}
