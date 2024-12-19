use self::path::*;

use super::{
    model::{AccountReq, AccountRsp, FundingRateRsp, TickerRsp},
    prelude::*,
};
use crate::kucoin_swap::model::{
    BookTickerRsp, IncomeReq, IncomeRsp, KlineReq, KucoinSymbol, OrderBookRsp, SwapAccountRsp,
};
use base::rest::*;
use std::ops::Deref;
use ureq::Agent;

pub const EXCHANGE: Exchange = Exchange::KucoinSwap;

const API_URL: &str = "https://api-futures.kucoin.com";

mod path {
    pub(crate) const TIMESTAMP: &str = "/api/v1/timestamp";
    pub(crate) const ORDER_BOOK_DEPTH20: &str = "/api/v1/level2/depth20";
    pub(crate) const ORDER_BOOK_DEPTH100: &str = "/api/v1/level2/depth100";
    pub(crate) const TICKERS: &str = "/api/v1/contracts/active";
    pub(crate) const BOOK_TICKER: &str = "/api/v1/ticker";
    pub(crate) const KLINE: &str = "/api/v1/kline/query";
    pub(crate) const ACCOUNTS: &str = "/api/v1/accounts";
    pub(crate) const ACCOUNT: &str = "/api/v1/account-overview-all";
    pub(crate) const INCOME: &str = "/api/v1/transaction-history";
}

#[allow(dead_code)]
#[derive(Clone)]
pub struct KucoinRest {
    pub(crate) base_url: Url,
    pub(crate) client: Agent,
    pub(crate) config: ExConfig,
}

#[allow(dead_code)]
impl KucoinRest {
    pub(crate) fn req<T: serde::de::DeserializeOwned>(
        &self,
        RestReq {
            method,
            path,
            body,
            query_string,
            required_auth,
        }: RestReq<'_>,
    ) -> Result<T, Error> {
        let mut url = self.base_url.join(path)?;
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let mut req = self.client.request_url(method, &url);
        if required_auth {
            let time = common::time_ms().to_string();
            let sign = rest_gen_sign(
                method,
                "",
                path,
                query_string,
                &body,
                &time,
                self.config.secret.as_bytes(),
            );
            req = req.set("KC-API-SIGN", &sign);
            req = req.set("KC-API-TIMESTAMP", &time);
            req = req.set("KC-API-KEY", &self.config.key);
            req = req.set("KC-API-PASSPHRASE", &self.config.passphrase);
            req = req.set("KC-API-KEY-VERSION", "2");
        }
        let rsp = send_req_get_resp(req, &body)?;
        if rsp.code != 200000 {
            return Err(Error::new(&format!("{method} {path} {rsp:?}",)));
        }
        let json = rsp.data.get();
        sonic_rs::from_str::<T>(json)
            .map_err(|err| Error::new(&format!("{method} {path} {query_string} {json} {err}")))
    }

    #[allow(dead_code)]
    pub(crate) fn get_signed<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_string: &str,
    ) -> Result<T, Error> {
        self.req(RestReq {
            path,
            query_string,
            ..Default::default()
        })
    }

    pub(crate) fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_string: &str,
    ) -> Result<T, Error> {
        self.req(RestReq {
            path,
            query_string,
            required_auth: false,
            ..Default::default()
        })
    }

    pub(crate) fn post<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: String,
    ) -> Result<T, Error> {
        self.req(RestReq {
            method: "POST",
            path,
            body,
            ..Default::default()
        })
    }

    pub(crate) fn delete<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query_string: &str,
    ) -> Result<T, Error> {
        self.req(RestReq {
            method: "DELETE",
            path,
            query_string,
            ..Default::default()
        })
    }

    pub(crate) fn account(
        &self,
        typ: &str,
        symbol: Option<Symbol>,
    ) -> Result<Vec<AccountRsp>, Error> {
        let req = AccountReq::new(typ, symbol);
        let rsp =
            self.get_signed::<Vec<AccountRsp>>(ACCOUNTS, &serde_urlencoded::to_string(req)?)?;
        Ok(rsp)
    }
}

#[derive(Clone)]
pub struct KucoinSwapRest(pub KucoinRest);

