use std::collections::HashMap;

use common::Error;
use ex_core::{
    ws_connect, AsyncWs, Callbacks, ExConfig, Exchange, ExchangeWsBase, OnBookTicker,
    OnConnectReady, OnConnectionChange, OnFunding, OnMarkPrice, OnOrder, OnPlanOrder, OnPosition,
    OnTrades, Subscribe, Symbol, WsRead, WsWrite, WS_RECONNECT_INTERVAL,
};
use log::{debug, trace};
use rustc_hash::FxHashSet;
use sonic_rs::from_str;
use ws_tool::frame::OpCode;

use crate::{
    spot::model::TickerRsp,
    swap::{
        ws::{symbols_cvt, ws_uri, Channel, LoginReq, WsEvent, WsRsp, WsSubRequest},
        PlanOrderWs, ProductType,
    },
};

use super::{model::OrderUpdateRsp, rest::EXCHANGE};

pub struct BgSpotAsyncWs {
    config: ExConfig,
    inst_type: ProductType,
    sub: Subscribe,
}

impl BgSpotAsyncWs {
    pub fn new(_ex: Exchange, config: ExConfig) -> Self {
        Self {
            config,
            inst_type: ProductType::Spot,
            sub: Subscribe::default(),
        }
    }
}

impl AsyncWs for BgSpotAsyncWs {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    fn ws_uri(&self) -> ws_tool::http::Uri {
        ws_uri(&self.config, !self.config.key.is_empty())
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
        }
        // if sub.mark_price_cb.is_some() {
        //     args.extend(symbols_cvt(
        //         symbols.clone(),
        //         Channel::Ticker,
        //         self.inst_type,
        //     ));
        // }
        // if sub.funding_rate_cb.is_some() {
        //     args.extend(symbols_cvt(
        //         symbols.clone(),
        //         Channel::Ticker,
        //         self.inst_type,
        //     ));
        // }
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

        assert!(!params.args.is_empty());
        w.send(OpCode::Text, &sonic_rs::to_vec(&params)?).await?;
        let mut subscribes_success = vec![false; params.args.len()];
        for _ in 0..params.args.len() {
            let rsp = loop {
                let (_header, data) = r.receive().await?;
                if let Ok(x) = sonic_rs::from_slice::<WsRsp>(data) {
                    if let Some(ref evt) = x.event {
                        if matches!(evt, WsEvent::Subscribe) {
                            break x;
                        }
                    }
                }
            };
            if let Some(err_code) = rsp.code {
                if err_code != 0 {
                    return Err(Error::new(&format!("subscribes fail {rsp:?}")));
                }
            }
            let arg = rsp.arg.unwrap();
            if let Some(idx) = params.args.iter().position(|x| *x == arg) {
                if !subscribes_success[idx] {
                    subscribes_success[idx] = true;
                } else {
                    log::warn!("{idx} duplicate subscribe success");
                }
            }
        }

