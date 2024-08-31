use std::ops::Deref;

use common::Error;
use ex_core::{
    new_async_rest_client, Account, Asset, AsyncRest, BookTicker, CommissionRate, ExConfig,
    Exchange, ExchangeBase, Funding, Income, IncomeType, Kline, Market, Method, Order, OrderBook,
    OrderId, Position, PostOrderParams, SubTransfer, Symbol, Ticker, Trade, Transfer, Withdraw,
};
use log::info;
use rust_decimal::Decimal;
use url::Url;

use crate::{
    swap::{HbSymbol, HuobiSwapRest},
    HuobiSwapAsyncRest,
};

use super::model::*;

pub const EXCHANGE: Exchange = Exchange::HuobiSpot;

// TODO check swap/rest common model Exchange convert
#[derive(Clone)]
pub struct HuobiSpotRest {
    inner: HuobiSwapRest,
    account_id: u64,
}

impl Deref for HuobiSpotRest {
    type Target = HuobiSwapRest;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl HuobiSpotRest {
    fn base_url(_config: &ExConfig) -> url::Url {
        Url::parse("https://api.huobi.pro").unwrap()
    }
    pub fn new(config: ExConfig) -> Self {
        let base_url = Self::base_url(&config);
        let agent = common::agent::new_agent(
            base_url.host().unwrap().to_string(),
            config.proxy.as_deref(),
        );
        let inner = HuobiSwapRest {
            base_url,
            client: agent,
            config,
        };
        let account_id = inner.get_spot_account_id().unwrap();
        Self { inner, account_id }
    }
}

impl ExchangeBase for HuobiSpotRest {}

impl HuobiSwapRest {
    fn get_spot_account_id(&self) -> Result<u64, Error> {
        let accounts: Vec<AccountId> = self.get_signed("/v1/account/accounts", ())?;
        let id = accounts
            .into_iter()
            .find(|x| x.r#type == "spot")
            .map(|x| x.id)
            .ok_or_else(|| Error::new("no spot account"))?;
        Ok(id)
    }
}

impl HuobiSpotRest {
    fn tickers(&self) -> Result<Vec<TickerRsp>, Error> {
        let rsp: Vec<TickerRsp> = self.get("/market/tickers", ())?;
        Ok(rsp)
    }

    fn ticker_by_symbol(&self, symbol: &Symbol) -> Result<TickerBySymbolRsp, Error> {
        let rsp: TickerBySymbolRsp = self.get(
            &format!("/market/detail/merged?symbol={}", HbSymbol(symbol.clone())),
            (),
        )?;
        Ok(rsp)
    }

    /// 一次最多批量创建50个子账号
    pub fn sub_user_create(
        &self,
        params: SubUserCreateParams,
    ) -> Result<Vec<SubUserCreateResp>, Error> {
        let body = sonic_rs::to_string(&params).unwrap();
        self.post("/v2/sub-user/creation", &body)
    }
    pub fn sub_user_create_api_key(
        &self,
        params: SubUserCreateApiKeyParams,
    ) -> Result<SubUserCreateApiKeyResp, Error> {
        let body = sonic_rs::to_string(&params).unwrap();
        self.post("/v2/sub-user/api-key-generation", &body)
    }
    /// 限频: 2次/2s
    pub fn sub_user_transfer(&self, mut params: SubUserTransferParams) -> Result<u64, Error> {
        params.currency = params.currency.to_ascii_lowercase();
        let body = sonic_rs::to_string(&params).unwrap();
        let trans_id: u64 = self.post("/v1/subuser/transfer", &body)?;
        Ok(trans_id)
    }
    /// 每页最多查询50个?
    pub fn sub_user_list(&self, from_id: Option<u64>) -> Result<Vec<SubUserListItem>, Error> {
        #[derive(serde::Serialize, Debug)]
        struct Query {
            #[serde(rename = "fromId")]
            from_id: u64,
        }
        if let Some(id) = from_id {
            self.get_signed("/v2/sub-user/user-list", Query { from_id: id })
        } else {
            self.get_signed("/v2/sub-user/user-list", ())
        }
    }
}

impl ex_core::MarketBase for HuobiSpotRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    /// 获取服务器时间(ms)
    fn server_time(&self) -> Result<u64, Error> {
        let rsp: u64 = self.get("/v1/common/timestamp", ())?;
        Ok(rsp)
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        let rsp = self.tickers()?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取市场行情自定义交易对
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        let rsp = self.ticker_by_symbol(&symbol)?;
        let mut rsp: Ticker = rsp.into();
        rsp.symbol = symbol;
        Ok(rsp)
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let rsp = self.tickers()?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let rsp = self.ticker_by_symbol(&symbol)?;
        let mut rsp: BookTicker = rsp.into();
        rsp.symbol = symbol;
        Ok(rsp)
    }

    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let rsp: DepthRsp = self.get(
            &format!(
                "/market/depth?symbol={}&type=step0&depth={}",
                HbSymbol(symbol),
                depth
            ),
            (),
        )?;
        Ok(rsp.into())
    }

    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let rsp: Vec<KlineRsp> = self.get(
            &format!(
                "/market/history/kline?symbol={}&period=1min&from={}&to={}",
                HbSymbol(symbol),
                begin_ms,
                end_ms
            ),
            (),
        )?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }
}

