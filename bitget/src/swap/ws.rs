use common::{err, Error};
use rustc_hash::{FxHashMap, FxHashSet};
use sonic_rs::from_str;
use std::collections::HashSet;
use ws_tool::frame::OpCode;

use super::{model::ProductType, prelude::*, BgSymbol};
use crate::swap::{
    model::{BgPosition, OrderDetailWs, TickerRsp, TradeRsp},
    DepthRsp, PlanOrderWs,
};
use ex_core::*;
const WS_URL: &str = "wss://ws.bitget.com/v2/ws";
const PUBLIC: &str = "public";
const PRIVATE: &str = "private";

/// copy from okx
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum WsEvent {
    Subscribe,
    Unsubscribe,
    Login,
    Error,
    // #[serde(rename = "channel-conn-count")]
    // ConnCount,
    // #[serde(rename = "channel-conn-count-error")]
    // ConnCountError,
}

pub struct BitgetSwapWs {
    callbacks: Callbacks,
    uri: ws_tool::http::Uri,
    config: ExConfig,
    subscribes: WsSubRequest,
    inst_type: ProductType,
}

impl Default for BitgetSwapWs {
    fn default() -> Self {
        Self::new(Default::default())
    }
}

// 应该改成如果只订阅公有频道返回 PUBLIC 只订阅私有频道返回 PRIVATE 否则报错
pub fn ws_uri(key_is_empty: bool) -> ws_tool::http::Uri {
    let path = if key_is_empty { PUBLIC } else { PRIVATE };
    format!("{WS_URL}/{path}").parse().unwrap()
}

impl BitgetSwapWs {
    pub fn new(config: ExConfig) -> Self {
        let uri = ws_uri(config.key.is_empty());
        let inst_type = if config.is_testnet {
            ProductType::SusdtFutures
        } else {
            ProductType::UsdtFutures
        };
        Self {
            callbacks: Callbacks::default(),
            uri,
            config,
            subscribes: WsSubRequest {
                op: WsEvent::Subscribe,
                args: FxHashSet::default(),
            },
            inst_type,
        }
    }

    pub fn start_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        if self.subscribes.args.is_empty() {
            return Err(err!("no subscription"));
        }

        let mut ws = ws_connect(&self.uri)?;
        log::info!("websocket connected");

        if !self.config.key.is_empty() {
            let login_req = LoginReq::new(&self.config);
            ws.send(OpCode::Text, &sonic_rs::to_vec(&login_req)?)?;
            let (_header, data) = ws.receive()?;
            let rsp = sonic_rs::from_slice::<WsRsp>(data)?;
            if let Some(err_code) = rsp.code {
                if err_code != 0 {
                    return Err(Error::new(&format!("ws login fail {rsp:?}")));
                }
            }
        }

        let mut send_subscribe = |req: WsSubRequest| -> Result<(), Error> {
            log::debug!(
                "bitget ws is about to send subscribe {:?}",
                req.args
                    .iter()
                    .map(|arg| (arg.channel, &arg.inst_id.inner))
                    .collect::<Vec<_>>()
            );
            let send_msg = sonic_rs::to_vec(&req)?;
            ws.send(OpCode::Text, &send_msg)?;

            let mut unacked_args = req.args.iter().collect::<HashSet<_>>();

            while !unacked_args.is_empty() {
                let response = loop {
                    let (_, raw_data) = ws.receive()?;

                    let recv_msg = sonic_rs::from_slice::<WsRsp>(raw_data).map_err(|e| {
                        err!("fail to deserialize ws msg while waiting for subscribe response: {e}")
                    })?;
                    if let Some(ref evt) = recv_msg.event {
                        if matches!(evt, WsEvent::Subscribe) {
                            break recv_msg;
                        }
                    }
                };
                if response
                    .code
                    .map(|err_code| err_code != 0)
                    .unwrap_or_default()
                {
                    return Err(err!("subscribes fail {response:?}"));
                }

                let arg = response
                    .arg
                    .ok_or_else(|| err!("missing arg in ws response"))?;

                match unacked_args.take(&arg) {
                    Some(_) => {
                        log::debug!("bitget ws {arg:?} subscribe success");
                    }
                    None => {
                        return Err(err!("unexpected arg {arg:?} in ws response, expected one of {unacked_args:?}"));
                    }
                }
            }

            Ok(())
        };

        let subscribes = self
            .subscribes
            .args
            .iter()
            .collect::<Vec<_>>()
            .chunks(30)
            .map(|args| WsSubRequest {
                args: args.iter().copied().cloned().collect(),
                ..self.subscribes
            })
            .collect::<Vec<_>>();

