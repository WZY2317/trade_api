use std::future::Future;
use std::sync::{Arc, Mutex};

use super::*;
use aevo::ws::AevoWs;
use bitget::profile::BgWsKind;
use bitget::{BgSpotAsyncWs, BgSwapAsyncWs, BitgetSpotWs};
use common::Error;
use http::Uri;
use huobi::{AccountHeartbeat, GeneralHeartbeat, HuobiSwapAsyncWs, HuobiSwapWs, HuobiWsType, Pong};
use log::{error, warn};
use serde::de::DeserializeOwned;
use tokio::sync::mpsc::Receiver;
use tokio::sync::oneshot;
use ws_tool::frame::OpCode;

pub use ex_core::ws::*;

#[allow(clippy::large_enum_variant)]
pub enum Ws {
    BinanceSwapWs(BinanceSwapWs),
    BinanceSpotWs(BinanceSpotWs),
    GateSwapWs(GateSwapWs),
    OkxWs(OkxWs),
    DydxSwapWs(DydxSwapWs),
    BitgetSwapWs(BitgetSwapWs),
    BitgetSpotWs(BitgetSpotWs),
    KucoinSwapWs(KucoinSwapWs),
    CoinexSwapWs(CoinexSwapWs),
    HuobiSwapWs(HuobiSwapWs),
    MexcSwapWs(MexcSwapWs),
    BybitSwapWs(BybitSwapWs),
    AevoWs(AevoWs),
    //PhemexSwapWs(PhemexWs),
}

pub trait NewWs {
    fn new_ws(self, config: ExConfig) -> Ws;
}

impl NewWs for Exchange {
    fn new_ws(self, config: ExConfig) -> Ws {
        match self {
            Exchange::BinanceSwap => Ws::BinanceSwapWs(BinanceSwapWs::new(config)),
            Exchange::BinanceSpot => Ws::BinanceSpotWs(BinanceSpotWs::new(config)),
            Exchange::GateSwap => Ws::GateSwapWs(GateSwapWs::new(config)),
            Exchange::OkxSwap
            | Exchange::OkxFutures
            | Exchange::OkxSpot
            | Exchange::OkxMargin
            | Exchange::OkxOption => Ws::OkxWs(OkxWs::new(self, config)),
            Exchange::DydxSwap => Ws::DydxSwapWs(DydxSwapWs::new(config)),
            Exchange::CoinexSwap => Ws::CoinexSwapWs(CoinexSwapWs::new(config)),
            Exchange::BitgetSwap => Ws::BitgetSwapWs(BitgetSwapWs::new(config)),
            Exchange::BitgetSpot => Ws::BitgetSpotWs(BitgetSpotWs::new(config)),
            Exchange::HuobiSwap => Ws::HuobiSwapWs(HuobiSwapWs::new(config)),
            Exchange::Aevo => Ws::AevoWs(AevoWs::new(&config)),
            _ => todo!("{self:?}"),
        }
    }
}

async fn reconnect(uri: &Uri, proxy: Option<&str>) -> (WsRead, WsWrite) {
    // XT 连接不启用 deflate: 压缩导致 text "ping" RSV1=true, 服务端无法识别
    let enable_deflate = !uri.to_string().contains("xt.com");
    loop {
        match ws_connect_async_with_deflate(uri, proxy, enable_deflate).await {
            Ok(x) => {
                log::info!("{uri} connected");
                return x;
            }
            Err(err) => {
                log::error!("{uri} connect fail: {err}");
            }
        }
        std::thread::sleep(WS_RECONNECT_INTERVAL);
    }
}

#[deprecated(note = "use exchanges::AsyncWebsocket instead")]
pub async fn ws_main_loop(ex: Exchange, conf: ExConfig, operations: Receiver<WsOperate>) {
    ws_main_loop_inner(ex, conf, operations).await;
}

async fn ws_main_loop_inner(ex: Exchange, conf: ExConfig, mut operations: Receiver<WsOperate>) {
    if ex == Exchange::HuobiSwap {
        if let Err(e) = huobi_ws_dispatch(conf, operations).await {
            error!("start {ex} error:{e}");
        }
        return;
    }
    if ex == Exchange::BitgetSwap && conf.is_unified {
        if let Err(e) = bitget_ws_dispatch(ex, conf, operations).await {
            error!("start {ex} error:{e}");
        }
        return;
    }
    if ex == Exchange::XtSwap {
        if let Err(e) = xt_ws_dispatch(conf, operations).await {
            error!("start {ex} error:{e}");
        }
        return;
    }
    let mut state = new_ws_state(ex, conf.clone());
    async_ws_state_main_loop(&mut state, &conf, &mut operations).await;
}

