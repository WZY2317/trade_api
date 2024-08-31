use crate::config::CONFIG;
use exchanges::base::*;

#[cfg(test)]
mod async_spot {
    use crate::config::CONFIG;
    use exchanges::base::*;

    // server time
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_async_get_server_time() {
        let client = CONFIG.async_rest(Exchange::BitgetSpot);
        let server_time = client.server_time().await;
        dbg!(&server_time);
        assert!(server_time.is_ok());
    }

    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_async_get_user_id() {
        let client = CONFIG.async_rest(Exchange::BitgetSpot);
        let user_id = client.get_user_id().await;
        dbg!(&user_id);
        assert!(user_id.is_ok());
    }

    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_async_get_account() {
        let client = CONFIG.async_rest(Exchange::BitgetSpot);
        let account = client.get_account().await;
        dbg!(&account);
        assert!(account.is_ok());
    }

    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_async_get_positions() {
        let client = CONFIG.async_rest(Exchange::BitgetSpot);
        let positions = client.get_positions().await;
        dbg!(&positions);
        assert!(positions.is_ok());
    }

    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_async_get_commission_rate_by_symbol() {
        let client = CONFIG.async_rest(Exchange::BitgetSpot);
        let rate = client
            .get_commission_rate_by_symbol(Symbol::new("BGB"))
            .await;
        dbg!(&rate);
        assert!(rate.is_ok());
    }
}

