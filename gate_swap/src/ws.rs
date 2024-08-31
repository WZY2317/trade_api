use super::GateSwapRest;
use crate::{prelude::*, rest::OrderRsp};
use base::ws::Callbacks;
use base::ws::*;
use common::serde_aux::de_from_str;
use hmac::{Hmac, Mac};
use log::error;
use rustc_hash::FxHashMap;
use sha2::Sha512;
use sonic_rs::from_str;
use std::fmt::Debug;
use ws_tool::{frame::OpCode, http::Uri};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Channel {
    /// Pong frame
    #[serde(rename = "")]
    Empty,
    #[serde(rename = "futures.ping")]
    Ping,
    #[serde(rename = "futures.pong")]
    Pong,

    /// public
    #[serde(rename = "futures.book_ticker")]
    BookTicker,
    #[serde(rename = "futures.order_book")]
    OrderBook,
    #[serde(rename = "futures.order_book_update")]
    OrderBookUpdate,
    #[serde(rename = "futures.trades")]
    Trades,
    #[serde(rename = "futures.tickers")]
    Tickers,
    #[serde(rename = "futures.candlesticks")]
    Candlesticks,

    /// private
    #[serde(rename = "futures.balances")]
    Balance,
    #[serde(rename = "futures.orders")]
    Orders,
    #[serde(rename = "futures.usertrades")]
    UserTrades,
    #[serde(rename = "futures.positions")]
    Position,

    /// api
    #[serde(rename = "futures.login")]
    Login,
    #[serde(rename = "futures.order_place")]
    PlaceOrder,
}
impl Channel {
    fn is_public(self) -> bool {
        matches!(
            self,
            Self::BookTicker
                | Self::OrderBook
                | Self::OrderBookUpdate
                | Self::Trades
                | Self::Tickers
                | Self::Candlesticks
        )
    }
}
impl std::fmt::Display for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&serde_plain::to_string(self).unwrap(), f)
    }
}

#[derive(Serialize)]
pub struct WsReq<T: Serialize> {
    time: u64,
    pub channel: Channel,
    event: &'static str,
    payload: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    auth: Option<WsReqAuth>,
}

#[cfg(not)]
#[derive(Serialize, Debug)]
#[serde(untagged)]
pub enum WsPayload<'a> {
    Subscribe(&'a Vec<String>),
    Api(WsApiPayload<'a>),
}

#[derive(Serialize, Debug)]
pub struct WsApiPayload<'a, T> {
    // header: HashMap<String, String>,
    api_key: &'a str,
    timestamp: String,
    signature: String,
    req_id: String,
    // RequestParam json.RawMessage `json:"req_param,omitempty"`
    #[serde(skip_serializing_if = "Option::is_none")]
    req_param: Option<T>,
}

fn new_ws_api_req<T: Serialize>(
    channel: Channel,
    param: Option<T>,
    req_id: &str,
    key: &str,
    secret: &str,
) -> String {
    let time_int = common::time();
    let time = time_int.to_string();
    let param_str = if let Some(param) = param.as_ref() {
        sonic_rs::to_string(&param).unwrap()
    } else {
        "".to_string()
    };
    let signature_string = format!("api\n{channel}\n{param_str}\n{time}");
    let mut mac = Hmac::<Sha512>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(signature_string.as_bytes());
    let digest = mac.finalize().into_bytes();
    let hexdigest = format!("{digest:02x}");
    let payload = WsApiPayload {
        api_key: key,
        timestamp: time,
        signature: hexdigest,
        req_id: req_id.to_string(),
        req_param: param,
    };
    let req = WsReq {
        time: time_int,
        channel,
        event: "api",
        payload: &payload,
        auth: None,
    };
    sonic_rs::to_string(&req).unwrap()
}

