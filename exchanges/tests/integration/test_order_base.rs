#[cfg(test)]
mod swap {
    use ex_core::Exchange;

    const EXCHANGES: [Exchange; 1] = [Exchange::BitgetSpot];
    // const EXCHANGES: [Exchange; 7] = [
    //     Exchange::OkxSwap,
    //     Exchange::BitgetSwap,
    //     Exchange::HuobiSwap,
    //     Exchange::BinanceSwap,
    //     Exchange::BitmexSwap,
    //     Exchange::CoinexSwap,
    //     Exchange::BybitSwap,
    // ];

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_post_order() {
        use exchanges::base::*;

        use crate::config::CONFIG;

        for exchange in EXCHANGES {
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("PEPE");

            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            let is_dual_side = client.is_dual_side().unwrap();
            let params = PostOrderParams {
                forbid_cookie: false,
                is_dual_side,
                leverage: 1,
                take_profit: None,
                stop_loss: None,
                price_match: None,
                ..Default::default()
            };
            let client_id = exchange.create_client_id(None);
            let mut order = Order {
                exchange,
                symbol,
                side: Side::Buy,
                price: Some(book_ticker.bid_price),
                amount: dec!(1356617),
                typ: OrderType::Market,
                time_in_force: TimeInForce::IOC,
                position_side: PosSide::Long,
                custom_order_id: Some(client_id.clone()),
                ..Default::default()
            };
            // Market order
            let market_order = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_order);
            assert!(market_order.is_ok());
            assert_eq!(client_id, market_order.unwrap().custom_order_id.unwrap());
            order.custom_order_id = None;

            // Market 平仓
            order.side = Side::Sell;
            order.reduce_only = true;
            let market_close_order = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_close_order);
            assert!(market_close_order.is_ok());

            // Market short order short
            order.side = Side::Sell;
            order.reduce_only = false;
            order.position_side = PosSide::Short;
            let market_order_short = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_order_short);
            assert!(market_order_short.is_ok());

            // Market short 平仓
            order.side = Side::Buy;
            order.reduce_only = true;
            let market_close_order = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_close_order);
            assert!(market_close_order.is_ok());
        }
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_post_plan_order() {
        use exchanges::base::*;

        use crate::config::CONFIG;

        for exchange in EXCHANGES {
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XRP");

            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            let params = PostOrderParams {
                forbid_cookie: false,
                is_dual_side: false,
                leverage: 1,
                take_profit: None,
                stop_loss: None,
                price_match: None,
                ..Default::default()
            };
            let client_id = exchange.create_client_id(None);
            let price = (book_ticker.bid_price * dec!(0.81)).round_dp(5);
            let plan_order = PlanOrder {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: TriggerPrice::MarkPrice(price),
                action: TriggerAction::Limit(price),
                amount: dec!(10),
                position_side: PosSide::Short,
                custom_order_id: Some(client_id),
                ..Default::default()
            };
            // Plan order
            let plan_order = client.post_plan_order(plan_order.clone(), Some(params.clone()));
            dbg!(&plan_order);
            assert!(plan_order.is_ok());

            // Cancel plan order
            let plan_order = plan_order.unwrap();
            let cancel_order = client.cancel_plan_order(symbol, &plan_order.order_id);
            dbg!(&cancel_order);
            assert!(cancel_order.is_ok());
        }
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_get_order_by_id() {
        use exchanges::base::*;

        use crate::config::CONFIG;

        for exchange in EXCHANGES {
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XRP");

            // let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            // let order = Order {
            //     exchange,
            //     symbol: symbol.clone(),
            //     side: Side::Buy,
            //     price: book_ticker.bid_price,
            //     amount: dec!(1356617),
            //     typ: OrderType::Market,
            //     time_in_force: TimeInForce::IOC,
            //     position_side: PosSide::Long,
            //     ..Default::default()
            // };
            // // Market order
            // let market_order = client.post_order(order.clone(), Some(PostOrderParams::default()));
            // let order_id = market_order.unwrap().order_id;
            let order = client.get_order_by_id(symbol, "133146484491");
            dbg!(&order);
            assert!(order.is_ok());
        }
    }
}

#[cfg(test)]
mod async_swap {
    use crate::config::CONFIG;
    use ex_core::*;
    use exchanges::base::*;
    use tokio::time::sleep;

