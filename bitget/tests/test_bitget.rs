use bitget::BgSwapAsyncRest;
use ex_core::{AsyncRest, ExConfig,Symbol};

#[tokio::test]
async fn test_get_market() {
    let client = BgSwapAsyncRest::new(ExConfig::default());
    let markets = client.get_markets().await.unwrap();
    let res = markets.iter().find(|m| m.symbol == Symbol::new("SIREN"));
    println!("res: {:?}", res);
    assert!(!markets.is_empty());
    println!("got {} markets, e.g. {:?}", markets.len(), markets.first().map(|m| &m.symbol));
}