        for req in subscribes {
            send_subscribe(req)?;
        }

        // assert!(!self.subscribes.args.is_empty());
        // let channels = sonic_rs::to_vec(&self.subscribes)?;
        // ws.send(OpCode::Text, &channels)?;
        // let subsribes = &self.subscribes;
        // let mut subscribes_success = vec![false; subsribes.args.len()];
        // for _ in 0..subsribes.args.len() {
        //     let rsp = loop {
        //         // 如果 BONK 订阅错成 BONK 而没有订阅 1000BONK 这里会一直收不到 BONK 的订阅回报而 read timeout
        //         let (_header, data) = ws.receive()?;
        //         if let Ok(x) = sonic_rs::from_slice::<WsRsp>(data) {
        //             if let Some(ref evt) = x.event {
        //                 if matches!(evt, WsEvent::Subscribe) {
        //                     break x;
        //                 }
        //             }
        //         }
        //     };
        //     if let Some(err_code) = rsp.code {
        //         if err_code != 0 {
        //             return Err(Error::new(&format!("subscribes fail {rsp:?}")));
        //         }
        //     }
        //     let arg = rsp.arg.unwrap();
        //     if let Some(idx) = subsribes.args.iter().position(|x| *x == arg) {
        //         log::trace!("bitget ws {arg:?} subscribe success");
        //         if !subscribes_success[idx] {
        //             subscribes_success[idx] = true;
        //         } else {
        //             log::warn!("{idx} duplicate subscribe success");
        //         }
        //     }
        // }
        //
        // assert!(
        //     subscribes_success.into_iter().all(|x| x),
        //     "{:?}",
        //     subsribes.args,
        // );

        (callback)(EXCHANGE);
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(EXCHANGE));
        }
        let mut last_ping_time = common::time();
        loop {
            let (header, data) = match ws.receive() {
                Ok(x) => x,
                Err(ws_tool::errors::WsError::IOError(ref err)) => {
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        ws.send(OpCode::Text, b"ping")?;
                        last_ping_time = common::time();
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
                return Err(Error::new(&format!("{msg} {:?}", self.subscribes)));
            }
            let json = rsp.data.unwrap();
            let json = json.get();
            let subscribe_params = rsp.arg.unwrap();
            let channel = subscribe_params.channel;
            match channel {
                Channel::Books1 => {
                    let depth_list = match from_str::<Vec<DepthRsp>>(json) {
                        Ok(r) => r,
                        Err(e) => {
                            log::error!("fail to decode ws {channel:?}: {e}");
                            continue;
                        }
                    };
                    if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                        for each in &depth_list {
                            log::trace!("book depth: {each:?}");
                            cb(each
                                .clone()
                                .into_bookticker(subscribe_params.inst_id.clone().into()));
                        }
                    }
                }
                Channel::Ticker => {
                    let rsp = match from_str::<Vec<TickerRsp>>(json) {
                        Ok(r) => r,
                        Err(e) => {
                            log::error!("fail to decode ws {channel:?}: {e}");
                            continue;
                        }
                    };
                    // if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                    //     for each in &rsp {
                    //         cb(each.clone().into());
                    //     }
                    // }
                    if let Some(cb) = self.callbacks.on_mark_price.as_mut() {
                        for each in &rsp {
                            cb(each.clone().into());
                        }
                    }
                    if let Some(cb) = self.callbacks.on_funding.as_mut() {
                        for each in rsp {
                            cb(each.into());
                        }
                    }
                }
                Channel::Trade => {
                    let data = match sonic_rs::from_str::<Vec<TradeRsp>>(json) {
                        Ok(r) => r,
                        Err(e) => {
                            log::error!("fail to decode ws {channel:?}: {e}");
                            continue;
                        }
                    };
                    let symbol = Symbol::from(subscribe_params.inst_id);
                    if let Some(cb) = self.callbacks.on_trade.as_mut() {
                        for each in data {
                            cb(each.to_trade(symbol.clone()));
                        }
                    }
                }
                Channel::Orders => {
                    let rsp = match sonic_rs::from_str::<Vec<OrderDetailWs>>(json) {
                        Ok(r) => r,
                        Err(e) => {
                            log::error!("fail to decode ws {channel:?}: {e}");
                            continue;
                        }
                    };
                    let symbol = Symbol::from(subscribe_params.inst_id);
                    for each in rsp {
                        if let Some(cb) = self.callbacks.on_execution.as_mut() {
                            cb(each.to_execution(symbol.clone()));
                        }
                        if let Some(cb) = self.callbacks.on_order.as_mut() {
                            cb(each.to_order(symbol.clone()));
                        }
                    }
                }
                Channel::Positions => {
                    let rsp = match from_str::<Vec<BgPosition>>(json) {
                        Ok(r) => r,
                        Err(e) => {
                            log::error!("fail to decode ws {channel:?}: {e}");
                            continue;
                        }
                    };
                    if let Some(cb) = self.callbacks.on_position.as_mut() {
                        for each in rsp {
                            let mut position: Position = each.into();
                            position.symbol = subscribe_params.inst_id.clone().into();
                            cb(position);
                        }
                    }
                }
                Channel::OrdersAlgo => {
                    let rsp = match from_str::<Vec<PlanOrderWs>>(json) {
                        Ok(r) => r,
                        Err(e) => {
                            log::error!("fail to decode ws {channel:?}: {e}");
                            continue;
                        }
                    };
                    if let Some(cb) = self.callbacks.on_plan_order.as_mut() {
                        for each in rsp {
                            cb(Box::new(each.into()));
                        }
                    }
                }
            };
            let now = common::time();
            if now - last_ping_time > 30 {
                ws.send(OpCode::Text, b"ping")?;
                last_ping_time = now;
            }
        }
        todo!()
    }
}

