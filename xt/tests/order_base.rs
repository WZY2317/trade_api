use ex_core::{
    ExConfig, Exchange, Order, OrderBase, OrderType, PosSide, Side, Symbol, TimeInForce,
};
use rust_decimal_macros::dec;
// # 1) 安装目标
// rustup target add x86_64-unknown-linux-gnu

// # 2) 交叉编译（不运行，只产物）
// cargo test -p xt --test order_base --no-run --release --target x86_64-unknown-linux-gnu
use xt::XtSwapRest;

fn env_or_empty(key: &str) -> String {
    std::env::var(key).unwrap_or_default()
}

/// 真实下单测试（默认忽略）。
///
/// - 你可以不填 key/secret：此时会自动跳过（避免误触发失败/报错）
/// - 要真的下单：设置环境变量 `XT_KEY` / `XT_SECRET`
///
/// 运行：
/// - `XT_KEY=... XT_SECRET=... cargo test -p xt --test order_base -- --ignored --nocapture`
#[test]
#[ignore]
fn test_xt_post_order_live() {
    let key = env_or_empty("XT_KEY");
    let secret = env_or_empty("XT_SECRET");
    if key.is_empty() || secret.is_empty() {
        eprintln!("skip: set XT_KEY/XT_SECRET to place a real order");
        return;
    }

    let conf = ExConfig {
        key,
        secret,
        ..Default::default()
    };

    // 用同步 REST，避免在这里引入 tokio runtime；真实交易所下单。
    let api = XtSwapRest::new(conf);

    // 注意：XT futures 的 amount 是“张数”(整数)。这里用很小的数量避免风险。
    // 价格仅用于 LIMIT 单；建议用一个离盘口较远的价格，避免立刻成交。
    let order = Order {
        exchange: Exchange::XtSwap,
        symbol: Symbol::new("UNI"),
        side: Side::Buy,
        price: Some(dec!(2.5)),
        amount: dec!(5),
        position_side: PosSide::Long,
        reduce_only: false,
        typ: OrderType::Limit,
        time_in_force: TimeInForce::GTC,
        custom_order_id: Some("test_order".to_string()),
        ..Default::default()
    };

    let placed = api.post_order(order, None).expect("xt post_order failed");

    println!(
        "placed order_id={} custom_id={:?}",
        placed.order_id, placed.custom_order_id
    );

    // 下单后立刻撤单，避免挂单遗留
    api.cancel_order(placed.symbol.clone(), placed.order_id.as_str())
        .expect("xt cancel_order failed");
}
