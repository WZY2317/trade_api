use super::prelude::*;
use chrono::DateTime;
use common::{
    serde_aux::{
        de_default_on_null, de_empty_str_to_default, de_empty_str_to_none, de_from_str,
        de_none_on_null,
    },
    time_ms,
};
use ex_core::*;
use once_cell::sync::Lazy;
use rustc_hash::FxHashMap;

const YES: &str = "yes";

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct BgSymbol {
    pub inner: Symbol,
    /// e.g. 1000 in 1000BONKUSDT
    pub prefix_mul: u16,
    /// e.g. 240329 in BTCUSD_DMCBL_240329
    /// (year, month, day)
    pub settlement_date: (u8, u8, u8),
}

/// BgSymbol.inner.base -> BgSymbol.prefix_mul
static SWAP_SYMBOL_TO_PREFIX_MUL: Lazy<FxHashMap<String, u16>> = Lazy::new(|| {
    let mut map = FxHashMap::with_capacity_and_hasher(4, std::hash::BuildHasherDefault::default());
    for ticker in crate::BitgetSwapRest::new(ExConfig::default())
        .tickers()
        .unwrap()
    {
        let symbol = ticker.symbol;
        if symbol.prefix_mul != 1 {
            map.insert(symbol.inner.base, symbol.prefix_mul);
        }
    }
    map
});
static SPOT_SYMBOL_TO_PREFIX_MUL: Lazy<FxHashMap<String, u16>> = Lazy::new(|| {
    let mut map = FxHashMap::with_capacity_and_hasher(1, std::hash::BuildHasherDefault::default());
    for ticker in crate::BitgetSpotRest::new(ExConfig::default())
        .spot_tickers()
        .unwrap()
    {
        let symbol = ticker.symbol;
        if symbol.prefix_mul != 1 {
            map.insert(symbol.inner.base, symbol.prefix_mul);
        }
    }
    map
});
#[inline]
pub(crate) fn swap_prefix_mul_by_base(base_ccy: &str) -> u16 {
    SWAP_SYMBOL_TO_PREFIX_MUL
        .get(base_ccy)
        .copied()
        .unwrap_or(1)
}
#[test]
#[ignore = "need http proxy"]
fn test_bitget_swap_spot_prefix_mul() {
    for swap_symbol_base in ["BONK", "XEC", "SATS", "RATS"] {
        assert_eq!(
            *SWAP_SYMBOL_TO_PREFIX_MUL.get(swap_symbol_base).unwrap(),
            1000
        );
    }
    assert_eq!(*SPOT_SYMBOL_TO_PREFIX_MUL.get("SET").unwrap(), 10);
    for spot_symbol_base in ["BONK", "XEC", "SATS", "RATS"] {
        assert_eq!(
            SPOT_SYMBOL_TO_PREFIX_MUL
                .get(spot_symbol_base)
                .copied()
                .unwrap_or(1),
            1
        );
    }
}

impl BgSymbol {
    #[inline]
    pub fn new(v: Symbol, is_spot: bool) -> Self {
        let prefix_mul = if is_spot {
            SPOT_SYMBOL_TO_PREFIX_MUL.get(&v.base).copied().unwrap_or(1)
        } else {
            swap_prefix_mul_by_base(&v.base)
        };
        Self {
            inner: v,
            prefix_mul,
            settlement_date: (0, 0, 0),
        }
    }
}

impl From<BgSymbol> for Symbol {
    fn from(value: BgSymbol) -> Self {
        value.inner
    }
}

impl std::fmt::Display for BgSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let settlement_date = if self.settlement_date.0 == 0 {
            String::new()
        } else {
            let (yy, mm, dd) = self.settlement_date;
            // TODO 24-03-18 bitget only has coin-M settled futures
            format!("_DMCBL_{yy}{mm:02}{dd:02}")
        };
        if self.prefix_mul == 1 {
            write!(
                f,
                "{}{}{settlement_date}",
                self.inner.base, self.inner.quote
            )
        } else {
            write!(
                f,
                "{}{}{}{settlement_date}",
                self.prefix_mul, self.inner.base, self.inner.quote
            )
        }
    }
}
impl std::str::FromStr for BgSymbol {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(serde_plain::from_str(s)?)
    }
}

impl Serialize for BgSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        String::serialize(&self.to_string(), serializer)
    }
}

/// 不能解析 bitget 的模拟盘 USDT 否则 SATSUSDT 会错误解析成 SAT SUSDT
impl<'de> Deserialize<'de> for BgSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        let bytes = symbol.as_bytes();
        let len = bytes.len();

        let mut prefix_mul = 1;
        let mut start = 0;
        if bytes[0] == b'1' && bytes[1] == b'0' {
            if bytes[2] == b'0' {
                // bitget 没有 100 前缀的
                start = 4;
                prefix_mul = 1000;
            } else {
                // bitget 现货 10SETUSDT
                start = 2;
                prefix_mul = 10;
            }
        }

        let mut settlement_date = (0, 0, 0);
        let mut end = len;
        if bytes.last().unwrap().is_ascii_digit() {
            let year = (bytes[len - 6] - b'0') * 10 + bytes[len - 5] - b'0';
            let month = (bytes[len - 4] - b'0') * 10 + bytes[len - 3] - b'0';
            let day = (bytes[len - 2] - b'0') * 10 + bytes[len - 1] - b'0';
            settlement_date = (year, month, day);
            end = bytes.iter().position(|x| *x == b'_').unwrap();
        }

        for quote_len in [4, 3] {
            let mid = end - quote_len;
            let (base, quote) = unsafe {
                (
                    symbol.get_unchecked(start..mid),
                    symbol.get_unchecked(mid..end),
                )
            };
            let quote = serde_plain::from_str(quote);
            if let Ok(quote) = quote {
                return Ok(Self {
                    inner: Symbol {
                        base: base.to_string(),
                        quote,
                    },
                    prefix_mul,
                    settlement_date,
                });
            }
            // parse fail fallback to unknown quote
            if quote_len == 3 {
                return Ok(Self {
                    inner: Symbol {
                        base: base.to_string(),
                        quote: QuoteCcy::Other,
                    },
                    prefix_mul,
                    settlement_date,
                });
            }
        }
        unreachable!()
    }
}

#[test]
fn test_get_prefix_mul() {
    for (s, prefix_mul, base) in [
        ("1INCHUSDT", 1, "1INCH"),
        ("1000BONKUSDT", 1000, "BONK"),
        ("BTCUSD_DMCBL_240329", 1, "BTC"),
        ("10SETUSDT", 10, "SET"),
    ] {
        let symbol: BgSymbol = s.parse().unwrap();
        assert_eq!(symbol.inner.base, base);
        assert_eq!(symbol.prefix_mul, prefix_mul);
        assert_eq!(symbol.to_string(), s);
    }
}

#[derive(Serialize, Deserialize, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "SCREAMING-KEBAB-CASE")]
#[allow(clippy::enum_variant_names)]
pub enum ProductType {
    /// 混合合约 api v1 叫 DMCBL
    CoinFutures,
    #[default]
    UsdtFutures,
    UsdcFutures,
    ScoinFutures,
    SusdtFutures,
    Spot,
}

