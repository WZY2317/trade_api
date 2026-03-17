use ex_core::MarketBase;

fn main() {
    common::init_logger();
    let rest = aevo::rest::AevoRest::default();

    let market = rest.get_market_by_symbol("PEPE".into()).unwrap();

    println!("{market:#?}");
}
