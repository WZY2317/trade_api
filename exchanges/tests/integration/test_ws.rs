#![allow(deprecated)]
mod async_swap {
    use ex_core::{
        ExConfig, Exchange, ForceOrder, Subscribe, SubscribeDepthLevel, Symbol, WsOperate,
    };
    use exchanges::{base::ws_main_loop, AsyncWebsocket};

    use crate::config::CONFIG;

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
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_force_order() {
        common::init_logger();
        log::info!("test_force_order");
        let f = move |x: ForceOrder| {
            let future = async move {
                log::info!("{:?}", x);
                println!("{:?}", x);
                dbg!(&x);
            };
            Box::pin(future)
        };
        let async_ws = AsyncWebsocket::default();
        async_ws.subscribe_force_order_async(
            vec![Symbol::default(), Symbol::new("TRUMP"), Symbol::new("MEME")],
            f,
        );
        async_ws.run().await;
    }
    #[tokio::test]
    // #[ignore = "need http proxy and api key"]
    async fn test_orderbook() {
        common::init_logger();
        log::info!("test_orderbook");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<u64>();
        let tx_for_cb = tx.clone();
        let f = move |x: ex_core::OrderBook| {
            let tx = tx_for_cb.clone();
            let future = async move {
                // log::info!("{:?}", x);
                println!("{:?}", x);
                dbg!(&x);
                let _ = tx.send(x.time_ms);
            };
            Box::pin(future)
        };
        let config = ExConfig {
            is_unified: true,
            ..Default::default()
        };
        let async_ws = AsyncWebsocket::new(Exchange::BitgetSwap, config);
        async_ws.subscribe_depth_with_level(
            vec![Symbol::default(), Symbol::new("TRUMP")],
            SubscribeDepthLevel::Level5,
            f,
        );
        let run_handle = tokio::spawn(async move {
            async_ws.run().await;
        });

        let recv = tokio::time::timeout(tokio::time::Duration::from_secs(20), rx.recv())
            .await
            .expect("timed out waiting for bitget orderbook callback");

        // Keep one sender alive in this scope so callback not firing reports timeout
        // instead of channel-closed false negative.
        let _tx_guard = tx;
        assert!(
            recv.is_some(),
            "bitget orderbook callback channel closed unexpectedly"
        );
        run_handle.abort();
    }

    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_bitget_uta_books1_frequency() {
        common::init_logger();
        log::info!("test_bitget_uta_books1_frequency");

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<u64>();
        let tx_for_cb = tx.clone();
        let f = move |x: ex_core::OrderBook| {
            let tx = tx_for_cb.clone();
            let future = async move {
                let _ = tx.send(x.time_ms);
            };
            Box::pin(future)
        };

        let config = ExConfig {
            is_unified: true,
            ..Default::default()
        };
        let async_ws = AsyncWebsocket::new(Exchange::BitgetSwap, config);
        async_ws.subscribe_depth_with_level(
            vec![Symbol::new("BTC")],
            SubscribeDepthLevel::Level1,
            f,
        );

        let run_handle = tokio::spawn(async move {
            async_ws.run().await;
        });

        let mut prev_ts: Option<u64> = None;
        let mut deltas_ms = Vec::new();
        let mut recv_count = 0usize;
        let started = std::time::Instant::now();

        while started.elapsed() < tokio::time::Duration::from_secs(20) && deltas_ms.len() < 300 {
            let msg = tokio::time::timeout(tokio::time::Duration::from_secs(3), rx.recv())
                .await
                .expect("timed out waiting for books1 callback")
                .expect("books1 callback channel closed unexpectedly");

            recv_count += 1;
            if let Some(prev) = prev_ts {
                if msg > prev {
                    deltas_ms.push(msg - prev);
                }
            }
            prev_ts = Some(msg);
        }

        run_handle.abort();
        let _tx_guard = tx;

        assert!(
            recv_count >= 50,
            "received too few books1 callbacks: {recv_count}"
        );
        assert!(
            !deltas_ms.is_empty(),
            "failed to collect valid inter-message interval samples"
        );

        deltas_ms.sort_unstable();
        let min = deltas_ms[0];
        let p50 = deltas_ms[deltas_ms.len() / 2];
        let p95 = deltas_ms[deltas_ms.len() * 95 / 100];
        let avg = deltas_ms.iter().sum::<u64>() as f64 / deltas_ms.len() as f64;

        println!(
            "books1 frequency stats: samples={}, recv_count={}, min={}ms, p50={}ms, p95={}ms, avg={:.3}ms",
            deltas_ms.len(), recv_count, min, p50, p95, avg
        );

        // 1ms 频率在真实网络环境会有抖动，这里用宽松阈值做可执行验证。
        assert!(min <= 1, "books1 min interval > 1ms, min={min}ms");
        assert!(p50 <= 5, "books1 median interval too high, p50={p50}ms");
    }

    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_depth() {
        common::init_logger();
        log::info!("test_depth");

        for ex in EXCHANGES.into_iter() {
            let (tx, rx) = tokio::sync::mpsc::channel(10);
            let conf = CONFIG.config(ex);
            tokio::spawn(async move {
                ws_main_loop(ex, conf, rx).await;
            });

            let symbols = vec![Symbol::new("USDC")];

            let subscribe = Subscribe {
                depth_cb: Some(Box::new(|depth| {
                    let future = async move {
                        let mut asks_5 = depth.asks[..5].to_owned();
                        asks_5.reverse();
                        let bids_5 = &depth.bids[..5];
                        println!("asks:",);
                        for ask in asks_5 {
                            println!("\t{:?}", ask);
                        }
                        println!("bids:",);
                        for bid in bids_5 {
                            println!("\t{:?}", bid);
                        }
                        println!("\n\n\n\n\n\n\n",);
                    };

                    Box::pin(future)
                })),
                symbols: symbols.clone(),
                ..Default::default()
            };
            let sub = WsOperate::Subscribe(subscribe);
            tx.send(sub).await.unwrap();
            tokio::time::sleep(tokio::time::Duration::from_secs(12)).await;

            let subscribe = Subscribe {
                depth_cb: None,
                symbols: symbols.clone(),
                ..Default::default()
            };

            let unsub = WsOperate::Unsubscribe(subscribe);
            tx.send(unsub).await.unwrap();
            println!("unsub");
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;
        }
    }
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_bn_single_trade() {
        common::init_logger();
        log::info!("test_trade");
        let ex = Exchange::BinanceSwap;
        let (tx, rx) = tokio::sync::mpsc::channel(10);
        let conf = ExConfig::default();
        tokio::spawn(async move {
            ws_main_loop(ex, conf, rx).await;
        });
        let symbols = vec![Symbol::new("BTC"), Symbol::new("DOGE")];
        let subscribe = Subscribe {
            single_trade_update_cb: Some(ex_core::SingleTradeCallBack::Async(Box::new(|trade| {
                let future = async move {
                    println!("{:?}", trade);
                };

                Box::pin(future)
            }))),
            symbols: symbols.clone(),
            ..Default::default()
        };
        let sub = WsOperate::Subscribe(subscribe);
        tx.send(sub).await.unwrap();
        tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;
    }
    // bookticker
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_bookticker() {
        common::init_logger();
        log::info!("test_bookticker");

        for ex in EXCHANGES.into_iter() {
            let (tx, rx) = tokio::sync::mpsc::channel(10);
            let conf = CONFIG.config(ex);
            dbg!(&conf);
            tokio::spawn(async move {
                ws_main_loop(ex, conf, rx).await;
            });

            let symbols = vec![Symbol::new("USDC")];

            let subscribe = Subscribe {
                book_ticker_cb: Some(ex_core::BooktickerCallback::Async(Box::new(
                    |book_ticker| {
                        let future = async move {
                            log::info!("{:?}", book_ticker);
                        };

                        Box::pin(future)
                    },
                ))),
                symbols: symbols.clone(),
                ..Default::default()
            };
            let sub = WsOperate::Subscribe(subscribe);
            tx.send(sub).await.unwrap();
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;

            let subscribe = Subscribe {
                book_ticker_cb: Some(ex_core::BooktickerCallback::Async(Box::new(
                    |book_ticker| {
                        let future = async move {
                            log::info!("{:?}", book_ticker);
                        };

                        Box::pin(future)
                    },
                ))),
                symbols: symbols.clone(),
                ..Default::default()
            };

            let unsub = WsOperate::Unsubscribe(subscribe);
            tx.send(unsub).await.unwrap();
            println!("unsub");
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;
        }
    }