/// event: subscribe or unsubscribe
pub(crate) fn new_ws_subscribe_req<T: Serialize>(
    channel: Channel,
    event: &'static str,
    payload: T,
    time: u64,
    key: &str,
    secret: &str,
) -> WsReq<T> {
    // ws 下单用的另一种鉴权方法
    if channel.is_public() {
        return WsReq {
            time,
            channel,
            event,
            payload,
            auth: None,
        };
    }

    let s = format!("channel={channel}&event={event}&time={time}");

    let mut mac = Hmac::<Sha512>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(s.as_bytes());
    let digest = mac.finalize().into_bytes();
    let sign = format!("{digest:02x}");

    let auth = WsReqAuth {
        method: "api_key",
        key: key.to_string(),
        sign,
    };

    WsReq {
        time,
        channel,
        event,
        payload,
        auth: Some(auth),
    }
}

#[derive(Serialize)]
struct WsReqAuth {
    /// api_key
    method: &'static str,
    #[serde(rename = "KEY")]
    key: String,
    #[serde(rename = "SIGN")]
    sign: String,
}

#[derive(Deserialize, Debug)]
pub struct GateEvent {
    pub channel: Channel,
    pub event: String,
    // #[serde(borrow)]
    pub result: RawValue,
    // time_ms: u64
}

#[derive(Deserialize, Debug)]
pub struct WsApiRsp {
    pub request_id: String,
    #[serde(default)]
    pub ack: bool,
    pub header: WsApiRspHeader,
    pub data: RawValue,
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]

pub struct WsApiRspHeader {
    /// ms
    #[serde(deserialize_with = "de_from_str")]
    response_time: u64,
    #[serde(deserialize_with = "de_from_str")]
    status: u16,
    channel: Channel,
    event: String,
}

#[derive(Deserialize)]
pub struct WsApiRspData<T> {
    pub result: T,
}

pub struct GateSwapWs {
    /// Vec<Channel, Payload>
    subscribes: Vec<(Channel, Vec<String>)>,
    callbacks: Callbacks,
    rest: GateSwapRest,
    url: ws_tool::http::Uri,

    /// orders cache
    order_cache: FxHashMap<u64, GateOrder>,

    // TODO order_book support subscribe multi symbol
    order_book_snapshot: OrderBook,
    order_book_snapshot_id: u64,
    snapshot_first_update_flag: bool,

    user_id: String,
}

fn symbols_cvt(symbols: Vec<Symbol>) -> Vec<String> {
    symbols
        .into_iter()
        .map(|x| GateSymbol::from(x).to_string())
        .collect()
}

impl ExchangeWsBase for GateSwapWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        let symbols = symbols_cvt(symbols);
        self.subscribes.push((Channel::BookTicker, symbols));
        self.callbacks.on_book_ticker = Some(callback);
    }

    fn subscribe_mark_price(&mut self, symbols: Vec<Symbol>, callback: OnMarkPrice) {
        let symbols = symbols_cvt(symbols);
        self.subscribes.push((Channel::Tickers, symbols));
        self.callbacks.on_mark_price = Some(callback);
    }

    fn subscribe_funding(&mut self, symbols: Vec<Symbol>, callback: OnFunding) {
        let symbols = symbols_cvt(symbols);
        self.subscribes.push((Channel::Tickers, symbols));
        self.callbacks.on_funding = Some(callback);
    }

    fn subscribe_trades(&mut self, symbols: Vec<Symbol>, callback: OnTrades) {
        let symbols = symbols_cvt(symbols);
        self.subscribes.push((Channel::Trades, symbols));
        self.callbacks.on_trade = Some(callback);
    }

    fn subscribe_position(&mut self, symbols: Vec<Symbol>, callback: OnPosition) {
        let symbols = symbols_cvt(symbols);
        for symbol in symbols {
            self.subscribes
                .push((Channel::Position, vec![self.user_id.clone(), symbol]));
        }
        self.callbacks.on_position = Some(callback);
    }

    fn subscribe_execution(&mut self, symbols: Vec<Symbol>, callback: OnExecution) {
        let symbols = symbols_cvt(symbols);
        for symbol in symbols {
            self.subscribes
                .push((Channel::Orders, vec![self.user_id.clone(), symbol]));
        }
        self.callbacks.on_execution = Some(callback);
    }

    fn subscribe_order(&mut self, symbols: Vec<Symbol>, callback: OnOrder) {
        let symbols = symbols_cvt(symbols);
        for symbol in symbols {
            self.subscribes
                .push((Channel::Orders, vec![self.user_id.clone(), symbol]));
        }
        self.callbacks.on_order = Some(callback);
    }

    fn subscribe_account(&mut self, callback: OnAccount) {
        self.subscribes
            .push((Channel::Balance, vec![self.user_id.clone()]));
        self.callbacks.on_account = Some(callback);
    }

    fn subscribe_connection_change(&mut self, callback: OnConnectionChange) {
        self.callbacks.on_connection_change = Some(callback);
    }

    fn run(&mut self, callback: OnConnectReady) {
        loop {
            if let Err(err) = self.start_ws_connection(&callback) {
                log::error!("error occurred on websocket connection: {err}");
            } else {
                log::info!("websocket connection closed");
            }
            if let Some(callback) = &mut self.callbacks.on_connection_change {
                callback(ex_core::WebsocketEvent::Disconnected(EXCHANGE));
            }
            std::thread::sleep(base::WS_RECONNECT_INTERVAL);
        }
    }
}

