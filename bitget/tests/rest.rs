use bitget::BgSwapAsyncRest;
use common::Error;
use ex_core::{AsyncRest, ExConfig, Exchange, Order, OrderType, Side, Symbol};
use rust_decimal::{prelude::FromPrimitive, Decimal};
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

async fn post_order(client: &BgSwapAsyncRest) -> Result<Order, Error> {
    let result = client
        .post_order(
            Order {
                exchange: Exchange::CoinexSwap,
                symbol: Symbol::new("BTC"),
                side: Side::Buy,
                price: Some(Decimal::from(10)),
                amount: Decimal::from_f32(1.0).unwrap(),
                typ: OrderType::Limit,
                ..Default::default()
            },
            None,
        )
        .await;
    println!("post_order: {:?}", result);
    assert!(result.is_ok());

    Ok(result.unwrap())
}

#[tokio::test]
#[ignore]
async fn test_get_order_and_cancel_all_orders() -> Result<(), Error> {
    let config = read_from_file();
    let client = BgSwapAsyncRest::new(config);

    let account = client.get_account().await?;
    println!("account: {:?}", account);

    let order = post_order(&client).await?;
    println!("post_order: {:?}", order);

    let order = client.get_order(order.symbol, &order.order_id).await?;
    println!("get_order: {:?}", order);

    let orders = client.get_open_orders().await?;
    assert!(!orders.is_empty());

    client.cancel_all_orders(order.symbol.clone()).await?;
    println!("cancel_all_orders");

    let orders = client.get_open_orders().await?;
    assert!(orders.is_empty());

    Ok(())
}
