use chrono::DateTime;
use common::{serde_aux::de_default_on_null, Error};
use ex_core::{
    Account, AccountSymbol, Asset, BookTicker, Chain, Income, IncomeType, Kline, Order, OrderBook,
    OrderId, OrderState, OrderType, Side, SubTransfer, Symbol, Ticker, TimeInForce, Trade,
    Transfer, Withdraw, USDT,
};
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::swap::HbSymbol;

use super::rest::EXCHANGE;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TickerRsp {
    amount: Decimal,
    open: Decimal,
    close: Decimal,
    low: Decimal,
    high: Decimal,
    vol: Decimal,
    symbol: HbSymbol,
    bid: Decimal,
    bid_size: Decimal,
    ask: Decimal,
    ask_size: Decimal,
}

impl Into<Ticker> for TickerRsp {
    fn into(self) -> Ticker {
        Ticker {
            symbol: self.symbol.0,
            end_time: common::time_ms(),
            high_price: self.high,
            low_price: self.low,
            open_price: self.open,
            last_price: self.close,
            volume: self.amount,
            quote_volume: self.vol,
            price_change: self.close - self.open,
            price_change_percent: if self.open.is_zero() {
                Decimal::ZERO
            } else {
                (self.close - self.open) / self.open
            },
        }
    }
}

