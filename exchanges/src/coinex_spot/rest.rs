use super::model::*;
use crate::base::*;
use common::Error;
use header::{AUTHORIZATION, CONTENT_TYPE};
use serde::Serialize;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{to_value, Value};
use std::collections::BTreeMap;
use ureq::Agent;
use url::Url;

use super::model::EXCHANGE;

const API_URL: &str = "https://api.coinex.com/v1/";
const TRANSFER_PATH: &str = "contract/balance/transfer";
const SUB_TRANSFER_PATH: &str = "sub_account/universal-transfer";
const ACCOUNT_PATH: &str = "balance/info";
const WITHDRAW_PATH: &str = "balance/coin/withdraw";
const SUB_ACCOUNT_LIST_PATH: &str = "sub_account/list";

#[derive(Clone)]
pub struct CoinexSpotRest {
    base_url: Url,
    client: Agent,
    access_id: String,
    secret: String,
}

pub(crate) fn md5(msg: String) -> String {
    use md5::Digest;
    let mut hasher = md5::Md5::new();
    hasher.update(msg.as_bytes());
    let digest = hasher.finalize();
    format!("{digest:02X}")
}

#[derive(Serialize)]
struct Payload<'a, T: Serialize> {
    #[serde(flatten)]
    payload: T,
    /// ms
    tonce: u64,
    access_id: &'a str,
}

impl<'a, T: Serialize> Payload<'a, T> {
    fn new(params: T, access_id: &'a str) -> Self {
        Self {
            payload: params,
            tonce: common::time_ms(),
            access_id,
        }
    }
    fn params_str(&self) -> String {
        let payload = self;

        // 将Payload序列化为Value
        let value = to_value(payload).unwrap();
        if let Value::Object(map) = value {
            let mut query = BTreeMap::new();
            // 将value按照key的字典序进行排列
            for (key, value) in map {
                query.insert(key, value);
            }
            serde_urlencoded::to_string(&query).unwrap()
        } else {
            panic!("payload not a map");
        }
    }
}

impl CoinexSpotRest {
    #[inline]
    pub fn post<I: Serialize, O: DeserializeOwned>(
        &self,
        path: &'static str,
        payload: I,
    ) -> Result<O, Error> {
        self.req("POST", path, payload, true)
    }

    #[inline]
    pub fn get<REQ: Serialize, RSP: DeserializeOwned>(
        &self,
        path: &str,
        query: REQ,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        self.req("GET", path, query, required_auth)
    }

    #[inline]
    pub fn req<REQ: Serialize, RSP: DeserializeOwned>(
        &self,
        method: &'static str,
        path: &str,
        query: REQ,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let payload = Payload::new(query, &self.access_id);
        let query = payload.params_str();

        let mut url = self.base_url.join(path)?;
        let body = match method {
            "POST" | "PUT" => sonic_rs::to_string(&payload)?,
            "GET" | "DELETE" => {
                url.set_query(Some(&query));
                "".to_string()
            }
            _ => unreachable!("{method}"),
        };

        let mut req = self.client.request_url(method, &url);
        if required_auth {
            let sign_msg = format!("{query}&secret_key={}", self.secret);
            //32 位MD5加密并大写
            let sign = md5(sign_msg);
            // POST 请求全都是鉴权的，需要传入 Content-Type
            req = req
                .set(AUTHORIZATION.as_str(), &sign)
                .set(CONTENT_TYPE.as_str(), CONTENT_TYPE_JSON);
        }

        let rsp = send_req_get_resp(req, &body)?;
        if rsp.code != Resp::SUCCESS {
            return Err(Error::new(&format!("{method} {path} {query} {rsp:?}",)));
        }
        let json = rsp.data.get();
        sonic_rs::from_str::<RSP>(json)
            .map_err(|err| Error::new(&format!("{method} {path} {query} {err} {json}")))
    }
}

impl CoinexSpotRest {
    /// 获取子账号列表
    pub fn get_sub_account_list(&self) -> Result<Vec<SubAccount>, Error> {
        let rsp: SubAccountRsp = self.get(SUB_ACCOUNT_LIST_PATH, SubAccountReq::default(), true)?;
        Ok(rsp.data)
    }
}

impl CoinexSpotRest {
    fn base_url(_config: &ExConfig) -> url::Url {
        API_URL.parse().unwrap()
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
            access_id: config.key,
            secret: config.secret,
        }
    }
}

impl MarketBase for CoinexSpotRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }
    fn server_time(&self) -> Result<u64, Error> {
        CoinexSwapRest::new(ExConfig::default()).server_time()
    }
}

impl OrderBase for CoinexSpotRest {}

impl ExchangeBase for CoinexSpotRest {}

#[allow(unused_variables)]
impl AccountBase for CoinexSpotRest {
    fn get_account(&self) -> Result<Account, Error> {
        let resp: AccountsResp = self.get(ACCOUNT_PATH, (), true)?;
        Ok(resp.into())
    }

    fn transfer(&self, transfer: Transfer) -> Result<(), Error> {
        let req = CeTransfer::try_from(transfer)?;
        let _: RawValue = self.post(TRANSFER_PATH, req)?;
        Ok(())
    }