impl ProductType {
    pub const fn uta_category(self) -> UtaCategory {
        match self {
            Self::CoinFutures => UtaCategory::CoinFutures,
            Self::UsdtFutures | Self::SusdtFutures => UtaCategory::UsdtFutures,
            Self::UsdcFutures => UtaCategory::UsdcFutures,
            Self::ScoinFutures => UtaCategory::CoinFutures,
            Self::Spot => UtaCategory::Spot,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "SCREAMING-KEBAB-CASE")]
pub enum UtaCategory {
    Spot,
    Margin,
    UsdtFutures,
    CoinFutures,
    UsdcFutures,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct BaseSymbolReq {
    pub symbol: Option<BgSymbol>,
    pub product_type: Option<ProductType>,
}

impl BaseSymbolReq {
    pub fn new(symbol: Option<Symbol>, product_type: Option<ProductType>) -> Self {
        let symbol = symbol.map(|x| BgSymbol::new(x, false));
        Self {
            symbol,
            product_type,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SymbolReq {
    #[serde(flatten)]
    base_symbol: BaseSymbolReq,
    margin_coin: String,
}

impl SymbolReq {
    pub fn new(symbol: Option<Symbol>, product_type: Option<ProductType>) -> Self {
        let margin_coin = symbol
            .as_ref()
            .map(|s| s.quote.to_string())
            .unwrap_or_else(|| match product_type {
                Some(ProductType::SusdtFutures) => "SUSDT".to_string(),
                _ => USDT.to_string(),
            });
        let base_symbol = BaseSymbolReq::new(symbol, product_type);
        Self {
            base_symbol,
            margin_coin,
        }
    }
}

/// copy from okx
#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "lowercase")]
pub enum BgPosSide {
    Net,
    Long,
    Short,
}
/// copy from okx
impl BgPosSide {
    pub fn to_pos_side(self, pos_amt_is_positive: bool) -> PosSide {
        match self {
            BgPosSide::Long => PosSide::Long,
            BgPosSide::Short => PosSide::Short,
            BgPosSide::Net => {
                if pos_amt_is_positive {
                    PosSide::Long
                } else {
                    PosSide::Short
                }
            }
        }
    }
}
/// copy from okx
impl From<PosSide> for BgPosSide {
    fn from(value: PosSide) -> Self {
        match value {
            PosSide::Long => Self::Long,
            PosSide::Short => Self::Short,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum PosMode {
    #[serde(rename = "hedge_mode")]
    Hedge,
    #[serde(rename = "one_way_mode")]
    OneWay,
}
impl PosMode {
    const fn new(is_dual_side: bool) -> Self {
        if is_dual_side {
            PosMode::Hedge
        } else {
            PosMode::OneWay
        }
    }
}

/// 保证金模式
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum MgnMode {
    Crossed,
    Isolated,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BgPosition {
    symbol: Option<BgSymbol>,
    margin_coin: String,

    pos_mode: PosMode,
    hold_side: BgPosSide,

    open_price_avg: Decimal,
    total: Decimal,

    margin_mode: MgnMode,
    margin_size: Decimal,

    #[serde(deserialize_with = "de_from_str")]
    leverage: u8,

    #[serde(rename = "unrealizedPL")]
    unrealized_pnl: Decimal,

    #[serde(deserialize_with = "de_from_str")]
    c_time: u64,
    mark_price: Decimal,
    liquidation_price: Decimal,
}

impl From<BgPosition> for Position {
    fn from(v: BgPosition) -> Self {
        let symbol = v.symbol.unwrap_or_default();
        let prefix_mul = symbol.prefix_mul;
        Self {
            exchange: EXCHANGE,
            symbol: symbol.into(),
            position_side: v.hold_side.to_pos_side(v.total.is_sign_positive()),
            leverage: v.leverage,
            entry_price: prefix_mul.price2base(v.open_price_avg),
            position_amt: prefix_mul.qty2base(v.total),
            unrealized_profit: v.unrealized_pnl,
            maint_margin: v.margin_size,
            isolated: matches!(v.margin_mode, MgnMode::Isolated),
            mark_price: prefix_mul.price2base(v.mark_price),
            liq_price: Some(prefix_mul.price2base(v.liquidation_price)),
            adl: 0,
            initial_margin: v.margin_size,
            open_time: Default::default(),
            tp_price: None,
            sl_price: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRsp {
    pub margin_coin: String,
    pub available: Decimal,
    pub locked: Decimal,
    pub account_equity: Decimal,
    pub unrealized_p_l: Decimal,
}

impl Into<Asset> for AccountRsp {
    fn into(self) -> Asset {
        Asset {
            asset: self.margin_coin,
            balance: self.account_equity + self.unrealized_p_l,
            available_balance: self.available,
            frozen_balance: self.locked,
            unrealized_pnl: self.unrealized_p_l,
        }
    }
}

impl AccountRsp {
    pub fn convert(mut resp: Vec<Self>) -> Account {
        let mut account = Account {
            exchange: EXCHANGE,
            ..Default::default()
        };
        if let Some(index) = resp.iter().position(|v| v.margin_coin == USDT) {
            let usdt = resp.remove(index);
            account.balance = usdt.account_equity;
            account.available_balance = usdt.available;
            account.frozen_balance = usdt.locked;
            account.unrealized_pnl = usdt.unrealized_p_l;
            account.max_withdraw = usdt.available;
            account.margin_balance = usdt.account_equity;
        }
        account.assets = resp.into_iter().map(Into::into).collect();
        account
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaAccountAssetRsp {
    pub coin: String,
    pub balance: Decimal,
    pub available: Decimal,
    pub locked: Decimal,
    pub equity: Decimal,
    pub usd_value: Decimal,
}

impl Into<Asset> for UtaAccountAssetRsp {
    fn into(self) -> Asset {
        Asset {
            asset: self.coin,
            balance: self.balance,
            available_balance: self.available,
            frozen_balance: self.locked,
            unrealized_pnl: Decimal::ZERO,
        }
    }
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct UtaAccountRsp {
    /// 旧字段：总权益
    #[serde(default)]
    pub total_equity: Option<Decimal>,
    /// 新字段：总权益（现网返回 `accountEquity`）
    #[serde(default)]
    pub account_equity: Option<Decimal>,
    /// 旧字段：未实现盈亏
    #[serde(default)]
    pub unrealised_pn_l: Option<Decimal>,
    /// 新字段：未实现盈亏（现网返回 `usdtUnrealisedPnl`）
    #[serde(default)]
    pub usdt_unrealised_pnl: Option<Decimal>,
    /// 旧字段：资产数组
    #[serde(default)]
    pub coin: Vec<UtaAccountAssetRsp>,
    /// 新字段：资产数组（现网返回 `assets`）
    #[serde(default)]
    pub assets: Vec<UtaAccountAssetRsp>,
}

impl UtaAccountRsp {
    pub fn into_account(self) -> Account {
        // 兼容旧字段(totalEquity)和新字段(accountEquity)
        let total_equity = self
            .total_equity
            .or(self.account_equity)
            .unwrap_or(Decimal::ZERO);
        // 兼容旧字段(unrealisedPnl)和新字段(usdtUnrealisedPnl)
        let unrealised_pn_l = self
            .unrealised_pn_l
            .or(self.usdt_unrealised_pnl)
            .unwrap_or(Decimal::ZERO);

        // 兼容旧字段(coin)和新字段(assets)
        let all_assets = if !self.coin.is_empty() {
            self.coin
        } else {
            self.assets
        };

        let mut account = Account {
            exchange: EXCHANGE,
            balance: total_equity,
            margin_balance: total_equity,
            unrealized_pnl: unrealised_pn_l,
            ..Default::default()
        };
        if let Some(usdt) = all_assets
            .iter()
            .find(|asset| asset.coin.eq_ignore_ascii_case(USDT))
        {
            account.available_balance = usdt.available;
            account.frozen_balance = usdt.locked;
            account.max_withdraw = usdt.available;
        }
        account.assets = all_assets.into_iter().map(Into::into).collect();
        account
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaSettingsRsp {
    #[serde(deserialize_with = "de_from_str")]
    pub uid: u64,
    pub hold_mode: PosMode,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaPositionReq {
    pub category: UtaCategory,
    pub symbol: Option<BgSymbol>,
    pub pos_side: Option<BgPosSide>,
}

impl UtaPositionReq {
    pub fn new(
        symbol: Option<Symbol>,
        pos_side: Option<PosSide>,
        product_type: ProductType,
    ) -> Self {
        Self {
            category: product_type.uta_category(),
            symbol: symbol.map(|symbol| BgSymbol::new(symbol, false)),
            pos_side: pos_side.map(Into::into),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaPositionListRsp {
    /// Bitget 在没有仓位时会返回 {"list": null}，这里把 null 视为 []
    #[serde(default, deserialize_with = "null_to_empty_vec")]
    pub list: Vec<UtaPositionRsp>,
}

fn null_to_empty_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_else(|| Vec::new()))
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaPositionRsp {
    pub symbol: BgSymbol,
    pub margin_coin: String,
    pub hold_mode: PosMode,
    pub pos_side: BgPosSide,
    pub margin_mode: MgnMode,
    pub total: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    pub leverage: u8,
    pub avg_price: Decimal,
    /// Bitget 字段名实际为 `unrealisedPnl`（最后一位是小写 L），
    /// `rename_all = \"camelCase\"` 会生成 `unrealisedPnL`，与真实返回不一致。
    /// 这里显式重命名并容忍字段缺失。
    #[serde(rename = "unrealisedPnl", default)]
    pub unrealised_pn_l: Option<Decimal>,
    pub liquidation_price: Decimal,
    pub mark_price: Decimal,
    pub position_balance: Decimal,
}

impl From<UtaPositionRsp> for Position {
    fn from(v: UtaPositionRsp) -> Self {
        let prefix_mul = v.symbol.prefix_mul;
        Self {
            exchange: EXCHANGE,
            symbol: v.symbol.into(),
            position_side: v.pos_side.to_pos_side(v.total.is_sign_positive()),
            leverage: v.leverage,
            entry_price: prefix_mul.price2base(v.avg_price),
            position_amt: prefix_mul.qty2base(v.total),
            unrealized_profit: v.unrealised_pn_l.unwrap_or_default(),
            maint_margin: v.position_balance,
            isolated: matches!(v.margin_mode, MgnMode::Isolated),
            mark_price: prefix_mul.price2base(v.mark_price),
            liq_price: Some(prefix_mul.price2base(v.liquidation_price)),
            adl: 0,
            initial_margin: v.position_balance,
            open_time: Default::default(),
            tp_price: None,
            sl_price: None,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaSetLeverageReq {
    pub category: UtaCategory,
    pub symbol: BgSymbol,
    pub leverage: u8,
}

impl UtaSetLeverageReq {
    pub fn new(symbol: Symbol, leverage: u8, product_type: ProductType) -> Self {
        Self {
            category: product_type.uta_category(),
            symbol: BgSymbol::new(symbol, false),
            leverage,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaSetHoldModeReq {
    pub hold_mode: PosMode,
}

impl UtaSetHoldModeReq {
    pub fn new(in_dual_side: bool) -> Self {
        Self {
            hold_mode: PosMode::new(in_dual_side),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum UtaOrderType {
    Limit,
    Market,
}

impl From<OrderType> for UtaOrderType {
    fn from(value: OrderType) -> Self {
        match value {
            OrderType::Limit => Self::Limit,
            OrderType::Market => Self::Market,
        }
    }
}

impl From<UtaOrderType> for OrderType {
    fn from(value: UtaOrderType) -> Self {
        match value {
            UtaOrderType::Limit => Self::Limit,
            UtaOrderType::Market => Self::Market,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum UtaTimeInForce {
    Ioc,
    Fok,
    Gtc,
    PostOnly,
}

impl From<TimeInForce> for UtaTimeInForce {
    fn from(value: TimeInForce) -> Self {
        match value {
            TimeInForce::IOC => Self::Ioc,
            TimeInForce::FOK => Self::Fok,
            TimeInForce::GTC => Self::Gtc,
            TimeInForce::MakerOnly => Self::PostOnly,
        }
    }
}

impl From<UtaTimeInForce> for TimeInForce {
    fn from(value: UtaTimeInForce) -> Self {
        match value {
            UtaTimeInForce::Ioc => Self::IOC,
            UtaTimeInForce::Fok => Self::FOK,
            UtaTimeInForce::Gtc => Self::GTC,
            UtaTimeInForce::PostOnly => Self::MakerOnly,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub enum UtaOrderState {
    Live,
    New,
    PartiallyFilled,
    Filled,
    Cancelled,
}

impl From<UtaOrderState> for OrderState {
    fn from(value: UtaOrderState) -> Self {
        match value {
            UtaOrderState::Live | UtaOrderState::New => Self::New,
            UtaOrderState::PartiallyFilled => Self::PartiallyFilled,
            UtaOrderState::Filled => Self::Filled,
            UtaOrderState::Cancelled => Self::Cancelled,
        }
    }
}

impl From<UtaOrderState> for ExecutionType {
    fn from(value: UtaOrderState) -> Self {
        match value {
            UtaOrderState::Live | UtaOrderState::New => Self::New,
            UtaOrderState::PartiallyFilled | UtaOrderState::Filled => Self::Trade,
            UtaOrderState::Cancelled => Self::Canceled,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum BgTimeInForce {
    #[default]
    /// 全部成交为止
    Gtc,
    /// 立即成交，其余部分取消
    Ioc,
    /// 全部成交否则全部撤销
    Fok,
    /// 被动挂单，不吃单
    PostOnly,
}

impl From<TimeInForce> for BgTimeInForce {
    fn from(v: TimeInForce) -> Self {
        match v {
            TimeInForce::GTC => Self::Gtc,
            TimeInForce::IOC => Self::Ioc,
            TimeInForce::FOK => Self::Fok,
            TimeInForce::MakerOnly => Self::PostOnly,
        }
    }
}

#[allow(non_camel_case_types)]
#[derive(Serialize, Deserialize, Clone, Debug)]
// #[serde(rename_all = "snake_case")]
pub enum TradeSide {
    /// 开(开平仓/双向持仓模式)
    open,
    /// 开多(查询返回)
    open_long,
    /// 开空(查询返回)
    open_short,
    /// 平(开平仓模式)
    close,
    /// 平多(查询返回)
    close_long,
    /// 平空(查询返回)
    close_short,
    /// 单边持仓买
    buy_single,
    /// 单边持仓卖
    sell_single,
    /// 强制减多(ADL)
    reduce_close_long,
    /// 强制减空
    reduce_close_short,
    /// 轧差强制减多
    offset_close_long,
    /// 轧差强制减空
    offset_close_short,
    /// 爆仓平多
    burst_close_long,
    /// 爆仓平空
    burst_close_short,
    /// 多头交割
    delivery_close_long,
    /// 空头交割
    delivery_close_short,
}
impl TradeSide {
    /// 双向持仓模式空仓无论是开仓还是平仓 side都是sell, 所以需要转换
    pub(crate) fn side(self, pos_side: BgPosSide) -> Side {
        match self {
            Self::open | Self::open_long | Self::open_short => match pos_side {
                BgPosSide::Long => Side::Buy,
                BgPosSide::Short => Side::Sell,
                BgPosSide::Net => unreachable!(),
            },
            Self::close | Self::close_long | Self::close_short => match pos_side {
                BgPosSide::Long => Side::Sell,
                BgPosSide::Short => Side::Buy,
                BgPosSide::Net => unreachable!(),
            },
            Self::buy_single
            | Self::reduce_close_short
            | Self::offset_close_short
            | Self::burst_close_short
            | Self::delivery_close_short => Side::Buy,
            Self::sell_single
            | Self::reduce_close_long
            | Self::offset_close_long
            | Self::burst_close_long
            | Self::delivery_close_long => Side::Sell,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderReq {
    #[serde(flatten)]
    pub symbol_req: SymbolReq,
    pub margin_mode: MgnMode,
    pub size: Decimal,
    pub price: Option<Decimal>,
    pub side: Side,
    pub trade_side: Option<TradeSide>,
    pub order_type: OrderType,
    pub force: BgTimeInForce,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduce_only: Option<&'static str>,
    pub client_oid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_stop_surplus_price: Option<Decimal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_stop_loss_price: Option<Decimal>,
}

impl OrderReq {
    fn get_reduce_only(reduce_only: bool) -> Option<&'static str> {
        if reduce_only {
            Some(YES)
        } else {
            None
        }
    }
    pub fn from(
        order: &Order,
        params: Option<PostOrderParams>,
        product_type: Option<ProductType>,
    ) -> Self {
        let symbol_req = SymbolReq::new(Some(order.symbol.clone()), product_type);
        let prefix_mul = symbol_req.base_symbol.symbol.as_ref().unwrap().prefix_mul;
        let reduce_only = Self::get_reduce_only(order.reduce_only);

        let mut preset_take_profit_price = None;
        let mut preset_stop_loss_price = None;
        let mut is_dual_side = false;
        if let Some(param) = params {
            is_dual_side = param.is_dual_side;
            preset_stop_loss_price = match param.stop_loss.as_ref() {
                Some(t) => match t.trigger_price {
                    TriggerPrice::MarkPrice(price) | TriggerPrice::ContractPrice(price) => {
                        Some(prefix_mul.price2ex(price))
                    }
                },
                None => None,
            };

            preset_take_profit_price = match param.take_profit.as_ref() {
                Some(t) => match t.trigger_price {
                    TriggerPrice::MarkPrice(price) | TriggerPrice::ContractPrice(price) => {
                        Some(prefix_mul.price2ex(price))
                    }
                },
                None => None,
            };
        }

        let trade_side = if order.reduce_only {
            if is_dual_side {
                Some(TradeSide::close)
            } else {
                None
            }
        } else if is_dual_side {
            Some(TradeSide::open)
        } else {
            None
        };

        Self {
            symbol_req,
            margin_mode: MgnMode::Crossed,
            size: prefix_mul.qty2ex(order.amount),
            price: Some(prefix_mul.price2ex(order.price.unwrap_or(Decimal::ZERO))),
            side: if order.position_side == PosSide::Long {
                Side::Buy
            } else {
                Side::Sell
            },
            trade_side,
            order_type: order.typ,
            force: order.time_in_force.into(),
            reduce_only,
            client_oid: order.custom_order_id.clone(),
            preset_stop_surplus_price: preset_take_profit_price,
            preset_stop_loss_price,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderRsp {
    pub client_oid: String,
    pub order_id: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CookieOrderReq {
    /// 交易对本位币， 默认为 USDT 测试网为 SUSDT
    pub token_id: String,
    /// 交易对， BTCUSDT_UMCBL， 测试网为 SBTCSUSDT_SUMCBL
    pub symbol_id: String,
    /// 业务线， 10, 测试网为 8
    pub business_line: u16,
    /// 二级业务线， N/A
    pub second_business_line: &'static str,
    /// 业务来源，0: 限价委托， 10: 市价委托
    pub business_source: u16,
    /// 进入点来源， 1
    pub enter_point_source: u16,
    /// 是否取消委托， 平仓时设置为true， 开仓为None
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancel_order: Option<bool>,
    /// 委托数量
    pub delegate_count: Decimal,
    /// 委托类型， 0: 限价委托， 1: 市价委托
    pub order_type: u16,
    /// 委托方向
    /// 双向持仓: 1: 开多仓， 2: 开空仓, 3: 平多仓， 4: 平空仓
    /// 单向持仓: 21: 买， 22: 卖
    pub delegate_type: u16,
    /// 定价币种， 默认为 USDT 测试网为 SUSDT
    pub priced_symbol: String,
    /// 有效期， 0: GTC，1: MakerOnly, 2: FOK， 3: IOC
    pub time_in_force_value: u16,
    /// 委托价格
    pub delegate_price: Decimal,
    /// 语言类型， 1
    pub language_type: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_oid: Option<String>,
    /// 止损价格类型， 1：最新价格， 2：标记价格
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_slp_tri_type: Option<u16>,
    /// 止损价格
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_stop_loss_price: Option<Decimal>,
    /// 限价止损委托时的止损价格， 为None时为市价止损
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exe_stop_loss_price: Option<Decimal>,
    /// 止盈价格
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_take_profit_price: Option<Decimal>,
    /// 止盈价格类型， 1：最新价格， 2：标记价格
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_tpp_tri_type: Option<u16>,
    /// 限价止盈委托时的止盈价格， 为None时为市价止盈
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exe_take_profit_price: Option<Decimal>,
}

impl CookieOrderReq {
    pub fn new(order: &Order, params: Option<PostOrderParams>) -> Result<Self, Error> {
        let param = params.ok_or_else(|| Error::new("missing params"))?;
        let is_dual_side = param.is_dual_side;
        let reduce_only = order.reduce_only;
        let prefix_mul = swap_prefix_mul_by_base(&order.symbol.base);
        let mut bg_symbol = BgSymbol::new(order.symbol.clone(), false);
        // let (symbol_id, business_line) = if order.symbol.quote == QuoteCcy::SUSDT {
        //     (format!("{bg_symbol}_SUMCBL"), 8)
        // } else {
        //     (format!("{bg_symbol}_UMCBL"), 10)
        // };
        //// 部分web api 的symbol与api不一致
        match bg_symbol.inner.base.as_str() {
            "ZK" => bg_symbol.inner.base = "ZKSYNC".to_string(),
            "ZKJ" => bg_symbol.inner.base = "ZK".to_string(),
            _ => {}
        }
        let (symbol_id, business_line) = (format!("{bg_symbol}_UMCBL"), 10);

        let time_in_force_value = match order.time_in_force {
            TimeInForce::GTC => 0,
            TimeInForce::MakerOnly => 1,
            TimeInForce::FOK => 2,
            TimeInForce::IOC => 3,
        };
        let business_source = match order.typ {
            OrderType::Limit => 0,
            OrderType::Market => 10,
        };
        let delegate_type = if is_dual_side {
            if reduce_only {
                match order.side {
                    Side::Buy => 4,
                    Side::Sell => 3,
                }
            } else {
                match order.side {
                    Side::Buy => 1,
                    Side::Sell => 2,
                }
            }
        } else {
            match order.side {
                Side::Buy => 21,
                Side::Sell => 22,
            }
        };

        let token_id = order.symbol.quote.to_string();

        let (preset_slp_tri_type, preset_stop_loss_price, exe_stop_loss_price) =
            match param.stop_loss.as_ref() {
                Some(t) => {
                    let (typ, price) = match t.trigger_price {
                        TriggerPrice::MarkPrice(price) => (2, price),
                        TriggerPrice::ContractPrice(price) => (1, price),
                    };
                    let exe_stop_loss_price = match t.trigger_action {
                        TriggerAction::Limit(price) => Some(prefix_mul.price2ex(price)),
                        TriggerAction::Market => None,
                    };
                    (
                        Some(typ),
                        Some(prefix_mul.price2ex(price)),
                        exe_stop_loss_price,
                    )
                }
                None => (None, None, None),
            };

        let (preset_tpp_tri_type, preset_take_profit_price, exe_take_profit_price) =
            match param.take_profit.as_ref() {
                Some(t) => {
                    let (typ, price) = match t.trigger_price {
                        TriggerPrice::MarkPrice(price) => (2, price),
                        TriggerPrice::ContractPrice(price) => (1, price),
                    };
                    let exe_take_profit_price = match t.trigger_action {
                        TriggerAction::Limit(price) => Some(prefix_mul.price2ex(price)),
                        TriggerAction::Market => None,
                    };
                    (
                        Some(typ),
                        Some(prefix_mul.price2ex(price)),
                        exe_take_profit_price,
                    )
                }
                None => (None, None, None),
            };

        Ok(Self {
            priced_symbol: token_id.clone(),
            token_id,
            symbol_id,
            business_line,
            second_business_line: "N/A",
            business_source,
            enter_point_source: 1,
            cancel_order: if reduce_only { Some(true) } else { None },
            delegate_count: prefix_mul.qty2ex(order.amount),
            order_type: order.typ as u16,
            delegate_type,
            time_in_force_value,
            delegate_price: prefix_mul.price2ex(order.price.unwrap_or(Decimal::ZERO)),
            language_type: 1,
            client_oid: order.custom_order_id.clone(),
            preset_slp_tri_type,
            preset_stop_loss_price,
            exe_stop_loss_price,
            preset_take_profit_price,
            preset_tpp_tri_type,
            exe_take_profit_price,
        })
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CookieRsp<T> {
    pub code: String,
    pub data: T,
    // pub params: Vec<String>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CookieOrderRsp {
    pub client_oid: Option<String>,
    pub execute_count: Decimal,
    pub order_id: String,
    pub result_enum: String,
    pub symbol_id: String,
}

#[derive(Deserialize, Debug)]
pub struct CookieErrorRsp<'a> {
    pub code: &'a str,
    pub msg: &'a str,
    pub group: &'a str,
}

#[test]
fn test_dese_cookie_order_error_rsp() {
    let raw_str = r#"{"code":"00004","group":"common_token","msg":"登录已过期，请重新登录！"}"#;

    let rsp: CookieErrorRsp = sonic_rs::from_str(raw_str).unwrap();

    println!("{rsp:?}");
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DepthRsp {
    #[serde(default)]
    asks: Vec<(Decimal, Decimal)>,
    #[serde(default)]
    bids: Vec<(Decimal, Decimal)>,

    // checksum: u64,
    #[serde(rename = "ts", deserialize_with = "de_from_str")]
    pub timestamp_ms: u64,
}

impl DepthRsp {
    pub(crate) fn into_bookticker(self, symbol: Symbol) -> BookTicker {
        let prefix_mul = swap_prefix_mul_by_base(&symbol.base);

        let (ask_price, ask_qty) = self.asks.first().copied().unwrap_or_default();
        let (bid_price, bid_qty) = self.bids.first().copied().unwrap_or_default();
        BookTicker {
            exchange: EXCHANGE,
            symbol,
            ask_qty: prefix_mul.qty2base(ask_qty),
            ask_price: prefix_mul.price2base(ask_price),
            bid_qty: prefix_mul.qty2base(bid_qty),
            bid_price: prefix_mul.price2base(bid_price),
            local_time_ns: common::time_ns(),
            remote_time_ms: self.timestamp_ms,
        }
    }

    pub fn asks(&self) -> &[(Decimal, Decimal)] {
        &self.asks
    }

    pub fn bids(&self) -> &[(Decimal, Decimal)] {
        &self.bids
    }
}

/// 下架的交易对 pr/sz 都是 null
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TickerRsp {
    pub symbol: BgSymbol,
    pub ask_pr: Option<Decimal>,
    pub bid_pr: Option<Decimal>,
    pub bid_sz: Option<Decimal>,
    pub ask_sz: Option<Decimal>,
    pub high24h: Decimal,
    pub low24h: Decimal,
    pub open_utc: Decimal,
    pub last_pr: Decimal,
    pub base_volume: Decimal,
    pub quote_volume: Decimal,
    pub change24h: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    pub ts: u64,
    // 资金费率 swap only
    pub funding_rate: Option<Decimal>,
    // 标记价格 ws only
    pub mark_price: Option<Decimal>,
}

impl Into<Ticker> for TickerRsp {
    fn into(self) -> Ticker {
        let prefix_mul = self.symbol.prefix_mul;
        Ticker {
            symbol: self.symbol.into(),
            end_time: self.ts,
            high_price: prefix_mul.price2base(self.high24h),
            low_price: prefix_mul.price2base(self.low24h),
            open_price: prefix_mul.price2base(self.open_utc),
            last_price: prefix_mul.price2base(self.last_pr),
            volume: prefix_mul.qty2base(self.base_volume),
            quote_volume: prefix_mul.qty2base(self.quote_volume),
            price_change: prefix_mul.price2base(self.last_pr - self.open_utc),
            price_change_percent: self.change24h,
        }
    }
}

impl Into<BookTicker> for TickerRsp {
    fn into(self) -> BookTicker {
        let prefix_mul = self.symbol.prefix_mul;
        BookTicker {
            exchange: EXCHANGE,
            symbol: self.symbol.into(),
            bid_price: self
                .bid_pr
                .map(|x| prefix_mul.price2base(x))
                .unwrap_or_default(),
            bid_qty: self
                .bid_sz
                .map(|x| prefix_mul.qty2base(x))
                .unwrap_or_default(),
            ask_price: self
                .ask_pr
                .map(|x| prefix_mul.price2base(x))
                .unwrap_or_default(),
            ask_qty: self
                .ask_sz
                .map(|x| prefix_mul.qty2base(x))
                .unwrap_or_default(),
            remote_time_ms: self.ts,
            local_time_ns: common::time_ns(),
        }
    }
}

impl Into<MarkPrice> for TickerRsp {
    fn into(self) -> MarkPrice {
        let prefix_mul = self.symbol.prefix_mul;
        MarkPrice {
            exchange: EXCHANGE,
            symbol: self.symbol.into(),
            time_ms: self.ts,
            mark_price: self
                .mark_price
                .map(|x| prefix_mul.price2base(x))
                .unwrap_or_default(),
        }
    }
}

impl Into<FundingWs> for TickerRsp {
    fn into(self) -> FundingWs {
        FundingWs {
            exchange: EXCHANGE,
            symbol: self.symbol.into(),
            funding_rate: self.funding_rate.unwrap(),
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderBookReq {
    #[serde(flatten)]
    base_symbol: BaseSymbolReq,
    // 1/5/15/50/max， 默认档位100
    pub limit: Option<&'static str>,
}

impl OrderBookReq {
    pub fn new(symbol: Symbol, depth: u32, product_type: Option<ProductType>) -> Self {
        let limit = if depth <= 5 {
            Some("5")
        } else if depth <= 15 {
            Some("15")
        } else if depth <= 50 {
            Some("50")
        } else if depth <= 100 {
            None
        } else {
            Some("max")
        };
        Self {
            base_symbol: BaseSymbolReq::new(Some(symbol), product_type),
            limit,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderBookRsp {
    pub asks: Vec<(Decimal, Decimal)>,
    pub bids: Vec<(Decimal, Decimal)>,
    #[serde(deserialize_with = "de_from_str")]
    pub ts: u64,
}

impl OrderBookRsp {
    pub fn to_base(self, symbol: Symbol) -> OrderBook {
        let prefix_mul = swap_prefix_mul_by_base(&symbol.base);
        OrderBook {
            exchange: EXCHANGE,
            symbol,
            time_ms: self.ts,
            asks: self
                .asks
                .into_iter()
                .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
                .collect(),
            bids: self
                .bids
                .into_iter()
                .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
                .collect(),
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct KlineReq {
    #[serde(flatten)]
    pub base_symbol: BaseSymbolReq,
    pub granularity: &'static str,
    pub start_time: Option<u64>,
    pub end_time: Option<u64>,
}

impl KlineReq {
    pub fn new(
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
        product_type: Option<ProductType>,
    ) -> Self {
        Self {
            base_symbol: BaseSymbolReq::new(Some(symbol), product_type),
            granularity: "1m",
            start_time: Some(begin_ms),
            end_time: Some(end_ms),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct KlineRsp(Vec<String>);

impl TryInto<Kline> for KlineRsp {
    type Error = Error;
    fn try_into(self) -> Result<Kline, Error> {
        // FIXME handle prefix_mul
        let start_ms = self.0[0].parse()?;
        Ok(Kline {
            start_ms,
            end_ms: start_ms + 60_000,
            high: self.0[2].parse()?,
            low: self.0[3].parse()?,
            open: self.0[1].parse()?,
            close: self.0[4].parse()?,
            volume: self.0[5].parse()?,
            turnover: self.0[6].parse()?,
            trades: None,
            buyer_taker_volume: None,
            is_finish: None,
            buyer_taker_turnover: None,
        })
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MarketRsp {
    pub symbol: BgSymbol,
    base_coin: String,
    quote_coin: String,
    min_trade_num: Option<Decimal>,
    price_end_step: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    volume_place: u8,
    #[serde(deserialize_with = "de_from_str")]
    price_place: u8,
    pub size_multiplier: Decimal,
    #[serde(rename = "minTradeUSDT")]
    min_trade_usdt: Option<Decimal>,
    #[serde(deserialize_with = "de_from_str")]
    max_lever: u8,
    max_position_num: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    pub fund_interval: u8,
    #[serde(default, deserialize_with = "de_from_str")]
    pub min_order_qty: Decimal,
    #[serde(default, deserialize_with = "de_from_str")]
    pub max_order_qty: Decimal,
    // delivery_time: String,
    // 下架时间
    // off_time: String,
    /// 允许交易的时间 -1 表示可正常交易
    /// 接口查不到已下架的合约(=-1) 所以get_markets内暂无过滤已下架交易对
    pub limit_open_time: String,
}

impl Into<Market> for MarketRsp {
    fn into(self) -> Market {
        let prefix_mul = self.symbol.prefix_mul;
        let price_precision = self.price_place + (if prefix_mul == 1000 { 3 } else { 0 });
        let amount_size = prefix_mul.qty2base(self.size_multiplier);
        let raw_min_qty = prefix_mul.qty2base(self.min_trade_num.unwrap_or_default());

        // 向上取到 amount_size 的整数倍
        let min_qty = if amount_size.is_zero() {
            raw_min_qty
        } else {
            (raw_min_qty / amount_size).ceil() * amount_size
        };
        Market {
            exchange: Exchange::BitgetSwap,
            symbol: self.symbol.into(),
            base_asset: self.base_coin,
            quote_asset: self.quote_coin,
            tick_size: Decimal::new(1, price_precision.into()) * self.price_end_step,
            amount_size,
            price_precision,
            // 1000 开头的币价格都很低最小下单数量都很高，即便乘除1000之后 amount_precision 依然为零
            amount_precision: self.volume_place,
            min_qty,
            min_notional: self.min_trade_usdt.unwrap_or_default(),
            ..Default::default()
        }
    }
}

impl Into<MaxPosition> for MarketRsp {
    fn into(self) -> MaxPosition {
        // TODO prefix_mul
        MaxPosition {
            max_leverage: self.max_lever,
            max_sz: MaxSz::Amount(self.max_position_num),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FundingTimeRsp {
    pub symbol: BgSymbol,
    #[serde(deserialize_with = "de_from_str")]
    pub next_funding_time: u64,
    #[serde(deserialize_with = "de_from_str")]
    pub rate_period: u8,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FundingRateRsp {
    pub symbol: BgSymbol,
    pub funding_rate: Decimal,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum BusinessType {
    // 转账
    TransFromExchange,
    TransToExchange,
    TransFromContract,
    TransToContract,
    TransFromOtc,
    TransToOtc,
    TransFromCross,
    TransToCross,
    TransFromIsolated,
    TransToIsolated,
    // 手续费
    ContractSettleFee,
    // 强平
    ForceCloseLong,
    ForceCloseShort,
    BurstLongLossQuery,
    BurstShortLossQuery,
    BurstBuy,
    BurstSell,
    // 未知
    Unknown,
    // 其他
    OpenLong,
    OpenShort,
    CloseLong,
    CloseShort,
    ForceBuy,
    ForceSell,
    AppendMargin,
    AdjustDownLeverAppendMargin,
    ReduceMargin,
    AutoAppendMargin,
    CashGiftIssue,
    CashGiftRecycle,
    TrackingFollowPay,
    TrackingFollowBack,
    TrackingTraderIncome,
    Buy,
    Sell,
    BonusIssue,
    BonusRecycle,
    BonusExpired,
    DeliveryLong,
    DeliveryShort,
}

impl Into<IncomeType> for BusinessType {
    fn into(self) -> IncomeType {
        match self {
            Self::TransFromContract
            | Self::TransToContract
            | Self::TransFromCross
            | Self::TransToCross
            | Self::TransFromExchange
            | Self::TransFromIsolated
            | Self::TransToExchange
            | Self::TransToIsolated
            | Self::TransFromOtc
            | Self::TransToOtc => IncomeType::Transfer,
            Self::ContractSettleFee => IncomeType::FundingFee,
            Self::ForceCloseLong
            | Self::ForceCloseShort
            | Self::BurstBuy
            | Self::BurstSell
            | Self::BurstLongLossQuery
            | Self::BurstShortLossQuery => IncomeType::InsuranceClear,
            _ => IncomeType::Other,
        }
    }
}

impl BusinessType {
    pub fn from(income_type: IncomeType) -> Vec<Self> {
        match income_type {
            IncomeType::Transfer => vec![
                Self::TransFromContract,
                Self::TransToContract,
                Self::TransFromCross,
                Self::TransToCross,
                Self::TransFromExchange,
                Self::TransFromIsolated,
                Self::TransToExchange,
                Self::TransToIsolated,
                Self::TransFromOtc,
                Self::TransToOtc,
            ],
            IncomeType::FundingFee => vec![Self::ContractSettleFee],
            IncomeType::InsuranceClear => vec![
                Self::ForceCloseLong,
                Self::ForceCloseShort,
                Self::BurstBuy,
                Self::BurstSell,
                Self::BurstLongLossQuery,
                Self::BurstShortLossQuery,
            ],
            _ => vec![Self::Unknown],
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IncomeReq {
    #[serde(flatten)]
    base_symbol: BaseSymbolReq,
    business_type: Option<BusinessType>,
    start_time: Option<u64>,
    end_time: Option<u64>,
    limit: Option<u32>,
}

impl IncomeReq {
    pub fn new(
        symbol: Option<Symbol>,
        start_time: u64,
        end_time: u64,
        business_type: Option<BusinessType>,
        product_type: Option<ProductType>,
    ) -> Self {
        Self {
            base_symbol: BaseSymbolReq::new(symbol, product_type),
            business_type,
            start_time: Some(start_time),
            end_time: Some(end_time),
            limit: Some(100),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IncomeRsp {
    #[serde(deserialize_with = "de_default_on_null")]
    pub bills: Vec<Ledger>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Ledger {
    bill_id: Option<String>,
    symbol: Option<BgSymbol>,
    amount: Decimal,
    fee: Decimal,
    fee_coin: Option<String>,
    business_type: BusinessType,
    coin: String,
    #[serde(deserialize_with = "de_from_str")]
    c_time: u64,
}

impl Ledger {
    pub fn into(self) -> Vec<Income> {
        let mut incomes = Vec::with_capacity(2);
        if self.fee != Decimal::ZERO {
            let fee_income = Income {
                exchange: EXCHANGE,
                symbol: self.symbol.clone().map(|v| v.into()),
                asset: self.fee_coin.unwrap_or_else(|| USDT.to_string()),
                income: self.fee,
                income_type: IncomeType::Commission,
                time: DateTime::from_timestamp_millis(self.c_time as i64).unwrap(),
                trade_id: self.bill_id.clone(),
                info: Default::default(),
            };
            incomes.push(fee_income);
        }
        let base_income = Income {
            exchange: EXCHANGE,
            symbol: self.symbol.map(|v| v.into()),
            asset: self.coin,
            income: self.amount,
            income_type: self.business_type.into(),
            time: DateTime::from_timestamp_millis(self.c_time as i64).unwrap(),
            trade_id: self.bill_id,
            info: Default::default(),
        };
        incomes.push(base_income);

        incomes
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SetLeverageReq {
    #[serde(flatten)]
    symbol_req: SymbolReq,
    pub leverage: u8,
}

impl SetLeverageReq {
    pub fn new(symbol: Symbol, leverage: u8, product_type: Option<ProductType>) -> Self {
        Self {
            symbol_req: SymbolReq::new(Some(symbol), product_type),
            leverage,
        }
    }
}

#[derive(Deserialize)]
pub struct EmptyRsp {}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SetPosModeReq {
    product_type: ProductType,
    pos_mode: PosMode,
}

impl SetPosModeReq {
    pub fn new(in_dual_side: bool, product_type: ProductType) -> Self {
        let pos_mode = PosMode::new(in_dual_side);
        Self {
            product_type,
            pos_mode,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CommissionRateReq {
    symbol: BgSymbol,
    pub business_type: &'static str,
}

impl CommissionRateReq {
    pub fn new(symbol: Symbol, business_type: &'static str) -> Self {
        Self {
            symbol: BgSymbol::new(symbol, business_type == "spot"),
            business_type,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FeeRateRsp {
    pub taker_fee_rate: Decimal,
    pub maker_fee_rate: Decimal,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderIdReq<'a> {
    #[serde(flatten)]
    symbol_req: BaseSymbolReq,
    pub order_id: OrderId<'a>,
}

impl<'a> OrderIdReq<'a> {
    pub fn new(symbol: Symbol, order_id: OrderId<'a>, product_type: Option<ProductType>) -> Self {
        Self {
            symbol_req: BaseSymbolReq::new(Some(symbol), product_type),
            order_id,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaPlaceOrderReq {
    pub category: UtaCategory,
    pub symbol: BgSymbol,
    pub side: Side,
    pub order_type: UtaOrderType,
    pub time_in_force: UtaTimeInForce,
    pub qty: Decimal,
    pub price: Option<Decimal>,
    pub reduce_only: String,
    /// 单向持仓时不要传 posSide（文档：不要填，否则会报错）。`None` 必须省略字段，不能序列化为 null。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pos_side: Option<BgPosSide>,
    pub margin_mode: &'static str,
    pub client_oid: Option<String>,
}

impl UtaPlaceOrderReq {
    pub fn from(order: &Order, params: Option<PostOrderParams>, product_type: ProductType) -> Self {
        let prefix_mul = swap_prefix_mul_by_base(&order.symbol.base);
        let is_dual_side = params.as_ref().map(|x| x.is_dual_side).unwrap_or(false);
        let margin_mode = if params.as_ref().map(|x| x.is_cross).unwrap_or(true) {
            "crossed"
        } else {
            "isolated"
        };
        Self {
            category: product_type.uta_category(),
            symbol: BgSymbol::new(order.symbol.clone(), false),
            side: order.side,
            order_type: order.typ.into(),
            time_in_force: order.time_in_force.into(),
            qty: prefix_mul.qty2ex(order.amount),
            price: order.price.map(|price| prefix_mul.price2ex(price)),
            reduce_only: if order.reduce_only {
                YES.to_string()
            } else {
                "no".to_string()
            },
            // UTA futures require posSide only in hedge-mode. In one-way mode
            // open/close intent is expressed via side + reduceOnly.
            pos_side: is_dual_side.then_some(order.position_side.into()),
            margin_mode,
            client_oid: order.custom_order_id.clone(),
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaOrderInfoReq<'a> {
    pub symbol: BgSymbol,
    pub order_id: OrderId<'a>,
}

impl<'a> UtaOrderInfoReq<'a> {
    pub fn new(symbol: Symbol, order_id: OrderId<'a>) -> Self {
        Self {
            symbol: BgSymbol::new(symbol, false),
            order_id,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaPendingOrdersReq {
    pub category: UtaCategory,
    pub symbol: Option<BgSymbol>,
}

impl UtaPendingOrdersReq {
    pub fn new(symbol: Option<Symbol>, product_type: ProductType) -> Self {
        Self {
            category: product_type.uta_category(),
            symbol: symbol.map(|symbol| BgSymbol::new(symbol, false)),
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaCancelOrderReq<'a> {
    pub category: UtaCategory,
    pub symbol: BgSymbol,
    pub order_id: OrderId<'a>,
}

impl<'a> UtaCancelOrderReq<'a> {
    pub fn new(symbol: Symbol, order_id: OrderId<'a>, product_type: ProductType) -> Self {
        Self {
            category: product_type.uta_category(),
            symbol: BgSymbol::new(symbol, false),
            order_id,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaAmendOrderReq {
    pub category: UtaCategory,
    pub symbol: BgSymbol,
    pub order_id: String,
    pub new_client_oid: String,
    pub new_qty: Option<Decimal>,
    pub new_price: Option<Decimal>,
}

impl UtaAmendOrderReq {
    pub fn from(order: &Order, product_type: ProductType) -> Self {
        let prefix_mul = swap_prefix_mul_by_base(&order.symbol.base);
        Self {
            category: product_type.uta_category(),
            symbol: BgSymbol::new(order.symbol.clone(), false),
            order_id: order.order_id.clone(),
            new_client_oid: order
                .custom_order_id
                .clone()
                .unwrap_or_else(|| time_ms().to_string()),
            new_qty: Some(prefix_mul.qty2ex(order.amount)),
            new_price: order.price.map(|price| prefix_mul.price2ex(price)),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaOrderRsp {
    pub order_id: String,
    pub client_oid: Option<String>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaOrderInfoRsp {
    pub symbol: BgSymbol,
    #[serde(alias = "qty")]
    pub size: Decimal,
    pub order_id: String,
    pub client_oid: String,
    #[serde(rename = "cumExecQty", alias = "baseVolume")]
    pub base_volume: Decimal,
    #[serde(
        rename = "avgPrice",
        alias = "priceAvg",
        deserialize_with = "de_empty_str_to_default"
    )]
    pub price_avg: Decimal,
    #[serde(default)]
    pub fee: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    pub price: Decimal,
    pub order_status: UtaOrderState,
    pub side: Side,
    #[serde(rename = "timeInForce", alias = "force")]
    pub time_in_force: UtaTimeInForce,
    pub pos_side: BgPosSide,
    #[serde(rename = "cumExecValue", alias = "quoteVolume", default)]
    pub quote_volume: Decimal,
    pub order_type: UtaOrderType,
    pub trade_side: TradeSide,
    pub reduce_only: String,
    #[serde(
        rename = "createdTime",
        alias = "cTime",
        deserialize_with = "de_from_str"
    )]
    pub c_time: u64,
    #[serde(
        rename = "updatedTime",
        alias = "uTime",
        deserialize_with = "de_from_str"
    )]
    pub u_time: u64,
}

impl From<UtaOrderInfoRsp> for Order {
    fn from(value: UtaOrderInfoRsp) -> Self {
        let prefix_mul = value.symbol.prefix_mul;
        Self {
            exchange: EXCHANGE,
            symbol: value.symbol.into(),
            side: value.trade_side.side(value.pos_side),
            price: Some(prefix_mul.price2base(value.price)),
            amount: prefix_mul.qty2base(value.size),
            position_side: value.pos_side.to_pos_side(value.size.is_sign_positive()),
            reduce_only: value.reduce_only.eq_ignore_ascii_case(YES),
            typ: value.order_type.into(),
            time_in_force: value.time_in_force.into(),
            order_id: value.order_id,
            custom_order_id: Some(value.client_oid),
            state: value.order_status.into(),
            filled_amount: prefix_mul.qty2base(value.base_volume),
            avg_price: prefix_mul.price2base(value.price_avg),
            cum_filled_amount: value.quote_volume,
            fee: value.fee,
            posted_ns: value.c_time as i64 * 1_000_000,
            tick_ns: value.u_time as i64 * 1_000_000,
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UtaOrderListRsp {
    #[serde(default)]
    pub entrusted_list: Vec<UtaOrderInfoRsp>,
    #[serde(default)]
    pub list: Vec<UtaOrderInfoRsp>,
}

impl UtaOrderListRsp {
    pub fn into_orders(self) -> Vec<UtaOrderInfoRsp> {
        if !self.entrusted_list.is_empty() {
            self.entrusted_list
        } else {
            self.list
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
enum BgOrderState {
    Live,
    Orderbook,
    PartiallyFilled,
    Filled,
    Canceled,
}

impl Into<OrderState> for BgOrderState {
    fn into(self) -> OrderState {
        match self {
            Self::Live | Self::Orderbook => OrderState::New,
            Self::PartiallyFilled => OrderState::PartiallyFilled,
            Self::Filled => OrderState::Filled,
            Self::Canceled => OrderState::Cancelled,
        }
    }
}

impl Into<ExecutionType> for BgOrderState {
    fn into(self) -> ExecutionType {
        match self {
            Self::Live | Self::Orderbook => ExecutionType::New,
            Self::PartiallyFilled => ExecutionType::Trade,
            Self::Filled => ExecutionType::Trade,
            Self::Canceled => ExecutionType::Canceled,
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
enum Force {
    Ioc,
    Fok,
    Gtc,
    PostOnly,
}

impl Into<TimeInForce> for Force {
    fn into(self) -> TimeInForce {
        match self {
            Self::Ioc => TimeInForce::IOC,
            Self::Fok => TimeInForce::FOK,
            Self::Gtc => TimeInForce::GTC,
            Self::PostOnly => TimeInForce::MakerOnly,
        }
    }
}

// ord type
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub enum BgOrderType {
    Limit,
    Market,
}

impl Into<OrderType> for BgOrderType {
    fn into(self) -> OrderType {
        match self {
            Self::Limit => OrderType::Limit,
            Self::Market => OrderType::Market,
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct OrderDetailRsp {
    symbol: BgSymbol,
    size: Decimal,
    order_id: String,
    client_oid: String,
    base_volume: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    price_avg: Decimal,
    fee: Decimal,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    price: Decimal,
    #[serde(alias = "status")]
    state: BgOrderState,
    #[allow(dead_code)]
    side: Side,
    force: Force,
    pos_side: BgPosSide,
    quote_volume: Decimal,
    order_type: BgOrderType,
    trade_side: TradeSide,
    reduce_only: String,
    #[serde(deserialize_with = "de_from_str")]
    #[allow(dead_code)]
    c_time: u64,
    #[serde(deserialize_with = "de_from_str")]
    #[allow(dead_code)]
    u_time: u64,
}

impl Into<Order> for OrderDetailRsp {
    fn into(self) -> Order {
        let prefix_mul = self.symbol.prefix_mul;
        Order {
            exchange: EXCHANGE,
            symbol: self.symbol.into(),
            side: self.trade_side.side(self.pos_side),
            price: Some(prefix_mul.price2base(self.price)),
            amount: prefix_mul.qty2base(self.size),
            position_side: self.pos_side.to_pos_side(self.size.is_sign_positive()),
            reduce_only: self.reduce_only.to_ascii_lowercase() == YES,
            typ: self.order_type.into(),
            time_in_force: self.force.into(),
            order_id: self.order_id,
            custom_order_id: Some(self.client_oid),
            user_id: 0,
            state: self.state.into(),
            filled_amount: self.base_volume,
            avg_price: self.price_avg,
            cum_filled_amount: self.quote_volume,
            entry_price: Decimal::ZERO,
            fee: self.fee,
            // TODO new param
            last_price: Decimal::ZERO,
            last_amount: Decimal::ZERO,
            pnl: Decimal::ZERO,
            fee_ccy: String::new(),
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderListRsp {
    #[serde(deserialize_with = "de_default_on_null")]
    pub(super) entrusted_list: Vec<OrderDetailRsp>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AmendOrderReq {
    #[serde(flatten)]
    symbol_req: BaseSymbolReq,
    pub order_id: String,
    pub new_client_oid: String,
    pub new_size: Option<Decimal>,
    pub new_price: Option<Decimal>,
}

impl AmendOrderReq {
    pub fn from(order: &Order, product_type: Option<ProductType>) -> Self {
        // FIXME prefix_mul
        Self {
            symbol_req: BaseSymbolReq::new(Some(order.symbol.clone()), product_type),
            order_id: order.order_id.clone(),
            new_client_oid: order
                .custom_order_id
                .clone()
                .unwrap_or_else(|| time_ms().to_string()),
            new_size: Some(order.amount),
            new_price: Some(order.price.unwrap_or(Decimal::ZERO)),
        }
    }
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TradeRsp {
    pub ts: u64,
    pub price: Decimal,
    pub size: Decimal,
    /// TODO 不确定是不是 maker 方的挂单方向
    pub side: Side,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub trade_id: u64,
}

impl TradeRsp {
    pub fn to_trade(self, symbol: Symbol) -> Trade {
        let prefix_mul = swap_prefix_mul_by_base(&symbol.base);
        Trade {
            exchange: EXCHANGE,
            id: self.trade_id,
            time_ms: self.ts,
            symbol,
            price: prefix_mul.price2base(self.price),
            amount: prefix_mul.qty2base(self.size),
            is_buyer_maker: self.side == Side::Buy,
            count: 1,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct FeeDetail {
    fee_coin: String,
    fee: Decimal,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OrderDetailWs {
    order_id: String,
    client_oid: String,
    #[serde(deserialize_with = "de_empty_str_to_default")]
    price: Decimal,
    size: Decimal,
    order_type: BgOrderType,
    force: Force,
    #[allow(dead_code)]
    side: Side,
    pos_side: BgPosSide,
    #[allow(dead_code)]
    pos_mode: PosMode,
    #[allow(dead_code)]
    trade_side: TradeSide,
    fill_price: Option<Decimal>,
    base_volume: Option<Decimal>,
    fill_fee_coin: Option<String>,
    acc_base_volume: Decimal,
    price_avg: Option<Decimal>,
    status: BgOrderState,
    pnl: Option<Decimal>,
    #[serde(deserialize_with = "de_from_str")]
    u_time: u64,
    #[serde(deserialize_with = "de_from_str")]
    c_time: u64,
    reduce_only: String,
    fee_detail: Vec<FeeDetail>,
}

impl OrderDetailWs {
    pub fn to_order(self, symbol: Symbol) -> Order {
        let prefix_mul = swap_prefix_mul_by_base(&symbol.base);
        let reduce_only = self.reduce_only == YES;
        Order {
            exchange: EXCHANGE,
            symbol,
            side: self.trade_side.side(self.pos_side),
            price: Some(prefix_mul.price2base(self.price)),
            amount: prefix_mul.qty2base(self.size),
            position_side: self.pos_side.to_pos_side(self.size.is_sign_positive()),
            reduce_only,
            typ: self.order_type.into(),
            time_in_force: self.force.into(),
            order_id: self.order_id,
            custom_order_id: Some(self.client_oid),
            state: self.status.into(),
            filled_amount: prefix_mul.qty2base(self.acc_base_volume),
            avg_price: prefix_mul.price2base(self.price_avg.unwrap_or_default()),
            fee: self.fee_detail.iter().map(|v| v.fee).sum(),
            last_price: prefix_mul.price2base(self.fill_price.unwrap_or_default()),
            last_amount: prefix_mul.qty2base(self.base_volume.unwrap_or_default()),
            pnl: self.pnl.unwrap_or_default(),
            fee_ccy: self.fill_fee_coin.unwrap_or_else(|| USDT.to_string()),
            ..Default::default()
        }
    }
}

impl OrderDetailWs {
    pub fn to_execution(&self, symbol: Symbol) -> Execution {
        // FIXME prefix_mul
        Execution {
            time_ms: self.c_time,
            local_time_ms: self.u_time,
            exchange: EXCHANGE,
            symbol,
            execution_type: self.status.clone().into(),
            last_price: self.fill_price.unwrap_or_default(),
            last_amount: self.base_volume.unwrap_or_default(),
            order_id: self.order_id.clone(),
            custom_order_id: self.client_oid.clone(),
            filled_amount: self.acc_base_volume,
            average_price: self.price_avg.unwrap_or_default(),
            side: Some(self.trade_side.clone().side(self.pos_side)),
            fee: None,
        }
    }
}

#[derive(Deserialize)]
pub struct ServerTime {
    #[serde(rename = "serverTime")]
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub server_time: u64,
}

#[derive(Deserialize)]
pub struct AccountInfoRsp {
    #[serde(rename = "userId")]
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub user_id: u64,
}

#[derive(Serialize, Debug, Clone, Copy, Deserialize, Default)]
#[allow(dead_code)]
#[serde(rename_all = "snake_case")]
pub enum PlanType {
    NormalPlan,
    TrackPlan,
    #[default]
    ProfitLoss,
    ProfitPlan,
    LossPlan,
    PosProfit,
    PosLoss,
    MovingPlan,
}

#[derive(Serialize, Debug)]
#[allow(dead_code)]
#[serde(rename_all = "snake_case")]
pub enum MarginMode {
    Isolated,
    Crossed,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
#[allow(dead_code)]
#[allow(clippy::enum_variant_names)]
#[serde(rename_all = "snake_case")]
pub enum TriggerType {
    MarkPrice,
    FillPrice,
    IndexPrice,
}

#[derive(Serialize, Debug)]
#[allow(dead_code)]
#[serde(rename_all = "UPPERCASE")]
pub enum ReduceOnly {
    Yes,
    No,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlacePlanOrderReq {
    plan_type: PlanType,
    symbol: BgSymbol,
    product_type: ProductType,
    margin_mode: MarginMode,
    margin_coin: String,
    size: Decimal,
    #[serde(skip_serializing_if = "Option::is_none")]
    price: Option<Decimal>,
    trigger_price: Decimal,
    trigger_type: TriggerType,
    side: Side,
    trade_side: Option<TradeSide>,
    order_type: &'static str,
    client_oid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reduce_only: Option<ReduceOnly>,
}

impl PlacePlanOrderReq {
    pub fn new(order: &PlanOrder, product_type: ProductType, is_dual_side: bool) -> Self {
        let margin_coin = order.symbol.quote.to_string();
        let (price, order_type) = match order.action {
            TriggerAction::Limit(p) => (Some(p), "limit"),
            TriggerAction::Market => (None, "market"),
        };
        let (trigger_price, trigger_type) = match order.price {
            TriggerPrice::MarkPrice(p) => (p, TriggerType::MarkPrice),
            TriggerPrice::ContractPrice(p) => (p, TriggerType::FillPrice),
        };
        let (reduce_only, trade_side) = if is_dual_side {
            let trade_side = match (order.side, order.position_side) {
                (Side::Buy, PosSide::Long) | (Side::Sell, PosSide::Short) => Some(TradeSide::open),
                _ => None,
            };

            (None, trade_side)
        } else {
            let reduce_only = match (order.position_side, order.side) {
                (PosSide::Long, Side::Sell) | (PosSide::Short, Side::Buy) => Some(ReduceOnly::Yes),
                _ => None,
            };
            (reduce_only, None)
        };
        Self {
            plan_type: PlanType::NormalPlan,
            symbol: BgSymbol::new(order.symbol.to_owned(), false),
            product_type,
            margin_mode: MarginMode::Crossed,
            margin_coin,
            size: order.amount,
            price,
            trigger_price,
            trigger_type,
            side: order.side,
            order_type,
            client_oid: order.custom_order_id.clone(),
            reduce_only,
            trade_side,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlacePlanOrderRsp {
    pub order_id: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CancelPlanOrderReq<'a> {
    order_id_list: Vec<OrderIdList<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    symbol: Option<BgSymbol>,
    product_type: ProductType,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderIdList<'a> {
    order_id: OrderId<'a>,
}

impl<'a> CancelPlanOrderReq<'a> {
    pub fn new(symbol: Option<Symbol>, product_type: ProductType, order_id: OrderId<'a>) -> Self {
        Self {
            order_id_list: vec![OrderIdList { order_id }],
            symbol: symbol.map(|v| BgSymbol::new(v, false)),
            product_type,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum PlanOrderState {
    Live,
    Cancelled,
    Executing,
    Executed,
    FailExecute,
}

impl From<PlanOrderState> for OrderState {
    fn from(state: PlanOrderState) -> Self {
        match state {
            PlanOrderState::Live => OrderState::New,
            PlanOrderState::Executing => OrderState::PartiallyFilled,
            PlanOrderState::Executed => OrderState::Filled,
            PlanOrderState::Cancelled => OrderState::Cancelled,
            PlanOrderState::FailExecute => OrderState::Cancelled,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlanOrderWs {
    inst_id: BgSymbol,
    order_id: String,
    client_oid: String,
    trigger_price: Decimal,
    trigger_type: TriggerType,
    price: Decimal,
    size: Decimal,
    order_type: String,
    side: Side,
    #[serde(default = "default_pos_side")]
    pos_side: String,
    status: PlanOrderState,
}

fn default_pos_side() -> String {
    "long".to_string()
}

impl From<PlanOrderWs> for PlanOrder {
    fn from(order: PlanOrderWs) -> Self {
        let price = match order.trigger_type {
            TriggerType::MarkPrice => TriggerPrice::MarkPrice(order.trigger_price),
            TriggerType::FillPrice => TriggerPrice::ContractPrice(order.trigger_price),
            TriggerType::IndexPrice => {
                log::error!("unsupported trigger type: {:?}", order.trigger_type);
                TriggerPrice::MarkPrice(order.trigger_price)
            }
        };
        let action = match order.order_type.as_str() {
            "limit" => TriggerAction::Limit(order.price),
            "market" => TriggerAction::Market,
            _ => unreachable!(),
        };
        let position_side = match order.pos_side.as_str() {
            "long" => PosSide::Long,
            "short" => PosSide::Short,
            _ => unreachable!(),
        };
        Self {
            symbol: order.inst_id.into(),
            custom_order_id: Some(order.client_oid),
            price,
            action,
            amount: order.size,
            side: order.side,
            position_side,
            state: order.status.into(),
            order_id: order.order_id,
            exchange: EXCHANGE,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GetPlanOrderRequest {
    pub order_id: Option<String>,
    pub client_oid: Option<String>,
    pub plan_type: PlanType,
    pub symbol: Option<BgSymbol>,
    pub product_type: ProductType,

    #[serde(rename = "startTime")]
    pub start_time_ms: Option<u64>,
    #[serde(rename = "endTime")]
    pub end_time_ms: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryPlanOrder {
    pub plan_type: PlanType,
    pub symbol: BgSymbol,
    pub size: Decimal,
    pub order_id: String,
    pub client_oid: Option<String>,
    #[serde(deserialize_with = "de_empty_str_to_none")]
    pub price: Option<Decimal>,
    #[serde(deserialize_with = "de_empty_str_to_none")]
    pub callback_ratio: Option<Decimal>,
    #[serde(deserialize_with = "de_empty_str_to_none")]
    pub trigger_price: Option<Decimal>,
    pub trigger_type: Option<TriggerType>,
    pub side: Side,
    pub pos_side: BgPosSide,
    pub trade_side: TradeSide,
    pub order_type: BgOrderType,

    #[serde(deserialize_with = "de_none_on_null")]
    pub stop_loss_trigger_price: Option<Decimal>,
    #[serde(deserialize_with = "de_none_on_null")]
    pub stop_loss_trigger_type: Option<TriggerType>,

    #[serde(deserialize_with = "de_none_on_null")]
    pub stop_surplus_trigger_price: Option<Decimal>,
    #[serde(deserialize_with = "de_none_on_null")]
    pub stop_surplus_trigger_type: Option<TriggerType>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QueryPlanOrderData {
    #[serde(deserialize_with = "de_default_on_null")]
    pub(crate) entrusted_list: Vec<QueryPlanOrder>,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GetOrderParam {
    pub symbol: BgSymbol,
    pub product_type: ProductType,
    pub order_id: String,
}
