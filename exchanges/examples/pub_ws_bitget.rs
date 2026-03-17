use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use ex_core::{BookTicker, Exchange, ExchangeWsBase, MarketBase, Symbol};
use exchanges::base::{NewRest, NewWs};

fn main() {
    common::init_logger();
    let symbols = Exchange::BitgetSwap
        .new_rest(Default::default())
        .get_markets()
        .unwrap()
        .into_iter()
        .map(|x| x.symbol)
        .collect::<Vec<Symbol>>();
    // let symbols = vec!["OCEAN".into(), "CELO".into(), "MASK".into(), "API3".into()];

    let mut ws = Exchange::BitgetSwap.new_ws(Default::default());

    let tickers = Arc::new(Mutex::new(HashMap::new()));

    ws.subscribe_booktickers(
        symbols.clone(),
        Box::new({
            let tickers = tickers.clone();
            move |bt: BookTicker| {
                // let bt1 = bt.clone();
                let remote_time_ms = bt.remote_time_ms;
                let old = match tickers.lock().unwrap().insert(bt.symbol.clone(), bt) {
                    Some(old) => old,
                    None => {
                        return;
                    }
                };

                let interval = remote_time_ms.saturating_sub(old.remote_time_ms);
                #[allow(clippy::manual_range_contains)]
                if interval >= 320 {
                    log::warn!("{:?}: remote latency\t {}ms", old.symbol, interval,);
                    // log::warn!("{bt1:?} {old:?}");
                } else if interval < 150 && interval >= 50 {
                    log::warn!("{:?}: remote latency\t {}ms (short)", old.symbol, interval,);
                } else if interval < 50 {
                    log::warn!(
                        "{:?}: remote latency\t {}ms (very short)",
                        old.symbol,
                        interval,
                    );
                }
            }
        }),
    );
    std::thread::spawn(move || {
        ws.run(Box::new(|_| {}));
    });

    std::thread::sleep(std::time::Duration::from_secs(1));
    loop {
        std::thread::sleep(std::time::Duration::from_millis(100));

        let now_ns = common::time_ns();

        let tickers = tickers.lock().unwrap();
        for symbol in symbols.iter() {
            match tickers.get(symbol) {
                Some(ticker) => {
                    if now_ns - ticker.local_time_ns >= 500_000_000 {
                        log::warn!(
                            "{:?}: local latency {}ms",
                            symbol,
                            (now_ns - ticker.local_time_ns) / 1_000_000,
                        );
                    }
                }
                None => {
                    log::error!("{:?}: None", symbol);
                }
            }
        }
    }
}
