use binance::BinancePmSwapRest;
use ex_core::{
    ExConfig, Exchange, Order, OrderBase, PosSide, PostOrderParams, Side, Symbol, TimeInForce,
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
#[ignore = "reason"]
fn test_post_order() {
    let conf = read_from_file();
    let client = BinancePmSwapRest::new(conf);
    let param = PostOrderParams {
        is_dual_side: true,
        ..Default::default()
    };
    let client_id = Exchange::BinancePm.create_client_id(None);
    let order = Order {
        exchange: Exchange::BinancePm,
        symbol: Symbol::new("WLD"),
        side: Side::Buy,
        price: Decimal::new(15, 1),
        amount: Decimal::new(6, 0),
        reduce_only: false,
        position_side: PosSide::Long,
        typ: ex_core::OrderType::Limit,
        time_in_force: TimeInForce::GTC,
        custom_order_id: Some(client_id),
        ..Default::default()
    };
    let res = client.post_order(order, Some(param)).unwrap();
    dbg!(&res);
}
#[test]
#[ignore = "reason"]
fn get_um_info() {
    let client = BinancePmSwapRest::new(ExConfig::default());
    let info = client.um_exchange_info().unwrap();
    dbg!(&info);
}
#[test]
#[ignore = "reason"]
fn post_cm_order() {
    let conf = read_from_file();
    let client = BinancePmSwapRest::new(conf);
    let param = PostOrderParams {
        is_dual_side: true,
        ..Default::default()
    };
    let client_id = Exchange::BinancePm.create_client_id(None);
    let order = Order {
        exchange: Exchange::BinancePm,
        symbol: Symbol::new("DOGE"),
        side: Side::Buy,
        price: Decimal::new(10, 2),
        amount: Decimal::new(50, 0),
        reduce_only: false,
        position_side: PosSide::Long,
        typ: ex_core::OrderType::Limit,
        time_in_force: TimeInForce::GTC,
        custom_order_id: Some(client_id),
        ..Default::default()
    };
    let order = client.post_order_cm(order, Some(param)).unwrap();
    dbg!(&order);
}
#[test]
#[ignore = "reason"]
fn cancel_order() {
    let conf = read_from_file();
    let client = BinancePmSwapRest::new(conf);
    client
        .cancel_order(Symbol::new("WLD"), "9387853952")
        .unwrap();
}
#[test]
#[ignore = "reason"]
fn cancel_order_cm() {
    let conf = read_from_file();
    let client = BinancePmSwapRest::new(conf);
    client
        .cancel_order_cm(Symbol::new("DOGE"), "12644158754")
        .unwrap();
}
#[test]
#[ignore = "reason"]
fn get_account() {
    let conf = read_from_file();
    let client = BinancePmSwapRest::new(conf);
    let res = client.get_account().unwrap();
    dbg!(&res);
}