        assert!(
            subscribes_success.into_iter().all(|x| x),
            "{:?}",
            params.args,
        );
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
                let ts = rsp[0].ts / 1000;
                if let Some(cb) = self.sub.book_ticker_cb.as_mut() {
                    match cb {
                        ex_core::BooktickerCallback::Sync(cb) => {
                            for each in &rsp {
                                cb(each.into());
                            }
                        }
                        ex_core::BooktickerCallback::Async(cb) => {
                            for each in &rsp {
                                cb(each.into()).await;
                            }
                        }
                    };
                }
                ts
            }
            Channel::Orders => {
                let rsp = from_str::<Vec<OrderUpdateRsp>>(json)?;
                let ts = rsp[0].c_time / 1000;
                if let Some(cb) = self.sub.order_update_cb.as_mut() {
                    match cb {
                        ex_core::OrderCallback::Sync(cb) => {
                            for each in rsp {
                                cb(each.into());
                            }
                        }
                        ex_core::OrderCallback::Async(cb) => {
                            for each in rsp {
                                cb(each.into()).await;
                            }
                        }
                    };
                }
                ts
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
            _ => unimplemented!("{channel:?}"),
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

pub struct BitgetSpotWs {
    callbacks: Callbacks,
    uri: ws_tool::http::Uri,
    config: ExConfig,
    subscribes: WsSubRequest,
    inst_type: ProductType,
}

impl BitgetSpotWs {
    pub fn new(config: ExConfig) -> Self {
        let uri = ws_uri(&config, !config.key.is_empty());
        Self {
            callbacks: Callbacks::default(),
            uri,
            config,
            subscribes: WsSubRequest {
                op: WsEvent::Subscribe,
                args: FxHashSet::default(),
            },
            inst_type: ProductType::Spot,
        }
    }

    pub fn start_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        let mut ws = ws_connect(&self.uri)?;
        log::info!("{EXCHANGE:?} websocket connected");

        if !self.config.key.is_empty() {
            let login_req = LoginReq::new(&self.config);
            ws.send(OpCode::Text, &sonic_rs::to_vec(&login_req)?)
                .map_err(|e| common::err!("send login req fail {e}"))?;
            let (_header, data) = ws
                .receive()
                .map_err(|e| common::err!("receive login rsp fail {e}"))?;
            let rsp = sonic_rs::from_slice::<WsRsp>(data)?;
            if let Some(err_code) = rsp.code {
                if err_code != 0 {
                    return Err(Error::new(&format!("ws login fail {rsp:?}")));
                }
            }
            log::info!("{EXCHANGE:?} login success");
        }
        assert!(!self.subscribes.args.is_empty());
        debug!("{EXCHANGE:?} subscribe spot ws {:?}", self.subscribes.args);
        let channels = sonic_rs::to_vec(&self.subscribes)?;

        ws.send(OpCode::Text, &channels)
            .map_err(|e| common::err!("send subscribe req fail {e}"))?;

        let subsribes = &self.subscribes;
        let mut subs_success = subsribes
            .args
            .iter()
            .map(|arg| (arg.clone(), false))
            .collect::<HashMap<_, _>>();

        for _ in 0..subsribes.args.len() {
            let rsp = loop {
                // 如果 BONK 订阅错成 BONK 而没有订阅 1000BONK 这里会一直收不到 BONK 的订阅回报而 read timeout
                let (_header, data) = ws.receive().map_err(|e| {
                    common::err!(
                        "receive subscribe rsp fail {e}, currently not ok symbols: {:?}",
                        subs_success
                            .iter()
                            .filter_map(|(arg, ok)| if !ok { Some(arg.clone()) } else { None })
                            .collect::<Vec<_>>()
                    )
                })?;
                if let Ok(x) = sonic_rs::from_slice::<WsRsp>(data) {
                    if let Some(ref evt) = x.event {
                        if matches!(evt, WsEvent::Subscribe) {
                            break x;
                        }
                    }
                }
            };
            if let Some(err_code) = rsp.code {
                if err_code != 0 {
                    return Err(Error::new(&format!("subscribes fail {rsp:?}")));
                }
            }
            let arg = rsp.arg.unwrap();
            subs_success.entry(arg.clone()).and_modify(|x| *x = true);
            log::debug!("bitget ws {arg:?} subscribe success");
            // if let Some(idx) = subsribes.args.iter().position(|x| *x == arg) {
            //     log::info!("bitget ws {arg:?} subscribe success");
            //     if !subscribes_success[idx] {
            //         subscribes_success[idx] = true;
            //     } else {
            //         log::warn!("{idx} duplicate subscribe success");
            //     }
            // }
        }

        if !subs_success.values().all(|x| *x) {
            return Err(Error::new(&format!("subscribe fail: {subs_success:?}")));
        }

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
                return Err(Error::new(&format!("{msg} {subsribes:?}")));
            }
            let json = rsp.data.unwrap();
            let json = json.get();
            let subscribe_params = rsp.arg.unwrap();
            let channel = subscribe_params.channel;
            trace!("{channel:?} {json}");
            match channel {
                Channel::Books | Channel::Books1 | Channel::Books5 | Channel::Books50 => {}
                Channel::Ticker => {
                    let rsp = from_str::<Vec<TickerRsp>>(json).expect(json);
                    if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                        for each in &rsp {
                            cb(each.into());
                        }
                    }
                }
                Channel::Trade => {}
                Channel::Orders => {
                    let rsp = from_str::<Vec<OrderUpdateRsp>>(json).expect(json);
                    if let Some(cb) = self.callbacks.on_order.as_mut() {
                        for each in rsp {
                            cb(each.into());
                        }
                    }
                }
                Channel::Positions => {}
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

impl ExchangeWsBase for BitgetSpotWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        self.callbacks.on_book_ticker = Some(callback);
        let args = symbols_cvt(symbols, Channel::Ticker, self.inst_type);
        self.subscribes.args.extend(args);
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
