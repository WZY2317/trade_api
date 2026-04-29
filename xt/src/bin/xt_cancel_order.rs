use ex_core::{ExConfig, OrderBase, Symbol};

use xt::XtSwapRest;

// 你需要硬编码的话，在这里填写即可（不建议提交到 git）。
// 若运行时设置了同名环境变量，则环境变量覆盖这些默认值。
const XT_KEY_DEFAULT: &str = "";
const XT_SECRET_DEFAULT: &str = "";
const XT_CANCEL_SYMBOL: &str = "ETH";
const XT_CANCEL_ORDER_ID: &str = "584810334899545985";

fn env_or_default(key: &str, default: &str) -> String {
    let v = std::env::var(key).unwrap_or_default();
    if v.is_empty() {
        default.to_string()
    } else {
        v
    }
}

fn main() {
    let key = env_or_default("XT_KEY", XT_KEY_DEFAULT);
    let secret = env_or_default("XT_SECRET", XT_SECRET_DEFAULT);
    if key.is_empty() || secret.is_empty() {
        eprintln!("missing XT_KEY / XT_SECRET (fill defaults or set env)");
        std::process::exit(2);
    }

    let conf = ExConfig {
        key,
        secret,
        ..Default::default()
    };
    let api = XtSwapRest::new(conf);

    let symbol = env_or_default("XT_CANCEL_SYMBOL", XT_CANCEL_SYMBOL);
    let order_id = env_or_default("XT_CANCEL_ORDER_ID", XT_CANCEL_ORDER_ID);

    if order_id.is_empty() {
        eprintln!(
            "skip cancel: XT_CANCEL_ORDER_ID is empty (optional). set XT_CANCEL_ORDER_ID to execute cancel"
        );
        return;
    }

    match api.cancel_order(Symbol::new(&symbol), order_id.as_str()) {
        Ok(_) => println!("cancel success: symbol={symbol} order_id={order_id}"),
        Err(e) => {
            eprintln!("cancel failed: {e}");
            std::process::exit(1);
        }
    }
}
