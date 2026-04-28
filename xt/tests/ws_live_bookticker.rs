use exchanges::NewAsyncWs;
use ex_core::{BookTicker, ExConfig, Exchange, Symbol};
use std::time::Duration;
use tokio::sync::mpsc;

fn run_secs() -> u64 {
    std::env::var("XT_WS_RUN_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(30)
}

fn fmt_bt(bt: &BookTicker) -> String {
    format!(
        "exchange={:?} symbol={:?} bid=({}, {}) ask=({}, {}) rt_ms={} lt_ns={}",
        bt.exchange,
        bt.symbol,
        bt.bid_price,
        bt.bid_qty,
        bt.ask_price,
        bt.ask_qty,
        bt.remote_time_ms,
        bt.local_time_ns
    )
}

/// 真实网络测试（默认忽略）：
/// - XT futures 无独立 bookTicker 频道；此订阅通过 5 档深度派生买一卖一
///
/// 运行：
/// - `XT_WS_RUN_SECS=120 cargo test -p xt --test ws_live_bookticker -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn test_xt_public_ws_bookticker_live_print() {
    let (tx, mut rx) = mpsc::unbounded_channel::<BookTicker>();

    let ws = Exchange::XtSwap.new_ws_async(ExConfig::default());
    ws.subscribe_connection_change(|ev| {
        println!("[xt ws event] {:?}", ev);
    });
    ws.subscribe_bookticker(vec![Symbol::new("BTC")], move |bt| {
        let tx = tx.clone();
        async move {
            println!("[xt bookticker] {}", fmt_bt(&bt));
            let _ = tx.send(bt);
        }
    });

    let h = tokio::spawn(ws.run());

    // 先确认至少收到一条，避免“跑着但没数据”的假阳性
    let bt = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .expect("timeout waiting bookticker")
        .expect("channel closed (ws task likely exited)");
    assert_eq!(bt.exchange, ex_core::Exchange::XtSwap);
    assert!(bt.bid_price > rust_decimal::Decimal::ZERO);
    assert!(bt.ask_price > rust_decimal::Decimal::ZERO);

    // 持续打印一段时间，方便肉眼观察
    tokio::time::sleep(Duration::from_secs(run_secs())).await;
    h.abort();
}