impl GateSwapWs {
    pub fn ws_conn(self) -> GateWsApiConn {
        let mut ws = base::ws_connect(&self.url).unwrap();
        let payload = new_ws_api_req::<()>(
            Channel::Login,
            None,
            &common::time().to_string(),
            &self.rest.key,
            &self.rest.secret,
        );
        ws.send(OpCode::Text, payload.as_bytes()).unwrap();
        let rsp = ws.receive().unwrap();
        let login_rsp = sonic_rs::from_slice::<WsApiRsp>(rsp.1).unwrap();
        log::debug!("{login_rsp:?}");
        GateWsApiConn {
            ws,
            key: self.rest.key,
            secret: self.rest.secret,
        }
    }
}

pub struct GateWsApiConn {
    ws: WsSyncStream,
    key: String,
    secret: String,
}

impl GateWsApiConn {
    pub fn post_order(&mut self, mut order: Order) -> Order {
        // FIXME is_dual_side
        let gate_order = GateOrderReq::new(&order, true).unwrap();
        let payload = new_ws_api_req(
            Channel::PlaceOrder,
            Some(gate_order),
            order
                .custom_order_id
                .as_ref()
                .unwrap_or(&common::time_ms().to_string()),
            &self.key,
            &self.secret,
        );
        self.ws.send(OpCode::Text, payload.as_bytes()).unwrap();

        // 目前仅在下单请求中有回声响应
        let ack_rsp = sonic_rs::from_slice::<WsApiRsp>(self.ws.receive().unwrap().1).unwrap();
        if ack_rsp.header.status != 200 {
            log::error!("{:?}", ack_rsp);
        }
        log::debug!("{ack_rsp:?}");

        let rsp = sonic_rs::from_slice::<WsApiRsp>(self.ws.receive().unwrap().1).unwrap();
        let rsp_data = sonic_rs::from_str::<WsApiRspData<OrderRsp>>(rsp.data.get()).unwrap();
        order.order_id = rsp_data.result.id.to_string();

        // log::info!("|ws下单请求前|{}|", fmt_time(start));
        // log::info!("|ack 中 response_time|{}|", fmt_time(ack_rsp.header.response_time));
        // log::info!("|ack 收到后本地时间 |{}|", fmt_time(now_ack));
        // log::info!("|响应 中 response_time|{}|", fmt_time(rsp.header.response_time));
        // log::info!("|响应收到后本地时间|{}|", fmt_time(end));
        order
    }
}

