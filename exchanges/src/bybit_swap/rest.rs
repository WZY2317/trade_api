use super::prelude::*;
use base::rest::*;
use ureq::Agent;

#[allow(dead_code)]
#[derive(Clone)]
pub struct BybitSwapRest {
    base_url: Url,
    client: Agent,
    config: ExConfig,
}

impl BybitSwapRest {
    fn base_url(config: &ExConfig) -> url::Url {
        let url = if config.is_testnet {
            "https://api-testnet.bybit.com/v5/"
        } else {
            "https://api.bybit.com/v5/"
        };
        Url::parse(url).unwrap()
    }

    pub fn new(config: ExConfig) -> Self {
        let base_url = Self::base_url(&config);
        let agent = common::agent::new_agent(
            base_url.host().unwrap().to_string(),
            config.proxy.as_deref(),
        );
        Self {
            base_url,
            client: agent,
            config,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct Rsp {
    ret_code: i32,
    #[allow(dead_code)]
    ret_msg: String,
    result: RawValue,
    // ret_ext_info: RawValue
    // time: u64
}

#[allow(dead_code)]
impl BybitSwapRest {
    pub fn req<T: serde::de::DeserializeOwned>(
        &self,
        RestReq {
            method,
            path,
            body,
            query_string,
            required_auth,
        }: RestReq<'_>,
    ) -> Result<T, Error> {
        let mut url = self.base_url.join(path)?;
        if !query_string.is_empty() {
            url.set_query(Some(query_string));
        }
        let req = self.client.request_url(method, &url);
        if required_auth {
            todo!()
        }
        let rsp = req_get_resp::<Rsp>(req, &body)?;
        if rsp.ret_code != 0 {
            return Err(Error::new(&format!("{method} {path} {rsp:?}",)));
        }
        let json = rsp.result.get();
        sonic_rs::from_str::<T>(json)
            .map_err(|err| Error::new(&format!("{method} {path} {query_string} {err} {json}")))
    }
}

impl ExchangeBase for BybitSwapRest {}

impl MarketBase for BybitSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        #[derive(Deserialize)]
        struct Rsp {
            #[serde(rename = "timeNano")]
            time_nano: String,
        }
        let nano = self
            .req::<Rsp>(RestReq {
                path: "market/time",
                required_auth: false,
                ..Default::default()
            })?
            .time_nano;
        Ok(nano.parse::<u64>()? / (1000 * 1000))
    }
}

impl AccountBase for BybitSwapRest {}

impl OrderBase for BybitSwapRest {}
