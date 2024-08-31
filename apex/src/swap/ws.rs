#![allow(unused)]

use serde_json::Value;
use sonic_rs::OwnedLazyValue;

use crate::{
    consts,
    swap::model::{
        ApexWsOrderList, ApexWsPositionList, ApexWsTickerDelta, ApexWsTickerSnapshot, AuthParams,
        EXCHANGE,
    },
};
use common::{time_ms, Error};
use ex_core::{
    ws::{Callbacks, ExchangeWsBase},
    ExConfig, OnBookTicker, OnConnectReady, OnConnectionChange, OnFunding, OnMarkPrice, OnOrder,
    OnPlanOrder, OnPosition, OnTrades, Symbol, WsSyncStream,
};
use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};
use ws_tool::{frame::OpCode, http::Uri};

use super::common::calc_ws_auth_signature;

#[derive(Serialize, Deserialize, PartialEq, Eq, Hash, Clone, Debug)]
pub(crate) enum WsOp {
    #[serde(rename = "ping")]
    Ping,
    #[serde(rename = "pong")]
    Pong,
    #[serde(rename = "login")]
    Login,
    #[serde(rename = "subscribe")]
    Subscribe,
    #[serde(rename = "unsubscribe")]
    UnSubscribe,
    Other,
}

#[derive(Serialize, Deserialize, Debug, Clone, Eq, PartialEq, Hash)]
pub(crate) struct ApexWsLoginParams {
    #[serde(rename = "type")]
    typ: String,
    #[serde(rename = "httpMethod")]
    http_method: String,
    #[serde(rename = "requestPath")]
    request_path: String,
    #[serde(rename = "apiKey")]
    api_key: String,
    passphrase: String,
    timestamp: u64,
    signature: String,
}

