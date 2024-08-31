use std::thread::sleep;

use common::Error;
use ex_core::{
    ws_connect, Callbacks, Duration, ExConfig, Exchange, ExchangeWsBase, OnAccount, OnBookTicker,
    OnConnectReady, OnConnectionChange, OnExecution, OnOrder, Symbol, WsSyncStream,
};
use log::{error, info, warn};
use rustc_hash::FxHashMap;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ws_tool::frame::OpCode;

use crate::{
    model::{
        BmSymbol, BookTickerWs, FundingWsRsp, MarkPriceWs, Op, SubscribeChannel, SubscribeReq,
        SubscribeRsp, WalletWs, WsResponse,
    },
    rest::generate_signature,
};

const BASE_URL: &str = "wss://ws.bitmex.com/realtime";

pub struct BitmexWs {
    config: ExConfig,
    pub_subscribe: SubscribeReq,
    pri_subscribe: SubscribeReq,
    callbacks: Callbacks,
    exchange: Exchange,
    cache: FxHashMap<String, Value>,
}

impl BitmexWs {
    pub fn new(config: ExConfig, exchange: Exchange) -> Self {
        Self {
            config,
            pub_subscribe: SubscribeReq {
                op: Op::Subscribe,
                args: vec![],
            },
            pri_subscribe: SubscribeReq {
                op: Op::Subscribe,
                args: vec![],
            },
            callbacks: Callbacks::default(),
            exchange,
            cache: FxHashMap::default(),
        }
    }

