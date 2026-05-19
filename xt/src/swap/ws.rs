#![allow(dead_code)]

use crate::base::ws::{AsyncWs, Subscribe, SubscribeDepthLevel, WsRead, WsWrite};
use crate::base::{self, model::OrderBook};
use crate::swap::model::PrefixMulExt;
use common::Error;
use hmac::Mac;
use http::Uri;
use rust_decimal::Decimal;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::str::FromStr;
use url::Url;
use ws_tool::frame::OpCode;

const WS_MARKET: &str = "wss://fstream.xt.com/ws/market";
const WS_USER: &str = "wss://fstream.xt.com/ws/user";
const HOST: &str = "https://fapi.xt.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XtWsKind {
    Market,
    User,
}

#[derive(Default)]
struct XtLocalOrderBook {
    order_book: OrderBook,
    /// lastUpdateId in local book.
    last_update_id: u64,
    /// whether snapshot applied and ready to update.
    initialized: bool,
    /// sequence broken, need reinit from snapshot.
    needs_reinit: bool,
    /// buffered updates before snapshot.
    pending: VecDeque<XtDepthUpdate>,
}

impl XtLocalOrderBook {
    fn set_snapshot(&mut self, last_update_id: u64, order_book: OrderBook) {
        self.order_book = order_book;
        self.last_update_id = last_update_id;
        self.initialized = true;
        self.needs_reinit = false;
    }

    fn update(&mut self, up: XtDepthUpdate) -> Result<Option<OrderBook>, Error> {
        if !self.initialized {
            self.pending.push_back(up);
            return Ok(None);
        }

        // Drop any event that's already included in snapshot.
        if up.u <= self.last_update_id {
            return Ok(None);
        }

        // First event after snapshot must satisfy: fu <= lastUpdateId+1 <= u
        if up.pu == 0 {
            // should never happen for incremental stream; tolerate.
        }

        if up.fu <= self.last_update_id + 1 && up.u > self.last_update_id {
            // ok (covers first after snapshot)
        } else if up.pu != self.last_update_id {
            // out of sequence: buffer this update and mark for snapshot reinit.
            self.needs_reinit = true;
            self.initialized = false;
            self.pending.push_back(up);
            return Ok(None);
        }

        self.order_book.update(up.asks, up.bids);
        self.last_update_id = up.u;
        Ok(Some(self.order_book.clone()))
    }
}

#[derive(Clone, Debug)]
struct XtDepthUpdate {
    s: String,
    pu: u64,
    fu: u64,
    u: u64,
    asks: Vec<(Decimal, Decimal)>,
    bids: Vec<(Decimal, Decimal)>,
    t: u64,
}

#[derive(serde::Deserialize, Debug)]
struct XtWsEnvelope<T> {
    topic: String,
    event: String,
    data: T,
}

#[derive(serde::Deserialize)]
struct XtWsDepthUpdateData {
    s: String,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    pu: u64,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    fu: u64,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    u: u64,
    a: Vec<(String, String)>,
    b: Vec<(String, String)>,
    t: u64,
}

#[derive(serde::Deserialize)]
struct XtWsLimitedDepthData {
    id: String,
    s: String,
    a: Vec<(String, String)>,
    b: Vec<(String, String)>,
    t: u64,
}

#[derive(serde::Deserialize)]
struct XtResp<T> {
    #[serde(rename = "returnCode")]
    return_code: i32,
    #[serde(default)]
    error: Option<serde_json::Value>,
    result: T,
}

#[derive(serde::Deserialize)]
struct XtDepthSnapshot {
    #[serde(rename = "t")]
    t: u64,
    #[serde(rename = "s")]
    s: String,
    #[serde(rename = "u")]
    u: u64,
    #[serde(rename = "a")]
    asks: Vec<(String, String)>,
    #[serde(rename = "b")]
    bids: Vec<(String, String)>,
}

fn parse_levels(level: SubscribeDepthLevel) -> u32 {
    match level {
        SubscribeDepthLevel::Full => 500,
        SubscribeDepthLevel::Level1 => 5,
        SubscribeDepthLevel::Level5 => 5,
        SubscribeDepthLevel::Level10 => 10,
        SubscribeDepthLevel::Level20 => 20,
        SubscribeDepthLevel::Level50 => 50,
    }
}

fn to_xt_symbol(sym: &base::Symbol) -> String {
    crate::swap::model::XtSymbol::new(sym.clone()).to_xt_string()
}

