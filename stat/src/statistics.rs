use std::collections::HashMap;

use crate::trade_round::{HedgePair, HpExStat};
use chrono::{FixedOffset, TimeZone, Utc};
use ex_core::{Exchange, Order};
use log::error;
use rust_decimal::{prelude::FromPrimitive, Decimal};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub struct Statistics {
    #[serde(default)]
    pub very_start_time_ms: u64,
    pub start_time_ms: u64,

    #[serde(default)]
    pub very_init_balance: Decimal,
    pub init_balance: Decimal,
    pub balance: Decimal,
    #[serde(default)]
    pub calculate_balance: Decimal,
    pub max_balance: Decimal,
    pub max_drawdown: Decimal,
    pub drawdown_btm_rate: Decimal,

    pub total_count: u64,
    pub win_count: u64,
    pub lose_count: u64,
    pub lose_streak: u64,
    pub unbalance_count: u64,
    pub unbalance_turnover: Decimal,
    #[serde(default)]
    pub unbalance_pnl: Decimal,

    pub profit: Decimal,
    pub loss: Decimal,
    pub cum_loss: Decimal,

    pub turnover: Decimal,

    pub long_fund_fee: Decimal,
    pub short_fund_fee: Decimal,

    #[serde(default)]
    pub fund_fees: HashMap<Exchange, Decimal>,

    #[serde(default)]
    pub cum_rebate: Decimal,
    #[serde(default)]
    pub rebate: Decimal,
}

impl Statistics {
    pub fn new(start_time_ms: u64) -> Self {
        Self {
            start_time_ms,
            ..Default::default()
        }
    }

    #[cfg(not)]
    pub fn update_rebate_by_hp_ex_stat(&mut self, stat: &HpExStat, rebate_rate: Decimal) {
        let rebate = stat.fee * rebate_rate;
        self.cum_rebate += rebate;
        self.rebate += rebate;
    }

    pub fn update_by_hp_ex_stat(&mut self, stat: &HpExStat, is_open: bool) {
        self.turnover += stat.turnover;
        if is_open {
            return;
        }

        let pnl = stat.pnl;
        self.total_count += 1;

        #[allow(clippy::comparison_chain)]
        if pnl > Decimal::ZERO {
            self.win_count += 1;
            self.lose_streak = 0;
            self.profit += pnl;
        } else if pnl < Decimal::ZERO {
            self.lose_count += 1;
            self.lose_streak += 1;
            self.loss += pnl;
            self.cum_loss += pnl;
        }

        self.calculate_balance += pnl;

        if self.balance > self.max_balance {
            self.max_balance = self.balance;
        } else if self.balance < self.max_balance - self.max_drawdown {
            self.max_drawdown = self.max_balance - self.balance;
        }
    }

    pub fn update_by_single_order(&mut self, order: &Order) {
        let turnover = order.price * order.filled_amount;
        self.turnover += turnover;

        self.unbalance_count += 1;
        self.unbalance_turnover += turnover;

        if order.is_open() {
            return;
        }

        // 估算开仓手续费
        let est_open_fee = if order.avg_price.is_zero() {
            error!("order {order:?} avg_price is zero");
            Decimal::ZERO
        } else {
            order.fee / order.avg_price * order.entry_price
        };

        let pnl = order.pnl() - order.fee - est_open_fee;

        self.unbalance_pnl += pnl;
    }

    pub fn update_by_hedge_pair(&mut self, hp: &HedgePair) {
        let pair_stat = &hp.hedge_pair_stat;

        let turnover = pair_stat.maker.turnover + pair_stat.taker.turnover;
        self.turnover += turnover;

        if hp.is_open {
            return;
        }

        self.total_count += 1;

        if pair_stat.maker.amount == Decimal::ZERO || pair_stat.taker.amount == Decimal::ZERO {
            self.unbalance_count += 1;
            self.unbalance_turnover += turnover;
        }

        let pnl = pair_stat.pnl;

        #[allow(clippy::comparison_chain)]
        if pnl > Decimal::ZERO {
            self.win_count += 1;
            self.lose_streak = 0;
            self.profit += pnl;
        } else if pnl < Decimal::ZERO {
            self.lose_count += 1;
            self.lose_streak += 1;
            self.loss += pnl;
            self.cum_loss += pnl;
        }

        self.calculate_balance += pnl;

        if self.balance > self.max_balance {
            self.max_balance = self.balance;
        } else if self.balance < self.max_balance - self.max_drawdown {
            self.max_drawdown = self.max_balance - self.balance;
        }
    }

    pub fn win_rate(&self) -> String {
        format!(
            "{:.2}%",
            Decimal::from_u64(self.win_count)
                .unwrap()
                .checked_div(Decimal::from_u64(self.total_count).unwrap())
                .unwrap_or_default()
                * Decimal::ONE_HUNDRED
        )
    }

