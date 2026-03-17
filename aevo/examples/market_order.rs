use std::thread;

use aevo::common::load_config;
use aevo::{rest::AevoRest, ws::AevoWs};
use ex_core::{Duration, Exchange, ExchangeWsBase, Order, OrderBase, OrderType, Side, Symbol};
use rust_decimal::{prelude::FromPrimitive, Decimal};

const AEVO_CFG: &str = "aevo/aevo.toml";
const EXCHANGE: Exchange = Exchange::Aevo;

fn market_sell_order(rest: &mut AevoRest) {
    let order = Order {
        exchange: EXCHANGE,
        symbol: Symbol::new("ETH"),
        price: Some(Decimal::ZERO),
        amount: Decimal::from_f64(0.01).unwrap(),
        typ: OrderType::Market,
        side: Side::Sell,
        ..Default::default()
    };

    match rest.post_order(order, None) {
        Err(err) => {
            log::error!("post_order failed: {}\n\n", err);
        }
        Ok(order) => {
            log::info!("post_order success: {:?}\n\n", order);
        }
    }
}

fn market_buy_order(rest: &mut AevoRest) {
    let order = Order {
        exchange: EXCHANGE,
        symbol: Symbol::new("ETH"),
        amount: Decimal::from_f64(0.01).unwrap(),
        typ: OrderType::Market,
        side: Side::Buy,
        ..Default::default()
    };

    match rest.post_order(order, None) {
        Err(err) => {
            log::error!("post_order failed: {}\n\n", err);
        }
        Ok(order) => {
            log::info!("post_order success: {:?}\n\n", order);
        }
    }
}

fn main() {
    env_logger::builder()
        .filter_level(log::LevelFilter::Info)
        .init();

    let config = load_config(AEVO_CFG);

    let t = thread::spawn({
        let config = config.clone();
        move || {
            thread::sleep(Duration::from_secs(5));

            let mut rest = AevoRest::new(&config);

            market_buy_order(&mut rest);
            market_sell_order(&mut rest);
        }
    });

    let mut ws = AevoWs::new(&config);
    ws.subscribe_order(
        vec![Symbol::new("ETH")],
        Box::new(move |order| {
            log::info!("order: {:?}\n\n", order);
        }),
    );

    ws.run(Box::new(move |exchange| {
        log::info!("{} connected\n", exchange);
    }));

    t.join().unwrap();
}
