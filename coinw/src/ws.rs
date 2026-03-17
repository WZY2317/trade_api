use std::{
    io::Read,
    thread::{sleep, spawn},
};

use common::Error;
use ex_core::{
    ws_connect, BalanceWs, BookTicker, Callbacks, Duration, ExConfig, Exchange, ExchangeWsBase,
    OnAccount, OnBookTicker, OnConnectReady, OnConnectionChange, OnExecution, OnOrder, Symbol,
};
use log::{error, info, warn};
use rust_decimal::Decimal;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ws_tool::{codec::DeflateRecv, frame::OpCode};

use crate::model::{Auth, Event, PublicTokenData, WsOrderBook};

use super::model::{AssetData, AuthSubscribe, Channel, PublicTokenRsp, WsOrderData, WsRsp};

const PUBLIC_TOKEN_URL: &str = "https://api.coinw.com/pusher/public-token";

pub struct CoinwWs {
    config: ExConfig,
    subscribes: Vec<Event<AuthSubscribe>>,
    callbacks: Callbacks,
    exchange: Exchange,
}

impl CoinwWs {
    pub fn new(config: ExConfig, exchange: Exchange) -> Self {
        Self {
            config,
            subscribes: Vec::new(),
            callbacks: Callbacks::default(),
            exchange,
        }
    }

    pub fn public_token(&self) -> Result<PublicTokenData, Error> {
        let url = PUBLIC_TOKEN_URL;
        let rsp = reqwest::blocking::get(url)?.json::<PublicTokenRsp>()?;
        Ok(rsp.data)
    }

