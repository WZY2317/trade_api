use ex_core::{CloseTrigger, Order, OrderType, PosSide, PostOrderParams, Side, Symbol, TimeInForce, TriggerAction, TriggerPrice};
use rust_decimal_macros::dec;

use xt::test_support::{build_create_order_json, build_update_order_json_for_tpsl, markets_from_symbol_list_json};

#[test]
fn test_markets_from_symbol_list_json_filters_and_maps_fields() {
    // Minimal sample based on XT futures "symbol/list" response shape.
    let json = r#"
    {
      "error": null,
      "msgInfo":"",
      "result":{
        "time":0,
        "version":"x",
        "symbols":[
          {
            "baseCoin":"BTC",
            "quoteCoin":"USDT",
            "symbol":"btc_usdt",
            "tradeSwitch":true,
            "isOpenApi":true,
            "contractSize":"0.0001",
            "pricePrecision":2,
            "quantityPrecision":0,
            "minNotional":1,
            "maxNotional":100000,
            "minQty":1,
            "minStepPrice":0.5
          },
          {
            "baseCoin":"ETH",
            "quoteCoin":"USDT",
            "symbol":"eth_usdt",
            "tradeSwitch":false,
            "isOpenApi":true,
            "contractSize":"0.01",
            "pricePrecision":2,
            "quantityPrecision":0,
            "minNotional":1,
            "maxNotional":100000,
            "minQty":1,
            "minStepPrice":0.01
          }
        ]
      },
      "returnCode":0
    }"#;

    let markets = markets_from_symbol_list_json(json);
    assert_eq!(markets.len(), 1);
    let m = &markets[0];
    assert_eq!(m.symbol.base, "BTC");
    assert_eq!(m.symbol.quote.to_string(), "USDT");
    assert_eq!(m.tick_size, dec!(0.5));
    assert_eq!(m.min_qty, dec!(1));
    assert_eq!(m.price_precision, 2);
    assert_eq!(m.amount_precision, 0);
}

#[test]
fn test_build_create_order_json_includes_basic_fields_and_tpsl_triggers() {
    let order = Order {
        exchange: ex_core::Exchange::XtSwap,
        symbol: Symbol::new("BTC"),
        side: Side::Buy,
        typ: OrderType::Limit,
        time_in_force: TimeInForce::GTC,
        price: Some(dec!(100)),
        amount: dec!(10), // contracts must be integer
        position_side: PosSide::Long,
        custom_order_id: Some("XT_TEST_1".to_string()),
        ..Default::default()
    };

    let params = PostOrderParams {
        take_profit: Some(CloseTrigger {
            trigger_price: TriggerPrice::MarkPrice(dec!(120)),
            trigger_action: TriggerAction::Market,
        }),
        stop_loss: Some(CloseTrigger {
            trigger_price: TriggerPrice::ContractPrice(dec!(90)),
            trigger_action: TriggerAction::Market,
        }),
        ..Default::default()
    };

    let json = build_create_order_json(&order, Some(&params));
    // camelCase field names
    assert!(json.contains(r#""clientOrderId":"XT_TEST_1""#));
    assert!(json.contains(r#""symbol":"btc_usdt""#));
    assert!(json.contains(r#""orderSide":"BUY""#));
    assert!(json.contains(r#""orderType":"LIMIT""#));
    assert!(json.contains(r#""origQty":10"#));
    assert!(json.contains(r#""price":"100""#) || json.contains(r#""price":100"#));
    assert!(json.contains(r#""timeInForce":"GTC""#));
    assert!(json.contains(r#""positionSide":"LONG""#));
    assert!(json.contains(r#""triggerProfitPrice":"120""#) || json.contains(r#""triggerProfitPrice":120"#));
    assert!(json.contains(r#""triggerStopPrice":"90""#) || json.contains(r#""triggerStopPrice":90"#));
}

#[test]
fn test_build_update_order_json_for_tpsl_maps_delegate_fields() {
    let params = PostOrderParams {
        take_profit: Some(CloseTrigger {
            trigger_price: TriggerPrice::MarkPrice(dec!(120)),
            trigger_action: TriggerAction::Limit(dec!(119)),
        }),
        stop_loss: Some(CloseTrigger {
            trigger_price: TriggerPrice::ContractPrice(dec!(90)),
            trigger_action: TriggerAction::Market,
        }),
        ..Default::default()
    };

    let json = build_update_order_json_for_tpsl(
        "123",
        dec!(100),
        10,
        TimeInForce::GTC,
        &params,
    )
    .expect("should build update req");

    assert!(json.contains(r#""orderId":"123""#));
    assert!(json.contains(r#""triggerProfitPrice":"120""#) || json.contains(r#""triggerProfitPrice":120"#));
    assert!(json.contains(r#""triggerStopPrice":"90""#) || json.contains(r#""triggerStopPrice":90"#));
    // MarkPrice -> MARK_PRICE or ContractPrice -> LATEST_PRICE
    assert!(
        json.contains(r#""triggerPriceType":"MARK_PRICE""#)
            || json.contains(r#""triggerPriceType":"LATEST_PRICE""#)
    );
    // TP limit delegate
    assert!(json.contains(r#""profitDelegateOrderType":"LIMIT""#));
    assert!(json.contains(r#""profitDelegatePrice":"119""#) || json.contains(r#""profitDelegatePrice":119"#));
    // SL market delegate
    assert!(json.contains(r#""stopDelegateOrderType":"MARKET""#));
}

