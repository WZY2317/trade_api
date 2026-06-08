use super::{
    model,
    rest::{BinanceRest, BnAsyncRest, BnRest, BnSwap},
};
use crate::base::{self, *};
use common::{error::Error, time};
use log::debug;
use model::*;
use rustc_hash::{FxHashMap, FxHashSet};
use ws_tool::frame::OpCode;

type WsStream = base::WsSyncStream;
type Res<T> = std::result::Result<T, Error>;

pub type BinanceSwapWs = BinanceWs<BnSwap>;

pub struct BinanceWs<URL: BnRest> {
    restful: BinanceRest<URL>,
    callbacks: base::Callbacks,
    market_stream_names: FxHashSet<String>,
    // sys_time_diff_ms: Arc<AtomicI64>,
    listen_key: Listenkey,
}

impl<URL: BnRest> base::ws::ExchangeWsBase for BinanceWs<URL> {
    fn subscribe_booktickers(&mut self, symbols: Vec<base::Symbol>, callback: base::OnBookTicker) {
        assert!(self.callbacks.on_book_ticker.is_none());
        let symbols: Vec<BnSymbol> = symbols
            .into_iter()
            .map(|x| BnSymbol::new(x, URL::is_spot()))
            .collect();
        for symbol in symbols {
            self.market_stream_names.insert(format!(
                "{}@bookTicker",
                symbol.to_string().to_ascii_lowercase()
            ));
        }

        self.callbacks.on_book_ticker = Some(callback);
    }

    fn subscribe_account(&mut self, callback: base::OnAccount) {
        self.listen_key.listen_key_enabled = true;
        self.callbacks.on_account = Some(callback);
    }

    fn subscribe_mark_price(&mut self, symbols: Vec<Symbol>, callback: base::OnMarkPrice) {
        let symbols: Vec<BnSymbol> = symbols
            .into_iter()
            .map(|x| BnSymbol::new(x, URL::is_spot()))
            .collect();
        for symbol in symbols {
            self.market_stream_names.insert(symbol.mark_price_stream());
        }
        self.callbacks.on_mark_price = Some(callback);
    }

    fn subscribe_funding(&mut self, symbols: Vec<Symbol>, callback: base::OnFunding) {
        let symbols: Vec<BnSymbol> = symbols
            .into_iter()
            .map(|x| BnSymbol::new(x, URL::is_spot()))
            .collect();
        for symbol in symbols {
            self.market_stream_names.insert(symbol.mark_price_stream());
        }
        self.callbacks.on_funding = Some(callback);
    }
    fn subscribe_single_trade(&mut self, symbols: Vec<Symbol>, callback: base::OnTrade) {
        let symbols: Vec<BnSymbol> = symbols
            .into_iter()
            .map(|x| BnSymbol::new(x, URL::is_spot()))
            .collect();
        for symbol in symbols {
            self.market_stream_names
                .insert(format!("{}@trade", symbol.to_string().to_ascii_lowercase()));
        }
        self.callbacks.on_single_trade = Some(callback);
    }
    fn subscribe_trades(&mut self, symbols: Vec<base::Symbol>, callback: base::OnTrades) {
        assert!(self.callbacks.on_trade.is_none());
        let symbols: Vec<BnSymbol> = symbols
            .into_iter()
            .map(|x| BnSymbol::new(x, URL::is_spot()))
            .collect();
        for symbol in symbols {
            self.market_stream_names.insert(format!(
                "{}@aggTrade",
                symbol.to_string().to_ascii_lowercase()
            ));
        }
        self.callbacks.on_trade = Some(callback);
    }

    fn subscribe_position(&mut self, _s: Vec<Symbol>, callback: base::OnPosition) {
        self.listen_key.listen_key_enabled = true;
        self.callbacks.on_position = Some(callback);
    }

    fn subscribe_execution(&mut self, _s: Vec<Symbol>, callback: base::OnExecution) {
        self.listen_key.listen_key_enabled = true;
        self.callbacks.on_execution = Some(callback);
    }

    fn subscribe_order(&mut self, _s: Vec<Symbol>, callback: OnOrder) {
        self.listen_key.listen_key_enabled = true;
        self.callbacks.on_order = Some(callback);
    }

    fn subscribe_connection_change(&mut self, callback: OnConnectionChange) {
        self.callbacks.on_connection_change = Some(callback);
    }

