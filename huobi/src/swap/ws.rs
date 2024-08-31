use crate::generate_unique_id;
use common::{time, Error};
use ex_core::*;
use log::{error, info};
use rustc_hash::FxHashMap;
use serde::de::DeserializeOwned;
use serde::Serialize;
use sonic_rs::Value;
use std::fmt::Debug;
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::thread;
use std::thread::sleep;
use ws_tool::{frame::OpCode, http::Uri};

use crate::swap::model::{AuthReq, AuthRsp, PriSubscribe, PubSubRsp, PubSubscribe, WsBboRsp};
use crate::swap::rest::EXCHANGE;

use super::model::{
    AccountHeartbeat, AccountRspWs, Channel, ContractCode, FundingRspWs, GeneralHeartbeat,
    LocalOrderBook, MarkPriceRspWs, OrdersRspWs, PriSubRsp,
};

const MARKET_URL: &str = "wss://api.hbdm.vn/linear-swap-ws";
const ORDER_URL: &str = "wss://api.hbdm.vn/linear-swap-notification";
const BASELINE_URL: &str = "wss://api.hbdm.vn/ws_index";

pub const MARKET: &str = "market";
pub const PUBLIC: &str = "public";
pub const FUNDING_RATE: &str = "funding_rate";
pub const MARK_PRICE: &str = "mark_price";
// pub const DETAIL: &str = "detail";
pub const BBO: &str = "bbo";
pub const ORDERS_CROSS: &str = "orders_cross";
pub const POSITIONS_CROSS: &str = "positions_cross";
pub const ACCOUNTS_CROSS: &str = "accounts_cross";
pub const DEPTH: &str = "depth";
pub const DEPTH_UPDATE_EX: &str = "depth.size_20.high_freq";

pub struct HuobiSwapWs {
    config: Arc<ExConfig>,
    callbacks: Callbacks,
    general_subs: Vec<PubSubscribe>,
    baseline_subs: Vec<PubSubscribe>,
    account_subs: Vec<PriSubscribe>,
}

impl HuobiSwapWs {
    pub fn new(config: ExConfig) -> Self {
        Self {
            config: Arc::new(config),
            general_subs: Vec::new(),
            baseline_subs: Vec::new(),
            account_subs: Vec::new(),
            callbacks: Callbacks::default(),
        }
    }
}

impl Default for HuobiSwapWs {
    fn default() -> Self {
        Self::new(ExConfig::default())
    }
}

pub trait SubRspSucceced {
    fn succeeded(&self) -> bool;
}

pub trait Pong {
    fn pong(&mut self) -> String;
}

pub struct WebSocketClient<Subs, SubRsp, Heartbeat> {
    address: Uri,
    subscribes: Vec<Subs>,
    phantom_response: std::marker::PhantomData<SubRsp>,
    phantom_ping: std::marker::PhantomData<Heartbeat>,
    cbs: Callbacks,
}

/// same as coinex
pub fn gzip_decompress(data: &[u8]) -> Result<Vec<u8>, Error> {
    use std::io::Read;
    let mut decoder = flate2::read::GzDecoder::new(data);
    let mut decompressed_data = Vec::new();
    decoder.read_to_end(&mut decompressed_data)?;
    Ok(decompressed_data)
}

