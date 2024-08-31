use super::prelude::*;
use common::time;
use ex_core::*;
use rustc_hash::FxHashSet;
use sonic_rs::from_str;
use ws_tool::{frame::OpCode, http::Uri};

pub struct CoinexSwapWs {
    subscribes: FxHashSet<WsReq>,
    contains_private_channel: bool,
    callbacks: Callbacks,
    access_id: String,
    secret: String,
    url: Uri,
    next_req_id: u32,
    // order_cache: FxHashMap<u64, OrderUpdateKind>,
    /// 全量深度更新回调
    pub full_depth_cb: Option<Box<dyn FnMut(CeSymbol, CeDepth) + Send>>,
}

#[inline]
fn coinex_ws_url(is_spot: bool) -> &'static str {
    // api v1 wss://perpetual.coinex.com/
    if is_spot {
        "wss://socket.coinex.com/v2/spot"
    } else {
        "wss://socket.coinex.com/v2/futures"
    }
}

impl CoinexSwapWs {
    pub fn new(config: ExConfig) -> Self {
        Self {
            subscribes: FxHashSet::default(),
            contains_private_channel: false,
            callbacks: Callbacks::default(),
            url: coinex_ws_url(false).parse().unwrap(),
            access_id: config.key,
            secret: config.secret,
            next_req_id: 1,
            // order_cache: FxHashMap::default(),
            full_depth_cb: None,
        }
    }
    pub fn subscribe_depth(&mut self, symbol: CeSymbol, flag: bool) {
        self.subscribes.insert(WsReq {
            method: Method::DepthSubscribe,
            params: WsParams::Depth {
                market_list: vec![(symbol, 10, Decimal::ZERO, flag)],
            },
            id: 0,
        });
    }
}

#[derive(Serialize, PartialEq, Eq, Hash, Clone, Debug)]
#[serde(untagged)]
enum WsParams {
    /// ping
    Empty {},
    Auth {
        access_id: String,
        signed_str: String,
        /// 时间戳(毫秒)
        timestamp: u64,
    },
    Symbols {
        market_list: Vec<CeSymbol>,
    },
    Depth {
        market_list: Vec<(CeSymbol, u8, Decimal, bool)>,
    },
}
#[test]
fn test_ws_params() {
    for (params, str) in [
        (WsParams::Empty {}, "{}"),
        (
            WsParams::Symbols {
                market_list: vec![Symbol::default().into()],
            },
            r#"{"market_list":["BTCUSDT"]}"#,
        ),
    ] {
        assert_eq!(sonic_rs::to_string(&params).unwrap(), str);
    }
}

#[derive(Serialize, PartialEq, Eq, Hash, Debug, Clone)]
struct WsReq {
    method: Method,
    params: WsParams,
    // update推送中id为null
    id: u32,
}
impl WsReq {
    #[inline]
    fn new(method: Method, params: WsParams) -> Self {
        Self {
            method,
            params,
            id: 0,
        }
    }
    fn ping() -> Self {
        Self::new(Method::Ping, WsParams::Empty {})
    }
    fn auth(access_id: &str, secret: &str) -> WsReq {
        let time = common::time_ms();
        WsReq::new(
            Method::Sign,
            WsParams::Auth {
                access_id: access_id.to_string(),
                signed_str: super::rest::sha256(format!("{time}{secret}",)),
                timestamp: time,
            },
        )
    }
    #[inline]
    fn ser(&self) -> Vec<u8> {
        sonic_rs::to_vec(self).unwrap()
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Hash, Clone, Debug)]
enum Method {
    #[serde(rename = "bbo.update")]
    BboUpdate,
    #[serde(rename = "bbo.subscribe")]
    BboSubscribe,
    #[serde(rename = "bbo.unsubscribe")]
    BboUnsubscribe,

    #[serde(rename = "order.subscribe")]
    OrderSubscribe,
    #[serde(rename = "order.unsubscribe")]
    OrderUnsubscribe,
    #[serde(rename = "order.update")]
    OrderUpdate,

