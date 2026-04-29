#![allow(clippy::field_reassign_with_default)]

use bitget::BgSwapAsyncRest;
use bitget::{BgSwapAsyncWs, DepthLevel};
use ex_core::{AsyncRest, AsyncWs, ExConfig, Subscribe, Symbol};

#[allow(clippy::field_reassign_with_default)]
async fn run_ws_once(ws: &mut BgSwapAsyncWs, sub: Subscribe, msg_limit: usize) {
    let uri = ws.ws_uri();
    let mut got = 0usize;
    let mut retry = 0usize;
    let mut pending_sub = Some(sub);

    while got < msg_limit {
        let (mut r, mut w) = match ex_core::ws_connect_async(&uri, None).await {
            Ok(x) => x,
            Err(err) => {
                retry += 1;
                assert!(retry <= 8, "ws connect failed too many times: {err}");
                continue;
            }
        };

        let subscribe = pending_sub
            .take()
            .unwrap_or_else(|| ws.take_prev_subscribe_when_reconnect());

        if let Err(err) = ws.subscribe(subscribe, true, &mut r, &mut w).await {
            retry += 1;
            assert!(retry <= 8, "ws subscribe failed too many times: {err}");
            continue;
        }

        loop {
            let data = match r.receive().await {
                Ok((_, data)) => data,
                Err(_) => {
                    // Transient EOF/network reset. Reconnect and continue collecting messages.
                    break;
                }
            };

            if data == b"pong" {
                continue;
            }
            if ws.on_msg(data).await.ok().flatten().is_some() {
                got += 1;
                if got >= msg_limit {
                    return;
                }
            }
        }

        retry += 1;
        assert!(
            retry <= 8,
            "ws disconnected too many times before enough messages"
        );
    }
}

#[tokio::test]
#[ignore]
async fn test_get_market() {
    let client = BgSwapAsyncRest::new(ExConfig::default());
    let markets = client.get_markets().await.unwrap();
    let res = markets.iter().find(|m| m.symbol == Symbol::new("SIREN"));
    println!("res: {:?}", res);
    assert!(!markets.is_empty());
    println!(
        "got {} markets, e.g. {:?}",
        markets.len(),
        markets.first().map(|m| &m.symbol)
    );
}

/// 订阅全量深度数据 (包含增量更新)
#[tokio::test]
#[ignore]
async fn test_depth_full() {
    let config = ExConfig::default();
    let mut ws = BgSwapAsyncWs::new(ex_core::Exchange::BitgetSwap, config);

    // 设置为全量深度级别
    ws.set_depth_level(DepthLevel::Full);

    let mut sub = Subscribe::default();
    sub.symbols = vec![Symbol::new("BTC")];

    // 设置深度回调来接收完整的订单簿更新
    sub.depth_cb = Some(Box::new(|order_book| {
        Box::pin(async move {
            println!("Full Depth - Symbol: {:?}", order_book.symbol);
            println!("  Asks (卖方): {}", order_book.asks.len());
            if let Some((price, qty)) = order_book.asks.first() {
                println!("    最低卖价: {} @ {}", *price, *qty);
            }
            println!("  Bids (买方): {}", order_book.bids.len());
            if let Some((price, qty)) = order_book.bids.first() {
                println!("    最高买价: {} @ {}", *price, *qty);
            }
            println!("  Time: {} ms\n", order_book.time_ms);
        })
    }));

    run_ws_once(&mut ws, sub, 5).await;
}

/// 订阅 1档深度数据
#[tokio::test]
#[ignore]
async fn test_depth_level1() {
    let config = ExConfig::default();
    let mut ws = BgSwapAsyncWs::new(ex_core::Exchange::BitgetSwap, config);

    // 设置为 1档深度级别
    ws.set_depth_level(DepthLevel::Level1);

    let mut sub = Subscribe::default();
    sub.symbols = vec![Symbol::new("BTC")];

    sub.depth_cb = Some(Box::new(|order_book| {
        Box::pin(async move {
            println!("Level 1 Depth - Symbol: {:?}", order_book.symbol);
            println!("  Asks: {:?}", order_book.asks);
            println!("  Bids: {:?}", order_book.bids);
            println!("  Time: {} ms\n", order_book.time_ms);
        })
    }));

    run_ws_once(&mut ws, sub, 5).await;
}

/// 订阅 5档深度数据
#[tokio::test]
#[ignore]
async fn test_depth_level5() {
    let config = ExConfig::default();
    let mut ws = BgSwapAsyncWs::new(ex_core::Exchange::BitgetSwap, config);

    // 设置为 5档深度级别
    ws.set_depth_level(DepthLevel::Level5);

    let mut sub = Subscribe::default();
    sub.symbols = vec![Symbol::new("BTC"), Symbol::new("ETH")];

    sub.depth_cb = Some(Box::new(|order_book| {
        Box::pin(async move {
            println!("Level 5 Depth - Symbol: {:?}", order_book.symbol);
            println!("  Top 5 Asks:");
            for (price, qty) in &order_book.asks {
                println!("    {} @ {}", *price, *qty);
            }
            println!("  Top 5 Bids:");
            for (price, qty) in &order_book.bids {
                println!("    {} @ {}", *price, *qty);
            }
            println!();
        })
    }));

    run_ws_once(&mut ws, sub, 5).await;
}

/// 订阅 50档深度数据
#[tokio::test]
#[ignore]
async fn test_depth_level50() {
    let config = ExConfig::default();
    let mut ws = BgSwapAsyncWs::new(ex_core::Exchange::BitgetSwap, config);

    // 设置为 50档深度级别
    ws.set_depth_level(DepthLevel::Level50);

    let mut sub = Subscribe::default();
    sub.symbols = vec![Symbol::new("BTC")];

    sub.depth_cb = Some(Box::new(|order_book| {
        Box::pin(async move {
            println!("Level 50 Depth - Symbol: {:?}", order_book.symbol);
            println!("  Asks count: {}", order_book.asks.len());
            println!("  Bids count: {}", order_book.bids.len());
            if let Some((price, qty)) = order_book.asks.first() {
                println!("    Best Ask: {} @ {}", *price, *qty);
            }
            if let Some((price, qty)) = order_book.bids.first() {
                println!("    Best Bid: {} @ {}", *price, *qty);
            }
            println!();
        })
    }));

    run_ws_once(&mut ws, sub, 5).await;
}

/// 订阅 BBO (Best Bid Offer/最优买卖价)
#[tokio::test]
#[ignore]
async fn test_get_bbo() {
    let config = ExConfig::default();
    let mut ws = BgSwapAsyncWs::new(ex_core::Exchange::BitgetSwap, config);

    let mut sub = Subscribe::default();
    sub.symbols = vec![Symbol::new("BTC")];

    // 设置书籍代码回调来获取最优买卖价
    sub.book_ticker_cb = Some(ex_core::BooktickerCallback::Async(Box::new(|ticker| {
        Box::pin(async move {
            println!("BookTicker: {:?}", ticker.symbol);
            println!("  Ask: {} @ {}", ticker.ask_price, ticker.ask_qty);
            println!("  Bid: {} @ {}", ticker.bid_price, ticker.bid_qty);
            println!("  Time: {} ms\n", ticker.remote_time_ms);
        })
    })));

    run_ws_once(&mut ws, sub, 5).await;
}