    pub fn start_ws_connection(&mut self, on_connect_cb: &OnConnectReady) -> Result<(), Error> {
        log::info!("uri: {}", BASE_URL);

        let mut ws = ws_connect(&BASE_URL.parse()?)?;
        let welcome = Self::recv::<Value>(&mut ws)?;
        info!("{}", welcome.to_string());

        // pub subscribe
        if !self.pub_subscribe.args.is_empty() {
            let subscribes = &self.pub_subscribe;
            subscribe(subscribes, &mut ws)?;
        }

        // pri subscribe
        if !self.pri_subscribe.args.is_empty() {
            // auth
            let expires = common::time() + 5;
            let sigh = generate_signature(
                "GET",
                "/realtime",
                "",
                &expires.to_string(),
                &self.config.secret,
            )?;
            let auth = SubscribeReq {
                op: Op::AuthKeyExpires,
                args: vec![self.config.key.clone().into(), expires.into(), sigh.into()],
            };
            subscribe(&auth, &mut ws)?;

            let subscribes = &self.pri_subscribe;
            subscribe(subscribes, &mut ws)?;
        }

        // callback
        on_connect_cb(self.exchange);
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(self.exchange));
        }

        // handle msg
        loop {
            let msg: WsResponse = Self::recv(&mut ws)?;
            if let Err(e) = self.handle_msg(msg) {
                info!("Other msg: {}", e);
            }
        }
    }

    fn parse_channel(rsp: &WsResponse) -> Result<SubscribeChannel, Error> {
        let table = rsp
            .table
            .split(':')
            .next()
            .ok_or_else(|| Error::new("parse channel error"))?;
        serde_plain::from_str(table).map_err(|e| e.into())
    }

    fn handle_msg(&mut self, mut rsp: WsResponse) -> Result<(), Error> {
        info!("rsp: {}", sonic_rs::to_string_pretty(&rsp).unwrap());
        let ch = Self::parse_channel(&rsp)?;
        if rsp.data.is_empty() {
            return Ok(());
        }
        let rsp_data = rsp.data.remove(0);
        let symbol = rsp_data.get("symbol");
        let k = match symbol {
            Some(symbol) => format!("{}:{}", ch, symbol),
            None => ch.to_string(),
        };
        match rsp.action {
            crate::model::Action::Partial => {
                self.cache.insert(k.clone(), rsp_data);
            }
            crate::model::Action::Update => {
                if let Some(data) = self.cache.get_mut(&k) {
                    if let Value::Object(new_data) = rsp_data {
                        update_cache(data, &new_data);
                    }
                }
            }
        }
        match ch {
            SubscribeChannel::Instrument => {
                if let Some(cb) = self.callbacks.on_mark_price.as_mut() {
                    let mark_price = self.cache.get(&k).unwrap();
                    let mark_price = serde_json::from_value::<MarkPriceWs>(mark_price.clone())?;
                    cb(mark_price.to_mark_ws(self.exchange));
                }
                if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                    let book_ticker = self.cache.get(&k).unwrap();
                    let book_ticker = serde_json::from_value::<BookTickerWs>(book_ticker.clone())?;
                    cb(book_ticker.to_book_ticker_ws(self.exchange));
                }
            }
            // TODO: 文档中没有结构体只能实际测试，待kyc认证
            SubscribeChannel::Trade => {
                if let Some(_cb) = &self.callbacks.on_trade {
                    // cb(rsp.data)?;
                }
            }
            SubscribeChannel::Order => {
                if let Some(_cb) = &self.callbacks.on_order {
                    // cb(rsp.data)?;
                }
            }
            SubscribeChannel::Position => {
                if let Some(_cb) = &self.callbacks.on_position {
                    // cb(rsp.data)?;
                }
            }
            SubscribeChannel::Execution => {
                if let Some(_cb) = &self.callbacks.on_execution {
                    // cb(rsp.data)?;
                }
            }
            SubscribeChannel::Margin => {
                if let Some(cb) = self.callbacks.on_account.as_mut() {
                    let account = self.cache.get(&k).unwrap();
                    let account = serde_json::from_value::<WalletWs>(account.clone())?;
                    cb(account.into());
                }
            }
            SubscribeChannel::Funding => {
                if let Some(cb) = self.callbacks.on_funding.as_mut() {
                    let funding = self.cache.get(&k).unwrap();
                    let funding = serde_json::from_value::<FundingWsRsp>(funding.clone())?;
                    cb(funding.to_funding(self.exchange));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn recv<RSP>(ws: &mut WsSyncStream) -> Result<RSP, Error>
    where
        RSP: DeserializeOwned,
    {
        loop {
            let (header, data) = match ws.receive() {
                Ok(x) => x,
                Err(ws_tool::errors::WsError::IOError(ref err)) => {
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        ws.ping(&[])?;
                        continue;
                    }
                    return Err(err.into());
                }
                Err(err) => {
                    return Err(err.into());
                }
            };
            match header.code {
                OpCode::Text => {
                    // pong
                    if data == [112, 111, 110, 103] {
                        continue;
                    }
                    match sonic_rs::from_slice(data) {
                        Ok(rsp) => return Ok(rsp),
                        Err(e) => {
                            if let Ok(r) = sonic_rs::from_slice::<SubscribeRsp>(data) {
                                info!("subscribe rsp: {:?}", r);
                            } else {
                                warn!(
                                    "other rsp: {:?}, error: {}",
                                    String::from_utf8(data.to_owned()),
                                    e
                                );
                            }
                            continue;
                        }
                    }
                }
                OpCode::Close => {
                    return Err(Error::new("websocket connection closed"));
                }

                _ => continue,
            };
        }
    }

    fn get_symbol(&self, symbol: Symbol) -> String {
        if self.exchange == Exchange::BitmexSpot {
            symbol.to_string()
        } else {
            BmSymbol(symbol).to_string()
        }
    }
}

fn update_cache(data: &mut Value, new_data: &serde_json::Map<String, Value>) {
    if let Value::Object(old_data) = data {
        for (k, v) in new_data.iter() {
            if let Some(old_v) = old_data.get(k) {
                if old_v != v {
                    old_data.insert(k.clone(), v.clone());
                }
            } else {
                old_data.insert(k.clone(), v.clone());
            }
        }
    }
}

fn subscribe(subscribes: &SubscribeReq, ws: &mut WsSyncStream) -> Result<(), Error> {
    info!("subscribes: {:?}", subscribes);
    let subscribe = sonic_rs::to_string(&subscribes)?;
    ws.send(OpCode::Text, subscribe.as_bytes())?;
    Ok(())
}

impl ExchangeWsBase for BitmexWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        self.callbacks.on_book_ticker = Some(callback);
        symbols.into_iter().for_each(|x| {
            let arg = format!("{}:{}", SubscribeChannel::Instrument, self.get_symbol(x)).into();
            if !self.pub_subscribe.args.contains(&arg) {
                self.pub_subscribe.args.push(arg);
            }
        });
    }

    fn subscribe_execution(&mut self, symbols: Vec<Symbol>, callback: OnExecution) {
        self.callbacks.on_execution = Some(callback);
        symbols.into_iter().for_each(|x| {
            self.pri_subscribe
                .args
                .push(format!("{}:{}", SubscribeChannel::Execution, self.get_symbol(x)).into());
        });
    }

    fn subscribe_order(&mut self, symbols: Vec<Symbol>, callback: OnOrder) {
        self.callbacks.on_order = Some(callback);
        symbols.into_iter().for_each(|x| {
            self.pri_subscribe
                .args
                .push(format!("{}:{}", SubscribeChannel::Order, self.get_symbol(x)).into());
        });
    }

    fn subscribe_account(&mut self, callback: OnAccount) {
        self.callbacks.on_account = Some(callback);
        self.pri_subscribe
            .args
            .push(SubscribeChannel::Margin.to_string().into());
    }

    fn subscribe_funding(&mut self, symbols: Vec<Symbol>, callback: ex_core::OnFunding) {
        self.callbacks.on_funding = Some(callback);
        symbols.into_iter().for_each(|x| {
            let arg = format!("{}:{}", SubscribeChannel::Funding, self.get_symbol(x)).into();
            self.pub_subscribe.args.push(arg);
        });
    }

    fn subscribe_mark_price(&mut self, symbols: Vec<Symbol>, callback: ex_core::OnMarkPrice) {
        self.callbacks.on_mark_price = Some(callback);
        symbols.into_iter().for_each(|x| {
            let arg = format!("{}:{}", SubscribeChannel::Instrument, self.get_symbol(x)).into();
            if !self.pub_subscribe.args.contains(&arg) {
                self.pub_subscribe.args.push(arg);
            }
        });
    }

    fn subscribe_position(&mut self, symbols: Vec<Symbol>, callback: ex_core::OnPosition) {
        self.callbacks.on_position = Some(callback);
        symbols.into_iter().for_each(|x| {
            self.pri_subscribe
                .args
                .push(format!("{}:{}", SubscribeChannel::Position, self.get_symbol(x)).into());
        });
    }

    fn subscribe_trades(&mut self, symbols: Vec<Symbol>, callback: ex_core::OnTrades) {
        self.callbacks.on_trade = Some(callback);
        symbols.into_iter().for_each(|x| {
            self.pub_subscribe
                .args
                .push(format!("{}:{}", SubscribeChannel::Trade, self.get_symbol(x)).into());
        });
    }

    fn subscribe_connection_change(&mut self, callback: OnConnectionChange) {
        self.callbacks.on_connection_change = Some(callback);
    }

    fn run(&mut self, callback: OnConnectReady) {
        loop {
            if let Err(e) = self.start_ws_connection(&callback) {
                error!("websocket error: {}", e);
            } else {
                info!("websocket connection closed");
            }
            if let Some(callback) = &mut self.callbacks.on_connection_change {
                callback(ex_core::WebsocketEvent::Disconnected(self.exchange));
            }
            sleep(Duration::from_secs(3));
        }
    }
}
