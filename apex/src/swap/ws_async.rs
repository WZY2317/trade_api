#![allow(unused)]

use crate::{
    consts,
    swap::model::{
        ApexWsOrderList, ApexWsPositionList, ApexWsTickerDelta, ApexWsTickerSnapshot, AuthParams,
        EXCHANGE,
    },
    swap::ws::{WsPushMessage, WsReq},
};
use common::Error;
use ex_core::{AsyncWs, ExConfig, Exchange, OrderCallback, Subscribe, WsRead, WsWrite};
use ws_tool::{frame::OpCode, http::Uri};

pub struct ApexSwapWsAsync {
    sub: Subscribe,
    auth_params: AuthParams,
    is_private: bool,
}

impl ApexSwapWsAsync {
    pub fn new(config: &ExConfig) -> Self {
        let auth_params = AuthParams {
            key: config.key.clone(),
            secret: config.secret.clone(),
            passphrase: config.passphrase.clone(),
        };
        Self {
            sub: Subscribe::default(),
            is_private: !auth_params.key.is_empty(),
            auth_params,
        }
    }
}

impl AsyncWs for ApexSwapWsAsync {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    fn ws_uri(&self) -> Uri {
        if self.is_private {
            consts::APEX_WS_PRIVATE_END_POINT.parse().unwrap()
        } else {
            consts::APEX_WS_PUBLIC_END_POINT.parse().unwrap()
        }
    }

    /// 注意取消订阅的时候，要取消的频道callback也要传入Some
    /// 交易所实现不会检查重复订阅和取消订阅不存在频道等非法请求，需策略自身保证订阅取消订阅的一致性
    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        _r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        let mut reqs = Vec::new();

        if sub.book_ticker_cb.is_some() {
            reqs.push(WsReq::ticker(sub.symbols.clone()));
        }

        if sub_or_unsub && (sub.order_update_cb.is_some() || sub.pos_update_cb.is_some()) {
            let auth = WsReq::auth(&self.auth_params)?;
            reqs.push(auth);
        }
        if sub.order_update_cb.is_some() || sub.pos_update_cb.is_some() {
            reqs.push(WsReq::ws_accounts_v1());
        }

        for req in &mut reqs {
            log::info!("apex ws {:?}", req.op);
            w.send(OpCode::Text, &req.to_vec()).await?;
        }

        self.sub = sub;

        Ok(())
    }

    /// 返回上次收到非 ping/pong/heartbeat 推送消息的 unix timestamp
    async fn on_msg(&mut self, data: &[u8], w: &mut WsWrite) -> Result<Option<u64>, Error> {
        #[cfg(debug_assertions)]
        log::debug!(
            "\nis_private: {}, raw websocket msg: {:?}\n",
            self.is_private,
            String::from_utf8(data.to_vec())?
        );

        match sonic_rs::from_slice::<WsPushMessage>(data)? {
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
                // https://api-docs.pro.apex.exchange/?python#private-websocket-subscription-success-push-data
                let contents = msg.contents.as_raw_str();
                if let Some(cb) = self.sub.order_update_cb.as_mut() {
                    log::trace!("orders json_str: {}", contents);
                    let order_list = sonic_rs::from_str::<ApexWsOrderList>(contents)?;
                    for order in order_list.orders.into_iter() {
                        match cb {
                            OrderCallback::Async(cb) => cb(order.into()).await,
                            OrderCallback::Sync(cb) => cb(order.into()),
                        }
                    }
                }
                if let Some(cb) = self.sub.pos_update_cb.as_mut() {
                    log::trace!("positions json_str: {}", contents);
                    let position_list = sonic_rs::from_str::<ApexWsPositionList>(contents)?;
                    for position in position_list.positions.into_iter() {
                        cb(position.into()).await;
                    }
                }
                Ok(Some(msg.timestamp))
            }
            WsPushMessage::SubscribeReq(req) => {
                log::debug!("req: {:?}", req);
                if req.op == "ping" {
                    w.send(OpCode::Text, &WsReq::pong().to_vec()).await?;
                }
                Ok(None)
            }
            WsPushMessage::SubscribeRsp(rsp) => {
                if !rsp.success {
                    let err_msg = format!("sub failed: {:?} {:?}", rsp.ret_msg, rsp.request);
                    return Err(Error::new(&err_msg));
                }
                Ok(None)
            }
        }
    }

    // https://api-docs.pro.apex.exchange/?python#public-websocket-heartbeat-packet
    // we recommend that you send the ping heartbeat packet every 15 seconds
    fn ping_interval_second(&self) -> u64 {
        10
    }

    async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        w.send(OpCode::Text, &WsReq::ping().to_vec()).await?;
        Ok(())
    }

    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        let mut prev_sub = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev_sub);
        prev_sub
    }
}

