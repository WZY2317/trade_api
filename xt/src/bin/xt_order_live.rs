use ex_core::{
    AsyncRest, ExConfig, Exchange, Order, OrderType, PosSide, Side, Symbol, TimeInForce,
};
use rust_decimal::Decimal;
use xt::XtSwapAsyncRest;

// 你需要硬编码的话，在这里填写即可（不建议提交到 git）。
// 若运行时设置了同名环境变量，则环境变量覆盖这些默认值。
const XT_KEY_DEFAULT: &str = "";
const XT_SECRET_DEFAULT: &str = "";

fn env_or_default(key: &str, default: &str) -> String {
    let v = std::env::var(key).unwrap_or_default();
    if v.is_empty() {
        default.to_string()
    } else {
        v
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let key = env_or_default("XT_KEY", XT_KEY_DEFAULT);
    let secret = env_or_default("XT_SECRET", XT_SECRET_DEFAULT);
    let config = ExConfig {
        key,
        secret,
        ..Default::default()
    };
    let api = XtSwapAsyncRest::new(config);
    let order = Order {
        exchange: Exchange::XtSwap,
        symbol: Symbol::new("ETH"),
        side: Side::Buy,
        price: Some(Decimal::new(2000, 0)),
        amount: Decimal::new(8, 2),
        position_side: PosSide::Long,
        reduce_only: false,
        typ: OrderType::Limit,
        time_in_force: TimeInForce::GTC,
        ..Default::default()
    };
    let order_resp = api.post_order(order, None).await.unwrap();
    println!("order_resp: {:?}", order_resp);
}
