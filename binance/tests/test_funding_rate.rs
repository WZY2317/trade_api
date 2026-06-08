use binance::BnSwapAsyncRest;
use common::error::Error;
use ex_core::Symbol;

#[tokio::test]
async fn test_funding_rate() -> Result<(), Error> {
    let config = ex_core::ExConfig::default();
    let rest = BnSwapAsyncRest::new(config);
    let symbol = Symbol::new("BTC");
    // let res = rest.get_fund_4hour_interval().await?;
    // dbg!(&res);
    // // 不传 start_time/end_time 返回最近200条
    let res:Vec<ex_core::Funding> = rest
        .get_funding_history_by_symbol(symbol.clone(), None, None, None)
        .await?;
    dbg!(&res);
    // assert!(!res.is_empty(), "funding history should not be empty");
    // for fund in &res {
    //     assert_eq!(fund.exchange, ex_core::Exchange::BinanceSwap);
    //     assert!(!fund.funding_rate.is_zero() || true, "funding rate may be zero");
    // }
    // println!("共获取 {} 条资金费率历史", res.len());
    // println!("第一条: {:#?}", res.first());
    // println!("最后一条: {:#?}", res.last());

    // // 传 limit 限制条数
    // let res:Vec<ex_core::Funding> = rest
    //     .get_funding_history_by_symbol(symbol, None, None, Some(5))
    //     .await?;
    // assert_eq!(res.len(), 5);
    // println!("限制5条: {:#?}", res);

    Ok(())
}