impl Into<BookTicker> for TickerRsp {
    fn into(self) -> BookTicker {
        let ns = common::time_ns();
        BookTicker {
            exchange: EXCHANGE,
            symbol: self.symbol.0,
            remote_time_ms: (ns / 1_000_000) as u64,
            local_time_ns: ns,
            bid_price: self.bid,
            bid_qty: self.bid_size,
            ask_price: self.ask,
            ask_qty: self.ask_size,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TickerBySymbolRsp {
    amount: Decimal,
    open: Decimal,
    close: Decimal,
    low: Decimal,
    high: Decimal,
    vol: Decimal,
    bid: (Decimal, Decimal),
    ask: (Decimal, Decimal),
}

impl Into<Ticker> for TickerBySymbolRsp {
    fn into(self) -> Ticker {
        Ticker {
            symbol: Default::default(),
            end_time: common::time_ms(),
            high_price: self.high,
            low_price: self.low,
            open_price: self.open,
            last_price: self.close,
            volume: self.amount,
            quote_volume: self.vol,
            price_change: self.close - self.open,
            price_change_percent: if self.open.is_zero() {
                Decimal::ZERO
            } else {
                (self.close - self.open) / self.open
            },
        }
    }
}

impl Into<BookTicker> for TickerBySymbolRsp {
    fn into(self) -> BookTicker {
        let ns = common::time_ns();
        BookTicker {
            exchange: EXCHANGE,
            symbol: Default::default(),
            remote_time_ms: (ns / 1_000_000) as u64,
            local_time_ns: ns,
            bid_price: self.bid.0,
            bid_qty: self.bid.1,
            ask_price: self.ask.0,
            ask_qty: self.ask.1,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepthRsp {
    bids: Vec<(Decimal, Decimal)>,
    asks: Vec<(Decimal, Decimal)>,
    ts: u64,
}

impl Into<OrderBook> for DepthRsp {
    fn into(self) -> OrderBook {
        OrderBook {
            exchange: EXCHANGE,
            symbol: Default::default(),
            time_ms: self.ts,
            asks: self.asks.into_iter().collect(),
            bids: self.bids.into_iter().collect(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KlineRsp {
    id: u64,
    amount: Decimal,
    count: u32,
    open: Decimal,
    close: Decimal,
    low: Decimal,
    high: Decimal,
    vol: Decimal,
}

impl Into<Kline> for KlineRsp {
    fn into(self) -> Kline {
        let start_ms = self.id * 1000;
        Kline {
            start_ms,
            end_ms: start_ms + 60_000,
            high: self.high,
            low: self.low,
            open: self.open,
            close: self.close,
            volume: self.amount,
            turnover: self.vol,
            trades: Some(self.count),
            buyer_taker_volume: None,
            buyer_taker_turnover: None,
            is_finish: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRsp {
    list: Vec<AccountItemRsp>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountItemRsp {
    balance: Decimal,
    currency: String,
    r#type: String,
}

impl Into<Vec<Asset>> for AccountRsp {
    fn into(self) -> Vec<Asset> {
        let mut assets = FxHashMap::default();
        for item in self.list {
            if item.balance.is_zero() {
                continue;
            }
            let asset = assets
                .entry(item.currency.clone())
                .or_insert_with(|| Asset {
                    asset: item.currency,
                    ..Default::default()
                });
            match item.r#type.as_str() {
                "trade" => {
                    asset.available_balance += item.balance;
                    asset.balance += item.balance;
                }
                "frozen" => asset.frozen_balance += item.balance,
                _ => {}
            }
        }
        assets.into_values().collect()
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValuationRsp {
    #[serde(deserialize_with = "de_default_on_null")]
    total_balance: Decimal,
    #[serde(deserialize_with = "de_default_on_null")]
    today_profit: Decimal,
}

impl Into<Account> for ValuationRsp {
    fn into(self) -> Account {
        Account {
            exchange: EXCHANGE,
            balance: self.total_balance,
            margin_balance: self.total_balance,
            available_balance: self.total_balance,
            frozen_balance: Decimal::ZERO,
            unrealized_pnl: self.today_profit,
            assets: vec![],
            max_withdraw: self.total_balance,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct AccountId {
    pub id: u64,
    pub r#type: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransactType {
    Trade,
    Etf,
    TransactFee,
    FeeDeduction,
    Transfer,
    Credit,
    Liquidation,
    Interest,
    Deposit,
    Withdraw,
    WithdrawFee,
    Exchange,
    OtherTypes,
    Rebate,
}

impl TransactType {
    pub fn from_income_type(t: IncomeType) -> Option<String> {
        let typ = match t {
            IncomeType::RealizedPnl => None,
            IncomeType::Transfer => Some(vec![TransactType::Transfer]),
            IncomeType::Commission => {
                Some(vec![TransactType::TransactFee, TransactType::WithdrawFee])
            }
            IncomeType::FundingFee => None,
            IncomeType::InsuranceClear => Some(vec![TransactType::Liquidation]),
            IncomeType::ReferralKickback => Some(vec![TransactType::Rebate]),
            IncomeType::CommissionRebate => None,
            IncomeType::Other => Some(vec![
                TransactType::OtherTypes,
                TransactType::Exchange,
                TransactType::Credit,
                TransactType::Interest,
                TransactType::Deposit,
                TransactType::Withdraw,
                TransactType::Trade,
                TransactType::Etf,
            ]),
        };
        typ.map(|t| {
            t.into_iter()
                .map(|t| sonic_rs::to_string(&t).unwrap())
                .collect::<Vec<_>>()
                .join(",")
        })
    }
}

impl From<TransactType> for IncomeType {
    fn from(t: TransactType) -> IncomeType {
        match t {
            TransactType::Transfer => Self::Transfer,
            TransactType::TransactFee | TransactType::WithdrawFee => Self::Commission,
            TransactType::Liquidation => Self::InsuranceClear,
            TransactType::Rebate => Self::ReferralKickback,
            _ => IncomeType::Other,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct AccountHistoryReq {
    pub account_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transact_types: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end_time: Option<u64>,
}

impl AccountHistoryReq {
    pub fn new(
        account_id: u64,
        currency: Option<String>,
        transact_types: Option<String>,
        start_time: Option<u64>,
        end_time: Option<u64>,
    ) -> Self {
        Self {
            account_id,
            currency,
            transact_types,
            start_time,
            end_time,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct AccountHistoryRsp {
    currency: String,
    transact_type: TransactType,
    avail_balance: Decimal,
    transact_time: u64,
    record_id: u64,
}

impl From<AccountHistoryRsp> for Income {
    fn from(rsp: AccountHistoryRsp) -> Income {
        Income {
            exchange: EXCHANGE,
            symbol: Some(Symbol::new(&rsp.currency)),
            asset: rsp.currency,
            income: rsp.avail_balance,
            income_type: rsp.transact_type.into(),
            time: DateTime::from_timestamp_millis(rsp.transact_time as i64).unwrap(),
            trade_id: Some(rsp.record_id.to_string()),
            info: String::new(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct CommissionRateReq {
    symbols: String,
}

impl CommissionRateReq {
    pub fn new(symbol: &Symbol) -> Self {
        Self {
            symbols: format!("{}{}", symbol.base, symbol.quote).to_lowercase(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommissionRateRsp {
    pub maker_fee_rate: Decimal,
    pub taker_fee_rate: Decimal,
}

// 来源业务线账户，取值：spot(币币)、linear-swap(U本位合约)、otc(OTC)、futures(反向交割)、swap(反向永续)
#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccountType {
    Spot,
    LinearSwap,
    // Futures,
}

impl From<AccountSymbol> for AccountType {
    fn from(symbol: AccountSymbol) -> Self {
        match symbol {
            AccountSymbol::Spot => Self::Spot,
            AccountSymbol::UsdtFuture => Self::LinearSwap,
            _ => unreachable!("unsupported account symbol: {:?}", symbol),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TransferReq {
    from: AccountType,
    to: AccountType,
    currency: String,
    amount: Decimal,
    #[serde(rename = "margin-account")]
    margin_account: String,
}

impl From<Transfer> for TransferReq {
    fn from(transfer: Transfer) -> Self {
        Self {
            from: transfer.from.into(),
            to: transfer.to.into(),
            currency: transfer.asset.to_ascii_lowercase(),
            amount: transfer.amount,
            margin_account: USDT.to_string(),
        }
    }
}

#[derive(Debug, Serialize)]
#[allow(dead_code)]
pub enum SubAccountType {
    Spot,
    Margin,
}

impl From<AccountSymbol> for SubAccountType {
    fn from(symbol: AccountSymbol) -> Self {
        match symbol {
            AccountSymbol::Spot => Self::Spot,
            AccountSymbol::Margin => Self::Margin,
            _ => unreachable!("unsupported account symbol: {:?}", symbol),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SubTransferReq {
    from_user: u64,
    from_account_type: AccountType,
    from_account: u64,
    to_user: u64,
    to_account_type: AccountType,
    to_account: u64,
    currency: String,
    amount: Decimal,
}

impl TryFrom<SubTransfer> for SubTransferReq {
    type Error = Error;

    fn try_from(transfer: SubTransfer) -> Result<Self, Self::Error> {
        let from_user = transfer
            .from_account
            .ok_or_else(|| Error::new("from_account is required for sub account transfer"))?
            .parse()?;
        let to_user = transfer
            .to_account
            .ok_or_else(|| Error::new("to_account is required for sub account transfer"))?
            .parse()?;
        Ok(Self {
            from_user,
            from_account_type: transfer.from_account_type.into(),
            from_account: from_user,
            to_user,
            to_account_type: transfer.to_account_type.into(),
            to_account: to_user,
            currency: transfer.asset,
            amount: transfer.amount,
        })
    }
}

#[derive(Debug, Serialize)]
pub struct WithdrawReq {
    chain: HuobiChain,
    address: String,
    amount: Decimal,
    currency: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    addr_tag: Option<String>,
}

impl From<Withdraw> for WithdrawReq {
    fn from(withdraw: Withdraw) -> Self {
        Self {
            chain: withdraw.network.into(),
            address: withdraw.address,
            amount: withdraw.amount,
            currency: withdraw.coin,
            addr_tag: withdraw.address_tag,
        }
    }
}

// buy-market, sell-market, buy-limit, sell-limit, buy-ioc, sell-ioc, buy-stop-limit, sell-stop-limit, buy-limit-fok, sell-limit-fok, buy-stop-limit-fok, sell-stop-limit-fok
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HbOrderType {
    BuyMarket,
    SellMarket,
    BuyLimit,
    SellLimit,
    BuyLimitMaker,
    SellLimitMaker,
    BuyIoc,
    SellIoc,
    BuyStopLimit,
    SellStopLimit,
    BuyLimitFok,
    SellLimitFok,
    BuyStopLimitFok,
    SellStopLimitFok,
}

impl From<HbOrderType> for (TimeInForce, Side, OrderType, bool) {
    fn from(t: HbOrderType) -> (TimeInForce, Side, OrderType, bool) {
        match t {
            HbOrderType::BuyMarket => (TimeInForce::GTC, Side::Buy, OrderType::Market, false),
            HbOrderType::SellMarket => (TimeInForce::GTC, Side::Sell, OrderType::Market, true),
            HbOrderType::BuyLimit | HbOrderType::BuyStopLimit => {
                (TimeInForce::GTC, Side::Buy, OrderType::Limit, false)
            }
            HbOrderType::SellLimit | HbOrderType::SellStopLimit => {
                (TimeInForce::GTC, Side::Sell, OrderType::Limit, true)
            }
            HbOrderType::BuyLimitMaker => {
                (TimeInForce::MakerOnly, Side::Buy, OrderType::Limit, false)
            }
            HbOrderType::SellLimitMaker => {
                (TimeInForce::MakerOnly, Side::Sell, OrderType::Limit, true)
            }
            HbOrderType::BuyIoc => (TimeInForce::IOC, Side::Buy, OrderType::Limit, false),
            HbOrderType::SellIoc => (TimeInForce::IOC, Side::Sell, OrderType::Limit, true),
            HbOrderType::BuyLimitFok | HbOrderType::BuyStopLimitFok => {
                (TimeInForce::FOK, Side::Buy, OrderType::Limit, false)
            }
            HbOrderType::SellLimitFok | HbOrderType::SellStopLimitFok => {
                (TimeInForce::FOK, Side::Sell, OrderType::Limit, true)
            }
        }
    }
}

impl From<(TimeInForce, Side, OrderType)> for HbOrderType {
    fn from((time_in_force, side, typ): (TimeInForce, Side, OrderType)) -> Self {
        match (time_in_force, side, typ) {
            (TimeInForce::IOC, Side::Buy, OrderType::Limit) => HbOrderType::BuyIoc,
            (TimeInForce::IOC, Side::Sell, OrderType::Limit) => HbOrderType::SellIoc,
            (TimeInForce::FOK, Side::Buy, OrderType::Limit) => HbOrderType::BuyLimitFok,
            (TimeInForce::FOK, Side::Sell, OrderType::Limit) => HbOrderType::SellLimitFok,
            (TimeInForce::MakerOnly, Side::Buy, OrderType::Limit) => HbOrderType::BuyLimitMaker,
            (TimeInForce::MakerOnly, Side::Sell, OrderType::Limit) => HbOrderType::SellLimitMaker,
            (_, Side::Buy, OrderType::Market) => HbOrderType::BuyMarket,
            (_, Side::Sell, OrderType::Market) => HbOrderType::SellMarket,
            (_, Side::Buy, OrderType::Limit) => HbOrderType::BuyLimit,
            (_, Side::Sell, OrderType::Limit) => HbOrderType::SellLimit,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HbOrderState {
    Created,
    Submitted,
    PartialFilled,
    Filled,
    PartialCanceled,
    Canceling,
    Canceled,
}

impl From<HbOrderState> for OrderState {
    fn from(s: HbOrderState) -> OrderState {
        match s {
            HbOrderState::Created => OrderState::PendingNew,
            HbOrderState::Submitted => OrderState::New,
            HbOrderState::PartialFilled => OrderState::PartiallyFilled,
            HbOrderState::Filled => OrderState::Filled,
            HbOrderState::PartialCanceled | HbOrderState::Canceling => OrderState::PendingCancel,
            HbOrderState::Canceled => OrderState::Cancelled,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct OrderReq<'a> {
    pub order_id: OrderId<'a>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct OrderRsp {
    account_id: Option<u64>,
    id: u64,
    client_order_id: Option<String>,
    symbol: HbSymbol,
    r#type: HbOrderType,
    price: Decimal,
    amount: Option<Decimal>,
    filled_amount: Decimal,
    filled_cash_amount: Decimal,
    filled_fees: Decimal,
    state: HbOrderState,
    // created_at: u64,
    // finished_at: Option<u64>,
}

impl From<OrderRsp> for Order {
    fn from(rsp: OrderRsp) -> Order {
        let (time_in_force, side, typ, reduce_only) = rsp.r#type.into();
        let symbol: Symbol = rsp.symbol.0;
        Order {
            exchange: EXCHANGE,
            fee_ccy: symbol.quote.to_string(),
            symbol,
            side,
            price: Some(rsp.price),
            amount: rsp.amount.unwrap_or_default(),
            position_side: ex_core::PosSide::Long,
            reduce_only,
            typ,
            time_in_force,
            order_id: rsp.id.to_string(),
            custom_order_id: rsp.client_order_id,
            user_id: rsp.account_id.unwrap_or_default(),
            state: rsp.state.into(),
            filled_amount: rsp.filled_amount,
            avg_price: if rsp.filled_amount.is_zero() {
                Decimal::ZERO
            } else {
                rsp.filled_cash_amount / rsp.filled_amount
            },
            last_amount: Decimal::ZERO,
            last_price: Decimal::ZERO,
            pnl: Decimal::ZERO,
            fee: rsp.filled_fees,
            cum_filled_amount: rsp.filled_amount,
            entry_price: rsp.price,
            ..Default::default()
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct OpenOrderReq {
    pub symbol: HbSymbol,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct PlaceOrderReq {
    account_id: u64,
    symbol: HbSymbol,
    r#type: HbOrderType,
    amount: Decimal,
    price: Option<Decimal>,
    client_order_id: Option<String>,
}

impl PlaceOrderReq {
    pub fn from(order: &Order, account_id: u64) -> Self {
        let r#type = (order.time_in_force, order.side, order.typ).into();
        Self {
            account_id,
            symbol: HbSymbol(order.symbol.clone()),
            r#type,
            amount: order.amount,
            price: order.price,
            client_order_id: order.custom_order_id.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct CancelOrderReq<'a> {
    pub order_id: OrderId<'a>,
    pub symbol: HbSymbol,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct OrderHistoryReq {
    pub symbol: HbSymbol,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<u64>,
    pub size: &'static str,
}

impl OrderHistoryReq {
    pub fn new(symbol: Symbol, start_time: Option<u64>, end_time: Option<u64>) -> Self {
        Self {
            symbol: HbSymbol(symbol),
            start_time,
            end_time,
            size: "100",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct TradeRsp {
    created_at: u64,
    filled_amount: Decimal,
    order_id: u64,
    price: Decimal,
    symbol: HbSymbol,
    role: String,
}

impl From<TradeRsp> for Trade {
    fn from(rsp: TradeRsp) -> Trade {
        Trade {
            exchange: EXCHANGE,
            id: rsp.order_id,
            time_ms: rsp.created_at,
            symbol: rsp.symbol.0,
            price: rsp.price,
            amount: rsp.filled_amount,
            is_buyer_maker: rsp.role == "maker",
            count: 1,
        }
    }
}

#[allow(non_camel_case_types)]
#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub enum HuobiChain {
    cchainusdt,
    trc20usdt,
    usdterc20,
    algousdt,
    solusdt,
    arc20usdt,
    optusdt,
}
impl From<Chain> for HuobiChain {
    fn from(value: Chain) -> Self {
        match value {
            Chain::TRX => Self::trc20usdt,
            Chain::AVAX => Self::cchainusdt,
            Chain::ETH => Self::usdterc20,
            Chain::BSC => unreachable!(),
            Chain::SOL => Self::solusdt,
        }
    }
}
impl Into<Chain> for HuobiChain {
    fn into(self) -> Chain {
        match self {
            Self::cchainusdt => Chain::AVAX,
            Self::trc20usdt => Chain::TRX,
            Self::usdterc20 => Chain::ETH,
            Self::solusdt => Chain::SOL,
            _ => unimplemented!(),
        }
    }
}

#[derive(Serialize, Debug)]
pub struct DepositAddrReq {
    pub currency: String,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct DepositAddr {
    pub currency: String,
    pub chain: HuobiChain,
    pub address: String,
    #[serde(rename = "addressTag")]
    pub address_tag: String,
}

#[derive(Serialize)]
pub struct SubUserCreateParams {
    #[serde(rename = "userList")]
    pub user_list: Vec<SubUserCreateItem>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubUserCreateItem {
    /// 6至20位字母和数字的组合，可为纯字母；若字母和数字的组合，需以字母开头 字母不区分大小写 平台内唯一
    pub user_name: String,
    // #[serde(skip_serializing_if = "Option::is_none")]
    // pub note: Option<String>
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubUserCreateResp {
    pub user_name: String,
    pub uid: u64,
    pub err_code: Option<String>,
    pub err_message: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubUserCreateApiKeyParams {
    /// 谷歌验证码
    pub otp_token: String,
    pub sub_uid: u64,
    pub note: String,
    /// trade,readOnly
    pub permission: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip_address: Option<String>,
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubUserCreateApiKeyResp {
    pub access_key: String,
    pub secret_key: String,
    pub note: String,
    pub permission: String,
    pub ip_address: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubUserTransferParams {
    /// 谷歌验证码
    #[serde(rename = "sub-uid")]
    pub sub_uid: u64,
    pub currency: String,
    pub amount: Decimal,
    #[serde(rename = "type")]
    pub type_: SubUserTransferType,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum SubUserTransferType {
    /// 子用户划转给母用户虚拟币
    MasterTransferIn,
    /// 母用户划转给子用户虚拟币
    MasterTransferOut,
    MasterPointTransferIn,
    MasterPointTransferOut,
}
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubUserListItem {
    pub uid: u64,
    pub user_state: String,
    pub sub_user_name: String,
    pub note: String,
}
