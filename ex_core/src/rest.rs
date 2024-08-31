use crate::model::*;

use common::error::Error;
use log::trace;
use rust_decimal::Decimal;

pub use reqwest::header::{self, HeaderValue, CONTENT_TYPE};
pub use reqwest::Client;
pub use reqwest::Method;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
pub use std::time::Duration;

pub const CONTENT_TYPE_JSON: &str = "application/json";
pub const TIMEOUT: Duration = Duration::from_secs(5);

pub trait ExchangeBase: MarketBase + AccountBase + OrderBase {}

#[allow(unused_variables)]
pub trait MarketBase {
    fn exchange(&self) -> Exchange {
        unimplemented!()
    }

    fn init(&mut self) -> Result<(), Error> {
        Ok(())
    }

    /// 获取服务器时间(ms)
    fn server_time(&self) -> Result<u64, Error> {
        Err(common::err!("not implemented"))
    }

    /* 行情相关 */
    /// 获取市场行情(24小时成交量等)
    fn get_tickers(&self) -> Result<Vec<Ticker>, Error> {
        Err(common::err!("not implemented"))
    }
    /// 获取市场行情自定义交易对
    fn get_ticker_by_symbol(&self, symbol: Symbol) -> Result<Ticker, Error> {
        Err(common::err!("not implemented"))
    }
    fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        Err(common::err!("not implemented"))
    }
    /// 当前最优挂单价格
    fn get_book_ticker_by_symbol(&self, symbol: Symbol) -> Result<BookTicker, Error> {
        Err(common::err!("not implemented"))
    }
    fn get_order_book(&self, symbol: Symbol, depth: u32) -> Result<OrderBook, Error> {
        Err(common::err!("not implemented"))
    }
    fn get_minute_klines_by_symbol(
        &self,
        symbol: Symbol,
        begin_ms: u64,
        end_ms: u64,
    ) -> Result<Vec<Kline>, Error> {
        Err(common::err!("not implemented"))
    }
    /// 查询所有的市场信息ExchangeInfo
    fn get_markets(&self) -> Result<Vec<Market>, Error> {
        Err(common::err!("not implemented"))
    }
    /// 查询所有的市场信息自定义交易对
    fn get_market_by_symbol(&self, symbol: Symbol) -> Result<Market, Error> {
        Err(common::err!("not implemented"))
    }
    fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        Err(common::err!("not implemented"))
    }
    fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        Err(common::err!("not implemented"))
    }
    /// 最大持仓量/最大借币量
    fn max_position_amount(
        &self,
        leverage: u8,
    ) -> Result<rustc_hash::FxHashMap<Symbol, MaxPosition>, Error> {
        Err(common::err!("not implemented"))
    }
    /// 最大持仓量/最大借币量
    fn max_position_amount_by_symbol(
        &self,
        symbol: Symbol,
        leverage: u8,
    ) -> Result<MaxPosition, Error> {
        Ok(self.max_position_amount(10)?.get(&symbol).unwrap().clone())
    }
    /// 全市场杠杠借币日利息
    fn interest_rate(&self) -> Result<Vec<InterestRate>, Error> {
        Err(common::err!("not implemented"))
    }
    /// 查询合约面值/乘数
    fn get_multiplier_by_symbol(&self, symbol: Symbol) -> Result<Decimal, Error> {
        Err(common::err!("not implemented"))
    }
}

