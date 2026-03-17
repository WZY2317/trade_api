use crate::swap::{BaseSymbolReq, BgSymbol, BgTimeInForce, KlineReq};
use chrono::DateTime;
use common::{serde_aux::de_from_str, time_ns, Error};
use ex_core::*;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::rest::EXCHANGE;

impl KlineReq {
    pub fn without_type(symbol: Symbol, begin_ms: u64, end_ms: u64) -> Self {
        Self {
            base_symbol: BaseSymbolReq::without_type(Some(symbol)),
            granularity: "1min",
            start_time: Some(begin_ms),
            end_time: Some(end_ms),
        }
    }
}

impl BaseSymbolReq {
    pub fn without_type(symbol: Option<Symbol>) -> Self {
        let symbol = symbol.map(|x| BgSymbol::new(x, true));
        Self {
            symbol,
            product_type: None,
        }
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MarketRsp {
    symbol: BgSymbol,
    base_coin: String,
    quote_coin: String,
    min_trade_amount: Decimal,
    max_trade_amount: Decimal,
    taker_fee_rate: Decimal,
    maker_fee_rate: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    price_precision: u8,
    #[serde(deserialize_with = "de_from_str")]
    quantity_precision: u8,
    quote_precision: Decimal,
    min_trade_usdt: Option<Decimal>,
}

impl Into<Market> for MarketRsp {
    fn into(self) -> Market {
        Market {
            exchange: Exchange::BitgetSpot,
            symbol: self.symbol.inner,
            base_asset: self.base_coin,
            quote_asset: self.quote_coin,
            tick_size: Decimal::new(1, self.price_precision as u32),
            amount_size: self.min_trade_amount,
            price_precision: self.price_precision,
            amount_precision: self.quantity_precision,
            min_qty: if self.min_trade_amount.is_zero() {
                Decimal::new(1, self.quantity_precision.into())
            } else {
                self.min_trade_amount
            },
            max_qty: self.max_trade_amount,
            min_notional: self.min_trade_usdt.unwrap_or_default(),
            max_notional: Decimal::MAX,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UserInfoRsp {
    #[serde(deserialize_with = "de_from_str")]
    pub user_id: u64,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AccountRsp {
    pub coin: String,
    pub available: Decimal,
    pub frozen: Decimal,
    pub locked: Decimal,
}

impl Into<Asset> for AccountRsp {
    fn into(self) -> Asset {
        Asset {
            asset: self.coin,
            balance: self.available + self.frozen + self.locked,
            available_balance: self.available,
            frozen_balance: self.frozen,
            unrealized_pnl: Decimal::ZERO,
        }
    }
}

impl From<AccountRsp> for Position {
    fn from(value: AccountRsp) -> Self {
        Position {
            exchange: EXCHANGE,
            symbol: Symbol::new(&value.coin),
            position_amt: value.available + value.frozen,
            leverage: 1,
            ..Default::default()
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
enum BusinessType {
    Deposit,
    Withdraw,
    Buy,
    Sell,
    #[serde(rename = "deduction of handling fee")]
    DeductionOfHandlingFee,
    TransferIn,
    TransferOut,
    #[serde(rename = "rebate rewards")]
    RebateRewards,
    #[serde(rename = "airdrop rewards")]
    AirdropRewards,
    #[serde(rename = "USDT contract rewards")]
    USDTContractRewards,
    #[serde(rename = "mix contract rewards")]
    MixContractRewards,
    SystemLock,
    UserLock,
    #[serde(rename = "ORDER_DEALT_IN")]
    OrderDealtIn,
}

impl Into<IncomeType> for BusinessType {
    fn into(self) -> IncomeType {
        match self {
            Self::TransferIn => IncomeType::Transfer,
            Self::RebateRewards => IncomeType::ReferralKickback,
            Self::OrderDealtIn => IncomeType::Commission,
            _ => IncomeType::Other,
        }
    }
}

impl TryFrom<IncomeType> for BusinessType {
    type Error = Error;

    fn try_from(value: IncomeType) -> Result<Self, Self::Error> {
        let typ = match value {
            IncomeType::Transfer => Self::TransferIn,
            IncomeType::ReferralKickback => Self::RebateRewards,
            IncomeType::Commission => Self::OrderDealtIn,
            _ => return Err(Error::new("invalid income type")),
        };
        Ok(typ)
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IncomeReq {
    pub coin: Option<String>,
    pub group_type: Option<String>,
    business_type: Option<BusinessType>,
    pub start_time: i64,
    pub end_time: i64,
}

impl IncomeReq {
    pub fn new(
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Self, Error> {
        let business_type = match income_type {
            Some(IncomeType::Other) => None,
            Some(income) => Some(BusinessType::try_from(income)?),
            _ => None,
        };
        Ok(Self {
            coin: symbol.map(|s| s.base.to_string()),
            group_type: None,
            business_type,
            start_time: begin_ms as _,
            end_time: end_ms as _,
        })
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IncomeRsp {
    #[serde(deserialize_with = "de_from_str")]
    c_time: i64,
    coin: String,
    business_type: BusinessType,
    size: Decimal,
    bill_id: String,
    fees: Decimal,
}

impl Into<Income> for IncomeRsp {
    fn into(self) -> Income {
        let income = match self.business_type {
            BusinessType::OrderDealtIn => self.fees,
            _ => self.size,
        };
        Income {
            exchange: EXCHANGE,
            symbol: Some(Symbol::new(&self.coin)),
            asset: self.coin,
            income,
            income_type: self.business_type.into(),
            time: DateTime::from_timestamp_millis(self.c_time).unwrap(),
            trade_id: Some(self.bill_id),
            info: "".to_string(),
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum AccountType {
    Spot,
    // P2p,
    CoinFutures,
    UsdtFutures,
    // UsdcFutures,
    CrossedMargin,
    IsolatedMargin,
}

impl From<AccountSymbol> for AccountType {
    fn from(value: AccountSymbol) -> Self {
        match value {
            AccountSymbol::Spot => Self::Spot,
            AccountSymbol::UsdtFuture => Self::UsdtFutures,
            AccountSymbol::CoinFuture => Self::CoinFutures,
            AccountSymbol::IsolatedMargin => Self::IsolatedMargin,
            AccountSymbol::Margin => Self::CrossedMargin,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TransferReq {
    from_type: AccountType,
    to_type: AccountType,
    amount: Decimal,
    coin: String,
}

impl From<Transfer> for TransferReq {
    fn from(value: Transfer) -> Self {
        Self {
            from_type: value.from.into(),
            to_type: value.to.into(),
            amount: value.amount,
            coin: value.asset,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubTransferReq {
    pub from_type: AccountType,
    pub to_type: AccountType,
    pub amount: Decimal,
    pub coin: String,
    pub from_user_id: String,
    pub to_user_id: String,
}

impl From<SubTransfer> for SubTransferReq {
    fn from(value: SubTransfer) -> Self {
        Self {
            from_type: value.from_account_type.into(),
            to_type: value.to_account_type.into(),
            amount: value.amount,
            coin: value.asset,
            from_user_id: value.from_account.unwrap_or_default(),
            to_user_id: value.to_account.unwrap_or_default(),
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum TransferType {
    OnChain,
    InternalTransfer,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawReq {
    coin: String,
    address: String,
    size: Decimal,
    transfer_type: TransferType,
    chain: BgChain,
    tag: Option<String>,
}

impl From<Withdraw> for WithdrawReq {
    fn from(value: Withdraw) -> Self {
        let transfer_type = if value.is_local {
            TransferType::InternalTransfer
        } else {
            TransferType::OnChain
        };
        Self {
            coin: value.coin,
            address: value.address,
            size: value.amount,
            transfer_type,
            chain: value.network.into(),
            tag: value.address_tag,
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderDetailReq {
    order_id: Option<String>,
}

impl OrderDetailReq {
    pub fn new(order_id: Option<String>) -> Self {
        Self { order_id }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    Init,
    Live,
    New,
    PartiallyFilled,
    Filled,
    Cancelled,
}

impl Into<OrderState> for OrderStatus {
    fn into(self) -> OrderState {
        match self {
            Self::Init | Self::Live | Self::New => OrderState::New,
            Self::PartiallyFilled => OrderState::PartiallyFilled,
            Self::Filled => OrderState::Filled,
            Self::Cancelled => OrderState::Cancelled,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderDetailRsp {
    #[serde(deserialize_with = "de_from_str")]
    user_id: u64,
    symbol: BgSymbol,
    order_id: String,
    client_oid: String,
    price: Decimal,
    size: Decimal,
    order_type: String,
    side: Side,
    status: OrderStatus,
    price_avg: Decimal,
    base_volume: Decimal,
    quote_volume: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    #[allow(dead_code)]
    c_time: u64,
    #[serde(deserialize_with = "de_from_str")]
    #[allow(dead_code)]
    u_time: u64,
    fee_detail: FeeDetail,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FeeDetail {
    pub new_fees: NewFees,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct NewFees {
    pub c: Decimal,
    pub d: Decimal,
    pub r: Decimal,
    pub t: Decimal,
}

impl Into<Order> for OrderDetailRsp {
    fn into(self) -> Order {
        let fee_ccy = self.symbol.inner.quote.to_string();
        Order {
            exchange: EXCHANGE,
            symbol: self.symbol.inner,
            side: self.side,
            price: Some(self.price),
            amount: self.size,
            position_side: PosSide::Long,
            reduce_only: false,
            typ: parse_order_type(&self.order_type),
            time_in_force: Default::default(),
            order_id: self.order_id,
            custom_order_id: Some(self.client_oid),
            user_id: self.user_id,
            state: self.status.into(),
            filled_amount: self.base_volume,
            avg_price: self.price_avg,
            last_amount: self.base_volume,
            last_price: self.price_avg,
            pnl: Decimal::ZERO,
            fee: self.fee_detail.new_fees.r,
            fee_ccy,
            cum_filled_amount: self.quote_volume,
            entry_price: self.quote_volume,
            ..Default::default()
        }
    }
}

pub fn parse_order_type(typ: &str) -> OrderType {
    if typ == "limit" {
        OrderType::Limit
    } else {
        OrderType::Market
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OpenOrderDetailRsp {
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    user_id: u64,
    symbol: BgSymbol,
    order_id: String,
    client_oid: String,
    price_avg: Decimal,
    size: Decimal,
    order_type: String,
    side: Side,
    status: OrderStatus,
    base_price: Decimal,
    base_volume: Decimal,
    quote_volume: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    #[allow(dead_code)]
    c_time: u64,
    #[serde(deserialize_with = "de_from_str")]
    #[allow(dead_code)]
    u_time: u64,
}

impl Into<Order> for OpenOrderDetailRsp {
    fn into(self) -> Order {
        let fee_ccy = self.symbol.inner.quote.to_string();
        Order {
            exchange: EXCHANGE,
            symbol: self.symbol.inner,
            side: self.side,
            price: Some(self.price_avg),
            amount: self.size,
            position_side: PosSide::Long,
            reduce_only: false,
            typ: parse_order_type(&self.order_type),
            time_in_force: Default::default(),
            order_id: self.order_id,
            custom_order_id: Some(self.client_oid),
            user_id: self.user_id,
            state: self.status.into(),
            filled_amount: self.base_volume,
            avg_price: self.base_price,
            last_amount: self.base_volume,
            last_price: self.base_price,
            pnl: Decimal::ZERO,
            fee: Decimal::ZERO,
            fee_ccy,
            cum_filled_amount: self.quote_volume,
            entry_price: self.quote_volume,
            ..Default::default()
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CookieOrderReq {
    // 交易对， BTCUSDT_UMCBL， 测试网为 SBTCSUSDT_SUMCBL
    pub symbol_id: String,
    // 委托数量
    pub delegate_count: Decimal,
    // 委托类型， 0: 限价委托， 1: 市价委托
    pub order_type: u16,
    // 委托方向， 1: 做多， 2: 做空, 3: 平仓
    pub delegate_type: u16,
    pub time_in_force: Option<u16>,
    // 委托价格
    pub delegate_price: Option<Decimal>,
    // 语言类型， 1
    pub language_type: u16,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_oid: Option<String>,
}

impl From<&Order> for CookieOrderReq {
    fn from(order: &Order) -> Self {
        let symbol_id = format!("{}_SPBL", BgSymbol::new(order.symbol.clone(), true));
        let (delegate_price, delegate_type) = match order.side {
            Side::Buy => (Some(order.price), 21),
            Side::Sell => (Some(order.price), 22),
        };

        let time_in_force = match order.time_in_force {
            TimeInForce::GTC => 0,
            TimeInForce::MakerOnly => 1,
            TimeInForce::FOK => 2,
            TimeInForce::IOC => 3,
        };
        Self {
            symbol_id,
            client_oid: order.custom_order_id.clone(),
            delegate_count: order.amount,
            order_type: order.typ as _,
            delegate_type,
            time_in_force: Some(time_in_force),
            delegate_price: delegate_price.unwrap(),
            language_type: 1,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CookieOrderRsp {
    pub client_oid: Option<String>,
    pub order_id: String,
}

#[allow(dead_code)]
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderHistoryReq<'a> {
    symbol: BgSymbol,
    order_id: Option<OrderId<'a>>,
    start_time: Option<u64>,
    end_time: Option<u64>,
}

impl<'a> OrderHistoryReq<'a> {
    pub fn new(
        symbol: Symbol,
        order_id: Option<OrderId<'a>>,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
    ) -> Self {
        Self {
            symbol: BgSymbol::new(symbol, true),
            order_id,
            start_time: begin_ms,
            end_time: end_ms,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderHistoryRsp {
    symbol: BgSymbol,
    #[serde(deserialize_with = "de_from_str")]
    trade_id: u64,
    side: Side,
    price_avg: Decimal,
    size: Decimal,
    #[serde(deserialize_with = "de_from_str")]
    c_time: u64,
}

impl Into<Trade> for OrderHistoryRsp {
    fn into(self) -> Trade {
        Trade {
            exchange: EXCHANGE,
            id: self.trade_id,
            time_ms: self.c_time,
            symbol: self.symbol.into(),
            price: self.price_avg,
            amount: self.size,
            is_buyer_maker: self.side == Side::Buy,
            count: 1,
        }
    }
}

/// 通过现货 获取币种信息 spot/public/coins 接口获取
#[allow(clippy::upper_case_acronyms)]
#[derive(Serialize, Deserialize, Debug)]
pub enum BgChain {
    ERC20,
    TRC20,
    ArbitrumOne,
    SOL,
    Optimism,
    BEP20,
    HECO,
    KAVAEVMToken,
    Polygon,
    #[serde(rename = "C-Chain")]
    AVAX,
}
impl From<Chain> for BgChain {
    fn from(value: Chain) -> Self {
        match value {
            Chain::TRX => Self::TRC20,
            Chain::AVAX => Self::AVAX,
            Chain::ETH => Self::ERC20,
            Chain::BSC => Self::BEP20,
            Chain::SOL => Self::SOL,
        }
    }
}
impl Into<Chain> for BgChain {
    fn into(self) -> Chain {
        match self {
            Self::TRC20 => Chain::TRX,
            Self::AVAX => Chain::AVAX,
            Self::ERC20 => Chain::ETH,
            Self::BEP20 => Chain::BSC,
            Self::SOL => Chain::SOL,
            _ => unimplemented!(),
        }
    }
}

#[derive(Serialize)]
pub struct DepositAddrReq {
    pub coin: String,
    pub chain: BgChain,
}

#[allow(dead_code)]
#[derive(Deserialize)]
pub struct DepositAddr {
    pub coin: String,
    pub chain: BgChain,
    pub tag: Option<String>,
    pub address: String,
    // url: String
}

/// deposit  only fields: {}
/// withdraw only fields: {'confirm', 'tag', 'clientOid', 'fee'}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BgDepositWithdrawItem {
    pub order_id: String,
    /// 链上交易哈希 或 内部转账记录id
    pub trade_id: String,
    pub coin: String,
    // pub client_oid: String,
    // deposit withdraw
    // pub type: String,
    /// on_chain,internal_transfer
    pub dest: String,
    // AVAXC(C-Chain)
    // pub chain: BgChain,
    pub chain: String,
    pub size: Decimal,
    pub fee: Option<Decimal>,
    // pub confirm: Option<String>,
    pub from_address: Option<String>,
    pub to_address: String,
    pub status: BgDepositWithdrawStatus,
    /// ms
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub c_time: u64,
}

#[derive(Deserialize)]
#[allow(non_camel_case_types)]
pub enum BgDepositWithdrawStatus {
    pending,
    fail,
    success,
}

#[allow(deprecated)]
impl From<BgDepositWithdrawItem> for DepositWithdrawRecord {
    fn from(v: BgDepositWithdrawItem) -> Self {
        let time = chrono::NaiveDateTime::from_timestamp_millis(v.c_time as _).unwrap();
        let chain_lower = v.chain.to_ascii_lowercase();
        let chain = if v.chain == "AVAXC(C-Chain)" {
            Chain::AVAX
        } else if chain_lower.contains("TRX(TRC20)") {
            Chain::TRX
        } else {
            let s = v.chain;
            match (s.rfind('('), s.rfind(')')) {
                (Some(start), Some(end)) => {
                    assert!(start < end, "{s}");
                    serde_plain::from_str::<BgChain>(&s[start + 1..end])
                        .unwrap()
                        .into()
                }
                _ => {
                    log::warn!("fail to parse bitget chain {s} fallback to ETH");
                    Chain::ETH
                }
            }
        };
        Self {
            coin: v.coin,
            chain,
            id: v.order_id,
            tx_id: v.trade_id,
            amount: v.size,
            fee: v.fee,
            from_address: v.from_address.unwrap_or_default(),
            to_address: v.to_address,
            status: match v.status {
                BgDepositWithdrawStatus::pending => DepositWithdrawStatus::Pending,
                BgDepositWithdrawStatus::fail => DepositWithdrawStatus::Fail,
                BgDepositWithdrawStatus::success => DepositWithdrawStatus::Success,
            },
            create_time: time,
            is_local: v.dest == "internal_transfer",
        }
    }
}

#[derive(Deserialize)]
pub struct AccountInfoRsp {
    #[serde(rename = "userId")]
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    pub user_id: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderReq {
    pub symbol: BgSymbol,
    pub side: Side,
    pub order_type: String,
    pub force: BgTimeInForce,
    pub price: Option<String>,
    pub size: String,
    pub client_oid: Option<String>,
}

impl OrderReq {
    pub fn from_order(order: &Order) -> Self {
        let order_type = match order.typ {
            OrderType::Limit => "limit",
            OrderType::Market => "market",
        };
        let price = order.price.unwrap_or(Decimal::ZERO).to_string();
        let size = order.amount.to_string();
        let client_oid = order.custom_order_id.clone();
        Self {
            symbol: BgSymbol::new(order.symbol.to_owned(), true),
            side: order.side,
            order_type: order_type.to_string(),
            force: order.time_in_force.into(),
            price: Some(price),
            size,
            client_oid,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BgSpotTimeInForce {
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

impl From<BgSpotTimeInForce> for TimeInForce {
    fn from(value: BgSpotTimeInForce) -> Self {
        match value {
            BgSpotTimeInForce::Gtc => TimeInForce::GTC,
            BgSpotTimeInForce::Ioc => TimeInForce::IOC,
            BgSpotTimeInForce::Fok => TimeInForce::FOK,
            BgSpotTimeInForce::PostOnly => TimeInForce::MakerOnly,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OrderUpdateRsp {
    inst_id: BgSymbol,
    order_id: String,
    client_oid: String,
    price: Option<Decimal>,
    new_size: Decimal,
    order_type: String,
    force: BgSpotTimeInForce,
    side: Side,
    fill_price: Option<Decimal>,
    base_volume: Option<Decimal>,
    fill_fee: Option<Decimal>,
    fill_fee_coin: Option<String>,
    acc_base_volume: Option<Decimal>,
    price_avg: Option<Decimal>,
    status: OrderStatus,
    #[serde(deserialize_with = "de_from_str")]
    pub c_time: u64,
    #[serde(deserialize_with = "de_from_str")]
    pub u_time: u64,
}

impl From<OrderUpdateRsp> for Order {
    fn from(v: OrderUpdateRsp) -> Self {
        let fee_ccy = v.fill_fee_coin.unwrap_or_else(|| USDT.to_owned());
        let reduce_only = match v.side {
            Side::Buy => false,
            Side::Sell => true,
        };
        let typ = parse_order_type(&v.order_type);
        let amount = match typ {
            OrderType::Limit => v.new_size,
            OrderType::Market => {
                if v.side == Side::Buy {
                    Decimal::ZERO
                } else {
                    v.new_size
                }
            }
        };
        Self {
            exchange: EXCHANGE,
            symbol: v.inst_id.inner,
            side: v.side,
            price: Some(v.price.unwrap_or_default()),
            amount,
            position_side: PosSide::Long,
            reduce_only,
            typ,
            time_in_force: v.force.into(),
            order_id: v.order_id,
            custom_order_id: Some(v.client_oid),
            user_id: 0,
            state: v.status.into(),
            filled_amount: v.acc_base_volume.unwrap_or_default(),
            avg_price: v.price_avg.unwrap_or_default(),
            last_amount: v.base_volume.unwrap_or_default(),
            last_price: v.fill_price.unwrap_or_default(),
            pnl: Decimal::ZERO,
            fee: v.fill_fee.unwrap_or_default(),
            fee_ccy,
            cum_filled_amount: Decimal::ZERO,
            entry_price: Decimal::ZERO,
            ..Default::default()
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanOrderReq {
    pub symbol: BgSymbol,
    pub side: Side,
    pub trigger_price: Decimal,
    pub order_type: String,
    pub execute_price: Option<Decimal>,
    pub size: Decimal,
    pub trigger_type: String,
    pub client_oid: Option<String>,
    pub plan_type: &'static str,
}

impl From<&PlanOrder> for PlanOrderReq {
    fn from(value: &PlanOrder) -> Self {
        let plan_type = "amount";
        let (trigger_type, trigger_price) = match value.price {
            TriggerPrice::MarkPrice(p) => ("mark_price", p),
            TriggerPrice::ContractPrice(p) => ("fill_price", p),
        };
        let (order_type, execute_price) = match value.action {
            TriggerAction::Limit(p) => ("limit", Some(p)),
            TriggerAction::Market => ("market", None),
        };
        Self {
            symbol: BgSymbol::new(value.symbol.to_owned(), true),
            side: value.side,
            trigger_price,
            order_type: order_type.to_string(),
            execute_price,
            size: value.amount,
            trigger_type: trigger_type.to_string(),
            client_oid: value.custom_order_id.clone(),
            plan_type,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanOrderRsp {
    pub order_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelPlanOrderReq<'a> {
    order_id: OrderId<'a>,
}

impl<'a> CancelPlanOrderReq<'a> {
    pub fn new(order_id: OrderId<'a>) -> Self {
        Self { order_id }
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BgSubAccountReq {
    pub sub_account_name: String,
    pub passphrase: String,
    pub label: String,
    pub ip_list: Option<Vec<String>>,
    pub perm_list: Option<Vec<BgSubAccPerm>>,
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum BgSubAccPerm {
    SpotTrade,
    ContractTrade,
    Read,
}

impl BgSubAccPerm {
    pub fn all() -> Vec<Self> {
        vec![Self::SpotTrade, Self::ContractTrade, Self::Read]
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BgSubAccountRsp {
    pub sub_account_name: String,
    pub sub_account_uid: String,
    pub label: String,
    pub ip_list: Option<Vec<String>>,
    pub perm_list: Option<Vec<BgSubAccPerm>>,

    pub sub_account_api_key: String,
    pub secret_key: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TickerRsp {
    pub inst_id: BgSymbol,
    pub ask_pr: Option<Decimal>,
    pub bid_pr: Option<Decimal>,
    pub bid_sz: Option<Decimal>,
    pub ask_sz: Option<Decimal>,

    #[serde(deserialize_with = "de_from_str")]
    pub ts: u64,
}

impl From<&TickerRsp> for BookTicker {
    fn from(value: &TickerRsp) -> Self {
        Self {
            exchange: EXCHANGE,
            symbol: value.inst_id.inner.clone(),
            ask_price: value.ask_pr.unwrap_or_default(),
            ask_qty: value.ask_sz.unwrap_or_default(),
            bid_price: value.bid_pr.unwrap_or_default(),
            bid_qty: value.bid_sz.unwrap_or_default(),
            remote_time_ms: value.ts as _,
            local_time_ns: time_ns(),
        }
    }
}
