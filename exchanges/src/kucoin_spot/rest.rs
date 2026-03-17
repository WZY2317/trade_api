use crate::base::{
    Account, AccountBase, BookTicker, CommissionRate, ExConfig, Exchange, ExchangeBase, Income,
    IncomeType, Kline, Market, MarketBase, Order, OrderBase, OrderBook, OrderId, SubTransfer,
    Symbol, Ticker, Trade, Transfer, Withdraw,
};
use crate::kucoin_spot::model::{
    AccountHistoryReq, AccountHistoryRsp, CancelOrderRsp, KlineReq, MarketRsp, OrderBookRsp,
    OrderListReq, PostOrderReq, SubTransferReq, SubTransferRsp, TradeHistoryReq, TradeRsp,
    TransferReq, WithdrawReq,
};
use crate::kucoin_spot::rest::path::*;
use crate::kucoin_swap::KucoinRest;
use common::Error;
use ex_core::PostOrderParams;
use log::info;
use rust_decimal::Decimal;
use sonic_rs::Value;
use std::ops::Deref;
use url::Url;

use super::model::{
    BookTickerRsp, CommissionRateRsp, KlineRsp, KucoinSpotSymbol, OrderDetailRsp, PageRsp,
    PostOrderRsp, TickerRsp, TickersRsp,
};

pub const EXCHANGE: Exchange = Exchange::KucoinSpot;

const API_URL: &str = "https://api.kucoin.com";

mod path {
    pub(crate) const TIMESTAMP: &str = "/api/v1/timestamp";

    pub(crate) const ORDER_BOOK_DEPTH20: &str = "/api/v1/market/orderbook/level2_20";
    pub(crate) const ORDER_BOOK_DEPTH100: &str = "/api/v1/market/orderbook/level2_100";
    #[allow(dead_code)]
    pub(crate) const ORDER_BOOK: &str = "/api/v3/market/orderbook/level2";
    pub(crate) const TICKER_BY_SYMBOL: &str = "/api/v1/market/stats";
    pub(crate) const TICKERS: &str = "/api/v1/market/allTickers";
    pub(crate) const BOOK_TICKER: &str = "/api/v1/market/orderbook/level1";
    pub(crate) const CANDLES: &str = "/api/v1/market/candles";
    pub(crate) const SYMBOLS: &str = "/api/v2/symbols";
    pub(crate) const ORDERS: &str = "/api/v1/orders";
    pub(crate) const SUB_TRANSFER: &str = "/api/v2/accounts/sub-transfer";
    pub(crate) const TRANSFER: &str = "/api/v2/accounts/inner-transfer";
    pub(crate) const WITHDRAW: &str = "/api/v1/withdrawals";
}

#[derive(Clone)]
pub struct KucoinSpotRest(pub KucoinRest);

impl Deref for KucoinSpotRest {
    type Target = KucoinRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl KucoinSpotRest {
    fn base_url(_config: &ExConfig) -> Url {
        Url::parse(API_URL).unwrap()
    }

    pub fn new(config: ExConfig) -> Self {
        let base_url = Self::base_url(&config);
        let agent = common::agent::new_agent(
            base_url.host().unwrap().to_string(),
            config.proxy.as_deref(),
        );
        Self(KucoinRest {
            base_url,
            client: agent,
            config,
        })
    }
}

impl MarketBase for KucoinSpotRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    fn server_time(&self) -> Result<u64, Error> {
        self.get(TIMESTAMP, "")
    }

    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        Ok(self.tickers()?.into())
    }

    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        let query_string = format!("symbol={}", KucoinSpotSymbol(symbol));
        let rsp = self.get::<TickerRsp>(TICKER_BY_SYMBOL, &query_string)?;
        Ok(rsp.into())
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        Ok(self.tickers()?.into())
    }

    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let query_string = format!("symbol={}", KucoinSpotSymbol(symbol.clone()));
        let mut book_ticker: BookTicker = self
            .get::<BookTickerRsp>(BOOK_TICKER, &query_string)?
            .into();
        book_ticker.symbol = symbol;
        Ok(book_ticker)
    }

    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let path = match depth {
            20 => ORDER_BOOK_DEPTH20,
            100 => ORDER_BOOK_DEPTH100,
            _ => return Err(Error::new("invalid depth, only support 20 or 100")),
        };
        let query_string = format!("symbol={}", KucoinSpotSymbol(symbol.clone()));
        let rsp = self.get::<OrderBookRsp>(path, &query_string)?;
        let mut order_book: OrderBook = rsp.into();
        order_book.symbol = symbol;
        Ok(order_book)
    }

    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let req = KlineReq::new(symbol, None, begin_ms, end_ms);
        let query_string = serde_urlencoded::to_string(req)?;
        let rsp = self.get::<Vec<KlineRsp>>(CANDLES, &query_string)?;
        let klines = rsp
            .into_iter()
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?;
        Ok(klines)
    }

    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let rsp = self.get::<Vec<MarketRsp>>(SYMBOLS, "")?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        self.get_markets()?
            .into_iter()
            .find(|m| m.symbol == symbol)
            .ok_or_else(|| Error::new("symbol not found"))
    }

    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, _symbol: Symbol) -> Result<Decimal, Error> {
        Ok(Decimal::ONE)
    }
}