#[cfg(test)]
mod spot {
    use crate::config::CONFIG;
    use exchanges::base::*;

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_get_user_id() {
        let client = CONFIG.rest(Exchange::BitgetSpot);
        let user_id = client.get_user_id().unwrap();
        dbg!(&user_id);
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_get_account() {
        let client = CONFIG.rest(Exchange::BitgetSpot);
        let account = client.get_account().unwrap();
        dbg!(&account);
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_get_positions() {
        let client = CONFIG.rest(Exchange::BitgetSpot);
        let positions = client.get_positions().unwrap();
        dbg!(&positions);
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_get_positions_by_symbol() {
        let client = CONFIG.rest(Exchange::BitgetSpot);
        let symbol = Symbol::new("USDC");
        let positions = client.get_positions_by_symbol(symbol).unwrap();
        dbg!(&positions);
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_get_incomes() {
        let client = CONFIG.rest(Exchange::BitgetSpot);
        let num_days = 90;
        let to = common::time_ms();
        let from = to - num_days * 24 * 60 * 60 * 1000;
        let incomes = client.get_incomes(from, to, None, None);
        dbg!(&incomes);
        assert!(incomes.is_ok());
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_get_commission_rate_by_symbol() {
        let client = CONFIG.rest(Exchange::BitgetSpot);
        let rate = client
            .get_commission_rate_by_symbol(Symbol::new("BTC"))
            .unwrap();
        dbg!(&rate);
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_get_deposit_address() {
        crate::test_account_base::get_deposit_address(Exchange::BitgetSpot);
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_get_incomes_by_symbol() {
        let client = CONFIG.rest(Exchange::BitgetSpot);
        let num_days = 90;
        let to = common::time_ms();
        let from = to - num_days * 24 * 60 * 60 * 1000;
        let incomes = client.get_incomes(
            from,
            to,
            Some(Symbol::new("USDC")),
            Some(IncomeType::Commission),
        );
        dbg!(&incomes);
        assert!(incomes.is_ok());
    }
}

#[test]
#[ignore = "need http proxy and api key"]
fn test_account() {
    for ex in [
        Exchange::OkxSwap,
        Exchange::GateSwap,
        Exchange::BinanceSwap,
        Exchange::CoinexSwap,
    ] {
        let rest = CONFIG.rest(ex);
        dbg!(&ex);
        // ----------------- 获取用户id -----------------
        let user_id = rest.get_user_id().unwrap();
        dbg!(&user_id);

        // ----------------- 获取账户信息 -----------------
        let account = rest.get_account().unwrap();
        dbg!(&account);

        // ----------------- 获取持仓信息 -----------------
        let positions = rest.get_positions().unwrap();
        if positions.is_empty() {
            continue;
        }
        dbg!(&positions[0]);
    }
}

mod binance {
    use crate::config::CONFIG;
    use exchanges::base::*;
    use std::thread::sleep;
    use std::time::Duration;

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_binance_transfer() -> Result<(), common::Error> {
        let exchange = Exchange::BinanceSpot;
        let config = CONFIG.config(exchange);
        let client = exchange.new_rest(config);
        // spot -> UsdtFuture 0.01 USDT
        let transfer_builder = Transfer {
            asset: USDT.into(),
            amount: dec!(0.001),
            ..Default::default()
        };
        let transfer = Transfer {
            from: AccountSymbol::Spot,
            to: AccountSymbol::UsdtFuture,
            ..transfer_builder.clone()
        };
        client.transfer(transfer)?;

        sleep(Duration::from_secs(1));
        // UsdtFuture -> Spot 0.01 USDT
        let transfer = Transfer {
            from: AccountSymbol::UsdtFuture,
            to: AccountSymbol::Spot,
            ..transfer_builder.clone()
        };
        client.transfer(transfer)?;
        Ok(())
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_binance_sub_transfer() -> Result<(), common::Error> {
        let exchange = Exchange::BinanceSpot;
        let config = CONFIG.config(exchange);
        let client = exchange.new_rest(config);
        // main -> sub 0.01 USDT
        let transfer_builder = SubTransfer {
            asset: USDT.into(),
            amount: dec!(0.001),
            ..Default::default()
        };
        let transfer = SubTransfer {
            from_account_type: AccountSymbol::Spot,
            to_account: Some("transfertest_virtual@jd8uqpwrnoemail.com".to_string()),
            to_account_type: AccountSymbol::UsdtFuture,
            ..transfer_builder.clone()
        };
        client.sub_transfer(transfer)?;

        sleep(Duration::from_secs(1));
        // sub -> main 0.01 USDT
        let transfer = SubTransfer {
            from_account_type: AccountSymbol::UsdtFuture,
            from_account: Some("transfertest_virtual@jd8uqpwrnoemail.com".to_string()),
            to_account_type: AccountSymbol::Spot,
            ..transfer_builder.clone()
        };
        client.sub_transfer(transfer)?;
        Ok(())
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_binance_get_account() -> Result<(), common::Error> {
        let exchange = Exchange::BinanceSpot;
        let config = CONFIG.config(exchange);
        let client = exchange.new_rest(config);
        let account = client.get_account()?;
        dbg!(&account);
        Ok(())
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_binance_get_deposit_address() {
        crate::test_account_base::get_deposit_address(Exchange::BinanceSpot);
    }
}

mod coinex {

    mod swap {
        use crate::config::CONFIG;
        use common::Error;
        use exchanges::base::*;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinex_transfer() -> Result<(), Error> {
            let exchange = Exchange::CoinexSpot;
            let client = CONFIG.rest(exchange);
            // spot -> UsdtFuture 0.01 USDT
            let transfer_builder = Transfer {
                asset: USDT.into(),
                amount: dec!(0.001),
                ..Default::default()
            };
            let transfer = Transfer {
                from: AccountSymbol::Spot,
                to: AccountSymbol::UsdtFuture,
                ..transfer_builder.clone()
            };
            client.transfer(transfer)?;

            // UsdtFuture -> Spot 0.01 USDT
            let transfer = Transfer {
                from: AccountSymbol::UsdtFuture,
                to: AccountSymbol::Spot,
                ..transfer_builder.clone()
            };
            client.transfer(transfer)?;
            Ok(())
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinex_sub_transfer() -> Result<(), Error> {
            let exchange = Exchange::CoinexSpot;
            let client = CONFIG.rest(exchange);
            // main -> sub 0.01 USDT
            let transfer_builder = SubTransfer {
                asset: USDT.into(),
                amount: dec!(0.001),
                ..Default::default()
            };
            let transfer = SubTransfer {
                from_account_type: AccountSymbol::Spot,
                to_account: Some("transferTest".to_string()),
                to_account_type: AccountSymbol::UsdtFuture,
                ..transfer_builder.clone()
            };
            client.sub_transfer(transfer)?;

            // sub -> main 0.01 USDT
            let transfer = SubTransfer {
                from_account_type: AccountSymbol::UsdtFuture,
                from_account: Some("transferTest".to_string()),
                to_account_type: AccountSymbol::Spot,
                ..transfer_builder.clone()
            };
            client.sub_transfer(transfer)?;
            Ok(())
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinex_get_account() -> Result<(), Error> {
            let exchange = exchanges::base::Exchange::CoinexSpot;
            let client = CONFIG.rest(exchange);
            let account = client.get_account()?;
            dbg!(&account);
            Ok(())
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinex_get_sub_account_list() -> Result<(), Error> {
            let exchange = exchanges::base::Exchange::CoinexSpot;
            let client = CoinexSpotRest::new(CONFIG.config(exchange));
            let sub_account_list = client.get_sub_account_list()?;
            dbg!(&sub_account_list);
            Ok(())
        }
    }

    mod spot {
        use crate::config::CONFIG;
        use common::Error;
        use exchanges::base::*;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinex_get_deposit_address() -> Result<(), Error> {
            let exchange = exchanges::base::Exchange::CoinexSpot;
            let client = CoinexSpotRest::new(CONFIG.config(exchange));
            for chain in [Chain::TRX, Chain::ETH] {
                let address = client.get_deposit_address(USDT, chain)?;
                dbg!(chain, &address);
            }
            Ok(())
        }
    }
}

mod okx {
    use exchanges::base::AccountBase;

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_okx_get_account() -> Result<(), common::Error> {
        let exchange = exchanges::base::Exchange::OkxSwap;
        let client = crate::config::CONFIG.rest(exchange);
        let account = client.get_account()?;
        dbg!(&account);
        Ok(())
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_okx_get_commission_rate_by_symbol() -> Result<(), common::Error> {
        let exchange = exchanges::base::Exchange::OkxSwap;
        let client = crate::config::CONFIG.rest(exchange);
        let rate = client.get_commission_rate_by_symbol(exchanges::base::Symbol::new("BTC"))?;
        dbg!(&rate);
        Ok(())
    }
}

mod bitget {
    mod swap {
        use crate::config::CONFIG;
        use ex_core::*;
        use exchanges::base::*;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_incomes() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let num_days = 90;
            let to = common::time_ms();
            let from = to - num_days * 24 * 60 * 60 * 1000;
            let incomes = client.get_incomes(from, to, None, None);
            dbg!(&incomes);
            assert!(incomes.is_ok());

            // SBTC
            let incomes = client.get_incomes(from, to, Some(Symbol::default()), None);
            dbg!(&incomes);
            assert!(incomes.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_positions() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let positions = client.get_positions().unwrap();
            dbg!(&positions);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_account() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let account = client.get_account().unwrap();
            dbg!(&account);
        }

        // set leverage
        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_set_leverage() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let symbol = Symbol::default();
            let max_count = client.set_leverage(symbol, 10).unwrap();
            dbg!(&max_count);
        }

        // set dual side mode
        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_set_dual_side_mode() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            client.set_dual_side(true).unwrap();
        }

        // get_positions_by_symbol
        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_positions_by_symbol() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let symbol = Symbol::default();
            let positions = client.get_positions_by_symbol(symbol).unwrap();
            dbg!(&positions);
        }

        // get_commission_rate_by_symbol
        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_commission_rate_by_symbol() {
            let client = BitgetSwapRest::new(CONFIG.config(Exchange::BitgetSwap));
            let symbol = Symbol::default();
            let rate = client.get_commission_rate_by_symbol(symbol).unwrap();
            dbg!(&rate);
        }
    }

    mod spot {
        use ex_core::*;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_user_id() {
            use exchanges::base::{AccountBase, Exchange};
            let client = crate::config::CONFIG.rest(Exchange::BitgetSpot);
            let user_id = client.get_user_id().unwrap();
            dbg!(&user_id);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_account() {
            use exchanges::base::{AccountBase, Exchange};
            let client = crate::config::CONFIG.rest(Exchange::BitgetSpot);
            let account = client.get_account().unwrap();
            dbg!(&account);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_spot_get_income() {
            use exchanges::base::{AccountBase, Exchange};
            let client = crate::config::CONFIG.rest(Exchange::BitgetSpot);
            let num_days = 90;
            let to = common::time_ms();
            let from = to - num_days * 24 * 60 * 60 * 1000;
            let incomes = client.get_incomes(from, to, None, None);
            dbg!(&incomes);
            assert!(incomes.is_ok());

            // SBTC
            let incomes = client.get_incomes(from, to, Some(Symbol::default()), None);
            dbg!(&incomes);
            assert!(incomes.is_ok());
        }
    }
}

mod kucoin {
    mod swap {}

    mod spot {
        use exchanges::base::{AccountBase, Exchange};

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_kucoin_spot_get_account() {
            let client = crate::config::CONFIG.rest(Exchange::KucoinSpot);
            let account = client.get_account().unwrap();
            dbg!(&account);
        }
    }
}

mod huobi {
    mod swap {
        use crate::config::CONFIG;
        use exchanges::base::*;
        use huobi::HuobiSwapRest;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_user_id() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let user_id = client.get_user_id().unwrap();
            dbg!(&user_id);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_account() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let account = client.get_account().unwrap();
            dbg!(&account);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_incomes() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let num_days = 2;
            let to = common::time_ms();
            let from = to - num_days * 24 * 60 * 60 * 1000;
            let incomes = client.get_incomes(from, to, None, None);
            dbg!(&incomes);
            assert!(incomes.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_set_leverage() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = Symbol::new("BTC");
            let max_count = client.set_leverage(symbol, 20).unwrap();
            dbg!(&max_count);
        }

        // is_dual_side
        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_is_dual_side() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let is_dual_side = client.is_dual_side().unwrap();
            dbg!(&is_dual_side);
        }

        // set_dual_side
        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_set_dual_side() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            client.set_dual_side(true).unwrap();
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_position_by_symbol() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let symbol = Symbol::new("BTC");
            let position = client.get_positions_by_symbol(symbol).unwrap();
            dbg!(&position);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_positions() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let positions = client.get_positions().unwrap();
            dbg!(&positions);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_swap_get_commission_rate_by_symbol() {
            let client = HuobiSwapRest::new(CONFIG.config(Exchange::HuobiSwap));
            let rate = client
                .get_commission_rate_by_symbol(Symbol::new("BTC"))
                .unwrap();
            dbg!(&rate);
        }
    }

    mod spot {
        use ex_core::{AccountSymbol, SubTransfer, Symbol, Transfer};
        use exchanges::base::*;
        use huobi::HuobiSpotRest;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_user_id() {
            let client = crate::config::CONFIG.rest(Exchange::HuobiSpot);
            let user_id = client.get_user_id().unwrap();
            dbg!(&user_id);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_account() {
            let client = crate::config::CONFIG.rest(Exchange::HuobiSpot);
            let account = client.get_account().unwrap();
            dbg!(&account);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_incomes() {
            let client = HuobiSpotRest::new(crate::config::CONFIG.config(Exchange::HuobiSpot));
            let num_days = 2;
            let to = common::time_ms();
            let from = to - num_days * 24 * 60 * 60 * 1000;
            let incomes = client.get_incomes(from, to, None, None);
            dbg!(&incomes);
            assert!(incomes.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_get_commission_rate_by_symbol() {
            let client = HuobiSpotRest::new(crate::config::CONFIG.config(Exchange::HuobiSpot));
            let rate = client
                .get_commission_rate_by_symbol(Symbol::new("BTC"))
                .unwrap();
            dbg!(&rate);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_transfer() {
            let client = HuobiSpotRest::new(crate::config::CONFIG.config(Exchange::HuobiSpot));
            let transfer = Transfer {
                asset: USDT.into(),
                amount: dec!(0.001),
                from: AccountSymbol::Spot,
                to: AccountSymbol::UsdtFuture,
            };
            client.transfer(transfer).unwrap();
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_spot_sub_transfer() {
            let client = HuobiSpotRest::new(crate::config::CONFIG.config(Exchange::HuobiSpot));
            let transfer = SubTransfer {
                is_manage: false,
                from_account_type: AccountSymbol::Spot,
                to_account_type: AccountSymbol::Spot,
                from_account: Some("123".to_string()),
                to_account: Some("123".to_string()),
                asset: USDT.into(),
                amount: dec!(0.001),
            };
            client.sub_transfer(transfer).unwrap();
        }
    }
}

mod gate {
    mod swap {
        use crate::config::CONFIG;
        use exchanges::base::*;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_gate_get_account() {
            common::init_logger();
            let exchange = exchanges::base::Exchange::GateSwap;
            let client =
                GateSwapRest::new(Exchange::GateSwap, crate::config::CONFIG.config(exchange));
            let account = client.get_account().unwrap();
            dbg!(&account);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_gate_get_positions() {
            let client = CONFIG.rest(Exchange::GateSwap);
            let positions = client.get_positions().unwrap();
            dbg!(&positions);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_gate_get_user_id() {
            let client = CONFIG.rest(Exchange::GateSwap);
            let user_id = client.get_user_id().unwrap();
            dbg!(&user_id);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_gate_get_incomes() {
            let client = CONFIG.rest(Exchange::GateSwap);
            let num_days = 30;
            let to = common::time_ms();
            let from = to - num_days * 24 * 60 * 60 * 1000;
            let incomes = client.get_incomes(from, to, None, None);
            dbg!(&incomes);
            assert!(incomes.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_gate_get_commission_rate_by_symbol() {
            let client = CONFIG.rest(Exchange::GateSwap);
            let rate = client
                .get_commission_rate_by_symbol(Symbol::new("BTC"))
                .unwrap();
            dbg!(&rate);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_gate_get_deposit_address() {
            crate::test_account_base::get_deposit_address(Exchange::GateSpot);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_gate_set_leverage() {
            let client = CONFIG.rest(Exchange::GateSwap);
            let symbol = Symbol::new("BTC");
            let max_count = client.set_leverage(symbol, 1).unwrap();
            dbg!(&max_count);
        }
    }

    mod swap_async {
        use crate::config::CONFIG;
        use exchanges::base::*;

        #[tokio::test]
        #[ignore = "need http proxy and api key"]
        async fn test_gate_async_get_user_id() {
            let rest = CONFIG.async_rest(Exchange::GateSwap);
            let user_id = rest.get_user_id().await;
            dbg!(&user_id);
            assert!(user_id.is_ok());
        }

        #[tokio::test]
        #[ignore = "need http proxy and api key"]
        async fn test_gate_async_get_account() {
            let rest = CONFIG.async_rest(Exchange::GateSwap);
            let account = rest.get_account().await;
            dbg!(&account);
            assert!(account.is_ok());
        }
    }
}

mod coinw {
    mod spot {
        use coinw::CoinWRest;
        use ex_core::AccountBase;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_account() {
            let client = CoinWRest::new(
                crate::config::CONFIG.config(exchanges::base::Exchange::CoinWSpot),
                ex_core::Exchange::CoinWSpot,
            );
            let account = client.get_account().unwrap();
            dbg!(&account);
        }
    }
}

mod bitmex {
    mod swap {
        use crate::config::CONFIG;
        use bitmex::BitmexRest;
        use exchanges::base::*;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_user_id() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let user_id = client.get_user_id().unwrap();
            dbg!(&user_id);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_incomes() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let num_days = 90;
            let to = common::time_ms();
            let from = to - num_days * 24 * 60 * 60 * 1000;
            let incomes = client.get_incomes(from, to, Some(Symbol::new("XBT")), None);
            dbg!(&incomes);
            assert!(incomes.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_set_leverage() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let symbol = Symbol::new("XBT");
            let max_count = client.set_leverage(symbol, 10).unwrap();
            dbg!(&max_count);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_positions() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let positions = client.get_positions().unwrap();
            dbg!(&positions);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_posiotions_by_symbol() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let symbol = Symbol::new("XBT");
            let positions = client.get_positions_by_symbol(symbol).unwrap();
            dbg!(&positions);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_commission_rate_by_symbol() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let rate = client
                .get_commission_rate_by_symbol(Symbol::new("XBT"))
                .unwrap();
            dbg!(&rate);
        }
    }

    mod spot {
        use bitmex::BitmexRest;
        use ex_core::*;

        use crate::config::CONFIG;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_commission_rate_by_symbol() {
            let client = BitmexRest::new(CONFIG.config(Exchange::BitmexSwap), Exchange::BitmexSwap);
            let rate = client
                .get_commission_rate_by_symbol(Symbol::new("XBT"))
                .unwrap();
            dbg!(&rate);
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_deposit_address() {
            crate::test_account_base::get_deposit_address(Exchange::BitmexSwap);
        }
    }
}

pub fn get_deposit_address(ex: Exchange) {
    let client = CONFIG.rest(ex);
    for chain in [Chain::TRX, Chain::ETH, Chain::AVAX, Chain::BSC] {
        let address = client.get_deposit_address(USDT, chain).unwrap();
        dbg!(chain, &address);
    }
}
