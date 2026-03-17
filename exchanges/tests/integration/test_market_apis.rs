use exchanges::base::*;

fn rand() -> usize {
    use std::sync::Once;
    static INIT: Once = Once::new();
    INIT.call_once(|| unsafe {
        libc::srand(libc::time(std::ptr::null_mut()) as u32);
    });
    unsafe { libc::rand() as usize }
}

#[test]
#[ignore = "binance need http proxy to access"]
fn test_okx_testnet_market() {
    std::env::set_var("OKX_TESTNET", "1");
    let s = Symbol::new("ADA");
    dbg!(Exchange::OkxSpot
        .new_rest(ExConfig::default())
        .get_market_by_symbol(s.clone())
        .unwrap());
    dbg!(Exchange::OkxSwap
        .new_rest(ExConfig::default())
        .get_market_by_symbol(s.clone())
        .unwrap());
}

#[test]
#[ignore = "binance need http proxy to access"]
fn test_market_rest() {
    common::init_logger();
    for exchange in Exchange::iter().into_iter().rev() {
        dbg!(exchange);
        let client = exchange.new_rest(ExConfig::default());
        assert_eq!(client.exchange(), exchange);
        let now = common::time_ms();
        let server_time = client.server_time().unwrap();
        assert!((now as i64 - server_time as i64).abs() < 5000);

        // 跳过对接完成度较低的交易所
        if !matches!(
            exchange,
            Exchange::BinanceSwap
                | Exchange::GateSwap
                | Exchange::OkxSwap
                | Exchange::OkxSpot
                | Exchange::DydxSwap
                | Exchange::CoinexSwap
        ) {
            continue;
        }
        let is_swap = exchange.to_string().ends_with("Swap");

        let tickers = client.get_tickers().unwrap();
        let s = tickers[rand() % tickers.len()].symbol.clone();
        dbg!(client.get_ticker_by_symbol(s.clone()).unwrap());

        if exchange != Exchange::DydxSwap {
            dbg!(client.get_book_tickers().unwrap().len());
        }
        dbg!(client.get_book_ticker_by_symbol(s.clone()).unwrap());

        let mut order_book = client.get_order_book(s.clone(), 10).unwrap();
        // dydx 的深度返回是不固定长度
        if exchange != Exchange::DydxSwap {
            assert_eq!(order_book.asks.len(), 10);
            assert_eq!(order_book.bids.len(), 10);
        }
        assert!(order_book.asks.windows(2).all(|w| w[0].0 <= w[1].0));
        order_book.bids.reverse();
        assert!(order_book.bids.windows(2).all(|w| w[0].0 <= w[1].0));

        let num_minutes = 313;
        let to = common::time_ms();
        let from = to - num_minutes * 60 * 1000;
        // let num_minutes = num_minutes as usize;
        let klines = client
            .get_minute_klines_by_symbol(s.clone(), from, to)
            .unwrap();
        // assert klines is sort in time asc
        assert!(klines.first().unwrap().start_ms <= klines.last().unwrap().start_ms);
        debug_assert!(klines.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
        debug_assert!(klines
            .windows(2)
            .all(|w| w[1].start_ms - w[0].start_ms == 60 * 1000));
        // TODO check kline len should same

        client.get_markets().unwrap();
        dbg!(client.get_market_by_symbol(s.clone()).unwrap());

        dbg!(client.get_multiplier_by_symbol(s.clone()).unwrap());
        if !is_swap || exchange == Exchange::DydxSwap {
            continue;
        }

        client.get_fundings().unwrap();
        dbg!(client.get_funding_by_symbol(s.clone()).unwrap());
        // 币安的仓位挡位接口需要鉴权
        if exchange != Exchange::BinanceSwap {
            client.max_position_amount(10).unwrap();
            dbg!(client.max_position_amount_by_symbol(s.clone(), 10).unwrap());
        }
    }
}

mod okx {
    mod swap {
        use exchanges::base::{ExConfig, Exchange, MarketBase, NewRest, Symbol};

        #[test]
        #[ignore]
        fn test_okx_max_position_amount() {
            let client = Exchange::OkxSwap.new_rest(ExConfig::default());
            dbg!(client
                .max_position_amount_by_symbol(Symbol::new("SNX"), 10)
                .unwrap());
        }

        #[test]
        #[ignore]
        fn test_okx_interest_rate() {
            let client = Exchange::OkxSwap.new_rest(ExConfig::default());
            dbg!(client.interest_rate().unwrap().len());
        }

        #[test]
        #[ignore]
        fn test_okx_get_tickers() {
            let client = Exchange::OkxSwap.new_rest(ExConfig::default());
            let tickers = client.get_tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore]
        fn test_okx_get_ticker_by_symbol() {
            let client = Exchange::OkxSwap.new_rest(ExConfig::default());
            let symbol = Symbol::new("OKB");
            let ticker = client.get_ticker_by_symbol(symbol).unwrap();
            dbg!(&ticker);
        }
    }
}

#[cfg(test)]
mod kucoin {
    use crate::config::CONFIG;
    use exchanges::base::*;

    mod swap {
        use super::*;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_server_time() {
            let client = KucoinSwapRest::new(CONFIG.config(Exchange::KucoinSwap));
            let now = common::time_ms();
            let server_time = client.server_time().unwrap();
            dbg!(&server_time);
            assert!((now as i64 - server_time as i64).abs() < 5000);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_tickers() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let tickers = client.get_tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_ticker_by_symbol() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let symbol = exchanges::base::Symbol::new("BNB");
            let ticker = client.get_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_book_tickers() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let book_tickers = client.get_book_tickers().unwrap();
            dbg!(&book_tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_book_ticker_by_symbol() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let symbol = exchanges::base::Symbol::new("BNB");
            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&book_ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_order_book() {
            let client = KucoinSwapRest::new(CONFIG.config(Exchange::KucoinSwap));
            let symbol = exchanges::base::Symbol::new("BNB");
            let order_book = client.get_order_book(symbol.clone(), 20).unwrap();
            dbg!(&order_book);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_minute_klines_by_symbol() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let symbol = exchanges::base::Symbol::new("ETH");
            let num_minutes = 2;
            let to = common::time_ms();
            let from = to - num_minutes * 60 * 1000;
            let klines = client
                .get_minute_klines_by_symbol(symbol.clone(), from, to)
                .unwrap();
            dbg!(&klines.len());
            dbg!(&klines);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_markets() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let markets = client.get_markets().unwrap();
            dbg!(&markets);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_market_by_symbol() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let symbol = exchanges::base::Symbol::new("ETH");
            let market = client.get_market_by_symbol(symbol.clone()).unwrap();
            dbg!(&market);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_fundings() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let fundings = client.get_fundings().unwrap();
            dbg!(&fundings);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_funding_by_symbol() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let symbol = exchanges::base::Symbol::new("ETH");
            let fundings = client.get_funding_by_symbol(symbol.clone()).unwrap();
            dbg!(&fundings);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_get_multiplier_by_symbol() {
            let client = CONFIG.rest(Exchange::KucoinSwap);
            let symbol = exchanges::base::Symbol::new("ETH");
            let multiplier = client.get_multiplier_by_symbol(symbol.clone()).unwrap();
            dbg!(&multiplier);
        }
    }

    mod spot {

        use super::*;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_server_time() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let now = common::time_ms();
            let server_time = client.server_time().unwrap();
            dbg!(&server_time);
            assert!((now as i64 - server_time as i64).abs() < 5000);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_tickers() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let tickers = client.get_tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_ticker_by_symbol() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let symbol = exchanges::base::Symbol::new("BNB");
            let ticker = client.get_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_book_tickers() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let book_tickers = client.get_book_tickers().unwrap();
            dbg!(&book_tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_book_ticker_by_symbol() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let symbol = exchanges::base::Symbol::new("BNB");
            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&book_ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_order_book() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let symbol = exchanges::base::Symbol::new("BNB");
            let order_book = client.get_order_book(symbol.clone(), 20).unwrap();
            dbg!(&order_book);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_minute_klines_by_symbol() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let symbol = exchanges::base::Symbol::new("BTC");
            let num_minutes = 2;
            let to = common::time_ms();
            let from = to - num_minutes * 60 * 1000;
            let klines = client
                .get_minute_klines_by_symbol(symbol.clone(), from, to)
                .unwrap();
            dbg!(&klines.len());
            dbg!(&klines);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_markets() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let markets = client.get_markets().unwrap();
            dbg!(&markets);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_market_by_symbol() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let symbol = exchanges::base::Symbol::new("BTC");
            let market = client.get_market_by_symbol(symbol.clone()).unwrap();
            dbg!(&market);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_multiplier_by_symbol() {
            let client = KucoinSpotRest::new(CONFIG.config(Exchange::KucoinSpot));
            let symbol = exchanges::base::Symbol::new("BTC");
            let price = client.get_multiplier_by_symbol(symbol.clone()).unwrap();
            dbg!(&price);
        }
    }
}

#[cfg(test)]
mod bitget {

    mod swap {
        use crate::config::CONFIG;
        use exchanges::base::*;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_tickers() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let tickers = client.tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_ticker_by_symbol() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let ticker = client.get_ticker_by_symbol(Symbol::default()).unwrap();
            dbg!(&ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_book_tickers() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let book_tickers = client.get_book_tickers().unwrap();
            dbg!(&book_tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_book_ticker_by_symbol() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let book_ticker = client.get_book_ticker_by_symbol(Symbol::default()).unwrap();
            dbg!(&book_ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_order_book() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let order_book = client.get_order_book(Symbol::default(), 20).unwrap();
            dbg!(&order_book);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_minute_klines_by_symbol() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let num_minutes = 2;
            let to = common::time_ms();
            let from = to - num_minutes * 60 * 1000;
            let klines = client
                .get_minute_klines_by_symbol(Symbol::default(), from, to)
                .unwrap();
            dbg!(&klines.len());
            dbg!(&klines);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_markets() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let markets = client.get_markets().unwrap();
            dbg!(&markets);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_market_by_symbol() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let market = client.get_market_by_symbol(Symbol::default()).unwrap();
            dbg!(&market);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_funding_by_symbol() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let fundings = client.get_funding_by_symbol(Symbol::default()).unwrap();
            dbg!(&fundings);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_max_position_amount() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let amount = client.max_position_amount(10).unwrap();
            dbg!(&amount);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_multiplier_by_symbol() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let multiplier = client.get_multiplier_by_symbol(Symbol::default()).unwrap();
            dbg!(&multiplier);
        }
    }

    mod spot {
        use crate::config::CONFIG;
        use exchanges::base::{Exchange, MarketBase, Symbol};

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_tickers() {
            let client = CONFIG.rest(Exchange::BitgetSpot);
            let tickers = client.get_tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_ticker_by_symbol() {
            let client = CONFIG.rest(Exchange::BitgetSpot);
            let ticker = client.get_ticker_by_symbol(Symbol::default()).unwrap();
            dbg!(&ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_book_tickers() {
            let client = CONFIG.rest(Exchange::BitgetSpot);
            let book_tickers = client.get_book_tickers().unwrap();
            dbg!(&book_tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_book_ticker_by_symbol() {
            let client = CONFIG.rest(Exchange::BitgetSpot);
            let book_ticker = client.get_book_ticker_by_symbol(Symbol::default()).unwrap();
            dbg!(&book_ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_order_book() {
            let client = CONFIG.rest(Exchange::BitgetSpot);
            let order_book = client.get_order_book(Symbol::default(), 20).unwrap();
            dbg!(&order_book);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_minute_klines_by_symbol() {
            let client = CONFIG.rest(Exchange::BitgetSpot);
            let num_minutes = 2;
            let to = common::time_ms();
            let from = to - num_minutes * 60 * 1000;
            let klines = client
                .get_minute_klines_by_symbol(Symbol::default(), from, to)
                .unwrap();
            dbg!(&klines.len());
            dbg!(&klines);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_markets() {
            let client = CONFIG.rest(Exchange::BitgetSpot);
            let markets = client.get_markets().unwrap();
            dbg!(&markets);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_market_by_symbol() {
            let client = CONFIG.rest(Exchange::BitgetSpot);
            let market = client.get_market_by_symbol(Symbol::default()).unwrap();
            dbg!(&market);
        }
    }
}

mod huobi {
    mod swap {
        use ex_core::{Exchange, MarketBase};
        use huobi::HuobiSwapRest;

        use crate::config::CONFIG;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_server_time() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let now = common::time_ms();
            let server_time = client.server_time().unwrap();
            dbg!(&server_time);
            assert!((now as i64 - server_time as i64).abs() < 5000);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_tickers() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let tickers = client.get_tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_ticker_by_symbol() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = exchanges::base::Symbol::new("BTC");
            let ticker = client.get_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_book_tickers() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let book_tickers = client.get_book_tickers().unwrap();
            dbg!(&book_tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_book_ticker_by_symbol() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = exchanges::base::Symbol::new("BTC");
            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&book_ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_order_book() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = exchanges::base::Symbol::new("BTC");
            let order_book = client.get_order_book(symbol.clone(), 20).unwrap();
            dbg!(&order_book);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_minute_klines_by_symbol() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = exchanges::base::Symbol::new("BTC");
            let num_minutes = 2;
            let to = common::time_ms();
            let from = to - num_minutes * 60 * 1000;
            let klines = client
                .get_minute_klines_by_symbol(symbol.clone(), from, to)
                .unwrap();
            dbg!(&klines.len());
            dbg!(&klines);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_markets() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let markets = client.get_markets().unwrap();
            dbg!(&markets);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_market_by_symbol() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = exchanges::base::Symbol::new("BTC");
            let market = client.get_market_by_symbol(symbol.clone()).unwrap();
            dbg!(&market);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_fundings() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let fundings = client.get_fundings().unwrap();
            dbg!(&fundings);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_funding_by_symbol() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = exchanges::base::Symbol::new("BTC");
            let fundings = client.get_funding_by_symbol(symbol.clone()).unwrap();
            dbg!(&fundings);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_max_position_amount() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let amount = client.max_position_amount(10).unwrap();
            dbg!(&amount);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_max_position_amount_by_symbol() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = exchanges::base::Symbol::new("BTC");
            let amount = client
                .max_position_amount_by_symbol(symbol.clone(), 10)
                .unwrap();
            dbg!(&amount);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_multiplier_by_symbol() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = exchanges::base::Symbol::new("BTC");
            let multiplier = client.get_multiplier_by_symbol(symbol.clone()).unwrap();
            dbg!(&multiplier);
        }
    }

    mod spot {
        use ex_core::{Exchange, MarketBase};

        use crate::config::CONFIG;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_server_time() {
            let client = CONFIG.rest(Exchange::HuobiSpot);
            let now = common::time_ms();
            let server_time = client.server_time().unwrap();
            dbg!(&server_time);
            assert!((now as i64 - server_time as i64).abs() < 5000);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_tickers() {
            let client = CONFIG.rest(Exchange::HuobiSpot);
            let tickers = client.get_tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_ticker_by_symbol() {
            let client = CONFIG.rest(Exchange::HuobiSpot);
            let symbol = exchanges::base::Symbol::new("BTC");
            let ticker = client.get_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_book_tickers() {
            let client = CONFIG.rest(Exchange::HuobiSpot);
            let book_tickers = client.get_book_tickers().unwrap();
            dbg!(&book_tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_book_ticker_by_symbol() {
            let client = CONFIG.rest(Exchange::HuobiSpot);
            let symbol = exchanges::base::Symbol::new("BTC");
            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&book_ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_order_book() {
            let client = CONFIG.rest(Exchange::HuobiSpot);
            let symbol = exchanges::base::Symbol::new("BTC");
            let order_book = client.get_order_book(symbol.clone(), 20).unwrap();
            dbg!(&order_book);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_minute_klines_by_symbol() {
            let client = CONFIG.rest(Exchange::HuobiSpot);
            let symbol = exchanges::base::Symbol::new("BTC");
            let num_minutes = 2;
            let to = common::time_ms();
            let from = to - num_minutes * 60 * 1000;
            let klines = client
                .get_minute_klines_by_symbol(symbol.clone(), from, to)
                .unwrap();
            dbg!(&klines.len());
            dbg!(&klines);
        }
    }
}

mod coinw {
    mod spot {
        use coinw::CoinWRest;
        use ex_core::{Exchange, MarketBase};

        use crate::config::CONFIG;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_tickers() {
            let client = CoinWRest::new(CONFIG.config(Exchange::CoinWSpot), Exchange::CoinWSpot);
            let tickers = client.get_tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_ticker_by_symbol() {
            let client = CoinWRest::new(CONFIG.config(Exchange::CoinWSpot), Exchange::CoinWSpot);
            let symbol = exchanges::base::Symbol::new("BTC");
            let ticker = client.get_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_order_book() {
            let client = CoinWRest::new(
                CONFIG.config(exchanges::base::Exchange::CoinWSpot),
                Exchange::CoinWSpot,
            );
            let symbol = exchanges::base::Symbol::new("BTC");
            let order_book = client.get_order_book(symbol.clone(), 20).unwrap();
            dbg!(&order_book);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_minute_klines_by_symbol() {
            let client = CoinWRest::new(
                CONFIG.config(exchanges::base::Exchange::CoinWSpot),
                Exchange::CoinWSpot,
            );
            let symbol = exchanges::base::Symbol::new("BTC");
            let num_minutes = 2;
            let to = common::time_ms();
            let from = to - num_minutes * 60 * 1000;
            let klines = client
                .get_minute_klines_by_symbol(symbol.clone(), from, to)
                .unwrap();
            dbg!(&klines.len());
            dbg!(&klines);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_markets() {
            let client = CoinWRest::new(
                CONFIG.config(exchanges::base::Exchange::CoinWSpot),
                Exchange::CoinWSpot,
            );
            let markets = client.get_markets().unwrap();
            dbg!(&markets);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_market_by_symbol() {
            let client = CoinWRest::new(
                CONFIG.config(exchanges::base::Exchange::CoinWSpot),
                Exchange::CoinWSpot,
            );
            let symbol = exchanges::base::Symbol::new("BTC");
            let market = client.get_market_by_symbol(symbol.clone()).unwrap();
            dbg!(&market);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_book_tickers() {
            let client = CoinWRest::new(
                CONFIG.config(exchanges::base::Exchange::CoinWSpot),
                Exchange::CoinWSpot,
            );
            let book_tickers = client.get_book_tickers().unwrap();
            dbg!(&book_tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_book_ticker_by_symbol() {
            let client = CoinWRest::new(
                CONFIG.config(exchanges::base::Exchange::CoinWSpot),
                Exchange::CoinWSpot,
            );
            let symbol = exchanges::base::Symbol::new("BTC");
            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&book_ticker);
        }
    }
}

mod bitmex {
    mod swap {
        use bitmex::BitmexRest;
        use ex_core::{Exchange, MarketBase};

        use crate::config::CONFIG;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_tickers() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let tickers = client.get_tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_ticker_by_symbol() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let symbol = exchanges::base::Symbol::new("XBT");
            let ticker = client.get_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_book_tickers() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let book_tickers = client.get_book_tickers().unwrap();
            dbg!(&book_tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_book_ticker_by_symbol() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let symbol = exchanges::base::Symbol::new("XBT");
            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&book_ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_order_book() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let symbol = exchanges::base::Symbol::new("XBT");
            let order_book = client.get_order_book(symbol.clone(), 20).unwrap();
            dbg!(&order_book);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_minute_klines_by_symbol() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let symbol = exchanges::base::Symbol::new("XBT");
            let num_minutes = 3;
            let to = common::time_ms();
            let from = to - num_minutes * 60 * 1000;
            let klines = client
                .get_minute_klines_by_symbol(symbol.clone(), from, to)
                .unwrap();
            dbg!(&klines.len());
            dbg!(&klines);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_markets() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let markets = client.get_markets().unwrap();
            dbg!(&markets);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_market_by_symbol() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let symbol = exchanges::base::Symbol::new("XBT");
            let market = client.get_market_by_symbol(symbol.clone()).unwrap();
            dbg!(&market);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_fundings() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let fundings = client.get_fundings().unwrap();
            dbg!(&fundings);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_funding_by_symbol() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let symbol = exchanges::base::Symbol::new("XBT");
            let fundings = client.get_funding_by_symbol(symbol.clone()).unwrap();
            dbg!(&fundings);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_swap_get_multiplier_by_symbol() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let symbol = exchanges::base::Symbol::new("XBT");
            let multiplier = client.get_multiplier_by_symbol(symbol.clone()).unwrap();
            dbg!(&multiplier);
        }
    }

    mod spot {
        use ex_core::{Exchange, MarketBase};

        use crate::config::CONFIG;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_spot_get_tickers() {
            let client = CONFIG.rest(Exchange::BitmexSpot);
            let tickers = client.get_tickers().unwrap();
            dbg!(&tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_spot_get_ticker_by_symbol() {
            let client = CONFIG.rest(Exchange::BitmexSpot);
            let symbol = exchanges::base::Symbol::new("XBT");
            let ticker = client.get_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_spot_get_book_tickers() {
            let client = CONFIG.rest(Exchange::BitmexSpot);
            let book_tickers = client.get_book_tickers().unwrap();
            dbg!(&book_tickers);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_spot_get_book_ticker_by_symbol() {
            let client = CONFIG.rest(Exchange::BitmexSpot);
            let symbol = exchanges::base::Symbol::new("XBT");
            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();
            dbg!(&book_ticker);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_spot_get_order_book() {
            let client = CONFIG.rest(Exchange::BitmexSpot);
            let symbol = exchanges::base::Symbol::new("XBT");
            let order_book = client.get_order_book(symbol.clone(), 20).unwrap();
            dbg!(&order_book);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_spot_get_minute_klines_by_symbol() {
            let client = CONFIG.rest(Exchange::BitmexSpot);
            let symbol = exchanges::base::Symbol::new("XBT");
            let num_minutes = 2;
            let to = common::time_ms();
            let from = to - num_minutes * 60 * 1000;
            let klines = client
                .get_minute_klines_by_symbol(symbol.clone(), from, to)
                .unwrap();
            dbg!(&klines.len());
            dbg!(&klines);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_spot_get_markets() {
            let client = CONFIG.rest(Exchange::BitmexSpot);
            let markets = client.get_markets().unwrap();
            dbg!(&markets);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_spot_get_market_by_symbol() {
            let client = CONFIG.rest(Exchange::BitmexSpot);
            let symbol = exchanges::base::Symbol::new("XBT");
            let market = client.get_market_by_symbol(symbol.clone()).unwrap();
            dbg!(&market);
        }
    }
}

#[cfg(test)]
mod binance {
    mod spot {
        use binance::BinanceSpotRest;
        use ex_core::{ExConfig, MarketBase, Symbol};

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_get_markets() {
            let rest = BinanceSpotRest::new(ExConfig::default());
            let r = rest.get_markets();
            dbg!(&r);
            assert!(r.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_get_market_by_symbol() {
            let rest = BinanceSpotRest::new(ExConfig::default());
            let r = rest.get_market_by_symbol(Symbol::new("BTC"));
            dbg!(&r);
            assert!(r.is_ok());
        }
    }

    mod spot_async {
        use binance::BnSpotAsyncRest;
        use ex_core::{AsyncRest, ExConfig};

        #[tokio::test]
        #[ignore = "need http proxy and api key"]
        async fn test_get_markets() {
            let rest = BnSpotAsyncRest::new(ExConfig::default());
            let r = rest.get_markets().await;
            dbg!(&r);
            assert!(r.is_ok());
        }
    }
    mod swap {
        use binance::BinanceSwapRest;
        use ex_core::{ExConfig, MarketBase, Symbol};
        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kline() {
            let rest = BinanceSwapRest::new(ExConfig::default());
            let klines = rest
                .get_kline(Symbol::default(), 160, None, Some(1737689399999), "5m")
                .unwrap();
            dbg!(&klines);
            dbg!(&klines.len());
        }
    }
}