impl ex_core::OrderBase for HuobiSpotRest {
    /* 订单成交相关 */
    /// 查询订单详情, 不支持根据symbol 查询
    fn get_order_by_id(&self, _symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        let req = OrderReq { order_id };
        let rsp: OrderRsp = self.get_signed(&format!("/v1/order/orders/{order_id}"), req)?;
        Ok(rsp.into())
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        let req = OpenOrderReq {
            symbol: HbSymbol(symbol),
        };
        let rsp: Vec<OrderRsp> = self.get_signed("/v1/order/openOrders", req)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取挂单列表
    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let rsp: Vec<OrderRsp> = self.get_signed("/v1/order/openOrders", ())?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 下单接口
    fn post_order(
        &self,
        mut order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let account_id = self.account_id;
        let req = PlaceOrderReq::from(&order, account_id);
        let req = sonic_rs::to_string(&req).unwrap();
        let id: String = self.post("/v1/order/orders/place", &req)?;
        order.order_id = id;

        info!("post order: {order:?}");

        Ok(order)
    }

    /// 撤销订单
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let req = CancelOrderReq {
            symbol: HbSymbol(symbol),
            order_id,
        };

        let req = sonic_rs::to_string(&req).unwrap();

        let _ = self.post::<String>(&format!("/v1/order/orders/{order_id}/submitcancel"), &req);
        Ok(())
    }

    /// 是否支持修改订单
    fn support_amend_order(&self) -> bool
    where
        Self: Sized,
    {
        false
    }

    /// 获取用户最近历史成交记录(最近在币安指的是7天，在gate指的是半年)
    fn get_user_trades(
        &self,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        symbol: Symbol,
        _order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        let req = OrderHistoryReq::new(symbol, begin_ms, end_ms);
        let rsp: Vec<TradeRsp> = self.get_signed("/v1/order/matchresults", req)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }
}

impl ex_core::AccountBase for HuobiSpotRest {
    /* 账户与持仓相关 */
    fn get_user_id(&self) -> Result<u64, Error> {
        self.get_signed("/v2/user/uid", ())
    }

    /// 获取账户余额
    fn get_account(&self) -> Result<Account, Error> {
        let id = self.account_id;
        let url = format!("/v1/account/accounts/{}/balance", id);
        let rsp: AccountRsp = self.get_signed(&url, ())?;
        let assets: Vec<Asset> = rsp.into();
        let usdt = assets.iter().find(|x| x.asset.to_lowercase() == "usdt");
        let available_balance = usdt.map(|x| x.available_balance).unwrap_or_default();
        let account = Account {
            exchange: EXCHANGE,
            balance: usdt.map(|x| x.balance).unwrap_or_default(),
            available_balance,
            frozen_balance: usdt.map(|x| x.frozen_balance).unwrap_or_default(),
            unrealized_pnl: Decimal::ZERO,
            max_withdraw: available_balance,
            margin_balance: Decimal::ZERO,
            assets,
        };
        Ok(account)
    }

    /// 查询账户流水/余额变动
    fn get_incomes(
        &self,
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Vec<Income>, Error> {
        let typs = income_type.and_then(TransactType::from_income_type);
        let account_id = self.get_user_id()?;
        let req = AccountHistoryReq::new(
            account_id,
            symbol.map(|s| s.base),
            typs,
            Some(begin_ms),
            Some(end_ms),
        );
        let rsp: Vec<AccountHistoryRsp> = self.get_signed("/v1/account/history", req)?;

        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let req = CommissionRateReq::new(&symbol);
        let rsp: [CommissionRateRsp; 1] =
            self.get_signed("/v2/reference/transact-fee-rate", req)?;
        let [rsp] = rsp;
        let rate = CommissionRate {
            symbol,
            maker_commission_rate: rsp.maker_fee_rate,
            taker_commission_rate: rsp.taker_fee_rate,
        };
        Ok(rate)
    }

    /// 主账户资金划转
    fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        let req = TransferReq::from(transfer);
        let req = sonic_rs::to_string(&req).unwrap();
        let _trans_id: u64 = self.post("/v2/account/transfer", &req)?;
        Ok(())
    }