    const EXCHANGES: [Exchange; 1] = [Exchange::BitgetSpot];

    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_post_order() {
        for exchange in EXCHANGES {
            let client = AsyncRestImpl::new(exchange, CONFIG.config(exchange));

            let sync_client = CONFIG.rest(exchange);
            let symbol = Symbol::new("ICP");

            let book_ticker = sync_client
                .get_book_ticker_by_symbol(symbol.clone())
                .unwrap();

            let is_dual_side = sync_client.is_dual_side().unwrap();
            let params = PostOrderParams {
                forbid_cookie: false,
                is_dual_side,
                leverage: 1,
                take_profit: None,
                stop_loss: None,
                price_match: None,
                ..Default::default()
            };
            let client_id = exchange.create_client_id(None);
            let mut order = Order {
                exchange,
                symbol,
                side: Side::Buy,
                price: Some(book_ticker.bid_price),
                amount: dec!(6),
                typ: OrderType::Market,
                time_in_force: TimeInForce::IOC,
                position_side: PosSide::Long,
                custom_order_id: Some(client_id.clone()),
                ..Default::default()
            };
            // Market order
            let market_order = client.post_order(order.clone(), Some(params.clone())).await;
            dbg!(&market_order);
            assert!(market_order.is_ok());
            assert_eq!(client_id, market_order.unwrap().custom_order_id.unwrap());
            order.custom_order_id = None;

            sleep(Duration::from_millis(200)).await;

            // Market 平仓
            order.side = Side::Sell;
            order.reduce_only = true;
            let market_close_order = client.post_order(order.clone(), Some(params.clone())).await;
            dbg!(&market_close_order);
            assert!(market_close_order.is_ok());

            // Market short order short
            order.side = Side::Sell;
            order.position_side = PosSide::Short;
            order.reduce_only = false;
            let market_order_short = client.post_order(order.clone(), Some(params.clone())).await;
            dbg!(&market_order_short);
            assert!(market_order_short.is_ok());

            sleep(Duration::from_millis(200)).await;

            // Market short 平仓
            order.side = Side::Buy;
            order.reduce_only = true;
            let market_close_order = client.post_order(order.clone(), Some(params.clone())).await;
            dbg!(&market_close_order);
            assert!(market_close_order.is_ok());
        }
    }

    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_post_plan_order() {
        for exchange in EXCHANGES {
            let client = AsyncRestImpl::new(exchange, CONFIG.config(exchange));

            let sync_client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XRP");

            let book_ticker = sync_client
                .get_book_ticker_by_symbol(symbol.clone())
                .unwrap();

            let params = PostOrderParams {
                forbid_cookie: false,
                is_dual_side: false,
                leverage: 1,
                take_profit: None,
                stop_loss: None,
                price_match: None,
                ..Default::default()
            };
            let client_id = exchange.create_client_id(None);
            let price = (book_ticker.bid_price * dec!(0.81)).round_dp(5);
            let plan_order = PlanOrder {
                exchange,
                symbol: symbol.clone(),
                side: Side::Sell,
                price: TriggerPrice::ContractPrice(price),
                action: TriggerAction::Market,
                amount: dec!(11),
                position_side: PosSide::Short,
                custom_order_id: Some(client_id),
                ..Default::default()
            };
            // Plan order
            let plan_order = client
                .post_plan_order(plan_order.clone(), Some(params.clone()))
                .await;
            dbg!(&plan_order);
            assert!(plan_order.is_ok());

            // Cancel plan order
            let plan_order = plan_order.unwrap();
            let cancel_order = client.cancel_plan_order(symbol, &plan_order.order_id).await;
            dbg!(&cancel_order);
            assert!(cancel_order.is_ok());
        }
    }

    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_cancel_plan_order() {
        for exchange in EXCHANGES {
            let client = AsyncRestImpl::new(exchange, CONFIG.config(exchange));

            let sync_client = CONFIG.rest(exchange);
            let symbol = Symbol::new("PEPE");

            let book_ticker = sync_client
                .get_book_ticker_by_symbol(symbol.clone())
                .unwrap();

            let is_dual_side = sync_client.is_dual_side().unwrap();
            let params = PostOrderParams {
                forbid_cookie: false,
                is_dual_side,
                leverage: 1,
                take_profit: None,
                stop_loss: None,
                price_match: None,
                ..Default::default()
            };
            let client_id = exchange.create_client_id(None);
            let plan_order = PlanOrder {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: TriggerPrice::MarkPrice(book_ticker.bid_price * dec!(0.8)),
                action: TriggerAction::Market,
                amount: dec!(1356617),
                position_side: PosSide::Long,
                custom_order_id: Some(client_id.clone()),
                ..Default::default()
            };
            // Plan order
            let plan_order = client
                .post_plan_order(plan_order.clone(), Some(params.clone()))
                .await;
            dbg!(&plan_order);
            assert!(plan_order.is_ok());

            sleep(Duration::from_secs(10)).await;

            // Cancel plan order
            let plan_order = plan_order.unwrap();
            let cancel_order = client.cancel_plan_order(symbol, &plan_order.order_id).await;
            dbg!(&cancel_order);
            assert!(cancel_order.is_ok());
        }
    }
}

#[cfg(test)]
mod spot {
    use crate::config::CONFIG;
    use ex_core::*;
    use rust_decimal::Decimal;

