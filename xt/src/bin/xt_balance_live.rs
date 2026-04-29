use ex_core::{ExConfig, OrderBase};

use xt::XtSwapRest;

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

    let acc = match api.get_open_orders() {
        Ok(x) => x,
        Err(e) => {
            eprintln!("get_open_orders failed: {e}");
            std::process::exit(1);
        }
    };
    dbg!(&acc);

    // println!(
    //     "exchange={:?} balance={} available={} frozen={} margin_balance={} max_withdraw={}",
    //     acc.exchange,
    //     acc.balance,
    //     acc.available_balance,
    //     acc.frozen_balance,
    //     acc.margin_balance,
    //     acc.max_withdraw
}
