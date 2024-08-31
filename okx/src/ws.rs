use super::prelude::*;
use crate::base::*;
use log::error;
use rustc_hash::FxHashMap;
use sonic_rs::from_str;
use ws_tool::frame::OpCode;

pub struct OkxWs {
    /// Vec<Channel, Payload>
    subscribes: WsReq,
    callbacks: Callbacks,
    url: ws_tool::http::Uri,
    config: ExConfig,
    inst_type: InstType,
}

fn ok_ws_uri(key: &str, is_testnet: bool) -> ws_tool::http::Uri {
    let public_private = if key.is_empty() { "public" } else { "private" };
    if is_testnet {
        format!("wss://wspap.okx.com:8443/ws/v5/{public_private}?brokerId=9999")
    } else {
        format!("wss://ws.okx.com:8443/ws/v5/{public_private}")
    }
    .parse()
    .unwrap()
}

impl OkxWs {
    pub fn new(ex: Exchange, config: ExConfig) -> Self {
        Self {
            subscribes: WsReq {
                op: WsEvent::Subscribe,
                args: Vec::new(),
            },
            callbacks: Callbacks::default(),
            url: ok_ws_uri(&config.key, config.is_testnet),
            config,
            inst_type: ex.into(),
        }
    }
}

impl Default for OkxWs {
    fn default() -> Self {
        Self::new(Exchange::OkxSwap, ExConfig::default())
    }
}

/// 如果 args 长度为 1 args 的类型需要从数组改成一个 Subscribe map 否则会订阅报错
#[derive(Serialize, Debug)]
struct WsReq {
    op: WsEvent,
    args: Vec<SubscribeParams>,
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
struct SubscribeParams {
    channel: Channel,
    #[serde(skip_serializing_if = "Option::is_none")]
    inst_id: Option<InstId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inst_type: Option<InstType>,
}
#[derive(Serialize, Deserialize, Default, PartialEq, Debug, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum Channel {
    #[default]
    Tickers,
    Trades,
    MarkPrice,
    FundingRate,
    /// private
    /// 定时推送，有延迟
    Account,
    /// 实时推送，无延迟，推的是币种总资产不会推送可用余额，会先全量推所有仓位和币种资产，后续是增量推送
    #[serde(rename = "balance_and_position")]
    BalanceAndPosition,
    /// 定时推送，有延迟
    Positions,
    /// 实时推送，无延迟
    Orders,
    /// 爆仓风险预警 行情剧烈波动的情况下，可能会出现此消息推送的同时仓位已经被强平的可能性
    LiquidationWarning,
    Books,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
struct WsRsp {
    event: Option<WsEvent>,
    arg: Option<SubscribeParams>,

    action: Option<String>,
    code: Option<String>,
    msg: Option<String>,
    // conn_id: String,
    data: Option<RawValue>,
}

impl OkxWs {
    fn start_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        let mut ws = base::ws_connect(&self.url)?;

        if !self.config.key.is_empty() {
            let params = WsLoginParams::new(&self.config);
            ws.send(OpCode::Text, &sonic_rs::to_vec(&params)?)?;
            let (_header, data) = ws.receive()?;
            let rsp = sonic_rs::from_slice::<WsRsp>(data)?;
            if let Some(ref err_code) = rsp.code {
                if err_code != "0" {
                    return Err(Error::new(&format!("ws login fail {rsp:?}")));
                }
            }
        }

        assert!(!self.subscribes.args.is_empty(), "{}", self.inst_type);
        ws.send(OpCode::Text, &sonic_rs::to_vec(&self.subscribes)?)?;
        // if subsribes.len() == 1, should convert vec! to a map
        let subsribes = &self.subscribes;
        let mut subribes_success = vec![false; subsribes.args.len()];
        for _ in 0..subsribes.args.len() {
            let (_header, data) = ws.receive()?;
            let rsp = sonic_rs::from_slice::<WsRsp>(data)?;
            if rsp.code.is_some() {
                return Err(Error::new(&format!("{rsp:?} {subsribes:?}")));
            }
            let arg = rsp.arg.unwrap();
            if let Some(idx) = subsribes
                .args
                .iter()
                .position(|x| arg.inst_id == x.inst_id && arg.channel == x.channel)
            {
                subribes_success[idx] = true;
            }
        }
        if !(subribes_success.into_iter().all(|x| x)) {
            return Err(Error::new("okx ws subscribe fail"));
        }

