use crate::base::{Account, AccountSymbol, Asset, Exchange, SubTransfer, Transfer, Withdraw, USDT};
use common::Error;
use ex_core::Chain;
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

pub(crate) const EXCHANGE: Exchange = Exchange::CoinexSpot;

#[derive(Serialize, Debug)]
pub struct CeTransfer {
    coin_type: String,
    transfer_side: TransferSide,
    amount: Decimal,
}

impl TryFrom<Transfer> for CeTransfer {
    type Error = Error;

    fn try_from(v: Transfer) -> Result<Self, Self::Error> {
        let transfer_side = match (&v.from, &v.to) {
            (AccountSymbol::Spot, AccountSymbol::UsdtFuture) => TransferSide::In,
            (AccountSymbol::UsdtFuture, AccountSymbol::Spot) => TransferSide::Out,
            _ => {
                return Err(Error::new(
                    "coinex only transfers between main and umfuture are supported",
                ))
            }
        };
        Ok(Self {
            coin_type: v.asset,
            transfer_side,
            amount: v.amount,
        })
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum TransferSide {
    In,
    Out,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "UPPERCASE")]
pub enum CeAccountType {
    /// 现货账户
    Spot,
    /// 合约账户
    Perpetual,
}

impl TryFrom<&AccountSymbol> for CeAccountType {
    type Error = Error;

    fn try_from(v: &AccountSymbol) -> Result<Self, Self::Error> {
        match v {
            AccountSymbol::Spot => Ok(Self::Spot),
            AccountSymbol::UsdtFuture => Ok(Self::Perpetual),
            _ => Err(Error::new(
                "coinex only transfers between main and usdt_future are supported",
            )),
        }
    }
}

#[derive(Serialize, Debug)]
pub struct CeSubTransfer {
    /// 转出账户, 为空时表示主账号转出
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_user_name: Option<String>,
    /// 转入账户, 为空时表示主账号转入
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_user_name: Option<String>,
    pub from_account_type: CeAccountType,
    pub to_account_type: CeAccountType,
    pub asset: String,
    pub amount: Decimal,
}

impl TryFrom<SubTransfer> for CeSubTransfer {
    type Error = Error;

    fn try_from(value: SubTransfer) -> Result<Self, Self::Error> {
        Ok(Self {
            from_user_name: value.from_account,
            to_user_name: value.to_account,
            from_account_type: CeAccountType::try_from(&value.from_account_type)?,
            to_account_type: CeAccountType::try_from(&value.to_account_type)?,
            asset: value.asset,
            amount: value.amount,
        })
    }
}

#[derive(Serialize, Debug)]
pub enum CeChain {
    TRC20,
    ERC20,
    // BTC chain
    #[allow(dead_code)]
    Omni,
}
impl CeChain {
    pub fn from_coin_and_chain(coin: &str, chain: Chain) -> Result<Self, Error> {
        match chain {
            Chain::TRX => Ok(Self::TRC20),
            Chain::ETH => Ok(Self::ERC20),
            _ => Err(Error::new(&format!("coinex {coin} unsupported {chain:?}"))),
        }
    }
}
impl Into<Chain> for CeChain {
    fn into(self) -> Chain {
        match self {
            CeChain::TRC20 => Chain::TRX,
            CeChain::ERC20 => Chain::ETH,
            CeChain::Omni => unreachable!("Omni chain"),
        }
    }
}

#[derive(Serialize, Debug)]
pub struct CeWithdraw {
    pub smart_contract_name: CeChain,
    pub coin_type: String,
    pub coin_address: String,
    pub transfer_method: String,
    pub actual_amount: Decimal,
}

impl CeWithdraw {
    pub fn new(params: Withdraw, chain: CeChain) -> Self {
        Self {
            smart_contract_name: chain,
            coin_type: params.coin,
            coin_address: params.address,
            transfer_method: if params.is_local {
                "local".to_string()
            } else {
                "onchain".to_string()
            },
            actual_amount: params.amount,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Balance {
    available: Decimal,
    frozen: Decimal,
    // lock: Decimal,
}

#[derive(Debug, Deserialize)]
pub struct AccountsResp(FxHashMap<String, Balance>);

impl Into<Account> for AccountsResp {
    fn into(self) -> Account {
        let mut balances = self.0;
        let mut account = Account {
            exchange: EXCHANGE,
            ..Default::default()
        };
        if let Some(usdt) = balances.remove(USDT) {
            let free = usdt.available;
            let frozen = usdt.frozen;
            let total = free + frozen;
            account.balance = total;
            account.available_balance = free;
            account.frozen_balance = frozen;
        }
        account.assets = balances
            .into_iter()
            .map(|(asset, balance)| {
                let free = balance.available;
                let frozen = balance.frozen;
                let total = free + frozen;
                Asset {
                    asset,
                    balance: total,
                    available_balance: free,
                    frozen_balance: frozen,
                    unrealized_pnl: Default::default(),
                }
            })
            .collect();
        account
    }
}

#[derive(Serialize, Debug)]
pub struct SubAccountReq {
    pub page: u32,
    pub limit: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub_user_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frozen: Option<bool>,
}

impl Default for SubAccountReq {
    fn default() -> Self {
        Self {
            page: 1,
            limit: 1000,
            sub_user_name: None,
            frozen: None,
        }
    }
}

/// 账号权限
#[derive(Debug, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Permission {
    /// 合约交易权限
    Perpetual,
    /// 杠杆交易权限
    Margin,
    /// AMM功能
    Amm,
    /// API管理权限
    Api,
}

/// 子账号
#[derive(Debug, Deserialize)]
pub struct SubAccount {
    pub user_name: String,
    pub permissions: Vec<Permission>,
    pub frozen: bool,
    pub managed: bool,
    pub balance_usd: Decimal,
}

/// 子账号列表响应
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct SubAccountRsp {
    pub curr_page: u32,
    pub has_next: bool,
    pub per_page: u32,
    pub total_page: u32,
    pub count: u32,
    pub data: Vec<SubAccount>,
    pub total: u32,
}

#[derive(Deserialize)]
pub struct WithdrawRsp {
    pub coin_withdraw_id: u64,
}