impl KucoinSpotRest {
    fn tickers(&self) -> Result<TickersRsp, Error> {
        self.get(TICKERS, "")
    }

    fn get_orders(&self, symbol: Option<Symbol>) -> Result<Vec<Order>, Error> {
        let req = OrderListReq::new(symbol);
        let query_string = serde_urlencoded::to_string(req)?;
        let rsp = self.get_signed::<PageRsp<OrderDetailRsp>>(ORDERS, &query_string)?;
        Ok(rsp.items.into_iter().map(Into::into).collect())
    }
}

impl OrderBase for KucoinSpotRest {
    /* 订单成交相关 */
    /// 查询订单详情
    fn get_order_by_id(&self, _symbol: Symbol, order_id: OrderId) -> Result<Order, Error> {
        let path = format!("{}/{}", ORDERS, order_id);
        let rsp = self.get_signed::<OrderDetailRsp>(path.as_str(), "")?;
        Ok(rsp.into())
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        self.get_orders(Some(symbol))
    }

    /// 获取挂单列表
    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        self.get_orders(None)
    }

    /// 下单接口
    fn post_order(
        &self,
        mut order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        let req = PostOrderReq::from(&order);
        let body = sonic_rs::to_string(&req)?;
        let rsp = self.post::<PostOrderRsp>(ORDERS, body)?;
        order.order_id = rsp.order_id;

        info!("post order: {:?}", order);
        Ok(order)
    }

    /// 撤销订单
    fn cancel_order(&self, _symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        let path = format!("{}/{}", ORDERS, order_id);
        let _ = self.delete::<CancelOrderRsp>(path.as_str(), "")?;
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
        order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        let req = TradeHistoryReq::new(begin_ms, end_ms, symbol, order_id);
        let query_string = serde_urlencoded::to_string(req)?;
        let rsp = self.get_signed::<PageRsp<TradeRsp>>(ORDERS, &query_string)?;
        Ok(rsp.items.into_iter().map(Into::into).collect())
    }
}

impl AccountBase for KucoinSpotRest {
    /* 账户与持仓相关 */
    fn get_user_id(&self) -> Result<u64, Error> {
        let mut account = self.account("trade", None)?;
        Ok(account.remove(0).id)
    }

    /// 获取账户余额
    fn get_account(&self) -> Result<Account, Error> {
        let mut account = self.account("trade", None)?;
        Ok(account.remove(0).into())
    }

    /// 查询账户流水/余额变动
    fn get_incomes(
        &self,
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Vec<Income>, Error> {
        let req = AccountHistoryReq::new(
            symbol.map(|c| c.base.to_string()),
            income_type,
            Some(begin_ms),
            Some(end_ms),
        );
        let query_string = serde_urlencoded::to_string(req)?;
        let rsp = self.get_signed::<Vec<AccountHistoryRsp>>(ORDERS, &query_string)?;
        Ok(rsp.into_iter().map(Into::into).collect())
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, _symbol: Symbol) -> Result<CommissionRate, Error> {
        let rsp = self.get::<CommissionRateRsp>("/api/v1/base-fee", "")?;
        let mut rsp: CommissionRate = rsp.into();
        rsp.symbol = _symbol;
        Ok(rsp)
    }

    fn sub_transfer(&self, transfer: SubTransfer) -> Result<(), Error> {
        let req = SubTransferReq::try_from(transfer)?;
        let body = sonic_rs::to_string(&req)?;
        let _ = self.post::<SubTransferRsp>(SUB_TRANSFER, body)?;
        Ok(())
    }

    fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        let req = TransferReq::from(transfer);
        let body = sonic_rs::to_string(&req)?;
        let _ = self.post::<SubTransferRsp>(TRANSFER, body)?;
        Ok(())
    }

    /// 提现
    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        let req = WithdrawReq::from(withdraw);
        let body = sonic_rs::to_string(&req)?;
        let _ = self.post::<Value>(WITHDRAW, body)?;
        // FIXME parse response withdrawalId
        Ok(String::new())
    }
}

impl ExchangeBase for KucoinSpotRest {}
