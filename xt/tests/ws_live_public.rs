use ex_core::ws::{ws_connect_async, AsyncWs, Subscribe, SubscribeDepthLevel, WsRead, WsWrite};
use ex_core::{ExConfig, Symbol};
use std::time::Duration;
use tokio::sync::mpsc;
use ws_tool::frame::OpCode;

use xt::XtSwapAsyncWs;

async fn ws_loop<F>(mut state: XtSwapAsyncWs, make_sub: F)
where
    F: Fn() -> Subscribe,
{
    let uri = state.ws_uri();
    let debug = std::env::var("XT_WS_DEBUG").ok().as_deref() == Some("1");
    let mut printed: usize = 0;

    // Keep trying; public WS can occasionally EOF/reset.
    loop {
        let (mut r, mut w): (WsRead, WsWrite) = match ws_connect_async(&uri, None).await {
            Ok(x) => x,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            }
        };

        let sub = make_sub();
        if state.subscribe(sub, true, &mut r, &mut w).await.is_err() {
            tokio::time::sleep(Duration::from_millis(500)).await;
            continue;
        }

        let mut ping = tokio::time::interval(Duration::from_secs(20));
        ping.tick().await;

        loop {
            tokio::select! {
                _ = ping.tick() => {
                    let _ = w.send(OpCode::Ping, b"").await;
                }
                msg = r.receive() => {
                    let (h, msg) = match msg {
                        Ok(x) => x,
                        Err(_) => break, // reconnect
                    };

                    match h.code {
                        OpCode::Text | OpCode::Binary => {
                            if debug && printed < 5 {
                                printed += 1;
                                let s = std::str::from_utf8(msg).unwrap_or("<non-utf8>");
                                println!("XT_WS_DEBUG msg#{printed}: {s}");
                            }
                            let _ = state.on_msg(msg).await;
                        }
                        OpCode::Ping => {
                            let _ = w.send(OpCode::Pong, msg).await;
                        }
                        OpCode::Pong => {}
                        OpCode::Close => break,
                        _ => {}
                    }
                }
            }
        }
    }
}

/// 真实网络测试（默认忽略）：
/// - 有限深度：`depth@{symbol},{levels},{interval}`
///
/// 运行：
/// - `cargo test -p xt --test ws_live_public -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn test_xt_public_ws_limited_depth_live() {
    let (tx, mut rx) = mpsc::unbounded_channel::<ex_core::OrderBook>();
    let symbols = vec![Symbol::new("BTC")];

    let make_sub = move || Subscribe {
        depth_level: Some(SubscribeDepthLevel::Level20),
        depth_cb: Some(Box::new({
            let tx = tx.clone();
            move |ob| {
                let tx = tx.clone();
                Box::pin(async move {
                    let _ = tx.send(ob);
                })
            }
        })),
        symbols: symbols.clone(),
        ..Default::default()
    };

    let state = XtSwapAsyncWs::new(ExConfig::default());
    tokio::spawn(async move {
        // we don't await the returned orderbook here; callback drives the assertion
        ws_loop(state, make_sub).await;
    });

    let ob = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .expect("timeout waiting limited depth")
        .expect("channel closed");

    assert_eq!(ob.exchange, ex_core::Exchange::XtSwap);
    assert!(!ob.asks.is_empty() && !ob.bids.is_empty());
}

/// 真实网络测试（默认忽略）：
/// - 增量深度：`depth_update@{symbol},{interval}`
/// - 本地订单簿：REST 快照 + 增量维护（见 XT 文档）
///
/// 运行：
/// - `cargo test -p xt --test ws_live_public -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn test_xt_public_ws_incremental_depth_live() {
    let (tx, mut rx) = mpsc::unbounded_channel::<ex_core::OrderBook>();
    let symbols = vec![Symbol::new("BTC")];

    let make_sub = move || Subscribe {
        depth_level: Some(SubscribeDepthLevel::Full),
        depth_cb: Some(Box::new({
            let tx = tx.clone();
            move |ob| {
                let tx = tx.clone();
                Box::pin(async move {
                    let _ = tx.send(ob);
                })
            }
        })),
        symbols: symbols.clone(),
        ..Default::default()
    };

    let state = XtSwapAsyncWs::new(ExConfig::default());
    tokio::spawn(async move {
        ws_loop(state, make_sub).await;
    });

    let ob = tokio::time::timeout(Duration::from_secs(45), rx.recv())
        .await
        .expect("timeout waiting incremental depth")
        .expect("channel closed");

    assert_eq!(ob.exchange, ex_core::Exchange::XtSwap);
    assert!(!ob.asks.is_empty() && !ob.bids.is_empty());
}

