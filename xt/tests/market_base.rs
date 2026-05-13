use ex_core::{Market, QuoteCcy, Symbol};
use rust_decimal::Decimal;
use xt::test_support;

#[test]
fn test_markets_from_symbol_list_json() {
    // minimal fixture with one symbol, matching XT v3 symbol/list structure
    let json = r#"{
      "returnCode":0,
      "msgInfo":"success",
      "error":null,
      "result":{
        "time":0,
        "version":"x",
        "symbols":[
          {
            "symbol":"btc_usdt",
            "contractType":"PERPETUAL",
            "baseCoin":"btc",
            "quoteCoin":"usdt",
            "tradeSwitch":true,
            "isOpenApi":true,
            "contractSize":"0.0001",
            "pricePrecision":1,
            "quantityPrecision":0,
            "minQty":"1",
            "minNotional":"10",
            "maxNotional":"25000000",
            "minStepPrice":"0.1"
          }
        ]
      }
    }"#;

    let markets = test_support::markets_from_symbol_list_json(json);
    assert_eq!(markets.len(), 1);
    let m: &Market = &markets[0];
    assert_eq!(m.exchange, ex_core::Exchange::XtSwap);
    assert_eq!(
        m.symbol,
        Symbol {
            base: "BTC".to_string(),
            quote: QuoteCcy::USDT
        }
    );
    assert_eq!(m.tick_size, Decimal::new(1, 1)); // 0.1
    assert_eq!(m.amount_size, Decimal::new(1, 4)); // quantityPrecision 0 => 1 * contractSize 0.0001
    assert_eq!(m.min_qty, Decimal::new(1, 4));     // minQty 1 * contractSize 0.0001
    assert_eq!(m.min_notional, Decimal::new(10, 0));
}

#[test]
fn test_book_ticker_from_depth_json() {
    let symbol = Symbol {
        base: "BTC".to_string(),
        quote: QuoteCcy::USDT,
    };
    let json = r#"{
      "returnCode":0,
      "msgInfo":"success",
      "error":null,
      "result":{
        "t":123,
        "s":"btc_usdt",
        "u":1,
        "b":[["100.0","2"],["99.0","3"]],
        "a":[["101.0","4"],["102.0","5"]]
      }
    }"#;
    let bt = test_support::book_ticker_from_depth_json(symbol, json);
    assert_eq!(bt.bid_price, Decimal::new(1000, 1));
    assert_eq!(bt.bid_qty, Decimal::new(2, 0));
    assert_eq!(bt.ask_price, Decimal::new(1010, 1));
    assert_eq!(bt.ask_qty, Decimal::new(4, 0));
    assert_eq!(bt.remote_time_ms, 123);
}

#[test]
fn test_funding_from_funding_rate_json() {
    let symbol = Symbol {
        base: "BTC".to_string(),
        quote: QuoteCcy::USDT,
    };
    let json = r#"{
      "returnCode":0,
      "msgInfo":"success",
      "error":null,
      "result":{
        "symbol":"btc_usdt",
        "fundingRate":-0.00007152242,
        "nextCollectionTime":1777363200000,
        "collectionInternal":8
      }
    }"#;
    let f = test_support::funding_from_funding_rate_json(symbol, json);
    assert_eq!(f.exchange, ex_core::Exchange::XtSwap);
    assert_eq!(f.funding_interval_hours, 8);
    assert!(f.funding_rate.is_sign_negative());
}
