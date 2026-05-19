use ex_core::{ExConfig, Exchange, OrderBook, Symbol};
use exchanges::AsyncWebsocket;

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    common::init_logger();
    let client = AsyncWebsocket::new(Exchange::XtSwap, ExConfig::default());

    // 监控连接状态变化（断线/重连）
    client.subscribe_connection_change(|evt| {
        eprintln!("[WS_EVENT] {evt:?}");
    });

    let symbols = vec![Symbol::new("BTC"), Symbol::new("ETH")];
    let f = move |bt: OrderBook| async move {
        dbg!(&bt);
    };
    client.subscribe_depth_with_level(symbols, ex_core::SubscribeDepthLevel::Level1, f);

    eprintln!("Starting XT market live...");
    client.run().await;
    eprintln!("XT market live exited.");
}
