use aevo::common::load_config;
use aevo::rest::AevoRest;
use aevo::ws::AevoWs;
use ex_core::{AccountBase, Exchange, ExchangeWsBase, Order, OrderBase, Side, Symbol};
use rust_decimal::{prelude::FromPrimitive, Decimal};

fn main() {
    const AEVO_CFG: &str = "aevo/aevo.toml";
    const EXCHANGE: Exchange = Exchange::Aevo;

    env_logger::builder()
        .filter_level(log::LevelFilter::Debug)
        .init();

    let config = load_config(AEVO_CFG);

    let rest = AevoRest::new(&config);
    let account = rest.get_account().unwrap();
    log::info!("account: {:?}", account);

    let eth_symbol = Symbol::new("ETH");

    let positions = rest.get_positions().unwrap();
    log::info!("positions: {:?}", positions);

    if !positions.is_empty() {
        return;
    }

    let orders = rest.get_open_orders().unwrap();
    log::info!("orders: {:?}", orders);

    let mut ws = AevoWs::new(&config);

    let mut order_success = false;

    let symbols = vec![eth_symbol];
    ws.subscribe_booktickers(
        symbols.clone(),
        Box::new(move |ticker| {
            if order_success {
                return;
            }
            log::info!("ticker: {:?}\n\n", ticker);

            let order = Order {
                exchange: EXCHANGE,
                symbol: Symbol::new("ETH"),
                price: Some(ticker.bid_price),
                amount: Decimal::from_f64(0.01).unwrap(),
                side: Side::Buy,
                ..Default::default()
            };

            match rest.post_order(order, None) {
                Err(err) => {
                    log::error!("post_order failed: {}\n\n", err);
                }
                Ok(order) => {
                    order_success = true;
                    log::info!("post_order success: {:?}\n\n", order);
                }
            }
        }),
    );
    ws.subscribe_order(
        symbols.clone(),
        Box::new(move |order| {
            log::info!("order: {:?}\n\n", order);
        }),
    );
    ws.subscribe_trades(
        symbols.clone(),
        Box::new(move |trade| {
            log::info!("trade: {:?}\n\n", trade);
        }),
    );
    ws.subscribe_position(
        symbols.clone(),
        Box::new(move |position| {
            log::info!("position: {:?}\n\n", position);
        }),
    );

    ws.run(Box::new(move |exchange| {
        log::info!("{} connected\n", exchange);
    }));
}
