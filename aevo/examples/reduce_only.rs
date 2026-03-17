use aevo::common::load_config;
use aevo::rest::AevoRest;
use aevo::ws::AevoWs;
use ex_core::{
    AccountBase, BookTicker, Exchange, ExchangeWsBase, Order, OrderBase, PosSide, Position, Side,
    Symbol,
};
use rust_decimal::{prelude::FromPrimitive, Decimal};

const AEVO_CFG: &str = "aevo/aevo.toml";
const EXCHANGE: Exchange = Exchange::Aevo;

fn reduce_only_order(rest: &mut AevoRest, position: Position, ticker: BookTicker) {
    let (price, side) = match position.position_side {
        PosSide::Long => (ticker.ask_price, Side::Sell),
        PosSide::Short => (ticker.bid_price, Side::Buy),
    };
    let order = Order {
        exchange: EXCHANGE,
        symbol: Symbol::new("ETH"),
        price: Some(price),
        amount: Decimal::from_f64(0.01).unwrap(),
        side,
        reduce_only: true,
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

    let mut rest = AevoRest::new(&config);
    let orders = rest.get_open_orders().unwrap();
    for order in &orders {
        log::info!("cancel order[{}]", &order.order_id);
        if let Err(err) = rest.cancel_order(order.symbol.clone(), &order.order_id) {
            log::error!("cancel order[{}] failed: {}", &order.order_id, err);
        }
    }

    let mut positions = rest.get_positions().unwrap();
    log::info!("positions: {:?}", positions);

    let mut ws = AevoWs::new(&config);

    let symbols = vec![Symbol::new("ETH")];

    ws.subscribe_booktickers(
        symbols.clone(),
        Box::new(move |ticker| {
            if !positions.is_empty() {
                reduce_only_order(&mut rest, positions.remove(0), ticker);
            }
        }),
    );
    ws.subscribe_order(
        symbols.clone(),
        Box::new(move |order| {
            log::info!("order: {:?}\n\n", order);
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