fn symbol_from_xt(s: &str) -> base::Symbol {
    crate::swap::model::XtSymbol::from_str(s)
        .map(|x| x.inner)
        .unwrap_or_else(|_| base::Symbol::new(s))
}

fn parse_levels_book(
    exchange: base::Exchange,
    symbol: base::Symbol,
    t: u64,
    asks: Vec<(String, String)>,
    bids: Vec<(String, String)>,
) -> OrderBook {
    let prefix_mul = crate::swap::model::SWAP_SYMBOL_TO_PREFIX_MUL
        .get(&symbol.base)
        .copied()
        .unwrap_or(1);
    let mut asks = asks
        .into_iter()
        .filter_map(|(p, q)| Some((p.parse::<Decimal>().ok()?, q.parse::<Decimal>().ok()?)))
        .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
        .collect::<Vec<_>>();
    let mut bids = bids
        .into_iter()
        .filter_map(|(p, q)| Some((p.parse::<Decimal>().ok()?, q.parse::<Decimal>().ok()?)))
        .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
        .collect::<Vec<_>>();

    asks.sort_by(|a, b| a.0.cmp(&b.0));
    bids.sort_by(|a, b| b.0.cmp(&a.0));

    OrderBook {
        exchange,
        symbol,
        time_ms: t,
        asks,
        bids,
    }
}

pub struct XtSwapAsyncWs {
    sub: Subscribe,
    http: reqwest::Client,
    local_books: FxHashMap<String, XtLocalOrderBook>,
    depth_level: SubscribeDepthLevel,
    ws_kind: XtWsKind,
    config: base::ExConfig,
    listen_key: String,
    listen_key_created_at_s: u64,
    /// 收到服务端 "ping" 后需要回复 "pong"
    pending_pong: bool,
}

impl XtSwapAsyncWs {
    pub fn new(conf: base::ExConfig) -> Self {
        Self::new_with_kind(conf, XtWsKind::Market)
    }

    pub fn new_with_kind(conf: base::ExConfig, ws_kind: XtWsKind) -> Self {
        Self {
            sub: Subscribe::default(),
            http: reqwest::Client::new(),
            local_books: FxHashMap::default(),
            depth_level: SubscribeDepthLevel::Full,
            ws_kind,
            config: conf,
            listen_key: String::new(),
            listen_key_created_at_s: 0,
            pending_pong: false,
        }
    }

    fn has_private(sub: &Subscribe) -> bool {
        sub.order_update_cb.is_some()
            || sub.execution_update_cb.is_some()
            || sub.account_update_cb.is_some()
    }

    fn has_public(sub: &Subscribe) -> bool {
        sub.depth_cb.is_some()
    }