fn subscribe<T: Serialize>(ws: &mut WsSyncStream, req: WsReq<T>) -> Result<(), Error> {
    let channel = req.channel;
    let req_json = sonic_rs::to_vec(&req).unwrap();
    ws.send(OpCode::Text, &req_json)?;

    loop {
        let (header, msg) = ws.receive()?;
        if header.code != OpCode::Text {
            continue;
        }
        let rsp = sonic_rs::from_slice::<GateEvent>(msg).unwrap();
        if rsp.event != req.event {
            continue;
        }
        let content = rsp.result.get();
        if rsp.channel == channel {
            if content == r#"{"status":"success"}"# {
                log::debug!("gate ws subscribe {channel}");
                return Ok(());
            } else if content == "null" {
                return Err(Error::new(&format!(
                    "gate ws subscribe {channel} fail: {} req={}",
                    std::str::from_utf8(msg).unwrap(),
                    std::str::from_utf8(&req_json).unwrap()
                )));
            }
        }
    }
}

impl GateSwapWs {
    pub fn new(config: ExConfig) -> Self {
        let rest = GateSwapRest::new(EXCHANGE, config.clone());

        let user_id = if config.key.is_empty() {
            "".to_string()
        } else {
            rest.usdt_account().unwrap().user.to_string()
        };
        Self {
            subscribes: Vec::new(),
            callbacks: Callbacks::default(),
            rest,
            url: gate_ws_uri(config.is_testnet, config.is_colo),
            order_cache: FxHashMap::default(),
            order_book_snapshot: OrderBook::default(),
            order_book_snapshot_id: 0,
            snapshot_first_update_flag: false,
            user_id,
        }
    }
    fn start_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        let mut ws = base::ws_connect(&self.url)?;

        let timestamp = time();
        for (channel, payload) in &self.subscribes {
            let req = new_ws_subscribe_req(
                *channel,
                "subscribe",
                &payload,
                timestamp,
                &self.rest.key,
                &self.rest.secret,
            );
            subscribe(&mut ws, req)?;
        }

