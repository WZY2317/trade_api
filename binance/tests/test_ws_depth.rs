use std::time::Duration;

use ex_core::ws_connect_async;
use ws_tool::frame::OpCode;

#[tokio::test]
#[ignore = "hits live Binance futures websocket"]
async fn test_binance_swap_depth_live() {
    let uri = "wss://fstream.binance.com/stream".parse().unwrap();
    let (mut r, mut w) = ws_connect_async(&uri, None).await.unwrap();
    w.send(
        OpCode::Text,
        br#"{"method":"SUBSCRIBE","params":["btcusdt@depth@100ms"],"id":1}"#,
    )
    .await
    .unwrap();

    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(20) {
        let (_, data) = tokio::time::timeout(Duration::from_secs(10), r.receive())
            .await
            .expect("timed out waiting for live Binance websocket data")
            .expect("failed to receive live Binance websocket data");

        if data == b"pong" {
            continue;
        }

        let json = std::str::from_utf8(data).expect("failed to decode live Binance websocket json");
        if json.contains("\"result\"") {
            continue;
        }

        assert!(json.contains("\"stream\":\"btcusdt@depth@100ms\""));
        assert!(json.contains("\"e\":\"depthUpdate\""));
        assert!(json.contains("\"s\":\"BTCUSDT\""));
        assert!(json.contains("\"b\":[["), "live depth payload has no bids: {json}");
        assert!(json.contains("\"a\":[["), "live depth payload has no asks: {json}");

        println!("live depth payload: {}", json);
        return;
    }

    panic!("timed out waiting for a live Binance depth payload");
}