use super::prelude::*;
use common::serde_aux::de_from_str;
use rustc_hash::FxHashMap;

/// dydx只有usdc当保证金 usdc/usdt汇率也得监控下 不然像23年3月那样usdc脱锚了 还继续当作1usdt用来算价差 不然可能会有问题
#[derive(PartialEq, Eq, Hash, Clone)]
pub struct DydxSymbol(Symbol);

/// The side of the position. LONG or SHORT.
#[derive(Deserialize, Debug)]
pub struct DydxPosSide(PosSide);

#[test]
fn test_dydx_pos_side_deserialize() {
    serde_plain::from_str::<DydxPosSide>("LONG").unwrap();
    serde_plain::from_str::<DydxPosSide>("SHORT").unwrap();
}

impl Serialize for DydxSymbol {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}
impl<'de> Deserialize<'de> for DydxSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let symbol = String::deserialize(deserializer)?;
        let base = unsafe { symbol.get_unchecked(0..(symbol.len() - "-USD".len())) };

        Ok(Self(Symbol {
            base: base.to_string(),
            // dydx v3/v4 只有 USDC 合约
            quote: QuoteCcy::USDC,
        }))
    }
}

impl std::fmt::Display for DydxSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-USD", self.0.base)
    }
}
impl std::fmt::Debug for DydxSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl From<Symbol> for DydxSymbol {
    fn from(value: Symbol) -> Self {
        Self(value)
    }
}
impl From<DydxSymbol> for Symbol {
    fn from(value: DydxSymbol) -> Self {
        value.0
    }
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DydxMarket {
    pub market: DydxSymbol,
    pub status: String,
    pub r#type: String,

    index_price: Decimal,
    oracle_price: Decimal,

    price_change24_h: Decimal,
    trades24_h: Decimal,
    volume24_h: Decimal,

    step_size: Decimal,
    tick_size: Decimal,
    min_order_size: Decimal,

    initial_margin_fraction: Decimal,
    maintenance_margin_fraction: Decimal,
}

impl From<DydxMarket> for Market {
    fn from(v: DydxMarket) -> Self {
        Self {
            symbol: v.market.clone().into(),
            base_asset: v.market.0.base,
            quote_asset: v.market.0.quote.to_string(),
            tick_size: v.tick_size,
            amount_size: v.step_size,
            price_precision: v.tick_size.scale() as u8,
            amount_precision: v.step_size.scale() as u8,
            min_qty: v.min_order_size,
            min_notional: v.min_order_size * v.oracle_price.min(v.index_price),
            ..Default::default()
        }
    }
}

impl From<DydxMarket> for Ticker {
    fn from(v: DydxMarket) -> Self {
        Self {
            symbol: v.market.into(),
            last_price: v.oracle_price,
            volume: v.volume24_h / v.oracle_price,
            quote_volume: v.volume24_h,
            price_change: v.price_change24_h,
            price_change_percent: (v.price_change24_h / v.oracle_price * Decimal::ONE_HUNDRED)
                .trunc_with_scale(4),
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct MarketsRsp {
    pub markets: FxHashMap<DydxSymbol, DydxMarket>,
}

#[derive(Deserialize)]
pub struct OrderBookRest {
    #[serde(default)]
    pub asks: Vec<OrderBookItem>,
    #[serde(default)]
    pub bids: Vec<OrderBookItem>,
}

#[derive(Deserialize)]
pub struct OrderBookItem {
    price: Decimal,
    size: Decimal,
}

impl From<OrderBookRest> for OrderBook {
    fn from(v: OrderBookRest) -> Self {
        Self {
            exchange: EXCHANGE,
            asks: v.asks.into_iter().map(|x| (x.price, x.size)).collect(),
            bids: v.bids.into_iter().map(|x| (x.price, x.size)).collect(),
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
pub struct OrderBookWs {
    #[serde(default)]
    pub asks: Vec<(Decimal, Decimal)>,
    #[serde(default)]
    pub bids: Vec<(Decimal, Decimal)>,
}

#[derive(Serialize)]
pub struct KlineQuery {
    /// 1MIN, 1DAY
    pub resolution: &'static str,
    #[serde(rename = "fromISO")]
    pub from: Option<DateTime<Utc>>,
    #[serde(rename = "toISO")]
    pub to: Option<DateTime<Utc>>,
    /// max 100
    pub limit: Option<u8>,
}

// {"startedAt":"2023-11-29T02:26:00.000Z","updatedAt":"2023-11-29T02:26:20.972Z","market":"ETH-USD","resolution":"1MIN","low":"2052.8","high":"2052.8","open":"2052.8","close":"2052.8","baseTokenVolume":"0.02","trades":"1","usdVolume":"41.056","startingOpenInterest":"56266.016"}
#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DydxKline {
    pub started_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    market: DydxSymbol,
    resolution: String,
    high: Decimal,
    low: Decimal,
    open: Decimal,
    close: Decimal,
    base_token_volume: Decimal,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    trades: u32,
    usd_volume: Decimal,
    /// 当前时间段持仓总数
    starting_open_interest: Decimal,
}
impl From<DydxKline> for Kline {
    fn from(v: DydxKline) -> Self {
        debug_assert_eq!(v.resolution, "1MIN");
        let start = v.started_at.timestamp_millis() as u64;
        Self {
            start_ms: start,
            end_ms: start + 60 * 1000,
            high: v.high,
            low: v.low,
            open: v.open,
            close: v.close,
            volume: v.base_token_volume,
            turnover: v.usd_volume,
            trades: Some(v.trades),
            buyer_taker_volume: None,
            buyer_taker_turnover: None,
            is_finish: None,
        }
    }
}
#[cfg(not)]
/// 用日k线去算最近24小时涨跌幅是不准的，因为日k线是当天0点至今的数据而且还未完结
impl From<DydxKline> for Ticker {
    fn from(v: DydxKline) -> Self {
        debug_assert_eq!(v.resolution, "1DAY");
    }
}

#[derive(Deserialize)]
pub struct KlineRsp {
    pub candles: Vec<DydxKline>,
}

#[derive(Deserialize)]
pub struct TradeRsp {
    pub trades: Vec<DydxTrade>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DydxTrade {
    side: String,
    size: Decimal,
    price: Decimal,
    created_at: DateTime<Utc>,
    #[allow(dead_code)]
    liquidation: bool,
}

impl DydxTrade {
    pub fn to_trade(self, s: DydxSymbol) -> Trade {
        let v = self;
        let time_ms = v.created_at.timestamp() as u64;
        Trade {
            exchange: EXCHANGE,
            id: time_ms,
            time_ms,
            symbol: s.into(),
            price: v.price,
            amount: v.size,
            is_buyer_maker: v.side == "BUY",
            count: 1,
        }
    }
}

#[derive(Deserialize)]
pub struct AccountsRsp {
    pub accounts: [DydxAccount; 1],
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DydxAccount {
    pub stark_key: String,
    #[serde(deserialize_with = "de_from_str")]
    pub account_number: u32,
    /// uuid
    pub id: String,

    // pendingDeposits
    // pendingWithdrawals
    /// 资产估值(in USD)
    pub equity: Decimal,
    /// 可用余额
    pub free_collateral: Decimal,
    /// Human readable quote token balance. Can be negative.
    pub quote_balance: Decimal,

    pub open_positions: FxHashMap<DydxSymbol, DydxPosition>,
}

impl From<DydxAccount> for Account {
    fn from(value: DydxAccount) -> Self {
        let pnl = value
            .open_positions
            .into_iter()
            .map(|x| x.1.unrealized_pnl)
            .sum();
        Self {
            exchange: EXCHANGE,
            balance: value.equity + pnl,
            margin_balance: value.equity + pnl,
            available_balance: value.free_collateral,
            frozen_balance: value.equity - value.free_collateral,
            unrealized_pnl: pnl,
            assets: vec![],
            max_withdraw: value.free_collateral,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DydxPosition {
    pub market: DydxSymbol,
    pub status: String,
    pub side: DydxPosSide,
    pub entry_price: Decimal,
    pub exit_price: Option<Decimal>,
    pub size: Decimal,

    pub realized_pnl: Decimal,
    pub unrealized_pnl: Decimal,
    pub created_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,

    /// Sum of all funding payments for this position.
    pub net_funding: Decimal,
    pub sum_open: Decimal,
    pub sum_close: Decimal,
}

impl From<DydxPosition> for Position {
    fn from(v: DydxPosition) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: v.market.into(),
            position_side: v.side.0,
            entry_price: v.entry_price,
            position_amt: v.size,
            unrealized_profit: v.unrealized_pnl,
            open_time: Some(v.created_at.naive_utc()),
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
pub struct PositionsRsp {
    pub positions: Vec<DydxPosition>,
}