        (callback)(self.inst_type.exchange());
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(
                self.inst_type.exchange(),
            ));
        }
        loop {
            let (header, data) = match ws.receive() {
                Ok(x) => x,
                Err(ws_tool::errors::WsError::IOError(ref err)) => {
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        // 不能给 okx ws 服务器发 Ping frame 否则可能 60012 报错服务器断开连接
                        // 但是ws私有频道发字符串ping会报错 Illegal request: ping
                        ws.send(OpCode::Ping, &[])?;
                        // ws.send(OpCode::Text, b"ping")?;
                        continue;
                    }
                    return Err(Error::new(&err.to_string()));
                }
                Err(err) => {
                    return Err(Error::new(&err.to_string()));
                }
            };
            let msg = std::str::from_utf8(data)?;
            let rsp = match header.code {
                OpCode::Text => {
                    if data == b"pong" {
                        continue;
                    }
                    sonic_rs::from_str::<WsRsp>(msg).expect(msg)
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
            if rsp.code.is_some() {
                return Err(Error::new(&format!("{msg} {subsribes:?}")));
            }
            let json = match rsp.data {
                Some(json) => json,
                None => continue,
            };
            let json = json.get();
            let channel = rsp.arg.unwrap().channel;
            match channel {
                Channel::Tickers => {
                    let rsp = from_str::<Vec<OkxTicker>>(json).expect(json);
                    if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                        for each in rsp {
                            cb(each.into());
                        }
                    }
                }
                Channel::MarkPrice => {
                    let rsp = from_str::<Vec<OkxMarkPrice>>(json).expect(json);
                    if let Some(cb) = self.callbacks.on_mark_price.as_mut() {
                        for each in rsp {
                            cb(each.into());
                        }
                    }
                }
                Channel::FundingRate => {
                    let rsp = from_str::<Vec<OkxFundingRate>>(json).expect(json);
                    if let Some(cb) = self.callbacks.on_funding.as_mut() {
                        for each in rsp {
                            cb(each.inner.into());
                        }
                    }
                }
                Channel::Trades => {
                    let rsp = sonic_rs::from_str::<Vec<TradeWs>>(json).expect(json);
                    if let Some(cb) = self.callbacks.on_trade.as_mut() {
                        for each in rsp {
                            cb(each.into());
                        }
                    }
                }
                Channel::Orders => {
                    let rsp = sonic_rs::from_str::<Vec<OkxOrder>>(json).expect(json);
                    for each in rsp {
                        if let Some(cb) = self.callbacks.on_order.as_mut() {
                            cb(each.clone().into());
                        }
                        if let Some(cb) = self.callbacks.on_execution.as_mut() {
                            cb(each.execution());
                        }
                    }
                }
                Channel::Positions => {
                    let rsp = from_str::<Vec<OkxPosition>>(json).expect(json);
                    if let Some(cb) = self.callbacks.on_position.as_mut() {
                        for each in rsp {
                            cb(each.into());
                        }
                    }
                }
                Channel::Account => {
                    let r = from_str::<[BalanceRsp; 1]>(json).expect(json);
                    let [r] = r;
                    let r = r.account(self.inst_type);
                    if let Some(cb) = self.callbacks.on_account.as_mut() {
                        cb(BalanceWs {
                            total: r.balance,
                            available: Some(r.available_balance),
                        });
                    }
                }
                Channel::LiquidationWarning => {
                    error!("爆仓预警 json = {json}");
                    let r = from_str::<Vec<OkxPosition>>(json)?;
                    error!("爆仓预警 仓位 = {r:?}");
                }
                Channel::BalanceAndPosition => {
                    let r = from_str::<[WsBalAndPos; 1]>(json).expect(json);
                    let [r] = r;
                    log::info!("BalanceAndPosition {r:?}");
                    if let Some(cb) = self.callbacks.on_position.as_mut() {
                        for each in r.pos_data {
                            cb(each.into());
                        }
                    }
                }
                Channel::Books => {}
            };
        }
        Ok(())
    }
}

