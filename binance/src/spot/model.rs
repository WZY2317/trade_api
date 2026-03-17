use crate::{
    base::{Account, AccountSymbol, Asset, Exchange, SubTransfer, Transfer, Withdraw, USDT},
    swap::model::BnSymbol,
};
use chrono::Utc;
use common::Error;
use ex_core::*;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

pub const EXCHANGE: Exchange = Exchange::BinanceSpot;

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BinanceTransfer {
    #[serde(rename = "type")]
    pub typ: u8,
    pub asset: String,
    pub amount: Decimal,
}
impl TryFrom<Transfer> for BinanceTransfer {
    type Error = Error;

    fn try_from(v: Transfer) -> Result<Self, Self::Error> {
        let typ = match (&v.from, &v.to) {
            (AccountSymbol::Spot, AccountSymbol::UsdtFuture) => 1,
            (AccountSymbol::UsdtFuture, AccountSymbol::Spot) => 2,
            (AccountSymbol::Spot, AccountSymbol::CoinFuture) => 3,
            (AccountSymbol::CoinFuture, AccountSymbol::Spot) => 4,
            _ => {
                return Err(Error::new(&format!(
                    "invalid transfer type {:?}",
                    (&v.from, &v.to)
                )))
            }
        };
        Ok(Self {
            typ,
            asset: v.asset,
            amount: v.amount,
        })
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BinanceWithdraw {
    pub coin: String,
    pub network: BnChain,
    pub address: String,
    pub address_tag: Option<String>,
    pub amount: Decimal,

    /// 表示出金使用的钱包，0为现货钱包，1为资金钱包。默认walletType为"充币账户"是您设置在钱包->现货账户或资金账户->充值
    pub wallet_type: u8,
}

impl From<Withdraw> for BinanceWithdraw {
    fn from(value: Withdraw) -> Self {
        Self {
            coin: value.coin,
            network: value.network.into(),
            address: value.address,
            address_tag: value.address_tag,
            amount: value.amount,
            wallet_type: 0,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct BinanceTransferResp {
    pub tran_id: u64,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubTransferReq {
    /// 转出账户，若 fromEmail 未传，默认从母账户转出
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_email: Option<String>,
    /// 转入账户，若 toEmail 未传，默认转入母账户
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_email: Option<String>,
    pub from_account_type: AccountSymbol,
    pub to_account_type: AccountSymbol,
    pub asset: String,
    pub amount: Decimal,
}

impl From<SubTransfer> for SubTransferReq {
    fn from(v: SubTransfer) -> Self {
        Self {
            from_email: v.from_account,
            to_email: v.to_account,
            from_account_type: v.from_account_type,
            to_account_type: v.to_account_type,
            asset: v.asset,
            amount: v.amount,
        }
    }
}

/// 从母账户转出到管理子账户
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct M2SSubTransferReq {
    /// 转入账户
    pub to_email: String,
    pub asset: String,
    pub amount: Decimal,
}

impl From<SubTransfer> for M2SSubTransferReq {
    fn from(v: SubTransfer) -> Self {
        Self {
            to_email: v.to_account.unwrap(),
            asset: v.asset,
            amount: v.amount,
        }
    }
}

/// 从管理子账户转出到母账户
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct S2MSubTransferReq {
    /// 转出账户
    pub from_email: String,
    pub asset: String,
    pub amount: Decimal,
}

impl From<SubTransfer> for S2MSubTransferReq {
    fn from(v: SubTransfer) -> Self {
        Self {
            from_email: v.from_account.unwrap(),
            asset: v.asset,
            amount: v.amount,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct SubTransferRsp {
    pub tran_id: u64,
    pub client_tran_id: Option<String>,
}

#[derive(Deserialize, Debug)]
struct Balance {
    pub asset: String,
    pub free: Decimal,
    pub locked: Decimal,
}

impl Into<Asset> for Balance {
    fn into(self) -> Asset {
        let free = self.free;
        let locked = self.locked;
        let total = free + locked;
        Asset {
            asset: self.asset,
            balance: total,
            available_balance: free,
            frozen_balance: locked,
            unrealized_pnl: Default::default(),
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct AccountsResp {
    pub uid: u64,
    balances: Vec<Balance>,
}

impl Into<Account> for AccountsResp {
    fn into(self) -> Account {
        let mut balances = self.balances;
        let mut account = Account {
            exchange: EXCHANGE,
            ..Default::default()
        };
        if let Some(index) = balances.iter().position(|x| x.asset == USDT) {
            let usdt = balances.remove(index);
            let free = usdt.free;
            let frozen = usdt.locked;
            let total = free + frozen;
            account.balance = total;
            account.available_balance = free;
            account.frozen_balance = frozen;
            account.margin_balance = total;
            account.max_withdraw = free;
        }
        account.assets = balances
            .into_iter()
            .filter(|x| (x.free + x.locked) > Decimal::ZERO)
            .map(|x| x.into())
            .collect();
        account
    }
}

#[derive(Serialize, Deserialize)]
pub struct Depth {
    #[serde(rename = "lastUpdateId")]
    last_update_id: u64,

    #[serde(rename = "E")]
    event_time: Option<u64>,

    #[serde(rename = "T")]
    trade_time: Option<u64>,

    bids: Vec<(Decimal, Decimal)>,
    asks: Vec<(Decimal, Decimal)>,
}

impl Depth {
    pub fn to_orderbook(self, symbol: Symbol) -> OrderBook {
        OrderBook {
            exchange: EXCHANGE,
            time_ms: self.event_time.unwrap_or_else(common::time_ms),
            asks: self.asks,
            bids: self.bids,
            symbol,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeFee {
    pub symbol: BnSymbol,
    pub maker_commission: Decimal,
    pub taker_commission: Decimal,
}

/// TODO current only support all USDT network, not consider other chain
#[allow(clippy::upper_case_acronyms)]
#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub enum BnChain {
    TRX,
    AVAXC,
    ETH,
    /// BNB Smart Chain (BEP20)
    BSC,
    /// BNB Beacon Chain (BEP2)
    BNB,
    SOL,
    MATIC,
    NEAR,
    EOS,
    ARBITRUM,
    STATEMINT,
    OPTIMISM,
    XTZ,
    OPBNB,
}
impl From<Chain> for BnChain {
    fn from(value: Chain) -> Self {
        match value {
            Chain::TRX => Self::TRX,
            Chain::AVAX => Self::AVAXC,
            Chain::ETH => Self::ETH,
            Chain::BSC => Self::BSC,
            Chain::SOL => Self::SOL,
        }
    }
}
impl Into<Chain> for BnChain {
    fn into(self) -> Chain {
        match self {
            Self::TRX => Chain::TRX,
            Self::AVAXC => Chain::AVAX,
            Self::ETH => Chain::ETH,
            Self::BSC => Chain::BSC,
            Self::SOL => Chain::SOL,
            _ => unimplemented!("{self:?}"),
        }
    }
}

// Source: https://github.com/binance/binance-sbe-rust-sample-app/blob/046c88a0b8fd2223fee9077d5b952ea9fecf5206/sbe-sample-app/src/exchange_info.rs#L152
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "filterType",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase"
)]
pub enum SymbolFilter {
    PriceFilter {
        min_price: Decimal,
        max_price: Decimal,
        tick_size: Decimal,
    },
    PercentPrice {
        multiplier_up: Decimal,
        multiplier_down: Decimal,
        avg_price_mins: i32,
    },
    PercentPriceBySide {
        bid_multiplier_up: Decimal,
        bid_multiplier_down: Decimal,
        ask_multiplier_up: Decimal,
        ask_multiplier_down: Decimal,
        avg_price_mins: i32,
    },
    LotSize {
        min_qty: Decimal,
        max_qty: Decimal,
        step_size: Decimal,
    },
    MinNotional {
        min_notional: Decimal,
        apply_to_market: bool,
        avg_price_mins: i32,
    },
    Notional {
        min_notional: Decimal,
        apply_min_to_market: bool,
        max_notional: Decimal,
        apply_max_to_market: bool,
        avg_price_mins: i32,
    },
    IcebergParts {
        limit: i64,
    },
    MarketLotSize {
        min_qty: Decimal,
        max_qty: Decimal,
        step_size: Decimal,
    },
    MaxNumOrders {
        max_num_orders: i64,
    },
    MaxNumAlgoOrders {
        max_num_algo_orders: i64,
    },
    MaxNumIcebergOrders {
        max_num_iceberg_orders: i64,
    },
    MaxPosition {
        max_position: Decimal,
    },
    TrailingDelta {
        min_trailing_above_delta: i64,
        max_trailing_above_delta: i64,
        min_trailing_below_delta: i64,
        max_trailing_below_delta: i64,
    },
    TPlusSell {
        end_time: Option<i64>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolInfo {
    base_asset_precision: u8,
    quote_asset_precision: u8,
    base_commission_precision: u8,
    quote_commission_precision: u8,
    iceberg_allowed: bool,
    oco_allowed: bool,
    quote_order_qty_market_allowed: bool,
    allow_trailing_stop: bool,
    cancel_replace_allowed: bool,
    is_spot_trading_allowed: bool,
    is_margin_trading_allowed: bool,
    permissions: Vec<String>,
    pub symbol: BnSymbol,
    base_asset: String,
    quote_asset: String,
    pub filters: Vec<SymbolFilter>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExchangeInfo {
    pub symbols: Vec<SymbolInfo>,
}

impl From<SymbolInfo> for Market {
    fn from(v: SymbolInfo) -> Self {
        let filters = v.filters;
        let tick_size = filters
            .iter()
            .find_map(|x| match x {
                SymbolFilter::PriceFilter { tick_size, .. } => Some(*tick_size),
                _ => None,
            })
            .unwrap_or(Decimal::ZERO);
        let amount_size = filters
            .iter()
            .find_map(|x| match x {
                SymbolFilter::LotSize { step_size, .. } => Some(*step_size),
                _ => None,
            })
            .unwrap_or(Decimal::ZERO);
        let (min_qty, max_qty) = filters
            .iter()
            .find_map(|x| match x {
                SymbolFilter::LotSize {
                    min_qty, max_qty, ..
                } => Some((*min_qty, *max_qty)),
                _ => None,
            })
            .unwrap_or((Decimal::ZERO, Decimal::ZERO));
        let (min_notional, max_notional) = filters
            .iter()
            .find_map(|x| match x {
                SymbolFilter::Notional {
                    min_notional,
                    max_notional,
                    ..
                } => Some((*min_notional, *max_notional)),
                _ => None,
            })
            .unwrap_or((Decimal::ZERO, Decimal::ZERO));

        Market {
            exchange: Exchange::BinanceSpot,
            symbol: v.symbol.into(),
            base_asset: v.base_asset,
            quote_asset: v.quote_asset,
            tick_size,
            amount_size,
            price_precision: v.quote_asset_precision,
            amount_precision: v.base_asset_precision,
            min_qty,
            max_qty,
            min_notional,
            max_notional,
        }
    }
}

#[derive(Serialize)]
pub struct SymbolArg {
    pub symbol: BnSymbol,
}

#[derive(Deserialize)]
pub struct WithdrawRsp {
    pub id: String,
}

/*
deposit  only fields {'insertTime', 'confirmTimes', 'unlockConfirm', 'addressTag'}
withdraw only fields {'confirmNo', 'completeTime', 'info', 'txKey', 'applyTime', 'transactionFee'}
*/
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BnDepositWithdrawItem {
    pub id: String,
    pub coin: String,
    pub network: BnChain,
    // client id
    pub tx_id: String,
    pub amount: Decimal,
    /// to_address
    pub address: String,

    /// withdraw only
    pub apply_time: Option<String>,
    /// deposit only, ms
    pub insert_time: Option<u64>,

    /// withdraw only
    pub transaction_fee: Option<Decimal>,

    pub status: u8,
    pub transfer_type: u8,
    // pub confirm_no: Option<u32>,
}
impl From<BnDepositWithdrawItem> for DepositWithdrawRecord {
    #[allow(deprecated)]
    fn from(v: BnDepositWithdrawItem) -> Self {
        let mut from_address = String::new();
        let mut to_address = String::new();
        let mut created_at = chrono::NaiveDateTime::default();
        let mut status = DepositWithdrawStatus::Pending;
        if let Some(ref time) = v.apply_time {
            // withdraw
            to_address = v.address;
            created_at = chrono::NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M:%S").unwrap();
            match v.status {
                1 => status = DepositWithdrawStatus::Cancel,
                5 => status = DepositWithdrawStatus::Fail,
                6 => status = DepositWithdrawStatus::Success,
                _ => {}
            }
        }
        if let Some(ref time) = v.insert_time {
            // deposit
            from_address = String::new();
            created_at = chrono::NaiveDateTime::from_timestamp_millis(*time as _).unwrap();
            match v.status {
                1 => status = DepositWithdrawStatus::Success,
                7 => status = DepositWithdrawStatus::Fail,
                _ => {}
            }
        }
        Self {
            coin: v.coin,
            chain: v.network.into(),
            id: v.id,
            tx_id: v.tx_id,
            amount: v.amount,
            fee: v.transaction_fee,
            from_address,
            to_address,
            status,
            create_time: created_at,
            is_local: v.transfer_type == 1,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BnFetchSubTransRequest {
    pub from_email: Option<String>,
    pub to_email: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BnSubTransRecord {
    pub tran_id: u64,
    pub from_email: String,
    pub to_email: String,
    pub asset: String,
    pub amount: Decimal,
    pub create_time_stamp: i64,
    pub from_account_type: AccountSymbol,
    pub to_account_type: AccountSymbol,
    // pub status:
}

impl From<BnSubTransRecord> for SubTransferRecord {
    fn from(v: BnSubTransRecord) -> Self {
        Self {
            trans_id: Some(v.tran_id.to_string()),
            subtransfer: SubTransfer {
                from_account_type: v.from_account_type,
                to_account_type: v.to_account_type,
                asset: v.asset,
                amount: v.amount,
                from_account: Some(v.from_email),
                to_account: Some(v.to_email),
                is_manage: false,
            },
            create_time: chrono::DateTime::<Utc>::from_timestamp_millis(v.create_time_stamp)
                .unwrap()
                .naive_local(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchSubTransResponse {
    pub result: Vec<BnSubTransRecord>,
}