impl ApexWsLoginParams {
    fn new(auth_params: &AuthParams, ts: u64, sig: &str) -> Self {
        ApexWsLoginParams {
            typ: "login".to_string(),
            http_method: "GET".to_string(),
            request_path: "/ws/accounts".to_string(),
            api_key: auth_params.key.to_string(),
            passphrase: auth_params.passphrase.to_string(),
            timestamp: ts,
            signature: sig.to_string(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Eq, PartialEq, Hash)]
#[serde(untagged)]
pub(crate) enum WsReqParams {
    Timestamp(Vec<u64>), // for ping and pong
    Ticker(Vec<String>),
    Trades(Vec<String>),
    Auth(Vec<String>),
    AccountsV1(Vec<String>), // for order, fills, positions
}

#[derive(Serialize, Deserialize, Debug, Clone, Eq, PartialEq, Hash)]
pub(crate) struct WsReq {
    pub op: WsOp,
    pub args: WsReqParams,
}

impl WsReq {
    #[inline]
    pub fn new(op: WsOp, args: WsReqParams) -> Self {
        Self { op, args }
    }

    pub fn ping() -> Self {
        Self::new(WsOp::Ping, WsReqParams::Timestamp(vec![time_ms()]))
    }

    pub fn pong() -> Self {
        Self::new(WsOp::Pong, WsReqParams::Timestamp(vec![time_ms()]))
    }

    pub fn ticker(symbols: Vec<Symbol>) -> Self {
        let topics = symbols
            .into_iter()
            .map(|symbol| format!("instrumentInfo.H.{}{}", symbol.base, symbol.quote))
            .collect();
        Self::new(WsOp::Subscribe, WsReqParams::Ticker(topics))
    }

    /// https://api-docs.pro.apex.exchange/?python#public-websocket-trade
    pub fn trades() -> Self {
        Self::new(WsOp::Subscribe, WsReqParams::Trades(vec![]))
    }

    pub fn auth(auth_params: &AuthParams) -> Result<Self, Error> {
        let ts = time_ms();
        let sig = calc_ws_auth_signature(ts, &auth_params.secret);
        let auth = sonic_rs::to_string(&ApexWsLoginParams::new(auth_params, ts, &sig))?;
        Ok(Self::new(WsOp::Login, WsReqParams::Auth(vec![auth])))
    }

    pub fn ws_accounts_v1() -> Self {
        Self::new(
            WsOp::Subscribe,
            WsReqParams::AccountsV1(vec![consts::WS_ACCOUNTS_V1.to_string()]),
        )
    }

    /// https://api-docs.pro.apex.exchange/?python#private-websocket-order-submission-push
    pub fn orders() -> Self {
        Self::ws_accounts_v1()
    }

    /// https://api-docs.pro.apex.exchange/?python#private-websocket-successful-order-execution-push
    pub fn fills() -> Self {
        Self::ws_accounts_v1()
    }

    // https://api-docs.pro.apex.exchange/?python#private-websocket-subscription-success-push-data
    pub fn positions() -> Self {
        Self::ws_accounts_v1()
    }

    #[inline]
    pub fn to_vec(&self) -> Vec<u8> {
        sonic_rs::to_vec(self).unwrap()
    }
}

fn deserialize_owned_lazy_value<'de, D>(deserializer: D) -> Result<OwnedLazyValue, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    sonic_rs::from_str(&value.to_string()).map_err(serde::de::Error::custom)
}

#[derive(Deserialize, Debug)]
pub(crate) struct SubscribeReq {
    pub op: String,
    pub args: Vec<String>,
}

#[derive(Deserialize, Debug)]
#[allow(dead_code)]
pub(crate) struct SubscribeRsp {
    pub success: bool,
    pub ret_msg: String,
    pub request: SubscribeReq,
}

// https://api-docs.pro.apex.exchange/?python#public-websocket-ticker
#[derive(Deserialize, Debug)]
pub(crate) struct WsPubRsp {
    pub topic: String,
    #[serde(rename = "type")]
    pub typ: String,
    #[serde(deserialize_with = "deserialize_owned_lazy_value")]
    pub data: OwnedLazyValue,
    pub ts: u64,
}

// https://api-docs.pro.apex.exchange/?python#private-websocket-subscription-success-push-data
#[derive(Deserialize, Debug)]
pub(crate) struct WsPrivRsp {
    #[serde(rename = "type")]
    pub typ: String,
    pub topic: String,
    pub timestamp: u64,
    #[serde(deserialize_with = "deserialize_owned_lazy_value")]
    pub contents: OwnedLazyValue,
}

#[derive(Deserialize, Debug)]
#[serde(untagged)]
pub(crate) enum WsPushMessage {
    WsPubRsp(WsPubRsp),
    WsPrivRsp(WsPrivRsp),
    SubscribeReq(SubscribeReq),
    SubscribeRsp(SubscribeRsp),
}

pub struct ApexSwapWs {
    url: Uri,
    callbacks: Callbacks,
    auth_params: AuthParams,
    subscribes: FxHashSet<WsReq>,
    is_private: bool,
    timestamp: u64,
    ws_accounts_v1_subscribed: bool,
}

impl ApexSwapWs {
    pub fn new(config: &ExConfig) -> Self {
        let is_private = !config.key.is_empty();
        let url = if is_private {
            consts::APEX_WS_PRIVATE_END_POINT.parse().unwrap()
        } else {
            consts::APEX_WS_PUBLIC_END_POINT.parse().unwrap()
        };
        let auth_params = AuthParams {
            key: config.key.clone(),
            secret: config.secret.clone(),
            passphrase: config.passphrase.clone(),
        };
        Self {
            url,
            auth_params,
            callbacks: Callbacks::default(),
            subscribes: FxHashSet::default(),
            is_private,
            timestamp: 0,
            ws_accounts_v1_subscribed: false,
        }
    }

    fn connect(&self) -> Result<WsSyncStream, Error> {
        log::info!("connect to {}", self.url);
        ex_core::ws_connect(&self.url)
    }

    fn send_auth(&self, ws: &mut WsSyncStream) -> Result<(), Error> {
        if self.is_private {
            let auth = WsReq::auth(&self.auth_params)?;
            let msg = sonic_rs::to_string(&auth)?;
            ws.send(OpCode::Text, msg.as_bytes())?;
        }
        Ok(())
    }

    fn send_subs(&self, ws: &mut WsSyncStream) -> Result<(), Error> {
        for req in &self.subscribes {
            let data = sonic_rs::to_vec(&req.clone())?;
            ws.send(OpCode::Text, &data)?;
        }
        Ok(())
    }