    fn run(&mut self, connection_ready_tx: OnConnectReady) {
        self.run(connection_ready_tx);
    }
}

impl<URL: BnRest> BinanceWs<URL> {
    fn subscribe_multiple_streams(
        &self,
        s: &mut WsStream,
        stream_names: Vec<String>,
        id: u64,
    ) -> Res<()> {
        log::debug!("binance websocket subscribe streams: {:?}", stream_names);
        let request = SubscriptionRequest {
            id,
            method: SubReqMethod::Subscribe,
            params: stream_names,
        };
        let data = sonic_rs::to_vec(&request)?;

        s.send(OpCode::Text, &data)?;
        log::debug!("binance websocket subscribe request sent: {:?}", &request);

        loop {
            let (header, data) = s.receive()?;
            // log::debug!("binance websocket received message: {:?}", &ws_msg);

            if let OpCode::Text = header.code {
                let msg = std::str::from_utf8(data)?;
                match sonic_rs::from_str::<WsResponse>(msg) {
                    Err(_e) => {
                        // log::error!("parse subscription response error: {e}, received websocket message text: {msg}, subscribe request: {:?}", request);
                        continue;
                    }
                    Ok(resp) => {
                        if resp.id != request.id {
                            return Err(Error::new("invalid subscription response id"));
                        } else {
                            return Ok(());
                        }
                    }
                }
            } else {
                let msg = String::from_utf8_lossy(data);
                return Err(Error::new(&format!(
                    "unexpected message type {:?} {msg}",
                    header.code,
                )));
            }
        }
    }

    fn on_stream_data(&mut self, data: StreamData) -> Res<()> {
        let raw_payload = data.data.get();
        if data.stream == self.get_listen_key() {
            self.on_payload_listen_key(raw_payload)
        } else {
            self.on_payload_market_data(&data)
        }
    }

    fn create_and_set_listen_key(&mut self) -> Res<&str> {
        let lk = self.restful.create_listen_key()?;
        self.set_listen_key(lk);

        Ok(self.get_listen_key())
    }

    fn connect(&mut self) -> Res<WsStream> {
        let ws_kind = if self.use_listen_key_or_not() {
            BnWsKind::Private
        } else if self
            .market_stream_names
            .iter()
            .all(|name| is_public_stream_name(name))
        {
            BnWsKind::Public
        } else {
            BnWsKind::Market
        };
        let url = bn_ws_url(self.restful.config.is_testnet, URL::is_spot(), ws_kind);
        base::ws_connect(&url)
    }

    fn subscribe(&mut self, ws: &mut WsStream) -> Res<()> {
        let mut stream_names = self.market_stream_names.clone();

        if self.use_listen_key_or_not() {
            let lk = self.create_and_set_listen_key()?.to_string();
            log::debug!("binance websocket listen key: {}", lk);
            stream_names.insert(lk);
        }
        let stream_names: Vec<_> = stream_names.into_iter().collect();

        for chunk in stream_names.chunks(30) {
            log::trace!("subscribe chunk {chunk:?}");
            self.subscribe_multiple_streams(ws, chunk.to_owned(), common::time())?;
            std::thread::sleep(std::time::Duration::from_millis(250));
        }

        Ok(())
    }

    fn run_one_connection(&mut self, ws: &mut WsStream) -> Res<()> {
        let now_ = time();
        let mut last_ping_time = now_;
        let mut last_listen_key_time = now_;

        let mut send_heart_beat = |self_: &Self, ws_: &mut WsStream| -> Res<()> {
            let now = time();

            if now - last_ping_time > 60 {
                debug!("binance websocket send heart beat pong");
                ws_.send(OpCode::Pong, &[])?;
                last_ping_time = now;
            }

            if now - last_listen_key_time > 30 * 60 && self_.use_listen_key_or_not() {
                debug!("binance websocket refresh listen key");
                self_.restful.refresh_listen_key(self_.get_listen_key())?;
                last_listen_key_time = now;
            }

            Ok(())
        };

        loop {
            match ws.receive() {
                Ok((header, data)) => {
                    match header.code {
                        OpCode::Text => {
                            let strm_msg = sonic_rs::from_slice::<StreamData>(data)?;

                            self.on_stream_data(strm_msg)?;
                        }
                        OpCode::Ping => {
                            let data = data.to_vec();
                            ws.send(OpCode::Pong, &data)?;
                        }
                        OpCode::Close => {
                            log::warn!("receive Close from bn ws server");
                            break;
                        }
                        _ => {}
                    }
                    send_heart_beat(self, ws)?;
                }
                Err(ws_tool::errors::WsError::IOError(ref err)) => {
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        send_heart_beat(self, ws)?;
                        continue;
                    }
                    return Err(Error::new(&err.to_string()));
                }
                Err(err) => {
                    return Err(Error::new(&err.to_string()));
                }
            }
        }