    // mark price
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_mark_price() {
        common::init_logger();
        log::info!("test_mark_price");

        for ex in EXCHANGES.into_iter() {
            let (tx, rx) = tokio::sync::mpsc::channel(10);
            let conf = CONFIG.config(ex);
            dbg!(&conf);
            tokio::spawn(async move {
                ws_main_loop(ex, conf, rx).await;
            });

            let symbols = vec![Symbol::new("USDC")];

            let subscribe = Subscribe {
                mark_price_cb: Some(Box::new(|mark_price| {
                    let future = async move {
                        log::info!("{:?}", mark_price);
                    };

                    Box::pin(future)
                })),
                symbols: symbols.clone(),
                ..Default::default()
            };
            let sub = WsOperate::Subscribe(subscribe);
            tx.send(sub).await.unwrap();
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;

            let subscribe = Subscribe {
                mark_price_cb: Some(Box::new(|mark_price| {
                    let future = async move {
                        log::info!("{:?}", mark_price);
                    };

                    Box::pin(future)
                })),
                symbols: symbols.clone(),
                ..Default::default()
            };

            let unsub = WsOperate::Unsubscribe(subscribe);
            tx.send(unsub).await.unwrap();
            println!("unsub");
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;
        }
    }

    // funding
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_funding() {
        common::init_logger();
        log::info!("test_funding");

        for ex in EXCHANGES.into_iter() {
            let (tx, rx) = tokio::sync::mpsc::channel(10);
            let conf = CONFIG.config(ex);
            dbg!(&conf);
            tokio::spawn(async move {
                ws_main_loop(ex, conf, rx).await;
            });

            let symbols = vec![Symbol::new("USDC")];

            let subscribe = Subscribe {
                funding_rate_cb: Some(Box::new(|funding_rate| {
                    let future = async move {
                        log::info!("{:?}", funding_rate);
                    };

                    Box::pin(future)
                })),
                symbols: symbols.clone(),
                ..Default::default()
            };
            let sub = WsOperate::Subscribe(subscribe);
            tx.send(sub).await.unwrap();
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;

            let subscribe = Subscribe {
                funding_rate_cb: Some(Box::new(|funding_rate| {
                    let future = async move {
                        log::info!("{:?}", funding_rate);
                    };

                    Box::pin(future)
                })),
                symbols: symbols.clone(),
                ..Default::default()
            };

            let unsub = WsOperate::Unsubscribe(subscribe);
            tx.send(unsub).await.unwrap();
            println!("unsub");
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;
        }
    }