    pub fn start_ws_connection(&mut self, on_connect_cb: &OnConnectReady) -> Result<(), Error> {
        let rsp = self.public_token()?;
        let uri = format!(
            "{}/socket.io/?token={}&transport=websocket",
            rsp.endpoint, rsp.token
        );
        log::info!("uri: {}", uri);

        let mut ws = ws_connect(&uri.parse()?)?;

        let auth = Event {
            event: "login".to_string(),
            params: Some(Auth {
                api_key: self.config.key.clone(),
                passphrase: self.config.passphrase.clone(),
            }),
            args: None,
        };
        let auth = sonic_rs::to_string(&auth)?;
        ws.send(OpCode::Text, auth.as_bytes())?;

        // subscribe
        let subscribes = &self.subscribes;
        info!("subscribes: {:?}", subscribes);
        for subscribe in subscribes {
            let subscribe = sonic_rs::to_string(subscribe)?;
            ws.send(OpCode::Text, subscribe.as_bytes())?;
        }
        // callback
        on_connect_cb(Exchange::CoinWSpot);
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(self.exchange));
        }
        let (mut r, mut w) = ws.split();

        spawn(move || {
            let ping = Event {
                event: "ping".to_string(),
                params: None::<()>,
                args: None,
            };
            let ping = sonic_rs::to_string(&ping).unwrap();
            loop {
                if let Err(e) = w.send(OpCode::Text, ping.as_bytes()) {
                    error!("send ping error: {}", e);
                    break;
                }
                sleep(Duration::from_secs(10));
            }
        });

        // handle msg
        loop {
            let msg: Value = Self::recv(&mut r)?;
            if let Err(e) = self.handle_msg(msg) {
                info!("Other msg: {}", e);
            }
        }
    }

    fn parse_channel(rsp: &Value) -> Result<Channel, Error> {
        let channel = rsp
            .get("channel")
            .or_else(|| rsp.get("type"))
            .ok_or_else(|| Error::new(&format!("{}", rsp)))?
            .as_str()
            .unwrap();
        let ch = match channel {
            "order" => Channel::Order,
            "assets" => Channel::Assets,
            _ => Channel::BookTicker,
        };
        Ok(ch)
    }

    fn handle_msg(&mut self, rsp: Value) -> Result<(), Error> {
        let channel = Self::parse_channel(&rsp);
        match channel {
            Ok(ch) => match ch {
                Channel::BookTicker => {
                    let rsp = serde_json::from_value::<WsOrderBook>(rsp)?;
                    if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                        let mut book_ticker: BookTicker = rsp.data.into();
                        let ch = rsp.channel;
                        let symbol = ch.split(':').next_back().unwrap();
                        book_ticker.symbol = sonic_rs::from_str(&symbol.replace('-', "_"))?;
                        cb(book_ticker);
                    }
                }
                Channel::Order => {
                    let rsp = serde_json::from_value::<WsRsp<WsOrderData>>(rsp)?;
                    if let Some(cb) = self.callbacks.on_order.as_mut() {
                        cb(rsp.data.into());
                    }
                }
                Channel::Assets => {
                    let asset = serde_json::from_value::<WsRsp<Vec<AssetData>>>(rsp)?;
                    if let Some(cb) = self.callbacks.on_account.as_mut() {
                        let account = if self.exchange == Exchange::CoinWSpot {
                            "spot"
                        } else {
                            "swap"
                        };
                        let (total, available) = asset
                            .data
                            .into_iter()
                            .filter(|x| x.account == account)
                            .fold((Decimal::ZERO, Decimal::ZERO), |(t, a), x| {
                                (t + x.amount, a + x.available)
                            });
                        let balance = BalanceWs {
                            total,
                            available: Some(available),
                        };
                        cb(balance);
                    }
                }
            },
            Err(e) => return Err(e),
        }

        Ok(())
    }

    fn recv<RSP, R>(ws: &mut DeflateRecv<R>) -> Result<RSP, Error>
    where
        RSP: DeserializeOwned,
        R: Read,
    {
        loop {
            let (header, data) = match ws.receive() {
                Ok(x) => x,
                Err(ws_tool::errors::WsError::IOError(ref err)) => {
                    warn!("ws recv error: {}", err);
                    continue;
                }
                Err(err) => {
                    warn!("ws recv error: {}", err);
                    continue;
                }
            };
            match header.code {
                OpCode::Text => {
                    let data = &data[1..];
                    match sonic_rs::from_slice(data) {
                        Ok(rsp) => return Ok(rsp),
                        Err(e) => {
                            warn!(
                                "other rsp: {:?}, error: {}",
                                String::from_utf8(data.to_owned()),
                                e
                            );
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
}

impl ExchangeWsBase for CoinwWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        self.callbacks.on_book_ticker = Some(callback);
        symbols.into_iter().for_each(|symbol| {
            let sub = Event {
                event: "subscribe".to_string(),
                params: None,
                args: Some(format!(
                    "spot/level2:${}",
                    symbol.to_string().replace('_', "-")
                )),
            };

            self.subscribes.push(sub);
        });
    }

    /// execution 以及 order 都是同一个频道，只需要订阅一次
    fn subscribe_execution(&mut self, _symbols: Vec<Symbol>, callback: OnExecution) {
        self.callbacks.on_execution = Some(callback);
        let sub = Event {
            event: "sub".to_string(),
            params: Some(AuthSubscribe {
                biz: "exchange".to_string(),
                r#type: "order".to_string(),
            }),
            args: None,
        };
        self.subscribes.push(sub);
    }

    /// execution 以及 order 都是同一个频道，只需要订阅一次
    fn subscribe_order(&mut self, _symbols: Vec<Symbol>, callback: OnOrder) {
        self.callbacks.on_order = Some(callback);
        let sub = Event {
            event: "sub".to_string(),
            params: Some(AuthSubscribe {
                biz: "exchange".to_string(),
                r#type: "order".to_string(),
            }),
            args: None,
        };
        self.subscribes.push(sub);
    }

    fn subscribe_account(&mut self, callback: OnAccount) {
        self.callbacks.on_account = Some(callback);
        let sub = Event {
            event: "sub".to_string(),
            params: Some(AuthSubscribe {
                biz: "exchange".to_string(),
                r#type: "assets".to_string(),
            }),
            args: None,
        };
        self.subscribes.push(sub);
    }

    fn subscribe_connection_change(&mut self, callback: OnConnectionChange) {
        self.callbacks.on_connection_change = Some(callback);
    }

    fn run(&mut self, callback: OnConnectReady) {
        loop {
            if let Err(e) = self.start_ws_connection(&callback) {
                error!("order_ws error: {}", e);
            } else {
                info!("order_ws connection closed");
            }
            if let Some(callback) = &mut self.callbacks.on_connection_change {
                callback(ex_core::WebsocketEvent::Disconnected(self.exchange));
            }
            sleep(Duration::from_secs(3));
        }
    }
}