        Ok(())
    }

    fn start_ws_connection(&mut self, connection_ready_cb: &OnConnectReady) -> Res<()> {
        let mut ws = self.connect()?;
        log::info!("binance websocket connected");

        self.subscribe(&mut ws)?;
        let ex = if URL::is_spot() {
            Exchange::BinanceSpot
        } else {
            EXCHANGE
        };
        (connection_ready_cb)(ex);
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(ex));
        };
        self.run_one_connection(&mut ws)
    }

    fn run(&mut self, callback: OnConnectReady) {
        loop {
            log::debug!("start new binance websocket connection");
            if let Err(err) = self.start_ws_connection(&callback) {
                log::error!("error occurred on websocket connection: {err}");
            } else {
                log::info!("websocket connection closed");
            }
            let ex = if URL::is_spot() {
                Exchange::BinanceSpot
            } else {
                EXCHANGE
            };
            if let Some(callback) = &mut self.callbacks.on_connection_change {
                callback(ex_core::WebsocketEvent::Disconnected(ex));
            }
            std::thread::sleep(base::WS_RECONNECT_INTERVAL);
        }
    }

    pub fn new(config: ExConfig) -> Self {
        Self {
            restful: BinanceRest::new(config.clone()),
            callbacks: base::Callbacks::default(),
            market_stream_names: FxHashSet::default(),
            // sys_time_diff_ms: Arc::new(AtomicI64::new(0)),
            listen_key: Listenkey {
                listen_key: "".to_string(),
                listen_key_enabled: false,
            },
        }
    }

    #[inline(always)]
    fn handle_book_ticker(&mut self, raw_payload: &str) -> Res<()> {
        let payload = sonic_rs::from_str::<BookTickerPayload>(raw_payload)?;
        if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
            cb(payload.to_base(if URL::is_spot() {
                Exchange::BinanceSpot
            } else {
                EXCHANGE
            }));
        }

        Ok(())
    }

    #[inline(always)]
    fn handle_kline(&mut self, raw_payload: &str) -> Res<()> {
        let payload = sonic_rs::from_str::<KlinePayload>(raw_payload)?;
        if let Some(cb) = self.callbacks.on_bar.as_mut() {
            cb(payload.into());
        }

        Ok(())
    }

    fn handle_mark_price(&mut self, raw_payload: &str) -> Res<()> {
        let payload = sonic_rs::from_str::<MarkPricePayload>(raw_payload)?;

        if let Some(cb) = self.callbacks.on_funding.as_mut() {
            cb((&payload).into());
        }
        if let Some(cb) = self.callbacks.on_mark_price.as_mut() {
            (cb)(payload.into());
        }

        Ok(())
    }

    fn handle_trade(&mut self, raw_payload: &str, symbol: String) -> Res<()> {
        debug_assert!(!symbol.is_empty());
        let symbol: BnSymbol = symbol.parse()?;

        let trade = sonic_rs::from_str::<model::AggTrade>(raw_payload)?;

        if let Some(cb) = self.callbacks.on_trade.as_mut() {
            cb(trade.to_trade(symbol));
        }

        Ok(())
    }

    fn on_payload_market_data(&mut self, data: &StreamData) -> Res<()> {
        let (symbol, channel) = parse_stream_name(&data.stream);
        let raw_payload = data.data.get();
        match channel {
            BOOK_TICKER => self.handle_book_ticker(raw_payload),
            "markPrice" => self.handle_mark_price(raw_payload),
            "aggTrade" => self.handle_trade(raw_payload, symbol.to_ascii_uppercase()),
            channel if channel.starts_with("kline") => self.handle_kline(raw_payload),
            // "depth" => self.on_depth_update(raw_payload),
            // _ if DEPTH_PATTERN.is_match(strm_addr) => self.on_depth(raw_payload),
            _ => Err(Error::new(
                format!("unknown stream: {}", data.stream).as_str(),
            )),
        }
    }
    fn get_listen_key(&self) -> &str {
        &self.listen_key.listen_key
    }

    fn set_listen_key(&mut self, key: String) {
        self.listen_key.listen_key = key;
    }

    fn use_listen_key_or_not(&self) -> bool {
        self.listen_key.listen_key_enabled
    }

    fn on_payload_listen_key(&mut self, raw_payload: &str) -> Res<()> {
        let data = raw_payload;
        if URL::is_spot() {
            log::info!("TODO payload_listen_key not handled: {data}");
            return Ok(());
        }
        let payload = sonic_rs::from_str::<model::AccountPayload>(data)?;

        match payload {
            AccountPayload::AccountUpdate(update) => {
                if let Some(items) = update.data.position {
                    if let Some(cb) = self.callbacks.on_position.as_mut() {
                        for pos in items {
                            cb(pos.into());
                        }
                    }
                }

                if let Some(cb) = self.callbacks.on_account.as_mut() {
                    for bal in update.data.balance {
                        if bal.asset != USDT {
                            continue;
                        }
                        // log::info!("{bal:?}");
                        let balance = BalanceWs {
                            total: bal.wallet_balance,
                            available: None,
                        };
                        cb(balance);
                    }
                    // 因为推送没有symbol，收到资金费率ws推送的时候rest查询会查不到记录，要过一段时间再用rest查询才行
                }
            }
            AccountPayload::OrderTradeUpdate(trade_update) => {
                if let Some(cb) = self.callbacks.on_order.as_mut() {
                    (cb)(trade_update.clone().into());
                }
                if let Some(cb) = self.callbacks.on_execution.as_mut() {
                    (cb)(trade_update.into());
                }
            }
            AccountPayload::TradeLite(_trade_lite) => {}
            _ => {}
        }
        Ok(())
    }
}