fn symbols_cvt(
    symbols: Vec<Symbol>,
    channel: Channel,
    inst_type: InstType,
) -> impl Iterator<Item = SubscribeParams> {
    symbols.into_iter().map(move |symbol| SubscribeParams {
        channel,
        inst_id: Some(InstId {
            family: symbol.into(),
            typ: inst_type,
        }),
        inst_type: Some(inst_type),
    })
}

impl ExchangeWsBase for OkxWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        self.callbacks.on_book_ticker = Some(callback);
        let args = symbols_cvt(symbols, Channel::Tickers, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_mark_price(&mut self, symbols: Vec<Symbol>, callback: OnMarkPrice) {
        self.callbacks.on_mark_price = Some(callback);
        let args = symbols_cvt(symbols, Channel::MarkPrice, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_funding(&mut self, symbols: Vec<Symbol>, callback: OnFunding) {
        self.callbacks.on_funding = Some(callback);
        let args = symbols_cvt(symbols, Channel::FundingRate, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_trades(&mut self, symbols: Vec<Symbol>, callback: OnTrades) {
        self.callbacks.on_trade = Some(callback);
        let args = symbols_cvt(symbols, Channel::Trades, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_execution(&mut self, symbols: Vec<Symbol>, callback: OnExecution) {
        self.callbacks.on_execution = Some(callback);
        let args = symbols_cvt(symbols, Channel::Orders, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_order(&mut self, symbols: Vec<Symbol>, callback: OnOrder) {
        self.callbacks.on_order = Some(callback);
        let args = symbols_cvt(symbols, Channel::Orders, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_position(&mut self, symbols: Vec<Symbol>, callback: OnPosition) {
        // let args = symbols_cvt(symbols, Channel::Positions, self.inst_type);
        // self.subscribes.args.extend(args);
        self.subscribes.args.push(SubscribeParams {
            channel: Channel::BalanceAndPosition,
            inst_id: None,
            inst_type: None,
        });
        let args = symbols_cvt(symbols, Channel::LiquidationWarning, self.inst_type);
        self.subscribes.args.extend(args);
        self.callbacks.on_position = Some(callback);
    }

    fn subscribe_account(&mut self, callback: OnAccount) {
        self.callbacks.on_account = Some(callback);
        self.subscribes.args.push(SubscribeParams {
            channel: Channel::Account,
            inst_id: None,
            inst_type: None,
        });
    }

    fn subscribe_connection_change(&mut self, callback: OnConnectionChange) {
        self.callbacks.on_connection_change = Some(callback);
    }

    // 每个连接 对于 订阅/取消订阅/登录 请求的总次数限制为 480 次/小时
    // 连接限制：1次/秒 (基于IP)
    fn run(&mut self, callback: OnConnectReady) {
        loop {
            if let Err(err) = self.start_ws_connection(&callback) {
                log::error!("error occurred on websocket connection: {err}");
            } else {
                log::info!("websocket connection closed");
            }
            if let Some(callback) = &mut self.callbacks.on_connection_change {
                callback(ex_core::WebsocketEvent::Disconnected(
                    self.inst_type.exchange(),
                ));
            }
            std::thread::sleep(base::WS_RECONNECT_INTERVAL);
        }
    }
}

pub struct OkxAsyncWs {
    config: ExConfig,
    inst_type: InstType,
    sub: Subscribe,
    local_order_books: FxHashMap<Symbol, LocalOrderBook>,
}

impl OkxAsyncWs {
    pub fn new(ex: Exchange, config: ExConfig) -> Self {
        Self {
            config,
            inst_type: ex.into(),
            sub: Subscribe::default(),
            local_order_books: FxHashMap::default(),
        }
    }
}

impl AsyncWs for OkxAsyncWs {
    fn exchange(&self) -> Exchange {
        self.inst_type.exchange()
    }

    fn ping_interval_second(&self) -> u64 {
        25
    }

    fn need_new_ping(&self) -> bool {
        true
    }

    fn need_reset_ping_on_msg(&self) -> bool {
        true
    }

    async fn new_ping(&mut self, r: &mut WsRead, w: &mut WsWrite) -> Result<(), Error> {
        log::debug!("okx send ping");
        w.send(OpCode::Ping, b"ping").await?;
        let (header, data) = r.receive().await?;
        let resp = std::str::from_utf8(data)?;
        log::debug!("okx receive {header:?} {resp}");
        if resp != "pong" && resp != "ping" {
            return Err(common::err!(
                "okx ping error, expect ping/pong, but got {resp}"
            ));
        }
        Ok(())
    }

    fn ws_uri(&self) -> ws_tool::http::Uri {
        ok_ws_uri(&self.config.key, self.config.is_testnet)
    }

    // The current WebSocket endpoint does not support subscribing to public channels
    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        let mut args = Vec::new();
        let s = &sub.symbols;
        let inst_type = self.inst_type;
        if sub.book_ticker_cb.is_some() {
            args.extend(symbols_cvt(s.clone(), Channel::Tickers, inst_type));
        }
        if sub.depth_cb.is_some() {
            args.extend(symbols_cvt(s.clone(), Channel::Books, inst_type));
        }
        if sub.mark_price_cb.is_some() {
            args.extend(symbols_cvt(s.clone(), Channel::MarkPrice, inst_type));
        }
        if sub.funding_rate_cb.is_some() {
            args.extend(symbols_cvt(s.clone(), Channel::FundingRate, inst_type));
        }
        if sub.order_update_cb.is_some() {
            // TODO okx 订单频道支持全部交易对
            args.extend(symbols_cvt(s.clone(), Channel::Orders, inst_type));
        }
        if sub.pos_update_cb.is_some() {
            // TODO okx 仓位频道支持全部交易对
            args.extend(symbols_cvt(s.clone(), Channel::Positions, inst_type));
        }

        if !self.config.key.is_empty() {
            let params = WsLoginParams::new(&self.config);
            w.send(OpCode::Text, &sonic_rs::to_vec(&params)?).await?;
            let (_header, data) = r.receive().await?;
            let rsp = sonic_rs::from_slice::<WsRsp>(data)?;
            if let Some(ref err_code) = rsp.code {
                if err_code != "0" {
                    return Err(Error::new(&format!("ws login fail {rsp:?}")));
                }
            }
        }

        let payload = WsReq {
            op: if sub_or_unsub {
                WsEvent::Subscribe
            } else {
                WsEvent::Unsubscribe
            },
            args,
        };
        w.send(OpCode::Text, &sonic_rs::to_vec(&payload)?).await?;
        let mut subribes_success = vec![false; payload.args.len()];
        for _ in 0..payload.args.len() {
            let (_header, data) = r.receive().await?;
            let rsp = sonic_rs::from_slice::<WsRsp>(data)?;
            if rsp.code.is_some() {
                return Err(Error::new(&format!("{rsp:?} {payload:?}")));
            }
            let arg = rsp.arg.unwrap();
            if let Some(idx) = payload
                .args
                .iter()
                .position(|x| arg.inst_id == x.inst_id && arg.channel == x.channel)
            {
                subribes_success[idx] = true;
            }
        }
        if !(subribes_success.into_iter().all(|x| x)) {
            return Err(Error::new("okx ws subscribe fail"));
        }

        self.sub = sub;
        Ok(())
    }

    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        if msg == b"pong" {
            return Ok(None);
        }
        let rsp = sonic_rs::from_slice::<WsRsp>(msg)?;
        let (channel, inst_id, json) = match (rsp.arg, rsp.data) {
            (Some(arg), Some(json)) => (arg.channel, arg.inst_id, json),
            _ => return Ok(None),
        };
        let json = json.get();
        let mut msg_time = None;
        match channel {
            Channel::Tickers => {
                let rsp = from_str::<Vec<OkxTicker>>(json).expect(json);
                if let Some(cb) = self.sub.book_ticker_cb.as_mut() {
                    match cb {
                        BooktickerCallback::Sync(cb) => {
                            for each in rsp {
                                msg_time = Some(each.ts / 1000);
                                cb(each.into());
                            }
                        }
                        BooktickerCallback::Async(cb) => {
                            for each in rsp {
                                msg_time = Some(each.ts / 1000);
                                cb(each.into()).await;
                            }
                        }
                    }
                }
            }
            Channel::MarkPrice => {
                let rsp = from_str::<Vec<OkxMarkPrice>>(json).expect(json);
                if let Some(cb) = self.sub.mark_price_cb.as_ref() {
                    for each in rsp {
                        msg_time = Some(each.ts / 1000);
                        cb(each.into()).await;
                    }
                }
            }
            Channel::FundingRate => {
                let rsp = from_str::<Vec<OkxFundingRate>>(json).expect(json);
                if let Some(cb) = self.sub.funding_rate_cb.as_ref() {
                    for each in rsp {
                        msg_time = Some(each.ts / 1000);
                        cb(each.inner.into()).await;
                    }
                }
            }
            Channel::Trades => {
                let _rsp = sonic_rs::from_str::<Vec<TradeWs>>(json).expect(json);
            }
            Channel::Orders => {
                let rsp = sonic_rs::from_str::<Vec<OkxOrder>>(json).expect(json);
                if let Some(cb) = self.sub.order_update_cb.as_mut() {
                    match cb {
                        OrderCallback::Sync(cb) => {
                            for each in rsp {
                                msg_time = Some(each.u_time / 1000);
                                cb(each.clone().into());
                            }
                        }
                        OrderCallback::Async(cb) => {
                            for each in rsp {
                                msg_time = Some(each.u_time / 1000);
                                cb(each.clone().into()).await;
                            }
                        }
                    }
                }
            }
            Channel::Positions => {
                let rsp = from_str::<Vec<OkxPosition>>(json).expect(json);
                if let Some(cb) = self.sub.pos_update_cb.as_ref() {
                    for each in rsp {
                        msg_time = Some(each.u_time / 1000);
                        cb(each.into()).await;
                    }
                }
            }
            Channel::Books => {
                let action = rsp.action.ok_or_else(|| Error::new("action is none"))?;
                if let Some(cb) = self.sub.depth_cb.as_ref() {
                    let data = from_str::<[DepthUpdateRsp; 1]>(json).expect(json);
                    let [data] = data;
                    let symbol = inst_id
                        .ok_or_else(|| Error::new("symbol is none"))?
                        .family
                        .0;
                    let local_order_book =
                        self.local_order_books.entry(symbol.clone()).or_default();
                    msg_time = Some(data.ts / 1000);

                    match local_order_book.update(&action, data, self.inst_type.exchange(), symbol)
                    {
                        Ok(Some(ob)) => {
                            cb(ob).await;
                        }
                        Ok(None) => {}
                        Err(err) => {
                            // resubscribe
                            return Err(err);
                        }
                    }
                }
            }
            _ => unreachable!("{:?}", channel),
        };
        Ok(msg_time)
    }

    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        let mut prev_sub = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev_sub);
        prev_sub
    }
}