    #[serde(rename = "position.subscribe")]
    PositionSubscribe,
    #[serde(rename = "position.unsubscribe")]
    PositionUnsubscribe,
    #[serde(rename = "position.update")]
    PositionUpdate,

    #[serde(rename = "state.subscribe")]
    StateSubscribe,
    #[serde(rename = "state.unsubscribe")]
    StateUnsubscribe,
    #[serde(rename = "state.update")]
    StateUpdate,

    #[serde(rename = "deals.subscribe")]
    TradeSubscribe,
    #[serde(rename = "deals.update")]
    TradeUpdate,

    #[serde(rename = "depth.subscribe")]
    DepthSubscribe,
    #[serde(rename = "depth.update")]
    DepthUpdate,

    #[serde(rename = "stop.subscribe")]
    StopSubscribe,
    #[serde(rename = "stop.update")]
    StopUpdate,

    #[serde(rename = "server.sign")]
    Sign,
    #[serde(rename = "server.ping")]
    Ping,
    /* below are api v1 only channels */
    // #[serde(rename = "asset.subscribe")]
    // AssetSubscribe,
    // #[serde(rename = "asset.unsubscribe")]
    // AssetUnsubscribe,
    // #[serde(rename = "asset.update")]
    // AssetUpdate,
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
struct WsRsp {
    id: Option<u32>,
    code: Option<i32>,
    message: Option<String>,

    method: Option<Method>,
    data: Option<RawValue>,
}

/// same as huobi
pub fn gzip_decompress(data: &[u8]) -> Result<Vec<u8>, Error> {
    use std::io::Read;
    let mut decoder = flate2::read::GzDecoder::new(data);
    let mut decompressed_data = Vec::new();
    decoder.read_to_end(&mut decompressed_data)?;
    Ok(decompressed_data)
}

impl CoinexSwapWs {
    fn start_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        let mut ws = base::ws_connect(&self.url)?;

        if self.contains_private_channel {
            let req = WsReq::auth(&self.access_id, &self.secret);
            ws.send(OpCode::Text, &sonic_rs::to_vec(&req)?)?;
            let (_, msg) = ws.receive()?;
            let msg = gzip_decompress(msg)?;
            let msg = sonic_rs::from_slice::<WsRsp>(&msg)?;
            if let Some(code) = msg.code {
                if code != 0 {
                    return Err(Error::new(&format!("{:?} {msg:?}", req.method)));
                }
            }
        }
        for req in &self.subscribes {
            let mut req = req.clone();
            req.id = self.next_req_id;
            self.next_req_id += 1;
            ws.send(OpCode::Text, &sonic_rs::to_vec(&req)?)?;
            loop {
                let (_, msg) = ws.receive()?;
                let msg = gzip_decompress(msg)?;
                let msg = sonic_rs::from_slice::<WsRsp>(&msg)?;
                if let Some(code) = msg.code {
                    if code != 0 {
                        return Err(Error::new(&format!("{:?} {msg:?}", req.method)));
                    }
                }
                if msg.id == Some(req.id) {
                    break;
                }
            }
        }

