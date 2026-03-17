use common::Error;
use ex_core::{ExConfig, QuoteCcy, Symbol};
use once_cell::sync::Lazy;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::BybitSpotRest;
use crate::swap::model::{BybitSymbol, CategoryType};
#[derive(Debug, Serialize, Deserialize)]
pub struct BybitTickersData {
    category: CategoryType,
    pub list: Vec<BybitSpotTicker>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BybitSpotTicker {
    pub symbol: BybitSymbol,
    pub bid1_price: Decimal,
    pub bid1_size: Decimal,
    pub ask1_size: Decimal,
    pub ask1_price: Decimal,
    pub prev_price_24h: Decimal,
    pub last_price: Decimal,
    pub price_24h_pcnt: Decimal,
    pub high_price_24h: Decimal,
    pub low_price_24h: Decimal,
    pub turnover_24h: Decimal,
    pub volume_24h: Decimal,
    pub usd_index_price: Option<Decimal>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BybitSpotInstrumentsInfos {
    pub category: CategoryType,
    pub list: Vec<BybitSpotInfo>,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BybitSpotInfo {
    pub symbol: BybitSymbol,
    pub base_coin: String,
    pub quote_coin: QuoteCcy,
    pub status: String,
    pub margin_trading: String,
    pub lot_size_filter: LotSizeFilter,
    pub price_filter: PriceFilter,
    pub risk_parameters: RiskParameters,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LotSizeFilter {
    base_precision: Decimal,
    quote_precision: Decimal,
    min_order_qty: Decimal,
    max_order_qty: Decimal,
    min_order_amt: Decimal,
    max_order_amt: Decimal,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PriceFilter {
    pub tick_size: Decimal,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RiskParameters {
    pub limit_parameter: Decimal,
    pub market_parameter: Decimal,
}
pub static GET_SPOT_INFO: Lazy<ProductInfo> = Lazy::new(|| {
    let exchanges = BybitSpotRest::new(ExConfig::default())
        .get_instruments_spot_info()
        .expect("unknow symbol");
    let mut remote_and_remote: HashMap<BybitSymbol, BybitSpotInfo> = HashMap::new();
    let mut base_and_remote: HashMap<Symbol, BybitSpotInfo> = HashMap::new();
    for item in exchanges {
        remote_and_remote.insert(item.clone().symbol, item.clone());
        base_and_remote.insert(
            Symbol {
                base: item.clone().symbol.base_coin.to_string(),
                quote: item.clone().symbol.quote_coin,
            },
            item.clone(),
        );
    }
    ProductInfo {
        remote_and_remote,
        base_and_remote,
    }
});
pub struct ProductInfo {
    pub remote_and_remote: HashMap<BybitSymbol, BybitSpotInfo>,
    pub base_and_remote: HashMap<Symbol, BybitSpotInfo>, //例如 BTCUSDT:BTC的详细信息,1000PEPEUSDT对应PEPE的详细信息  //例如 BTC:1,PEPE:1000
}
#[derive(Debug, Deserialize, Serialize)]
pub struct SymbolReq {
    pub category: CategoryType,
    pub symbol: BybitSymbol,
}
impl SymbolReq {
    pub fn new(symbol: Symbol) -> Result<Self, Error> {
        let bybit_symbol = match GET_SPOT_INFO.base_and_remote.get(&symbol).cloned() {
            Some(info) => info.symbol,
            None => return Err(Error::new("symbol not found")),
        };
        Ok(Self {
            category: CategoryType::Spot,
            symbol: bybit_symbol,
        })
    }
}
#[derive(Debug, Serialize)]
#[serde(rename = "setHedgingMode")]
pub struct HedgeMode {
    pub set_hedging_mode: String,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct CancelRsp {
    pub order_id: String,
    pub order_link_id: String,
}