    const EXCHANGES: [Exchange; 1] = [Exchange::BitgetSpot];

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_post_order() {
        for exchange in EXCHANGES {
            let client = CONFIG.rest(exchange);

            let symbol = Symbol::new("BTC");

            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            let market = client.get_market_by_symbol(symbol.clone()).unwrap();
            assert!(!market.min_qty.is_zero());

            // 模拟盘张数和真实盘张数换算不一样，所以数量需要乘以10，所以这里 amount: Decimal::new(1, 2)，小数位为2
            let order = Order {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: Some(book_ticker.bid_price),
                amount: market.min_qty * Decimal::TEN,
                typ: OrderType::Market,
                time_in_force: TimeInForce::IOC,
                position_side: PosSide::Long,
                ..Default::default()
            };
            // Market order
            let market_order = client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&market_order);
            assert!(market_order.is_ok());
            // Limit order
            let limit_order = client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&limit_order);
            assert!(limit_order.is_ok());
            // Post only
            let post_only_order =
                client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&post_only_order);
            assert!(post_only_order.is_ok());
            // FOK
            let fok_order = client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&fok_order);
            assert!(fok_order.is_ok());
            // IOC
            let ioc_order = client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&ioc_order);
            assert!(ioc_order.is_ok());
        }
    }
}

#[cfg(test)]
mod test_okx {
    use crate::config::CONFIG;
    use exchanges::base::*;
    use rust_decimal::Decimal;
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    pub async fn test_post_order_async() {
        let config = ExConfig {
            key: "".to_string(),
            secret: "".to_string(),
            passphrase: "".to_string(),
            ..Default::default()
        };
        let client = OkxAsyncRest::new(Exchange::OkxSwap, config);
        let order = Order {
            exchange: Exchange::OkxSwap,
            symbol: Symbol::new("WLD"),
            side: Side::Buy,
            price: None,
            amount: Decimal::new(7, 0),
            typ: OrderType::Market,
            time_in_force: TimeInForce::IOC,
            position_side: PosSide::Long,
            reduce_only: true,
            ..Default::default()
        };
        let params = PostOrderParams {
            is_dual_side: true,
            is_cross: false,
            ..Default::default()
        };
        // Market order
        let market_order = client
            .post_order(order.clone(), Some(params))
            .await
            .unwrap();
        dbg!(&market_order);
    }
    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_okx_post_order() {
        for exchange in [Exchange::OkxSpot, Exchange::OkxSwap] {
            assert!(CONFIG.config(exchange).is_testnet);
            let client = CONFIG.rest(exchange);

            let symbol = Symbol::new("BTC");

            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            // 模拟盘张数和真实盘张数换算不一样，所以数量需要乘以10
            let mut order = Order {
                exchange,
                symbol: Symbol::new("BTC"),
                side: Side::Buy,
                price: Some(book_ticker.bid_price),
                amount: dec!(0.01),
                typ: OrderType::Market,
                time_in_force: TimeInForce::IOC,
                position_side: PosSide::Long,
                ..Default::default()
            };
            // Market order
            let market_order = client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&market_order);
            assert!(market_order.is_ok());
            // Limit order
            order.typ = OrderType::Limit;
            let limit_order = client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&limit_order);
            assert!(limit_order.is_ok());
            // Post only
            order.typ = OrderType::Limit;
            order.time_in_force = TimeInForce::MakerOnly;
            let post_only_order =
                client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&post_only_order);
            assert!(post_only_order.is_ok());
            // FOK
            order.time_in_force = TimeInForce::FOK;
            let fok_order = client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&fok_order);
            assert!(fok_order.is_ok());
            // IOC
            order.typ = OrderType::Limit;
            order.time_in_force = TimeInForce::IOC;
            let ioc_order = client.post_order(order.clone(), Some(PostOrderParams::default()));
            dbg!(&ioc_order);
            assert!(ioc_order.is_ok());
        }
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_okx_get_order_by_id() {
        for exchange in [Exchange::OkxSpot, Exchange::OkxSwap] {
            assert!(CONFIG.config(exchange).is_testnet);
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("SOL");

            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();
            let market = client.get_market_by_symbol(symbol.clone()).unwrap();
            assert!(!market.min_qty.is_zero());

            // 模拟盘张数和真实盘张数换算不一样，所以数量需要乘以10，所以这里 amount: Decimal::new(1, 2)，小数位为2
            let order = Order {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: Some(book_ticker.bid_price),
                amount: market.min_qty * Decimal::TEN,
                typ: OrderType::Market,
                time_in_force: TimeInForce::IOC,
                position_side: PosSide::Long,
                ..Default::default()
            };
            // Market order
            let market_order = client
                .post_order(order.clone(), Some(PostOrderParams::default()))
                .unwrap();
            let order_id = market_order.order_id;
            let order = client.get_order_by_id(symbol, &order_id);
            dbg!(&order);
            assert!(order.is_ok());
        }
    }
}

#[cfg(test)]
mod bitget {

    mod swap {
        use crate::config::CONFIG;
        use ex_core::*;
        use std::{ops::Sub, thread::sleep};

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_post_order() {
            let exchange = Exchange::BitgetSwap;
            assert!(CONFIG.config(exchange).is_testnet);
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::default();

            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            let is_dual_side = client.is_dual_side().unwrap();
            let params = PostOrderParams {
                forbid_cookie: false,
                is_dual_side,
                leverage: 1,
                take_profit: None,
                stop_loss: None,
                price_match: None,
                ..Default::default()
            };
            let client_id = exchange.create_client_id(None);
            let mut order = Order {
                exchange,
                symbol,
                side: Side::Buy,
                price: Some(book_ticker.bid_price),
                amount: dec!(0.001),
                typ: OrderType::Market,
                time_in_force: TimeInForce::IOC,
                position_side: PosSide::Long,
                custom_order_id: Some(client_id.clone()),
                ..Default::default()
            };
            // Market order
            let market_order = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_order);
            assert!(market_order.is_ok());
            assert_eq!(client_id, market_order.unwrap().custom_order_id.unwrap());
            order.custom_order_id = None;