struct Listenkey {
    listen_key: String,
    listen_key_enabled: bool,
}

pub struct BnAsyncWs<URL: BnRest> {
    pub sub: Subscribe,
    pub listen_key: String,
    // second
    pub listen_key_created_at: u64,
    pub rest: BnAsyncRest<URL>,
    pub local_order_books: FxHashMap<String, LocalOrderBook>,
    pub depth_level: DepthLevel,
    ws_kind: BnWsKind,
}

impl<URL: BnRest> BnAsyncWs<URL> {
    pub fn new(conf: ExConfig) -> Self {
        Self {
            sub: Subscribe::default(),
            listen_key: String::new(),
            listen_key_created_at: 0,
            rest: BnAsyncRest::new(conf),
            local_order_books: FxHashMap::default(),
            depth_level: DepthLevel::Full,
            ws_kind: BnWsKind::Public,
        }
    }
    pub(crate) fn ws_url(&self) -> http::Uri {
        let ws_kind = if URL::is_spot() {
            BnWsKind::Market
        } else {
            self.ws_kind
        };
        bn_ws_url(self.rest.is_testnet, URL::is_spot(), ws_kind)
    }

    fn ws_kind_for_sub(sub: &Subscribe) -> BnWsKind {
        let has_private = sub.order_update_cb.is_some()
            || sub.execution_update_cb.is_some()
            || sub.trade_lite_update_cb.is_some()
            || sub.pos_update_cb.is_some()
            || sub.account_update_cb.is_some();
        if has_private {
            return BnWsKind::Private;
        }

        let has_market = sub.mark_price_cb.is_some()
            || sub.funding_rate_cb.is_some()
            || sub.single_trade_update_cb.is_some()
            || sub.force_order_cb.is_some()
            || sub.kline_cb.is_some();
        if has_market {
            return BnWsKind::Market;
        }

        BnWsKind::Public
    }
    pub(crate) async fn on_ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        // binance ws not required client send Ping, if we send Ping and would get Text timestamp response and StreamData parse fail
        // w.send(OpCode::Ping, b"").await?;
        w.send(OpCode::Pong, b"").await?;

