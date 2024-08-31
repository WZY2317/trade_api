use std::collections::BTreeMap;

use chrono::{FixedOffset, TimeZone, Utc};
use ex_core::{
    BookTicker, Execution, ExecutionType, Order, OrderState, PosSide, PositionSide, Side,
};
use log::info;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[inline]
pub fn calculate_spread(high: Decimal, low: Decimal) -> Decimal {
    if high.is_zero() || low.is_zero() {
        return Decimal::ZERO;
    }
    (high - low)
        .checked_div((high + low) / Decimal::TWO)
        .unwrap()
}

#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct TradeRoundTrip {
    pub pairs: BTreeMap<String, HedgePair>,
    pub round_stat: TradeRoundStat,
}

serde_with::with_prefix!(prefix_maker "maker_");
serde_with::with_prefix!(prefix_taker "taker_");

#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct HedgePair {
    pub nth_round: u32,
    pub is_open: bool,
    pub is_taker: (bool, bool),
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub open_time_ms: u64,
    pub maker_order_id: String,

    pub maker_order: Order,
    /// time at receive ExecutionType::New
    pub maker_order_ack_time_ms: u64,
    pub maker_executions: Vec<Execution>,
    pub maker_execution_latencies_ms: Vec<u64>,

    /// book tickers (maker, taker) at posting maker order
    pub book_tickers: (BookTicker, BookTicker),
    pub taker_orders: Vec<Order>,
    pub taker_executions: Vec<Execution>,

    pub taker_init_price: Decimal,
    pub taker_price_at_maker_exec: Decimal,

    pub hedge_pair_stat: HedgePairStat,

    /// maker commission rate
    pub mcr: Decimal,
    pub real_mcr: Decimal,

    /// taker commission rate
    pub tcr: Decimal,
    pub real_tcr: Decimal,

    #[serde(default)]
    pub funding_rates: (Decimal, Decimal),
    #[serde(default)]
    pub funding_pnl: Decimal,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct HedgePairStat {
    pub is_open: bool,

    #[serde(flatten, with = "prefix_maker")]
    pub maker: HpExStat,
    #[serde(flatten, with = "prefix_taker")]
    pub taker: HpExStat,

    pub taker_slippage: Decimal,
    pub taker_slippage_bp: Decimal,

    pub taker_slip_at_maker_exec: Decimal,
    pub taker_slip_at_maker_exec_bp: Decimal,

    pub taker_slip_from_maker_exec: Decimal,
    pub taker_slip_from_maker_exec_bp: Decimal,

    pub init_spread: Decimal,
    pub actual_spread: Decimal,
    pub config_spread: Decimal,

    /// 平仓对冲时的开仓条件价差
    pub config_spread2: Option<Decimal>,

    pub pnl: Decimal,
    pub pnl_bp: Decimal,

    pub real_pnl: Decimal,
    pub real_pnl_bp: Decimal,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct HpExStat {
    pub entry_price: Decimal,
    pub position_amount: Decimal,
    pub total_balance: Decimal,
    pub total_available: Decimal,
    pub original_amount: Decimal,
    pub amount: Decimal,
    pub turnover: Decimal,
    pub profit: Decimal,
    pub price: Decimal,
    pub side: Side,
    pub position_change: Decimal,
    pub fee: Decimal,
    pub real_fee: Decimal,
    pub open_fee: Decimal,
    pub open_real_fee: Decimal,
    pub open_turnover: Decimal,
    pub pnl: Decimal,
    pub real_pnl: Decimal,
}

impl HedgePairStat {
    pub fn new(is_open: bool) -> Self {
        Self {
            is_open,
            ..Default::default()
        }
    }
}

const TEN_THOUSAND: Decimal = rust_decimal_macros::dec!(10000);

impl HedgePair {
    /// 对冲完成，maker 和 taker 的成交量都等于 maker 的下单量
    pub fn completed(&self) -> bool {
        let maker_state = &self.maker_order.state;
        let taker_filled_amount = self.hedge_pair_stat.taker.amount;
        (maker_state == &OrderState::Filled
            || maker_state == &OrderState::Cancelled
            || maker_state == &OrderState::Expired)
            && taker_filled_amount == self.hedge_pair_stat.taker.original_amount
    }

    #[cfg(not)]
    pub fn add_taker_ori_amount(&mut self, amount: Decimal) -> &mut Self {
        self.hedge_pair_stat.taker.original_amount += amount;
        self
    }

    pub fn add_maker_ori_amount(&mut self, amount: Decimal) -> &mut Self {
        self.hedge_pair_stat.maker.original_amount += amount;
        self
    }

    pub fn update_maker_exec(&mut self, exec: &Execution, side: Side) {
        if exec.execution_type == ExecutionType::New {
            self.maker_order_ack_time_ms = exec.time_ms;
            return;
        }

        self.maker_execution_latencies_ms
            .push(exec.time_ms - self.maker_order_ack_time_ms);
        let stat = &mut self.hedge_pair_stat;
        stat.maker.side = side;
        stat.maker.amount += exec.last_amount.abs();

        let fee_rate = self.mcr;
        let real_fee_rate = self.real_mcr;

        let unsigned_turnover = exec.last_amount.abs() * exec.last_price;
        stat.maker.turnover += unsigned_turnover;
        stat.maker.fee += unsigned_turnover * fee_rate;
        stat.maker.real_fee += unsigned_turnover * real_fee_rate;

        if stat.maker.amount > Decimal::ZERO {
            stat.maker.price = stat.maker.turnover / stat.maker.amount;
        }

        if !stat.is_open {
            stat.maker.open_turnover = stat.maker.entry_price * stat.maker.amount;

            stat.maker.open_fee = stat.maker.open_turnover * fee_rate;
            stat.maker.open_real_fee = stat.maker.open_turnover * real_fee_rate;

            stat.maker.profit = if side == Side::Buy {
                (stat.maker.entry_price - stat.maker.price) * stat.maker.amount
            } else {
                (stat.maker.price - stat.maker.entry_price) * stat.maker.amount
            };

            stat.maker.pnl =
                (stat.maker.profit - stat.maker.fee - stat.maker.open_fee).trunc_with_scale(6);
            stat.maker.real_pnl =
                (stat.maker.profit - stat.maker.real_fee - stat.maker.open_real_fee)
                    .trunc_with_scale(6);

            let total_turnover = stat.maker.turnover
                + stat.taker.turnover
                + stat.maker.open_turnover
                + stat.taker.open_turnover;

            stat.pnl = (stat.maker.pnl + stat.taker.pnl).trunc_with_scale(6);
            stat.pnl_bp = (stat.pnl * TEN_THOUSAND)
                .checked_div(stat.maker.turnover)
                .unwrap_or_default();

            stat.real_pnl = stat.maker.real_pnl + stat.taker.real_pnl;
            stat.real_pnl_bp = stat.real_pnl * TEN_THOUSAND / total_turnover;
        }
        stat.maker.position_change += signed_position(exec.last_amount, stat.maker.side);

        stat.actual_spread = calculate_spread(stat.maker.price, stat.taker.price);
    }

    pub fn update_taker_exec(&mut self, exec: &Execution, side: Side) {
        let stat = &mut self.hedge_pair_stat;
        stat.taker.side = side;
        stat.taker.amount += exec.last_amount.abs();

        let fee_rate = self.tcr;
        let real_fee_rate = self.real_tcr;

        let unsigned_turnover = exec.last_amount.abs() * exec.last_price;
        stat.taker.turnover += unsigned_turnover;
        stat.taker.fee += unsigned_turnover * fee_rate;
        stat.taker.real_fee += unsigned_turnover * real_fee_rate;

        if stat.taker.amount > Decimal::ZERO {
            stat.taker.price = stat.taker.turnover / stat.taker.amount;
        }

        if !stat.is_open {
            stat.taker.open_turnover = stat.taker.entry_price * stat.taker.amount;
            stat.taker.open_fee = stat.taker.open_turnover * fee_rate;
            stat.taker.open_real_fee = stat.taker.open_turnover * real_fee_rate;

            stat.taker.profit = if side == Side::Buy {
                (stat.taker.entry_price - stat.taker.price) * stat.taker.amount
            } else {
                (stat.taker.price - stat.taker.entry_price) * stat.taker.amount
            };

            stat.taker.pnl =
                (stat.taker.profit - stat.taker.fee - stat.taker.open_fee).trunc_with_scale(6);
            stat.taker.real_pnl =
                (stat.taker.profit - stat.taker.real_fee - stat.taker.open_real_fee)
                    .trunc_with_scale(6);

            let total_turnover = stat.maker.turnover
                + stat.taker.turnover
                + stat.maker.open_turnover
                + stat.taker.open_turnover;
            stat.pnl = (stat.maker.pnl + stat.taker.pnl).trunc_with_scale(6);
            stat.pnl_bp = (stat.pnl * TEN_THOUSAND)
                .checked_div(stat.maker.turnover)
                .unwrap_or_default();

            stat.real_pnl = stat.maker.real_pnl + stat.taker.real_pnl;
            stat.real_pnl_bp = stat.real_pnl * TEN_THOUSAND / total_turnover;
        }

        stat.taker.position_change += signed_position(exec.last_amount, stat.taker.side);
        stat.taker_slippage = if -self.maker_order.side == Side::Buy {
            // 如果taker是buy，那么成交价比初始价格低就是有利的
            self.taker_init_price - stat.taker.price
        } else {
            // 如果taker是sell，那么成交价比初始价格高就是有利的
            stat.taker.price - self.taker_init_price
        };

        stat.actual_spread = calculate_spread(stat.maker.price, stat.taker.price);

        stat.taker_slip_at_maker_exec = self.taker_price_at_maker_exec - self.taker_init_price;
        stat.taker_slip_from_maker_exec = stat.taker.price - self.taker_price_at_maker_exec;

        if self.taker_init_price > Decimal::ZERO {
            stat.taker_slippage_bp = stat.taker_slippage / self.taker_init_price * TEN_THOUSAND;
            stat.taker_slip_at_maker_exec_bp =
                stat.taker_slip_at_maker_exec / self.taker_init_price * TEN_THOUSAND;
        }

        if self.taker_price_at_maker_exec > Decimal::ZERO {
            stat.taker_slip_from_maker_exec_bp =
                stat.taker_slip_from_maker_exec / self.taker_price_at_maker_exec * TEN_THOUSAND;
        }
    }

    pub fn new(is_open: bool, maker_order_id: String) -> Self {
        Self {
            is_open,
            maker_order_id,
            hedge_pair_stat: HedgePairStat::new(is_open),
            ..Default::default()
        }
    }

    pub fn set_is_taker(&mut self, major_is_taker: bool, second_is_taker: bool) -> &mut Self {
        self.is_taker = (major_is_taker, second_is_taker);
        self
    }

    pub fn set_commission_rates(
        &mut self,
        mcr: Decimal,
        tcr: Decimal,
        real_mcr: Decimal,
        real_tcr: Decimal,
    ) {
        self.mcr = mcr;
        self.tcr = tcr;
        self.real_mcr = real_mcr;
        self.real_tcr = real_tcr;
    }

    pub fn set_entry_prices(&mut self, maker_price: Decimal, taker_price: Decimal) -> &mut Self {
        self.hedge_pair_stat.maker.entry_price = maker_price;
        self.hedge_pair_stat.taker.entry_price = taker_price;
        self
    }

    pub fn set_position_amounts(
        &mut self,
        maker_amount: Decimal,
        taker_amount: Decimal,
    ) -> &mut Self {
        self.hedge_pair_stat.maker.position_amount = maker_amount;
        self.hedge_pair_stat.taker.position_amount = taker_amount;
        self
    }

    pub fn set_is_open(&mut self, is_open: bool) -> &mut Self {
        self.is_open = is_open;
        self.hedge_pair_stat.is_open = is_open;
        self
    }

    pub fn set_taker_init_price(&mut self, price: Decimal) -> &mut Self {
        self.taker_init_price = price;
        self
    }

    pub fn set_book_ticker(&mut self, book_tickers: (&BookTicker, &BookTicker)) -> &mut Self {
        self.book_tickers = (book_tickers.0.clone(), book_tickers.1.clone());
        self
    }

    #[cfg(not)]
    pub fn set_taker_price_at_maker_executed(&mut self, price: Decimal) -> &mut Self {
        self.taker_price_at_maker_exec = price;
        self
    }

    pub fn add_taker_order(&mut self, order: Order) -> &mut Self {
        self.taker_orders.push(order);
        self
    }

    pub fn update_maker_order(&mut self, order: Order) -> &mut Self {
        self.maker_order = order;
        self
    }
    pub fn set_maker_order_ref(&mut self, order: &Order) -> &mut Self {
        self.maker_order = order.clone();
        self
    }

    pub fn log_complete(&self) {
        let scale = self.book_tickers.1.ask_price.scale();

        let posi_spread = if !self.is_open {
            calculate_spread(
                self.hedge_pair_stat.maker.entry_price,
                self.hedge_pair_stat.taker.entry_price,
            ) * Decimal::ONE_HUNDRED
        } else {
            Decimal::ZERO
        };

        let maker_pos_side = self.maker_order.position_side;
        let maker_fr = (self.funding_rates.0 * Decimal::ONE_HUNDRED)
            .trunc_with_scale(4)
            .normalize();
        let taker_fr = (self.funding_rates.1 * Decimal::ONE_HUNDRED)
            .trunc_with_scale(4)
            .normalize();
        let fr_pnl = (maker_fr - taker_fr)
            * if maker_pos_side == PositionSide::Long {
                Decimal::NEGATIVE_ONE
            } else {
                Decimal::ONE
            };
        let symbol = &self.maker_order.symbol;
        let open_str = self.maker_order.is_open_str();
        let reason = self.reason.as_deref().unwrap_or("");

        let maker_exchange = self.maker_order.exchange;
        let maker_price = self
            .hedge_pair_stat
            .maker
            .price
            .trunc_with_scale(scale)
            .normalize();
        let maker_amount = self.hedge_pair_stat.maker.amount;
        let maker_turnover = self.hedge_pair_stat.maker.turnover.trunc_with_scale(2);
        let maker_stat_str =
            format!("{maker_exchange:?}成交 ${maker_price} * {maker_amount} = ${maker_turnover}",);

        let taker_price = self
            .hedge_pair_stat
            .taker
            .price
            .trunc_with_scale(scale)
            .normalize();
        let taker_amount = self.hedge_pair_stat.taker.amount;
        let taker_turnover = self.hedge_pair_stat.taker.turnover.trunc_with_scale(2);
        let taker_stat_str = if !taker_turnover.is_zero() {
            let taker_exchange = self
                .taker_executions
                .first()
                .map(|e| e.exchange)
                .unwrap_or_default();
            format!("{taker_exchange:?}成交 ${taker_price} * {taker_amount} = ${taker_turnover}",)
        } else {
            "".to_string()
        };

        let actual_spread_percent = (self.hedge_pair_stat.actual_spread * Decimal::ONE_HUNDRED)
            .trunc_with_scale(4)
            .normalize();

        let position_spread_str = if self.is_open {
            "".to_string()
        } else {
            format!("(仓位价差{posi_spread:.2}%)")
        };

        let slip_abs = self
            .hedge_pair_stat
            .taker_slippage
            .trunc_with_scale(scale)
            .normalize();
        let slip_percent = self.hedge_pair_stat.taker_slippage_bp / Decimal::ONE_HUNDRED;

        let maker_order_id = self
            .maker_order
            .custom_order_id
            .as_ref()
            .unwrap_or(&self.maker_order.order_id);
        let pnl_stat_str = if self.is_open {
            "".to_string()
        } else {
            format!(
                ", 利润: {}, 利润率：{:.2}%",
                self.hedge_pair_stat.pnl.trunc_with_scale(4).normalize(),
                self.hedge_pair_stat.pnl_bp / Decimal::ONE_HUNDRED,
            )
        };

        info!(
            "{symbol:?} {open_str}{maker_pos_side:?} 对冲完成, 原因: {reason}, 资金费率 ({maker_fr}%, {taker_fr}%, pnl{fr_pnl}%) \
            实际价差: {actual_spread_percent}% {position_spread_str} 滑点: ${slip_abs} ({slip_percent:.2}%), \
            {maker_stat_str} {taker_stat_str} 原始挂单id = {maker_order_id:?}{pnl_stat_str}",
        );
    }

    pub fn pretty_lines_open(&self) -> Vec<String> {
        assert!(self.is_open);
        let mut lines = vec![];

        lines.push(format!(
            "开{real_pos_side:?}  {symbol}",
            real_pos_side = self.maker_order.real_pos_side(),
            symbol = self.maker_order.symbol
        ));
        lines.push(format!(
            "开仓时间{}",
            fmt_time(self.maker_order.timestamp_ms())
        ));

        if let Some(reason) = &self.reason {
            lines.push(format!("开仓原因: {reason}"));
        }

        let factor = if self.maker_order.real_pos_side() == PosSide::Short {
            Decimal::ONE
        } else {
            Decimal::NEGATIVE_ONE
        };

        let config_spread = self.hedge_pair_stat.config_spread * Decimal::ONE_HUNDRED;
        let init_spread = self.hedge_pair_stat.init_spread * Decimal::ONE_HUNDRED * factor;
        let actual_spread = self.hedge_pair_stat.actual_spread * Decimal::ONE_HUNDRED * factor;
        lines.push("\n开仓价差".to_string());
        lines.push(format!(
            "- 开仓条件：{}%，当前价差: {:.4}%, 成交价差: {:.4}%",
            config_spread.trunc_with_scale(4).normalize(),
            init_spread,
            actual_spread
        ));

        // 这里的滑点已经自带正负（有害/有利）
        let slip = self.hedge_pair_stat.taker_slippage;
        let slip_spread = if self.taker_init_price.is_zero() {
            log::error!("taker_init_price.is_zero() {self:?}");
            Decimal::ZERO
        } else {
            slip / self.taker_init_price * Decimal::ONE_HUNDRED
        };

        let scale = self.book_tickers.1.ask_price.scale();

        lines.push(format!(
            "- 滑点: {} ({:.4}%)",
            slip.roundn(scale),
            slip_spread
        ));

        lines.push(format!(
            "- 资金费率: {:.4}%, {:.4}%, 利润率{:.4}%",
            self.funding_rates.0 * Decimal::ONE_HUNDRED,
            self.funding_rates.1 * Decimal::ONE_HUNDRED,
            self.funding_pnl * Decimal::ONE_HUNDRED,
        ));

        lines.push("\n深度信息".to_string());
        for bt in [&self.book_tickers.0, &self.book_tickers.1] {
            lines.push(format!(
                "- {:?} 深度 (延迟{}ms)：bid {}$ ({}) ({:.2}$) ask {}$ ({}) ({:.2}$)",
                bt.exchange,
                self.maker_order
                    .timestamp_ms()
                    .saturating_sub(bt.remote_time_ms),
                bt.bid_price.normalize(),
                bt.bid_qty.normalize(),
                bt.bid_price * bt.bid_qty,
                bt.ask_price.normalize(),
                bt.ask_qty.normalize(),
                bt.ask_price * bt.ask_qty,
            ));
        }

        let (maker_qty, maker_turnover) = self
            .maker_executions
            .iter()
            .filter(|exec| exec.order_id == self.maker_order.order_id)
            .fold((Decimal::ZERO, Decimal::ZERO), |acc, exec| {
                (
                    acc.0 + exec.last_amount.abs(),
                    acc.1 + exec.last_amount.abs() * exec.last_price,
                )
            });

        lines.push("\n交易信息".to_string());
        let avg_price = if maker_qty.is_zero() {
            log::warn!("maker_qty.is_zero() {self:?}");
            self.maker_order.price
        } else {
            (maker_turnover / maker_qty).trunc_with_scale(scale)
        };
        lines.push(format!(
            "- {:?} 订单耗时: {} ms, {:?} 成交量{}，成交均价{avg_price}$，成交额{maker_turnover:.2}$",
            self.maker_order.exchange,
            self.maker_order.posted_time_ms().saturating_sub(self.maker_order.timestamp_ms()),
            self.maker_order.side,
            maker_qty.normalize(),
        ));

        for taker_ord in self.taker_orders.iter() {
            let (taker_qty, taker_turnover) = self
                .taker_executions
                .iter()
                .filter(|exec| exec.order_id == taker_ord.order_id)
                .fold((Decimal::ZERO, Decimal::ZERO), |acc, exec| {
                    (
                        acc.0 + exec.last_amount.abs(),
                        acc.1 + exec.last_amount.abs() * exec.last_price,
                    )
                });

            let avg_price = if taker_qty.is_zero() {
                log::warn!("taker_qty.is_zero() {self:?}");
                Decimal::ZERO
            } else {
                (taker_turnover / taker_qty).trunc_with_scale(scale)
            };
            lines.push(format!(
                "- {:?} 订单耗时: {} ms, {:?} 成交量{}，成交均价{avg_price}$，成交额{taker_turnover:.2}$",
                taker_ord.exchange,
                taker_ord.posted_time_ms().checked_sub(taker_ord.timestamp_ms()).unwrap_or_default(),
                taker_ord.side,
                taker_qty.normalize(),
            ));
        }

        // lines.push("---\n### 订单".to_owned());
        // lines.push(order_to_markdown_line(&self.maker_order));
        //
        // for order in self.taker_orders.iter() {
        //     lines.push(order_to_markdown_line(order));
        // }

        lines
    }

    pub fn pretty_lines_close(&self) -> Vec<String> {
        assert!(!self.is_open);
        let mut lines = vec![];
        // lines.push(fmt_time(self.maker_order.timestamp_ms));

        lines.push(format!(
            "第{no}次套利完成  {symbol}",
            no = self.nth_round,
            symbol = self.maker_order.symbol
        ));

        lines.push(format!(
            "- 开{:?} 平仓时间{} {}",
            self.maker_order.real_pos_side(),
            fmt_time(self.maker_order.timestamp_ms()),
            if self.open_time_ms > 0 {
                format!(
                    " 开仓时间{open_time} 持仓时间{duration}",
                    open_time = fmt_time(self.open_time_ms),
                    duration = fmt_duration(self.maker_order.timestamp_ms() - self.open_time_ms)
                )
            } else {
                "".to_string()
            }
        ));

        if let Some(reason) = &self.reason {
            lines.push(format!("平仓原因: {reason}"));
        }

        let profit = self.hedge_pair_stat.maker.profit + self.hedge_pair_stat.taker.profit;
        // 坏的价差为负，出现了负价差统一成亏钱负号，log价差不要带有-号，不带就是赚钱，亏钱才带-号，由于只有平仓时才知道盈亏因此 平价差 需要根据总盈亏修改符号
        let factor = if self.maker_order.real_pos_side() == PosSide::Short {
            Decimal::ONE
        } else {
            Decimal::NEGATIVE_ONE
        };

        let config_close_spread = self.hedge_pair_stat.config_spread * Decimal::ONE_HUNDRED;
        let config_open_spread = self
            .hedge_pair_stat
            .config_spread2
            .unwrap_or(config_close_spread + rust_decimal_macros::dec!(0.0004))
            * Decimal::ONE_HUNDRED;

        let open_spread = calculate_spread(
            self.hedge_pair_stat.maker.entry_price,
            self.hedge_pair_stat.taker.entry_price,
        ) * Decimal::ONE_HUNDRED
            * factor;

        lines.push("\n开平仓价差".to_owned());
        lines.push(format!(
            "- 开仓条件：{}%，成交价差: {:.4}%",
            config_open_spread.trunc_with_scale(4).normalize(),
            open_spread,
        ));

        let init_close_spread = self.hedge_pair_stat.init_spread * Decimal::ONE_HUNDRED * factor;
        let actual_close_spread =
            self.hedge_pair_stat.actual_spread * Decimal::ONE_HUNDRED * factor;

        lines.push(format!(
            "- 平仓条件：{}%，当前价差: {:.4}%, 成交价差: {:.4}%",
            config_close_spread.trunc_with_scale(4).normalize(),
            init_close_spread,
            actual_close_spread
        ));

        // 这里的滑点已经自带正负（有害/有利）
        let slip = self.hedge_pair_stat.taker_slippage;
        let slip_spread = if self.taker_init_price.is_zero() {
            log::error!("taker_init_price.is_zero() {self:?}");
            Decimal::ZERO
        } else {
            slip / self.taker_init_price * Decimal::ONE_HUNDRED
        };

        lines.push(format!(
            "- 滑点: {} ({:.4}%)",
            slip.trunc_with_scale(8).normalize(),
            slip_spread
        ));

        lines.push(format!(
            "- 资金费率: {:.4}%, {:.4}%, 利润率{:.4}%",
            self.funding_rates.0 * Decimal::ONE_HUNDRED,
            self.funding_rates.1 * Decimal::ONE_HUNDRED,
            self.funding_pnl * Decimal::ONE_HUNDRED,
        ));

        let maker_balance = self.hedge_pair_stat.maker.total_balance;
        let taker_balance = self.hedge_pair_stat.taker.total_balance;
        let total_balance = maker_balance + taker_balance;

        let maker_pnotional =
            self.hedge_pair_stat.maker.position_amount * self.hedge_pair_stat.maker.entry_price;
        let taker_pnotional =
            self.hedge_pair_stat.taker.position_amount * self.hedge_pair_stat.taker.entry_price;

        let taker_close_turnover = self.hedge_pair_stat.taker.turnover;
        let maker_close_turnover = self.hedge_pair_stat.maker.turnover;

        lines.push("\n深度信息".to_owned());
        for bt in [&self.book_tickers.0, &self.book_tickers.1] {
            lines.push(format!(
                "- {:?} 深度 (延迟{}ms)：bid {}$ ({}) ({:.2}$) ask {}$ ({}) ({:.2}$)",
                bt.exchange,
                self.maker_order
                    .timestamp_ms()
                    .saturating_sub(bt.remote_time_ms),
                bt.bid_price.normalize(),
                bt.bid_qty.normalize(),
                bt.bid_price * bt.bid_qty,
                bt.ask_price.normalize(),
                bt.ask_qty.normalize(),
                bt.ask_price * bt.ask_qty,
            ));
        }

        let scale = self.book_tickers.1.ask_price.scale();

        lines.push("\n交易信息".to_owned());
        {
            lines.push(format!(
                "- {exchange:?} {symbol} 开仓价{open_price}, 平仓价{close_price}",
                exchange = self.maker_order.exchange,
                symbol = self.maker_order.symbol,
                open_price = self.hedge_pair_stat.maker.entry_price.roundn(scale),
                close_price = self.hedge_pair_stat.maker.price.roundn(scale),
            ));

            lines.push(format!(
                "- 持仓量{amount} ({notional:.2}$) ({rate:.2}%)",
                amount = self.hedge_pair_stat.maker.position_amount,
                notional = maker_pnotional,
                rate = maker_pnotional.div_safe(maker_balance) * Decimal::ONE_HUNDRED,
            ));

            lines.push(format!(
                "- 平仓量{amount} ({notional:.2}$) ({rate:.2}%)",
                amount = self.hedge_pair_stat.maker.amount,
                notional = maker_close_turnover,
                rate = maker_close_turnover.div_safe(maker_balance) * Decimal::ONE_HUNDRED,
            ));

            let maker_pnl = self.hedge_pair_stat.maker.pnl;
            let maker_pnl_rate = maker_pnl.div_safe(maker_close_turnover) * Decimal::ONE_HUNDRED;
            let maker_profit = self.hedge_pair_stat.maker.profit;
            let maker_profit_rate =
                maker_profit.div_safe(maker_close_turnover) * Decimal::ONE_HUNDRED;
            lines.push(format!(
                "- 手续费后盈亏{} ({}%) 订单盈亏{} ({}%)",
                maker_pnl.roundn(4),
                maker_pnl_rate.roundn(4),
                maker_profit.roundn(4),
                maker_profit_rate.roundn(4)
            ));

            lines.push(format!(
                "- 下单延迟: {}ms",
                self.maker_order
                    .posted_time_ms()
                    .checked_sub(self.maker_order.timestamp_ms())
                    .unwrap_or_default()
            ));
        }

        if let Some(taker_order) = self.taker_orders.first() {
            lines.push("".to_string());
            lines.push(format!(
                "- {exchange:?} {symbol} 开仓价{open_price}, 平仓价{close_price}",
                exchange = taker_order.exchange,
                symbol = taker_order.symbol,
                open_price = self.hedge_pair_stat.taker.entry_price.roundn(6),
                close_price = self.hedge_pair_stat.taker.price.roundn(6),
            ));

            lines.push(format!(
                "- 持仓量{amount} ({notional:.2}$) ({rate:.2}%)",
                amount = self.hedge_pair_stat.taker.position_amount,
                notional = taker_pnotional,
                rate = taker_pnotional.div_safe(taker_balance) * Decimal::ONE_HUNDRED,
            ));

            lines.push(format!(
                "- 平仓量{amount} ({notional:.2}$) ({rate:.2}%)",
                amount = self.hedge_pair_stat.taker.amount,
                notional = taker_close_turnover,
                rate = taker_close_turnover.div_safe(taker_balance) * Decimal::ONE_HUNDRED,
            ));

            let taker_pnl = self.hedge_pair_stat.taker.pnl;
            let taker_pnl_rate = taker_pnl.div_safe(taker_close_turnover) * Decimal::ONE_HUNDRED;
            let taker_profit = self.hedge_pair_stat.taker.profit;
            let taker_profit_rate =
                taker_profit.div_safe(taker_close_turnover) * Decimal::ONE_HUNDRED;
            lines.push(format!(
                "- 手续费后盈亏{} ({}%) 订单盈亏{} ({}%)",
                taker_pnl.roundn(4),
                taker_pnl_rate.roundn(4),
                taker_profit.roundn(4),
                taker_profit_rate.roundn(4)
            ));
            lines.push(format!(
                "- 下单延迟: {}",
                self.taker_orders
                    .iter()
                    .map(|o| format!(
                        "{}ms",
                        o.posted_time_ms()
                            .checked_sub(o.timestamp_ms())
                            .unwrap_or_default()
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }

        lines.push("".into());
        let rot = profit.div_safe(maker_close_turnover) * Decimal::ONE_HUNDRED;
        let roe = profit.div_safe(total_balance) * Decimal::ONE_HUNDRED;
        lines.push(format!(
            "- 净利润: {:.4} ({:.4}%) ({:.4}%)",
            profit, rot, roe,
        ));

        let fee = self.hedge_pair_stat.maker.fee
            + self.hedge_pair_stat.taker.fee
            + self.hedge_pair_stat.maker.open_fee
            + self.hedge_pair_stat.taker.open_fee;
        let pnl = profit - fee;
        let pnl_rot = pnl.div_safe(maker_close_turnover) * Decimal::ONE_HUNDRED;
        let pnl_roe = pnl.div_safe(total_balance) * Decimal::ONE_HUNDRED;

        lines.push(format!(
            "- 手续费后盈亏: {:.4} ({:.4}%) ({:.4}%)",
            pnl, pnl_rot, pnl_roe,
        ));

        // lines.push("\n---\n### 订单".to_owned());
        // lines.push(order_to_markdown_line(&self.maker_order));
        //
        // for order in self.taker_orders.iter() {
        //     lines.push(order_to_markdown_line(order));
        // }

        lines
    }
}

fn fmt_time(time_ms: u64) -> String {
    let timezone = FixedOffset::east_opt(8 * 3600).unwrap();
    Utc.timestamp_millis_opt(time_ms as i64)
        .unwrap()
        .with_timezone(&timezone)
        .format("%m-%d %H:%M:%S%.3f")
        .to_string()
}

fn fmt_duration(time_ms: u64) -> String {
    if time_ms == 0 {
        return "0ms".to_string();
    }
    let mut time_ms = time_ms;
    let mut time_unit = vec![];

    let ms = time_ms % 1000;
    time_ms /= 1000;
    if ms > 0 {
        time_unit.push(format!("{}ms", ms));
    }

    let sec = time_ms % 60;
    time_ms /= 60;
    if sec > 0 {
        time_unit.push(format!("{}s", sec));
    }

    let min = time_ms % 60;
    time_ms /= 60;
    if min > 0 {
        time_unit.push(format!("{}m", min));
    }

    let hour = time_ms % 24;
    time_ms /= 24;
    if hour > 0 {
        time_unit.push(format!("{}h", hour));
    }

    let day = time_ms;
    if day > 0 {
        time_unit.push(format!("{}d", day));
    }

    time_unit.into_iter().rev().collect::<Vec<_>>().join(" ")
}

pub trait DecimalExt {
    fn roundn(self, n: u32) -> Self;
    fn div_safe(self, rhs: Self) -> Self;
}
impl DecimalExt for Decimal {
    fn roundn(self, n: u32) -> Self {
        self.trunc_with_scale(n).normalize()
    }
    fn div_safe(self, rhs: Self) -> Self {
        self.checked_div(rhs).unwrap_or_default()
    }
}

impl TradeRoundTrip {
    fn do_get_hedge_pair<'a>(
        pairs: &'a mut BTreeMap<String, HedgePair>,
        maker_order_id: &str,
    ) -> &'a mut HedgePair {
        pairs
            .entry(maker_order_id.to_string())
            .or_insert_with(|| HedgePair::new(true, maker_order_id.to_string()))
    }

    pub fn get_hedge_pair(&mut self, maker_order_id: &str) -> &mut HedgePair {
        Self::do_get_hedge_pair(&mut self.pairs, maker_order_id)
    }

    #[cfg(not)]
    pub fn delete_hedge_pair(&mut self, maker_order_id: &str) -> Option<HedgePair> {
        self.pairs.remove(maker_order_id)
    }

    #[cfg(not)]
    pub fn add_maker_execution(
        &mut self,
        maker_order_id: &str,
        maker_exec: Execution,
        side: Side,
    ) -> &mut Self {
        let last_hedge = Self::do_get_hedge_pair(&mut self.pairs, maker_order_id);

        last_hedge.update_maker_exec(&maker_exec, side);
        last_hedge.maker_executions.push(maker_exec);

        self.round_stat.maker_turnover += last_hedge.hedge_pair_stat.maker.turnover;
        self
    }

    #[cfg(not)]
    pub fn add_taker_execution(
        &mut self,
        maker_order_id: &str,
        execution: Execution,
        side: Side,
    ) -> &mut HedgePair {
        self.round_stat.taker_position += signed_position(execution.last_amount, side);
        self.round_stat.taker_position += execution.last_amount.abs() * execution.last_price;

        let last_hedge = Self::do_get_hedge_pair(&mut self.pairs, maker_order_id);
        last_hedge.update_taker_exec(&execution, side);
        last_hedge.taker_executions.push(execution);
        last_hedge
    }
}

fn signed_position(position: Decimal, side: Side) -> Decimal {
    match side {
        Side::Buy => position,
        Side::Sell => -position,
    }
}

#[derive(Default, Debug, Serialize, Deserialize, Clone)]
pub struct TradeRoundStat {
    /// not include fee
    pub maker_profit: Decimal,
    pub maker_fee: Decimal,
    pub maker_assume_fee: Decimal,
    pub maker_turnover: Decimal,
    pub maker_pnl: Decimal,
    pub maker_assume_pnl: Decimal,
    pub maker_position: Decimal,
    pub maker_closed: bool,

    pub taker_profit: Decimal,
    pub taker_fee: Decimal,
    pub taker_assume_fee: Decimal,
    pub taker_turnover: Decimal,
    pub taker_pnl: Decimal,
    pub taker_assume_pnl: Decimal,
    pub taker_position: Decimal,
    pub taker_closed: bool,

    pub hedge_pairs_spreads: Vec<(bool, Decimal)>,

    pub total_turnover: Decimal,
    pub total_pnl: Decimal,
    pub total_bp: Decimal,

    pub total_assume_pnl: Decimal,
    pub total_assume_bp: Decimal,
}

#[allow(dead_code)]
impl TradeRoundStat {
    pub fn add(&mut self, rhs: &Self) {
        self.maker_profit += rhs.maker_profit;
        self.maker_fee += rhs.maker_fee;
        self.maker_assume_fee += rhs.maker_assume_fee;
        self.maker_turnover += rhs.maker_turnover;
        self.maker_pnl += rhs.maker_pnl;
        self.maker_assume_pnl += rhs.maker_assume_pnl;
        self.maker_position += rhs.maker_position;
        self.taker_profit += rhs.taker_profit;
        self.taker_fee += rhs.taker_fee;
        self.taker_assume_fee += rhs.taker_assume_fee;
        self.taker_turnover += rhs.taker_turnover;
        self.taker_pnl += rhs.taker_pnl;
        self.taker_assume_pnl += rhs.taker_assume_pnl;
        self.taker_position += rhs.taker_position;
        self.total_turnover += rhs.total_turnover;
        self.total_pnl += rhs.total_pnl;
        self.total_assume_pnl += rhs.total_assume_pnl;

        if !self.total_turnover.is_zero() {
            self.total_bp = (self.total_pnl / self.total_turnover).trunc_with_scale(6);
            self.total_assume_bp =
                (self.total_assume_pnl / self.total_turnover).trunc_with_scale(6);
        }
    }
}
