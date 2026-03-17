use bybit::{BybitSpotAsyncRest, BybitSpotRest, BybitSwapAsyncRest, BybitSwapRest, GET_SPOT_INFO};
use ex_core::{
    AsyncRest, ExConfig, Exchange, Order, OrderBase, PostOrderParams, Side, Symbol, TimeInForce,
};
use rust_decimal::Decimal;
use std::path::Path;
fn read_from_file() -> ExConfig {
    let path = "./tests/config.toml";
    let path = Path::new(path).canonicalize().unwrap();
    let path = path.to_str().unwrap();
    let config_str = std::fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("{path} {err}, please add config.toml to here"));
    toml::de::from_str::<ExConfig>(&config_str)
        .unwrap_or_else(|err| panic!("{path} parse error {err}"))
}
#[test]
#[ignore]
fn get_swap_tickers() {
    let conf = read_from_file();
    let client = BybitSwapRest::new(conf);
    let res = match client.get_tickers() {
        Ok(data) => {
            dbg!(&data);
            data
        }
        Err(err) => {
            eprintln!("Error: {:?}", err);
            // 返回一个默认值或者其他处理方式，这里示例返回一个空值
            return;
        }
    };
    dbg!(&res);
}
#[test]
#[ignore]
fn get_spot_tickers() {
    let conf = read_from_file();
    let client: BybitSpotRest = BybitSpotRest::new(conf);
    let res = client.get_spot_tickers().unwrap();
    dbg!(&res);
}
#[test]
fn get_all_instrument_swap_info() {
    let conf = read_from_file();
    let client = BybitSwapRest::new(conf);
    let res = client.get_product_info().unwrap();
    dbg!(&res);
}
#[test]
#[ignore]
fn get_instruments_spot_info() {
    let conf = read_from_file();
    let client = BybitSpotRest::new(conf);
    let res = client.get_instruments_spot_info().unwrap();
    dbg!(&res);
}
#[test]
#[ignore]
fn get_product_spot_info() {
    let info = &GET_SPOT_INFO.remote_and_remote;
    dbg!(&info);
}
#[test]
#[ignore]
fn get_ticker_by_symbol() {
    let conf = read_from_file();
    let client = BybitSpotRest::new(conf);
    let ticker = client.get_ticker_by_symbol(Symbol::new("ETH")).unwrap();
    dbg!(&ticker);
}
#[test]
#[ignore]
fn post_spot_order() {
    let conf: ExConfig = read_from_file();
    let client: BybitSpotRest = BybitSpotRest::new(conf.clone());
    let client_id = Exchange::BybitSpot.create_client_id(None);
    let order = Order {
        exchange: Exchange::BybitSpot,
        symbol: Symbol::new("WLD"),
        side: Side::Buy,
        price: Some(Decimal::new(12, 1)),
        amount: Decimal::new(5, 0),
        reduce_only: false,
        typ: ex_core::OrderType::Limit,
        time_in_force: TimeInForce::MakerOnly,
        custom_order_id: Some(client_id),
        ..Default::default()
    };
    let res = client
        .post_order(order, Some(PostOrderParams::default()))
        .unwrap();
    dbg!(&res);
}
#[test]
#[ignore]
fn cancel_spot_order() {
    let conf: ExConfig = read_from_file();
    let client: BybitSpotRest = BybitSpotRest::new(conf.clone());
    client
        .cancel_order(Symbol::new("WLD"), "1789967781245229568")
        .unwrap();
}
#[test]
#[ignore]
fn post_swap_order() {
    let conf: ExConfig = read_from_file();
    dbg!(&conf);
    let client: BybitSwapRest = BybitSwapRest::new(conf.clone());
    let order = Order {
        exchange: Exchange::BybitSwap,
        symbol: Symbol::new("SOL"),
        side: Side::Buy,
        price: Some(Decimal::new(135, 0)),
        amount: Decimal::new(10, 0),
        reduce_only: false,
        typ: ex_core::OrderType::Limit,
        time_in_force: TimeInForce::MakerOnly,
        ..Default::default()
    };
    let res = client
        .post_order(order, Some(PostOrderParams::default()))
        .unwrap();
    dbg!(&res);
}
#[tokio::test]
#[ignore]
async fn async_swap_order() {
    let conf: ExConfig = read_from_file();
    let client = BybitSpotAsyncRest::new(conf);
    let order = Order {
        exchange: Exchange::BybitSpot,
        symbol: Symbol::new("PEPE"),
        side: Side::Buy,
        price: Some(Decimal::new(9000, 9)),
        amount: Decimal::new(1000000, 0),
        reduce_only: false,
        typ: ex_core::OrderType::Limit,
        time_in_force: TimeInForce::MakerOnly,
        ..Default::default()
    };
    let res = client
        .post_order(order, Some(PostOrderParams::default()))
        .await
        .unwrap();
    dbg!(&res);
}

#[tokio::test]
#[ignore]
async fn async_cancel_spot_order() {
    let conf: ExConfig = read_from_file();
    let client: BybitSpotAsyncRest = BybitSpotAsyncRest::new(conf.clone());
    client
        .cancel_order(Symbol::new("PEPE"), "1789985394235021824")
        .await
        .unwrap();
}
#[tokio::test]
#[ignore]
async fn async_get_ticker_by_symbol() {
    let client: BybitSwapAsyncRest = BybitSwapAsyncRest::new(ExConfig::default());
    let ticker = client
        .get_tickers_by_symbol(Symbol::new("ETH"))
        .await
        .unwrap();
    dbg!(&ticker);
}
#[tokio::test]
#[ignore = "reason"]
async fn async_get_ticker_by_symbol_spot() {
    let client: BybitSpotAsyncRest = BybitSpotAsyncRest::new(ExConfig::default());
    let ticker = client
        .get_tickers_by_symbol(Symbol::new("ETH"))
        .await
        .unwrap();
    dbg!(&ticker);
}
#[test]
#[ignore = "reason"]
fn test_get_info_by_symbol() {
    let client: BybitSwapRest = BybitSwapRest::new(ExConfig::default());
    let res = client
        .get_product_info_by_symbol(Symbol::new("ETH"))
        .unwrap();
    dbg!(&res);
}