    fn handle_push_msg(
        &mut self,
        ws: &mut WsSyncStream,
        msg: WsPushMessage,
    ) -> Result<Option<u64>, Error> {
        match msg {
            WsPushMessage::WsPubRsp(msg) => {
                debug_assert!(!self.is_private);
                // https://api-docs.pro.apex.exchange/?python#public-websocket-ticker
                if msg.topic.starts_with("instrumentInfo.H.") {
                    let json_str = msg.data.as_raw_str();
                    if msg.typ == "snapshot" {
                        let msg = sonic_rs::from_str::<ApexWsTickerSnapshot>(json_str);
                        log::info!("ticker snapshot: {:?}", msg);
                    } else if msg.typ == "delta" {
                        let msg = sonic_rs::from_str::<ApexWsTickerDelta>(json_str);
                        log::info!("ticker delta: {:?}", msg);
                    }
                }
                Ok(Some(msg.ts))
            }
            WsPushMessage::WsPrivRsp(msg) => {
                debug_assert!(self.is_private);
                let json_str = msg.contents.as_raw_str();
                if let Some(cb) = self.callbacks.on_order.as_mut() {
                    log::debug!("orders json_str: {}", json_str);
                    let order_list = sonic_rs::from_str::<ApexWsOrderList>(json_str)?;
                    for order in order_list.orders.into_iter() {
                        cb(order.into());
                    }
                }
                if let Some(cb) = self.callbacks.on_position.as_mut() {
                    log::debug!("positions json_str: {}", json_str);
                    let position_list = sonic_rs::from_str::<ApexWsPositionList>(json_str)?;
                    for position in position_list.positions.into_iter() {
                        cb(position.into());
                    }
                }
                Ok(None)
            }
            WsPushMessage::SubscribeReq(req) => {
                if req.op == "ping" {
                    ws.send(OpCode::Text, &WsReq::pong().to_vec())?;
                }
                Ok(None)
            }
            WsPushMessage::SubscribeRsp(rsp) => {
                if !rsp.success {
                    let err_msg = format!("sub failed: {:?}, {:?}", rsp.ret_msg, rsp.request);
                    return Err(Error::new(&err_msg));
                }
                Ok(None)
            }
        }
    }

    fn receive_one_msg(&mut self, ws: &mut WsSyncStream) -> Result<Option<WsPushMessage>, Error> {
        let (header, data) = match ws.receive() {
            Ok(x) => x,
            Err(ws_tool::errors::WsError::IOError(ref err)) => {
                if err.kind() == std::io::ErrorKind::WouldBlock {
                    // https://api-docs.pro.apex.exchange/?python#public-websocket-heartbeat-packet
                    // we recommend that you send the ping heartbeat packet every 15 seconds
                    ws.send(OpCode::Text, &WsReq::ping().to_vec())?;
                    return Ok(None);
                }
                return Err(Error::new(&err.to_string()));
            }
            Err(err) => {
                return Err(Error::new(&err.to_string()));
            }
        };

        let code = header.code;
        if code == OpCode::Ping {
            ws.send(OpCode::Text, &WsReq::pong().to_vec())?;
            return Ok(None);
        }
        if code == OpCode::Close {
            return Err(Error::new("Server closed connection"));
        }
        if code != OpCode::Text && code != OpCode::Binary {
            return Ok(None);
        }

        debug_assert!(code == OpCode::Text || code == OpCode::Binary);

        #[cfg(debug_assertions)]
        log::debug!(
            "\nis_private: {}, raw websocket msg: {:?}\n",
            self.is_private,
            String::from_utf8(data.to_vec())?
        );

        Ok(Some(sonic_rs::from_slice::<WsPushMessage>(data)?))
    }

    fn start_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        let mut ws = self.connect()?;
        self.send_auth(&mut ws)?;
        self.send_subs(&mut ws)?;

        (callback)(EXCHANGE);
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(EXCHANGE));
        };

        loop {
            if let Some(msg) = self.receive_one_msg(&mut ws)? {
                if let Some(ts) = self.handle_push_msg(&mut ws, msg)? {
                    // https://api-docs.pro.apex.exchange/?python#public-websocket-heartbeat-packet
                    // we recommend that you send the ping heartbeat packet every 15 seconds
                    if ts >= self.timestamp + 10_000 {
                        ws.send(OpCode::Text, &WsReq::ping().to_vec())?;
                    }
                    self.timestamp = ts;
                }
            }
        }
    }
}

