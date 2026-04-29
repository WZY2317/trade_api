use ex_core::BookTicker;
use ex_core::{Exchange, Symbol, WebsocketEvent};
use exchanges::NewAsyncWs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

#[tokio::main]
async fn main() {
    std::env::set_var(
        "RUST_LOG",
        "info,exchanges::base::ws=debug,binance::swap::ws=debug",
    );
    common::init_logger();

    let ws = Exchange::BinanceSwap.new_ws_async(Default::default());
    let count = Arc::new(AtomicUsize::new(0));
    let booktickers = Arc::new(Mutex::new(Vec::<BookTicker>::new()));

    ws.subscribe_connection_change(|evt: WebsocketEvent| {
        println!("connection: {evt:?}");
    });

    ws.subscribe_bookticker(vec![Symbol::new("BTC")], {
        let count = count.clone();
        let booktickers = booktickers.clone();
        move |bt: BookTicker| {
            let count = count.clone();
            let booktickers = booktickers.clone();
            async move {
                let n = count.fetch_add(1, Ordering::Relaxed) + 1;
                println!("{n} {bt:?}");
                booktickers.lock().await.push(bt);
            }
        }
    });

    ws.run().await;
}