        (callback)(EXCHANGE);
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(EXCHANGE));
        }
        loop {
            let (header, data) = match ws.receive() {
                Ok(x) => x,
                Err(ws_tool::errors::WsError::IOError(ref err)) => {
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        ws.send(OpCode::Text, &WsReq::ping().ser())?;
                        continue;
                    }
                    return Err(Error::new(&err.to_string()));
                }
                Err(err) => {
                    return Err(Error::new(&err.to_string()));
                }
            };
            let msg = match header.code {
                OpCode::Text | OpCode::Binary => {
                    let data = gzip_decompress(data)?;
                    sonic_rs::from_slice::<WsRsp>(&data).unwrap_or_else(|_| {
                        panic!("{}", std::str::from_utf8(&data).unwrap().to_string())
                    })
                }
                OpCode::Ping => {
                    ws.send(OpCode::Pong, &[])?;
                    continue;
                }
                OpCode::Close => {
                    break;
                }
                _ => continue,
            };
            if let Some(code) = msg.code {
                if code != 0 {
                    return Err(Error::new(&format!("{:?} {msg:?}", msg.method)));
                }
            }
            let channel = match msg.method {
                Some(x) => x,
                // Pong
                None => continue,
            };
            let json = msg.data.unwrap();
            let json = json.get();
            match channel {
                Method::BboUpdate => {
                    if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                        let bt = sonic_rs::from_str::<CeWsBbo>(json).expect(json);
                        cb(bt.into());
                    }
                }
                Method::OrderUpdate => {
                    let update = sonic_rs::from_str::<WsOrderUpdate>(json)?;
                    let (kind, order) = (update.event, update.order);
                    if let Some(cb) = self.callbacks.on_order.as_mut() {
                        cb(order.to_order(kind));
                    }
                }
                Method::StopUpdate => {
                    log::info!("{json}");
                    let update = sonic_rs::from_str::<WsStopOrderUpdate>(json)?;
                    if let Some(cb) = self.callbacks.on_plan_order.as_mut() {
                        cb(Box::new(update.to_plan_order()));
                    }
                }
                Method::StateUpdate => {
                    let data = sonic_rs::from_str::<WsMarketState>(json).expect(json);
                    for ticker in data.state_list {
                        let symbol = ticker.market.clone().unwrap();
                        if let Some(cb) = self.callbacks.on_funding.as_mut() {
                            cb(ticker.to_funding_ws(symbol.clone().into()));
                        }
                        if let Some(cb) = self.callbacks.on_mark_price.as_mut() {
                            cb(ticker.to_mark_price_ws(symbol.into()));
                        }
                    }
                }
                Method::PositionUpdate => {
                    let cb = match self.callbacks.on_position.as_mut() {
                        Some(cb) => cb,
                        None => continue,
                    };
                    // 1: 倉位更新（包括開倉和更新）, 2: 平倉, 3: 系統平倉, 4: 自動減倉, 5: 強制平倉, 6: 強制平倉警告
                    let (flag, pos) = sonic_rs::from_str::<(u8, CePos)>(json)?;
                    log::info!("{} {:?} position update flag {flag}", pos.market, pos.side);
                    cb(pos.into());
                }
                Method::DepthUpdate => {
                    // true: 全量結果，false: 最新增量
                    let (flag, depth, symbol) =
                        from_str::<(bool, CeDepth, CeSymbol)>(json).expect(json);
                    // FIXME crc32校验和检查出bug暂不检查
                    // assert!(depth.checksum_verify());
                    if flag {
                        // 资金费率计算用全量更新
                        if let Some(ref mut cb) = self.full_depth_cb {
                            cb(symbol, depth);
                        }
                    }
                }
                #[cfg(not)]
                Method::AssetUpdate => {
                    let r = from_str::<Vec<FxHashMap<String, CeAsset>>>(json).expect(json);
                    for each in r {
                        for (ccy, asset) in each {
                            if ccy != USDT {
                                continue;
                            }
                            // log::info!("ws USDT AssetUpdate {asset:?}");
                            if let Some(cb) = self.callbacks.on_account.as_mut() {
                                cb(BalanceWs {
                                    total: asset.available + asset.margin + asset.frozen,
                                    available: Some(asset.available),
                                });
                            }
                        }
                    }
                }
                Method::TradeUpdate => {}
                _ => unreachable!("{channel:?}"),
            }
        }
        Ok(())
    }
}

fn symbols_cvt(symbols: Vec<Symbol>) -> WsParams {
    WsParams::Symbols {
        market_list: symbols.into_iter().map(CeSymbol::from).collect(),
    }
}

