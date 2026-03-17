use std::collections::HashMap;

use ex_core::{ExchangeWsBase, MarketBase};
use log::info;

fn main() {
    common::init_logger();

    let rest = bitget::BitgetSwapRest::default();

    let symbols: Vec<_> = rest
        .get_markets()
        .unwrap()
        .into_iter()
        .map(|m| m.symbol)
        .collect();

    let mut ws = bitget::BitgetSwapWs::default();

    let mut bt_counts = symbols
        .iter()
        .map(|s| (s.clone(), 0u64))
        .collect::<HashMap<_, _>>();

    let mut n = 0u64;

    ws.subscribe_booktickers(
        symbols,
        Box::new(move |bt| {
            let entry = bt_counts.entry(bt.symbol.clone()).or_default();
            *entry = entry.wrapping_add(1);

            n = n.wrapping_add(1);

            if n % 1000 == 0 {
                info!("counts: {:?}", bt_counts);
                info!(
                    "zero symbols: {:?}",
                    bt_counts
                        .iter()
                        .filter(|(_, v)| **v == 0)
                        .collect::<Vec<_>>()
                );
            }
        }),
    );

    ws.run(Box::new(|_| {
        info!("ws connected");
    }));
}
