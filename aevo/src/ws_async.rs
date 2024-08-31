use super::prelude::*;
use crate::{
    consts,
    model::{AevoWsOrderList, AevoWsPositionList, AevoWsTickerList},
    ws::{WsReq, WsRsp},
};
use ex_core::{AsyncWs, BooktickerCallback, Exchange, Subscribe, WsRead, WsWrite};
use ws_tool::{frame::OpCode, http::Uri};

pub struct AevoWsAsync {
    id: u64,
    sub: Subscribe,
    api_key: String,
    api_secret: String,
}

impl AevoWsAsync {
    pub fn new(config: &ExConfig) -> Self {
        Self {
            id: 0,
            sub: Subscribe::default(),
            api_key: config.key.clone(),
            api_secret: config.secret.clone(),
        }
    }
}

impl AsyncWs for AevoWsAsync {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    fn ws_uri(&self) -> Uri {
        consts::AEVO_WS_END_POINT.parse().unwrap()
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
            reqs.push(WsReq::auth(&self.api_key, &self.api_secret));
        }
        if sub.order_update_cb.is_some() {
            reqs.push(WsReq::orders());
        }
        if sub.pos_update_cb.is_some() {
            reqs.push(WsReq::positions());
        }

        for req in &mut reqs {
            req.id = self.id;
            self.id += 1;
            log::info!("aevo ws {:?}", req.op);
            w.send(OpCode::Text, &req.to_vec()).await?;
        }

        self.sub = sub;

        Ok(())
    }

    /// 返回上次收到非 ping/pong/heartbeat 推送消息的 unix timestamp
    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        let msg = sonic_rs::from_slice::<WsRsp>(msg)?;
        if let Some(err) = msg.error {
            if !err.is_empty() {
                return Err(Error::new(&format!("{:?} {err:?}", msg.channel)));
            }
        }
        let channel = match msg.channel {
            Some(x) => x,
            None => return Ok(None),
        };

        let json = msg.data.unwrap();
        let json = json.get();

        let mut msg_time = None;
        if channel.starts_with(consts::CHANNEL_TICKER) {
            if let Some(cb) = self.sub.book_ticker_cb.as_mut() {
                let ticker_list = sonic_rs::from_str::<AevoWsTickerList>(json).expect(json);
                msg_time = Some(ticker_list.timestamp / (1e6 as u64));
                for ticker in ticker_list.tickers.into_iter() {
                    let timestamp = ticker_list.timestamp / 1_000_000;

                    let mut bookticker: BookTicker = ticker.clone().into();
                    bookticker.remote_time_ms = timestamp;
                    bookticker.local_time_ns = common::time_ns();
                    match cb {
                        BooktickerCallback::Async(cb) => cb(bookticker).await,
                        BooktickerCallback::Sync(cb) => cb(bookticker),
                    }

                    if let Some(cb) = self.sub.mark_price_cb.as_mut() {
                        cb(ex_core::model::MarkPrice {
                            time_ms: timestamp,
                            ..ticker.into()
                        })
                        .await;
                    }
                }
            }
        } else if channel == consts::CHANNEL_ORDERS {
            let cb = match self.sub.order_update_cb.as_mut() {
                Some(cb) => cb,
                None => return Ok(Some(common::time())),
            };
            let order_list = sonic_rs::from_str::<AevoWsOrderList>(json)?;
            msg_time = Some(order_list.timestamp);
            for order in order_list.orders.into_iter() {
                match cb {
                    ex_core::OrderCallback::Async(cb) => cb(order.into()).await,
                    ex_core::OrderCallback::Sync(cb) => cb(order.into()),
                }
            }
        } else if channel == consts::CHANNEL_POSITIONS {
            let cb = match self.sub.pos_update_cb.as_mut() {
                Some(cb) => cb,
                None => return Ok(Some(common::time())),
            };
            let position_list = sonic_rs::from_str::<AevoWsPositionList>(json)?;
            msg_time = Some(position_list.timestamp);
            for position in position_list.positions.into_iter() {
                cb(position.into()).await;
            }
        }

        Ok(msg_time)
    }

    fn ping_interval_second(&self) -> u64 {
        30
    }

    async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        w.send(OpCode::Ping, b"").await?;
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
    use crate::{common, consts};
    use ex_core::{ws_connect_async, BooktickerCallback};
    use ex_core::{AsyncWs, Subscribe, Symbol};
    use tokio::runtime::Runtime;

    use super::AevoWsAsync;

    const AEVO_CFG: &str = "aevo.toml";

    #[test]
    #[ignore = "need aevo.toml"]
    fn test_ws_async() {
        let config = common::load_config(AEVO_CFG);
        let mut aevo = AevoWsAsync::new(&config);

        let url = consts::AEVO_WS_END_POINT
            .parse::<ws_tool::http::Uri>()
            .unwrap();

        let rt = Runtime::new().unwrap();
        rt.block_on(async {
            let (mut wr, mut ww) = match ws_connect_async(&url, None).await {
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
                order_update_cb: Some(ex_core::OrderCallback::Async(Box::new(|order| {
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

            if let Err(err) = aevo.subscribe(sub, true, &mut wr, &mut ww).await {
                log::error!("subscribe failed: {}", err);
                return;
            }

            for i in 0..10 {
                log::info!("\n\niteration: {i}");
                let (_, msg) = wr.receive().await.unwrap();
                aevo.on_msg(msg).await.unwrap();
            }
        });
    }
}