impl<Subs, Rsp, Heartbeat> WebSocketClient<Subs, Rsp, Heartbeat>
where
    Subs: Serialize + Debug,
    Rsp: DeserializeOwned + SubRspSucceced + Debug,
    Heartbeat: Pong + DeserializeOwned,
{
    fn new(address: Uri, subscribes: Vec<Subs>, cbs: Callbacks) -> Self {
        Self {
            address,
            subscribes,
            phantom_response: std::marker::PhantomData,
            phantom_ping: std::marker::PhantomData,
            cbs,
        }
    }

    fn start_ws_connection(
        &mut self,
        status_tx: SyncSender<HuobiWsEventNotify>,
        connection_type: HuobiWsType,
        config: &ExConfig,
        need_auth: bool,
    ) -> Result<(), Error> {
        let uri = &self.address;

        let mut ws = ws_connect(uri)?;

        if need_auth {
            let market_auth = AuthReq::new(uri.host().unwrap(), uri.path(), config)?;
            let auth = sonic_rs::to_string(&market_auth)?;
            ws.send(OpCode::Text, auth.as_bytes())?;
            let rsp = Self::recv(&mut ws)?;
            let rsp: AuthRsp = sonic_rs::from_slice(&rsp)?;
            if rsp.err_code != 0 {
                return Err(Error::new(&format!("Auth failed rsp:{rsp:?}")));
            }
        }
        // subscribe
        let subscribes = &self.subscribes;
        log::info!("Subscribes: {:?}", subscribes);
        for subscribe in subscribes {
            let subscribe = sonic_rs::to_string(subscribe)?;
            ws.send(OpCode::Text, subscribe.as_bytes())?;
            let rsp = Self::recv(&mut ws)?;
            if let Ok(x) = sonic_rs::from_slice::<Rsp>(&rsp) {
                if x.succeeded() {
                    info!("Subscribe success {uri} {subscribe}");
                }
            }
            // return Err(Error::new(&format!(
            // "{uri} {subscribe} subscribe failed rsp:{:?}",
            // rsp
            // )));
        }
        let _ = status_tx.send(HuobiWsEventNotify {
            ws_type: connection_type,
            event: HuobiWsEvent::Connected,
        });

        // handle msg
        loop {
            let msg = Self::recv(&mut ws)?;
            if let Err(e) = self.handle_msg(msg) {
                error!("Handle msg error: {}", e);
            }
        }
    }

    fn handle_msg(&mut self, msg: Vec<u8>) -> Result<(), Error> {
        if let Some(rsp) = parse_msg(&msg)? {
            let (channel, symbol) = parse_channel(&rsp)?;
            let ts = rsp.ts;
            match channel {
                Channel::BookTicker => {
                    let tick = rsp.tick.ok_or_else(|| Error::new("tick not exist"))?;
                    let rsp = sonic_rs::from_str::<WsBboRsp>(tick.as_raw_str())?;
                    if let Some(cb) = self.cbs.on_book_ticker.as_mut() {
                        cb(rsp.to_base(symbol.unwrap(), ts));
                    }
                }
                Channel::MarkPrice => {
                    let tick = rsp.tick.ok_or_else(|| Error::new("tick not exist"))?;
                    let rsp = sonic_rs::from_str::<MarkPriceRspWs>(tick.as_raw_str())?;
                    if let Some(cb) = self.cbs.on_mark_price.as_mut() {
                        cb(rsp.to_base(symbol.unwrap(), ts));
                    }
                }
                Channel::Funding => {
                    let data = rsp.data.ok_or_else(|| Error::new("data not exist"))?;
                    let rsp = sonic_rs::from_str::<Vec<FundingRspWs>>(data.as_raw_str())?;
                    rsp.into_iter().for_each(|funding| {
                        if let Some(cb) = self.cbs.on_funding.as_mut() {
                            cb(funding.into());
                        }
                    });
                }
                Channel::Order => {
                    let trads = sonic_rs::from_slice::<OrdersRspWs>(&msg)?;
                    if let Some(cb) = self.cbs.on_order.as_mut() {
                        cb(trads.clone().into());
                    }

                    if let Some(cb) = self.cbs.on_execution.as_mut() {
                        cb(trads.clone().into());
                    }

                    let symbol = trads.contract_code.0;
                    if let Some(cb) = self.cbs.on_trade.as_mut() {
                        trads.trade.into_iter().for_each(|trade| {
                            cb(trade.to_base(symbol.clone()));
                        });
                    }
                }
                Channel::Position => {
                    let position = sonic_rs::from_slice::<super::model::PositionRspWs>(&msg)?;
                    if let Some(cb) = self.cbs.on_position.as_mut() {
                        position.data.into_iter().for_each(|position| {
                            cb(position.into());
                        });
                    }
                }
                Channel::Account => {
                    let s = rsp.data.ok_or_else(|| Error::new("tick not exist"))?;
                    let accounts: [AccountRspWs; 1] = sonic_rs::from_str(s.as_raw_str())?;
                    if let Some(cb) = self.cbs.on_account.as_mut() {
                        let [account] = accounts;
                        cb(account.into());
                    }
                }
                Channel::Depth => {}
            };
        }

        Ok(())
    }

    fn recv(ws: &mut WsSyncStream) -> Result<Vec<u8>, Error> {
        loop {
            let (header, data) = match ws.receive() {
                Ok(x) => x,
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
            match header.code {
                OpCode::Close => {
                    return Err(Error::new("websocket connection closed"));
                }
                OpCode::Binary => {
                    let decompressed_data = gzip_decompress(data)?;

                    if let Ok(mut heartbeat) = sonic_rs::from_slice::<Heartbeat>(&decompressed_data)
                    {
                        ws.send(OpCode::Text, heartbeat.pong().as_bytes())?;
                        continue;
                    }
                    return Ok(decompressed_data);
                    #[cfg(not)]
                    match sonic_rs::from_slice::<RSP>(&decompressed_data) {
                        Ok(rsp) => return Ok(rsp),
                        Err(_) => {
                            warn!(
                                "recv unexpected msg: {}",
                                String::from_utf8_lossy(&decompressed_data)
                            );
                            continue;
                        }
                    }
                }
                _ => continue,
            };
        }
    }
}

fn parse_msg(msg: &[u8]) -> Result<Option<WsNotify>, Error> {
    let rsp = sonic_rs::from_slice::<WsNotify>(msg).map_err(|err| {
        let msg = format!(
            "recv unexpected msg: {} {err}",
            String::from_utf8_lossy(msg)
        );
        Error::new(&msg)
    })?;
    if let Some(ref op) = rsp.op {
        if op == "sub" || op == "unsub" {
            return Ok(None);
        }
        if rsp.err_code.is_some() {
            return Err(Error::new(&format!("ws rsp error {rsp:?}")));
        }
    }
    if rsp.subbed.is_some() || rsp.unsubbed.is_some() {
        return Ok(None);
    }
    Ok(Some(rsp))
}

#[derive(serde::Deserialize, Debug)]
struct WsNotify {
    ts: u64,
    ch: Option<String>,
    topic: Option<String>,
    subbed: Option<String>,
    unsubbed: Option<String>,
    op: Option<String>,
    tick: Option<sonic_rs::OwnedLazyValue>,
    data: Option<sonic_rs::OwnedLazyValue>,

    #[serde(rename = "err-code")]
    pub err_code: Option<Value>,
    #[serde(rename = "err-msg")]
    #[allow(dead_code)]
    pub err_msg: Option<String>,
}

// 自定义WsEvent用于区分三种base url的ws连接状态通知
#[derive(Debug)]
pub enum HuobiWsEvent {
    Init,
    Connected,
    Disconnected,
}

#[derive(Debug)]
pub struct HuobiWsEventNotify {
    ws_type: HuobiWsType,
    event: HuobiWsEvent,
}

fn parse_channel(rsp: &WsNotify) -> Result<(Channel, Option<Symbol>), Error> {
    let channels = rsp
        .ch
        .as_ref()
        .or(rsp.topic.as_ref())
        .ok_or_else(|| Error::new(&format!("ch or topic not exist, rsp:{rsp:?}",)))?;

    let topic = &mut channels.split('.');
    let channel = topic
        .next()
        .ok_or_else(|| Error::new(&format!("parse channel error, channels:{:?}", channels)))?;
    let symbol = match topic.size_hint().1 {
        Some(2) => None,
        _ => topic
            .next()
            .and_then(|x| serde_plain::from_str::<ContractCode>(x).map(|x| x.0).ok()),
    };

    let channel = match channel {
        MARKET => match topic.next().unwrap() {
            BBO => Channel::BookTicker,
            MARK_PRICE => Channel::MarkPrice,
            DEPTH => Channel::Depth,
            _ => {
                return Err(Error::new(&format!(
                    "parse channel error, channels:{:?}",
                    channels
                )))
            }
        },
        ORDERS_CROSS => Channel::Order,
        POSITIONS_CROSS => Channel::Position,
        ACCOUNTS_CROSS => Channel::Account,
        // if have more public channel, add match here
        PUBLIC => Channel::Funding,
        _ => {
            return Err(Error::new(&format!(
                "parse channel error, channels:{:?}, channel:{:?}",
                channels, channel
            )))
        }
    };
    Ok((channel, symbol))
}

impl ExchangeWsBase for HuobiSwapWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        self.callbacks.on_book_ticker = Some(callback);
        symbols.into_iter().for_each(|symbol| {
            let sub = PubSubscribe::new(symbol, BBO, true, generate_unique_id());
            self.general_subs.push(sub);
        });
    }

    fn subscribe_mark_price(&mut self, symbols: Vec<Symbol>, callback: OnMarkPrice) {
        self.callbacks.on_mark_price = Some(callback);
        symbols.into_iter().for_each(|symbol| {
            let typ = format!("{}.1min", MARK_PRICE);
            let sub = PubSubscribe::new(symbol, &typ, true, generate_unique_id());
            self.baseline_subs.push(sub);
        });
    }

    fn subscribe_funding(&mut self, symbols: Vec<Symbol>, callback: OnFunding) {
        self.callbacks.on_funding = Some(callback);
        symbols.into_iter().for_each(|symbol| {
            let sub = PriSubscribe::new(
                PUBLIC,
                Some(symbol),
                Some(FUNDING_RATE),
                true,
                generate_unique_id(),
                false,
            );
            self.account_subs.push(sub);
        });
    }

    /// execution 和 order 以及都是同一个频道，只需要订阅一次
    fn subscribe_execution(&mut self, symbols: Vec<Symbol>, callback: OnExecution) {
        self.callbacks.on_execution = Some(callback);
        symbols.into_iter().for_each(|symbol| {
            let sub = PriSubscribe::new(
                ORDERS_CROSS,
                Some(symbol),
                None,
                true,
                generate_unique_id(),
                false,
            );
            self.account_subs.push(sub);
        });
    }

    /// execution 和 order 都是同一个频道，只需要订阅一次
    fn subscribe_order(&mut self, symbols: Vec<Symbol>, callback: OnOrder) {
        self.callbacks.on_order = Some(callback);
        symbols.into_iter().for_each(|symbol| {
            let sub = PriSubscribe::new(
                ORDERS_CROSS,
                Some(symbol),
                None,
                true,
                generate_unique_id(),
                false,
            );
            self.account_subs.push(sub);
        });
    }

    fn subscribe_position(&mut self, symbols: Vec<Symbol>, callback: OnPosition) {
        self.callbacks.on_position = Some(callback);
        symbols.into_iter().for_each(|symbol| {
            let sub = PriSubscribe::new(
                POSITIONS_CROSS,
                Some(symbol),
                None,
                true,
                generate_unique_id(),
                false,
            );
            self.account_subs.push(sub);
        });
    }

    fn subscribe_account(&mut self, callback: OnAccount) {
        self.callbacks.on_account = Some(callback);
        let sub = PriSubscribe::new(
            &format!("{}.USDT", ACCOUNTS_CROSS),
            None,
            None,
            true,
            generate_unique_id(),
            false,
        );
        self.account_subs.push(sub);
    }

    fn subscribe_connection_change(&mut self, callback: OnConnectionChange) {
        self.callbacks.on_connection_change = Some(callback);
    }

    fn run(&mut self, callback: OnConnectReady) {
        let mut status = [None, None, None];
        let (status_tx, status_rx) = std::sync::mpsc::sync_channel(30);
        let cbs = Callbacks {
            on_book_ticker: self.callbacks.on_book_ticker.take(),
            ..Default::default()
        };
        if !self.general_subs.is_empty() {
            let mut market_ws = WebSocketClient::<PubSubscribe, PubSubRsp, GeneralHeartbeat>::new(
                MARKET_URL.parse().unwrap(),
                self.general_subs.clone(),
                cbs,
            );
            let config = self.config.clone();

            status[0] = Some(false);
            let tx = status_tx.clone();
            let _ = tx.send(HuobiWsEventNotify {
                ws_type: HuobiWsType::Market,
                event: HuobiWsEvent::Init,
            });
            thread::spawn(move || loop {
                if let Err(e) =
                    market_ws.start_ws_connection(tx.clone(), HuobiWsType::Market, &config, false)
                {
                    error!("market_ws error: {}", e);
                } else {
                    let _ = tx.send(HuobiWsEventNotify {
                        ws_type: HuobiWsType::Market,
                        event: HuobiWsEvent::Disconnected,
                    });
                    info!("market_ws connection closed");
                }
                sleep(WS_RECONNECT_INTERVAL);
            });
        }

        if !self.baseline_subs.is_empty() {
            let cbs = Callbacks {
                on_mark_price: self.callbacks.on_mark_price.take(),
                ..Default::default()
            };
            let mut baseline_ws = WebSocketClient::<PubSubscribe, PubSubRsp, GeneralHeartbeat>::new(
                BASELINE_URL.parse().unwrap(),
                self.baseline_subs.clone(),
                cbs,
            );
            let config = self.config.clone();

            status[1] = Some(false);
            let tx = status_tx.clone();
            let _ = tx.send(HuobiWsEventNotify {
                ws_type: HuobiWsType::Baseline,
                event: HuobiWsEvent::Init,
            });
            thread::spawn(move || loop {
                if let Err(e) = baseline_ws.start_ws_connection(
                    tx.clone(),
                    HuobiWsType::Baseline,
                    &config,
                    false,
                ) {
                    error!("baseline_ws error: {}", e);
                } else {
                    let _ = tx.send(HuobiWsEventNotify {
                        ws_type: HuobiWsType::Baseline,
                        event: HuobiWsEvent::Disconnected,
                    });
                    info!("baseline_ws connection closed");
                }
                sleep(WS_RECONNECT_INTERVAL);
            });
        }

        if !self.account_subs.is_empty() {
            let cbs = Callbacks {
                on_account: self.callbacks.on_account.take(),
                on_execution: self.callbacks.on_execution.take(),
                on_funding: self.callbacks.on_funding.take(),
                on_order: self.callbacks.on_order.take(),
                on_position: self.callbacks.on_position.take(),
                on_trade: self.callbacks.on_trade.take(),
                ..Default::default()
            };
            let mut order_ws = WebSocketClient::<PriSubscribe, PriSubRsp, AccountHeartbeat>::new(
                ORDER_URL.parse().unwrap(),
                self.account_subs.clone(),
                cbs,
            );
            status[2] = Some(false);
            let tx = status_tx.clone();
            let _ = tx.send(HuobiWsEventNotify {
                ws_type: HuobiWsType::Order,
                event: HuobiWsEvent::Init,
            });
            loop {
                if let Err(e) =
                    order_ws.start_ws_connection(tx.clone(), HuobiWsType::Order, &self.config, true)
                {
                    error!("order_ws error: {}", e);
                } else {
                    let _ = tx.send(HuobiWsEventNotify {
                        ws_type: HuobiWsType::Order,
                        event: HuobiWsEvent::Disconnected,
                    });
                    info!("order_ws connection closed");
                }
                sleep(WS_RECONNECT_INTERVAL);
            }
        }

        // 整合ws状态通知
        let mut pre_status = status.iter().all(|&x| x == Some(true) || x.is_none());
        loop {
            if let Ok(wsnofity) = status_rx.recv() {
                let idx = match wsnofity.ws_type {
                    HuobiWsType::Market => 0,
                    HuobiWsType::Baseline => 1,
                    HuobiWsType::Order => 2,
                };
                match wsnofity.event {
                    HuobiWsEvent::Init => status[idx] = Some(false),
                    HuobiWsEvent::Connected => status[idx] = Some(true),
                    HuobiWsEvent::Disconnected => status[idx] = Some(false),
                }
                let new_status = status.iter().all(|&x| x == Some(true) || x.is_none());
                if new_status != pre_status {
                    if new_status {
                        callback(EXCHANGE);
                        if let Some(callback) = &mut self.callbacks.on_connection_change {
                            callback(WebsocketEvent::Connected(EXCHANGE));
                        }
                    } else if let Some(callback) = &mut self.callbacks.on_connection_change {
                        callback(WebsocketEvent::Disconnected(EXCHANGE));
                    };
                    pre_status = new_status;
                }
            }
        }
    }
}

