use crate::base::*;
use crate::spot::model::*;
use crate::swap::model::{
    BnSymbol, CancelOrderRequest, IncomeParams, NewOrderRequest, OrderBookReq, OrderResponse,
    RestBookTicker, RspTime, TrivialResponse,
};
use crate::swap::rest::{BinanceRest, BnAsyncRest, BnRest};
use chrono::NaiveDateTime;
use common::Error;

use serde::Deserialize;
use url::Url;

use super::model::{BinanceWithdraw, SymbolArg, TradeFee, EXCHANGE};

// public api
const PATH_TIME: &str = "/api/v3/time";
const PATH_EXCHANGE_INFO: &str = "/api/v3/exchangeInfo";
const PATH_BOOK_TICKER: &str = "/api/v3/ticker/bookTicker";
// private api
const PATH_TRANSFER: &str = "/sapi/v1/futures/transfer";
const PATH_SUB_UNI_TRANSFER: &str = "/sapi/v1/sub-account/universalTransfer";
const PATH_SUB_M2S_TRANSFER: &str = "/sapi/v1/managed-subaccount/deposit";
const PATH_SUB_S2M_TRANSFER: &str = "/sapi/v1/managed-subaccount/withdraw";
const PATH_FEE: &str = "/sapi/v1/asset/tradeFee";
pub(crate) const PATH_LISTEN_KEY: &str = "/api/v3/userDataStream";
const PATH_ORDER: &str = "/api/v3/order";
const PATH_ACCOUNT: &str = "/api/v3/account";
const PATH_DEPOSTI_CHAINS: &str = "/sapi/v1/capital/config/getall";
const PATH_DEPOSIT_ADDRESS: &str = "/sapi/v1/capital/deposit/address";
const PATH_DEPOSIT_HISTORY: &str = "/sapi/v1/capital/deposit/hisrec";
const PATH_WITHDRAW: &str = "/sapi/v1/capital/withdraw/apply";
const PATH_WITHDRAW_HISTORY: &str = "/sapi/v1/capital/withdraw/history";
const PATH_SUB_TRANSFER_HISTORY: &str = "/sapi/v1/sub-account/universalTransfer";

#[derive(Clone)]
pub struct BnSpot(Url);
impl BnRest for BnSpot {
    fn new(url: Url) -> Self {
        Self(url)
    }
    fn url(&self) -> &Url {
        &self.0
    }
    fn is_spot() -> bool {
        true
    }
    fn is_pm() -> bool {
        false
    }
}

pub type BinanceSpotRest = BinanceRest<BnSpot>;

impl BinanceSpotRest {
    /// 查询托管子账户的划转记录(适用投资人母账户)
    /// endTime 不能超过当前时间否则报错 -1000 An unknown error occurred
    /// page=0 会报错 -1000
    #[allow(dead_code)]
    pub fn trans_log_for_investor(
        &self,
        start: NaiveDateTime,
        end: NaiveDateTime,
        email: &str,
    ) -> Result<(), Error> {
        #[derive(serde::Serialize)]
        struct Params {
            /// 托管子账户邮箱
            email: String,
            #[serde(flatten)]
            inner: IncomeParams,
        }
        let r: RawValue = self.get_signed(
            "/sapi/v1/managed-subaccount/queryTransLogForInvestor",
            &Params {
                email: email.to_string(),
                inner: IncomeParams {
                    start_time: start.and_utc().timestamp_millis() as _,
                    end_time: end.and_utc().timestamp_millis() as _,
                    page: Some(1),
                    limit: Some(500),
                    symbol: None,
                    income_type: None,
                },
            },
        )?;
        std::fs::write("transfer_records.json", r.get())?;
        Ok(())
    }
    #[allow(dead_code)]
    pub fn get_all_coins_network_list(&self) -> Result<Vec<sonic_rs::OwnedLazyValue>, Error> {
        self.get_signed(PATH_DEPOSTI_CHAINS, &())
    }
    pub(crate) fn spot_exchange_info(&self) -> Result<ExchangeInfo, Error> {
        self.get(PATH_EXCHANGE_INFO, &())
    }
}

