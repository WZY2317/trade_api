#![allow(dead_code)]

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use exchanges::base::*;
use rustc_hash::FxHashMap;
use ws_tool::http::Uri;

use super::model::{
    BybitOrder, BybitSymbol, DepthResp, OrderBookManager, Topic, WsBeginResp, WsEvent,
    WsLoginParams, WsRsp, WsSubRequest, WsType, GET_PRODUCT_INFO,
};
use super::prelude::*;

#[derive(Debug, Serialize)]
struct _OrderBook {
    pub depth: u32,
    pub symbol: BybitSymbol,
}
impl std::fmt::Display for _OrderBook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "orderbook.{}.{}", self.depth, self.symbol)
    }
}

#[derive(Debug, Serialize)]
pub struct SubscribeParams {
    req_id: Option<String>,
    op: WsEvent,
    args: Vec<String>,
}
#[allow(dead_code)]
impl SubscribeParams {
    pub fn new() -> Self {
        SubscribeParams {
            req_id: None,
            op: WsEvent::default(),
            args: Vec::new(),
        }
    }
}
#[allow(dead_code)]
pub struct BybitSwapWs {
    callbacks: Callbacks,
    url: Uri,
    config: ExConfig,
}

impl ExchangeWsBase for BybitSwapWs {}

fn bybit_ws_uri(key_is_empty: bool) -> Uri {
    let uri = if key_is_empty {
        "wss://stream.bybit.com/v5/public/linear"
    } else {
        "wss://stream.bybit.com/v5/private"
    };
    uri.parse().unwrap()
}
impl BybitSwapWs {
    pub fn new(config: ExConfig, _typ: WsType) -> Self {
        Self {
            callbacks: Callbacks::default(),
            url: bybit_ws_uri(config.key.is_empty()),
            config,
        }
    }
}

pub struct BybitAsyncWs {
    config: ExConfig,
    sub: Subscribe,
    _typ: WsType,
    order_book_map: FxHashMap<BybitSymbol, Mutex<OrderBookManager>>,
}
impl BybitAsyncWs {
    pub fn _new(_ex: Exchange, conf: ExConfig) -> Self {
        Self {
            config: conf,
            sub: Subscribe::default(),
            _typ: WsType::default(),
            order_book_map: FxHashMap::default(),
        }
    }
}
pub fn generate_req_id() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("Failed to get timestamp")
        .as_micros();

    let req_id = format!("bybit_ws{}", timestamp);
    req_id
}
impl AsyncWs for BybitAsyncWs {
    fn exchange(&self) -> Exchange {
        Exchange::BybitSwap
    }
    fn ws_uri(&self) -> Uri {
        bybit_ws_uri(self.config.key.is_empty())
    }
    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        let mut args = Vec::new();
        let symbols = sub.symbols.clone();
        let mut kinds: Vec<BybitSymbol> = Vec::new();
        for item in symbols {
            let kind = GET_PRODUCT_INFO
                .base_and_remote
                .get(&item)
                .cloned()
                .unwrap();
            kinds.push(kind.symbol);
        }
        if sub.order_update_cb.is_some() {
            args.push("order".to_string());
        }
        if sub.book_ticker_cb.is_some() {
            for item in kinds {
                let arg = format!("orderbook.1.{}", item.from());
                args.push(arg);
            }
        }
        if !self.config.key.is_empty() {
            let params = WsLoginParams::new(self.config.clone());
            let param = params.req();
            w.send(ws_tool::frame::OpCode::Text, param.as_bytes())
                .await?;
            let (_header, data) = r.receive().await?;
            let rsp = sonic_rs::from_slice::<WsBeginResp>(data)?;
            let status = rsp.success;
            if !status {
                return Err(Error::new(&format!("ws login fail {rsp:?}")));
            }
        }
        let req_load = WsSubRequest {
            req_id: Some(generate_req_id()),
            op: if sub_or_unsub {
                WsEvent::Subscribe
            } else {
                WsEvent::UnSubscribe
            },
            args,
        };
        let pay_load = sonic_rs::to_vec(&req_load)?; //?
        w.send(ws_tool::frame::OpCode::Text, &pay_load).await?;
        let req_str = String::from_utf8(pay_load.to_vec())?;
        loop {
            let (header, data) = r.receive().await?;
            if header.code != ws_tool::frame::OpCode::Text {
                return Err(Error::new(&format!(
                    "unexpected message type {:?} {req_str}",
                    header.code
                )));
            }
            match sonic_rs::from_slice::<WsBeginResp>(data) {
                Err(e) => {
                    log::debug!("parse sub/unsub response error: {e}, received websocket message text: {}, sub/unsub request: {:?}", String::from_utf8_lossy(data), req_load);
                    continue;
                }
                Ok(resp) => {
                    if resp.req_id != req_load.req_id {
                        return Err(Error::new("invalid subscription response id"));
                    } else {
                        println!("Received valid response: {:?}", resp);
                        break;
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
        let json_str = String::from_utf8(msg.to_vec())?;
        let rsp = sonic_rs::from_slice::<WsRsp>(msg)?;
        let ts = match rsp.topic {
            Topic::OrderBook => {
                let delta: DepthResp = serde_json::from_str(&json_str)?;
                let time_stamp = delta.ts;
                let manager = self
                    .order_book_map
                    .entry(delta.data.clone().symbol)
                    .or_insert_with(|| Mutex::new(OrderBookManager::new()))
                    .get_mut()
                    .unwrap();
                manager.update(delta.data.clone());
                if let Some(ref mut cb) = self.sub.book_ticker_cb {
                    let book_ticker = manager.from(delta.clone().data.symbol, time_stamp)?;
                    match cb {
                        BooktickerCallback::Sync(cb) => {
                            cb(book_ticker);
                        }
                        BooktickerCallback::Async(cb) => {
                            cb(book_ticker).await;
                        }
                    }
                }
                common::time_ms()
            }
            Topic::Order => {
                let rsp_order: Vec<BybitOrder> =
                    sonic_rs::from_str::<Vec<BybitOrder>>(rsp.data.get())?;
                if let Some(cb) = self.sub.order_update_cb.as_mut() {
                    match cb {
                        OrderCallback::Sync(cb) => {
                            for each in rsp_order {
                                cb(each.to_order()?);
                            }
                        }
                        OrderCallback::Async(cb) => {
                            for each in rsp_order {
                                cb(each.to_order()?).await;
                            }
                        }
                    }
                }
                common::time_ms()
            }
        };
        Ok(Some(ts))
    }
    async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        w.send(ws_tool::frame::OpCode::Text, b"ping").await?;
        Ok(())
    }
    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        let mut prev_sub = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev_sub);
        prev_sub
    }
}
