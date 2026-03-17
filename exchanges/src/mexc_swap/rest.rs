use super::prelude::*;
use base::rest::*;
use ureq::Agent;

#[allow(dead_code)]
#[derive(Clone)]
pub struct MexcSwapRest {
    base_url: Url,
    client: Agent,
    config: ExConfig,
}

impl MexcSwapRest {
    fn base_url(_config: &ExConfig) -> url::Url {
        Url::parse("https://contract.mexc.com/api/v1/contract/").unwrap()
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
    success: bool,
    #[allow(dead_code)]
    #[serde(default)]
    code: i32,
    data: RawValue,
}

#[allow(dead_code)]
impl MexcSwapRest {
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
        if !rsp.success {
            return Err(Error::new(&format!("{method} {path} {rsp:?}",)));
        }
        let json = rsp.data;
        let json = json.get();
        sonic_rs::from_str::<T>(json)
            .map_err(|err| Error::new(&format!("{method} {path} {query_string} {err} {json}")))
    }
}

impl ExchangeBase for MexcSwapRest {}

impl MarketBase for MexcSwapRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        self.req(RestReq {
            path: "ping",
            required_auth: false,
            ..Default::default()
        })
    }
}

impl AccountBase for MexcSwapRest {}

impl OrderBase for MexcSwapRest {}