            // Market 平仓
            order.side = Side::Sell;
            let market_close_order = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_close_order);
            assert!(market_close_order.is_ok());

            // Market short order short
            order.side = Side::Sell;
            order.position_side = PosSide::Short;
            let market_order_short = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_order_short);
            assert!(market_order_short.is_ok());
            sleep(Duration::from_millis(500));

            // Market short 平仓
            order.side = Side::Buy;
            let market_close_order = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_close_order);
            assert!(market_close_order.is_ok());

            // Limit Gtc order
            order.typ = OrderType::Limit;
            order.side = Side::Buy;
            order.position_side = PosSide::Long;
            order.time_in_force = TimeInForce::GTC;
            let limit_gtc_order = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&limit_gtc_order);
            assert!(limit_gtc_order.is_ok());

            // Limit IOC order
            order.time_in_force = TimeInForce::IOC;
            let limit_ioc_order = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&limit_ioc_order);
            assert!(limit_ioc_order.is_ok());

            // Limit FOK order
            order.time_in_force = TimeInForce::FOK;
            let limit_fok_order = client.post_order(order.clone(), Some(params));
            dbg!(&limit_fok_order);
            assert!(limit_fok_order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_post_order_trigger() {
            let exchange = Exchange::BitgetSwap;
            assert!(CONFIG.config(exchange).is_testnet);
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::default();

            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            let is_dual_side = client.is_dual_side().unwrap();
            let price = book_ticker.bid_price;
            let stop_price = price - dec!(50);

            let mut params = PostOrderParams {
                forbid_cookie: false,
                is_dual_side,
                leverage: 1,
                take_profit: Some(CloseTrigger {
                    trigger_price: TriggerPrice::MarkPrice(price + dec!(1000)),
                    trigger_action: TriggerAction::Market,
                }),
                stop_loss: Some(CloseTrigger {
                    trigger_price: TriggerPrice::ContractPrice(stop_price),
                    trigger_action: TriggerAction::Limit(stop_price),
                }),
                price_match: None,
                ..Default::default()
            };
            let client_id = exchange.create_client_id(None);
            let mut order = Order {
                exchange,
                symbol,
                side: Side::Buy,
                price: Some(price),
                amount: dec!(0.001),
                typ: OrderType::Market,
                time_in_force: TimeInForce::IOC,
                position_side: PosSide::Long,
                custom_order_id: Some(client_id.clone()),
                ..Default::default()
            };
            // order
            let market_order = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_order);
            assert!(market_order.is_ok());
            assert_eq!(client_id, market_order.unwrap().custom_order_id.unwrap());
            order.custom_order_id = None;

            // Short order
            order.side = Side::Sell;
            order.position_side = PosSide::Short;
            params.take_profit = Some(CloseTrigger {
                trigger_price: TriggerPrice::MarkPrice(price - dec!(1000)),
                trigger_action: TriggerAction::Market,
            });
            let stop_price = price + dec!(1000);
            params.stop_loss = Some(CloseTrigger {
                trigger_price: TriggerPrice::ContractPrice(stop_price),
                trigger_action: TriggerAction::Limit(stop_price),
            });
            let market_order_short = client.post_order(order.clone(), Some(params.clone()));
            dbg!(&market_order_short);
            assert!(market_order_short.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_order_by_id() {
            let exchange = Exchange::BitgetSwap;
            assert!(CONFIG.config(exchange).is_testnet);
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::default();
            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            let order = Order {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: Some(book_ticker.bid_price),
                amount: dec!(0.001),
                typ: OrderType::Market,
                time_in_force: TimeInForce::IOC,
                position_side: PosSide::Long,
                ..Default::default()
            };
            // Market order
            let market_order = client
                .post_order(order.clone(), Some(PostOrderParams::default()))
                .unwrap();
            let order_id = market_order.order_id;
            let order = client.get_order_by_id(symbol, &order_id);
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_open_orders_by_symbol() {
            let exchange = Exchange::BitgetSwap;
            assert!(CONFIG.config(exchange).is_testnet);
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("BTC");

            let orders = client.get_open_orders_by_symbol(symbol);
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_get_open_orders() {
            let exchange = Exchange::BitgetSwap;
            assert!(CONFIG.config(exchange).is_testnet);
            let client = CONFIG.rest(exchange);

            let orders = client.get_open_orders();
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_cancel_order() {
            let exchange = Exchange::BitgetSwap;
            assert!(CONFIG.config(exchange).is_testnet);
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::default();

            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            let order = Order {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: Some(book_ticker.bid_price.sub(dec!(500))),
                amount: dec!(0.001),
                typ: OrderType::Limit,
                time_in_force: TimeInForce::GTC,
                position_side: PosSide::Long,
                ..Default::default()
            };

            // Limit order
            let market_order = client
                .post_order(order.clone(), Some(PostOrderParams::default()))
                .unwrap();
            let order_id = market_order.order_id;

            client.cancel_order(symbol, &order_id).unwrap();
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitget_amend_order() {
            let exchange = Exchange::BitgetSwap;
            assert!(CONFIG.config(exchange).is_testnet);
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::default();
            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            let order = Order {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: Some(book_ticker.bid_price.sub(dec!(5000))),
                amount: dec!(0.001),
                typ: OrderType::Limit,
                time_in_force: TimeInForce::GTC,
                position_side: PosSide::Long,
                ..Default::default()
            };

            // Limit order
            let mut order = client
                .post_order(order.clone(), Some(PostOrderParams::default()))
                .unwrap();
            order.amount = dec!(0.002);
            // order.custom_order_id = Some(time_ms().to_string());
            dbg!(&order.order_id);

            client.amend_order(&order).unwrap();
        }
    }
}

mod huobi {
    mod swap {
        use crate::config::CONFIG;
        use ex_core::{Order, OrderBase, OrderType, PosSide, PostOrderParams, Side, TimeInForce};
        use exchanges::base::{Exchange, MarketBase, Symbol};
        use huobi::HuobiSwapRest;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_get_order_by_id() {
            let exchange: Exchange = Exchange::HuobiSwap;
            let client = HuobiSwapRest::new(CONFIG.config(exchange));
            let symbol = Symbol::new("BTC");

            let book_ticker = client.get_book_ticker_by_symbol(symbol.clone()).unwrap();

            let price = book_ticker.bid_price;
            dbg!(&price);
            let order = client
                .post_order(
                    Order {
                        exchange,
                        symbol: symbol.clone(),
                        side: Side::Buy,
                        price: Some(price),
                        amount: dec!(0.001),
                        typ: OrderType::Limit,
                        time_in_force: TimeInForce::GTC,
                        position_side: PosSide::Long,
                        ..Default::default()
                    },
                    Some(PostOrderParams::default()),
                )
                .unwrap();
            // Market order
            let market_order = client
                .post_order(order.clone(), Some(PostOrderParams::default()))
                .unwrap();
            let order_id = market_order.order_id;
            let order = client.get_order_by_id(symbol, &order_id);
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_get_open_orders_by_symbol() {
            let exchange: Exchange = Exchange::HuobiSwap;
            let client = HuobiSwapRest::new(CONFIG.config(exchange));
            let symbol = Symbol::new("BTC");

            let orders = client.get_open_orders_by_symbol(symbol);
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_get_open_orders() {
            let exchange: Exchange = Exchange::HuobiSwap;
            let client = HuobiSwapRest::new(CONFIG.config(exchange));

            let orders = client.get_open_orders();
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_post_order() {
            let exchange: Exchange = Exchange::HuobiSwap;
            let client = HuobiSwapRest::new(CONFIG.config(exchange));
            let symbol = Symbol::new("BTC");

            let order = client.post_order(
                Order {
                    exchange,
                    symbol: symbol.clone(),
                    side: Side::Buy,
                    price: Some(dec!(60000)),
                    amount: dec!(0.001),
                    typ: OrderType::Limit,
                    time_in_force: TimeInForce::GTC,
                    position_side: PosSide::Long,
                    ..Default::default()
                },
                Some(PostOrderParams {
                    leverage: 200,
                    ..Default::default()
                }),
            );
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_cancel_order() {
            let exchange: Exchange = Exchange::HuobiSwap;
            let client = HuobiSwapRest::new(CONFIG.config(exchange));
            let symbol = Symbol::new("BTC");

            let order_id = "1214986066581929985";

            client.cancel_order(symbol, order_id).unwrap();
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_get_user_trades() {
            let exchange: Exchange = Exchange::HuobiSwap;
            let client = HuobiSwapRest::new(CONFIG.config(exchange));
            let symbol = Symbol::new("BTC");

            let trades = client.get_user_trades(None, None, symbol, None);
            dbg!(&trades);
            assert!(trades.is_ok());
        }
    }

    mod spot {
        use ex_core::{
            Exchange, Order, OrderBase, OrderType, PosSide, PostOrderParams, Side, Symbol,
            TimeInForce,
        };
        use huobi::HuobiSpotRest;

        use crate::config::CONFIG;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_get_order_by_id() {
            let exchange: Exchange = Exchange::HuobiSpot;
            let client = HuobiSpotRest::new(CONFIG.config(exchange));
            let symbol = Symbol::new("USDC");

            let order_id = "1020874643084124";
            let order = client.get_order_by_id(symbol, order_id);
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_get_open_orders_by_symbol() {
            let exchange: Exchange = Exchange::HuobiSpot;
            let client = HuobiSpotRest::new(CONFIG.config(exchange));
            let symbol = Symbol::new("USDC");

            let orders = client.get_open_orders_by_symbol(symbol);
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_get_open_orders() {
            let exchange: Exchange = Exchange::HuobiSpot;
            let client = HuobiSpotRest::new(CONFIG.config(exchange));

            let orders = client.get_open_orders();
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_post_order() {
            let exchange: Exchange = Exchange::HuobiSpot;
            let client = HuobiSpotRest::new(CONFIG.config(exchange));
            let symbol = Symbol::new("USDC");

            let order = Order {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: Some(dec!(0.98)),
                amount: dec!(11),
                typ: OrderType::Limit,
                time_in_force: TimeInForce::GTC,
                position_side: PosSide::Long,
                ..Default::default()
            };
            let order = client.post_order(order, Some(PostOrderParams::default()));
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_cancel_order() {
            let exchange: Exchange = Exchange::HuobiSpot;
            let client = HuobiSpotRest::new(CONFIG.config(exchange));

            let symbol = Symbol::new("USDC");

            let order = Order {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: Some(dec!(0.98)),
                amount: dec!(11),
                typ: OrderType::Limit,
                time_in_force: TimeInForce::GTC,
                position_side: PosSide::Long,
                ..Default::default()
            };
            let order = client.post_order(order, None).unwrap();

            client.cancel_order(symbol, &order.order_id).unwrap();
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_huobi_get_user_trades() {
            let exchange: Exchange = Exchange::HuobiSpot;
            let client = HuobiSpotRest::new(CONFIG.config(exchange));
            let symbol = Symbol::new("USDC");

            let trades = client.get_user_trades(None, None, symbol, None);
            dbg!(&trades);
            assert!(trades.is_ok());
        }
    }
}

mod coinw {
    mod spot {
        use coinw::CoinWRest;
        use ex_core::{Exchange, Order, OrderBase, PostOrderParams, Symbol};

        use crate::config::CONFIG;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_order_by_id() {
            let exchange = Exchange::CoinWSpot;
            let client = CoinWRest::new(CONFIG.config(exchange), Exchange::CoinWSpot);
            let symbol = Symbol::new("BTC");

            let order = client.get_order_by_id(symbol, "1234567890");
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_open_orders_by_symbol() {
            let exchange = Exchange::CoinWSpot;
            let client = CoinWRest::new(CONFIG.config(exchange), Exchange::CoinWSpot);
            let symbol = Symbol::new("BTC");

            let orders = client.get_open_orders_by_symbol(symbol);
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_post_order() {
            let exchange = Exchange::CoinWSpot;
            let client = CoinWRest::new(CONFIG.config(exchange), Exchange::CoinWSpot);
            let symbol = Symbol::new("BTC");

            let order = client.post_order(
                Order {
                    exchange,
                    symbol: symbol.clone(),
                    ..Default::default()
                },
                Some(PostOrderParams::default()),
            );
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_cancel_order() {
            let exchange = Exchange::CoinWSpot;
            let client = CoinWRest::new(CONFIG.config(exchange), Exchange::CoinWSpot);
            let symbol = Symbol::new("BTC");

            client.cancel_order(symbol, "1234567890").unwrap();
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_coinw_get_user_trades() {
            let exchange = Exchange::CoinWSpot;
            let client = CoinWRest::new(CONFIG.config(exchange), Exchange::CoinWSpot);
            let symbol = Symbol::new("BTC");

            let trades = client.get_user_trades(None, None, symbol, None);
            dbg!(&trades);
            assert!(trades.is_ok());
        }
    }
}

mod bitmex {
    mod swap {
        use crate::config::CONFIG;
        use ex_core::{
            Exchange, Order, OrderBase, OrderType, PosSide, PostOrderParams, Side, Symbol,
            TimeInForce,
        };
        use rust_decimal::Decimal;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_post_order() {
            let exchange: Exchange = Exchange::BitmexSwap;
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XBT");

            let order = client.post_order(
                Order {
                    exchange,
                    symbol: symbol.clone(),
                    side: Side::Buy,
                    price: Some(Decimal::ZERO),
                    amount: dec!(0.001),
                    typ: OrderType::Limit,
                    time_in_force: TimeInForce::GTC,
                    position_side: PosSide::Long,
                    ..Default::default()
                },
                Some(PostOrderParams::default()),
            );
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_order_by_id() {
            let exchange: Exchange = Exchange::BitmexSwap;
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XBT");

            let order = client.get_order_by_id(symbol, "1234567890");
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_open_orders_by_symbol() {
            let exchange: Exchange = Exchange::BitmexSwap;
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XBT");

            let orders = client.get_open_orders_by_symbol(symbol);
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_open_orders() {
            let exchange: Exchange = Exchange::BitmexSwap;
            let client = CONFIG.rest(exchange);

            let orders = client.get_open_orders();
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_cancel_order() {
            let exchange: Exchange = Exchange::BitmexSwap;
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XBT");
            let order_id = "123456789012345678901234567890123456";
            let cancel_order = client.cancel_order(symbol, order_id);
            dbg!(&cancel_order);
            assert!(cancel_order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_amend_order() {
            let exchange: Exchange = Exchange::BitmexSwap;
            let client = CONFIG.rest(exchange);
            let symbol: Symbol = Symbol::new("XBT");
            let amend_order = client.amend_order(&Order {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: Some(Decimal::ZERO),
                amount: dec!(0.001),
                typ: OrderType::Limit,
                time_in_force: TimeInForce::GTC,
                position_side: PosSide::Long,
                ..Default::default()
            });
            dbg!(&amend_order);
            assert!(amend_order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_user_trades() {
            let exchange: Exchange = Exchange::BitmexSwap;
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XBT");

            let trades = client.get_user_trades(None, None, symbol, None);
            dbg!(&trades);
            assert!(trades.is_ok());
        }
    }

    mod spot {
        use crate::config::CONFIG;
        use ex_core::{
            Exchange, Order, OrderBase, OrderType, PosSide, PostOrderParams, Side, Symbol,
            TimeInForce,
        };
        use rust_decimal::Decimal;

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_post_order() {
            let exchange: Exchange = Exchange::BitmexSpot;
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XBT");

            let order = client.post_order(
                Order {
                    exchange,
                    symbol: symbol.clone(),
                    side: Side::Buy,
                    price: Some(Decimal::ZERO),
                    amount: dec!(0.001),
                    typ: OrderType::Limit,
                    time_in_force: TimeInForce::GTC,
                    position_side: PosSide::Long,
                    ..Default::default()
                },
                Some(PostOrderParams::default()),
            );
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_order_by_id() {
            let exchange: Exchange = Exchange::BitmexSpot;
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("BTC");

            let order = client.get_order_by_id(symbol, "1234567890");
            dbg!(&order);
            assert!(order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_open_orders_by_symbol() {
            let exchange: Exchange = Exchange::BitmexSpot;
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("BTC");

            let orders = client.get_open_orders_by_symbol(symbol);
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_open_orders() {
            let exchange: Exchange = Exchange::BitmexSpot;
            let client = CONFIG.rest(exchange);

            let orders = client.get_open_orders();
            dbg!(&orders);
            assert!(orders.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_amend_order() {
            let exchange: Exchange = Exchange::BitmexSwap;
            let client = CONFIG.rest(exchange);
            let symbol: Symbol = Symbol::new("XBT");
            let amend_order = client.amend_order(&Order {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: Some(Decimal::ZERO),
                amount: dec!(0.001),
                typ: OrderType::Limit,
                time_in_force: TimeInForce::GTC,
                position_side: PosSide::Long,
                ..Default::default()
            });
            dbg!(&amend_order);
            assert!(amend_order.is_ok());
        }

        #[test]
        #[ignore = "need http proxy and api key"]
        fn test_bitmex_get_user_trades() {
            let exchange: Exchange = Exchange::BitmexSwap;
            let client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XBT");

            let trades = client.get_user_trades(None, None, symbol, None);
            dbg!(&trades);
            assert!(trades.is_ok());
        }
    }
}

mod binance {
    mod async_test {
        mod spot {
            use binance::BnSpotAsyncRest;
            use exchanges::base::*;

            #[tokio::test]
            #[ignore = "need http proxy and api key"]
            async fn test_binance_cancel_order() {
                let exchange = exchanges::base::Exchange::BinanceSpot;
                let client = BnSpotAsyncRest::new(crate::config::CONFIG.config(exchange));
                let symbol = exchanges::base::Symbol::new("BTC");

                // post order
                let order = client
                    .post_order(
                        Order {
                            exchange,
                            symbol: symbol.clone(),
                            side: Side::Buy,
                            price: Some(dec!(66000)),
                            amount: dec!(0.00039),
                            typ: OrderType::Limit,
                            time_in_force: TimeInForce::GTC,
                            position_side: PosSide::Long,
                            ..Default::default()
                        },
                        Some(PostOrderParams::default()),
                    )
                    .await
                    .unwrap();

                // cancel order
                client.cancel_order(symbol, &order.order_id).await.unwrap();
            }
        }

        mod swap {
            use binance::BnSwapAsyncRest;
            use exchanges::base::*;

            #[tokio::test]
            #[ignore = "need http proxy and api key"]
            async fn test_binance_cancel_order() {
                let exchange = exchanges::base::Exchange::BinanceSwap;
                let client = BnSwapAsyncRest::new(crate::config::CONFIG.config(exchange));
                let symbol = exchanges::base::Symbol::new("BTC");

                // post order
                let order = client
                    .post_order(
                        Order {
                            exchange,
                            symbol: symbol.clone(),
                            side: Side::Buy,
                            price: Some(dec!(69000)),
                            amount: dec!(0.01),
                            typ: OrderType::Limit,
                            time_in_force: TimeInForce::GTC,
                            position_side: PosSide::Long,
                            ..Default::default()
                        },
                        Some(PostOrderParams::default()),
                    )
                    .await
                    .unwrap();

                // cancel order
                client.cancel_order(symbol, &order.order_id).await.unwrap();
            }

            #[tokio::test]
            #[ignore = "need http proxy and api key"]
            async fn test_binance_get_account() {
                let exchange = exchanges::base::Exchange::BinanceSwap;
                let config = crate::config::CONFIG.config(exchange);
                let client = BnSwapAsyncRest::new(config);
                let account = client.get_account().await.unwrap();
                dbg!(&account);
            }

            #[tokio::test]
            #[ignore = "need http proxy and api key"]
            async fn test_binance_get_position() {
                let exchange = exchanges::base::Exchange::BinanceSwap;
                let config = crate::config::CONFIG.config(exchange);
                let client = BnSwapAsyncRest::new(config);
                let position = client.get_positions().await.unwrap();
                dbg!(&position);
            }
        }
    }

    mod sync {
        mod swap {
            use exchanges::base::*;

            #[test]
            #[ignore = "need http proxy and api key"]
            fn test_binance_cancel_order() {
                let exchange = exchanges::base::Exchange::BinanceSwap;
                let client = BinanceSwapRest::new(crate::config::CONFIG.config(exchange));
                let symbol = exchanges::base::Symbol::new("BTC");

                // post order
                let order = client
                    .post_order(
                        Order {
                            exchange,
                            symbol: symbol.clone(),
                            side: Side::Buy,
                            price: Some(dec!(68000)),
                            amount: dec!(0.001),
                            typ: OrderType::Limit,
                            time_in_force: TimeInForce::GTC,
                            position_side: PosSide::Long,
                            ..Default::default()
                        },
                        Some(PostOrderParams::default()),
                    )
                    .unwrap();

                // cancel order
                client.cancel_order(symbol, &order.order_id).unwrap();
            }
        }
    }
}

mod gate {
    mod async_test {
        mod swap {
            use exchanges::base::*;

            #[tokio::test]
            #[ignore = "need http proxy and api key"]
            async fn test_gate_cancel_order() {
                let exchange = exchanges::base::Exchange::GateSwap;
                let client = GateSwapAsyncRest::new(crate::config::CONFIG.config(exchange));
                let symbol = exchanges::base::Symbol::new("BTC");

                // cancel order
                client.cancel_order(symbol, "3464341793").await.unwrap();
            }
        }
    }

    mod sync {
        mod swap {
            use exchanges::base::*;

            #[test]
            #[ignore = "need http proxy and api key"]
            fn test_gate_get_open_orders_by_symbol() {
                let exchange = Exchange::GateSwap;
                let client =
                    GateSwapRest::new(Exchange::GateSwap, crate::config::CONFIG.config(exchange));
                let symbol = Symbol::new("BTC");

                let orders = client.get_open_orders_by_symbol(symbol);
                dbg!(&orders);
                assert!(orders.is_ok());
            }

            #[test]
            #[ignore = "need http proxy and api key"]
            fn test_gate_post_order() {
                let exchange = exchanges::base::Exchange::GateSwap;
                let client =
                    GateSwapRest::new(Exchange::GateSwap, crate::config::CONFIG.config(exchange));
                let symbol = exchanges::base::Symbol::new("BTC");

                // post order
                let order = client
                    .post_order(
                        Order {
                            exchange,
                            symbol: symbol.clone(),
                            side: Side::Buy,
                            price: Some(dec!(64720)),
                            amount: dec!(0.001),
                            typ: OrderType::Limit,
                            time_in_force: TimeInForce::GTC,
                            position_side: PosSide::Long,
                            ..Default::default()
                        },
                        Some(PostOrderParams::default()),
                    )
                    .unwrap();
                dbg!(&order);

                // cancel order
                client.cancel_order(symbol, &order.order_id).unwrap();
            }

            #[test]
            #[ignore = "need http proxy and api key"]
            fn test_gate_cancel_order() {
                let exchange = exchanges::base::Exchange::GateSwap;
                let client =
                    GateSwapRest::new(Exchange::GateSwap, crate::config::CONFIG.config(exchange));
                let symbol = exchanges::base::Symbol::new("BTC");

                // cancel order
                client.cancel_order(symbol, "3464339402").unwrap();
            }
        }
    }
}

mod coinex {
    mod async_test {
        mod spot {
            use exchanges::base::*;

            #[tokio::test]
            #[ignore = "need http proxy and api key"]
            async fn test_coinex_cancel_order() {
                let exchange = exchanges::base::Exchange::CoinexSpot;
                let client = CeSwapAsyncRest::new(crate::config::CONFIG.config(exchange));
                let symbol = exchanges::base::Symbol::new("BTC");

                // post order
                let order = client
                    .post_order(
                        Order {
                            exchange,
                            symbol: symbol.clone(),
                            side: Side::Buy,
                            price: Some(dec!(66000)),
                            amount: dec!(0.001),
                            typ: OrderType::Limit,
                            time_in_force: TimeInForce::GTC,
                            position_side: PosSide::Long,
                            ..Default::default()
                        },
                        Some(PostOrderParams::default()),
                    )
                    .await
                    .unwrap();

                // cancel order
                client.cancel_order(symbol, &order.order_id).await.unwrap();
            }
        }
    }
}
