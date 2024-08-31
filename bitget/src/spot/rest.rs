use std::ops::Deref;

use common::{time_ns, Error};
use ex_core::{Chain, PostOrderParams};
use log::info;
use rust_decimal::Decimal;

use self::spot_path::*;
use super::model::*;
use crate::{
    spot::rest::spot_path::{ACCOUNT, ACCOUNT_ASSETS, INCOMES, TRANSFER, WITHDRAW},
    swap::{
        bitget_path::{BATCH_CREATE_SUBACC, FEE_RATE},
        BaseSymbolReq, BgSymbol, BitgetSwapRest, CommissionRateReq, FeeRateRsp, KlineReq, KlineRsp,
        OrderBookReq, OrderBookRsp, OrderRsp, TickerRsp,
    },
    BgSwapAsyncRest,
};
use ex_core::*;

pub(crate) const EXCHANGE: Exchange = Exchange::BitgetSpot;

const SPOT: &str = "spot";
const WEB_POST_ORDER_URL: &str = "https://www.bitget.com/v1/spot/order/placeOrder";

#[allow(dead_code)]
mod spot_path {
    use super::SPOT;
    use crate::swap::bitget_path;
    use const_str::format as cfmt;

    pub const POST_ORDER: &str = cfmt!("{SPOT}/trade/place-order");
    pub const TICKERS: &str = cfmt!("{SPOT}/{}", bitget_path::GET_TICKERS);
    pub const BOOK_TICKERS: &str = cfmt!("{SPOT}/{}", bitget_path::BOOK_TICKERS);
    pub const CANDLES: &str = cfmt!("{SPOT}/{}", bitget_path::CANDLES);
    pub const MARKETS: &str = cfmt!("{SPOT}/public/symbols");
    pub const ACCOUNT: &str = cfmt!("{SPOT}/account/info");
    pub const ACCOUNT_ASSETS: &str = cfmt!("{SPOT}/account/assets");
    pub const INCOMES: &str = cfmt!("{SPOT}/account/bills");
    pub const TRANSFER: &str = cfmt!("spot/wallet/transfer");
    pub const SUB_TRANSFER: &str = cfmt!("spot/wallet/subaccount-transfer");
    pub const DEPOSIT: &str = "spot/wallet/deposit-address";
    pub const WITHDRAW: &str = cfmt!("spot/wallet/withdrawal");
    pub const ORDER_DETAIL: &str = cfmt!("spot/trade/orderInfo");
    pub const ORDER_LIST: &str = cfmt!("{SPOT}/{}", bitget_path::ORDER_LIST);
    pub const CANCEL_ORDER: &str = cfmt!("{SPOT}/trade/unfilled-orders");
    pub const MODIFY_ORDER: &str = cfmt!("{SPOT}/{}", bitget_path::MODIFY_ORDER);
    // pub const SYMBOLS: &str = "spot/public/symbols";
}

// TODO check swap/rest common model Exchange convert
#[derive(Clone)]
pub struct BitgetSpotRest(BitgetSwapRest);

impl Deref for BitgetSpotRest {
    type Target = BitgetSwapRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl ExchangeBase for BitgetSpotRest {}

impl BitgetSpotRest {
    pub fn new(config: ExConfig) -> Self {
        Self(BitgetSwapRest::new(config))
    }

    pub fn spot_tickers(&self) -> Result<Vec<TickerRsp>, Error> {
        let req = BaseSymbolReq::new(None, None);
        let rsp = self.get::<Vec<TickerRsp>>(TICKERS, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp)
    }

    fn ticker_by_symbol(&self, symbol: Symbol) -> Result<TickerRsp, Error> {
        let req = BaseSymbolReq::new(Some(symbol), None);
        let rsp: [TickerRsp; 1] = self.get(TICKERS, &serde_urlencoded::to_string(req)?)?;
        let [ticker] = rsp;
        Ok(ticker)
    }

    fn book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let rsp = self.spot_tickers()?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    fn book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let ticker = self.ticker_by_symbol(symbol)?;
        Ok(ticker.into())
    }