    pub fn print_lines(&self, print_header: bool) -> Vec<String> {
        let stat = self;
        let mut lines = Vec::new();

        if print_header {
            lines.push(format!(
                "- 起始时间 {} | 起始余额 {:.2}",
                fmt_time(stat.very_start_time_ms),
                stat.very_init_balance
            ));
            lines.push(format!(
                "- 巅峰余额 {:.2} | 当前余额 {:.2} | 收益 {:.2}% | 回撤 {:.2} %",
                stat.max_balance,
                stat.balance,
                (stat.balance - stat.very_init_balance)
                    .checked_div(stat.very_init_balance)
                    .unwrap_or_default()
                    * Decimal::ONE_HUNDRED,
                stat.max_drawdown
                    .checked_div(stat.max_balance)
                    .unwrap_or_default()
                    * Decimal::ONE_HUNDRED
            ));

            let drawdown_rate = rust_decimal_macros::dec!(-0.3);
            lines.push(format!(
                "- 回撤强停 {:.2} ({:.2}%)",
                stat.max_balance * (Decimal::ONE + drawdown_rate),
                drawdown_rate * Decimal::ONE_HUNDRED,
            ));
        }

        lines.push(format!(
            "- 总 {} | 成功 {} | 失败 {} | 连续 {}",
            stat.total_count, stat.win_count, stat.lose_count, stat.lose_streak
        ));

        lines.push(format!("- 日均 | 胜率 {}", stat.win_rate()));

        lines.push(format!(
            "- 单腿 {} | 单腿成交量 {:.2} | 单腿盈亏(手续费后) {:.2} ({}%)",
            stat.unbalance_count,
            stat.unbalance_turnover,
            stat.unbalance_pnl,
            (stat
                .unbalance_pnl
                .checked_div(stat.very_init_balance)
                .unwrap_or_default()
                * Decimal::ONE_HUNDRED)
                .trunc_with_scale(4)
                .normalize()
        ));

        lines.push(format!(
            "- 总收益 {:.2} ({}%) | 盈利 {:.2} | 亏损 {:.2} | 交易量 {:.2}",
            stat.profit + stat.loss,
            ((stat.profit + stat.loss)
                .checked_div(stat.very_init_balance)
                .unwrap_or_default()
                * Decimal::ONE_HUNDRED)
                .trunc_with_scale(4)
                .normalize(),
            stat.profit,
            stat.loss,
            stat.turnover
        ));

        if stat.rebate > Decimal::ZERO || stat.cum_rebate > Decimal::ZERO {
            lines.push(format!(
                "- 当日返佣 {:.2} | 累计返佣 {:.2}",
                stat.rebate, stat.cum_rebate
            ));
        }

        if !stat.fund_fees.is_empty() {
            lines.push(format!("- 新资费计算: {}", {
                stat.fund_fees
                    .iter()
                    .map(|(ex, fee)| format!("{ex:?} {fee:.2}"))
                    .chain(std::iter::once(format!(
                        "总费 {:.2}",
                        stat.fund_fees.values().sum::<Decimal>()
                    )))
                    .collect::<Vec<_>>()
                    .join(" | ")
            }));
        }

        lines
    }

    pub fn round(&mut self) {
        let v = self;
        v.short_fund_fee = v.short_fund_fee.trunc_with_scale(2);
        v.long_fund_fee = v.long_fund_fee.trunc_with_scale(2);
        v.turnover = v.turnover.trunc_with_scale(2);
        v.profit = v.profit.trunc_with_scale(2);
        v.loss = v.loss.trunc_with_scale(2);
        v.balance = v.balance.trunc_with_scale(2);
        v.max_balance = v.max_balance.trunc_with_scale(2);
        v.init_balance = v.init_balance.trunc_with_scale(2);
        v.rebate = v.rebate.trunc_with_scale(2);
        v.cum_rebate = v.cum_rebate.trunc_with_scale(2);
    }
}

impl std::ops::Add for Statistics {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self {
            balance: rhs.balance,
            calculate_balance: rhs.calculate_balance,
            max_balance: rhs.max_balance,
            max_drawdown: rhs.max_drawdown,
            total_count: self.total_count + rhs.total_count,
            win_count: self.win_count + rhs.win_count,
            lose_count: self.lose_count + rhs.lose_count,
            lose_streak: self.lose_streak.max(rhs.lose_streak),
            unbalance_count: self.unbalance_count.max(rhs.unbalance_count),
            unbalance_turnover: self.unbalance_turnover.max(rhs.unbalance_turnover),
            unbalance_pnl: self.unbalance_pnl + rhs.unbalance_pnl,
            profit: self.profit + rhs.profit,
            loss: self.loss + rhs.loss,
            cum_loss: self.cum_loss.max(rhs.cum_loss),
            turnover: self.turnover + rhs.turnover,
            long_fund_fee: self.long_fund_fee + rhs.long_fund_fee,
            short_fund_fee: self.short_fund_fee + rhs.short_fund_fee,
            ..self
        }
    }
}

impl std::iter::Sum for Statistics {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Statistics::default(), std::ops::Add::add)
    }
}

impl From<&Statistics> for Vec<String> {
    fn from(stat: &Statistics) -> Self {
        stat.print_lines(true)
    }
}

#[cfg(not)]
impl From<(Exchange, &UserId, &Statistics)> for crate::dingtalk::Markdown {
    fn from((ex, user_id, stat): (Exchange, &UserId, &Statistics)) -> Self {
        let mut lines: Vec<String> = stat.into();
        lines.push("### 风控统计".to_string());
        lines.push(format!(
            "- 盘口{} | 账号{} | 起始时间{}",
            ex,
            user_id,
            fmt_time(stat.start_time_ms)
        ));
        // lines.push(format!(
        //     "- 计费币USDT | 手续费率 {}% | 开仓价差 {:.2}%",
        //     (stat.fee_rate * Decimal::ONE_HUNDRED).trunc_with_scale(6).normalize(), stat.open_spread
        // ));
        Self {
            title: "风控统计".to_string(),
            text: lines.join("\n"),
        }
    }
}

pub fn fmt_time(time_ms: u64) -> String {
    let timezone = FixedOffset::east_opt(8 * 3600).unwrap();
    Utc.timestamp_millis_opt(time_ms as i64)
        .unwrap()
        .with_timezone(&timezone)
        .format("%y-%m-%d %H:%M:%S")
        .to_string()
}