impl MarketBase for BinanceSpotRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        Ok(self.get::<_, RspTime>(PATH_TIME, &())?.server_time)
    }
    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        Ok(self
            .spot_exchange_info()?
            .symbols
            .into_iter()
            .map(Into::into)
            .collect())
    }
    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let arg = SymbolArg {
            symbol: BnSymbol::new(symbol, true),
        };
        let markets: ExchangeInfo = self.get(PATH_EXCHANGE_INFO, &arg)?;

        let mut symbols = markets.symbols;
        if symbols.is_empty() {
            return Err(Error::new("no market info"));
        }
        Ok(symbols.remove(0).into())
    }
    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let r: Vec<RestBookTicker> = self.get(PATH_BOOK_TICKER, &())?;
        Ok(r.into_iter().map(|x| x.to_base(EXCHANGE)).collect())
    }
    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        Ok(Vec::new())
    }
    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let r: Depth = self.get(
            "/api/v3/depth",
            &OrderBookReq {
                symbol: BnSymbol::new(symbol.clone(), true),
                limit: depth,
            },
        )?;
        Ok(r.to_orderbook(symbol))
    }
}

impl OrderBase for BinanceSpotRest {}

impl ExchangeBase for BinanceSpotRest {}

impl BinanceSpotRest {
    fn get_accounts(&self) -> Result<AccountsResp, Error> {
        let r: AccountsResp = self.get_signed(PATH_ACCOUNT, &())?;
        Ok(r)
    }
}

impl AccountBase for BinanceSpotRest {
    fn get_user_id(&self) -> Result<u64, Error> {
        Ok(self.get_accounts()?.uid)
    }

    fn get_account(&self) -> Result<Account, Error> {
        Ok(self.get_accounts()?.into())
    }

    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let rsp: [TradeFee; 1] = self.get_signed(
            PATH_FEE,
            &OrderBookReq {
                symbol: BnSymbol::new(symbol, true),
                limit: 0,
            },
        )?;
        let [rsp] = rsp;
        Ok(CommissionRate {
            symbol: rsp.symbol.into(),
            maker_commission_rate: rsp.maker_commission,
            taker_commission_rate: rsp.taker_commission,
        })
    }

    fn is_dual_side(&self) -> Result<bool, Error> {
        Ok(false)
    }

    fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        let transfer_request = BinanceTransfer::try_from(transfer)?;
        let _: BinanceTransferResp = self.post(PATH_TRANSFER, &transfer_request)?;
        Ok(())
    }

    fn sub_transfer(&self, transfer: SubTransfer) -> Result<(), Error> {
        if transfer.is_manage {
            // 如果是管理子账户（币安特有），母账户必须置None
            // 走管理子账户的接口
            match (&transfer.to_account, &transfer.from_account) {
                (Some(_), None) => {
                    let req = M2SSubTransferReq::from(transfer);
                    let _: SubTransferRsp = self.post(PATH_SUB_M2S_TRANSFER, &req)?;
                }
                (None, Some(_)) => {
                    let req = S2MSubTransferReq::from(transfer);
                    let _: SubTransferRsp = self.post(PATH_SUB_S2M_TRANSFER, &req)?;
                }
                _ => {
                    return Err(Error::new(
                        "invalid sub transfer, The master account must be set to None",
                    ))
                }
            }
        } else {
            // 走万向划转接口
            let req = SubTransferReq::from(transfer);
            let _: SubTransferRsp = self.post(PATH_SUB_UNI_TRANSFER, &req)?;
        }
        Ok(())
    }

    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        let params: BinanceWithdraw = withdraw.into();
        let withdraw_rsp: WithdrawRsp = self.post(PATH_WITHDRAW, &params)?;
        let withdraw_id = withdraw_rsp.id;
        log::info!("binance withdraw params = {params:?}");
        log::info!("binance withdraw withraw_id = {withdraw_id}");
        Ok(withdraw_id)
    }

    fn get_deposit_address(&self, currency: &str, chain: Chain) -> Result<String, Error> {
        #[derive(serde::Serialize)]
        struct Req {
            coin: String,
            network: BnChain,
        }
        #[derive(Deserialize)]
        struct Rsp {
            address: String,
        }
        let rsp: Rsp = self.get_signed(
            PATH_DEPOSIT_ADDRESS,
            &Req {
                coin: currency.to_string(),
                network: chain.into(),
            },
        )?;
        Ok(rsp.address)
    }

    fn withdraw_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        let r: Vec<BnDepositWithdrawItem> = self.get_signed(PATH_WITHDRAW_HISTORY, &())?;
        Ok(r.into_iter().map(Into::into).collect())
    }

    fn deposit_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        let r: Vec<BnDepositWithdrawItem> = self.get_signed(PATH_DEPOSIT_HISTORY, &())?;
        Ok(r.into_iter().map(Into::into).collect())
    }

    fn fetch_sub_transfer_history(
        &self,
        from: Option<String>,
        to: Option<String>,
    ) -> Result<Vec<SubTransferRecord>, Error> {
        let r: FetchSubTransResponse = self.get_signed(
            PATH_SUB_TRANSFER_HISTORY,
            &BnFetchSubTransRequest {
                from_email: from,
                to_email: to,
            },
        )?;

        Ok(r.result.into_iter().map(Into::into).collect())
    }
}

