use bitget::BgSwapAsyncRest;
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

    let is_dual_side = async_rest.is_dual_side().await.unwrap();

    println!("Is dual side: {}", is_dual_side);
}
