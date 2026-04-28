use hmac::Mac;
use url::form_urlencoded;

/// Sorts pairs by key and form-urlencodes them.
pub fn build_sorted_query(pairs: Vec<(String, String)>) -> String {
    let mut pairs = pairs
        .into_iter()
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .collect::<Vec<_>>();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    let mut ser = form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        ser.append_pair(&k, &v);
    }
    ser.finish()
}

/// HMAC-SHA256 hex(lowercase).
pub fn hmac_sha256_hex(secret: &str, original: &str) -> String {
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(original.as_bytes());
    let bytes = mac.finalize().into_bytes();
    format!("{bytes:02x}")
}

pub fn fixed_header(appkey: &str, timestamp_ms: u64) -> String {
    format!("validate-appkey={appkey}&validate-timestamp={timestamp_ms}")
}

pub fn futures_unencrypted_string_body(appkey: &str, timestamp_ms: u64, endpoint: &str, body: &str) -> String {
    format!("{}#{}#{}", fixed_header(appkey, timestamp_ms), endpoint, body)
}

pub fn futures_unencrypted_string_query(
    appkey: &str,
    timestamp_ms: u64,
    endpoint: &str,
    sorted_query_string: &str,
) -> String {
    format!(
        "{}#{}#{}",
        fixed_header(appkey, timestamp_ms),
        endpoint,
        sorted_query_string
    )
}

pub fn markets_from_symbol_list_json(json: &str) -> Vec<ex_core::Market> {
    #[derive(serde::Deserialize)]
    struct Wrap {
        #[serde(default)]
        error: serde_json::Value,
        #[serde(default)]
        msgInfo: String,
        result: crate::swap::model::SymbolListResult,
        #[serde(rename = "returnCode")]
        return_code: i32,
    }
    let w: Wrap = sonic_rs::from_str(json).unwrap();
    assert_eq!(w.return_code, 0);
    crate::swap::rest::XtSwapRest::markets_from_symbol_infos(w.result.symbols)
}

pub fn book_ticker_from_depth_json(symbol: ex_core::Symbol, json: &str) -> ex_core::BookTicker {
    use rust_decimal::Decimal;
    #[derive(serde::Deserialize)]
    struct DepthResult {
        #[serde(rename = "t")]
        t: u64,
        #[serde(rename = "b")]
        bids: Vec<(String, String)>,
        #[serde(rename = "a")]
        asks: Vec<(String, String)>,
    }
    #[derive(serde::Deserialize)]
    struct Wrap {
        #[serde(rename = "returnCode")]
        return_code: i32,
        result: DepthResult,
    }
    let w: Wrap = sonic_rs::from_str(json).unwrap();
    assert_eq!(w.return_code, 0);
    let bid0 = w.result.bids.first().unwrap();
    let ask0 = w.result.asks.first().unwrap();
    ex_core::BookTicker {
        exchange: ex_core::Exchange::XtSwap,
        symbol,
        bid_price: bid0.0.parse::<Decimal>().unwrap(),
        bid_qty: bid0.1.parse::<Decimal>().unwrap(),
        ask_price: ask0.0.parse::<Decimal>().unwrap(),
        ask_qty: ask0.1.parse::<Decimal>().unwrap(),
        remote_time_ms: w.result.t,
        local_time_ns: 0,
    }
}

pub fn funding_from_funding_rate_json(symbol: ex_core::Symbol, json: &str) -> ex_core::Funding {
    use rust_decimal::Decimal;
    #[derive(serde::Deserialize)]
    struct FundingRate {
        #[serde(rename = "fundingRate")]
        funding_rate: Decimal,
        #[serde(rename = "nextCollectionTime")]
        next_collection_time: u64,
        #[serde(rename = "collectionInternal")]
        collection_internal: u8,
    }
    #[derive(serde::Deserialize)]
    struct Wrap {
        #[serde(rename = "returnCode")]
        return_code: i32,
        result: FundingRate,
    }
    let w: Wrap = sonic_rs::from_str(json).unwrap();
    assert_eq!(w.return_code, 0);
    let next_funding_at = chrono::DateTime::from_timestamp_millis(w.result.next_collection_time as i64)
        .unwrap()
        .naive_utc();
    ex_core::Funding {
        exchange: ex_core::Exchange::XtSwap,
        symbol,
        funding_rate: w.result.funding_rate,
        next_funding_at,
        funding_interval_hours: w.result.collection_internal,
        next_funding_predict: None,
    }
}

pub fn build_create_order_json(order: &ex_core::Order, params: Option<&ex_core::PostOrderParams>) -> String {
    use rust_decimal::prelude::ToPrimitive;
    let amt = order.amount;
    let truncated = amt.trunc();
    assert_eq!(truncated, amt, "origQty must be integer contracts");
    let orig_qty = truncated.to_i64().unwrap();
    let req = crate::swap::rest::XtSwapRest::build_create_order_req(order, params, orig_qty);
    serde_json::to_string(&req).unwrap()
}

pub fn build_update_order_json_for_tpsl(
    order_id: &str,
    price: rust_decimal::Decimal,
    orig_qty: i64,
    order_tif: ex_core::TimeInForce,
    params: &ex_core::PostOrderParams,
) -> Option<String> {
    crate::swap::rest::XtSwapRest::build_update_order_req_for_tpsl(order_id, price, orig_qty, order_tif, params)
        .map(|req| serde_json::to_string(&req).unwrap())
}

