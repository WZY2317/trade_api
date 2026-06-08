use super::rest::BnPm;
use crate::{
    pm::model::PmStream,
    swap::{
        model::{SubReqMethod, SubscriptionRequest, WsResponse},
        rest::{BnAsyncRest, BnRest},
    },
};
use common::Error;
use ex_core::{
    AsyncWs, ExConfig, Exchange, Method, OrderCallback, Position, Subscribe, WsRead, WsWrite,
};
use http::Uri;
use ws_tool::frame::OpCode;
pub struct BinancePmAsyncSwapWs<URL: BnRest> {
    pub rest: BnAsyncRest<URL>,
    pub sub: Subscribe,
    pub listen_key: String,
    pub listen_key_created_at: u64,
}
impl<URL: BnRest> BinancePmAsyncSwapWs<URL> {
    pub fn new(conf: ExConfig) -> Self {
        Self {
            sub: Subscribe::default(),
            listen_key: String::new(),
            listen_key_created_at: 0,
            rest: BnAsyncRest::new(conf),
        }
    }
    pub(crate) fn ws_url(&self) -> Uri {
        // let listen_key = self.rest.create_listen_key_pm()
        "wss://fstream.binance.com/pm/ws".parse().unwrap()
    }

    pub(crate) async fn on_ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        // binance ws not required client send Ping, if we send Ping and would get Text timestamp response and StreamData parse fail
        // w.send(OpCode::Ping, b"").await?;
        w.send(OpCode::Pong, b"").await?;

        let now = common::time();
        if !self.listen_key.is_empty() && now - self.listen_key_created_at > 30 * 60 {
            self.rest.refresh_listen_key_pm(&self.listen_key).await?;
            self.listen_key_created_at = now;
        }
        Ok(())
    }
    pub(crate) fn take_sub(&mut self) -> Subscribe {
        let mut prev_sub = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev_sub);
        prev_sub
    }
    pub async fn send_params(
        params: Vec<String>,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        if params.is_empty() {
            return Err(Error::new("sub_or_unsub params is empty"));
        }
        let req = SubscriptionRequest {
            id: common::time(),
            method: if sub_or_unsub {
                SubReqMethod::Subscribe
            } else {
                SubReqMethod::Unsubscribe
            },
            params,
        };
        let req_str = sonic_rs::to_string(&req)?;
        log::info!("{}", req_str);
        w.send(OpCode::Text, req_str.as_bytes()).await?;
        loop {
            let (header, data) = r.receive().await?;
            if header.code != OpCode::Text {
                return Err(Error::new(&format!(
                    "unexpected message type {:?} {req_str}",
                    header.code
                )));
            }
            match sonic_rs::from_slice::<WsResponse>(data) {
                Err(e) => {
                    log::debug!("parse sub/unsub response error: {e}, received websocket message text: {}, sub/unsub request: {:?}", std::str::from_utf8(data).unwrap(), req);
                    continue;
                }
                Ok(resp) => {
                    if resp.id != req.id {
                        return Err(Error::new("invalid subscription response id"));
                    } else {
                        break;
                    }
                }
            }
        }
        Ok(())
    }
    pub(crate) async fn on_msg_(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        // Ping response not a json e.g. 1703669087933
        if msg.len() == 13 && msg[0].is_ascii_digit() {
            return Ok(None);
        }
        // let msg = sonic_rs::from_slice::<PmStream>(msg)
        //     .map_err(|e| Error::new(&format!("{e} {}", std::str::from_utf8(msg).unwrap())))?;
        self.on_payload_listen_key(std::str::from_utf8(msg).unwrap())
            .await
    }
    async fn on_payload_listen_key(&mut self, data: &str) -> Result<Option<u64>, Error> {
        if URL::is_spot() {
            log::info!("TODO payload_listen_key not handled: {data}");
            return Ok(None);
        }
        // println!("received payload: {data}");
        let payload = sonic_rs::from_str::<PmStream>(data)?;
        // dbg!(&payload);
        match payload {
            PmStream::AccountUpdate(update) => {
                if let Some(ref cb) = self.sub.pos_update_cb {
                    let items: Vec<Position> =
                        update.a.pos.iter().cloned().map(Into::into).collect();
                    for pos in items {
                        cb(pos).await;
                    }
                }
            }
            PmStream::OrderTradeUpdate(trade_update) => {
                if let Some(ref mut cb) = self.sub.order_update_cb {
                    let order = trade_update.o.into();
                    match cb {
                        OrderCallback::Sync(cb) => cb(order),
                        OrderCallback::Async(cb) => cb(order).await,
                    }
                }
            }
            PmStream::MarginOrderUpdate(margin_detail) => {
                if let Some(ref mut cb) = self.sub.order_update_cb {
                    let order = margin_detail.into();
                    match cb {
                        OrderCallback::Sync(cb) => cb(order),
                        OrderCallback::Async(cb) => cb(order).await,
                    }
                }
            }
            PmStream::RiskLevelChange => {
                log::warn!("unhandled payload");
            }
            PmStream::Unknown => {
                log::debug!("unhandled unknown PM stream");
            }
        }
        Ok(Some(common::time()))
    }
}

pub type BinanceAsyncPmWs = BinancePmAsyncSwapWs<BnPm>;
impl AsyncWs for BinanceAsyncPmWs {
    fn exchange(&self) -> Exchange {
        Exchange::BinancePm
    }
    fn ws_uri(&self) -> Uri {
        self.ws_url()
    }
    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        let mut params = Vec::new();
        if sub.order_update_cb.is_some() || sub.pos_update_cb.is_some() {
            if sub_or_unsub && self.listen_key.is_empty() {
                self.listen_key = self
                    .rest
                    .listen_key_req_create_pm(Method::POST, None)
                    .await?;
                self.listen_key_created_at = common::time();
            }
            params.push(self.listen_key.clone());
        }
        for chunk in params.chunks(30) {
            log::trace!("subscribe chunk {chunk:?}");
            Self::send_params(chunk.to_vec(), sub_or_unsub, r, w).await?;
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        self.sub = sub;
        Ok(())
    }
    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        self.on_msg_(msg).await
    }
    fn ping_interval_second(&self) -> u64 {
        55
    }
    async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        self.on_ping(w).await
    }
    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        self.take_sub()
    }

    fn need_new_ping(&self) -> bool {
        false
    }

    async fn new_ping(&mut self, _r: &mut WsRead, _w: &mut WsWrite) -> Result<(), Error> {
        std::unimplemented!()
    }

    fn need_reset_ping_on_msg(&self) -> bool {
        false
    }
}