impl ExchangeWsBase for ApexSwapWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        self.subscribes.insert(WsReq::ticker(symbols));
        self.callbacks.on_book_ticker = Some(callback);
    }

    fn subscribe_mark_price(&mut self, _: Vec<Symbol>, callback: OnMarkPrice) {
        self.callbacks.on_mark_price = Some(callback);
    }

    fn subscribe_funding(&mut self, _: Vec<Symbol>, callback: OnFunding) {
        self.callbacks.on_funding = Some(callback);
    }

    /// 公共成交订阅
    fn subscribe_trades(&mut self, symbols: Vec<Symbol>, callback: OnTrades) {
        self.subscribes.insert(WsReq::trades());
        self.callbacks.on_trade = Some(callback);
    }

    fn subscribe_order(&mut self, symbols: Vec<Symbol>, callback: OnOrder) {
        if self.ws_accounts_v1_subscribed {
            return;
        }
        self.ws_accounts_v1_subscribed = true;
        self.subscribes.insert(WsReq::orders());
        self.callbacks.on_order = Some(callback);
    }

    fn subscribe_execution(&mut self, symbols: Vec<Symbol>, callback: ex_core::OnExecution) {
        if self.ws_accounts_v1_subscribed {
            return;
        }
        self.ws_accounts_v1_subscribed = true;
        self.subscribes.insert(WsReq::fills());
        self.callbacks.on_execution = Some(callback);
    }

    fn subscribe_plan_order(&mut self, _: Vec<Symbol>, callback: OnPlanOrder) {
        self.callbacks.on_plan_order = Some(callback);
    }

    fn subscribe_position(&mut self, _: Vec<Symbol>, callback: OnPosition) {
        if self.ws_accounts_v1_subscribed {
            return;
        }
        self.ws_accounts_v1_subscribed = true;
        self.subscribes.insert(WsReq::positions());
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
            std::thread::sleep(ex_core::WS_RECONNECT_INTERVAL);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{consts, swap::common::load_config};
    use ex_core::{Duration, ExConfig, ExchangeWsBase, Symbol, WsSyncStream};

    use super::ApexSwapWs;

    const APEX_CFG: &str = "apex.toml";

    fn connect_loop(apex: &mut ApexSwapWs) -> WsSyncStream {
        for i in 0..5 {
            log::debug!("try connect {i}");
            match apex.connect() {
                Ok(ws) => return ws,
                Err(err) => {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
            }
        }
        panic!("connect failed")
    }

    #[test]
    fn test_tickers() {
        let mut apex = ApexSwapWs::new(&ExConfig::default());

        let symbols = vec![Symbol::new(consts::ETH)];
        let ticker_fun = Box::new(move |book| {
            println!("ticker: {:?}", book);
        });
        apex.subscribe_booktickers(symbols, ticker_fun);

        let mut ws = connect_loop(&mut apex);
        apex.send_subs(&mut ws).unwrap();
        for i in 0..5 {
            println!("\niteration: {i}");
            match apex.receive_one_msg(&mut ws) {
                Ok(Some(msg)) => {
                    println!("{:?}", msg);
                }
                Ok(None) => {}
                Err(err) => {
                    println!("error occurred on websocket connection: {err}");
                }
            }
        }
    }

    #[test]
    #[ignore = "need apex.toml"]
    fn test_orders() {
        let config = load_config(APEX_CFG);
        let mut apex = ApexSwapWs::new(&config);

        let symbols = vec![Symbol::new(consts::ETH)];
        let order_fun = Box::new(move |order| {
            println!("order: {:?}", order);
        });
        apex.subscribe_order(symbols, order_fun);

        let mut ws = connect_loop(&mut apex);
        apex.send_auth(&mut ws).unwrap();
        apex.send_subs(&mut ws).unwrap();

        for i in 0..5 {
            println!("\niteration: {i}");
            match apex.receive_one_msg(&mut ws) {
                Ok(Some(msg)) => {
                    println!("{:?}", msg);
                }
                Ok(None) => {}
                Err(err) => {
                    println!("error occurred on websocket connection: {err}");
                }
            }
        }
    }

    #[test]
    #[ignore = "need apex.toml"]
    fn test_positions() {
        let config = load_config(APEX_CFG);
        let mut apex = ApexSwapWs::new(&config);

        let symbols = vec![Symbol::new(consts::ETH)];
        let position_fun = Box::new(move |position| {
            println!("position: {:?}", position);
        });
        apex.subscribe_position(symbols, position_fun);

        let mut ws = connect_loop(&mut apex);
        apex.send_auth(&mut ws).unwrap();
        apex.send_subs(&mut ws).unwrap();
        for i in 0..5 {
            println!("\niteration: {i}");
            match apex.receive_one_msg(&mut ws) {
                Ok(Some(msg)) => {
                    println!("{:?}", msg);
                }
                Ok(None) => {}
                Err(err) => {
                    println!("error occurred on websocket connection: {err}");
                }
            }
        }
    }
}
