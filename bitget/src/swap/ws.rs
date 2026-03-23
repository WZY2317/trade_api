use common::{err, Error};
use rustc_hash::{FxHashMap, FxHashSet};
use sonic_rs::from_str;
use std::collections::HashSet;
use ws_tool::frame::OpCode;

use super::{model::ProductType, prelude::*, BgSymbol};
use crate::profile::{bg_ws_url, BgWsKind};
use crate::swap::{
    model::{
        BgPosSide, BgPosition, MgnMode, OrderDetailWs, PosMode, TickerRsp, TradeRsp, TradeSide,
    },
    DepthRsp, PlanOrderWs,
};
use ex_core::*;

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
    uta_subscribes: UtaWsSubRequest,
    inst_type: ProductType,
}

impl Default for BitgetSwapWs {
    fn default() -> Self {
        Self::new(Default::default())
    }
}

pub fn ws_uri(config: &ExConfig, use_private: bool) -> ws_tool::http::Uri {
    let kind = if use_private {
        BgWsKind::Private
    } else {
        BgWsKind::Public
    };
    bg_ws_url(config, kind).parse().unwrap()
}

impl BitgetSwapWs {
    pub fn new(config: ExConfig) -> Self {
        let uri = ws_uri(&config, !config.key.is_empty());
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
            uta_subscribes: UtaWsSubRequest {
                op: WsEvent::Subscribe,
                args: FxHashSet::default(),
            },
            inst_type,
        }
    }

    pub fn start_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        if self.config.is_unified {
            return self.start_uta_ws_connection(callback);
        }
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

    fn start_uta_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        if self.uta_subscribes.args.is_empty() {
            return Err(err!("no unified subscription"));
        }
        if !self.subscribes.args.is_empty() {
            return Err(err!("unified public websocket is not implemented"));
        }

        let mut ws = ws_connect(&self.uri)?;
        log::info!("websocket connected");

        if !self.config.key.is_empty() {
            let login_req = LoginReq::new(&self.config);
            ws.send(OpCode::Text, &sonic_rs::to_vec(&login_req)?)?;
            let (_header, data) = ws.receive()?;
            let rsp = sonic_rs::from_slice::<UtaWsRsp>(data)?;
            if rsp
                .code
                .as_deref()
                .is_some_and(|code| !code.is_empty() && code != "0")
            {
                return Err(Error::new(&format!("ws login fail {rsp:?}")));
            }
        }

        let subscribes = self
            .uta_subscribes
            .args
            .iter()
            .collect::<Vec<_>>()
            .chunks(30)
            .map(|args| UtaWsSubRequest {
                args: args.iter().copied().cloned().collect(),
                ..self.uta_subscribes.clone()
            })
            .collect::<Vec<_>>();

        for req in subscribes {
            log::debug!("bitget uta ws is about to send subscribe {:?}", req.args);
            ws.send(OpCode::Text, &sonic_rs::to_vec(&req)?)?;

            let mut unacked_args = req.args.iter().collect::<HashSet<_>>();
            while !unacked_args.is_empty() {
                let response = loop {
                    let (_, raw_data) = ws.receive()?;
                    let recv_msg = sonic_rs::from_slice::<UtaWsRsp>(raw_data).map_err(|e| {
                        err!("fail to deserialize uta ws msg while waiting for subscribe response: {e}")
                    })?;
                    if let Some(ref evt) = recv_msg.event {
                        if matches!(evt, WsEvent::Subscribe) {
                            break recv_msg;
                        }
                    }
                };

                if response
                    .code
                    .as_deref()
                    .is_some_and(|code| !code.is_empty() && code != "0")
                {
                    return Err(err!("subscribes fail {response:?}"));
                }

                let arg = response
                    .arg
                    .ok_or_else(|| err!("missing arg in ws response"))?;
                match unacked_args.take(&arg) {
                    Some(_) => log::debug!("bitget uta ws {arg:?} subscribe success"),
                    None => {
                        return Err(err!(
                            "unexpected arg {arg:?} in ws response, expected one of {unacked_args:?}"
                        ));
                    }
                }
            }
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
                Err(err) => return Err(Error::new(&err.to_string())),
            };
            match header.code {
                OpCode::Text => {
                    if data == b"pong" {
                        continue;
                    }
                    self.handle_uta_sync_msg(std::str::from_utf8(data)?)?;
                }
                OpCode::Ping => {
                    ws.send(OpCode::Pong, &[])?;
                    continue;
                }
                OpCode::Close => break,
                _ => continue,
            }
            let now = common::time();
            if now - last_ping_time > 30 {
                ws.send(OpCode::Text, b"ping")?;
                last_ping_time = now;
            }
        }
        todo!()
    }

    fn handle_uta_sync_msg(&mut self, msg: &str) -> Result<(), Error> {
        let rsp = sonic_rs::from_str::<UtaWsRsp>(msg)?;
        if rsp
            .code
            .as_deref()
            .is_some_and(|code| !code.is_empty() && code != "0")
        {
            return Err(Error::new(msg));
        }
        let Some(arg) = rsp.arg else {
            return Ok(());
        };
        let Some(data) = rsp.data else {
            return Ok(());
        };
        let json = data.get();
        match arg.topic {
            UtaTopic::Account => {
                let rsp = sonic_rs::from_str::<Vec<UtaAccountWs>>(json)?;
                if let Some(cb) = self.callbacks.on_account.as_mut() {
                    for each in rsp {
                        cb(each.into());
                    }
                }
            }
            UtaTopic::Position => {
                let rsp = sonic_rs::from_str::<Vec<UtaPositionWs>>(json)?;
                if let Some(cb) = self.callbacks.on_position.as_mut() {
                    for each in rsp {
                        cb(each.into());
                    }
                }
            }
            UtaTopic::Order => {
                let rsp = sonic_rs::from_str::<Vec<UtaOrderWs>>(json)?;
                for each in rsp {
                    let order = each.to_order();
                    if let Some(cb) = self.callbacks.on_execution.as_mut() {
                        cb(each.to_execution());
                    }
                    if let Some(cb) = self.callbacks.on_order.as_mut() {
                        cb(order);
                    }
                }
            }
        }
        Ok(())
    }
}