    // position
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_position() {
        common::init_logger();
        log::info!("test_position");

        for ex in EXCHANGES.into_iter() {
            let (tx, rx) = tokio::sync::mpsc::channel(10);
            let conf = CONFIG.config(ex);
            dbg!(&conf);
            tokio::spawn(async move {
                ws_main_loop(ex, conf, rx).await;
            });

            let symbols = vec![Symbol::new("USDC")];

            let subscribe = Subscribe {
                pos_update_cb: Some(Box::new(|position| {
                    let future = async move {
                        log::info!("{:?}", position);
                    };

                    Box::pin(future)
                })),
                symbols: symbols.clone(),
                ..Default::default()
            };
            let sub = WsOperate::Subscribe(subscribe);
            tx.send(sub).await.unwrap();
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;

            let subscribe = Subscribe {
                pos_update_cb: Some(Box::new(|position| {
                    let future = async move {
                        log::info!("{:?}", position);
                    };

                    Box::pin(future)
                })),
                symbols: symbols.clone(),
                ..Default::default()
            };

            let unsub = WsOperate::Unsubscribe(subscribe);
            tx.send(unsub).await.unwrap();
            println!("unsub");
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;
        }
    }

    // order
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_order() {
        common::init_logger();
        log::info!("test_order");

        for ex in EXCHANGES.into_iter() {
            let (tx, rx) = tokio::sync::mpsc::channel(10);
            let conf = CONFIG.config(ex);
            dbg!(&conf);
            tokio::spawn(async move {
                ws_main_loop(ex, conf, rx).await;
            });

            let symbols = vec![Symbol::new("BTC")];

            let subscribe = Subscribe {
                order_update_cb: Some(ex_core::OrderCallback::Async(Box::new(|order| {
                    let future = async move {
                        log::info!("{:?}", order);
                    };

                    Box::pin(future)
                }))),
                symbols: symbols.clone(),
                ..Default::default()
            };
            let sub = WsOperate::Subscribe(subscribe);
            tx.send(sub).await.unwrap();
            tokio::time::sleep(tokio::time::Duration::from_secs(600)).await;

            let subscribe = Subscribe {
                order_update_cb: Some(ex_core::OrderCallback::Async(Box::new(|order| {
                    let future = async move {
                        log::info!("{:?}", order);
                    };

                    Box::pin(future)
                }))),
                symbols: symbols.clone(),
                ..Default::default()
            };

            let unsub = WsOperate::Unsubscribe(subscribe);
            tx.send(unsub).await.unwrap();
            println!("unsub");
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;
        }
    }
}