    fn post_order_with_api(&self, mut order: Order) -> Result<Order, Error> {
        let req = OrderReq::from_order(&order);
        let req = sonic_rs::to_string(&req)?;
        let rsp: OrderRsp = self.post(POST_ORDER, req)?;

        order.order_id = rsp.order_id;
        order.posted_ns = time_ns();

        log::info!("post_order {order:?}");

        Ok(order)
    }

    pub fn create_sub_accounts(
        &self,
        reqs: Vec<BgSubAccountReq>,
    ) -> Result<Vec<BgSubAccountRsp>, Error> {
        self.post(BATCH_CREATE_SUBACC, sonic_rs::to_string(&reqs)?)
    }
}

impl MarketBase for BitgetSpotRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    /// 获取服务器时间(ms)
    fn server_time(&self) -> Result<u64, Error> {
        self.0.server_time()
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        Ok(self.spot_tickers()?.into_iter().map(Into::into).collect())
    }

    /// 获取市场行情自定义交易对
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        let ticker = self.ticker_by_symbol(symbol)?;
        Ok(ticker.into())
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        self.book_tickers()
    }

    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        self.book_ticker_by_symbol(symbol)
    }

    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let req = OrderBookReq::new(symbol.clone(), depth, None);
        let rsp = self.get::<OrderBookRsp>(BOOK_TICKERS, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp.to_base(symbol))
    }

    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let req = KlineReq::without_type(symbol, begin_ms, end_ms);
        let rsp = self.get::<Vec<KlineRsp>>(CANDLES, &serde_urlencoded::to_string(req)?)?;
        let klines = rsp
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?;
        Ok(klines)
    }

    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let req = BaseSymbolReq::default();
        let rsp = self.get::<Vec<MarketRsp>>(MARKETS, &serde_urlencoded::to_string(req)?)?;
        log::trace!("{:?}", rsp);
        let rsp = rsp.into_iter().map(Into::into).collect();
        Ok(rsp)
    }

    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let req = BaseSymbolReq::new(Some(symbol), None);
        let rsp = self.get::<[MarketRsp; 1]>(MARKETS, &serde_urlencoded::to_string(req)?)?;
        let [market] = rsp;
        Ok(market.into())
    }

    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, _symbol: Symbol) -> Result<Decimal, Error> {
        Ok(Decimal::ONE)
    }
}

impl AccountBase for BitgetSpotRest {
    /* 账户与持仓相关 */
    fn get_user_id(&self) -> Result<u64, Error> {
        let rsp = self.get_signed::<UserInfoRsp>(ACCOUNT, "")?;
        Ok(rsp.user_id)
    }

    fn is_dual_side(&self) -> Result<bool, Error> {
        Ok(false)
    }

    fn set_leverage(&self, _symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        if leverage != 1 {
            return Err(common::err!("Bitget spot leverage must be 1"));
        }
        Ok(Decimal::ONE)
    }