        (callback)(EXCHANGE);
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(EXCHANGE));
        }

        loop {
            let msg = match ws.receive() {
                Ok((header, msg)) => match header.code {
                    OpCode::Text => msg,
                    OpCode::Ping => {
                        ws.send(OpCode::Pong, &[])?;
                        continue;
                    }
                    OpCode::Close => {
                        log::warn!("ws server close connection");
                        ws.send(OpCode::Close, &[])?;
                        break;
                    }
                    _ => {
                        continue;
                    }
                },
                Err(ws_tool::errors::WsError::IOError(ref err)) => {
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        ws.send(OpCode::Ping, &[])?;
                        continue;
                    }
                    return Err(Error::new(&err.to_string()));
                }
                Err(err) => {
                    return Err(Error::new(&err.to_string()));
                }
            };

            let evt = sonic_rs::from_slice::<GateEvent>(msg)?;
            self.msg_handler(evt)?;
        }
        Ok(())
    }
    pub fn msg_handler(&mut self, msg: GateEvent) -> Result<(), Error> {
        let json = msg.result.get();
        // log::info!("{:?} {json}", msg.channel);
        match msg.channel {
            Channel::BookTicker => {
                let book_ticker = BookTicker::from(from_str::<GateBookTiker>(json)?);
                (self.callbacks.on_book_ticker.as_mut().unwrap())(book_ticker);
            }
            Channel::Tickers => {
                let tickers = from_str::<Vec<GateTicker>>(json)?;
                for ticker in tickers {
                    if let Some(cb) = self.callbacks.on_funding.as_mut() {
                        cb((&ticker).into());
                    }
                    if let Some(cb) = self.callbacks.on_mark_price.as_mut() {
                        cb(MarkPrice::from(ticker));
                    }
                }
            }
            Channel::OrderBookUpdate => {
                let update = from_str::<OrderBookUpdate>(json)?;
                if self.order_book_snapshot_id == 0 {
                    let order_book_snapshot = self
                        .rest
                        .order_book(update.symbol.clone().into(), Some(20))?;
                    self.order_book_snapshot_id = order_book_snapshot.id;
                    self.order_book_snapshot = order_book_snapshot.convert(update.symbol.clone());
                }
                // first_id <= baseId+1 和 last_id >= baseId+1
                // snapshot_id must in range [first_id-1, last_id)
                let base_id = self.order_book_snapshot_id;
                if !self.snapshot_first_update_flag
                    && base_id + 1 >= update.first_id
                    && update.last_id > base_id
                {
                    self.snapshot_first_update_flag = true;
                    log::debug!(
                        "{base_id} in range [{},{}), begin to update snapshot",
                        update.first_id,
                        update.last_id
                    );
                }
                if self.snapshot_first_update_flag {
                    let mul = update.symbol.multiplier();
                    self.order_book_snapshot.update(
                        update.a.into_iter().map(|x| x.convert(mul)).collect(),
                        update.b.into_iter().map(|x| x.convert(mul)).collect(),
                    );
                }
            }
            Channel::Trades => {
                let trades = from_str::<Vec<TradeWs>>(json)?;
                if let Some(cb) = self.callbacks.on_trade.as_mut() {
                    for trade in trades {
                        cb(trade.into());
                    }
                }
            }
            Channel::Position => {
                if let Some(cb) = self.callbacks.on_position.as_mut() {
                    let pos_list = from_str::<Vec<GatePosition>>(json)?;
                    for position in pos_list {
                        cb(position.into());
                    }
                }
            }
            Channel::Balance => {
                if let Some(cb) = self.callbacks.on_account.as_mut() {
                    for income in from_str::<Vec<GateIncome>>(json)? {
                        #[cfg(not)]
                        if income.contract.is_none() {
                            if let Some((l, _r)) = income.text.split_once(':') {
                                income.contract = Some(serde_plain::from_str(l).expect(l));
                            } else if matches!(income.r#type, GateIncomeType::Fund) {
                                income.contract =
                                    Some(serde_plain::from_str(&income.text).expect(&income.text));
                            }
                        }
                        cb(BalanceWs {
                            total: income.balance,
                            available: None,
                        });
                    }
                }
            }
            Channel::UserTrades =>
            {
                #[cfg(not)]
                for trade in trades {
                    let ord_cache = self.orders.entry(trade.order_id).or_default();
                    let size = trade.size;
                    let execution =
                        trade.execution(ord_cache.pushed_filled_size, self.rest.in_dual_mode);
                    cb(execution);
                    ord_cache.pushed_filled_size += size;
                    if let Some(order) = ord_cache.orders_update_before_usertrades.take() {
                        if ord_cache.pushed_filled_size == order.filled_size()
                            && order.finish_as != FinishAs::Filled
                        {
                            cb(order.execution(Decimal::ZERO, 0, self.rest.in_dual_mode));
                        }
                    }
                }
            }
            Channel::Orders => {
                for order in from_str::<Vec<GateOrder>>(json)? {
                    for e in order_update_handler(order.clone(), &mut self.order_cache) {
                        if let Some(cb) = self.callbacks.on_order.as_mut() {
                            let mut order: Order = order.clone().order();
                            order.last_price = e.last_price;
                            order.last_amount = e.last_amount;
                            cb(order);
                        }
                        if let Some(cb) = self.callbacks.on_execution.as_mut() {
                            cb(e);
                        }
                    }
                }
            }
            Channel::Empty | Channel::Pong => {}
            _ => {
                log::warn!("unsupported channel event {msg:?}");
            }
        }
        Ok(())
    }
}

impl Default for GateSwapWs {
    fn default() -> Self {
        Self::new(ExConfig::default())
    }
}