impl Deref for KucoinSwapRest {
    type Target = KucoinRest;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl KucoinSwapRest {
    fn base_url(_config: &ExConfig) -> url::Url {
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

impl ExchangeBase for KucoinSwapRest {}

impl KucoinSwapRest {
    pub fn tickers(&self) -> Result<Vec<TickerRsp>, Error> {
        let rsp = self.get::<Vec<TickerRsp>>(TICKERS, "")?;
        Ok(rsp)
    }

    fn ticker_by_symbol(&self, symbol: Symbol) -> Result<TickerRsp, Error> {
        let rsp =
            self.get::<TickerRsp>(&format!("/api/v1/contracts/{}", KucoinSymbol(symbol)), "")?;
        Ok(rsp)
    }

    fn incomes(&self, req: &str) -> Result<IncomeRsp, Error> {
        self.get_signed::<IncomeRsp>(INCOME, req)
    }
}

impl MarketBase for KucoinSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        self.get(TIMESTAMP, "")
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        let tickers = self.tickers()?;
        Ok(tickers.into_iter().map(|t| t.into()).collect())
    }

    /// 获取市场行情自定义交易对
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        let rsp = self.ticker_by_symbol(symbol)?;
        Ok(rsp.into())
    }

    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        unimplemented!("only support get_book_ticker_by_symbol")
    }

    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        let req = format!("symbol={}", KucoinSymbol(symbol));
        let rsp = self.get::<BookTickerRsp>(BOOK_TICKER, &req)?;
        Ok(rsp.into())
    }

    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        let path = match depth {
            20 => ORDER_BOOK_DEPTH20,
            100 => ORDER_BOOK_DEPTH100,
            _ => return Err(Error::new("invalid depth, only support 20 or 100")),
        };
        let query_string = format!("symbol={}", KucoinSymbol(symbol));
        let rsp = self.get::<OrderBookRsp>(path, &query_string)?;
        Ok(rsp.into())
    }

    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        let req = KlineReq::new(symbol, 1, Some(begin_ms), Some(end_ms));
        let req = serde_urlencoded::to_string(req)?;
        let rsp =
            self.get::<Vec<(u64, Decimal, Decimal, Decimal, Decimal, Decimal)>>(KLINE, &req)?;
        Ok(rsp
            .into_iter()
            .map(|(t, o, h, l, c, v)| Kline {
                start_ms: t,
                end_ms: t + 60 * 1_000,
                high: h,
                low: l,
                open: o,
                close: c,
                volume: v,
                turnover: Decimal::ZERO,
                trades: None,
                buyer_taker_volume: None,
                buyer_taker_turnover: None,
                is_finish: None,
            })
            .collect())
    }

    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        let tickers = self.tickers()?;
        Ok(tickers.into_iter().map(Into::into).collect())
    }

    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        let rsp = self.ticker_by_symbol(symbol)?;
        Ok(rsp.into())
    }

    /// 资金费率周期不支持批量查询，请使用get_funding_by_symbol
    /// 其他数据支持批量查询
    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        let tickers = self.tickers()?;
        Ok(tickers.into_iter().map(Into::into).collect())
    }

    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        let path = format!("/api/v1/funding-rate/{}/current", KucoinSymbol(symbol));
        let rsp = self.get::<FundingRateRsp>(&path, "")?;
        Ok(rsp.into())
    }

    /// 最大持仓量/最大借币量
    fn max_position_amount(
        &self,
        _leverage: u8,
    ) -> Result<rustc_hash::FxHashMap<Symbol, MaxPosition>, Error> {
        unimplemented!("not support {:?}", self.exchange())
    }

    /// 最大持仓量/最大借币量
    fn max_position_amount_by_symbol(
        &self,
        _symbol: Symbol,
        _leverage: u8,
    ) -> Result<MaxPosition, Error> {
        unimplemented!("not support {:?}", self.exchange())
    }

    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        let ticker = self.ticker_by_symbol(symbol)?;
        Ok(ticker.multiplier)
    }
}

impl AccountBase for KucoinSwapRest {
    /// 获取账户余额
    fn get_account(&self) -> Result<Account, Error> {
        let rsp = self.get_signed::<SwapAccountRsp>(ACCOUNT, "")?;
        Ok(rsp.into())
    }

    /// 查询账户流水/余额变动
    fn get_incomes(
        &self,
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Vec<Income>, Error> {
        let req = IncomeReq::new(begin_ms, end_ms, symbol, income_type);
        let req = serde_urlencoded::to_string(req)?;
        let mut incomes = vec![];
        let mut rsp = self.incomes(&req)?;
        incomes.extend(rsp.data_list.into_iter().map(Into::into));
        while rsp.has_more {
            rsp = self.incomes(&req)?;
            incomes.extend(rsp.data_list.into_iter().map(Into::into));
        }
        Ok(incomes)
    }

    // /// return maxNotionalValue 返回当前杠杆倍数下允许的最大名义价值
    // fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
    //     unimplemented!()
    // }

    // /// 是否双向持仓
    // fn is_dual_side(&self) -> Result<bool, Error> {
    //     unimplemented!()
    // }
    // /// 设置双向持仓
    // fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
    //     unimplemented!()
    // }
    // /// 获取持仓信息(包含全仓/逐仓信息)
    // fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
    //     unimplemented!()
    // }
    // /// 获取所有持仓
    // fn get_positions(&self) -> Result<Vec<Position>, Error> {
    //     unimplemented!()
    // }

    // /// 获取账户maker/taker手续费
    // fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
    //     unimplemented!()
    // }
}

impl OrderBase for KucoinSwapRest {}