pub type BnSpotAsyncRest = BnAsyncRest<BnSpot>;

impl BnSpotAsyncRest {
    #[inline]
    async fn get_accounts(&self) -> Result<AccountsResp, Error> {
        self.get_signed::<_, AccountsResp>(PATH_ACCOUNT, &()).await
    }
}

impl AsyncRest for BnSpotAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    async fn server_time(&self) -> Result<u64, Error> {
        Ok(self.get::<_, RspTime>(PATH_TIME, &()).await?.server_time)
    }
    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let markets: ExchangeInfo = self.get(PATH_EXCHANGE_INFO, &()).await?;
        Ok(markets.symbols.into_iter().map(Into::into).collect())
    }
    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        todo!()
    }
    async fn get_user_id(&self) -> Result<u64, Error> {
        Ok(self.get_accounts().await?.uid)
    }
    async fn get_account(&self) -> Result<Account, Error> {
        Ok(self.get_accounts().await?.into())
    }
    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        todo!()
    }
    async fn post_order(
        &self,
        mut order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let price_match = match _params {
            None => None,
            Some(param) => param.price_match,
        };
        let order_request = NewOrderRequest::new(&order, false, price_match);
        log::info!("req = {order_request:?}");
        let rsp: RawValue = self.post(PATH_ORDER, &order_request).await?;
        log::info!("rsp = {rsp}");

        let order_resp: OrderResponse = sonic_rs::from_str(rsp.get())?;
        order.order_id = order_resp.order_id.to_string();
        order.custom_order_id = Some(order_resp.client_order_id);
        log::info!("post_order {order:?}");
        Ok(order)
    }
    async fn cancel_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        let cancel_request = CancelOrderRequest {
            symbol: BnSymbol::new(symbol, true),
            order_id,
        };

        let _: TrivialResponse = self
            .req(Method::DELETE, PATH_ORDER, &cancel_request, true)
            .await?;

        Ok(())
    }
    async fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        let transfer_request = BinanceTransfer::try_from(transfer)?;
        let _r: BinanceTransferResp = self.post(PATH_TRANSFER, &transfer_request).await?;
        Ok(())
    }

    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let r: Vec<RestBookTicker> = self.get(PATH_BOOK_TICKER, &()).await?;
        Ok(r.into_iter().map(|x| x.to_base(EXCHANGE)).collect())
    }
}