pub trait GenerateSubMsg {
    fn generate(sub: &Subscribe, is_sub: bool) -> Result<Vec<String>, Error>
    where
        Self: std::marker::Sized;
}

#[derive(Default, PartialEq, Eq, Debug)]
pub enum HuobiWsType {
    #[default]
    Market,
    Order,
    Baseline,
}

#[derive(Default)]
pub struct HuobiSwapAsyncWs {
    config: Arc<ExConfig>,
    sub: Subscribe,
    uri_type: HuobiWsType,
    is_authed: bool,
    local_order_books: FxHashMap<Symbol, LocalOrderBook>,
}

impl HuobiSwapAsyncWs {
    pub fn new(config: Arc<ExConfig>, uri_type: HuobiWsType) -> Self {
        Self {
            config,
            uri_type,
            sub: Subscribe::default(),
            is_authed: false,
            local_order_books: FxHashMap::default(),
        }
    }

    pub async fn auth<Heartbeat>(&mut self, r: &mut WsRead, w: &mut WsWrite) -> Result<(), Error>
    where
        Heartbeat: Pong + DeserializeOwned,
    {
        if self.uri_type == HuobiWsType::Order && !self.is_authed {
            let uri = self.ws_uri();
            let market_auth = AuthReq::new(uri.host().unwrap(), uri.path(), &self.config)?;
            let auth = sonic_rs::to_string(&market_auth)?;
            w.send(OpCode::Text, auth.as_bytes()).await?;
            let rsp = Self::async_recv::<AuthRsp, Heartbeat>(r, w).await?;
            if rsp.err_code != 0 {
                return Err(Error::new(&format!("Auth failed rsp:{rsp:?}")));
            } else {
                info!("Auth success");
                self.is_authed = true;
            }
        }
        Ok(())
    }

