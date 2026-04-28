use std::env;

use ex_core::{Exchange, ExConfig, Order, Symbol};
use exchanges::NewAsyncWs;

#[tokio::main]
async fn main() {
    common::init_logger();

    let exchange = Exchange::BinanceSwap;
    let config = ExConfig{
        key: "eZQmJRFhnvh16eyKQHJ1R1QcLDFB9thNW1ElmhIQgA972QiH2u9H2GB9tbpZXXQL".to_string(),
        secret: "DdUmQZQ4sAyEzlh2kOAAQOizrOjeCbuToLOQkP1o0GM4EL1SyinalS3djIzpfCeH".to_string(),
        ..Default::default()
    };
    let symbols =vec![
        Symbol::new("RAVE"),
        Symbol::new("KAT"),
    ];

    log::info!(
        "starting BinanceSwap order ws test, symbols={symbols:?}, testnet={} proxy={:?}",
        config.is_testnet,
        config.proxy
    );

    let ws = exchange.new_ws_async(config);

    ws.subscribe_connection_change(move |evt| {
        log::info!("ORDER_WS_CONNECTION exchange=BinanceSwap event={evt:?}");
    });

    ws.subscribe_order(symbols, move |order: Order| async move {
        let client_id = order.custom_order_id.clone().unwrap_or_default();
        println!(
            "ORDER_UPDATE exchange=BinanceSwap symbol={} state={:?} side={:?} order_id={} client_id={} filled={} avg_px={} fee={}",
            order.symbol,
            order.state,
            order.side,
            order.order_id,
            client_id,
            order.filled_amount,
            order.avg_price,
            order.fee,
        );
    });

    ws.run().await;
}
