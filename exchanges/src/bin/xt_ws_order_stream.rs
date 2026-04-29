use ex_core::{ExConfig, Exchange, Symbol};
use exchanges::AsyncWebsocket;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio::time::{timeout, Duration, Instant};

const XT_KEY_DEFAULT: &str = "";
const XT_SECRET_DEFAULT: &str = "";
const XT_SYMBOL_DEFAULT: &str = "UNI";
const XT_RUN_SECS_DEFAULT: &str = "60";

fn env_or_default(key: &str, default: &str) -> String {
    let v = std::env::var(key).unwrap_or_default();
    if v.is_empty() {
        default.to_string()
    } else {
        v
    }
}

#[tokio::main(flavor = "multi_thread")]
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

    let (tx, mut rx) = mpsc::unbounded_channel::<()>();
    let cnt = Arc::new(AtomicUsize::new(0));
    let cnt_cb = cnt.clone();

    let ws = AsyncWebsocket::new(Exchange::XtSwap, config);
    ws.subscribe_order_sync(vec![Symbol::new(&symbol)], move |o| {
        let n = cnt_cb.fetch_add(1, Ordering::Relaxed) + 1;
        println!(
            "[order#{n}] symbol={} state={:?} order_id={} client_id={:?} side={:?} pos_side={:?} price={:?} qty={}",
            o.symbol, o.state, o.order_id, o.custom_order_id, o.side, o.position_side, o.price, o.amount
        );
        let _ = tx.send(());
    });

    let run_handle = tokio::spawn(ws.run());

    let deadline = Instant::now() + Duration::from_secs(run_secs);
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let _ = timeout(remaining.min(Duration::from_secs(5)), rx.recv()).await;
    }

    run_handle.abort();
    println!(
        "done. received order updates: {}",
        cnt.load(Ordering::Relaxed)
    );
}
