use super::{model::*, rest::BnSpot};
use crate::{
    base::*,
    swap::ws::{BinanceWs, BnAsyncWs, BOOK_TICKER},
};
use common::Error;

pub type BinanceSpotWs = BinanceWs<BnSpot>;
pub type BnSpotAsyncWs = BnAsyncWs<BnSpot>;

#[allow(dead_code, unused_variables)]
impl AsyncWs for BnSpotAsyncWs {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn ws_uri(&self) -> ws_tool::http::Uri {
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
        let symbols = Self::symbols_convert(&sub.symbols);
        if sub.book_ticker_cb.is_some() {
            for symbol in &symbols {
                params.push(format!("{symbol}@{BOOK_TICKER}"));
            }
        }
        if sub.order_update_cb.is_some() || sub.pos_update_cb.is_some() {
            if sub_or_unsub && self.listen_key.is_empty() {
                self.listen_key = self.rest.create_listen_key().await?;
                self.listen_key_created_at = common::time();
            }
            params.push(self.listen_key.clone());
        }
        Self::send_params(params, sub_or_unsub, r, w).await?;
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
}