    /// 获取账户余额
    fn get_account(&self) -> Result<Account, Error> {
        let rsp = self.get_signed::<Vec<AccountRsp>>(ACCOUNT_ASSETS, "")?;
        let rsp: Vec<Asset> = rsp.into_iter().map(Into::into).collect();
        log::debug!("Bitget spot account assets: {rsp:?}");
        let mut balance = Decimal::ZERO;
        let mut available_balance = Decimal::ZERO;
        let mut frozen_balance = Decimal::ZERO;
        let unrealized_pnl = Decimal::ZERO;
        if let Some(usdt) = rsp.iter().find(|x| x.asset.to_lowercase() == "usdt") {
            log::debug!("Bitget account usdt: {usdt:?}");
            balance = usdt.balance;
            available_balance = usdt.available_balance;
            frozen_balance = usdt.frozen_balance;
        }
        let account = Account {
            exchange: EXCHANGE,
            balance,
            margin_balance: balance,
            available_balance,
            frozen_balance,
            unrealized_pnl,
            assets: rsp,
            max_withdraw: available_balance,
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
        let req = IncomeReq::new(begin_ms, end_ms, symbol, income_type)?;
        let rsp = self.get_signed::<Vec<IncomeRsp>>(INCOMES, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取持仓信息(包含全仓/逐仓信息)
    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
        let rsp: Vec<AccountRsp> =
            self.get_signed(ACCOUNT_ASSETS, &format!("coin={}", symbol.base))?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取所有持仓
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let rsp: Vec<AccountRsp> = self.get_signed(ACCOUNT_ASSETS, "")?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let req = CommissionRateReq::new(symbol.clone(), "spot");
        let rsp = self.get_signed::<FeeRateRsp>(FEE_RATE, &serde_urlencoded::to_string(req)?)?;
        Ok(CommissionRate {
            symbol,
            maker_commission_rate: rsp.maker_fee_rate,
            taker_commission_rate: rsp.taker_fee_rate,
        })
    }

    /// 主账户资金划转
    fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        let req = TransferReq::from(transfer);
        let _: RawValue = self.post(TRANSFER, sonic_rs::to_string(&req)?)?;
        Ok(())
    }

    /// 子母账户资金划转
    fn sub_transfer(&self, transfer: SubTransfer) -> Result<(), Error> {
        let req = SubTransferReq {
            from_type: transfer.from_account_type.into(),
            to_type: transfer.to_account_type.into(),
            amount: transfer.amount,
            coin: transfer.asset,
            from_user_id: transfer
                .from_account
                .unwrap_or_else(|| self.get_user_id().unwrap().to_string()),
            to_user_id: transfer
                .to_account
                .unwrap_or_else(|| self.get_user_id().unwrap().to_string()),
        };
        let _: RawValue = self.post(SUB_TRANSFER, sonic_rs::to_string(&req)?)?;
        Ok(())
    }

    fn get_deposit_address(&self, currency: &str, chain: Chain) -> Result<String, Error> {
        let params = DepositAddrReq {
            coin: currency.to_string(),
            chain: chain.into(),
        };
        let r: DepositAddr = self.get_signed(DEPOSIT, &serde_urlencoded::to_string(params)?)?;
        Ok(r.address)
    }

    /// 提现
    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        let req = WithdrawReq::from(withdraw);
        let rsp: OrderRsp = self.post(WITHDRAW, sonic_rs::to_string(&req)?)?;
        Ok(rsp.order_id)
    }

    fn withdraw_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        let end_time = common::time_ms();
        let start_time = end_time - 7 * 24 * 3600 * 1000;
        let query = format!("startTime={start_time}&endTime={end_time}");
        let r: Vec<BgDepositWithdrawItem> =
            self.get_signed("spot/wallet/withdrawal-records", &query)?;
        Ok(r.into_iter().map(Into::into).collect())
    }

    fn deposit_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        let end_time = common::time_ms();
        let start_time = end_time - 7 * 24 * 3600 * 1000;
        let query = format!("startTime={start_time}&endTime={end_time}");
        let r: Vec<BgDepositWithdrawItem> =
            self.get_signed("spot/wallet/deposit-records", &query)?;
        Ok(r.into_iter().map(Into::into).collect())
    }
}

impl OrderBase for BitgetSpotRest {
    /* 订单成交相关 */
    /// 查询订单详情
    fn get_order_by_id(&self, _symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        let req = OrderDetailReq::new(Some(order_id.into()));
        let rsp =
            self.get_signed::<OrderDetailRsp>(ORDER_DETAIL, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp.into())
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        let req = format!("symbol={}", BgSymbol::new(symbol, true));
        let rsp = self.get_signed::<Vec<OpenOrderDetailRsp>>(ORDER_LIST, &req)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取挂单列表
    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        let rsp = self.get_signed::<Vec<OpenOrderDetailRsp>>(ORDER_LIST, "")?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 下单接口
    fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        order.trade_ns = time_ns();
        if self.config.cookie.is_none() || params.as_ref().map_or(false, |x| x.forbid_cookie) {
            return self.post_order_with_api(order);
        }
        let req = CookieOrderReq::from(&order);
        let _rsp: RawValue = self.post(WEB_POST_ORDER_URL, sonic_rs::to_string(&req)?)?;
        order.posted_ns = time_ns();
        Ok(order)
    }

