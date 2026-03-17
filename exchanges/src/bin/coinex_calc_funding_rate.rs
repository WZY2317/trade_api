use coinex_swap::CeSymbol;
use exchanges::base::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::collections::VecDeque;

fn main() {
    common::init_logger();
    let symbol = std::env::args()
        .nth(1)
        .map(|x| Symbol::new(&x))
        .unwrap_or_default();
    let ce_symbol = CeSymbol::from(symbol.clone());

    let rest = CoinexSwapRest::new(ExConfig::default());
    let markets = rest.market_limit_config().unwrap();
    let conf = &markets[&ce_symbol];

    // https://support.coinex.com/hc/en-us/articles/900000269486-What-s-Futures-Funding-Fee
    // 算出资金费率所需的系数
    let min_maint_margin_ratio = conf.iter().map(|x| x.2).min().unwrap();
    let lower_limit_a = min_maint_margin_ratio * dec!(-0.75);
    let upper_limit_a = min_maint_margin_ratio * dec!(0.75);
    let interest_rate = Decimal::ZERO;
    // added buffer coefficient
    let d = dec!(0.0003);

    // 滑动平均值缓存
    let mut ma = MovingAverageCalculator::new();

    let max_pos_size = conf
        .iter()
        .find(|x| x.2 == min_maint_margin_ratio)
        .unwrap()
        .0;
    let max_impact_amount = max_pos_size * dec!(0.01);
    assert!(!max_impact_amount.is_zero());

    let mut ws = CoinexSwapWs::new(ExConfig::default());
    let ce_symbol_ = ce_symbol.clone();
    ws.full_depth_cb = Some(Box::new(move |s, depth| {
        if s != ce_symbol_ {
            return;
        }
        // log::info!("checksum_verify={}", d.checksum_verify());

        let depth_weighted_bid_price = depth_weighted_price(depth.bids, max_impact_amount);
        let depth_weighted_ask_price = depth_weighted_price(depth.asks, max_impact_amount);
        let premium_index = ((depth_weighted_ask_price + depth_weighted_bid_price) / Decimal::TWO
            - depth.index_price)
            / depth.index_price;
        ma.push(premium_index, depth.time);
        // 平均溢價指數
        let average_premium_index = ma.moving_average();
        assert!(!average_premium_index.is_zero());
        // 資金費率(F) = clamp(平均溢價指數(P+) + clamp(利率(I)-平均溢價指數(P+), ±d), a, b)
        let calc_funding_rate = (average_premium_index
            + (interest_rate - average_premium_index).clamp(-d, d))
        .clamp(lower_limit_a, upper_limit_a);
        log::info!("calc_funding_rate = {calc_funding_rate}");
    }));
    ws.subscribe_funding(
        vec![symbol],
        Box::new(|x| {
            log::info!("{x:?}");
        }),
    );
    ws.subscribe_depth(ce_symbol.clone(), false);
    ws.run(Box::new(|x| {
        log::info!("{x:?} connected");
    }));
}

fn depth_weighted_price(depth: Vec<(Decimal, Decimal)>, max_impact_amount: Decimal) -> Decimal {
    let mut remain_amount = max_impact_amount;
    let mut notional = Decimal::ZERO;
    for (price, amount) in depth {
        if amount >= remain_amount {
            notional += price * remain_amount;
            break;
        }
        notional += price * amount;
        remain_amount -= amount;
    }
    notional / max_impact_amount
}

struct MovingAverageCalculator {
    vals: VecDeque<(Decimal, u64)>,
    sum: Decimal,
}

impl MovingAverageCalculator {
    fn new() -> Self {
        MovingAverageCalculator {
            vals: VecDeque::new(),
            sum: Decimal::ZERO,
        }
    }

    // 添加新的交易数据
    fn push(&mut self, val: Decimal, time_ms: u64) {
        self.vals.push_back((val, time_ms));
        self.sum += val;

        // 移除旧的数据
        if let Some((old_val, oldest_time_ms)) = self.vals.front() {
            if time_ms - oldest_time_ms >= 8 * 3600 * 1000 {
                self.sum -= old_val;
                self.vals.pop_front().unwrap();
            }
        }
    }

    // 计算当前的滑动平均值
    fn moving_average(&self) -> Decimal {
        if self.vals.is_empty() {
            return Decimal::ZERO;
        }
        self.sum / Decimal::from(self.vals.len())
    }
}
