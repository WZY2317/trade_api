use exchanges::base::ExConfig;
use exchanges::base::*;
use once_cell::sync::Lazy;
use serde::Deserialize;
use std::{collections::HashMap, path::Path};

#[derive(Deserialize)]
#[allow(dead_code)]
pub struct Config {
    pub gate: ExConfig,
    pub binance: ExConfig,
    pub okx: ExConfig,
    pub dydx: ExConfig,
    pub bitget: ExConfig,
    pub coinex: ExConfig,
    pub kucoin: ExConfig,
    pub huobi: ExConfig,
    pub coinw: ExConfig,
    pub bitmex: ExConfig,
    #[serde(flatten)]
    pub other: HashMap<String, ExConfig>,
}

impl Config {
    #[allow(dead_code)]
    pub fn rest(&self, ex: Exchange) -> Rest {
        Rest::new(ex, self.config(ex))
    }

    #[allow(dead_code)]
    pub fn async_rest(&self, ex: Exchange) -> AsyncRestImpl {
        AsyncRestImpl::new(ex, self.config(ex))
    }
    #[allow(dead_code)]
    pub fn config(&self, ex: Exchange) -> ExConfig {
        match ex {
            Exchange::BinanceSwap => self.binance.clone(),
            Exchange::BinanceSpot => self.binance.clone(),
            Exchange::GateSwap => self.gate.clone(),
            Exchange::OkxSwap | Exchange::OkxSpot => self.okx.clone(),
            Exchange::DydxSwap => self.dydx.clone(),
            Exchange::BitgetSwap | Exchange::BitgetSpot => self.bitget.clone(),
            Exchange::CoinexSwap | Exchange::CoinexSpot => self.coinex.clone(),
            Exchange::KucoinSwap | Exchange::KucoinSpot => self.kucoin.clone(),
            Exchange::HuobiSpot | Exchange::HuobiSwap => self.huobi.clone(),
            Exchange::CoinWSpot => self.coinw.clone(),
            Exchange::BitmexSwap | Exchange::BitmexSpot => self.bitmex.clone(),
            _ => unreachable!("{ex:?}"),
        }
    }
    fn read(path: &str) -> Self {
        let path = Path::new(path).canonicalize().unwrap();
        let path = path.to_str().unwrap();
        let config_str = std::fs::read_to_string(path).unwrap_or_else(|err| {
            panic!("{path} {err}, please cp config.toml.example and edit it")
        });
        toml::de::from_str::<Config>(&config_str)
            .unwrap_or_else(|err| panic!("{path} parse error {err}"))
    }
}

pub(crate) static CONFIG: Lazy<Config> = Lazy::new(|| {
    if Path::new("config.toml").exists() {
        Config::read("config.toml")
    } else {
        Config::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/integration/config.toml"
        ))
    }
});
