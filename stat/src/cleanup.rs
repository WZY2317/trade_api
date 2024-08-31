use ex_core::{Exchange, Order, Symbol};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct CleanupStats {
    pub exchange: Exchange,
    pub symbol: Symbol,
    pub notional: Decimal,
    pub turnover: Decimal,
    pub fee: Decimal,
    pub profit: Decimal,
    pub pnl: Decimal,
}

impl std::fmt::Display for CleanupStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{:?} {:?}] 清仓完成: 清理仓位价值: {:.2}, 成交额: {:.2}, 手续费: {:.2}, 盈亏: {:.2}, 手续费后盈亏: {:.2}",
            self.exchange, self.symbol, self.notional, self.turnover, self.fee, self.profit, self.pnl
        )
    }
}

impl CleanupStats {
    pub fn add(&mut self, ord: &Order) {
        self.notional += ord.entry_price * ord.filled_amount;
        self.turnover += ord.avg_price * ord.filled_amount;

        let profit = ord.pnl();
        let fee = ord.fee;
        self.fee += fee;
        self.profit += profit;
        self.pnl += profit - fee;
    }
}
