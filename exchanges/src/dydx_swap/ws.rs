use super::prelude::*;
use crate::base::*;
use rustc_hash::FxHashMap;
use ws_tool::frame::OpCode;

pub struct DydxSwapWs {
    subscribes: Vec<WsSubscribeReq>,
    callbacks: Callbacks,
    url: ws_tool::http::Uri,
    // config: ExConfig,

    // order_book: FxHashMap<DydxSymbol, OrderBook>
    order_book: FxHashMap<String, OrderBook>,
}

impl DydxSwapWs {
    pub fn new(config: ExConfig) -> Self {
        Self {
            subscribes: Vec::new(),
            callbacks: Callbacks::default(),
            url: if config.is_testnet {
                "wss://api.stage.dydx.exchange/v3/ws"
            } else {
                "wss://api.dydx.exchange/v3/ws"
            }
            .parse()
            .unwrap(),
            order_book: FxHashMap::default(),
        }
    }
}

impl Default for DydxSwapWs {
    fn default() -> Self {
        Self::new(ExConfig::default())
    }
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[allow(non_camel_case_types)]
enum Channel {
    v3_accounts,
    v3_orderbook,
    v3_markets,
    v3_trades,
}

#[derive(Deserialize, Debug, PartialEq)]
#[allow(non_camel_case_types)]
enum Type {
    // connected,
    subscribed,
    /// response of `{"type":"ping"}`
    pong,
    channel_data,
    channel_batch_data,
}

#[derive(Serialize)]
struct WsSubscribeReq {
    /// subscribe
    r#type: &'static str,
    channel: Channel,
    id: String,
    batched: bool,
    // #[serde(rename = "includeOffsets")]
    // include_offsets: Option<bool>
}

impl Default for WsSubscribeReq {
    fn default() -> Self {
        Self {
            r#type: "subscribe",
            channel: Channel::v3_markets,
            id: "BTC-USD".to_string(),
            batched: true,
        }
    }
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct WsRsp {
    r#type: Type,
    connection_id: String,
    message_id: u32,

    channel: Option<Channel>,
    id: Option<String>,
    contents: Option<RawValue>,
}

impl DydxSwapWs {
    fn start_ws_connection(&mut self, callback: &OnConnectReady) -> Result<(), Error> {
        let mut ws = base::ws_connect(&self.url)?;
        // consume the connected message
        ws.receive()?;

        for req in &self.subscribes {
            ws.send(OpCode::Text, &sonic_rs::to_vec(req)?)?;
        }

        let mut last_heartbeat = common::time();
        (callback)(EXCHANGE);
        if let Some(callback) = &mut self.callbacks.on_connection_change {
            callback(ex_core::WebsocketEvent::Connected(EXCHANGE));
        }
        loop {
            let (header, data) = match ws.receive() {
                Ok(x) => x,
                Err(ws_tool::errors::WsError::IOError(ref err)) => {
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        ws.send(OpCode::Ping, &[])?;
                        ws.send(OpCode::Text, br#"{"type":"ping"}"#)?;
                        last_heartbeat = common::time();
                        continue;
                    }
                    return Err(Error::new(&err.to_string()));
                }
                Err(err) => {
                    return Err(Error::new(&err.to_string()));
                }
            };
            let rsp = match header.code {
                OpCode::Text => sonic_rs::from_slice::<WsRsp>(data).unwrap_or_else(|_| {
                    panic!("{}", std::str::from_utf8(data).unwrap().to_string())
                }),
                OpCode::Ping => {
                    ws.send(OpCode::Pong, &[])?;
                    continue;
                }
                OpCode::Close => {
                    break;
                }
                _ => continue,
            };
            if matches!(rsp.r#type, Type::pong) {
                continue;
            }
            let channel = rsp.channel.unwrap();
            let json = rsp.contents.unwrap();
            let json = json.get();
            let id = rsp.id.unwrap();
            match channel {
                Channel::v3_orderbook => {
                    if rsp.r#type == Type::subscribed {
                        let order_book = sonic_rs::from_str::<OrderBookRest>(json)?;
                        let symbol = serde_plain::from_str::<DydxSymbol>(&id)?;
                        let mut order_book = OrderBook::from(order_book);
                        order_book.symbol = symbol.into();
                        if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                            let ticker = BookTicker::from(&order_book);
                            cb(ticker);
                        }
                        self.order_book.insert(id.clone(), order_book);
                        continue;
                    }

                    let order_book = self.order_book.get_mut(&id).unwrap();
                    if let Some(cb) = self.callbacks.on_book_ticker.as_mut() {
                        for order_book_ws in sonic_rs::from_str::<Vec<OrderBookWs>>(json)? {
                            let (old_ask, old_bid) = order_book.book_ticker();
                            order_book.update(order_book_ws.asks, order_book_ws.bids);
                            let (ask, bid) = order_book.book_ticker();
                            if (ask, bid) != (old_ask, old_bid) {
                                let ticker = BookTicker::from(&*order_book);
                                cb(ticker);
                            }
                        }
                    }
                }
                Channel::v3_trades => {
                    let symbol = serde_plain::from_str::<DydxSymbol>(&id)?;
                    if let Some(cb) = self.callbacks.on_trade.as_mut() {
                        if rsp.r#type == Type::subscribed {
                            for trade in sonic_rs::from_str::<TradeRsp>(json)?.trades {
                                cb(trade.to_trade(symbol.clone()));
                            }
                        } else {
                            for each in sonic_rs::from_str::<Vec<TradeRsp>>(json)? {
                                for trade in each.trades {
                                    cb(trade.to_trade(symbol.clone()));
                                }
                            }
                        }
                    }
                }
                _ => panic!("unhandle {channel:?}"),
            }
            let now = common::time();
            if now - last_heartbeat > 60 {
                ws.send(OpCode::Ping, &[])?;
                ws.send(OpCode::Text, br#"{"type":"ping"}"#)?;
                last_heartbeat = now;
            }
        }
        Ok(())
    }
}

#[allow(unused_variables)]
impl ExchangeWsBase for DydxSwapWs {
    fn subscribe_booktickers(&mut self, symbols: Vec<Symbol>, callback: OnBookTicker) {
        for symbol in symbols {
            self.subscribes.push(WsSubscribeReq {
                channel: Channel::v3_orderbook,
                id: DydxSymbol::from(symbol).to_string(),
                ..Default::default()
            });
        }
        self.callbacks.on_book_ticker = Some(callback);
    }

    fn subscribe_trades(&mut self, symbols: Vec<Symbol>, callback: OnTrades) {
        for symbol in symbols {
            self.subscribes.push(WsSubscribeReq {
                channel: Channel::v3_trades,
                id: DydxSymbol::from(symbol).to_string(),
                ..Default::default()
            });
        }
        self.callbacks.on_trade = Some(callback);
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
