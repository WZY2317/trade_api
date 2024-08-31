use bitget::{
    swap_model::{GetPlanOrderRequest, PlanType},
    BgSwapAsyncRest,
};
use ex_core::{AsyncRest, ExConfig};

#[tokio::main]
async fn main() {
    common::init_logger();
    let args = std::env::args().collect::<Vec<String>>();
    let key = args.get(1).expect("Please provide a key").clone();
    let secret = args.get(2).expect("Please provide a secret").clone();
    let password = args.get(3).expect("Please provide a password").clone();

    let async_rest = BgSwapAsyncRest::new(ExConfig {
        key,
        secret,
        passphrase: password,
        ..Default::default()
    });

    let uid = async_rest.get_user_id().await.unwrap();
    println!("uid: {}", uid);

    loop {
        let result = async_rest
            .get_pending_plan_orders(GetPlanOrderRequest {
                // symbol: Some(BgSymbol::new(Symbol::new("XLM"), false)),
                plan_type: PlanType::ProfitLoss,
                // product_type: bitget::swap_model::ProductType::UsdtFutures,
                // start_time_ms: Some(time_ms() - 86400 * 1000),
                // end_time_ms: Some(time_ms()),
                ..Default::default()
            })
            .await
            .unwrap();

        println!("{:#?}", result);
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}