    fn sub_transfer(&self, transfer: SubTransfer) -> Result<(), Error> {
        let req = CeSubTransfer::try_from(transfer)?;
        let _: RawValue = self.post(SUB_TRANSFER_PATH, req)?;
        Ok(())
    }

    fn withdraw(&self, withdraw: Withdraw) -> Result<String, Error> {
        let chain = CeChain::from_coin_and_chain(&withdraw.coin, withdraw.network)?;
        let req = CeWithdraw::new(withdraw, chain);

        let r: WithdrawRsp = self.post(WITHDRAW_PATH, req)?;
        Ok(r.coin_withdraw_id.to_string())
    }

    /// 现阶段多链币种为 USDT, smart_contract_name可选为Omni, ERC20, TRC20
    /// BTC, smart_contract_name可选为CoinExChain, BTC
    /// BCH, smart_contract_name可选为CoinExChain, BCH
    /// USDH, smart_contract_name可选为CoinExChain, SLP
    /// CET, smart_contract_name可选为CoinExChain, ERC20
    fn get_deposit_address(&self, currency: &str, chain: Chain) -> Result<String, Error> {
        #[derive(Serialize)]
        struct Req {
            smart_contract_name: String,
        }
        #[derive(Deserialize)]
        struct DepositAddressRsp {
            coin_address: String,
        }
        let ce_chain = match chain {
            Chain::TRX => "TRC20".to_string(),
            Chain::ETH => "ERC20".to_string(),
            _ => serde_plain::to_string(&chain)?,
        };
        let rsp: DepositAddressRsp = self.get(
            &format!("balance/deposit/address/{}", currency),
            Req {
                smart_contract_name: ce_chain,
            },
            true,
        )?;
        Ok(rsp.coin_address)
    }
}

#[derive(Clone)]
pub struct CeSpotAsyncRest {
    base_url: Url,
    client: Client,
    access_id: String,
    secret: String,
}

impl CeSpotAsyncRest {
    pub fn new(conf: ExConfig) -> Self {
        Self {
            base_url: Url::parse(API_URL).unwrap(),
            client: new_async_rest_client(None, conf.proxy.as_deref()),
            access_id: conf.key,
            secret: conf.secret,
        }
    }
    pub async fn req<REQ: Serialize, RSP: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &'static str,
        query: REQ,
        required_auth: bool,
    ) -> Result<RSP, Error> {
        let payload = Payload::new(query, &self.access_id);
        let query = payload.params_str();

        let mut url = self.base_url.join(path)?;
        let body = match method {
            Method::POST | Method::PUT => sonic_rs::to_string(&payload)?,
            Method::GET | Method::DELETE => {
                url.set_query(Some(&query));
                "".to_string()
            }
            _ => unreachable!("{method}"),
        };

        let mut req = self.client.request(method, url);
        if !body.is_empty() {
            req = req.body(body);
        }
        if required_auth {
            let sign_msg = format!("{query}&secret_key={}", self.secret);
            let sign = md5(sign_msg);
            req = req
                .header(AUTHORIZATION, &sign)
                .header(CONTENT_TYPE, CONTENT_TYPE_JSON);
        }

        let rsp = req.send().await?.error_for_status()?.bytes().await?;
        let rsp = sonic_rs::from_slice::<Resp>(&rsp)?;
        if rsp.code != Resp::SUCCESS {
            return Err(Error::new(&format!("{path} {query} {rsp:?}",)));
        }
        let json = rsp.data.get();
        sonic_rs::from_str::<RSP>(json)
            .map_err(|err| Error::new(&format!("{path} {query} {err} {json}")))
    }
    #[inline]
    pub async fn get_signed<REQ: Serialize, RSP: DeserializeOwned>(
        &self,
        path: &'static str,
        query: REQ,
    ) -> Result<RSP, Error> {
        self.req(Method::GET, path, query, true).await
    }
}

impl AsyncRest for CeSpotAsyncRest {
    fn exchange(&self) -> Exchange {
        EXCHANGE
    }

    async fn server_time(&self) -> Result<u64, Error> {
        CeSwapAsyncRest::new(ExConfig::default())
            .server_time()
            .await
    }

    async fn get_fundings(&self) -> Result<Vec<Funding>, Error> {
        todo!()
    }

    async fn get_user_id(&self) -> Result<u64, Error> {
        CeSwapAsyncRest::new(ExConfig {
            key: self.access_id.clone(),
            secret: self.secret.clone(),
            ..Default::default()
        })
        .server_time()
        .await
    }

    async fn get_account(&self) -> Result<Account, Error> {
        let r = self.get_signed::<_, AccountsResp>(ACCOUNT_PATH, ()).await?;
        Ok(r.into())
    }

    async fn get_positions(&self) -> Result<Vec<Position>, Error> {
        todo!()
    }

    async fn post_order(
        &self,
        _order: Order,
        _params: Option<PostOrderParams>,
    ) -> Result<Order, Error> {
        todo!()
    }
}
