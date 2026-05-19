use ex_core::{ExConfig, Exchange, Symbol};
use exchanges::AsyncWebsocket;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::time::{Duration, Instant};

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

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    common::init_logger();

    let key = env_or_default("XT_KEY", XT_KEY_DEFAULT);
    let secret = env_or_default("XT_SECRET", XT_SECRET_DEFAULT);
    if key.is_empty() || secret.is_empty() {
        eprintln!("missing XT_KEY / XT_SECRET");
        std::process::exit(2);
    }

    let symbol = env_or_default("XT_SYMBOL", XT_SYMBOL_DEFAULT);
    let run_secs: u64 = env_or_default("XT_RUN_SECS", XT_RUN_SECS_DEFAULT)
        .parse()
        .unwrap_or(600);

    let config = ExConfig {
        key,
        secret,
        ..Default::default()
    };

    let symbols = vec![Symbol::new(&symbol)];
    let ws = AsyncWebsocket::new(Exchange::XtSwap, config);

    ws.subscribe_connection_change(|evt| {
        log::info!("XT_USER_WS_CONNECTION event={evt:?}");
    });

    let order_cnt = Arc::new(AtomicUsize::new(0));
    let exec_cnt = Arc::new(AtomicUsize::new(0));
    let bal_cnt = Arc::new(AtomicUsize::new(0));

    {
        let c = order_cnt.clone();
        ws.subscribe_order_sync(symbols.clone(), move |o| {
            let n = c.fetch_add(1, Ordering::Relaxed) + 1;
            println!(
                "[order#{n}] symbol={} state={:?} order_id={} client_id={:?} side={:?} pos_side={:?} price={:?} qty={}",
                o.symbol, o.state, o.order_id, o.custom_order_id, o.side, o.position_side, o.price, o.amount
            );
        });
    }
    {
        let c = exec_cnt.clone();
        ws.subscribe_execution(symbols.clone(), move |e| {
            let c = c.clone();
            async move {
                let n = c.fetch_add(1, Ordering::Relaxed) + 1;
                let (fee, fee_ccy) = e
                    .fee
                    .as_ref()
                    .map(|f| (Some(f.fee), f.fee_ccy.clone()))
                    .unwrap_or((None, String::new()));
                println!(
                    "[exec#{n}] symbol={} exec_type={:?} side={:?} last_px={} last_qty={} filled={} avg_px={} fee={:?} fee_ccy={} order_id={} client_id={}",
                    e.symbol,
                    e.execution_type,
                    e.side,
                    e.last_price,
                    e.last_amount,
                    e.filled_amount,
                    e.average_price,
                    fee,
                    fee_ccy,
                    e.order_id,
                    e.custom_order_id
                );
            }
        });
    }
    {
        let c = bal_cnt.clone();
        ws.subscribe_account(move |b| {
            let c = c.clone();
            async move {
                let n = c.fetch_add(1, Ordering::Relaxed) + 1;
                println!(
                    "[balance#{n}] total={} available={:?}",
                    b.total, b.available
                );
            }
        });
    }

    let run_handle = tokio::spawn(ws.run());

    let deadline = Instant::now() + Duration::from_secs(run_secs);
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    run_handle.abort();
    println!(
        "done. order_updates={} exec_updates={} balance_updates={}",
        order_cnt.load(Ordering::Relaxed),
        exec_cnt.load(Ordering::Relaxed),
        bal_cnt.load(Ordering::Relaxed)
    );
}