#[allow(unused_variables)]
pub trait AccountBase {
    /* 账户与持仓相关 */
    fn get_user_id(&self) -> Result<u64, Error> {
        Err(common::err!("not implemented"))
    }
    /// 获取账户余额
    fn get_account(&self) -> Result<Account, Error> {
        Err(common::err!("not implemented"))
    }
    /// 查询账户流水/余额变动
    fn get_incomes(
        &self,
        begin_ms: u64,
        end_ms: u64,
        symbol: Option<Symbol>,
        income_type: Option<IncomeType>,
    ) -> Result<Vec<Income>, Error> {
        Err(common::err!("not implemented"))
    }
    /// return maxNotionalValue 返回当前杠杆倍数下允许的最大名义价值
    fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        Err(common::err!("not implemented"))
    }
    /// 是否双向持仓
    fn is_dual_side(&self) -> Result<bool, Error> {
        Err(common::err!("not implemented"))
    }
    /// 设置双向持仓
    fn set_dual_side(&self, in_dual_side: bool) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }
    /// 获取持仓信息(包含全仓/逐仓信息)
    fn get_positions_by_symbol(&self, symbol: Symbol) -> Result<Vec<Position>, Error> {
        Err(common::err!("not implemented"))
    }
    /// 获取所有持仓
    fn get_positions(&self) -> Result<Vec<Position>, Error> {
        Err(common::err!("not implemented"))
    }

    /// 获取账户maker/taker手续费
    fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        Err(common::err!("not implemented"))
    }

    /// 主账户资金划转
    fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }

    /// 子母账户资金划转
    fn sub_transfer(&self, transfer: SubTransfer) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }

    /// 提币 返回交易所的提币申请id 后续轮询调用提币记录获取提币状态
    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        Err(common::err!("not implemented"))
    }

    /// 获取充值地址
    fn get_deposit_address(&self, currency: &str, chain: Chain) -> Result<String, Error> {
        Err(common::err!("not implemented"))
    }

    /// 提币记录
    fn withdraw_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        Err(common::err!("not implemented"))
    }

    /// 充币记录
    fn deposit_history(&self) -> Result<Vec<DepositWithdrawRecord>, Error> {
        Err(common::err!("not implemented"))
    }

    fn fetch_sub_transfer_history(
        &self,
        from: Option<String>,
        to: Option<String>,
    ) -> Result<Vec<SubTransferRecord>, Error> {
        Err(common::err!("not implemented"))
    }
}

#[allow(unused_variables)]
pub trait OrderBase {
    /* 订单成交相关 */
    /// 查询订单详情
    fn get_order_by_id(&self, symbol: Symbol, _order_id: OrderId) -> Result<Order, Error> {
        Err(common::err!("not implemented"))
    }

    /// 获取挂单列表
    fn get_open_orders_by_symbol(&self, symbol: Symbol) -> Result<Vec<Order>, Error> {
        Err(common::err!("not implemented"))
    }

    /// 获取挂单列表
    fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        Err(common::err!("not implemented"))
    }

    /// 下单接口
    fn post_order(&self, order: Order, params: Option<PostOrderParams>) -> Result<Order, Error> {
        Err(common::err!("not implemented"))
    }

    /// 下委托订单
    fn post_plan_order(
        &self,
        order: PlanOrder,
        params: Option<PostOrderParams>,
    ) -> Result<PlanOrder, Error> {
        Err(common::err!("not implemented"))
    }

    /// 撤销订单
    fn cancel_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }

    /// 撤销委托订单
    fn cancel_plan_order(&self, symbol: Symbol, order_id: OrderId) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }

    /// 修改订单
    fn amend_order(&self, order: &Order) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }

    /// 是否支持修改订单
    fn support_amend_order(&self) -> bool
    where
        Self: Sized,
    {
        true
    }

    /// 获取用户最近历史成交记录
    fn get_user_trades(
        &self,
        begin_ms: Option<u64>,
        end_ms: Option<u64>,
        symbol: Symbol,
        order_id: Option<OrderId>,
    ) -> Result<Vec<Trade>, Error> {
        Err(common::err!("not implemented"))
    }
    // 批量撤销订单
    // 撤销所有订单
}

#[derive(Debug, Default)]
pub struct OrderBuilder {
    exchange: Exchange,
    symbol: Symbol,
    side: Side,
    price: Decimal,
    amount: Decimal,
    position_side: PosSide,
    reduce_only: bool,
    typ: OrderType,
    time_in_force: TimeInForce,
    custom_order_id: Option<String>,
    entry_price: Decimal,
    user_id: u64,
}

