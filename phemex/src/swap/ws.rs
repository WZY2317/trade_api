#![allow(dead_code)]

use super::{
    extract_symbol_info, model::InstType, Channel, DepthIncremental, DepthSnapShot,
    IndexMarketData, OrdersData, WsLoginParams, WsResp,
};
use super::{prelude::*, OrderBookManager, PhemexSymbol, SymbolInfo};
use ex_core::{AsyncWs, BooktickerCallback, Callbacks, ExchangeWsBase, Subscribe, WsRead, WsWrite};
use rustc_hash::FxHashMap;
use std::sync::Mutex;
use std::thread::sleep;

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum WsEvent {
    Subscribe,
    Unsubscribe,
    Login,
    Error,
    /// 订阅每个私有 WebSocket 频道的最大连接数为 20 个
    /// 当链接数量有更新时，平台将向有订阅该频道的 WebSocket 连接发channel-conn-count的消息同步链接数量
    /// 当超出限制时，一般最新订阅的链接会收到拒绝。用户会先收到平时的订阅成功信息然后收到channel-conn-count-error消息
    #[serde(rename = "channel-conn-count")]
    ConnCount,
    #[serde(rename = "channel-conn-count-error")]
    ConnCountError,
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "method")]
    channel: Option<Channel>,
    params: Vec<String>,
    id: Option<u32>,
}

impl SubscribeParams {
    fn new() -> Self {
        Self {
            channel: None,
            id: None,
            params: Vec::new(),
        }
    }
}

#[allow(dead_code)]
pub struct PhemexSwapWs {
    // subscribes: WsReq,
    callbacks: Callbacks,
    url: ws_tool::http::Uri,
    config: ExConfig,
}

fn phemex_ws_uri(conf: &ExConfig) -> ws_tool::http::Uri {
    let uri = match (conf.is_testnet, conf.is_vip) {
        (true, Some(false)) => "wss://testnet-api.phemex.com/ws",
        (false, Some(false)) => "wss://ws.phemex.com",
        (false, Some(true)) => "wss://vapi.phemex.com/ws",
        _ => "wss://ws.phemex.com",
    };
    uri.parse().unwrap()
}

impl PhemexSwapWs {
    pub fn new(config: ExConfig) -> Self {
        Self {
            callbacks: Callbacks::default(),
            url: phemex_ws_uri(&config),
            config,
        }
    }
}
impl Default for PhemexSwapWs {
    fn default() -> Self {
        Self::new(ExConfig::default())
    }
}

impl ExchangeWsBase for PhemexSwapWs {}

pub struct PhemexAsyncWs {
    pub id: u32,
    config: ExConfig,
    inst_type: InstType,
    sub: Subscribe,
    order_book_map: FxHashMap<Symbol, Mutex<OrderBookManager>>,
}
impl PhemexAsyncWs {
    pub fn new(ex: Exchange, config: ExConfig) -> Self {
        Self {
            id: 1000u32,
            config,
            inst_type: ex.into(),
            sub: Subscribe::default(),
            order_book_map: FxHashMap::default(),
        }
    }
}