/// market/ioc 市价单不会收到订单new推送(因为会直接成交)
fn order_update_handler(order: GateOrder, cache: &mut FxHashMap<u64, GateOrder>) -> Vec<Execution> {
    let order_id = order.id;
    let mut order_in_cache = true;
    let ord_cache = cache.entry(order_id).or_insert_with(|| {
        order_in_cache = false;
        order.clone()
    });
    let trade_size = if order_in_cache {
        order.filled_size() - ord_cache.filled_size()
    } else {
        order.size - order.left
    };
    let trade_price = if trade_size == 0 {
        Decimal::ZERO
    } else if order_in_cache {
        let prev_turnover = ord_cache.fill_price * Decimal::from(ord_cache.filled_size().abs());
        let curr_turnover = order.fill_price * Decimal::from(order.filled_size().abs());
        (curr_turnover - prev_turnover) / Decimal::from(trade_size.abs())
    } else {
        order.fill_price
    };

    let status = order.status.clone();
    if status == OrderStatus::Finished {
        cache.remove(&order_id);
    } else {
        // 更新缓存
        *ord_cache = order.clone();
    }
    order.executions(trade_price, trade_size)
}

#[inline]
fn gate_ws_uri(is_testnet: bool, is_colo: bool) -> Uri {
    if is_testnet {
        "wss://fx-ws-testnet.gateio.ws/v4/ws/usdt"
    } else if is_colo {
        "wss://fxws-private.gateapi.io/v4/ws/usdt"
    } else {
        "wss://fx-ws.gateio.ws/v4/ws/usdt"
    }
    .parse()
    .unwrap()
}

pub struct GateAsyncWs {
    sub: Subscribe,

    key: String,
    secret: String,
    is_testnet: bool,
    is_colo: bool,

    user_id: String,
    /// orders cache
    orders: FxHashMap<u64, GateOrder>,
    local_order_books: FxHashMap<Symbol, LocalOrderBook>,
}

impl GateAsyncWs {
    pub fn new(conf: ExConfig) -> Self {
        let rest = GateSwapRest::new(EXCHANGE, conf.clone());
        let user_id = if conf.key.is_empty() {
            "".to_string()
        } else {
            rest.usdt_account().unwrap().user.to_string()
        };
        Self {
            sub: Subscribe::default(),
            key: conf.key,
            secret: conf.secret,
            is_testnet: conf.is_testnet,
            is_colo: conf.is_colo,
            user_id,
            orders: FxHashMap::default(),
            local_order_books: FxHashMap::default(),
        }
    }
}

const ALL_SYMBOL: &str = "!all";

impl AsyncWs for GateAsyncWs {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn ws_uri(&self) -> Uri {
        gate_ws_uri(self.is_testnet, self.is_colo)
    }
    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        let mut reqs = Vec::new();
        let symbols = symbols_cvt(sub.symbols.clone());
        if sub.book_ticker_cb.is_some() {
            reqs.push((Channel::BookTicker, symbols.clone()));
        }
        if sub.depth_cb.is_some() {
            for symbol in symbols.clone() {
                reqs.push((
                    Channel::OrderBookUpdate,
                    vec![symbol, "100ms".to_string(), "50".to_string()],
                ));
            }
        }
        if sub.mark_price_cb.is_some() || sub.funding_rate_cb.is_some() {
            reqs.push((Channel::Tickers, symbols.clone()));
        }
        if sub.order_update_cb.is_some() {
            if sub.is_all_symbol {
                reqs.push((
                    Channel::Position,
                    vec![self.user_id.clone(), ALL_SYMBOL.to_string()],
                ));
            } else {
                for symbol in symbols.clone() {
                    reqs.push((Channel::Orders, vec![self.user_id.clone(), symbol]));
                }
            }
        }
        if sub.pos_update_cb.is_some() {
            if sub.is_all_symbol {
                reqs.push((
                    Channel::Position,
                    vec![self.user_id.clone(), ALL_SYMBOL.to_string()],
                ));
            } else {
                for symbol in symbols.clone() {
                    reqs.push((Channel::Position, vec![self.user_id.clone(), symbol]));
                }
            }
        }

        let time = time();
        for (channel, payload) in reqs {
            let req = new_ws_subscribe_req(
                channel,
                if sub_or_unsub {
                    "subscribe"
                } else {
                    "unsubscribe"
                },
                &payload,
                time,
                &self.key,
                &self.secret,
            );
            sub_or_unsub_req(r, w, req).await?;
        }