mod swap_sync {
    use std::thread::sleep;

    use ex_core::Exchange;
    use exchanges::base::*;

    use crate::config::CONFIG;

    const EXCHANGES: [Exchange; 1] = [Exchange::CoinexSwap];
    // const EXCHANGES: [Exchange; 7] = [
    //     Exchange::OkxSwap,
    //     Exchange::BitgetSwap,
    //     Exchange::HuobiSwap,
    //     Exchange::BinanceSwap,
    //     Exchange::BitmexSwap,
    //     Exchange::CoinexSwap,
    //     Exchange::BybitSwap,
    // ];

    // bookticker
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_bookticker() {
        common::init_logger();
        log::info!("test_bookticker");

        for ex in EXCHANGES.into_iter() {
            let (tx, rx) = tokio::sync::mpsc::channel(10);
            let conf = CONFIG.config(ex);
            dbg!(&conf);
            tokio::spawn(async move {
                ws_main_loop(ex, conf, rx).await;
            });

            let symbols = vec![Symbol::new("USDC")];

            let subscribe = Subscribe {
                book_ticker_cb: Some(ex_core::BooktickerCallback::Async(Box::new(
                    |book_ticker| {
                        let future = async move {
                            log::info!("{:?}", book_ticker);
                        };

                        Box::pin(future)
                    },
                ))),
                symbols: symbols.clone(),
                ..Default::default()
            };
            let sub = WsOperate::Subscribe(subscribe);
            tx.send(sub).await.unwrap();
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;

            let subscribe = Subscribe {
                book_ticker_cb: Some(ex_core::BooktickerCallback::Async(Box::new(
                    |book_ticker| {
                        let future = async move {
                            log::info!("{:?}", book_ticker);
                        };

                        Box::pin(future)
                    },
                ))),
                symbols: symbols.clone(),
                ..Default::default()
            };

            let unsub = WsOperate::Unsubscribe(subscribe);
            tx.send(unsub).await.unwrap();
            println!("unsub");
            tokio::time::sleep(tokio::time::Duration::from_secs(6)).await;
        }
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_bookticker_merge() {
        use std::time::Duration;
        use tokio::runtime::Runtime;

        // 初始化日志和运行时环境
        common::init_logger();
        let run = Runtime::new().expect("Failed to create Tokio runtime");

        // 创建交易所的 WebSocket 连接
        let ex = Exchange::BitgetSwap;
        let ws = ex.public_ws_async();
        ws.subscribe_bookticker_sync(
            vec![Symbol::new("BNB")],
            Box::new(|x| {
                log::info!("{x:?}");
            }),
        );
        // 在 Tokio Runtime 上运行异步代码
        run.block_on(async {
            let handle = tokio::spawn(async move {
                log::info!("run");
                ws.run().await;
            });

            // 显式丢弃 JoinHandle
            std::mem::drop(handle);
            // 等待一段时间后结束测试
            tokio::time::sleep(Duration::from_secs(6)).await;
        });
    }

    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_kline_binance() {
        use std::time::Duration;
        use tokio::runtime::Runtime;

        // 初始化日志和运行时环境
        common::init_logger();
        let run = Runtime::new().expect("Failed to create Tokio runtime");

        // 创建交易所的 WebSocket 连接
        let ex = Exchange::BinanceSwap;
        let ws = ex.public_ws_async();

        ws.subscribe_kline_sync(
            "1m".to_string(),
            vec![Symbol::new("BNB")],
            Box::new(|x| {
                log::info!("{x:?}");
            }),
        );
        // 在 Tokio Runtime 上运行异步代码
        run.block_on(async {
            let handle = tokio::spawn(async move {
                log::info!("run");
                ws.run().await;
            });

            // 显式丢弃 JoinHandle
            std::mem::drop(handle);
            // 等待一段时间后结束测试
            tokio::time::sleep(Duration::from_secs(70)).await;
        });
    }
    // mark price
    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_mark_price() {
        common::init_logger();
        log::info!("test_mark_price");

        for ex in EXCHANGES.into_iter() {
            let conf = CONFIG.config(ex);
            let mut ws = ex.new_ws(conf);
            ws.subscribe_mark_price(
                vec![Symbol::new("USDC")],
                Box::new(|x| {
                    log::info!("{x:?}");
                }),
            );
            std::thread::spawn(move || {
                ws.run(Box::new(|_| {}));
            });
            sleep(std::time::Duration::from_secs(6));
        }
    }

    // funding
    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_funding() {
        common::init_logger();
        log::info!("test_funding");

        for ex in EXCHANGES.into_iter() {
            let conf = CONFIG.config(ex);
            let mut ws = ex.new_ws(conf);
            ws.subscribe_funding(
                vec![Symbol::new("USDC")],
                Box::new(|x| {
                    log::info!("{x:?}");
                }),
            );
            std::thread::spawn(move || {
                ws.run(Box::new(|_| {}));
            });
            sleep(std::time::Duration::from_secs(6));
        }
    }

    // position
    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_position() {
        common::init_logger();
        log::info!("test_position");

        for ex in EXCHANGES.into_iter() {
            let conf = CONFIG.config(ex);
            let mut ws = ex.new_ws(conf);
            ws.subscribe_position(
                vec![Symbol::new("USDC")],
                Box::new(|x| {
                    log::info!("{x:?}");
                }),
            );
            std::thread::spawn(move || {
                ws.run(Box::new(|_| {}));
            });
            sleep(std::time::Duration::from_secs(6));
        }
    }

    // order
    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_order() {
        common::init_logger();
        log::info!("test_order");

        for ex in EXCHANGES.into_iter() {
            let conf = CONFIG.config(ex);
            let mut ws = ex.new_ws(conf);
            ws.subscribe_order(
                vec![Symbol::new("DOGE")],
                Box::new(|x| {
                    log::info!("{x:?}");
                }),
            );
            std::thread::spawn(move || {
                ws.run(Box::new(|_| {}));
            });
            sleep(std::time::Duration::from_secs(6000));
        }
    }

    // trade
    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_trade() {
        common::init_logger();
        log::info!("test_trade");

        for ex in EXCHANGES.into_iter() {
            let conf = CONFIG.config(ex);
            let mut ws = ex.new_ws(conf);
            ws.subscribe_trades(
                vec![Symbol::new("USDC")],
                Box::new(|x| {
                    log::info!("{x:?}");
                }),
            );
            std::thread::spawn(move || {
                ws.run(Box::new(|_| {}));
            });
            sleep(std::time::Duration::from_secs(6));
        }
    }

    // account
    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_account() {
        common::init_logger();
        log::info!("test_account");

        for ex in EXCHANGES.into_iter() {
            let conf = CONFIG.config(ex);
            let mut ws = ex.new_ws(conf);
            ws.subscribe_account(Box::new(|x| {
                log::info!("{x:?}");
            }));
            std::thread::spawn(move || {
                ws.run(Box::new(|_| {}));
            });
            sleep(std::time::Duration::from_secs(6));
        }
    }

    // execution
    #[test]
    #[ignore = "need http proxy and api key"]
    fn test_execution() {
        common::init_logger();
        log::info!("test_execution");

        for ex in EXCHANGES.into_iter() {
            let conf = CONFIG.config(ex);
            let mut ws = ex.new_ws(conf);
            ws.subscribe_execution(
                vec![Symbol::new("USDC")],
                Box::new(|x| {
                    log::info!("{x:?}");
                }),
            );
            std::thread::spawn(move || {
                ws.run(Box::new(|_| {}));
            });
            sleep(std::time::Duration::from_secs(6));
        }
    }

    // plan order
    #[tokio::test]
    #[ignore = "need http proxy and api key"]
    async fn test_plan_order() {
        common::init_logger();
        log::info!("test_plan_order");

        for exchange in EXCHANGES.into_iter() {
            let conf = CONFIG.config(exchange);
            let mut ws = exchange.new_ws(conf);
            ws.subscribe_plan_order(
                vec![Symbol::new("SHIBI")],
                Box::new(|x| {
                    log::info!("{x:?}");
                }),
            );
            ws.subscribe_order(
                vec![Symbol::new("XRP")],
                Box::new(|x| {
                    log::info!("{x:?}");
                }),
            );
            std::thread::spawn(move || {
                ws.run(Box::new(|_| {}));
            });
            let client = AsyncRestImpl::new(exchange, CONFIG.config(exchange));

            let sync_client = CONFIG.rest(exchange);
            let symbol = Symbol::new("XRP");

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
            // let price = (book_ticker.bid_price * dec!(0.81)).round_dp(5);
            let plan_order = PlanOrder {
                exchange,
                symbol: symbol.clone(),
                side: Side::Buy,
                price: TriggerPrice::ContractPrice(
                    (book_ticker.bid_price * dec!(0.9999)).round_dp(8),
                ),
                action: TriggerAction::Market,
                amount: dec!(10),
                position_side: PosSide::Long,
                custom_order_id: Some(client_id),
                ..Default::default()
            };
            // Plan order
            let plan_order = client
                .post_plan_order(plan_order.clone(), Some(params.clone()))
                .await;
            dbg!(&plan_order);
            assert!(plan_order.is_ok());

            // // Cancel plan order
            // let plan_order = plan_order.unwrap();
            // let cancel_order = client.cancel_plan_order(symbol, &plan_order.order_id).await;
            // dbg!(&cancel_order);
            // assert!(cancel_order.is_ok());
            sleep(std::time::Duration::from_secs(300));
        }
    }
}