    fn sign_query(&self, path: &str, query: &str, ts_ms: u64) -> Result<String, Error> {
        let fixed_header = format!(
            "validate-appkey={}&validate-timestamp={}",
            self.config.key, ts_ms
        );
        // XT futures signature string rule:
        // - fixed headers + `#` + request path
        // - if query is non-empty, append `#` + query_string
        // - if query is empty, DO NOT append trailing `#`
        let original = if query.is_empty() {
            format!("{fixed_header}#{path}")
        } else {
            format!("{fixed_header}#{path}#{query}")
        };
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(self.config.secret.as_bytes())
            .map_err(|e| Error::new(&e.to_string()))?;
        mac.update(original.as_bytes());
        let bytes = mac.finalize().into_bytes();
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    async fn get_listen_key(&mut self) -> Result<String, Error> {
        let path = "/future/user/v1/user/listen-key";
        let ts = common::time_ms();
        let sig = self.sign_query(path, "", ts)?;
        let base = Url::parse(HOST).unwrap();
        let url = base.join(path).unwrap();
        let bytes = self
            .http
            .get(url)
            .header("validate-appkey", &self.config.key)
            .header("validate-timestamp", ts)
            .header("validate-signature", sig)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send()
            .await?
            .bytes()
            .await?;

        // The doc example is inconsistent; extract token robustly.
        let v: serde_json::Value = sonic_rs::from_slice(&bytes)?;
        let listen_key = v
            .get("result")
            .and_then(|r| {
                if let Some(s) = r.as_str() {
                    return Some(s.to_string());
                }
                r.get("listenKey")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
            })
            .or_else(|| {
                v.get("listenKey")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_default();

        if listen_key.is_empty() {
            return Err(Error::new(&format!("xt get_listen_key failed: {v}")));
        }

        self.listen_key_created_at_s = common::time();
        self.listen_key = listen_key.clone();
        Ok(listen_key)
    }

    async fn fetch_snapshot(&self, xt_symbol: &str, level: u32) -> Result<XtDepthSnapshot, Error> {
        // Doc mentions /future/market/v1/public/depth, but actual working endpoint is /q/depth.
        // Ref: https://doc.xt.com/zh-CN/docs/futures/WebsocKetV2/OrderbookManage
        let base = Url::parse(HOST).unwrap();
        let url = base.join("/future/market/v1/public/q/depth").unwrap();
        let level = level.to_string();
        let url = Url::parse_with_params(
            url.as_str(),
            &[("symbol", xt_symbol), ("level", level.as_str())],
        )?;
        let bytes = self.http.get(url).send().await?.bytes().await?;
        let resp: XtResp<XtDepthSnapshot> = sonic_rs::from_slice(&bytes)?;
        if resp.return_code != 0 {
            return Err(Error::new("xt depth snapshot returnCode != 0"));
        }
        Ok(resp.result)
    }

    fn build_sub_params(sub: &Subscribe) -> Vec<String> {
        if sub.symbols.is_empty() {
            return Vec::new();
        }
        let level = sub.depth_level.unwrap_or(SubscribeDepthLevel::Full);
        let mut out = Vec::new();
        if sub.depth_cb.is_some() {
            for s in &sub.symbols {
                let sym = to_xt_symbol(s);
                if level == SubscribeDepthLevel::Full {
                    out.push(format!("depth_update@{sym},100ms"));
                } else {
                    let lv = parse_levels(level);
                    out.push(format!("depth@{sym},{lv},100ms"));
                }
            }
        }
        if sub.book_ticker_cb.is_some() {
            // XT futures WS doesn't provide a dedicated bookTicker channel; derive from limited depth.
            // Use 5-level depth and take best bid/ask.
            for s in &sub.symbols {
                let sym = to_xt_symbol(s);
                out.push(format!("depth@{sym},5,100ms"));
            }
        }
        out
    }

    fn build_user_sub_params(&self, sub: &Subscribe, listen_key: &str) -> Vec<String> {
        let mut out = Vec::new();
        if sub.order_update_cb.is_some() {
            out.push(format!("order@{listen_key}"));
        }
        if sub.execution_update_cb.is_some() {
            out.push(format!("trade@{listen_key}"));
        }
        if sub.account_update_cb.is_some() {
            out.push(format!("balance@{listen_key}"));
        }
        out
    }

    fn flush_pending(&mut self, key: &str) -> Result<Option<OrderBook>, Error> {
        let mut last = None;
        let pending = self
            .local_books
            .get_mut(key)
            .map(|b| std::mem::take(&mut b.pending))
            .unwrap_or_default();
        for up in pending {
            if let Some(ob) = self.local_books.get_mut(key).unwrap().update(up)? {
                last = Some(ob);
            }
        }
        Ok(last)
    }

    async fn reinit_from_snapshot(&mut self, xt_symbol: &str, level: u32) -> Result<(), Error> {
        let symbol = symbol_from_xt(xt_symbol);
        let snap = self.fetch_snapshot(xt_symbol, level).await?;
        let ob = parse_levels_book(self.exchange(), symbol, snap.t, snap.asks, snap.bids);
        let book = self.local_books.entry(xt_symbol.to_string()).or_default();
        book.set_snapshot(snap.u, ob);
        let _ = self.flush_pending(xt_symbol)?;
        Ok(())
    }
}

impl AsyncWs for XtSwapAsyncWs {
    fn exchange(&self) -> base::Exchange {
        base::Exchange::XtSwap
    }

    fn ws_uri(&self) -> Uri {
        match self.ws_kind {
            XtWsKind::Market => WS_MARKET.parse().unwrap(),
            XtWsKind::User => WS_USER.parse().unwrap(),
        }
    }

    async fn subscribe(
        &mut self,
        sub: Subscribe,
        sub_or_unsub: bool,
        _r: &mut WsRead,
        w: &mut WsWrite,
    ) -> Result<(), Error> {
        self.depth_level = sub.depth_level.unwrap_or(SubscribeDepthLevel::Full);
        // Validate ws kind routing
        if self.ws_kind == XtWsKind::Market && Self::has_private(&sub) {
            return Err(Error::new(
                "xt ws kind mismatch: private subscribe on market ws",
            ));
        }
        if self.ws_kind == XtWsKind::User && Self::has_public(&sub) {
            return Err(Error::new(
                "xt ws kind mismatch: public subscribe on user ws",
            ));
        }

        self.sub = sub;

        let params = if self.ws_kind == XtWsKind::Market {
            Self::build_sub_params(&self.sub)
        } else {
            if self.listen_key.is_empty()
                || common::time().saturating_sub(self.listen_key_created_at_s) > 30 * 60
            {
                let _ = self.get_listen_key().await?;
            }
            self.build_user_sub_params(&self.sub, &self.listen_key)
        };
        if params.is_empty() {
            return Ok(());
        }

        #[derive(serde::Serialize)]
        struct Req<'a> {
            method: &'a str,
            params: Vec<String>,
            id: String,
        }
        let req = Req {
            method: if sub_or_unsub {
                "SUBSCRIBE"
            } else {
                "UNSUBSCRIBE"
            },
            params,
            id: common::time_ms().to_string(),
        };
        let s = sonic_rs::to_string(&req)?;
        w.send(OpCode::Text, s.as_bytes()).await?;

        // For incremental depth, initialize local books with REST snapshot then replay cached events.
        if self.ws_kind == XtWsKind::Market
            && sub_or_unsub
            && self.sub.depth_cb.is_some()
            && self.depth_level == SubscribeDepthLevel::Full
        {
            let symbols = self.sub.symbols.clone();
            for sym in &symbols {
                let xt_sym = to_xt_symbol(sym);
                let snap = self.fetch_snapshot(&xt_sym, 500).await?;
                let ob =
                    parse_levels_book(self.exchange(), sym.clone(), snap.t, snap.asks, snap.bids);
                let key = xt_sym.clone();
                self.local_books
                    .entry(key.clone())
                    .or_default()
                    .set_snapshot(snap.u, ob);
                let _ = self.flush_pending(&key)?;
            }
        }

        Ok(())
    }

    async fn on_msg(&mut self, msg: &[u8]) -> Result<Option<u64>, Error> {
        // XT 的应用层 ping/pong 是纯文本 "ping" / "pong"
        if msg == b"pong" {
            log::debug!("xt ws pong: kind={:?}", self.ws_kind);
            return Ok(Some(common::time()));
        }
        if msg == b"ping" {
            log::debug!(
                "xt ws ping received, will reply pong: kind={:?}",
                self.ws_kind
            );
            self.pending_pong = true;
            return Ok(Some(common::time()));
        }

        // Many messages are JSON; ignore non-JSON.
        if msg.is_empty() || (msg[0] != b'{' && msg[0] != b'[') {
            return Ok(None);
        }
        if self.ws_kind == XtWsKind::User {
            // subscription ack: {"id":"...","code":0,"msg":"success"}
            if let Ok(v) = sonic_rs::from_slice::<serde_json::Value>(msg) {
                if let Some(s) = v.get("msg").and_then(|x| x.as_str()) {
                    if s.contains("invalid_listenkey") || s.contains("invalid_listen_key") {
                        self.listen_key.clear();
                    }
                }
            }

            // order push
            if let Ok(env) = sonic_rs::from_slice::<XtWsEnvelope<XtUserOrderData>>(msg) {
                if env.topic == "order" {
                    if let Some(ref mut cb) = self.sub.order_update_cb {
                        let order = env.data.to_base();
                        match cb {
                            crate::base::ws::OrderCallback::Sync(f) => f(order),
                            crate::base::ws::OrderCallback::Async(f) => f(order).await,
                        }
                    }
                    return Ok(Some(common::time()));
                }
            }
            // trade push => execution
            if let Ok(env) = sonic_rs::from_slice::<XtWsEnvelope<XtUserTradeData>>(msg) {
                if env.topic == "trade" {
                    if let Some(ref mut cb) = self.sub.execution_update_cb {
                        let exec = env.data.to_execution();
                        match cb {
                            crate::base::ws::ExecutionCallback::Sync(f) => f(exec),
                            crate::base::ws::ExecutionCallback::Async(f) => f(exec).await,
                        }
                    }
                    return Ok(Some(common::time()));
                }
            }
            // balance push
            if let Ok(env) = sonic_rs::from_slice::<XtWsEnvelope<XtUserBalanceData>>(msg) {
                if env.topic == "balance" {
                    if let Some(ref cb) = self.sub.account_update_cb {
                        if env.data.coin.eq_ignore_ascii_case(base::USDT)
                            && env.data.underlying_type == 2
                        {
                            let frozen = env.data.open_order_margin_frozen
                                + env.data.isolated_margin
                                + env.data.crossed_margin;
                            let available = (env.data.wallet_balance - frozen).max(Decimal::ZERO);
                            cb(base::BalanceWs {
                                total: env.data.wallet_balance,
                                available: Some(available),
                            })
                            .await;
                        }
                    }
                    return Ok(Some(common::time()));
                }
            }

            return Ok(None);
        }

        // Try parse as depth_update first, then depth.
        if let Ok(env) = sonic_rs::from_slice::<XtWsEnvelope<XtWsDepthUpdateData>>(msg) {
            if env.topic == "depth_update" || env.event.starts_with("depth_update@") {
                let d = env.data;
                let base_raw = d.s.split('_').next().unwrap_or("").to_ascii_uppercase();
                let (prefix_mul, _base) = crate::swap::model::split_prefix_mul(&base_raw);
                let asks =
                    d.a.into_iter()
                        .filter_map(|(p, q)| {
                            Some((p.parse::<Decimal>().ok()?, q.parse::<Decimal>().ok()?))
                        })
                        .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
                        .collect::<Vec<_>>();
                let bids =
                    d.b.into_iter()
                        .filter_map(|(p, q)| {
                            Some((p.parse::<Decimal>().ok()?, q.parse::<Decimal>().ok()?))
                        })
                        .map(|(p, q)| (prefix_mul.price2base(p), prefix_mul.qty2base(q)))
                        .collect::<Vec<_>>();
                let up = XtDepthUpdate {
                    s: d.s.clone(),
                    pu: d.pu,
                    fu: d.fu,
                    u: d.u,
                    asks,
                    bids,
                    t: d.t,
                };

                let key = d.s;
                let book = self.local_books.entry(key.clone()).or_default();
                if !book.initialized {
                    book.pending.push_back(up);
                    // If we are full-depth mode and sequence was broken, try to reinit now.
                    if self.depth_level == SubscribeDepthLevel::Full && book.needs_reinit {
                        self.reinit_from_snapshot(&key, 500).await?;
                    }
                    return Ok(Some(common::time()));
                }
                if let Some(ob) = book.update(up)? {
                    let bt = self
                        .sub
                        .book_ticker_cb
                        .as_ref()
                        .map(|_| base::BookTicker::from(&ob));
                    if let Some(cb) = &self.sub.depth_cb {
                        cb(ob).await;
                    }
                    if let (Some(bt), Some(ref mut cb)) = (bt, self.sub.book_ticker_cb.as_mut()) {
                        match cb {
                            crate::base::ws::BooktickerCallback::Sync(f) => f(bt),
                            crate::base::ws::BooktickerCallback::Async(f) => f(bt).await,
                        }
                    }
                } else {
                    // out-of-sequence buffered, reinit immediately
                    let needs_reinit = self
                        .local_books
                        .get(&key)
                        .map(|b| b.needs_reinit)
                        .unwrap_or(false);
                    if self.depth_level == SubscribeDepthLevel::Full && needs_reinit {
                        self.reinit_from_snapshot(&key, 500).await?;
                    }
                }
                return Ok(Some(common::time()));
            }
        }

        if let Ok(env) = sonic_rs::from_slice::<XtWsEnvelope<XtWsLimitedDepthData>>(msg) {
            if env.topic == "depth" {
                let d = env.data;
                let symbol = symbol_from_xt(&d.s);
                let ob = parse_levels_book(self.exchange(), symbol, d.t, d.a, d.b);
                let bt = self
                    .sub
                    .book_ticker_cb
                    .as_ref()
                    .map(|_| base::BookTicker::from(&ob));
                if let Some(cb) = &self.sub.depth_cb {
                    cb(ob).await;
                }
                if let (Some(bt), Some(ref mut cb)) = (bt, self.sub.book_ticker_cb.as_mut()) {
                    match cb {
                        crate::base::ws::BooktickerCallback::Sync(f) => f(bt),
                        crate::base::ws::BooktickerCallback::Async(f) => f(bt).await,
                    }
                }
                return Ok(Some(common::time()));
            }
        }

        Ok(None)
    }

    fn ping_interval_second(&self) -> u64 {
        // XT 约 40-60s 断线，10s 间隔确保断线前多次 ping/pong
        20
    }

    fn need_reset_ping_on_msg(&self) -> bool {
        false
    }

    async fn ping(&mut self, w: &mut WsWrite) -> Result<(), Error> {
        if self.pending_pong {
            w.send(OpCode::Text, b"pong").await?;
            self.pending_pong = false;
        }
        // 发 text "ping": 依赖 reconnect() 中 xt.com 检测 → enable_deflate=false
        // 无 deflate 时 text "ping" 不会被压缩 (RSV1=0), XT 正常回复 text "pong"
        w.send(OpCode::Text, b"ping").await?;
        Ok(())
    }

    fn take_prev_subscribe_when_reconnect(&mut self) -> Subscribe {
        let mut prev = Subscribe::default();
        std::mem::swap(&mut self.sub, &mut prev);
        prev
    }
}

#[derive(serde::Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct XtUserOrderData {
    symbol: String,
    #[serde(rename = "orderId")]
    order_id: String,
    #[serde(rename = "clientOrderId", default)]
    client_order_id: String,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    orig_qty: Decimal,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    executed_qty: Decimal,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    avg_price: Decimal,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    price: Decimal,
    order_side: String,
    time_in_force: String,
    position_side: String,
    state: String,
    order_type: String,

    #[serde(default, deserialize_with = "common::serde_aux::de_from_num_or_str")]
    margin_frozen: Decimal,
    #[serde(default)]
    source_type: String,
    #[serde(default)]
    typ: String,
    #[serde(default, deserialize_with = "common::serde_aux::de_from_num_or_str")]
    created_time: u64,
    #[serde(default, deserialize_with = "common::serde_aux::de_from_num_or_str")]
    leverage: u8,
    #[serde(default)]
    position_type: String,
}

impl XtUserOrderData {
    fn to_base(self) -> base::Order {
        let symbol = symbol_from_xt(&self.symbol);
        let cs = crate::swap::model::contract_size_by_base(&symbol.base);
        base::Order {
            exchange: base::Exchange::XtSwap,
            symbol,
            side: if self.order_side == "BUY" {
                base::Side::Buy
            } else {
                base::Side::Sell
            },
            typ: if self.order_type == "LIMIT" {
                base::OrderType::Limit
            } else {
                base::OrderType::Market
            },
            time_in_force: match self.time_in_force.as_str() {
                "IOC" => base::TimeInForce::IOC,
                "FOK" => base::TimeInForce::FOK,
                "GTX" => base::TimeInForce::MakerOnly,
                _ => base::TimeInForce::GTC,
            },
            order_id: self.order_id,
            custom_order_id: if self.client_order_id.is_empty() {
                None
            } else {
                Some(self.client_order_id)
            },
            // XT returns contracts; convert back to qty.
            amount: self.orig_qty * cs,
            filled_amount: self.executed_qty * cs,
            avg_price: self.avg_price,
            price: Some(self.price),
            // These fields are not directly provided by XT order push; keep consistent defaults.
            reduce_only: false,
            // Use createdTime as tick time for ordering.
            tick_ns: (self.created_time as i64) * 1_000_000,
            state: match self.state.as_str() {
                "NEW" => base::OrderState::New,
                "PARTIALLY_FILLED" => base::OrderState::PartiallyFilled,
                "FILLED" => base::OrderState::Filled,
                "CANCELED" | "PARTIALLY_CANCELED" => base::OrderState::Cancelled,
                "REJECTED" => base::OrderState::Expired,
                "EXPIRED" => base::OrderState::Expired,
                _ => base::OrderState::PendingNew,
            },
            position_side: if self.position_side == "LONG" {
                base::PosSide::Long
            } else {
                base::PosSide::Short
            },
            ..Default::default()
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct XtUserTradeData {
    #[serde(rename = "orderId")]
    order_id: String,
    #[serde(rename = "clientOrderId", default)]
    client_order_id: String,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    price: Decimal,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    quantity: Decimal,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    timestamp: u64,
    symbol: String,
    order_side: String,
    #[serde(default)]
    position_side: String,
    #[serde(default)]
    is_maker: Option<bool>,
    #[serde(default)]
    fee: Option<Decimal>,
}

impl XtUserTradeData {
    fn to_execution(self) -> base::Execution {
        let symbol = symbol_from_xt(&self.symbol);
        let cs = crate::swap::model::contract_size_by_base(&symbol.base);
        base::Execution {
            time_ms: self.timestamp,
            local_time_ms: common::time_ms(),
            exchange: base::Exchange::XtSwap,
            symbol,
            execution_type: base::ExecutionType::Trade,
            last_price: self.price,
            // XT returns contracts; convert back to qty.
            last_amount: self.quantity * cs,
            order_id: self.order_id,
            custom_order_id: self.client_order_id,
            filled_amount: self.quantity * cs,
            average_price: self.price,
            side: Some(if self.order_side == "BUY" {
                base::Side::Buy
            } else {
                base::Side::Sell
            }),
            fee: self.fee.map(|f| base::Fee {
                fee: f,
                fee_ccy: base::USDT.to_string(),
            }),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct XtUserBalanceData {
    coin: String,
    #[serde(rename = "underlyingType")]
    underlying_type: u8,
    #[serde(deserialize_with = "common::serde_aux::de_from_num_or_str")]
    wallet_balance: Decimal,
    #[serde(default, deserialize_with = "common::serde_aux::de_from_num_or_str")]
    open_order_margin_frozen: Decimal,
    #[serde(default, deserialize_with = "common::serde_aux::de_from_num_or_str")]
    isolated_margin: Decimal,
    #[serde(default, deserialize_with = "common::serde_aux::de_from_num_or_str")]
    crossed_margin: Decimal,
}

#[cfg(test)]
mod tests {
    use super::*;
    use ex_core::{ExConfig, Symbol};
    use rust_decimal_macros::dec;
    use std::time::Duration;
    use tokio::sync::mpsc;

    #[test]
    fn test_local_book_snapshot_and_updates_sequence() {
        let symbol: base::Symbol = "BTC".into();
        let mut b = XtLocalOrderBook::default();
        b.set_snapshot(
            120,
            OrderBook {
                exchange: base::Exchange::XtSwap,
                symbol,
                time_ms: 0,
                asks: vec![(dec!(101), dec!(1))],
                bids: vec![(dec!(100), dec!(2))],
            },
        );

        // first update overlapping snapshot: fu <= 121 <= u
        let up1 = XtDepthUpdate {
            s: "btc_usdt".to_string(),
            pu: 120,
            fu: 121,
            u: 123,
            asks: vec![(dec!(101), dec!(0)), (dec!(102), dec!(3))],
            bids: vec![(dec!(99), dec!(4))],
            t: 1,
        };
        let ob = b.update(up1).unwrap().unwrap();
        assert_eq!(b.last_update_id, 123);
        assert!(ob.asks.iter().any(|x| x.0 == dec!(102)));

        // next update must have pu == prev u
        let up2 = XtDepthUpdate {
            s: "btc_usdt".to_string(),
            pu: 123,
            fu: 124,
            u: 124,
            asks: vec![(dec!(102), dec!(1))],
            bids: vec![(dec!(99), dec!(0))],
            t: 2,
        };
        let ob = b.update(up2).unwrap().unwrap();
        assert_eq!(b.last_update_id, 124);
        assert!(ob.bids.iter().all(|x| x.0 != dec!(99)));
    }

    #[test]
    fn test_local_book_out_of_sequence_marks_reinit_and_buffers() {
        let symbol: base::Symbol = "BTC".into();
        let mut b = XtLocalOrderBook::default();
        b.set_snapshot(
            10,
            OrderBook {
                exchange: base::Exchange::XtSwap,
                symbol,
                time_ms: 0,
                asks: vec![(dec!(101), dec!(1))],
                bids: vec![(dec!(100), dec!(2))],
            },
        );

        // pu not equal to last_update_id => mark needs_reinit and buffer
        let up = XtDepthUpdate {
            s: "btc_usdt".to_string(),
            pu: 8,
            fu: 20,
            u: 21,
            asks: vec![(dec!(101), dec!(2))],
            bids: vec![],
            t: 1,
        };
        assert!(b.update(up).unwrap().is_none());
        assert!(!b.initialized);
        assert!(b.needs_reinit);
        assert_eq!(b.pending.len(), 1);
    }

    #[test]
    fn test_user_order_mapping_from_docs_example() {
        let json = br#"{
          "topic":"order",
          "event":"order@123",
          "data":{
            "symbol":"btc_usdt",
            "orderId":"1234",
            "origQty":"10",
            "avgPrice":"101",
            "price":"100",
            "executedQty":"2",
            "orderSide":"BUY",
            "timeInForce":"IOC",
            "positionSide":"LONG",
            "marginFrozen":"3",
            "sourceType":"DEFAULT",
            "type":"ORDER",
            "state":"PARTIALLY_FILLED",
            "createdTime":1731231231,
            "leverage":20,
            "positionType":"ISOLATED",
            "orderType":"LIMIT"
          }
        }"#;
        let env: XtWsEnvelope<XtUserOrderData> = sonic_rs::from_slice(json).unwrap();
        let o = env.data.to_base();
        assert_eq!(o.exchange, base::Exchange::XtSwap);
        assert_eq!(o.symbol, symbol_from_xt("btc_usdt"));
        assert_eq!(o.side, base::Side::Buy);
        assert_eq!(o.typ, base::OrderType::Limit);
        assert_eq!(o.time_in_force, base::TimeInForce::IOC);
        assert_eq!(o.amount, dec!(10));
        assert_eq!(o.filled_amount, dec!(2));
        assert_eq!(o.avg_price, dec!(101));
        assert_eq!(o.price, Some(dec!(100)));
        assert_eq!(o.state, base::OrderState::PartiallyFilled);
        assert_eq!(o.position_side, base::PosSide::Long);
    }

    #[test]
    fn test_user_trade_mapping_from_docs_example() {
        let json = br#"{
          "topic":"trade",
          "event":"trade@123",
          "data":{
            "orderId":"12312312",
            "clientOrderId":"c1",
            "price":"34244",
            "quantity":"123",
            "marginUnfrozen":"123",
            "timestamp":1731231231,
            "symbol":"btc_usdt",
            "orderSide":"SELL",
            "positionSide":"SHORT",
            "isMaker":true,
            "fee":0.0002
          }
        }"#;
        let env: XtWsEnvelope<XtUserTradeData> = sonic_rs::from_slice(json).unwrap();
        let e = env.data.to_execution();
        assert_eq!(e.exchange, base::Exchange::XtSwap);
        assert_eq!(e.symbol, symbol_from_xt("btc_usdt"));
        assert_eq!(e.execution_type, base::ExecutionType::Trade);
        assert_eq!(e.last_price, dec!(34244));
        assert_eq!(e.last_amount, dec!(123));
        assert_eq!(e.side, Some(base::Side::Sell));
        assert!(e.fee.is_some());
    }

    #[test]
    fn test_user_balance_mapping_available_estimate() {
        let json = br#"{
          "topic":"balance",
          "event":"balance@123",
          "data":{
            "coin":"usdt",
            "underlyingType":2,
            "walletBalance":"100",
            "openOrderMarginFrozen":"10",
            "isolatedMargin":"5",
            "crossedMargin":"3"
          }
        }"#;
        let env: XtWsEnvelope<XtUserBalanceData> = sonic_rs::from_slice(json).unwrap();
        let frozen =
            env.data.open_order_margin_frozen + env.data.isolated_margin + env.data.crossed_margin;
        assert_eq!(frozen, dec!(18));
    }

    #[tokio::test]
    async fn test_public_depth_to_bookticker_mapping() {
        let mut ws = XtSwapAsyncWs::new(ExConfig::default());
        ws.ws_kind = XtWsKind::Market;

        let (tx, mut rx) = mpsc::unbounded_channel::<base::BookTicker>();
        ws.sub = Subscribe {
            symbols: vec![Symbol::new("BTC")],
            book_ticker_cb: Some(crate::base::ws::BooktickerCallback::Async(Box::new(
                move |bt| {
                    let tx = tx.clone();
                    Box::pin(async move {
                        let _ = tx.send(bt);
                    })
                },
            ))),
            ..Default::default()
        };

        let msg = br#"{
          "topic":"depth",
          "event":"depth@btc_usdt,5,1000ms",
          "data":{
            "id":"1",
            "s":"btc_usdt",
            "t":1730000000000,
            "u":10,
            "a":[["101","1"],["102","2"]],
            "b":[["100","3"],["99","4"]]
          }
        }"#;

        let _ = ws.on_msg(msg).await.unwrap();
        let bt = tokio::time::timeout(Duration::from_secs(1), rx.recv())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(bt.exchange, base::Exchange::XtSwap);
        assert_eq!(bt.symbol, Symbol::new("BTC"));
        assert_eq!(bt.ask_price, dec!(101));
        assert_eq!(bt.ask_qty, dec!(1));
        assert_eq!(bt.bid_price, dec!(100));
        assert_eq!(bt.bid_qty, dec!(3));
    }
}