        self.sub = sub;
        Ok(())
    }
    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        let msg = sonic_rs::from_slice::<GateEvent>(msg)?;
        let json = msg.result.get();
        let mut msg_time = Some(time());
        match msg.channel {
            Channel::BookTicker => {
                if let Some(ref mut cb) = self.sub.book_ticker_cb {
                    let book_ticker = BookTicker::from(from_str::<GateBookTiker>(json)?);
                    match cb {
                        ex_core::BooktickerCallback::Sync(cb) => {
                            cb(book_ticker);
                        }
                        ex_core::BooktickerCallback::Async(cb) => {
                            cb(book_ticker).await;
                        }
                    }
                } else {
                    error!("bookticker subscribed but no callback");
                }
            }
            Channel::Tickers => {
                let tickers = from_str::<Vec<GateTicker>>(json)?;
                for ticker in tickers {
                    if let Some(cb) = self.sub.funding_rate_cb.as_ref() {
                        cb((&ticker).into()).await;
                    }
                    if let Some(cb) = self.sub.mark_price_cb.as_ref() {
                        cb(MarkPrice::from(ticker)).await;
                    }
                }
            }
            Channel::Orders => {
                let cb = match self.sub.order_update_cb {
                    Some(ref mut cb) => cb,
                    None => {
                        error!("order_update subscribed but no callback");
                        return Ok(msg_time);
                    }
                };
                for order in from_str::<Vec<GateOrder>>(json)? {
                    for e in order_update_handler(order.clone(), &mut self.orders) {
                        let mut order: Order = order.clone().order();
                        order.last_price = e.last_price;
                        order.last_amount = e.last_amount;
                        match cb {
                            ex_core::OrderCallback::Sync(cb) => {
                                cb(order);
                            }
                            ex_core::OrderCallback::Async(cb) => {
                                cb(order).await;
                            }
                        }
                    }
                }
            }
            Channel::Position => {
                if let Some(ref cb) = self.sub.pos_update_cb {
                    let pos_list = from_str::<Vec<GatePosition>>(json)?;
                    for position in pos_list {
                        cb(position.into()).await;
                    }
                }
            }
            Channel::Ping | Channel::Empty => {
                msg_time = None;
            }
            Channel::OrderBookUpdate => {
                if let Some(ref cb) = self.sub.depth_cb {
                    let update = from_str::<OrderBookUpdate>(json)?;

                    let symbol = update.symbol.clone();
                    let local_order_book =
                        self.local_order_books.entry(symbol.0.clone()).or_default();
                    if let Some(od) = local_order_book.update(update)? {
                        cb(od).await;
                    }
                }
            }
            chan => {
                panic!("unhandle {chan:?}");
            }
        }
        Ok(msg_time)
    }
    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        let mut prev_sub = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev_sub);
        prev_sub
    }
}

/// would lose other channel message when check sub/unsub success
async fn sub_or_unsub_req<T: Serialize>(
    r: &mut WsRead,
    w: &mut WsWrite,
    req: WsReq<T>,
) -> Result<(), Error> {
    let channel = req.channel;
    let req_json = sonic_rs::to_vec(&req).unwrap();
    w.send(OpCode::Text, &req_json).await?;

    loop {
        let (header, msg) = r.receive().await?;
        if header.code != OpCode::Text {
            continue;
        }
        let rsp = sonic_rs::from_slice::<GateEvent>(msg).unwrap();
        if rsp.event != req.event {
            continue;
        }
        let content = rsp.result.get();
        if rsp.channel == channel {
            if content == r#"{"status":"success"}"# {
                log::debug!("gate {} {channel}", req.event);
                return Ok(());
            } else if content == "null" {
                return Err(Error::new(&format!(
                    "gate ws {} {channel} fail: {} req={}",
                    req.event,
                    std::str::from_utf8(msg).unwrap(),
                    std::str::from_utf8(&req_json).unwrap()
                )));
            }
        }
    }
}
