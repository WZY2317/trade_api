use common::error::ErrReason;
use ex_core::{AsyncRest, ExConfig, Exchange, MarketBase, Order, PostOrderParams};
use rust_decimal::{prelude::FromPrimitive, Decimal};

#[tokio::main]
async fn main() {
    let args = std::env::args().collect::<Vec<String>>();

    if args.len() != 2 {
        eprintln!("Usage: {} <cookie>", args[0]);
        std::process::exit(1);
    }

    let cookie = &args[1];

    let ex_config = ExConfig {
        cookie: Some(cookie.to_string()),
        ..Default::default()
    };

    let rest = bitget::BgSwapAsyncRest::new(ex_config);

    match rest.get_user_id().await {
        Ok(uid) => {
            println!("User ID: {}", uid);
        }
        Err(e) => {
            eprintln!("{:?}", e);
            eprintln!("{:?}", e.reason == ErrReason::CookieExpired);
            return;
        }
    };

    let booktickers = bitget::BitgetSwapRest::new(Default::default())
        .get_book_ticker_by_symbol("BTC".into())
        .unwrap();

    let price = booktickers.ask_price - Decimal::from_i32(2000).unwrap();

    let order = Order {
        exchange: Exchange::BitgetSwap,
        symbol: "BTC".into(),
        price: Some(price),
        amount: Decimal::new(1, 3),
        position_side: ex_core::PosSide::Long,
        typ: ex_core::OrderType::Limit,
        side: ex_core::Side::Buy,
        time_in_force: ex_core::TimeInForce::IOC,
        ..Default::default()
    };

    match rest
        .post_order(
            order,
            Some(PostOrderParams {
                is_dual_side: true,
                ..Default::default()
            }),
        )
        .await
    {
        Ok(order) => {
            println!("{:?}", order);
        }
        Err(e) => {
            eprintln!("{:?}", e);
            eprintln!("{:?}", e.reason == ErrReason::CookieExpired);
        }
    }
}