pub async fn xt_ws_dispatch(
    conf: ExConfig,
    mut operations: Receiver<WsOperate>,
) -> Result<(), Error> {
    let (market_tx, mut market_rx) = tokio::sync::mpsc::channel::<WsOperate>(10);
    let (user_tx, mut user_rx) = tokio::sync::mpsc::channel::<WsOperate>(10);
    let conf = Arc::new(conf);

    let market_tx_clone = market_tx.clone();
    tokio::spawn({
        let conf_clone = conf.clone();
        async move {
            loop {
                if let Some(WsOperate::Subscribe(sub)) = market_rx.recv().await {
                    market_tx_clone
                        .send(WsOperate::Subscribe(sub))
                        .await
                        .unwrap();
                    let mut state = AsyncWsImpl::XtSwap(XtSwapAsyncWs::new_with_kind(
                        conf_clone.as_ref().clone(),
                        xt::XtWsKind::Market,
                    ));
                    async_ws_state_main_loop(&mut state, &conf_clone, &mut market_rx).await;
                    break;
                }
            }
        }
    });

    let user_tx_clone = user_tx.clone();
    tokio::spawn({
        let conf_clone = conf.clone();
        async move {
            loop {
                if let Some(WsOperate::Subscribe(sub)) = user_rx.recv().await {
                    user_tx_clone.send(WsOperate::Subscribe(sub)).await.unwrap();
                    let mut state = AsyncWsImpl::XtSwap(XtSwapAsyncWs::new_with_kind(
                        conf_clone.as_ref().clone(),
                        xt::XtWsKind::User,
                    ));
                    async_ws_state_main_loop(&mut state, &conf_clone, &mut user_rx).await;
                    break;
                }
            }
        }
    });

    while let Some(op) = operations.recv().await {
        match op {
            WsOperate::Subscribe(mut sub) => {
                let has_public = sub.book_ticker_cb.is_some()
                    || sub.depth_cb.is_some()
                    || sub.mark_price_cb.is_some()
                    || sub.funding_rate_cb.is_some()
                    || sub.single_trade_update_cb.is_some();
                let has_private = sub.order_update_cb.is_some()
                    || sub.execution_update_cb.is_some()
                    || sub.trade_lite_update_cb.is_some()
                    || sub.pos_update_cb.is_some()
                    || sub.account_update_cb.is_some();

                if has_public {
                    let market_sub = Subscribe {
                        ws_connection_change_cb: sub.ws_connection_change_cb.take(),
                        book_ticker_cb: std::mem::take(&mut sub.book_ticker_cb),
                        depth_cb: std::mem::take(&mut sub.depth_cb),
                        funding_rate_cb: std::mem::take(&mut sub.funding_rate_cb),
                        mark_price_cb: std::mem::take(&mut sub.mark_price_cb),
                        single_trade_update_cb: std::mem::take(&mut sub.single_trade_update_cb),
                        depth_level: sub.depth_level,
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    market_tx.send(WsOperate::Subscribe(market_sub)).await?;
                }

                if has_private {
                    let user_sub = Subscribe {
                        ws_connection_change_cb: sub.ws_connection_change_cb.take(),
                        order_update_cb: std::mem::take(&mut sub.order_update_cb),
                        execution_update_cb: std::mem::take(&mut sub.execution_update_cb),
                        trade_lite_update_cb: std::mem::take(&mut sub.trade_lite_update_cb),
                        pos_update_cb: std::mem::take(&mut sub.pos_update_cb),
                        account_update_cb: std::mem::take(&mut sub.account_update_cb),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    user_tx.send(WsOperate::Subscribe(user_sub)).await?;
                }

                if sub.ws_connection_change_cb.is_some() {
                    // 仅 ws_connection_change_cb 而无实际订阅时，放到 market 通道
                    let market_sub = Subscribe {
                        ws_connection_change_cb: sub.ws_connection_change_cb.take(),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    market_tx.send(WsOperate::Subscribe(market_sub)).await?;
                }
            }
            WsOperate::Unsubscribe(_) => {
                // TODO: implement unsubscribe routing if needed
            }
            WsOperate::Reconnect => {
                market_tx.send(WsOperate::Reconnect).await?;
                user_tx.send(WsOperate::Reconnect).await?;
            }
            WsOperate::GetLastMsgTime(s) => {
                let (tx1, rx1) = oneshot::channel();
                let (tx2, rx2) = oneshot::channel();
                let _ = market_tx.send(WsOperate::GetLastMsgTime(tx1)).await;
                let _ = user_tx.send(WsOperate::GetLastMsgTime(tx2)).await;
                let mut max_time = 0;
                if let Ok(time) = rx1.await {
                    max_time = max_time.max(time);
                }
                if let Ok(time) = rx2.await {
                    max_time = max_time.max(time);
                }
                s.send(max_time).unwrap();
            }
        }
    }
    Ok(())
}

async fn async_ws_state_main_loop(
    state: &mut AsyncWsImpl,
    conf: &ExConfig,
    operations: &mut Receiver<WsOperate>,
) {
    let is_expected_endpoint_switch =
        |msg: &str| msg.contains("binance ws endpoint changed, reconnect required");

    let mut uri = state.ws_uri();
    let (mut r, mut w) = reconnect(&uri, conf.proxy.as_deref()).await;
    let mut disconnected = false;
    let mut reconnect_count: u64 = 0;
    let mut last_disconnect_reason = String::from("startup");
    let mut ping_interval =
        tokio::time::interval(Duration::from_secs(state.ping_interval_second()));
    // skip first ping at 0 second
    ping_interval.tick().await;
    let mut last_msg_time = 0;

    let mut connection_cb = None;

    let need_reset_ping_on_msg = state.need_reset_ping_on_msg();

    loop {
        if disconnected {
            reconnect_count = reconnect_count.saturating_add(1);
            warn!(
                "WS_RECONNECT exchange={:?} count={} reason={} uri={}",
                state.exchange(),
                reconnect_count,
                last_disconnect_reason,
                uri
            );
            let mut prev_sub = state.take_prev_subscribe_when_reconnect();

            if let Some(cb) = prev_sub.ws_connection_change_cb.take() {
                connection_cb = Some(cb);
            }
            if let Some(cb) = &mut connection_cb {
                cb(WebsocketEvent::Disconnected(state.exchange()));
            }

            uri = state.ws_uri();
            (r, w) = reconnect(&uri, conf.proxy.as_deref()).await;

            if let Err(err) = state.subscribe(prev_sub, true, &mut r, &mut w).await {
                if is_expected_endpoint_switch(&err.to_string()) {
                    warn!("{err}");
                } else {
                    error!("{err}");
                }
                continue;
            }

            if let Some(cb) = &mut connection_cb {
                cb(WebsocketEvent::Connected(state.exchange()));
            }

            disconnected = false;
        }

        tokio::select! {
            op = operations.recv() => {
                let op = match op {
                    Some(x) => x,
                    None => {
                        error!("subscribe channel EOF, exit ws");
                        return;
                    }
                };
                let (sub, sub_or_unsub) = match op {
                    WsOperate::Subscribe(mut x) => {
                        // 订阅的是ws状态，要单独发送连接成功的通知
                        if let Some(mut cb) = x.ws_connection_change_cb.take() {
                            cb(WebsocketEvent::Connected(state.exchange()));
                            connection_cb = Some(cb);
                        };
                        (x, true)
                    },
                    WsOperate::Unsubscribe(x) => (x, false),
                    WsOperate::Reconnect => {
                        last_disconnect_reason = "manual_reconnect_signal".to_string();
                        disconnected = true;
                        continue;
                    },
                    WsOperate::GetLastMsgTime(tx) => {
                        if tx.send(last_msg_time).is_err() {
                            error!("send back GetLastMsgTime error");
                        }
                        continue;
                    }
                };
                if let Err(err) = state.subscribe(sub, sub_or_unsub, &mut r, &mut w).await {
                    if is_expected_endpoint_switch(&err.to_string()) {
                        log::info!("{err}");
                        last_disconnect_reason = "subscribe_endpoint_switch".to_string();
                    } else {
                        error!("{err}");
                        last_disconnect_reason = format!("subscribe_failed: {err}");
                    }
                    disconnected = true;
                    continue;
                }
            }
            _ = ping_interval.tick() => {
                log::debug!("ws ping");
                if state.need_new_ping() {
                    if let Err(err) = state.new_ping(&mut r, &mut w).await {
                        error!("{err}");
                        last_disconnect_reason = format!("new_ping_failed: {err}");
                        disconnected = true;
                        continue;
                    }
                } else if let Err(err) = state.ping(&mut w).await {
                        error!("{err}");
                        last_disconnect_reason = format!("ping_failed: {err}");
                        disconnected = true;
                        continue;
                }
            }
            msg = r.receive() => {
                let (h, msg) = match msg {
                    Ok(x) => x,
                    Err(err) => {
                        warn!("{err}");
                        last_disconnect_reason = format!("ws_receive_failed: {err}");
                        disconnected = true;
                        continue;
                    }
                };
                match h.code {
                    OpCode::Text | OpCode::Binary => {},
                    OpCode::Ping => {
                        // 币安现货: 当客户收到ping消息，必需尽快回复pong消息，同时payload需要和ping消息一致
                        if let Err(err) = w.send(OpCode::Pong, msg).await {
                            error!("{err}");
                            last_disconnect_reason = format!("send_pong_failed: {err}");
                            disconnected = true;
                            continue;
                        }
                    },
                    OpCode::Close => {
                        log::warn!("ws receive close from server");
                        last_disconnect_reason = "server_close_frame".to_string();
                        disconnected = true;
                        continue;
                    }
                    OpCode::Pong => {
                        log::debug!("ws receive pong");
                        continue;
                    }
                    code => {
                        error!("unhandle ws code {code:?} reconnect...");
                        last_disconnect_reason = format!("unexpected_opcode: {code:?}");
                        disconnected = true;
                        continue;
                    }
                }
                match state.on_msg(msg).await {
                    Ok(time) => {
                        if let Some(time) = time {
                            last_msg_time = time;
                        }
                        if need_reset_ping_on_msg {
                            log::debug!("reset ping interval");
                            ping_interval.reset();
                        }
                    },
                    Err(err) => {
                        error!("{err} {}",std::str::from_utf8(msg).unwrap());
                        last_disconnect_reason = format!("on_msg_failed: {err}");
                        disconnected = true;
                        continue;
                    },
                }
            }
        }
    }
}

pub async fn bitget_ws_dispatch(
    ex: Exchange,
    conf: ExConfig,
    mut operations: Receiver<WsOperate>,
) -> Result<(), Error> {
    let (public_tx, mut public_rx) = tokio::sync::mpsc::channel::<WsOperate>(10);
    let (pri_tx, mut pri_rx) = tokio::sync::mpsc::channel::<WsOperate>(10);

    let conf = Arc::new(conf);

    let public_tx_clone = public_tx.clone();
    tokio::spawn({
        let conf_clone = conf.clone();
        async move {
            loop {
                if let Some(WsOperate::Subscribe(sub)) = public_rx.recv().await {
                    public_tx_clone
                        .send(WsOperate::Subscribe(sub))
                        .await
                        .unwrap();
                    let mut state = AsyncWsImpl::BgSwap(BgSwapAsyncWs::new_with_kind(
                        ex,
                        conf_clone.as_ref().clone(),
                        BgWsKind::Public,
                    ));
                    async_ws_state_main_loop(&mut state, &conf_clone, &mut public_rx).await;
                    break;
                }
            }
            warn!("bitget public_rx.recv() end");
        }
    });

    let pri_tx_clone = pri_tx.clone();
    tokio::spawn({
        let conf_clone = conf.clone();
        async move {
            loop {
                if let Some(WsOperate::Subscribe(sub)) = pri_rx.recv().await {
                    pri_tx_clone.send(WsOperate::Subscribe(sub)).await.unwrap();
                    let mut state = AsyncWsImpl::BgSwap(BgSwapAsyncWs::new_with_kind(
                        ex,
                        conf_clone.as_ref().clone(),
                        BgWsKind::Private,
                    ));
                    async_ws_state_main_loop(&mut state, &conf_clone, &mut pri_rx).await;
                    break;
                }
            }
            warn!("bitget pri_rx.recv() end");
        }
    });

    while let Some(op) = operations.recv().await {
        match op {
            WsOperate::Subscribe(mut sub) => {
                let has_public = sub.book_ticker_cb.is_some()
                    || sub.depth_cb.is_some()
                    || sub.mark_price_cb.is_some()
                    || sub.funding_rate_cb.is_some()
                    || sub.single_trade_update_cb.is_some();
                let has_private = sub.order_update_cb.is_some()
                    || sub.execution_update_cb.is_some()
                    || sub.trade_lite_update_cb.is_some()
                    || sub.pos_update_cb.is_some()
                    || sub.account_update_cb.is_some();

                if has_public {
                    let public_sub = Subscribe {
                        book_ticker_cb: std::mem::take(&mut sub.book_ticker_cb),
                        depth_cb: std::mem::take(&mut sub.depth_cb),
                        funding_rate_cb: std::mem::take(&mut sub.funding_rate_cb),
                        mark_price_cb: std::mem::take(&mut sub.mark_price_cb),
                        single_trade_update_cb: std::mem::take(&mut sub.single_trade_update_cb),
                        depth_level: sub.depth_level,
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    public_tx.send(WsOperate::Subscribe(public_sub)).await?;
                }

                if has_private || (!has_public && sub.ws_connection_change_cb.is_some()) {
                    let private_sub = Subscribe {
                        ws_connection_change_cb: sub.ws_connection_change_cb.take(),
                        order_update_cb: std::mem::take(&mut sub.order_update_cb),
                        execution_update_cb: std::mem::take(&mut sub.execution_update_cb),
                        trade_lite_update_cb: std::mem::take(&mut sub.trade_lite_update_cb),
                        pos_update_cb: std::mem::take(&mut sub.pos_update_cb),
                        account_update_cb: std::mem::take(&mut sub.account_update_cb),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    pri_tx.send(WsOperate::Subscribe(private_sub)).await?;
                } else if sub.ws_connection_change_cb.is_some() {
                    let public_sub = Subscribe {
                        ws_connection_change_cb: sub.ws_connection_change_cb.take(),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    public_tx.send(WsOperate::Subscribe(public_sub)).await?;
                }
            }
            WsOperate::Unsubscribe(mut sub) => {
                let has_public = sub.book_ticker_cb.is_some()
                    || sub.depth_cb.is_some()
                    || sub.mark_price_cb.is_some()
                    || sub.funding_rate_cb.is_some()
                    || sub.single_trade_update_cb.is_some();
                let has_private = sub.order_update_cb.is_some()
                    || sub.execution_update_cb.is_some()
                    || sub.trade_lite_update_cb.is_some()
                    || sub.pos_update_cb.is_some()
                    || sub.account_update_cb.is_some();

                if has_public {
                    let public_sub = Subscribe {
                        book_ticker_cb: std::mem::take(&mut sub.book_ticker_cb),
                        depth_cb: std::mem::take(&mut sub.depth_cb),
                        funding_rate_cb: std::mem::take(&mut sub.funding_rate_cb),
                        mark_price_cb: std::mem::take(&mut sub.mark_price_cb),
                        single_trade_update_cb: std::mem::take(&mut sub.single_trade_update_cb),
                        depth_level: sub.depth_level,
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    public_tx.send(WsOperate::Unsubscribe(public_sub)).await?;
                }

                if has_private {
                    let private_sub = Subscribe {
                        order_update_cb: std::mem::take(&mut sub.order_update_cb),
                        execution_update_cb: std::mem::take(&mut sub.execution_update_cb),
                        trade_lite_update_cb: std::mem::take(&mut sub.trade_lite_update_cb),
                        pos_update_cb: std::mem::take(&mut sub.pos_update_cb),
                        account_update_cb: std::mem::take(&mut sub.account_update_cb),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    pri_tx.send(WsOperate::Unsubscribe(private_sub)).await?;
                }
            }
            WsOperate::Reconnect => {
                public_tx.send(WsOperate::Reconnect).await?;
                pri_tx.send(WsOperate::Reconnect).await?;
            }
            WsOperate::GetLastMsgTime(s) => {
                let (tx1, rx1) = oneshot::channel();
                let (tx2, rx2) = oneshot::channel();
                let _ = public_tx.send(WsOperate::GetLastMsgTime(tx1)).await;
                let _ = pri_tx.send(WsOperate::GetLastMsgTime(tx2)).await;
                let mut max_time = 0;
                if let Ok(time) = rx1.await {
                    max_time = max_time.max(time);
                }
                if let Ok(time) = rx2.await {
                    max_time = max_time.max(time);
                }
                s.send(max_time).unwrap();
            }
        }
    }
    warn!("bitget operations.recv() EOF");
    Ok(())
}

fn new_ws_state(ex: Exchange, conf: ExConfig) -> AsyncWsImpl {
    match ex {
        Exchange::BinanceSwap => AsyncWsImpl::BnSwap(BnSwapAsyncWs::new(conf)),
        Exchange::BinanceSpot => AsyncWsImpl::BnSpot(BnSpotAsyncWs::new(conf)),
        Exchange::XtSwap => AsyncWsImpl::XtSwap(XtSwapAsyncWs::new(conf)),
        Exchange::GateSwap => AsyncWsImpl::Gate(GateAsyncWs::new(conf)),
        Exchange::CoinexSwap => AsyncWsImpl::Ce(CeAsyncWs::new(conf)),
        Exchange::OkxSwap | Exchange::OkxSpot => AsyncWsImpl::Okx(OkxAsyncWs::new(ex, conf)),
        Exchange::BitgetSwap => AsyncWsImpl::BgSwap(BgSwapAsyncWs::new(ex, conf)),
        Exchange::BitgetSpot => AsyncWsImpl::BgSpot(BgSpotAsyncWs::new(ex, conf)),
        Exchange::PhemexSwap => AsyncWsImpl::PhemexSwap(PhemexAsyncWs::new(ex, conf)),
        e => todo!("{e:?}"),
    }
}

pub(crate) enum AsyncWsImpl {
    BnSwap(BnSwapAsyncWs),
    BnSpot(BnSpotAsyncWs),
    XtSwap(XtSwapAsyncWs),
    Gate(GateAsyncWs),
    Ce(CeAsyncWs),
    Okx(OkxAsyncWs),
    BgSwap(BgSwapAsyncWs),
    BgSpot(BgSpotAsyncWs),
    PhemexSwap(PhemexAsyncWs),
}

pub async fn huobi_ws_dispatch(
    conf: ExConfig,
    mut operations: Receiver<WsOperate>,
) -> Result<(), Error> {
    let (market_tx, mut market_rx) = tokio::sync::mpsc::channel::<WsOperate>(10);
    let (pri_tx, mut pri_rx) = tokio::sync::mpsc::channel::<WsOperate>(10);
    let (baseline_tx, mut baseline_rx) = tokio::sync::mpsc::channel::<WsOperate>(10);

    let conf = Arc::new(conf);
    let market_tx_clone = market_tx.clone();
    tokio::spawn({
        let conf_clone = conf.clone();
        async move {
            loop {
                if let Some(WsOperate::Subscribe(sub)) = market_rx.recv().await {
                    market_tx_clone
                        .send(WsOperate::Subscribe(sub))
                        .await
                        .unwrap();
                    huobi_ws_main_loop::<GeneralHeartbeat>(
                        market_rx,
                        HuobiSwapAsyncWs::new(conf_clone.clone(), HuobiWsType::Market),
                        &conf_clone,
                    )
                    .await;
                    break;
                }
            }

            warn!("market_rx.recv() end");
        }
    });

    let pri_tx_clone = pri_tx.clone();
    tokio::spawn({
        let conf_clone = conf.clone();
        async move {
            loop {
                if let Some(WsOperate::Subscribe(sub)) = pri_rx.recv().await {
                    pri_tx_clone.send(WsOperate::Subscribe(sub)).await.unwrap();
                    huobi_ws_main_loop::<AccountHeartbeat>(
                        pri_rx,
                        HuobiSwapAsyncWs::new(conf_clone.clone(), HuobiWsType::Order),
                        &conf_clone,
                    )
                    .await;
                    break;
                }
            }

            warn!("pri_rx.recv() end");
        }
    });

    let baseline_tx_clone = baseline_tx.clone();
    let conf_clone = conf.clone();
    tokio::spawn(async move {
        loop {
            if let Some(WsOperate::Subscribe(sub)) = baseline_rx.recv().await {
                baseline_tx_clone
                    .send(WsOperate::Subscribe(sub))
                    .await
                    .unwrap();
                let state = HuobiSwapAsyncWs::new(conf, HuobiWsType::Baseline);
                huobi_ws_main_loop::<GeneralHeartbeat>(baseline_rx, state, &conf_clone).await;
                break;
            }
        }

        warn!("baseline_rx.recv() end");
    });

    while let Some(op) = operations.recv().await {
        match op {
            WsOperate::Subscribe(mut sub) => {
                if sub.book_ticker_cb.is_some() {
                    let sub = Subscribe {
                        book_ticker_cb: std::mem::take(&mut sub.book_ticker_cb),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    let op = WsOperate::Subscribe(sub);
                    market_tx.send(op).await?;
                }
                if sub.depth_cb.is_some() {
                    let sub = Subscribe {
                        depth_cb: std::mem::take(&mut sub.depth_cb),
                        depth_level: sub.depth_level,
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    let op = WsOperate::Subscribe(sub);
                    market_tx.send(op).await?;
                }
                if sub.mark_price_cb.is_some() {
                    let sub = Subscribe {
                        mark_price_cb: std::mem::take(&mut sub.mark_price_cb),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    let op = WsOperate::Subscribe(sub);
                    baseline_tx.send(op).await?;
                }
                if sub.order_update_cb.is_some()
                    || sub.execution_update_cb.is_some()
                    || sub.trade_lite_update_cb.is_some()
                    || sub.pos_update_cb.is_some()
                    || sub.funding_rate_cb.is_some()
                {
                    let sub = Subscribe {
                        order_update_cb: std::mem::take(&mut sub.order_update_cb),
                        execution_update_cb: std::mem::take(&mut sub.execution_update_cb),
                        trade_lite_update_cb: std::mem::take(&mut sub.trade_lite_update_cb),
                        pos_update_cb: std::mem::take(&mut sub.pos_update_cb),
                        funding_rate_cb: std::mem::take(&mut sub.funding_rate_cb),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    let op = WsOperate::Subscribe(sub);
                    pri_tx.send(op).await?;
                }
            }
            WsOperate::Unsubscribe(mut sub) => {
                if sub.book_ticker_cb.is_some() {
                    let sub = Subscribe {
                        book_ticker_cb: std::mem::take(&mut sub.book_ticker_cb),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    let op = WsOperate::Unsubscribe(sub);
                    market_tx.send(op).await?;
                }

                if sub.depth_cb.is_some() {
                    let sub = Subscribe {
                        depth_cb: std::mem::take(&mut sub.depth_cb),
                        depth_level: sub.depth_level,
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    let op = WsOperate::Unsubscribe(sub);
                    market_tx.send(op).await?;
                }

                if sub.mark_price_cb.is_some() {
                    let sub = Subscribe {
                        mark_price_cb: std::mem::take(&mut sub.mark_price_cb),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    let op = WsOperate::Unsubscribe(sub);
                    baseline_tx.send(op).await?;
                }

                if sub.order_update_cb.is_some()
                    || sub.execution_update_cb.is_some()
                    || sub.trade_lite_update_cb.is_some()
                    || sub.pos_update_cb.is_some()
                    || sub.funding_rate_cb.is_some()
                {
                    let sub = Subscribe {
                        order_update_cb: std::mem::take(&mut sub.order_update_cb),
                        execution_update_cb: std::mem::take(&mut sub.execution_update_cb),
                        trade_lite_update_cb: std::mem::take(&mut sub.trade_lite_update_cb),
                        pos_update_cb: std::mem::take(&mut sub.pos_update_cb),
                        funding_rate_cb: std::mem::take(&mut sub.funding_rate_cb),
                        symbols: sub.symbols.clone(),
                        is_all_symbol: sub.is_all_symbol,
                        ..Default::default()
                    };
                    let op = WsOperate::Unsubscribe(sub);
                    pri_tx.send(op).await?;
                }
            }
            WsOperate::Reconnect => {
                market_tx.send(WsOperate::Reconnect).await?;
                pri_tx.send(WsOperate::Reconnect).await?;
                baseline_tx.send(op).await?;
            }
            WsOperate::GetLastMsgTime(s) => {
                let (tx1, rx1) = oneshot::channel();
                let (tx2, rx2) = oneshot::channel();
                let (tx3, rx3) = oneshot::channel();
                let _ = market_tx.send(WsOperate::GetLastMsgTime(tx1)).await;
                let _ = pri_tx.send(WsOperate::GetLastMsgTime(tx2)).await;
                let _ = baseline_tx.send(WsOperate::GetLastMsgTime(tx3)).await;
                let mut max_time = 0;
                if let Ok(time) = rx1.await {
                    max_time = max_time.max(time);
                }
                if let Ok(time) = rx2.await {
                    max_time = max_time.max(time);
                }
                if let Ok(time) = rx3.await {
                    max_time = max_time.max(time);
                }
                s.send(max_time).unwrap();
            }
        }
    }
    log::warn!("operations.recv() EOF");
    Ok(())
}

pub async fn huobi_ws_main_loop<Heartbeat>(
    mut operations: Receiver<WsOperate>,
    mut state: HuobiSwapAsyncWs,
    conf: &ExConfig,
) where
    Heartbeat: Pong + DeserializeOwned,
{
    let uri = state.ws_uri();
    let (mut r, mut w) = reconnect(&uri, conf.proxy.as_deref()).await;
    let mut disconnected = false;
    let mut last_msg_time = 0;
    let mut connection_cb = None;

    loop {
        if disconnected {
            (r, w) = reconnect(&uri, conf.proxy.as_deref()).await;
            let mut prev_sub = state.take_prev_subscribe_when_reconnect();

            if let Some(cb) = prev_sub.ws_connection_change_cb.take() {
                connection_cb = Some(cb);
            }
            if let Some(cb) = &mut connection_cb {
                cb(WebsocketEvent::Disconnected(state.exchange()));
            }

            if let Err(err) = state
                .subscribe::<Heartbeat>(prev_sub, true, &mut r, &mut w)
                .await
            {
                error!("{err}");
                continue;
            }

            if let Some(cb) = &mut connection_cb {
                cb(WebsocketEvent::Connected(state.exchange()));
            }

            disconnected = false;
        }

        tokio::select! {
            op = operations.recv() => {
                let op = match op {
                    Some(x) => x,
                    None => {
                        error!("subscribe channel EOF, exit ws");
                        return;
                    }
                };
                let (sub, sub_or_unsub) = match op {
                    WsOperate::Subscribe(mut x) => {
                        // 订阅的是ws状态，要单独发送连接成功的通知
                        if let Some(mut cb) = x.ws_connection_change_cb.take() {
                            cb(WebsocketEvent::Connected(state.exchange()));
                            connection_cb = Some(cb);
                        };
                        (x, true)
                    },
                    WsOperate::Unsubscribe(x) => (x, false),
                    WsOperate::Reconnect => {
                        disconnected = true;
                        continue;
                    },
                    WsOperate::GetLastMsgTime(tx) => {
                        if tx.send(last_msg_time).is_err() {
                            error!("send back GetLastMsgTime error");
                        }
                        continue;
                    }
                };
                if let Err(err) = state.subscribe::<Heartbeat>(sub, sub_or_unsub, &mut r, &mut w).await {
                    error!("{err}");
                    disconnected = true;
                    continue;
                }
            }
            msg = r.receive() => {
                let (h, msg) = match msg {
                    Ok(x) => x,
                    Err(err) => {
                        error!("{err}");
                        disconnected = true;
                        continue;
                    }
                };
                match h.code {
                    OpCode::Binary => {},
                    OpCode::Ping => {
                        if let Err(err) = w.send(OpCode::Pong, msg).await {
                            error!("{err}");
                            disconnected = true;
                            continue;
                        }
                    },
                    OpCode::Close => {
                        log::warn!("ws receive close from server");
                        disconnected = true;
                        continue;
                    }
                    OpCode::Pong => {
                        continue;
                    }
                    code => {
                        error!("unhandle ws code {code:?} reconnect...");
                        disconnected = true;
                        continue;
                    }
                }
                match state.on_msg::<Heartbeat>(msg, &mut w).await {
                    Ok(time) => {
                        if let Some(time) = time {
                            last_msg_time = time;
                        }
                    },
                    Err(err) => {
                        error!("{err}");
                        disconnected = true;
                        continue;
                    },
                }
            }
        }
    }
}

#[derive(Default, Clone)]
pub struct AsyncWebsocket {
    exchange: Exchange,
    config: ExConfig,

    subscribe: Arc<Mutex<Subscribe>>,
}

impl AsyncWebsocket {
    pub fn new(ex: Exchange, config: ExConfig) -> Self {
        Self {
            exchange: ex,
            config,
            ..Default::default()
        }
    }

    pub async fn run(self) {
        let (tx, rx) = tokio::sync::mpsc::channel::<WsOperate>(10);

        let subscribe = Arc::into_inner(self.subscribe)
            .unwrap()
            .into_inner()
            .unwrap();

        tx.send(WsOperate::Subscribe(subscribe)).await.unwrap();

        ws_main_loop_inner(self.exchange, self.config, rx).await;
    }

    pub fn subscribe_connection_change<F>(&self, f: F)
    where
        F: FnMut(WebsocketEvent) + Send + Sync + 'static,
    {
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.ws_connection_change_cb = Some(Box::new(f));
    }

    pub fn subscribe_bookticker<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(BookTicker) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();

        subscribe.book_ticker_cb =
            Some(BooktickerCallback::Async(Box::new(move |x| Box::pin(f(x)))));

        subscribe.symbols = symbols;
    }

    pub fn subscribe_bookticker_sync<F>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: FnMut(BookTicker) + Send + Sync + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.book_ticker_cb = Some(BooktickerCallback::Sync(Box::new(f)));

        subscribe.symbols = symbols;
    }
    pub fn subscribe_trade_sync<F>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: FnMut(SingleTrade) + Send + Sync + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.single_trade_update_cb = Some(SingleTradeCallBack::Sync(Box::new(f)));
        subscribe.symbols = symbols;
    }
    pub fn subscribe_trade<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(SingleTrade) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.single_trade_update_cb = Some(SingleTradeCallBack::Async(Box::new(move |x| {
            Box::pin(f(x))
        })));
        subscribe.symbols = symbols;
    }
    pub fn subscribe_kline<F, Fut>(&self, symbols: Vec<Symbol>, interval: String, f: F)
    where
        F: Fn(SyKline) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();

        subscribe.kline_cb = Some((
            interval,
            KlineCallBack::Async(Box::new(move |x| Box::pin(f(x)))),
        ));

        subscribe.symbols = symbols;
    }

    pub fn subscribe_kline_sync<F>(&self, interval: String, symbols: Vec<Symbol>, f: F)
    where
        F: FnMut(SyKline) + Send + Sync + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.kline_cb = Some((interval, KlineCallBack::Sync(Box::new(f))));

        subscribe.symbols = symbols;
    }

    pub fn subscribe_order<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(Order) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.order_update_cb = Some(OrderCallback::Async(Box::new(move |x| Box::pin(f(x)))));

        subscribe.symbols = symbols;
    }

    pub fn subscribe_execution<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(Execution) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.execution_update_cb =
            Some(ExecutionCallback::Async(Box::new(move |x| Box::pin(f(x)))));
        subscribe.symbols = symbols;
    }

    pub fn subscribe_account<F, Fut>(&self, f: F)
    where
        F: Fn(BalanceWs) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.account_update_cb = Some(Box::new(move |x| Box::pin(f(x))));
    }

    pub fn subscribe_position<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(Position) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.pos_update_cb = Some(Box::new(move |x| Box::pin(f(x))));
        subscribe.symbols = symbols;
    }

    pub fn subscribe_trade_lite<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(Execution) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.trade_lite_update_cb =
            Some(ExecutionCallback::Async(Box::new(move |x| Box::pin(f(x)))));
        subscribe.symbols = symbols;
    }

    pub fn subscribe_order_sync<F>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: FnMut(Order) + Send + Sync + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.order_update_cb = Some(OrderCallback::Sync(Box::new(f)));

        subscribe.symbols = symbols;
    }

    pub fn subscribe_mark_price<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(MarkPrice) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.mark_price_cb = Some(Box::new(move |x| Box::pin(f(x))));

        subscribe.symbols = symbols;
    }

    pub fn subscribe_funding<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(FundingWs) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.funding_rate_cb = Some(Box::new(move |x| Box::pin(f(x))));

        subscribe.symbols = symbols;
    }
    pub fn subscribe_funding_update<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(Funding) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + Sync + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.funding_rate_update_cb = Some(Box::new(move |x| Box::pin(f(x))));

        subscribe.symbols = symbols;
    }
    pub fn subscribe_plan_order<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(Box<PlanOrder>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.plan_order_cb = Some(Box::new(move |x| Box::pin(f(x))));

        subscribe.symbols = symbols;
    }
    pub fn subscribe_force_order_sync<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: FnMut(ForceOrder) + Send + Sync + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.force_order_cb = Some(ForceOrderCallback::Sync(Box::new(f)));

        subscribe.symbols = symbols;
    }
    pub fn subscribe_force_order_async<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(ForceOrder) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.force_order_cb =
            Some(ForceOrderCallback::Async(Box::new(move |x| Box::pin(f(x)))));

        subscribe.symbols = symbols;
    }

    pub fn subscribe_depth_async<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(OrderBook) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.depth_cb = Some(Box::new(move |x| Box::pin(f(x))));

        subscribe.symbols = symbols;
    }

    pub fn subscribe_depth_with_level<F, Fut>(
        &self,
        symbols: Vec<Symbol>,
        level: SubscribeDepthLevel,
        f: F,
    ) where
        F: Fn(OrderBook) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.validate_symbols(&symbols);
        let mut subscribe = self.subscribe.try_lock().unwrap();
        subscribe.depth_cb = Some(Box::new(move |x| Box::pin(f(x))));
        subscribe.depth_level = Some(level);
        subscribe.symbols = symbols;
    }

    #[deprecated(note = "renamed to subscribe_depth_async")]
    pub fn subscribe_depth_sync<F, Fut>(&self, symbols: Vec<Symbol>, f: F)
    where
        F: Fn(OrderBook) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.subscribe_depth_async(symbols, f);
    }

    fn validate_symbols(&self, symbols: &Vec<Symbol>) {
        let subscribe = self.subscribe.try_lock().unwrap();
        if subscribe.symbols.is_empty() {
            return;
        }

        if symbols.is_empty() {
            panic!("cannot subscribe empty symbols in async websocket");
        }

        for symbol in symbols {
            if !subscribe.symbols.contains(symbol) {
                panic!("cannot subscribe different exchange symbol in async websocket");
            }
        }

        for symbol in &subscribe.symbols {
            if !symbols.contains(symbol) {
                panic!("cannot subscribe different exchange symbol in async websocket");
            }
        }
    }
}

pub trait NewAsyncWs {
    fn new_ws_async(self, config: ExConfig) -> AsyncWebsocket;

    fn public_ws_async(self) -> AsyncWebsocket;
}

impl NewAsyncWs for Exchange {
    fn new_ws_async(self, config: ExConfig) -> AsyncWebsocket {
        AsyncWebsocket::new(self, config)
    }

    fn public_ws_async(self) -> AsyncWebsocket {
        AsyncWebsocket::new(self, Default::default())
    }
}

#[test]
fn async_ws_subscribe() {
    use tokio::sync::Mutex;

    let mut n: i32 = 0;
    let booktickers = Arc::new(Mutex::new(vec![]));
    let f = move |bt: BookTicker| {
        let booktickers = booktickers.clone();
        async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            n += 1;
            println!("{n} {bt:?}");
            booktickers.lock().await.push(bt);
        }
    };
    let ws = AsyncWebsocket::default();
    ws.subscribe_bookticker(vec!["BTC".into()], f.clone());
    // assert!(ws.subscribe.book_ticker_cb.is_some());
    ws.subscribe_bookticker(vec!["BTC".into()], f.clone());
    // assert!(ws.subscribe.book_ticker_cb.is_some());
}