#[cfg(test)]
mod tests {
    use crate::{consts, swap::common};
    use ex_core::{
        ws_connect_async, AsyncWs, BooktickerCallback, ExConfig, OrderCallback, Subscribe, Symbol,
    };
    use tokio::runtime::Runtime;

    use super::ApexSwapWsAsync;

    const AEVO_CFG: &str = "apex.toml";

    #[test]
    #[ignore]
    fn test_ws_async_public() {
        let mut apex = ApexSwapWsAsync::new(&ExConfig::default());

        let url = consts::APEX_WS_PUBLIC_END_POINT
            .parse::<ws_tool::http::Uri>()
            .unwrap();

        let rt = Runtime::new().unwrap();
        rt.block_on(async {
            let (mut wr, mut ww) = match ws_connect_async(&url).await {
                Ok((wr, ww)) => (wr, ww),
                Err(err) => {
                    log::error!("connect failed: {}", err);
                    return;
                }
            };

            let sub = Subscribe {
                book_ticker_cb: Some(BooktickerCallback::Async(Box::new(|ticker| {
                    Box::pin(async move {
                        log::info!("ticker: {:?}", ticker);
                    })
                }))),
                symbols: vec![Symbol::new("ETH")],
                ..Default::default()
            };

            if let Err(err) = apex.subscribe(sub, true, &mut wr, &mut ww).await {
                log::error!("subscribe failed: {}", err);
                return;
            }

            for i in 0..5 {
                log::info!("\n\niteration: {i}");
                let (_, msg) = wr.receive().await.unwrap();
                apex.on_msg(msg, &mut ww).await.unwrap();
            }
        });
    }

    #[test]
    #[ignore = "need apex.toml"]
    fn test_ws_async_private() {
        let config = common::load_config(AEVO_CFG);
        let mut apex = ApexSwapWsAsync::new(&config);

        let url = consts::APEX_WS_PRIVATE_END_POINT
            .parse::<ws_tool::http::Uri>()
            .unwrap();

        let rt = Runtime::new().unwrap();
        rt.block_on(async {
            let (mut wr, mut ww) = match ws_connect_async(&url).await {
                Ok((wr, ww)) => (wr, ww),
                Err(err) => {
                    log::error!("connect failed: {}", err);
                    return;
                }
            };

            let sub = Subscribe {
                order_update_cb: Some(OrderCallback::Async(Box::new(|order| {
                    Box::pin(async move {
                        log::info!("order: {:?}", order);
                    })
                }))),
                pos_update_cb: Some(Box::new(|position| {
                    Box::pin(async move {
                        log::info!("position: {:?}", position);
                    })
                })),
                symbols: vec![Symbol::new("ETH")],
                ..Default::default()
            };

            if let Err(err) = apex.subscribe(sub, true, &mut wr, &mut ww).await {
                log::error!("subscribe failed: {}", err);
                return;
            }

            for i in 0..5 {
                log::info!("\n\niteration: {i}");
                let (_, msg) = wr.receive().await.unwrap();
                apex.on_msg(msg, &mut ww).await.unwrap();
            }
        });
    }
}