impl OrderBuilder {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn order_type(mut self, typ: OrderType) -> Self {
        self.typ = typ;
        self
    }
    pub fn exchange(mut self, exchange: Exchange) -> Self {
        self.exchange = exchange;
        self
    }
    pub fn symbol(mut self, symbol: Symbol) -> Self {
        self.symbol = symbol;
        self
    }
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }
    pub fn position_side(mut self, position_side: PosSide) -> Self {
        self.position_side = position_side;
        self
    }
    #[cfg(not)]
    pub fn set_pos_side(&mut self, pos_side: PosSide) {
        self.position_side = pos_side;
    }
    pub fn reduce_only(mut self, reduce_only: bool) -> Self {
        self.reduce_only = reduce_only;
        self
    }
    pub fn time_in_force(mut self, time_in_force: TimeInForce) -> Self {
        self.time_in_force = time_in_force;
        self
    }

    pub fn user_id(&mut self, user_id: u64) -> &mut Self {
        self.user_id = user_id;
        self
    }

    pub fn price(&mut self, price: Decimal) -> &mut Self {
        self.price = price;
        self
    }

    pub fn amount(&mut self, amount: Decimal) -> &mut Self {
        self.amount = amount;
        self
    }

    pub fn custom_order_id(&mut self, custom_order_id: String) -> &mut Self {
        self.custom_order_id = Some(custom_order_id);
        self
    }

    pub fn entry_price(&mut self, entry_price: Decimal) -> &mut Self {
        self.entry_price = entry_price;
        self
    }

    pub fn build(&self) -> Order {
        Order {
            exchange: self.exchange,
            symbol: self.symbol.clone(),
            side: self.side,
            price: self.price,
            amount: self.amount,
            position_side: self.position_side,
            reduce_only: self.reduce_only,

            typ: self.typ,
            time_in_force: self.time_in_force,
            custom_order_id: self.custom_order_id.clone(),
            entry_price: self.entry_price,
            user_id: self.user_id,

            ..Default::default()
        }
    }
}

pub struct RestReq<'a> {
    pub method: &'static str,
    pub path: &'a str,
    pub body: String,
    pub query_string: &'a str,
    pub required_auth: bool,
}
impl<'a> Default for RestReq<'a> {
    fn default() -> Self {
        Self {
            method: "GET",
            path: "",
            body: "".to_string(),
            query_string: "",
            required_auth: true,
        }
    }
}

#[derive(serde::Deserialize)]
pub struct Resp {
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    pub code: i32,
    /// coinex use message
    #[serde(alias = "message")]
    #[serde(default)]
    pub msg: String,
    #[serde(default)]
    pub data: RawValue,
}
impl Resp {
    pub const SUCCESS: i32 = 0;
}
impl std::fmt::Debug for Resp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {} {:?}", self.code, self.msg, self.data)
    }
}

#[inline]
pub fn send_req(req: ureq::Request, body: &str) -> Result<(StatusCode, ureq::Response), Error> {
    match if body.is_empty() {
        req.call()
    } else {
        req.send_bytes(body.as_bytes())
    } {
        Ok(resp) => Ok((StatusCode::OK, resp)),
        Err(ureq::Error::Status(status, resp)) => Ok((StatusCode::from_u16(status)?, resp)),
        Err(ureq::Error::Transport(err)) => Err(Error::new(&format!("transport error: {err}",))),
    }
}

#[inline]
pub fn req_get_resp<R: serde::de::DeserializeOwned>(
    req: ureq::Request,
    body: &str,
) -> Result<R, Error> {
    let (status, resp) = send_req(req, body)?;
    if !status.is_success() {
        let url = resp.get_url().to_string();
        let body = body_str(resp)?;
        return Err(Error::new(&format!("{url} {status} {body}")));
    }
    let body = body_str(resp)?;
    sonic_rs::from_str::<R>(&body).map_err(|err| {
        Error::new(&format!(
            "parse response error: {err}, body: {body}",
            err = err,
            body = body
        ))
    })
}