        let now = common::time();
        if !self.listen_key.is_empty() && now - self.listen_key_created_at > 30 * 60 {
            self.rest.refresh_listen_key(&self.listen_key).await?;
            self.listen_key_created_at = now;
        }
        Ok(())
    }
    pub(crate) fn take_sub(&mut self) -> Subscribe {
        let mut prev_sub = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev_sub);
        prev_sub
    }
    pub(crate) fn symbols_convert(symbols: &[Symbol]) -> Vec<String> {
        symbols
            .iter()
            .map(|x| {
                BnSymbol::new(x.clone(), URL::is_spot())
                    .to_string()
                    .to_ascii_lowercase()
            })
            .collect::<Vec<_>>()
    }
    async fn init_depth_order_books(&mut self, symbols: &[Symbol]) -> Result<(), Error> {
        if URL::is_spot() {
            return Ok(());
        }

        let limit = self.depth_level.rest_depth_limit();
        for symbol in symbols {
            let bn_symbol = BnSymbol::new(symbol.clone(), false);
            let depth: Depth = self
                .rest
                .get(
                    "/fapi/v1/depth",
                    &OrderBookReq {
                        symbol: bn_symbol.clone(),
                        limit,
                    },
                )
                .await?;
            let last_update_id = depth.last_update_id();

            self.local_order_books.insert(
                bn_symbol.to_string().to_ascii_lowercase(),
                LocalOrderBook {
                    order_book: depth.to_base(symbol.clone()),
                    order_book_is_initialized: true,
                    is_initialized: false,
                    last_update_id,
                    prev_final_update_id: 0,
                    needs_reinit: false,
                },
            );
        }

        Ok(())
    }
    pub async fn send_params(
        params: Vec<String>,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        if params.is_empty() {
            return Err(Error::new("sub_or_unsub params is empty"));
        }
        let req = SubscriptionRequest {
            id: common::time(),
            method: if sub_or_unsub {
                SubReqMethod::Subscribe
            } else {
                SubReqMethod::Unsubscribe
            },
            params,
        };
        let req_str = sonic_rs::to_string(&req)?;
        log::info!("{}", req_str);
        w.send(OpCode::Text, req_str.as_bytes()).await?;
        // w.send(OpCode::Text, br#"{"method": "LIST_SUBSCRIPTIONS","id": 3}"#).await?;
        loop {
            let (header, data) = r.receive().await?;
            if header.code != OpCode::Text {
                return Err(Error::new(&format!(
                    "unexpected message type {:?} {req_str}",
                    header.code
                )));
            }
            match sonic_rs::from_slice::<WsResponse>(data) {
                Err(e) => {
                    log::debug!("parse sub/unsub response error: {e}, received websocket message text: {}, sub/unsub request: {:?}", std::str::from_utf8(data).unwrap(), req);
                    continue;
                }
                Ok(resp) => {
                    if resp.id != req.id {
                        return Err(Error::new("invalid subscription response id"));
                    } else {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) async fn on_msg_(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        // Ping response not a json e.g. 1703669087933
        if msg.len() == 13 && msg[0].is_ascii_digit() {
            return Ok(None);
        }
        let msg = sonic_rs::from_slice::<StreamData>(msg)
            .map_err(|e| Error::new(&format!("{e} {}", std::str::from_utf8(msg).unwrap())))?;
        if msg.stream == self.listen_key {
            self.on_payload_listen_key(msg.data.get()).await
        } else {
            self.on_payload_market_data(msg).await
        }
    }
    async fn on_payload_listen_key(&mut self, data: &str) -> Result<Option<u64>, Error> {
        if URL::is_spot() {
            log::info!("TODO payload_listen_key not handled: {data}");
            return Ok(None);
        }
        let payload = sonic_rs::from_str::<AccountPayload>(data)?;
        match payload {
            AccountPayload::AccountUpdate(update) => {
                if let Some(ref cb) = self.sub.pos_update_cb {
                    if let Some(items) = update.data.position {
                        for pos in items {
                            cb(pos.into()).await;
                        }
                    }
                }

                if let Some(ref cb) = self.sub.account_update_cb {
                    for bal in update.data.balance {
                        if bal.asset != USDT {
                            continue;
                        }
                        let balance = BalanceWs {
                            total: bal.wallet_balance,
                            available: None,
                        };
                        cb(balance).await;
                    }
                }
            }

            AccountPayload::OrderTradeUpdate(trade_update) => {
                if let Some(ref mut cb) = self.sub.order_update_cb {
                    let order = trade_update.clone().into();
                    match cb {
                        OrderCallback::Sync(cb) => cb(order),
                        OrderCallback::Async(cb) => cb(order).await,
                    }
                }
                if let Some(ref mut cb) = self.sub.execution_update_cb {
                    let execution = trade_update.into();
                    match cb {
                        ExecutionCallback::Sync(cb) => cb(execution),
                        ExecutionCallback::Async(cb) => cb(execution).await,
                    }
                }
            }
            AccountPayload::TradeLite(trade_lite) => {
                if let Some(ref mut cb) = self.sub.trade_lite_update_cb {
                    let execution = trade_lite.into();
                    match cb {
                        ExecutionCallback::Sync(cb) => cb(execution),
                        ExecutionCallback::Async(cb) => cb(execution).await,
                    }
                }
            }
            p => {
                log::warn!("unhandle listenkey payload {p:?}");
            }
        }
        Ok(Some(common::time()))
    }
    async fn on_payload_market_data(&mut self, data: StreamData) -> Result<Option<u64>, Error> {
        let (symbol, channel) = parse_stream_name(&data.stream);
        let json = data.data.get();
        let mut msg_time = None;
        match (symbol, channel) {
            (_, BOOK_TICKER) => {
                let payload = sonic_rs::from_str::<BookTickerPayload>(json)?;
                if let Some(ref mut cb) = self.sub.book_ticker_cb {
                    let bt = payload.to_base(if URL::is_spot() {
                        Exchange::BinanceSpot
                    } else {
                        EXCHANGE
                    });
                    match cb {
                        BooktickerCallback::Sync(cb) => cb(bt),
                        BooktickerCallback::Async(cb) => cb(bt).await,
                    }
                }
                // 现货的 ws book_ticker 无时间相关字段，所以这里只能取系统时间
                msg_time = Some(common::time());
            }
            (_, FORCE_ORDER) => {
                println!("force order payload: {}", json);
                let payload = sonic_rs::from_str::<ForceOrderPayload>(json)?;
                if let Some(ref mut cb) = self.sub.force_order_cb {
                    match cb {
                        ForceOrderCallback::Sync(cb) => cb(payload.into()),
                        ForceOrderCallback::Async(cb) => cb(payload.into()).await,
                    }
                }
            }
            (_, "trade") => {
                let payload = sonic_rs::from_str::<TradeUpdate>(json)?;
                msg_time = Some(payload.event_timestamp / 1000);
                if let Some(ref mut cb) = self.sub.single_trade_update_cb {
                    match cb {
                        SingleTradeCallBack::Sync(cb) => cb(payload.into()),
                        SingleTradeCallBack::Async(cb) => cb(payload.into()).await,
                    }
                }
            }
            (_, "markPrice") | ("!markPrice", _) => {
                let payload = if symbol == "!markPrice" {
                    // !markPrice@arr
                    sonic_rs::from_str::<Vec<MarkPricePayload>>(json)?
                } else {
                    vec![sonic_rs::from_str::<MarkPricePayload>(json)?]
                };
                for payload in payload {
                    msg_time = Some(payload.event_time_ms / 1000);
                    if let Some(ref cb) = self.sub.funding_rate_cb {
                        cb((&payload).into()).await;
                    }
                    if let Some(ref cb) = self.sub.funding_rate_update_cb {
                        cb((&payload).into()).await;
                    }
                    if let Some(ref cb) = self.sub.mark_price_cb {
                        cb(payload.into()).await;
                    }
                }
            }
            (_, DEPTH) => {
                let payload = sonic_rs::from_str::<DepthUpdate>(json)?;
                msg_time = Some(payload.E / 1000);
                let key = symbol.to_string();

                // 检查是否需要异步重新拉取快照（pu 不匹配或快照过旧时置 needs_reinit）
                let needs_reinit = self
                    .local_order_books
                    .get(&key)
                    .map(|b| b.needs_reinit || !b.order_book_is_initialized)
                    .unwrap_or(false);

                if needs_reinit {
                    let bn_symbol = BnSymbol::new(payload.s.inner.clone(), false);
                    let depth: Depth = self
                        .rest
                        .get(
                            "/fapi/v1/depth",
                            &OrderBookReq {
                                symbol: bn_symbol,
                                limit: 1000,
                            },
                        )
                        .await?;
                    let last_update_id = depth.last_update_id();
                    let ob = depth.to_base(payload.s.inner.clone());
                    self.local_order_books
                        .entry(key.clone())
                        .or_default()
                        .set_snapshot(last_update_id, ob);
                }

                if let Some(od) = self
                    .local_order_books
                    .entry(key)
                    .or_default()
                    .update(payload)?
                {
                    if let Some(ref cb) = self.sub.depth_cb {
                        cb(od).await;
                    }
                }
            }
            (_, channel) if channel.starts_with("depth") => {
                // partial depth stream（depth5/10/20@100ms）每条消息都是全量快照，
                // 不需要 pu 序号追踪，直接转换后推给回调
                let payload = sonic_rs::from_str::<DepthUpdate>(json)?;
                msg_time = Some(payload.E / 1000);
                if let Some(ref cb) = self.sub.depth_cb {
                    cb(payload.into()).await;
                }
            }

            (_, channel) if channel.starts_with("kline") => {
                let payload = sonic_rs::from_str::<KlinePayload>(json)?;
                if let Some(ref mut cb) = self.sub.kline_cb {
                    match &mut cb.1 {
                        KlineCallBack::Sync(cb) => cb(payload.into()),
                        KlineCallBack::Async(cb) => cb(payload.into()).await,
                    }
                }
                // 现货的 ws book_ticker 无时间相关字段，所以这里只能取系统时间
                msg_time = Some(common::time());
            }
            _ => {
                return Err(Error::new(
                    format!(
                        "unknown stream: {} symbol={symbol}, channel={channel}",
                        data.stream
                    )
                    .as_str(),
                ))
            }
        }
        Ok(msg_time)
    }
}

#[inline]
pub(crate) fn bn_ws_url(is_testnet: bool, is_spot: bool, ws_kind: BnWsKind) -> http::Uri {
    let url = match (is_testnet, is_spot, ws_kind) {
        (false, false, BnWsKind::Public) => "wss://fstream.binance.com/public/stream",
        (false, false, BnWsKind::Market) => "wss://fstream.binance.com/market/stream",
        (false, false, BnWsKind::Private) => "wss://fstream.binance.com/private/stream",
        // Spot has no public/market/private split in current docs; keep legacy stream endpoint.
        (false, true, _) => "wss://stream.binance.com:9443/stream",
        (true, false, BnWsKind::Public) => "wss://fstream.binancefuture.com/public/stream",
        (true, false, BnWsKind::Market) => "wss://fstream.binancefuture.com/market/stream",
        (true, false, BnWsKind::Private) => "wss://fstream.binancefuture.com/private/stream",
        (true, true, _) => "wss://testnet.binance.vision/stream",
    };
    url.parse().unwrap()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BnWsKind {
    Public,
    Market,
    Private,
}

#[inline]
fn is_public_stream_name(stream: &str) -> bool {
    let (_, channel) = parse_stream_name(stream);
    channel == BOOK_TICKER || channel == DEPTH || channel.starts_with("depth")
}

pub type BnSwapAsyncWs = BnAsyncWs<BnSwap>;

pub const BOOK_TICKER: &str = "bookTicker";
pub const DEPTH: &str = "depth@100ms";
pub const TRADE: &str = "trade";
pub const FORCE_ORDER: &str = "forceOrder";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepthLevel {
    Full,
    Level5,
    Level10,
    Level20,
}

impl DepthLevel {
    fn ws_stream_suffix(self) -> &'static str {
        match self {
            DepthLevel::Full => DEPTH,
            DepthLevel::Level5 => "depth5@100ms",
            DepthLevel::Level10 => "depth10@100ms",
            DepthLevel::Level20 => "depth20@100ms",
        }
    }

    fn rest_depth_limit(self) -> u32 {
        match self {
            DepthLevel::Full => 1000,
            DepthLevel::Level5 => 5,
            DepthLevel::Level10 => 10,
            DepthLevel::Level20 => 20,
        }
    }
}

impl BnAsyncWs<BnSwap> {
    pub fn set_depth_level(&mut self, level: DepthLevel) -> &mut Self {
        self.depth_level = level;
        self
    }
}

impl AsyncWs for BnSwapAsyncWs {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn ws_uri(&self) -> http::Uri {
        self.ws_url()
    }
    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        let desired_kind = Self::ws_kind_for_sub(&sub);
        if self.ws_kind != desired_kind {
            self.ws_kind = desired_kind;
            // Save latest request so reconnect path can replay it on the correct endpoint.
            self.sub = sub;
            return Err(Error::new(
                "binance ws endpoint changed, reconnect required",
            ));
        }

        if let Some(level) = sub.depth_level {
            self.depth_level = match level {
                ex_core::SubscribeDepthLevel::Full => DepthLevel::Full,
                ex_core::SubscribeDepthLevel::Level5 => DepthLevel::Level5,
                ex_core::SubscribeDepthLevel::Level10 => DepthLevel::Level10,
                ex_core::SubscribeDepthLevel::Level20 => DepthLevel::Level20,
                ex_core::SubscribeDepthLevel::Level1 => {
                    return Err(Error::new("binance depth level1 is not supported"));
                }
                ex_core::SubscribeDepthLevel::Level50 => {
                    return Err(Error::new("binance depth level50 is not supported"));
                }
            };
        }

        let mut params = Vec::new();
        let symbols = Self::symbols_convert(&sub.symbols);
        if sub.book_ticker_cb.is_some() {
            if sub.is_all_symbol {
                params.push("!bookTicker".to_string());
            } else {
                for symbol in &symbols {
                    params.push(format!("{symbol}@{BOOK_TICKER}"));
                }
            }
        }
        if sub.depth_cb.is_some() {
            for symbol in &symbols {
                params.push(format!("{symbol}@{}", self.depth_level.ws_stream_suffix()));
            }
        }
        if sub.mark_price_cb.is_some() || sub.funding_rate_cb.is_some() {
            if sub.is_all_symbol {
                params.push("!markPrice@arr".to_string());
            } else {
                for symbol in &symbols {
                    params.push(format!("{symbol}@markPrice"));
                }
            }
        }
        if sub.order_update_cb.is_some()
            || sub.pos_update_cb.is_some()
            || sub.account_update_cb.is_some()
        {
            if sub_or_unsub && self.listen_key.is_empty() {
                self.listen_key = self.rest.create_listen_key().await?;
                self.listen_key_created_at = common::time();
            }
            params.push(self.listen_key.clone());
        }
        if sub.single_trade_update_cb.is_some() {
            for symbol in &symbols {
                params.push(format!("{symbol}@{TRADE}"));
            }
        }
        if sub.force_order_cb.is_some() {
            for symbol in &symbols {
                params.push(format!("{symbol}@forceOrder"));
            }
        }

        if let Some(ref kline_info) = sub.kline_cb {
            let interval = kline_info.0.clone();
            for symbol in &symbols {
                params.push(format!("{symbol}@kline_{interval}"));
            }
        }

        for chunk in params.chunks(30) {
            log::trace!("subscribe chunk {chunk:?}");
            Self::send_params(chunk.to_vec(), sub_or_unsub, r, w).await?;
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        if sub.depth_cb.is_some() && sub_or_unsub {
            self.init_depth_order_books(&sub.symbols).await?;
        }
        self.sub = sub;
        Ok(())
    }
    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        self.on_msg_(msg).await
    }
    fn ping_interval_second(&self) -> u64 {
        55
    }
    async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        self.on_ping(w).await
    }
    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        self.take_sub()
    }
}

fn parse_stream_name(stream: &str) -> (&str, &str) {
    match stream.split_once('@') {
        Some(x) => x,
        None => {
            // e.g. !BookTicker
            ("", stream.trim_start_matches('!'))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_stream_name, DepthLevel};

    #[test]
    fn test_depth_level5_stream_suffix() {
        assert_eq!(DepthLevel::Level5.ws_stream_suffix(), "depth5@100ms");
    }

    #[test]
    fn test_depth_level5_rest_limit() {
        assert_eq!(DepthLevel::Level5.rest_depth_limit(), 5);
    }

    #[test]
    fn test_parse_partial_depth_stream_name() {
        let (symbol, channel) = parse_stream_name("btcusdt@depth5@100ms");
        assert_eq!(symbol, "btcusdt");
        assert_eq!(channel, "depth5@100ms");
    }
}