    async fn async_recv<MsgRsp, Heartbeat>(r: &mut WsRead, w: &mut WsWrite) -> Result<MsgRsp, Error>
    where
        MsgRsp: DeserializeOwned,
        Heartbeat: Pong + DeserializeOwned,
    {
        loop {
            let (header, data) = match r.receive().await {
                Ok(x) => x,
                Err(ws_tool::errors::WsError::IOError(ref err)) => {
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        w.send(OpCode::Ping, &[]).await?;
                        continue;
                    }
                    return Err(Error::new(&err.to_string()));
                }
                Err(err) => {
                    return Err(Error::new(&err.to_string()));
                }
            };
            match header.code {
                OpCode::Close => {
                    return Err(Error::new("websocket connection closed"));
                }
                OpCode::Binary => {
                    let decompressed_data = gzip_decompress(data)?;

                    if let Ok(mut heartbeat) = sonic_rs::from_slice::<Heartbeat>(&decompressed_data)
                    {
                        w.send(OpCode::Text, heartbeat.pong().as_bytes()).await?;
                        continue;
                    }

                    match sonic_rs::from_slice::<MsgRsp>(&decompressed_data) {
                        Ok(rsp) => return Ok(rsp),
                        Err(_) => {
                            log::debug!(
                                "recv unexpected msg: {}",
                                String::from_utf8_lossy(&decompressed_data)
                            );
                            continue;
                        }
                    }
                }
                _ => continue,
            };
        }
    }
}

