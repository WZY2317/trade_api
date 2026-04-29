use std::{collections::HashMap, sync::Arc};

use ex_core::{AsyncRest, BookTicker, Exchange};
use exchanges::base::{NewAsyncRest, NewAsyncWs};
use log::info;

#[tokio::main]
#[ignore]
async fn main() {
    common::init_logger();
    let exchange = Exchange::BitgetSwap;
    let rest = exchange.new_rest_async(Default::default());

    let symbols = rest
        .get_markets()
        .await
        .unwrap()
        .into_iter()
        .map(|x| x.symbol)
        .collect::<Vec<_>>();

    let bt_counts = Arc::new(std::sync::Mutex::new(
        symbols
            .iter()
            .map(|s| (s.clone(), 0u64))
            .collect::<HashMap<_, _>>(),
    ));

    let n = Arc::new(std::sync::Mutex::new(0u64));

    let ws = exchange.public_ws_async();

    ws.subscribe_bookticker_sync(symbols, move |bt: BookTicker| {
        let mut bt_counts = bt_counts.lock().unwrap();
        let entry = bt_counts.entry(bt.symbol.clone()).or_default();
        *entry = entry.wrapping_add(1);

        let mut n = n.lock().unwrap();
        *n = n.wrapping_add(1);

        if (*n).is_multiple_of(1000) {
            info!("counts: {:?}", bt_counts);
            info!(
                "zero symbols: {:?}",
                bt_counts
                    .iter()
                    .filter(|(_, v)| **v == 0)
                    .collect::<Vec<_>>()
            );
        }
    });

    ws.run().await;
}
