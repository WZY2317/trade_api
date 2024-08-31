use chrono::Timelike;
use exchanges::base::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;

/*
資金費率 (F) = 平均溢价指数 (P) + Clamp (利率 -溢價指數 (P), 0.05%, -0.05%)

然后可以简化一下 直接
資金費率 (F) = 平均溢价指数 (P)

具体计算就是通过订阅websocket `p{symbol}@kline_1m` 来获取交易所推送的溢价指数，将推送过来的溢价指数实时按时间加权既可以得平均溢价指数 平均溢价指数 (P) = (1 * 溢价指数_1 + 2 * 溢价指数_2 + 3 * 溢价指数_3 +···+ n * 溢价指数_n) / (1 + 2 + 3 +···+ n)

然后一期结算完就重置 重新算平均溢价指数
*/
fn main() {
    common::init_logger();
    let symbol = std::env::args()
        .nth(1)
        .map(|x| Symbol::new(&x))
        .unwrap_or_default();
    log::info!("symbol = {symbol}");
    let rest = BinanceSwapRest::new(ExConfig::default());

    let interest: Decimal = dec!(0.0001);
    let funding_rate_cap: Decimal = dec!(0.0005);
    let funding_rate_floor: Decimal = dec!(-0.0005);

    let mut next_fund_at = find_next_fee_time();
    let mut data = Vec::new();
    loop {
        let now = common::time();
        if now >= next_fund_at {
            next_fund_at = find_next_fee_time();
            data.clear();
        }
        let premium_index = rest.get_premium_index_by_symbol(symbol.clone()).unwrap();
        data.push(premium_index);
        let sum: Decimal = data
            .iter()
            .zip(1..=data.len())
            .map(|(p, i)| Decimal::from(i) * p)
            .sum();
        let avg_premium_index = sum / Decimal::from((1..=data.len()).sum::<usize>());
        // 資金費率 (F) = 平均溢價指數 (P) + Clamp (利率 -溢價指數 (P), 0.05%, -0.05%)
        let calc_funding_rate = avg_premium_index
            + (interest - premium_index).clamp(funding_rate_floor, funding_rate_cap);

        let funding_rate = rest
            .get_funding_by_symbol(symbol.clone())
            .unwrap()
            .funding_rate;
        log::info!("avg_premium_index={avg_premium_index} calc_funding_rate={calc_funding_rate} funding_rate={funding_rate}");
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

fn find_next_fee_time() -> u64 {
    let now = chrono::Utc::now();
    let hour = now.hour();
    let next_fee_hour = match hour {
        0..=7 => 8,
        8..=15 => 16,
        _ => 24,
    };

    let next = if next_fee_hour == 24 {
        // 设置时间为第二天的0点
        now.date_naive().and_hms_opt(0, 0, 0).unwrap() + chrono::Duration::try_days(1).unwrap()
    } else {
        // 设置时间为当天的下一个资金费率收费时间
        now.date_naive().and_hms_opt(next_fee_hour, 0, 0).unwrap()
    };
    log::info!("next fund at {next}");
    next.and_utc().timestamp() as u64
}
