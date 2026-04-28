use exchanges::NewAsyncWs;
use ex_core::ws::SubscribeDepthLevel;
use ex_core::{ExConfig, Exchange, Symbol};
use std::time::Duration;
use tokio::sync::mpsc;

fn run_secs() -> u64 {
    std::env::var("XT_WS_RUN_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(30)
}

fn fmt_ob(ob: &ex_core::OrderBook, n: usize) -> String {
    let asks: Vec<_> = ob.asks.iter().take(n).collect();
    let bids: Vec<_> = ob.bids.iter().take(n).collect();
    format!(
        "exchange={:?} symbol={:?} time_ms={} asks_top{:?} bids_top{:?}",
        ob.exchange, ob.symbol, ob.time_ms, asks, bids
    )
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

    let ws = Exchange::XtSwap.new_ws_async(ExConfig::default());
    ws.subscribe_depth_with_level(
        symbols,
        SubscribeDepthLevel::Level20,
        move |ob| {
            let tx = tx.clone();
            async move {
                println!("[xt limited depth] {}", fmt_ob(&ob, 5));
                let _ = tx.send(ob);
            }
        },
    );
    let h = tokio::spawn(ws.run());

    let ob = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .expect("timeout waiting limited depth")
        .expect("channel closed");

    assert_eq!(ob.exchange, ex_core::Exchange::XtSwap);
    assert!(!ob.asks.is_empty() && !ob.bids.is_empty());

    // 继续跑一段时间，持续打印行情（默认 30s，可用 XT_WS_RUN_SECS 调整）
    tokio::time::sleep(Duration::from_secs(run_secs())).await;
    h.abort();
}

/// 真实网络测试（默认忽略）：
/// - 增量深度：`depth_update@{symbol},{interval}`
/// - 本地订单簿：REST 快照 + 增量维护（见 XT 文档）
///
/// 运行：
/// - `cargo test -p xt --test ws_live_public -- --ignored --nocapture`
#[tokio::test]
async fn test_xt_public_ws_incremental_depth_live() {
    let (tx, mut rx) = mpsc::unbounded_channel::<ex_core::OrderBook>();
    let symbols = vec![Symbol::new("BTC"), Symbol::new("ETH")];

    let ws = Exchange::XtSwap.new_ws_async(ExConfig::default());
    ws.subscribe_depth_with_level(
        symbols,
        SubscribeDepthLevel::Level1,
        move |ob| {
            let tx = tx.clone();
            async move {
                // println!("[xt incremental depth] {}", fmt_ob(&ob, 5));
                let _ = tx.send(ob);
            }
        },
    );
    let h = tokio::spawn(ws.run());

    let ob = tokio::time::timeout(Duration::from_secs(45), rx.recv())
        .await
        .expect("timeout waiting incremental depth")
        .expect("channel closed");

    assert_eq!(ob.exchange, ex_core::Exchange::XtSwap);
    assert!(!ob.asks.is_empty() && !ob.bids.is_empty());

    // 继续跑一段时间，持续打印行情（默认 30s，可用 XT_WS_RUN_SECS 调整）
    tokio::time::sleep(Duration::from_secs(run_secs())).await;
    h.abort();
}
