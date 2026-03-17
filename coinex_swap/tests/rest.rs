use std::path::Path;
use std::str::FromStr;

use rust_decimal::prelude::FromPrimitive;
use rust_decimal::Decimal;

use coinex_swap::{CeSwapAsyncRest, CeSymbol, MarketType};
use common::Error;
use ex_core::{AsyncRest, ExConfig, Exchange, Order, OrderType, QuoteCcy, Side, Symbol};

fn read_from_file() -> ExConfig {
    let path = "./tests/config.toml";
    let path = Path::new(path).canonicalize().unwrap();
    let path = path.to_str().unwrap();
    let config_str = std::fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("{path} {err}, please add config.toml to here"));
    toml::de::from_str::<ExConfig>(&config_str)
        .unwrap_or_else(|err| panic!("{path} parse error {err}"))
}

#[tokio::test]
#[ignore]
async fn test_close_position_by_market() {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);

    let result = client
        .close_position_by_market(Symbol::new("BTC"), Decimal::from_f32(0.0001))
        .await;

    assert!(result.is_ok());
}

#[tokio::test]
#[ignore]
async fn test_get_position_v1() {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);

    let result = client.get_positions_v1().await;

    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());
}

#[tokio::test]
#[ignore]
async fn test_get_position_v2() {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);

    let result = client.get_positions_v2().await;

    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());
}

#[tokio::test]
#[ignore]
async fn test_get_positions() {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);

    let result = client.get_positions().await;

    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());
}

#[tokio::test]
#[ignore]
async fn test_post_order_v2_by_market() {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);

    let result = client
        .post_order(
            Order {
                exchange: Exchange::CoinexSwap,
                symbol: Symbol::new("BTC"),
                side: Side::Buy,
                price: Some(Decimal::from(0)),
                amount: Decimal::from_f32(0.0001).unwrap(),
                typ: OrderType::Market,
                ..Default::default()
            },
            None,
        )
        .await;

    assert!(result.is_ok());
}

#[tokio::test]
#[ignore]
pub async fn test_post_order_v2_by_limit() {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);
    let result = client
        .post_order(
            Order {
                exchange: Exchange::CoinexSwap,
                symbol: Symbol::new("BTC"),
                side: Side::Buy,
                price: Some(Decimal::from(1)),
                amount: Decimal::from_f32(1.0).unwrap(),
                typ: OrderType::Limit,
                ..Default::default()
            },
            None,
        )
        .await;

    assert!(result.is_ok());
}

#[tokio::test]
#[ignore]
async fn test_get_assets_balance() -> Result<(), Error> {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);
    let result = client.get_assets_spot_balance().await;
    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());

    let result = client.get_assets_financial_balance().await;
    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());

    let result = client.get_assets_futures_balance().await;
    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());

    if let Some(result) = result.unwrap() {
        let result = result.first().unwrap();
        assert_eq!(QuoteCcy::USDT, result.ccy);
    }

    Ok(())
}

#[tokio::test]
#[ignore]
async fn test_get_assets_transfer_history() -> Result<(), Error> {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);
    let result = client
        .get_assets_transfer_history(QuoteCcy::USDT, MarketType::Futures)
        .await?;

    let result = result.first().unwrap();
    assert_eq!(QuoteCcy::USDT, result.ccy);
    // assert_eq!(3, result.len());

    Ok(())
}

#[tokio::test]
#[ignore]
async fn test_post_assets_transfer() -> Result<(), Error> {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);
    let result = client
        .post_assets_transfer(
            MarketType::Spot,
            MarketType::Futures,
            QuoteCcy::USDT,
            Decimal::from(1),
        )
        .await;

    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());

    Ok(())
}

#[tokio::test]
#[ignore]
async fn test_get_futures_order_status() -> Result<(), Error> {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);
    let order_id = "136921801759";
    let result = client
        .get_futures_order_status(CeSymbol::from_str("BTCUSDT")?, order_id)
        .await;

    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());
    assert_eq!(order_id, result?.order_id);

    Ok(())
}

#[tokio::test]
#[ignore]
async fn test_cancel_order_v2() -> Result<(), Error> {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);
    let order_id = "136922826437";
    let result = client.cancel_order_v2(Symbol::new("BTC"), order_id).await;

    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());
    assert_eq!(order_id, result?.order_id.to_string());

    Ok(())
}

#[tokio::test]
#[ignore]
async fn test_cancel_order_v1() -> Result<(), Error> {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);
    let order_id = "136923013052";
    let result = client.cancel_order_v1(Symbol::new("BTC"), order_id).await;

    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());
    Ok(())
}

#[tokio::test]
#[ignore]
async fn test_cancel_order() -> Result<(), Error> {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);

    let order_id = "136921801759";
    let result = client.cancel_order(Symbol::new("BTC"), order_id).await;

    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());
    Ok(())
}

#[tokio::test]
#[ignore]
async fn test_get_futures_finished_orders() -> Result<(), Error> {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);
    let result = client.get_futures_finished_orders().await;

    assert!(result.is_ok(), "Error: {:?}", result.unwrap_err());

    Ok(())
}

async fn post_order(client: &CeSwapAsyncRest) -> Result<Order, Error> {
    let result = client
        .post_order(
            Order {
                exchange: Exchange::CoinexSwap,
                symbol: Symbol::new("BTC"),
                side: Side::Buy,
                price: Some(Decimal::from(1)),
                amount: Decimal::from_f32(1.0).unwrap(),
                typ: OrderType::Limit,
                ..Default::default()
            },
            None,
        )
        .await;

    assert!(result.is_ok());

    Ok(result.unwrap())
}

#[tokio::test]
#[ignore]
async fn test_get_order_and_cancel_all_orders() -> Result<(), Error> {
    let config = read_from_file();
    let client = CeSwapAsyncRest::new(config);

    let order = post_order(&client).await?;
    println!("post_order: {:?}", order);

    let order = client.get_order(order.symbol, &order.order_id).await?;
    println!("get_order: {:?}", order);

    client.cancel_all_orders(order.symbol.clone()).await?;
    println!("cancel_all_orders");

    assert!(client
        .get_order(order.symbol, &order.order_id)
        .await
        .is_err());

    Ok(())
}
