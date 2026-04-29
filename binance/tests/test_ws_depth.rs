#![allow(clippy::field_reassign_with_default)]

use binance::{BnSwapAsyncWs, DepthLevel};
use ex_core::{AsyncWs, ExConfig, Subscribe, Symbol};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use ws_tool::frame::OpCode;

#[allow(clippy::field_reassign_with_default)]
async fn run_ws_once(ws: &mut BnSwapAsyncWs, sub: Subscribe, msg_limit: usize) {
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
                    break;
                }
            };

            if data == b"pong" {
                continue;
            }
            match ws.on_msg(data).await {
                Err(e) => eprintln!("on_msg error: {e}"),
                Ok(t) if t.is_some() => {
                    got += 1;
                    if got >= msg_limit {
                        return;
                    }
                }
                Ok(_) => {}
            }
        }

        retry += 1;
        assert!(
            retry <= 8,
            "ws disconnected too many times before enough messages"
        );
    }
}

async fn run_ws_once_until_depth_cb(
    ws: &mut BnSwapAsyncWs,
    sub: Subscribe,
    depth_cb_count: Arc<AtomicUsize>,
    cb_limit: usize,
) {
    let uri = ws.ws_uri();
    let mut retry = 0usize;
    let mut pending_sub = Some(sub);

    while depth_cb_count.load(Ordering::Relaxed) < cb_limit {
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
                    break;
                }
            };

            if data == b"pong" {
                continue;
            }

            let _ = ws.on_msg(data).await;
            if depth_cb_count.load(Ordering::Relaxed) >= cb_limit {
                return;
            }
        }

        retry += 1;
        assert!(
            retry <= 8,
            "ws disconnected too many times before enough callback messages"
        );
    }
}

#[tokio::test]
#[ignore = "hits live Binance futures websocket"]
async fn test_depth_full() {
    let config = ExConfig::default();
    let mut ws = BnSwapAsyncWs::new(config);
    ws.set_depth_level(DepthLevel::Full);

    let mut sub = Subscribe::default();
    sub.symbols = vec![Symbol::new("BTC")];
    sub.depth_cb = Some(Box::new(|order_book| {
        Box::pin(async move {
            println!("Full Depth - Symbol: {:?}", order_book.symbol);
            println!(
                "  asks: {}, bids: {}",
                order_book.asks.len(),
                order_book.bids.len()
            );
            assert!(!order_book.asks.is_empty());
            assert!(!order_book.bids.is_empty());
        })
    }));

    run_ws_once(&mut ws, sub, 3).await;
}

#[tokio::test]
#[ignore = "hits live Binance futures websocket"]
async fn test_depth_level5() {
    let config = ExConfig::default();
    let mut ws = BnSwapAsyncWs::new(config);
    ws.set_depth_level(DepthLevel::Level5);
    let depth_cb_count = Arc::new(AtomicUsize::new(0));

    let mut sub = Subscribe::default();
    sub.symbols = vec![Symbol::new("BTC")];
    let depth_cb_count_for_cb = depth_cb_count.clone();
    sub.depth_cb = Some(Box::new(move |order_book| {
        let depth_cb_count = depth_cb_count_for_cb.clone();
        Box::pin(async move {
            println!("Level 5 Depth - Symbol: {:?}", order_book.symbol);
            println!("  Top 5 Asks:");
            for (idx, (price, qty)) in order_book.asks.iter().take(5).enumerate() {
                println!("    {}. {} @ {}", idx + 1, *price, *qty);
            }
            println!("  Top 5 Bids:");
            for (idx, (price, qty)) in order_book.bids.iter().take(5).enumerate() {
                println!("    {}. {} @ {}", idx + 1, *price, *qty);
            }
            assert!(!order_book.asks.is_empty());
            assert!(!order_book.bids.is_empty());
            depth_cb_count.fetch_add(1, Ordering::Relaxed);
        })
    }));

    run_ws_once_until_depth_cb(&mut ws, sub, depth_cb_count.clone(), 3).await;
    assert!(
        depth_cb_count.load(Ordering::Relaxed) >= 3,
        "depth callback was not triggered enough times"
    );
}

#[tokio::test]
#[ignore = "hits live Binance futures websocket"]
async fn test_depth_level10() {
    let config = ExConfig::default();
    let mut ws = BnSwapAsyncWs::new(config);
    ws.set_depth_level(DepthLevel::Level10);

    let mut sub = Subscribe::default();
    sub.symbols = vec![Symbol::new("BTC")];
    sub.depth_cb = Some(Box::new(|order_book| {
        Box::pin(async move {
            println!("Level 10 Depth - Symbol: {:?}", order_book.symbol);
            println!(
                "  asks: {}, bids: {}",
                order_book.asks.len(),
                order_book.bids.len()
            );
            assert!(!order_book.asks.is_empty());
            assert!(!order_book.bids.is_empty());
        })
    }));

    run_ws_once(&mut ws, sub, 3).await;
}

#[tokio::test]
#[ignore = "hits live Binance futures websocket"]
async fn test_depth_level20() {
    let config = ExConfig::default();
    let mut ws = BnSwapAsyncWs::new(config);
    ws.set_depth_level(DepthLevel::Level20);

    let mut sub = Subscribe::default();
    sub.symbols = vec![Symbol::new("BTC")];
    sub.depth_cb = Some(Box::new(|order_book| {
        Box::pin(async move {
            println!("Level 20 Depth - Symbol: {:?}", order_book.symbol);
            println!(
                "  asks: {}, bids: {}",
                order_book.asks.len(),
                order_book.bids.len()
            );
            assert!(!order_book.asks.is_empty());
            assert!(!order_book.bids.is_empty());
        })
    }));

    run_ws_once(&mut ws, sub, 3).await;
}

#[tokio::test]
#[ignore = "hits live Binance futures websocket"]
async fn test_bookticker() {
    let uri: ws_tool::http::Uri = "wss://fstream.binance.com/public/stream".parse().unwrap();
    let sub_req = r#"{"method":"SUBSCRIBE","params":["btcusdt@bookTicker"],"id":1}"#;

    for _ in 0..8 {
        let (mut r, mut w) = match ex_core::ws_connect_async(&uri, None).await {
            Ok(x) => x,
            Err(_) => continue,
        };

        if w.send(OpCode::Text, sub_req.as_bytes()).await.is_err() {
            continue;
        }

        for _ in 0..60 {
            let (h, data) = match r.receive().await {
                Ok(x) => x,
                Err(_) => break,
            };
            match h.code {
                OpCode::Ping => {
                    let _ = w.send(OpCode::Pong, data).await;
                }
                OpCode::Text => {
                    let text = std::str::from_utf8(data).unwrap_or_default();
                    if text.contains("bookTicker") {
                        println!("bookticker msg: {text}");
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    panic!("no bookticker message received from /public/stream");
}
