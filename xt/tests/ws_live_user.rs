#![allow(clippy::field_reassign_with_default)]

use ex_core::ws::{ws_connect_async, AsyncWs, Subscribe, WsRead, WsWrite};
use ex_core::ExConfig;
use std::time::Duration;
use tokio::sync::mpsc;

use xt::{XtSwapAsyncWs, XtWsKind};

/// 真实网络用户 WS 测试（默认忽略）。
///
/// 需要设置环境变量：
/// - `XT_KEY`
/// - `XT_SECRET`
///
/// 运行：
/// - `XT_KEY=... XT_SECRET=... cargo test -p xt --test ws_live_user -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn test_xt_user_ws_subscribe_ack_live() {
    let key = std::env::var("XT_KEY").ok().unwrap_or_default();
    let secret = std::env::var("XT_SECRET").ok().unwrap_or_default();
    if key.is_empty() || secret.is_empty() {
        // ignored test; allow dev to skip by not setting env.
        return;
    }

    let mut conf = ExConfig::default();
    conf.key = key;
    conf.secret = secret;

    let mut state = XtSwapAsyncWs::new_with_kind(conf.clone(), XtWsKind::User);
    let uri = state.ws_uri();
    let (mut r, mut w): (WsRead, WsWrite) =
        ws_connect_async(&uri, conf.proxy.as_deref()).await.unwrap();

    let (tx, mut rx) = mpsc::unbounded_channel::<()>();
    let tx_order = tx.clone();
    let tx_exec = tx.clone();
    let tx_bal = tx.clone();
    let sub = Subscribe {
        order_update_cb: Some(ex_core::ws::OrderCallback::Async(Box::new(move |_o| {
            let tx = tx_order.clone();
            Box::pin(async move {
                let _ = tx.send(());
            })
        }))),
        // also subscribe trade/balance in one request
        execution_update_cb: Some(ex_core::ws::ExecutionCallback::Async(Box::new(move |_e| {
            let tx = tx_exec.clone();
            Box::pin(async move {
                let _ = tx.send(());
            })
        }))),
        account_update_cb: Some(Box::new(move |_b| {
            let tx = tx_bal.clone();
            Box::pin(async move {
                let _ = tx.send(());
            })
        })),
        ..Default::default()
    };

    // subscribe should succeed; server will ack with {"code":0,"msg":"success"}
    state.subscribe(sub, true, &mut r, &mut w).await.unwrap();

    // We might not get any updates without account activity; just ensure connection stays alive shortly.
    let _ = tokio::time::timeout(Duration::from_secs(3), async {
        let (h, msg) = r.receive().await.unwrap();
        if h.code == ws_tool::frame::OpCode::Text || h.code == ws_tool::frame::OpCode::Binary {
            let _ = state.on_msg(msg).await;
        }
    })
    .await;

    // If any callback fires, it will send () to rx; not required, but confirms pipeline.
    let _ = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await;
}