impl HuobiSwapAsyncWs {
    pub fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    pub fn ws_uri(&self) -> Uri {
        match self.uri_type {
            HuobiWsType::Market => MARKET_URL.parse().unwrap(),
            HuobiWsType::Order => ORDER_URL.parse().unwrap(),
            HuobiWsType::Baseline => BASELINE_URL.parse().unwrap(),
        }
    }

    pub async fn subscribe<Heartbeat>(
        &mut self,
        mut sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error>
    where
        Heartbeat: Pong + DeserializeOwned,
    {
        info!("uri:{:?} sub_or_unsub:{sub_or_unsub}: {sub}", self.uri_type);
        match self.uri_type {
            HuobiWsType::Market => {
                if sub.book_ticker_cb.as_ref().is_some() {
                    let sub_msg = PubSubscribe::generate(&sub, sub_or_unsub)?;
                    self.sub.book_ticker_cb = std::mem::take(&mut sub.book_ticker_cb);
                    self.set_and_send(&sub, sub_msg, w, sub_or_unsub).await?;
                }
                if sub.depth_cb.as_ref().is_some() {
                    let sub_msg = PubSubscribe::generate(&sub, sub_or_unsub)?;
                    self.sub.depth_cb = std::mem::take(&mut sub.depth_cb);
                    self.set_and_send(&sub, sub_msg, w, sub_or_unsub).await?;
                }
            }
            HuobiWsType::Order => {
                if sub.order_update_cb.as_ref().is_some() {
                    self.auth::<Heartbeat>(r, w).await?;
                    let sub_msg = PriSubscribe::generate(&sub, sub_or_unsub)?;
                    self.sub.order_update_cb = std::mem::take(&mut sub.order_update_cb);
                    self.set_and_send(&sub, sub_msg, w, sub_or_unsub).await?;
                }
                if sub.pos_update_cb.as_ref().is_some() {
                    self.auth::<Heartbeat>(r, w).await?;
                    let sub_msg = PriSubscribe::generate(&sub, sub_or_unsub)?;
                    self.sub.pos_update_cb = std::mem::take(&mut sub.pos_update_cb);
                    self.set_and_send(&sub, sub_msg, w, sub_or_unsub).await?;
                }
                if sub.funding_rate_cb.as_ref().is_some() {
                    let sub_msg = PriSubscribe::generate(&sub, sub_or_unsub)?;
                    self.sub.funding_rate_cb = std::mem::take(&mut sub.funding_rate_cb);
                    self.set_and_send(&sub, sub_msg, w, sub_or_unsub).await?;
                }
            }
            HuobiWsType::Baseline => {
                if sub.mark_price_cb.as_ref().is_some() {
                    let sub_msg = PubSubscribe::generate(&sub, sub_or_unsub)?;
                    self.sub.mark_price_cb = std::mem::take(&mut sub.mark_price_cb);
                    self.set_and_send(&sub, sub_msg, w, sub_or_unsub).await?;
                }
            }
        }

        Ok(())
    }

    async fn set_and_send(
        &mut self,
        sub: &Subscribe,
        sub_msg: Vec<String>,
        w: &mut WsWrite,
        sub_or_unsub: bool,
    ) -> Result<(), Error> {
        if sub_or_unsub {
            sub.symbols.iter().for_each(|s| {
                if !self.sub.symbols.contains(s) {
                    self.sub.symbols.push(s.clone());
                }
            });
            self.sub.is_all_symbol = sub.is_all_symbol;
        } else {
            self.sub.symbols.retain(|x| !sub.symbols.contains(x));
            self.sub.is_all_symbol = sub.is_all_symbol;
        }

        // speed limit
        for chunk in sub_msg.chunks(50) {
            for msg in chunk {
                w.send(OpCode::Text, msg.as_bytes()).await?;
            }
            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        }
        Ok(())
    }

    pub async fn on_msg<Heartbeat>(
        &mut self,
        msg: &[u8],
        w: &mut WsWrite,
    ) -> Result<Option<u64>, Error>
    where
        Heartbeat: Pong + DeserializeOwned,
    {
        let decompressed_data = gzip_decompress(msg)?;

        if let Ok(mut heartbeat) = sonic_rs::from_slice::<Heartbeat>(&decompressed_data) {
            w.send(OpCode::Text, heartbeat.pong().as_bytes()).await?;
            return Ok(None);
        }
        if let Some(rsp) = parse_msg(&decompressed_data)? {
            let (channel, symbol) = match parse_channel(&rsp) {
                Ok(x) => x,
                Err(err) => {
                    return Err(Error::new(&format!(
                        "ws rsp error {err} {}",
                        String::from_utf8_lossy(&decompressed_data)
                    )));
                }
            };
            let ts = rsp.ts;
            match channel {
                Channel::BookTicker => {
                    let tick = rsp.tick.ok_or_else(|| Error::new("tick not exist"))?;
                    let rsp = sonic_rs::from_str::<WsBboRsp>(tick.as_raw_str())?;
                    if let Some(cb) = self.sub.book_ticker_cb.as_mut() {
                        let bookticker = rsp.to_base(symbol.unwrap(), ts);
                        match cb {
                            BooktickerCallback::Sync(cb) => cb(bookticker),
                            BooktickerCallback::Async(cb) => cb(bookticker).await,
                        }
                    }
                }
                Channel::MarkPrice => {
                    let tick = rsp.tick.ok_or_else(|| Error::new("tick not exist"))?;
                    let rsp = sonic_rs::from_str::<MarkPriceRspWs>(tick.as_raw_str())?;
                    if let Some(cb) = self.sub.mark_price_cb.as_mut() {
                        cb(rsp.to_base(symbol.unwrap(), ts)).await;
                    }
                }
                Channel::Funding => {
                    let data = rsp
                        .data
                        .as_ref()
                        .ok_or_else(|| Error::new(&format!("data not exist in rsp {rsp:?}",)))?;
                    let rsp = sonic_rs::from_str::<Vec<FundingRspWs>>(data.as_raw_str())?;
                    for funding in rsp {
                        if let Some(cb) = self.sub.funding_rate_cb.as_mut() {
                            cb(funding.into()).await;
                        }
                    }
                }
                Channel::Order => {
                    let order = sonic_rs::from_slice::<OrdersRspWs>(&decompressed_data)?;
                    if let Some(cb) = self.sub.order_update_cb.as_mut() {
                        let order = order.clone().into();
                        match cb {
                            OrderCallback::Sync(cb) => cb(order),
                            OrderCallback::Async(cb) => cb(order).await,
                        }
                    }
                }
                Channel::Position => {
                    let position =
                        sonic_rs::from_slice::<super::model::PositionRspWs>(&decompressed_data)?;
                    if let Some(cb) = self.sub.pos_update_cb.as_mut() {
                        for position in position.data {
                            cb(position.into()).await;
                        }
                    }
                }
                Channel::Depth => {
                    let depth = rsp.tick.ok_or_else(|| Error::new("tick not exist"))?;
                    let rsp =
                        sonic_rs::from_str::<super::model::DepthUpdateRspWs>(depth.as_raw_str())?;
                    if let Some(cb) = self.sub.depth_cb.as_mut() {
                        let local_order_book =
                            self.local_order_books.entry(symbol.unwrap()).or_default();
                        if let Some(order_book) = local_order_book.update(rsp)? {
                            cb(order_book).await;
                        }
                    }
                }
                Channel::Account => {}
            };
        }

        Ok(Some(time()))
    }

    pub fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        std::mem::take(&mut self.sub)
    }
}