impl ExchangeWsBase for BitgetSwapWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        self.callbacks.on_book_ticker = Some(callback);

        let args = symbols_cvt(symbols, Channel::Books1, self.inst_type);
        self.subscribes.args.extend(args);

        // let args = symbols_cvt(symbols, Channel::Ticker, self.inst_type);
        // self.subscribes.args.extend(args);
    }

    fn subscribe_mark_price(&mut self, symbols: Vec<Symbol>, callback: OnMarkPrice) {
        self.callbacks.on_mark_price = Some(callback);
        let args = symbols_cvt(symbols, Channel::Ticker, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_funding(&mut self, symbols: Vec<Symbol>, callback: OnFunding) {
        self.callbacks.on_funding = Some(callback);
        let args = symbols_cvt(symbols, Channel::Ticker, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_trades(&mut self, symbols: Vec<Symbol>, callback: OnTrades) {
        self.callbacks.on_trade = Some(callback);
        let args = symbols_cvt(symbols, Channel::Trade, self.inst_type);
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
        self.callbacks.on_position = Some(callback);
        let args = symbols_cvt(symbols, Channel::Positions, self.inst_type);
        self.subscribes.args.extend(args);
    }
    /// 计划委托订单频道订阅
    fn subscribe_plan_order(&mut self, symbols: Vec<Symbol>, callback: OnPlanOrder) {
        self.callbacks.on_plan_order = Some(callback);
        let args = symbols_cvt(symbols, Channel::OrdersAlgo, self.inst_type);
        self.subscribes.args.extend(args);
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
                callback(ex_core::WebsocketEvent::Disconnected(EXCHANGE));
            }
            std::thread::sleep(WS_RECONNECT_INTERVAL);
        }
    }
}

#[derive(Serialize, Deserialize, Default, PartialEq, Eq, Hash, Debug, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
pub enum Channel {
    #[default]
    Ticker,
    Trade,
    Orders,
    // 计划委托频道
    OrdersAlgo,
    Positions,
    Books1,
}

/// 如果 args 长度为 1 args 的类型需要从数组改成一个 Subscribe map 否则会订阅报错
#[derive(Serialize, Debug, Clone)]
pub struct WsSubRequest {
    pub(crate) op: WsEvent,
    pub(crate) args: FxHashSet<SubscribeArg>,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct WsRsp {
    pub(crate) event: Option<WsEvent>,
    pub(crate) arg: Option<SubscribeArg>,

    pub(crate) code: Option<u64>,
    pub(crate) msg: Option<String>,
    // conn_id: String,
    pub(crate) data: Option<RawValue>,
}

#[derive(Serialize, Deserialize, Default, PartialEq, Eq, Hash, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeArg {
    pub inst_type: ProductType,
    pub(crate) channel: Channel,
    pub inst_id: BgSymbol,
}

#[derive(Serialize, Debug)]
pub struct LoginReq {
    pub(crate) op: WsEvent,
    pub(crate) args: Vec<LoginArg>,
}

impl LoginReq {
    pub fn new(config: &ExConfig) -> Self {
        let time = common::time().to_string();
        let sign = rest_gen_sign(
            "GET",
            "",
            "/user/verify",
            "",
            "",
            &time,
            config.secret.as_bytes(),
        );
        Self {
            op: WsEvent::Login,
            args: vec![LoginArg {
                api_key: config.key.clone(),
                passphrase: config.passphrase.clone(),
                timestamp: time,
                sign,
            }],
        }
    }
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LoginArg {
    api_key: String,
    passphrase: String,
    timestamp: String,
    sign: String,
}

pub fn symbols_cvt(
    symbols: Vec<Symbol>,
    channel: Channel,
    inst_type: ProductType,
) -> impl Iterator<Item = SubscribeArg> {
    symbols.into_iter().map(move |symbol| SubscribeArg {
        channel,
        inst_id: BgSymbol::new(symbol, inst_type == ProductType::Spot),
        inst_type,
    })
}

pub struct BgSwapAsyncWs {
    config: ExConfig,
    inst_type: ProductType,
    sub: Subscribe,
    symbol_remote_times: FxHashMap<Symbol, u64>,
}

impl Default for BgSwapAsyncWs {
    fn default() -> Self {
        Self::new(EXCHANGE, Default::default())
    }
}

impl BgSwapAsyncWs {
    pub fn new(_ex: Exchange, config: ExConfig) -> Self {
        Self {
            config,
            inst_type: ProductType::UsdtFutures,
            sub: Subscribe::default(),
            symbol_remote_times: FxHashMap::default(),
        }
    }
}

impl AsyncWs for BgSwapAsyncWs {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    fn ws_uri(&self) -> ws_tool::http::Uri {
        ws_uri(self.config.key.is_empty())
    }

    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        let mut args = FxHashSet::default();
        let symbols = sub.symbols.clone();
        if sub.book_ticker_cb.is_some() {
            args.extend(symbols_cvt(
                symbols.clone(),
                Channel::Ticker,
                self.inst_type,
            ));

            args.extend(symbols_cvt(
                symbols.clone(),
                Channel::Books1,
                self.inst_type,
            ));
        }
        if sub.mark_price_cb.is_some() {
            args.extend(symbols_cvt(
                symbols.clone(),
                Channel::Ticker,
                self.inst_type,
            ));
        }
        if sub.funding_rate_cb.is_some() {
            args.extend(symbols_cvt(
                symbols.clone(),
                Channel::Ticker,
                self.inst_type,
            ));
        }

        if sub.order_update_cb.is_some() {
            args.extend(symbols_cvt(
                symbols.clone(),
                Channel::Orders,
                self.inst_type,
            ));
        }
        let params = WsSubRequest {
            op: if sub_or_unsub {
                WsEvent::Subscribe
            } else {
                WsEvent::Unsubscribe
            },
            args,
        };

        if !self.config.key.is_empty() {
            let login_req = LoginReq::new(&self.config);
            w.send(OpCode::Text, &sonic_rs::to_vec(&login_req)?).await?;
            let (_header, data) = r.receive().await?;
            let rsp = sonic_rs::from_slice::<WsRsp>(data)?;
            if let Some(err_code) = rsp.code {
                if err_code != 0 {
                    return Err(Error::new(&format!("ws login fail {rsp:?}")));
                }
            }
        }

        let subscribes = params
            .args
            .iter()
            .collect::<Vec<_>>()
            .chunks(30)
            .map(|args| WsSubRequest {
                args: args.iter().copied().cloned().collect(),
                ..params
            })
            .collect::<Vec<_>>();

        for req in subscribes {
            log::debug!(
                "bitget ws is about to send subscribe {:?}",
                req.args
                    .iter()
                    .map(|arg| (arg.channel, &arg.inst_id.inner))
                    .collect::<Vec<_>>()
            );
            let send_msg = sonic_rs::to_vec(&req)?;
            w.send(OpCode::Text, &send_msg).await?;

            let mut unacked_args = req.args.iter().collect::<HashSet<_>>();

            while !unacked_args.is_empty() {
                let response = loop {
                    let (_, raw_data) = r.receive().await?;

                    let recv_msg = sonic_rs::from_slice::<WsRsp>(raw_data).map_err(|e| {
                        err!("fail to deserialize ws msg while waiting for subscribe response: {e}")
                    })?;
                    if let Some(ref evt) = recv_msg.event {
                        if matches!(evt, WsEvent::Subscribe) {
                            break recv_msg;
                        }
                    }
                };
                if response
                    .code
                    .map(|err_code| err_code != 0)
                    .unwrap_or_default()
                {
                    return Err(err!("subscribes fail {response:?}"));
                }

                let arg = response
                    .arg
                    .ok_or_else(|| err!("missing arg in ws response"))?;

                match unacked_args.take(&arg) {
                    Some(_) => {
                        log::debug!("bitget ws {arg:?} subscribe success");
                    }
                    None => {
                        return Err(err!("unexpected arg {arg:?} in ws response, expected one of {unacked_args:?}"));
                    }
                }
            }
        }

        self.sub = sub;
        Ok(())
    }

    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        if msg == b"pong" {
            return Ok(None);
        }
        let rsp = sonic_rs::from_slice::<WsRsp>(msg)?;
        if rsp.code.is_some() {
            return Err(Error::new(&format!("{rsp:?}")));
        }
        let json = rsp.data.unwrap();
        let json = json.get();
        let subscribe_params = rsp.arg.unwrap();
        let channel = subscribe_params.channel;
        let ts = match channel {
            Channel::Ticker => {
                let rsp = from_str::<Vec<TickerRsp>>(json)?;
                let ts: u64 = rsp[0].ts / 1000;
                if let Some(cb) = self.sub.book_ticker_cb.as_mut() {
                    let symbol: Symbol = subscribe_params.inst_id.clone().into();
                    let last_remote_time = self.symbol_remote_times.entry(symbol).or_insert(0);

                    match cb {
                        ex_core::BooktickerCallback::Sync(cb) => {
                            for each in &rsp {
                                if each.ts < *last_remote_time {
                                    continue;
                                }

                                *last_remote_time = each.ts;
                                cb(each.clone().into());
                            }
                        }
                        ex_core::BooktickerCallback::Async(cb) => {
                            for each in &rsp {
                                if each.ts < *last_remote_time {
                                    continue;
                                }

                                *last_remote_time = each.ts;
                                cb(each.clone().into()).await;
                            }
                        }
                    };
                }
                if let Some(cb) = self.sub.mark_price_cb.as_mut() {
                    for each in &rsp {
                        cb(each.clone().into()).await;
                    }
                }
                if let Some(cb) = self.sub.funding_rate_cb.as_mut() {
                    for each in rsp {
                        cb(each.into()).await;
                    }
                }
                ts
            }
            Channel::Orders => {
                let rsp = sonic_rs::from_str::<Vec<OrderDetailWs>>(json)?;
                let symbol = Symbol::from(subscribe_params.inst_id);
                if let Some(cb) = self.sub.order_update_cb.as_mut() {
                    match cb {
                        ex_core::OrderCallback::Sync(cb) => {
                            for each in rsp {
                                cb(each.to_order(symbol.clone()));
                            }
                        }
                        ex_core::OrderCallback::Async(cb) => {
                            for each in rsp {
                                cb(each.to_order(symbol.clone())).await;
                            }
                        }
                    };
                }
                common::time_ms()
            }
            Channel::OrdersAlgo => {
                let rsp = from_str::<Vec<PlanOrderWs>>(json)?;
                if let Some(cb) = self.sub.plan_order_cb.as_mut() {
                    for each in rsp {
                        cb(Box::new(each.into())).await;
                    }
                }
                common::time_ms()
            }
            Channel::Books1 => {
                let depth_list = from_str::<Vec<DepthRsp>>(json)?;
                if let Some(cb) = self.sub.book_ticker_cb.as_mut() {
                    let symbol: Symbol = subscribe_params.inst_id.clone().into();
                    let last_remote_time =
                        self.symbol_remote_times.entry(symbol.clone()).or_insert(0);
                    match cb {
                        ex_core::BooktickerCallback::Sync(cb) => {
                            for each in &depth_list {
                                if each.timestamp_ms < *last_remote_time {
                                    continue;
                                }
                                *last_remote_time = each.timestamp_ms;
                                cb(each.clone().into_bookticker(symbol.clone()));
                            }
                        }
                        ex_core::BooktickerCallback::Async(cb) => {
                            for each in &depth_list {
                                if each.timestamp_ms < *last_remote_time {
                                    continue;
                                }
                                *last_remote_time = each.timestamp_ms;
                                cb(each.clone().into_bookticker(symbol.clone())).await;
                            }
                        }
                    };
                }
                common::time_ms()
            }
            Channel::Trade => {
                unimplemented!()
            }
            Channel::Positions => {
                unimplemented!()
            }
        };
        Ok(Some(ts))
    }

    async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        w.send(OpCode::Text, b"ping").await?;
        Ok(())
    }

    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        let mut prev_sub = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev_sub);
        prev_sub
    }
}
