use ex_core::ws::{ws_connect_async, AsyncWs, OrderCallback, Subscribe, WsRead, WsWrite};
use ex_core::{ExConfig, Symbol};
use std::sync::{
    atomic::{AtomicUsize, Ordering as AtomicOrdering},
    Arc,
};
use std::time::Duration;
use tokio::time::timeout;
use xt::{XtSwapAsyncWs, XtWsKind};

const XT_KEY_DEFAULT: &str = "";
const XT_SECRET_DEFAULT: &str = "";
const XT_SYMBOL_DEFAULT: &str = "UNI";
const XT_RUN_SECS_DEFAULT: &str = "600";

fn env_or_default(key: &str, default: &str) -> String {
    let v = std::env::var(key).unwrap_or_default();
    if v.is_empty() {
        default.to_string()
    } else {
        v
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let key = env_or_default("XT_KEY", XT_KEY_DEFAULT);
    let secret = env_or_default("XT_SECRET", XT_SECRET_DEFAULT);
    if key.is_empty() || secret.is_empty() {
        eprintln!("missing XT_KEY / XT_SECRET");
        std::process::exit(2);
    }

    let symbol = env_or_default("XT_SYMBOL", XT_SYMBOL_DEFAULT);
    let run_secs: u64 = env_or_default("XT_RUN_SECS", XT_RUN_SECS_DEFAULT)
        .parse()
        .unwrap_or(60);

    let config = ExConfig {
        key,
        secret,
        ..Default::default()
    };

    let mut state = XtSwapAsyncWs::new_with_kind(config.clone(), XtWsKind::User);
    let uri = state.ws_uri();
    let (mut r, mut w): (WsRead, WsWrite) = ws_connect_async(&uri, config.proxy.as_deref())
        .await
        .expect("ws_connect_async failed");

    // Count how many order updates we get.
    let cnt = Arc::new(AtomicUsize::new(0));
    let cnt_cb = cnt.clone();

    let sub = Subscribe {
        order_update_cb: Some(OrderCallback::Async(Box::new(move |o| {
            let cnt = cnt_cb.clone();
            Box::pin(async move {
                let n = cnt.fetch_add(1, AtomicOrdering::Relaxed) + 1;
                println!("[order#{n}] {:?} custom_id={:?}", o, o.custom_order_id);
            })
        }))),
        symbols: vec![Symbol::new(&symbol)],
        is_all_symbol: false,
        ..Default::default()
    };

    state
        .subscribe(sub, true, &mut r, &mut w)
        .await
        .expect("subscribe failed");

    let deadline = tokio::time::Instant::now() + Duration::from_secs(run_secs);
    while tokio::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match timeout(remaining, r.receive()).await {
            Ok(Ok((h, msg))) => {
                // let the ws impl decide whether to ignore
                if h.code == ws_tool::frame::OpCode::Text
                    || h.code == ws_tool::frame::OpCode::Binary
                {
                    let _ = state.on_msg(msg).await;
                }
            }
            _ => break,
        }
    }

    let got = cnt.load(AtomicOrdering::Relaxed);
    println!("done. received order updates: {got}");
}