#[inline]
pub fn send_req_get_resp(req: ureq::Request, body: &str) -> Result<Resp, Error> {
    req_get_resp::<Resp>(req, body)
    // if resp.code != success_code {
    //     return Err(Error::new(&format!("{body} {r_body}")));
    // }
}

/// ureq into_string 默认的buffer容量是零太小了，会频繁倍增扩容
#[inline]
pub fn body_str(rsp: ureq::Response) -> Result<String, std::io::Error> {
    // 按照 binance fapi/v2/account 的返回值的两倍向上取整设定一个默认buffer大小
    let mut buf: Vec<u8> = Vec::with_capacity(8192);
    rsp.into_reader().read_to_end(&mut buf)?;
    Ok(unsafe { String::from_utf8_unchecked(buf) })
}

#[allow(async_fn_in_trait, unused_variables, clippy::unused_async)]
pub trait AsyncRest {
    fn exchange(&self) -> Exchange;
    /* public api */
    async fn server_time(&self) -> Result<u64, Error>;
    async fn get_markets(&self) -> Result<Vec<Market>, Error> {
        Err(common::err!("not implemented"))
    }
    async fn get_book_tickers(&self) -> Result<Vec<BookTicker>, Error> {
        Err(common::err!("not implemented"))
    }
    async fn get_fundings(&self) -> Result<Vec<Funding>, Error>;
    async fn get_funding_by_symbol(&self, symbol: Symbol) -> Result<Funding, Error> {
        Err(common::err!("not implemented"))
    }
    /* private api */
    async fn get_user_id(&self) -> Result<u64, Error>;
    async fn get_account(&self) -> Result<Account, Error>;
    async fn get_positions(&self) -> Result<Vec<Position>, Error>;
    async fn get_commission_rate_by_symbol(&self, symbol: Symbol) -> Result<CommissionRate, Error> {
        Err(common::err!("not implemented"))
    }
    async fn get_open_orders(&self) -> Result<Vec<Order>, Error> {
        Err(common::err!("not implemented"))
    }
    async fn is_dual_side(&self) -> Result<bool, Error> {
        Err(common::err!("not implemented"))
    }
    async fn post_order(
        &self,
        order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error>;

    async fn force_close_position(
        &self,
        position: &Position,
        params: Option<PostOrderParams>,
    ) -> Result<Option<Order>, Error> {
        let order = Order {
            exchange: position.exchange,
            symbol: position.symbol.clone(),
            typ: OrderType::Market,
            time_in_force: TimeInForce::IOC,
            amount: position.position_amt.abs(),
            position_side: position.position_side,
            side: position.position_side.get_close_side(),
            reduce_only: true,
            ..Default::default()
        };

        self.post_order(order, params).await.map(Some)
    }

    async fn post_plan_order(
        &self,
        order: PlanOrder,
        _params: Option<PostOrderParams>,
    ) -> Result<PlanOrder, Error> {
        Err(common::err!("not implemented"))
    }
    async fn set_position_tpsl(&self, symbol: Symbol, arg: TpslArg) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }
    async fn get_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<Order, Error> {
        Err(common::err!("not implemented"))
    }
    async fn cancel_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }
    async fn cancel_plan_order(&self, symbol: Symbol, order_id: OrderId<'_>) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }
    async fn cancel_all_orders(&self, symbol: Symbol) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }
    async fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        Err(common::err!("not implemented"))
    }
    async fn set_leverage(&self, symbol: Symbol, leverage: u8) -> Result<Decimal, Error> {
        Err(common::err!("not implemented"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TpslArg {
    Tp(TriggerPrice),
    Sl(TriggerPrice),
}

fn get_next_local_addr() -> Option<std::net::Ipv4Addr> {
    if crate::LOCAL_ADDRS.is_empty() {
        return None;
    }

    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let idx = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % crate::LOCAL_ADDRS.len();
    Some(crate::LOCAL_ADDRS[idx])
}

pub fn new_async_rest_client(
    default_header: Option<reqwest::header::HeaderMap>,
    proxy: Option<&str>,
) -> reqwest::Client {
    common::init_rustls();
    // use_rustls_tls 让 reqwest 强制使用 rustls 版的 http2 兼容性更好 reqwest/issues/1586
    let mut builder = reqwest::ClientBuilder::new()
        .timeout(common::agent::TIMEOUT)
        .use_rustls_tls();
    // if http2_only {
    //     builder = builder.http2_prior_knowledge();
    // }
    if let Some(header) = default_header {
        builder = builder.default_headers(header);
    }
    if let Some(proxy) = proxy {
        log::info!("reqwest using proxy {proxy}");
        let proxy = reqwest::Proxy::all(proxy).unwrap();
        builder = builder.proxy(proxy);
    } else {
        for env in ["http_proxy", "all_proxy"] {
            if let Ok(proxy) = std::env::var(env) {
                log::info!("reqwest using proxy {proxy}");
                let proxy = reqwest::Proxy::all(proxy).unwrap();
                builder = builder.proxy(proxy);
                break;
            }
        }
    }

    if let Some(local_addr) = get_next_local_addr() {
        trace!("bind reqwest to local addr: {local_addr}");
        builder = builder.local_address(std::net::IpAddr::from(local_addr));
    }

    // builder.dns_resolver(dns_cache);
    builder.build().unwrap()
}

#[derive(Clone, Debug)]
pub struct PostOrderParams {
    pub forbid_cookie: bool,
    pub is_dual_side: bool,
    pub leverage: u8,

    pub take_profit: Option<CloseTrigger>,
    pub stop_loss: Option<CloseTrigger>,
}

impl Default for PostOrderParams {
    fn default() -> Self {
        Self {
            forbid_cookie: false,
            is_dual_side: false,
            leverage: 1,
            take_profit: None,
            stop_loss: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum TriggerPrice {
    /// 标记价格触发
    MarkPrice(Decimal),
    /// 最新成交价触发
    ContractPrice(Decimal),
}

impl TriggerPrice {
    pub fn price(&self) -> Decimal {
        match self {
            TriggerPrice::MarkPrice(p) => *p,
            TriggerPrice::ContractPrice(p) => *p,
        }
    }
}

impl Default for TriggerPrice {
    fn default() -> Self {
        TriggerPrice::ContractPrice(Decimal::ZERO)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum TriggerAction {
    /// 限价平仓
    Limit(Decimal),
    /// 市价平仓
    #[default]
    Market,
}

#[derive(Clone, Debug)]
pub struct CloseTrigger {
    pub trigger_price: TriggerPrice,
    pub trigger_action: TriggerAction,
}

/// used in okx,bitget,kucoin,dydx ...
/// query_string需按key字母序升序
#[inline]
pub fn rest_gen_sign(
    method: &str,
    path_prefix: &'static str,
    path: &str,
    query_string: &str,
    body: &str,
    time: &str,
    secret: &[u8],
) -> String {
    use hmac::Mac;
    let s = if query_string.is_empty() {
        format!("{time}{method}{path_prefix}{path}{body}")
    } else {
        format!("{time}{method}{path_prefix}{path}?{query_string}{body}")
    };
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(secret).unwrap();
    mac.update(s.as_bytes());
    let digest = mac.finalize().into_bytes();
    base64::Engine::encode(&base64::prelude::BASE64_STANDARD, digest)
}

#[cfg(not)]
mod tests {
    // 需要先设置相应环境变量
    // 注意：ubuntu系统需要手动配置路由表，推荐使用amazon linux系统，无需手动配置系统
    use super::*;
    #[tokio::test]
    async fn test_rest_auto_addr() {
        for _ in 0..3 {
            let client = new_async_rest_client(None);
            let resp = client.get("https://api.ipify.org").send().await;
            assert!(resp.is_ok());
            let ip = resp.unwrap().text().await.unwrap();
            assert!(!ip.is_empty());
            println!("Public IP address: {}", ip);
        }
    }
}