    /// 子母账户资金划转
    fn sub_transfer(&self, transfer: SubTransfer) -> Result<(), Error> {
        let req = SubTransferReq::try_from(transfer)?;
        let req = sonic_rs::to_string(&req).unwrap();
        let _: ex_core::RawValue = self.post("/v1/account/transfer", &req)?;
        Ok(())
    }

    fn get_deposit_address(&self, currency: &str, chain: ex_core::Chain) -> Result<String, Error> {
        let params = DepositAddrReq {
            currency: currency.to_ascii_lowercase(),
        };
        let r: Vec<DepositAddr> = self.get_signed("/v2/account/deposit/address", params)?;
        let chain = HuobiChain::from(chain);
        Ok(r.into_iter().find(|x| x.chain == chain).unwrap().address)
    }

    /// 提现
    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        let req = WithdrawReq::from(withdraw);
        let req = sonic_rs::to_string(&req).unwrap();
        let withdraw_id: i64 = self.post("/v1/dw/withdraw/api/create", &req)?;
        Ok(withdraw_id.to_string())
    }
}

#[derive(Clone)]
pub struct HuobiSpotAsyncRest(HuobiSwapAsyncRest);

impl Deref for HuobiSpotAsyncRest {
    type Target = HuobiSwapAsyncRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl HuobiSpotAsyncRest {
    fn base_url(_config: &ExConfig) -> url::Url {
        Url::parse("https://api.huobi.pro").unwrap()
    }
    pub fn new(config: ExConfig) -> Self {
        let base_url = Self::base_url(&config);
        Self(HuobiSwapAsyncRest {
            base_url,
            client: new_async_rest_client(None, config.proxy.as_deref()),
            config,
        })
    }
}

impl HuobiSpotAsyncRest {
    async fn tickers(&self) -> Result<Vec<TickerRsp>, Error> {
        let rsp: Vec<TickerRsp> = self
            .client
            .request(Method::GET, self.base_url.join("market/tickers")?)
            .send()
            .await?
            .json::<Vec<TickerRsp>>()
            .await?;
        Ok(rsp)
    }

    // async fn ticker_by_symbol(&self, symbol: &Symbol) -> Result<TickerBySymbolRsp, Error> {
    //     let rsp: TickerBySymbolRsp = self
    //         .client
    //         .request(
    //             Method::GET,
    //             self.base_url.join(&format!(
    //                 "market/detail/merged?symbol={}",
    //                 HbSymbol(symbol.clone())
    //             ))?,
    //         )
    //         .send()
    //         .await?
    //         .json::<TickerBySymbolRsp>()
    //         .await?;
    //     Ok(rsp)
    // }
}

impl AsyncRest for HuobiSpotAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    /* public api */
    async fn server_time(&self) -> Result<u64, Error> {
        let rsp: u64 = self.get("/v1/common/timestamp", ()).await?;
        Ok(rsp)
    }
    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        unimplemented!()
    }
    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let rsp = self.tickers().await?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }
    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        unimplemented!()
    }
    /* private api */
    async fn get_user_id(&self) -> Result<u64, Error> {
        self.get_signed("/v2/user/uid", ()).await
    }

    async fn get_account(&self) -> Result<Account, Error> {
        let id: Vec<AccountId> = self.get_signed("/v1/account/accounts", ()).await?;
        let valuation: ValuationRsp = self.get_signed("/v2/account/valuation", ()).await?;
        let mut account: Account = valuation.into();
        let url = format!("/v1/account/accounts/{}/balance", id[0].id);
        let rsp: AccountRsp = self.get_signed(&url, ()).await?;
        account.assets = rsp.into();
        Ok(account)
    }
    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        unimplemented!()
    }
    async fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let rsp: Vec<OrderRsp> = self.get_signed("/v1/order/openOrders", ()).await?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }
    async fn is_dual_side(&self) -> Result<bool, Error> {
        unimplemented!()
    }
    async fn post_order(
        &self,
        order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let user_id = self.get_user_id().await?;
        let req = PlaceOrderReq::from(&order, user_id);
        let req = sonic_rs::to_string(&req).unwrap();
        let id: String = self.post("/v1/order/orders/place", &req).await?;
        let mut order = order;
        order.order_id = id;
        Ok(order)
    }
    async fn cancel_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        let req = CancelOrderReq {
            symbol: HbSymbol(symbol),
            order_id,
        };
        let req = sonic_rs::to_string(&req).unwrap();
        self.post("/v1/order/orders/{order_id}/submitcancel", &req)
            .await
    }
    async fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        let req = TransferReq::from(transfer);
        let req = sonic_rs::to_string(&req).unwrap();
        self.post("/v2/account/transfer", &req).await
    }
}