impl ExchangeWsBase for BitgetSwapWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        self.callbacks.on_book_ticker = Some(callback);

        if self.config.is_unified {
            self.subscribes
                .args
                .extend(symbols_cvt(symbols, Channel::Books1, self.inst_type));
            return;
        }
        let args = symbols_cvt(symbols, Channel::Books1, self.inst_type);
        self.subscribes.args.extend(args);

        // let args = symbols_cvt(symbols, Channel::Ticker, self.inst_type);
        // self.subscribes.args.extend(args);
    }

    fn subscribe_mark_price(&mut self, symbols: Vec<Symbol>, callback: OnMarkPrice) {
        self.callbacks.on_mark_price = Some(callback);
        if self.config.is_unified {
            self.subscribes
                .args
                .extend(symbols_cvt(symbols, Channel::Ticker, self.inst_type));
            return;
        }
        let args = symbols_cvt(symbols, Channel::Ticker, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_funding(&mut self, symbols: Vec<Symbol>, callback: OnFunding) {
        self.callbacks.on_funding = Some(callback);
        if self.config.is_unified {
            self.subscribes
                .args
                .extend(symbols_cvt(symbols, Channel::Ticker, self.inst_type));
            return;
        }
        let args = symbols_cvt(symbols, Channel::Ticker, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_trades(&mut self, symbols: Vec<Symbol>, callback: OnTrades) {
        self.callbacks.on_trade = Some(callback);
        if self.config.is_unified {
            self.subscribes
                .args
                .extend(symbols_cvt(symbols, Channel::Trade, self.inst_type));
            return;
        }
        let args = symbols_cvt(symbols, Channel::Trade, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_execution(&mut self, symbols: Vec<Symbol>, callback: OnExecution) {
        self.callbacks.on_execution = Some(callback);
        if self.config.is_unified {
            self.uta_subscribes.args.insert(UtaSubscribeArg::order());
            return;
        }
        let args = symbols_cvt(symbols, Channel::Orders, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_order(&mut self, symbols: Vec<Symbol>, callback: OnOrder) {
        self.callbacks.on_order = Some(callback);
        if self.config.is_unified {
            self.uta_subscribes.args.insert(UtaSubscribeArg::order());
            return;
        }
        let args = symbols_cvt(symbols, Channel::Orders, self.inst_type);
        self.subscribes.args.extend(args);
    }

    fn subscribe_position(&mut self, symbols: Vec<Symbol>, callback: OnPosition) {
        self.callbacks.on_position = Some(callback);
        if self.config.is_unified {
            self.uta_subscribes.args.insert(UtaSubscribeArg::position());
            return;
        }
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

    fn subscribe_account(&mut self, callback: OnAccount) {
        self.callbacks.on_account = Some(callback);
        if self.config.is_unified {
            self.uta_subscribes.args.insert(UtaSubscribeArg::account());
        }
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

#[derive(Serialize, Deserialize, Default, PartialEq, Eq, Hash, Debug, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum UtaTopic {
    #[default]
    Account,
    Position,
    Order,
}

#[derive(Serialize, Deserialize, Default, PartialEq, Eq, Hash, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UtaSubscribeArg {
    pub inst_type: String,
    pub topic: UtaTopic,
}

impl UtaSubscribeArg {
    fn account() -> Self {
        Self {
            inst_type: "UTA".to_string(),
            topic: UtaTopic::Account,
        }
    }

    fn position() -> Self {
        Self {
            inst_type: "UTA".to_string(),
            topic: UtaTopic::Position,
        }
    }

    fn order() -> Self {
        Self {
            inst_type: "UTA".to_string(),
            topic: UtaTopic::Order,
        }
    }
}

#[derive(Serialize, Debug, Clone)]
pub struct UtaWsSubRequest {
    pub(crate) op: WsEvent,
    pub(crate) args: FxHashSet<UtaSubscribeArg>,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub struct UtaWsRsp {
    pub(crate) event: Option<WsEvent>,
    pub(crate) arg: Option<UtaSubscribeArg>,
    pub(crate) code: Option<String>,
    pub(crate) msg: Option<String>,
    pub(crate) data: Option<RawValue>,
}

#[derive(Deserialize, Debug, Clone)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
struct UtaCoinWs {
    available: Decimal,
    locked: Decimal,
    coin: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
struct UtaAccountWs {
    total_equity: Decimal,
    coin: Vec<UtaCoinWs>,
}

impl From<UtaAccountWs> for BalanceWs {
    fn from(value: UtaAccountWs) -> Self {
        let available = value
            .coin
            .iter()
            .find(|coin| coin.coin.eq_ignore_ascii_case(USDT))
            .map(|coin| coin.available);
        Self {
            total: value.total_equity,
            available,
        }
    }
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
#[serde(rename_all = "camelCase")]
struct UtaPositionWs {
    symbol: BgSymbol,
    #[serde(deserialize_with = "common::serde_aux::de_from_str")]
    leverage: u8,
    available: Decimal,
    liq_price: Decimal,
    margin_mode: MgnMode,
    unrealised_pnl: Decimal,
    mark_price: Decimal,
    avg_price: Decimal,
    margin_coin: String,
    frozen: Decimal,
    margin_size: Decimal,
    size: Decimal,
    pos_side: BgPosSide,
    hold_mode: PosMode,
}

impl From<UtaPositionWs> for Position {
    fn from(value: UtaPositionWs) -> Self {
        let prefix_mul = value.symbol.prefix_mul;
        let position_amt = value.available + value.frozen;
        Position {
            exchange: EXCHANGE,
            symbol: value.symbol.into(),
            position_side: match value.hold_mode {
                PosMode::Hedge => value.pos_side.to_pos_side(position_amt.is_sign_positive()),
                PosMode::OneWay => value.pos_side.to_pos_side(position_amt.is_sign_positive()),
            },
            leverage: value.leverage,
            entry_price: prefix_mul.price2base(value.avg_price),
            position_amt: prefix_mul.qty2base(position_amt),
            unrealized_profit: value.unrealised_pnl,
            maint_margin: value.margin_size,
            isolated: matches!(value.margin_mode, MgnMode::Isolated),
            mark_price: prefix_mul.price2base(value.mark_price),
            liq_price: Some(prefix_mul.price2base(value.liq_price)),
            adl: 0,
            initial_margin: value.margin_size,
            ..Default::default()
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
enum UtaOrderState {
    Live,
    New,
    PartiallyFilled,
    Filled,
    Cancelled,
}

impl From<UtaOrderState> for OrderState {
    fn from(value: UtaOrderState) -> Self {
        match value {
            UtaOrderState::Live | UtaOrderState::New => Self::New,
            UtaOrderState::PartiallyFilled => Self::PartiallyFilled,
            UtaOrderState::Filled => Self::Filled,
            UtaOrderState::Cancelled => Self::Cancelled,
        }
    }
}

impl From<UtaOrderState> for ExecutionType {
    fn from(value: UtaOrderState) -> Self {
        match value {
            UtaOrderState::Live | UtaOrderState::New => Self::New,
            UtaOrderState::PartiallyFilled | UtaOrderState::Filled => Self::Trade,
            UtaOrderState::Cancelled => Self::Canceled,
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
enum UtaTimeInForce {
    Ioc,
    Fok,
    Gtc,
    PostOnly,
}

impl From<UtaTimeInForce> for TimeInForce {
    fn from(value: UtaTimeInForce) -> Self {
        match value {
            UtaTimeInForce::Ioc => Self::IOC,
            UtaTimeInForce::Fok => Self::FOK,
            UtaTimeInForce::Gtc => Self::GTC,
            UtaTimeInForce::PostOnly => Self::MakerOnly,
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
struct UtaFeeDetail {
    fee_coin: Option<String>,
    fee: Option<Decimal>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
struct UtaOrderWs {
    symbol: BgSymbol,
    order_id: String,
    client_oid: String,
    price: Decimal,
    qty: Decimal,
    hold_side: BgPosSide,
    trade_side: TradeSide,
    order_type: OrderType,
    time_in_force: UtaTimeInForce,
    reduce_only: String,
    cum_exec_qty: Decimal,
    avg_price: Decimal,
    total_profit: Decimal,
    order_status: UtaOrderState,
    fee_detail: Vec<UtaFeeDetail>,
    created_time: u64,
    updated_time: u64,
}

impl UtaOrderWs {
    fn to_order(&self) -> Order {
        let prefix_mul = self.symbol.prefix_mul;
        Order {
            exchange: EXCHANGE,
            symbol: self.symbol.clone().into(),
            side: uta_trade_side_to_side(self.trade_side.clone(), self.hold_side),
            price: Some(prefix_mul.price2base(self.price)),
            amount: prefix_mul.qty2base(self.qty),
            position_side: self.hold_side.to_pos_side(self.qty.is_sign_positive()),
            reduce_only: self.reduce_only.eq_ignore_ascii_case("yes"),
            typ: self.order_type,
            time_in_force: self.time_in_force.clone().into(),
            order_id: self.order_id.clone(),
            custom_order_id: Some(self.client_oid.clone()),
            state: self.order_status.clone().into(),
            filled_amount: prefix_mul.qty2base(self.cum_exec_qty),
            avg_price: prefix_mul.price2base(self.avg_price),
            fee: self.fee_detail.iter().filter_map(|v| v.fee).sum(),
            pnl: self.total_profit,
            fee_ccy: self
                .fee_detail
                .iter()
                .find_map(|v| v.fee_coin.clone())
                .unwrap_or_default(),
            posted_ns: self.created_time as i64 * 1_000_000,
            tick_ns: self.updated_time as i64 * 1_000_000,
            ..Default::default()
        }
    }

    fn to_execution(&self) -> Execution {
        let prefix_mul = self.symbol.prefix_mul;
        Execution {
            time_ms: self.created_time,
            local_time_ms: self.updated_time,
            exchange: EXCHANGE,
            symbol: self.symbol.clone().into(),
            execution_type: self.order_status.clone().into(),
            last_price: prefix_mul.price2base(self.avg_price),
            last_amount: prefix_mul.qty2base(self.cum_exec_qty),
            order_id: self.order_id.clone(),
            custom_order_id: self.client_oid.clone(),
            filled_amount: prefix_mul.qty2base(self.cum_exec_qty),
            average_price: prefix_mul.price2base(self.avg_price),
            fee: self
                .fee_detail
                .iter()
                .find_map(|v| match (v.fee, v.fee_coin.clone()) {
                    (Some(fee), Some(fee_ccy)) => Some(Fee { fee, fee_ccy }),
                    _ => None,
                }),
        }
    }
}

fn uta_trade_side_to_side(trade_side: TradeSide, pos_side: BgPosSide) -> Side {
    match trade_side {
        TradeSide::open => match pos_side {
            BgPosSide::Long => Side::Buy,
            BgPosSide::Short => Side::Sell,
            BgPosSide::Net => Side::Buy,
        },
        TradeSide::close => match pos_side {
            BgPosSide::Long => Side::Sell,
            BgPosSide::Short => Side::Buy,
            BgPosSide::Net => Side::Sell,
        },
        TradeSide::buy_single
        | TradeSide::reduce_close_short
        | TradeSide::offset_close_short
        | TradeSide::burst_close_short
        | TradeSide::delivery_close_short => Side::Buy,
        TradeSide::sell_single
        | TradeSide::reduce_close_long
        | TradeSide::offset_close_long
        | TradeSide::burst_close_long
        | TradeSide::delivery_close_long => Side::Sell,
    }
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
        ws_uri(&self.config, !self.config.key.is_empty())
    }

    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        if self.config.is_unified {
            return self.subscribe_uta(sub, sub_or_unsub, r, w).await;
        }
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
        if self.config.is_unified {
            return self.on_uta_msg(msg).await;
        }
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

impl BgSwapAsyncWs {
    async fn subscribe_uta(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        if sub.book_ticker_cb.is_some()
            || sub.mark_price_cb.is_some()
            || sub.funding_rate_cb.is_some()
            || sub.single_trade_update_cb.is_some()
        {
            return Err(err!("unified public websocket is not implemented"));
        }

        let mut args = FxHashSet::default();
        if sub.order_update_cb.is_some() {
            args.insert(UtaSubscribeArg::order());
        }
        if sub.pos_update_cb.is_some() {
            args.insert(UtaSubscribeArg::position());
        }
        if args.is_empty() {
            return Err(err!("no unified subscription"));
        }

        let params = UtaWsSubRequest {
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
            let rsp = sonic_rs::from_slice::<UtaWsRsp>(data)?;
            if rsp
                .code
                .as_deref()
                .is_some_and(|code| !code.is_empty() && code != "0")
            {
                return Err(Error::new(&format!("ws login fail {rsp:?}")));
            }
        }

        let subscribes = params
            .args
            .iter()
            .collect::<Vec<_>>()
            .chunks(30)
            .map(|args| UtaWsSubRequest {
                args: args.iter().copied().cloned().collect(),
                ..params.clone()
            })
            .collect::<Vec<_>>();

        for req in subscribes {
            log::debug!("bitget uta ws is about to send subscribe {:?}", req.args);
            w.send(OpCode::Text, &sonic_rs::to_vec(&req)?).await?;

            let mut unacked_args = req.args.iter().collect::<HashSet<_>>();
            while !unacked_args.is_empty() {
                let response = loop {
                    let (_, raw_data) = r.receive().await?;
                    let recv_msg = sonic_rs::from_slice::<UtaWsRsp>(raw_data).map_err(|e| {
                        err!("fail to deserialize uta ws msg while waiting for subscribe response: {e}")
                    })?;
                    if let Some(ref evt) = recv_msg.event {
                        if matches!(evt, WsEvent::Subscribe) {
                            break recv_msg;
                        }
                    }
                };
                if response
                    .code
                    .as_deref()
                    .is_some_and(|code| !code.is_empty() && code != "0")
                {
                    return Err(err!("subscribes fail {response:?}"));
                }
                let arg = response
                    .arg
                    .ok_or_else(|| err!("missing arg in ws response"))?;
                match unacked_args.take(&arg) {
                    Some(_) => log::debug!("bitget uta ws {arg:?} subscribe success"),
                    None => {
                        return Err(err!(
                            "unexpected arg {arg:?} in ws response, expected one of {unacked_args:?}"
                        ));
                    }
                }
            }
        }

        self.sub = sub;
        Ok(())
    }

    async fn on_uta_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        if msg == b"pong" {
            return Ok(None);
        }
        let rsp = sonic_rs::from_slice::<UtaWsRsp>(msg)?;
        if rsp
            .code
            .as_deref()
            .is_some_and(|code| !code.is_empty() && code != "0")
        {
            return Err(Error::new(&format!("{rsp:?}")));
        }
        let Some(arg) = rsp.arg else {
            return Ok(None);
        };
        let Some(data) = rsp.data else {
            return Ok(None);
        };
        let json = data.get();
        let ts = match arg.topic {
            UtaTopic::Account => common::time_ms(),
            UtaTopic::Position => {
                let rsp = sonic_rs::from_str::<Vec<UtaPositionWs>>(json)?;
                if let Some(cb) = self.sub.pos_update_cb.as_mut() {
                    for each in rsp {
                        cb(each.into()).await;
                    }
                }
                common::time_ms()
            }
            UtaTopic::Order => {
                let rsp = sonic_rs::from_str::<Vec<UtaOrderWs>>(json)?;
                if let Some(cb) = self.sub.order_update_cb.as_mut() {
                    match cb {
                        ex_core::OrderCallback::Sync(cb) => {
                            for each in rsp {
                                cb(each.to_order());
                            }
                        }
                        ex_core::OrderCallback::Async(cb) => {
                            for each in rsp {
                                cb(each.to_order()).await;
                            }
                        }
                    }
                }
                common::time_ms()
            }
        };
        Ok(Some(ts))
    }
}