impl ExchangeWsBase for CoinexSwapWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        let symbols = symbols_cvt(symbols);
        self.subscribes
            .insert(WsReq::new(Method::BboSubscribe, symbols));
        self.callbacks.on_book_ticker = Some(callback);
    }

    fn subscribe_mark_price(&mut self, symbols: Vec<Symbol>, callback: OnMarkPrice) {
        let symbols = symbols_cvt(symbols);
        self.subscribes
            .insert(WsReq::new(Method::StateSubscribe, symbols));
        self.callbacks.on_mark_price = Some(callback);
    }

    fn subscribe_funding(&mut self, symbols: Vec<Symbol>, callback: OnFunding) {
        let symbols = symbols_cvt(symbols);
        self.subscribes
            .insert(WsReq::new(Method::StateSubscribe, symbols));
        self.callbacks.on_funding = Some(callback);
    }

    fn subscribe_order(&mut self, symbols: Vec<Symbol>, callback: OnOrder) {
        self.contains_private_channel = true;
        let symbols = symbols_cvt(symbols);
        self.subscribes
            .insert(WsReq::new(Method::OrderSubscribe, symbols));
        self.callbacks.on_order = Some(callback);
    }

    fn subscribe_plan_order(&mut self, symbols: Vec<Symbol>, callback: OnPlanOrder) {
        self.contains_private_channel = true;
        let symbols = symbols_cvt(symbols);
        self.subscribes
            .insert(WsReq::new(Method::StopSubscribe, symbols));
        self.callbacks.on_plan_order = Some(callback);
    }

    fn subscribe_position(&mut self, symbols: Vec<Symbol>, callback: OnPosition) {
        self.contains_private_channel = true;
        let symbols = symbols_cvt(symbols);
        self.subscribes
            .insert(WsReq::new(Method::PositionSubscribe, symbols));
        self.callbacks.on_position = Some(callback);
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

#[cfg(not)]
fn order_update_handler(
    kind: OrderUpdateKind,
    order: CeOrder,
    cache: &mut FxHashMap<u64, OrderUpdateKind>,
) -> Vec<Execution> {
    let order_id = order.order_id;
    let last_kind = cache.get(&order_id);
    let executions = order.executions(kind.clone(), last_kind);
    if kind == OrderUpdateKind::Finish {
        cache.remove(&order_id);
    } else {
        cache.insert(order_id, kind);
    }
    executions
}

pub struct CeAsyncWs {
    sub: Subscribe,
    access_id: String,
    secret: String,
    next_req_id: u32,
    // order_cache: FxHashMap<u64, OrderUpdateKind>,
}

impl CeAsyncWs {
    pub fn new(conf: ExConfig) -> Self {
        Self {
            sub: Subscribe::default(),
            access_id: conf.key,
            secret: conf.secret,
            next_req_id: 1,
            // order_cache: FxHashMap::default(),
        }
    }
}

impl AsyncWs for CeAsyncWs {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn ws_uri(&self) -> Uri {
        coinex_ws_url(false).parse().unwrap()
    }
    /// 注意取消订阅的时候，要取消的频道callback也要传入Some
    /// 交易所实现不会检查重复订阅和取消订阅不存在频道等非法请求，需策略自身保证订阅取消订阅的一致性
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
            let method = if sub_or_unsub {
                Method::BboSubscribe
            } else {
                Method::BboUnsubscribe
            };
            reqs.push(WsReq::new(method, symbols.clone()));
        }
        if sub.funding_rate_cb.is_some() || sub.mark_price_cb.is_some() {
            let method = if sub_or_unsub {
                Method::StateSubscribe
            } else {
                Method::StateUnsubscribe
            };
            reqs.push(WsReq::new(method, symbols.clone()));
        }

        if sub_or_unsub && (sub.order_update_cb.is_some() || sub.pos_update_cb.is_some()) {
            reqs.push(WsReq::auth(&self.access_id, &self.secret));
        }
        if sub.order_update_cb.is_some() {
            let method = if sub_or_unsub {
                Method::OrderSubscribe
            } else {
                Method::OrderUnsubscribe
            };
            reqs.push(WsReq::new(method, symbols.clone()));
        }
        if sub.pos_update_cb.is_some() {
            let method = if sub_or_unsub {
                Method::PositionSubscribe
            } else {
                Method::PositionUnsubscribe
            };
            reqs.push(WsReq::new(method, symbols));
        }

        if reqs.is_empty() {
            log::warn!("coinex ws subscribes is_empty");
        }

        for req in &mut reqs {
            req.id = self.next_req_id;
            self.next_req_id += 1;
            log::info!("coinex ws {:?}", req.method);
            w.send(OpCode::Text, &req.ser()).await?;
            loop {
                let (_h, msg) = r.receive().await?;
                let msg = gzip_decompress(msg)?;
                let msg = sonic_rs::from_slice::<WsRsp>(&msg)?;
                if let Some(code) = msg.code {
                    if code != 0 {
                        return Err(Error::new(&format!("{:?} {msg:?}", msg.method)));
                    } else {
                        break;
                    }
                }
                if msg.id == Some(req.id) {
                    break;
                }
            }
        }
        self.sub = sub;
        Ok(())
    }
    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        let msg = gzip_decompress(msg)?;
        let msg = sonic_rs::from_slice::<WsRsp>(&msg)?;
        if let Some(code) = msg.code {
            if code != 0 {
                return Err(Error::new(&format!("{:?} {msg:?}", msg.method)));
            }
        }
        let channel = match msg.method {
            Some(x) => x,
            // Pong
            None => return Ok(None),
        };
        let json = msg.data.unwrap();
        let json = json.get();

        let mut msg_time = None;
        match channel {
            Method::BboUpdate => {
                if let Some(cb) = self.sub.book_ticker_cb.as_mut() {
                    let bt = sonic_rs::from_str::<CeWsBbo>(json).expect(json);
                    msg_time = Some(bt.updated_at / 1000);
                    match cb {
                        BooktickerCallback::Sync(cb) => cb(bt.into()),
                        BooktickerCallback::Async(cb) => cb(bt.into()).await,
                    }
                }
            }
            Method::OrderUpdate => {
                let cb = match self.sub.order_update_cb.as_mut() {
                    Some(cb) => cb,
                    None => return Ok(Some(time())),
                };
                let update = sonic_rs::from_str::<WsOrderUpdate>(json)?;
                let (kind, order) = (update.event, update.order);
                msg_time = Some(order.updated_at as _);
                match cb {
                    OrderCallback::Sync(cb) => cb(order.to_order(kind)),
                    OrderCallback::Async(cb) => cb(order.to_order(kind)).await,
                }
            }
            Method::StateUpdate => {
                let data = sonic_rs::from_str::<WsMarketState>(json).expect(json);
                for ticker in data.state_list {
                    let symbol = ticker.market.clone().unwrap();
                    if let Some(cb) = self.sub.funding_rate_cb.as_mut() {
                        cb(ticker.to_funding_ws(symbol.clone().into())).await;
                    }
                    if let Some(cb) = self.sub.mark_price_cb.as_mut() {
                        cb(ticker.to_mark_price_ws(symbol.into())).await;
                    }
                }
                msg_time = Some(time());
            }
            Method::PositionUpdate => {
                let cb = match self.sub.pos_update_cb.as_mut() {
                    Some(cb) => cb,
                    None => return Ok(Some(time())),
                };
                // 1: 倉位更新（包括開倉和更新）, 2: 平倉, 3: 系統平倉, 4: 自動減倉, 5: 強制平倉, 6: 強制平倉警告
                let (_flag, pos) = sonic_rs::from_str::<(u8, CePos)>(json)?;
                msg_time = Some(pos.update_time as _);
                // log::info!("{} {:?} position update flag {flag}", pos.market, pos.side);
                cb(pos.into()).await;
            }
            Method::TradeUpdate => {}
            _ => unreachable!("{channel:?}"),
        }
        Ok(msg_time)
    }
    /// interval 30s, can add update listenkey logic inside this function
    async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        w.send(OpCode::Text, &WsReq::ping().ser()).await?;
        Ok(())
    }
    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        let mut prev_sub = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev_sub);
        prev_sub
    }
}