    /// 撤销订单
    fn cancel_order(&self, _symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let req = format!("{{\"orderId\": \"{}\"}}", order_id);
        let _: RawValue = self.post(CANCEL_ORDER, req)?;
        Ok(())
    }

    /// 是否支持修改订单
    fn support_amend_order(&self) -> bool
    where
        Self: Sized,
    {
        false
    }

    fn get_user_trades(
        &self,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        symbol: Symbol,
        order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        let req = OrderHistoryReq::new(symbol, order_id, begin_ms, end_ms);
        let rsp = self
            .get_signed::<Vec<OrderHistoryRsp>>(ORDER_LIST, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 下委托订单
    fn post_plan_order(
        &self,
        mut order: PlanOrder,
        _params: Option<PostOrderParams>,
    ) -> Result<PlanOrder, Error> {
        let req = PlanOrderReq::from(&order);
        let rsp: PlanOrderRsp =
            self.post("spot/trade/place-plan-order", sonic_rs::to_string(&req)?)?;

        order.order_id = rsp.order_id;
        info!("post_plan_order {order:?}");

        Ok(order)
    }

    /// 撤销委托订单
    fn cancel_plan_order(&self, _symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let req = CancelPlanOrderReq::new(order_id);
        let _: RawValue = self.post("spot/trade/cancel-plan-order", sonic_rs::to_string(&req)?)?;
        Ok(())
    }
}

#[derive(Clone)]
pub struct BgSpotAsyncRest(BgSwapAsyncRest);

impl Deref for BgSpotAsyncRest {
    type Target = BgSwapAsyncRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl BgSpotAsyncRest {
    pub fn new(config: ExConfig) -> Self {
        Self(BgSwapAsyncRest::new(config))
    }

    async fn post_order_with_api(&self, mut order: Order) -> Result<Order, Error> {
        let req = OrderReq::from_order(&order);
        let req = sonic_rs::to_string(&req)?;
        let rsp: OrderRsp = self.post(POST_ORDER, req).await?;

        order.order_id = rsp.order_id;
        order.posted_ns = time_ns();

        log::info!("post_order {order:?}");

        Ok(order)
    }

    async fn spot_tickers(&self) -> Result<Vec<TickerRsp>, Error> {
        let req = BaseSymbolReq::new(None, None);
        let rsp = self.get(TICKERS, &req).await?;
        Ok(rsp)
    }
}

impl AsyncRest for BgSpotAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        let rsp = self.spot_tickers().await?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /* public api */
    async fn server_time(&self) -> Result<u64, Error> {
        self.0.server_time().await
    }

    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let req = BaseSymbolReq::default();
        let rsp = self.get::<_, Vec<MarketRsp>>(MARKETS, &req).await?;
        let rsp = rsp.into_iter().map(Into::into).collect();
        Ok(rsp)
    }
    // async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
    //     todo!()
    // }
    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        todo!()
    }
    // async fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
    //     todo!()
    // }
    // /* private api */
    async fn get_user_id(&self) -> Result<u64, Error> {
        let rsp: AccountInfoRsp = self.get_signed(ACCOUNT, ()).await?;
        Ok(rsp.user_id)
    }
    async fn get_account(&self) -> Result<Account, Error> {
        let booktickers = self
            .spot_tickers()
            .await
            .map_err(|e| common::err!("get spot book tickers error: {e}"))?
            .into_iter()
            .filter(|x| x.symbol.inner.quote == QuoteCcy::USDT)
            .collect::<Vec<_>>();

        let tickers_map = booktickers
            .into_iter()
            .map(|x| (x.symbol.inner.base.to_ascii_lowercase().clone(), x))
            .collect::<std::collections::HashMap<_, _>>();

        let rsp: Vec<AccountRsp> = self.get_signed(ACCOUNT_ASSETS, ()).await?;
        let assets: Vec<Asset> = rsp.into_iter().map(Into::into).collect();
        // let mut balance = Decimal::ZERO;
        let mut available_balance = Decimal::ZERO;
        let mut frozen_balance = Decimal::ZERO;
        let unrealized_pnl = Decimal::ZERO;
        if let Some(usdt) = assets.iter().find(|x| x.asset.to_lowercase() == "usdt") {
            // balance = usdt.balance;
            available_balance = usdt.available_balance;
            frozen_balance = usdt.frozen_balance;
        }

        let balance = assets.iter().fold(Decimal::ZERO, |sum, x| {
            if x.asset.to_lowercase() == "usdt" {
                sum + x.balance
            } else {
                let ticker = tickers_map.get(&x.asset.to_ascii_lowercase());
                if let Some(ticker) = ticker {
                    let notional = x.balance * ticker.last_pr;
                    log::debug!(
                        "asset: {}, balance: {}, last_pr: {}, notional: {}",
                        x.asset,
                        x.balance,
                        ticker.last_pr,
                        notional
                    );
                    sum + notional
                } else {
                    log::error!("get_account ticker not found: {}", x.asset);
                    Decimal::ZERO
                }
            }
        });
        let account = Account {
            exchange: EXCHANGE,
            balance,
            margin_balance: balance,
            available_balance,
            frozen_balance,
            unrealized_pnl,
            assets,
            max_withdraw: available_balance,
        };
        Ok(account)
    }
    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        let rsp: Vec<AccountRsp> = self.get_signed(ACCOUNT_ASSETS, ()).await?;
        Ok(rsp
            .into_iter()
            .map(|account_rsp| account_rsp.into())
            .collect())
    }

    async fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        let req = CommissionRateReq::new(symbol.clone(), "spot");
        let rsp: FeeRateRsp = self.get_signed(FEE_RATE, &req).await?;
        Ok(CommissionRate {
            symbol,
            maker_commission_rate: rsp.maker_fee_rate,
            taker_commission_rate: rsp.taker_fee_rate,
        })
    }
    // async fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
    //     unimplemented!()
    // }
    async fn is_dual_side(&self) -> Result<bool, Error> {
        Ok(false)
    }

    async fn post_order(
        &self,
        mut order: Order,
        params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        order.trade_ns = time_ns();
        if self.config.cookie.is_none() || params.as_ref().map_or(false, |x| x.forbid_cookie) {
            return self.post_order_with_api(order).await;
        }
        let req = CookieOrderReq::from(&order);

        log::debug!("cookie post_order req: {req:?}");

        let rsp: CookieOrderRsp = self
            .make_cookie_request(Method::POST, req, WEB_POST_ORDER_URL)
            .await?;

        log::debug!("cookie post_order rsp: {rsp:?}");

        order.order_id = rsp.order_id;
        order.custom_order_id = rsp.client_oid;

        Ok(order)
    }
    async fn post_plan_order(
        &self,
        order: PlanOrder,
        _params: Option<PostOrderParams>,
    ) -> Result<PlanOrder, Error> {
        let req = PlanOrderReq::from(&order);
        let req = sonic_rs::to_string(&req)?;
        let rsp: PlanOrderRsp = self.post("spot/trade/place-plan-order", req).await?;

        let mut order = order;
        order.order_id = rsp.order_id;
        info!("post_plan_order {order:?}");
        Ok(order)
    }
    async fn cancel_order(&self, _symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        let req = format!("{{\"orderId\": \"{}\"}}", order_id);
        let req = sonic_rs::to_string(&req)?;
        let _: RawValue = self.post("spot/trade/cancel-order", req).await?;
        Ok(())
    }
    async fn cancel_plan_order(&self, _symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        let req = CancelPlanOrderReq::new(order_id);
        let req = sonic_rs::to_string(&req)?;
        let _: RawValue = self.post("spot/trade/cancel-plan-order", req).await?;
        Ok(())
    }

    async fn set_leverage(&self, _symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        if leverage != 1 {
            return Err(common::err!("Bitget spot leverage must be 1"));
        }
        Ok(Decimal::ONE)
    }
    // async fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
    //     unimplemented!()
    // }
}
