use crate::config::CONFIG;
use exchanges::base::*;

#[tokio::test]
#[ignore]
async fn test_async_rest() {
    for exchange in [
        Exchange::CoinexSpot,
        Exchange::CoinexSwap,
        Exchange::BinanceSpot,
        Exchange::BinanceSwap,
        Exchange::GateSwap,
        Exchange::OkxSpot,
    ] {
        dbg!(exchange);
        let rest = CONFIG.async_rest(exchange);
        rest.server_time().await.unwrap();
        let uid = rest.get_user_id().await.unwrap();
        dbg!(uid);
        let account = rest.get_account().await.unwrap();
        dbg!(account);
    }
}

#[cfg(test)]
mod gate {
    use crate::config::CONFIG;
    use exchanges::base::*;

    #[ignore = "need http proxy and api key"]
    #[tokio::test]
    async fn test_gate_async_trait() {
        let rest = CONFIG.async_rest(Exchange::CoinexSwap);
        // ------------------ server time ------------------
        let time = rest.server_time().await;
        dbg!(&time);
        assert!(time.is_ok());

        // ------------------ markets ------------------
        let market = rest.get_markets().await;
        if let Ok(market) = &market {
            dbg!(&market[0]);
        }
        assert!(market.is_ok());

        // ------------------ account ------------------
        let account = rest.get_account().await;
        dbg!(&account);
        assert!(account.is_ok());

        // ------------------ positions ------------------
        let positions = rest.get_positions().await;
        if let Ok(positions) = &positions {
            dbg!(&positions[0]);
        }
        assert!(positions.is_ok());
    }
}

mod huobi {

    mod swap {
        use crate::config::CONFIG;
        use exchanges::base::*;
        use huobi::HuobiSwapAsyncRest;

        #[ignore = "need http proxy and api key"]
        #[tokio::test]
        async fn test_huobi_async_trait() {
            let rest = HuobiSwapAsyncRest::new(CONFIG.huobi.clone());
            // ------------------ server time ------------------
            let time = rest.server_time().await;
            dbg!(&time);
            assert!(time.is_ok());

            // ------------------ markets ------------------
            let market = rest.get_markets().await;
            if let Ok(market) = &market {
                dbg!(&market[0]);
            }
            assert!(market.is_ok());

            // ------------------ account ------------------
            let account = rest.get_account().await;
            dbg!(&account);
            assert!(account.is_ok());

            // ------------------ positions ------------------
            let positions = rest.get_positions().await;
            dbg!(&positions);
            assert!(positions.is_ok());
        }
    }

    mod spot {
        use crate::config::CONFIG;
        use exchanges::base::*;
        use huobi::HuobiSpotAsyncRest;

        #[ignore = "need http proxy and api key"]
        #[tokio::test]
        async fn test_huobi_async_trait() {
            let rest = HuobiSpotAsyncRest::new(CONFIG.huobi.clone());
            // ------------------ server time ------------------
            let time = rest.server_time().await;
            dbg!(&time);
            assert!(time.is_ok());

            // ------------------ user id ------------------
            let uid = rest.get_user_id().await;
            dbg!(&uid);

            // ------------------ open orders ------------------
            let open_orders = rest.get_open_orders().await;
            dbg!(&open_orders);

            // ------------------ account ------------------
            let account = rest.get_account().await;
            dbg!(&account);
        }
    }
}