impl AsyncWs for PhemexAsyncWs {
    fn exchange(&self) -> Exchange {
        self.inst_type.exchange()
    }
    fn ws_uri(&self) -> ws_tool::http::Uri {
        phemex_ws_uri(&self.config)
    }
    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        let mut reqs: Vec<SubscribeParams> = Vec::new();
        let symbols: Vec<String> = sub
            .symbols
            .iter()
            .map(|symbol| PhemexSymbol((*symbol).clone()).to_string())
            .collect();
        if sub.book_ticker_cb.is_some() {
            for item in symbols.clone() {
                let mut arg = SubscribeParams::new();
                arg.channel = if sub_or_unsub {
                    Some(Channel::Tickers)
                } else {
                    Some(Channel::UnSubTickers)
                };
                self.id += 1;
                arg.id = Some(self.id);
                arg.params = vec![item];
                reqs.push(arg);
            }
        }
        if sub.order_update_cb.is_some() {
            let mut arg = SubscribeParams::new();
            arg.channel = if sub_or_unsub {
                Some(Channel::Orders)
            } else {
                Some(Channel::UnSubOrders)
            };
            arg.id = Some(self.id);
            arg.params = Vec::new();
            reqs.push(arg);
        }
        if !self.config.key.is_empty() {
            let params = WsLoginParams::new(&self.config);
            let param: String = params.generate_req();
            w.send(ws_tool::frame::OpCode::Text, param.as_bytes())
                .await?;
            let (_header, data) = r.receive().await?;
            let rsp = sonic_rs::from_slice::<WsResp>(data)?;
            let status = rsp.id;
            if status != Some(6666u32) {
                return Err(Error::new(&format!("ws login fail {rsp:?}")));
            }
        }
        for req in reqs {
            if req.channel.is_none() {
                return Err(Error::new("sub_or_unsub params is empty"));
            }
            sub_or_unsub_req(r, w, req).await?;
            sleep(Duration::from_millis(300));
        }
        self.sub = sub;
        Ok(())
    }
    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        if msg == b"pong" {
            return Ok(None);
        }
        let mut msg_time = None;
        let json_str = String::from_utf8(msg.to_vec())?;
        if let Some(book_ticker_cb) = &mut self.sub.book_ticker_cb {
            if json_str.contains("snapshot") && json_str.contains("orderbook_p") {
                let snapshot: DepthSnapShot = serde_json::from_str(&json_str)?;
                let symbol_info: Option<SymbolInfo> = extract_symbol_info(&snapshot.symbol);
                let base = match symbol_info {
                    Some(info) => info.symbol,
                    None => return Err(Error::new("Symbol is missing")),
                };
                self.order_book_map
                    .entry(Symbol::new(&base))
                    .or_insert_with(|| Mutex::new(OrderBookManager::new()))
                    .get_mut()
                    .unwrap()
                    .update(snapshot.orderbook_p);
            } else if json_str.contains("incremental") && json_str.contains("orderbook_p") {
                let incremental: DepthIncremental = serde_json::from_str(&json_str)?;
                //type=update类型消息，将深度快照中的数据更新至本地缓存
                let time_stamp = incremental.timestamp / 1000000;
                let symbol_info: Option<SymbolInfo> = extract_symbol_info(&incremental.symbol);
                let (base, multiplier) = match symbol_info {
                    Some(info) => (info.symbol, info.multiplier),
                    None => return Err(Error::new("Symbol is missing")),
                };
                let symbol = Symbol::new(&base);
                let manager = self
                    .order_book_map
                    .entry(symbol.clone())
                    .or_insert_with(|| Mutex::new(OrderBookManager::new()))
                    .get_mut()
                    .unwrap();
                manager.update(incremental.orderbook_p);
                let book_ticker: BookTicker = manager.from(symbol, time_stamp, multiplier);
                msg_time = Some(time_stamp);
                match book_ticker_cb {
                    BooktickerCallback::Sync(cb) => cb(book_ticker),
                    BooktickerCallback::Async(cb) => cb(book_ticker).await,
                }
            }
        }
        if let Some(order_update_cb) = &mut self.sub.order_update_cb {
            if json_str.contains("index_market24h") {
                let _rsp: IndexMarketData = serde_json::from_str(&json_str)?;
            } else if json_str.contains("sequence") && json_str.contains("orders_p") {
                let rsp: OrdersData = serde_json::from_str(&json_str)?;
                for each in &rsp.orders_p {
                    msg_time = Some(each.transact_time_ns / 1000000);
                    match order_update_cb {
                        ex_core::OrderCallback::Sync(cb) => cb(each.clone().into()),
                        ex_core::OrderCallback::Async(cb) => cb(each.clone().into()).await,
                    }
                }
            }
        }
        Ok(msg_time)
    }
    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        let mut prev_sub = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev_sub);
        prev_sub
    }
}
async fn sub_or_unsub_req(
    r: &mut WsRead,
    w: &mut WsWrite,
    req: SubscribeParams,
) -> Result<(), Error> {
    let pay_load = &sonic_rs::to_vec(&req)?;
    w.send(
        ws_tool::frame::OpCode::Text,
        String::from_utf8(pay_load.to_vec())?.as_bytes(),
    )
    .await?;
    let req_str = String::from_utf8(pay_load.to_vec())?;
    loop {
        let (header, data) = r.receive().await?;
        if header.code != ws_tool::frame::OpCode::Text {
            return Err(Error::new(&format!(
                "unexpected message type {:?} {req_str}",
                header.code
            )));
        }
        match sonic_rs::from_slice::<WsResp>(data) {
            Err(e) => {
                log::debug!("parse sub/unsub response error: {e}, received websocket message text: {}, sub/unsub request: {:?}", String::from_utf8_lossy(data), req);
                continue;
            }
            Ok(resp) => {
                if resp.id != req.id {
                    // return Err(Error::new("invalid subscription response id"));
                    //在这里要注意,可能返回的id是None,这个时候是订阅多个币种的时候返回的id,也是正常的,所以返回OK
                    return Ok(());
                } else {
                    println!("Received valid response: {:?}", resp);
                    return Ok(());
                }
            }
        }
    }
}
