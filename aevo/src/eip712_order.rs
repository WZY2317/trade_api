#![allow(dead_code)]
use crate::{
    common::{
        calc_digital_signature, scale_decimal, serialize_option_u256_as_decimal,
        serialize_u256_as_decimal,
    },
    consts,
    model::swap_prefix_mul_by_base,
};
use ethers::types::transaction::eip712::Eip712DomainType;
use ethers_core::types::transaction::eip712::{EIP712Domain, Eip712, TypedData, Types};
use ethers_core::types::U256;
use ex_core::{
    Exchange, Order, OrderType, PostOrderParams, PrefixMulExt, Side, Symbol, TriggerPrice,
};
use libsecp256k1::SecretKey;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OrderMessage {
    maker: String,
    is_buy: bool,
    limit_price: U256,
    amount: u64,
    salt: u64,
    instrument: u64,
    timestamp: u64,
}

impl OrderMessage {
    pub fn new(
        maker: &str,
        is_buy: bool,
        limit_price: U256,
        amount: u64,
        salt: u64,
        instrument: u64,
        timestamp: u64,
    ) -> Self {
        OrderMessage {
            maker: maker.to_string(),
            is_buy,
            limit_price,
            amount,
            salt,
            instrument,
            timestamp,
        }
    }
}

#[derive(Serialize, Default, Debug)]
pub(crate) struct UnsignedOrder {
    pub instrument: u64,
    pub order_id: String,
    pub is_buy: bool,
    pub amount: u64,
    pub limit_price: U256,
    pub salt: u64,
    pub timestamp: u64, // Timestamp used in order signing in UNIX timestamp in seconds.
    pub post_only: bool,
    pub reduce_only: bool,
    pub time_in_force: String,
    pub mmp: bool,
    pub stop: Option<StopType>,
    pub trigger: Option<U256>,
    pub close_position: bool,
    pub isolated_margin: String,
}

fn get_limit_price(price: Decimal, prefix_mul: u32, order_type: OrderType, side: Side) -> U256 {
    if order_type == OrderType::Market {
        if side == Side::Buy {
            return U256::max_value();
        }
        return U256::from(0);
    }
    U256::from(
        prefix_mul
            .price2ex(scale_decimal(price, consts::SCALE))
            .to_u64()
            .unwrap(),
    )
}

impl UnsignedOrder {
    pub fn new(v: &Order) -> Self {
        let prefix_mul = swap_prefix_mul_by_base(&v.symbol.base);

        UnsignedOrder {
            order_id: v.order_id.clone(),
            is_buy: v.side == Side::Buy,
            amount: prefix_mul
                .qty2ex(scale_decimal(v.amount, consts::SCALE))
                .to_u64()
                .unwrap(),
            limit_price: get_limit_price(
                v.price.unwrap_or(Decimal::ZERO),
                prefix_mul,
                v.typ,
                v.side,
            ),
            reduce_only: v.reduce_only,
            time_in_force: v.time_in_force.to_string(),
            ..Default::default()
        }
    }

    #[inline]
    pub(crate) fn set_close(
        self,
        params: &PostOrderParams,
        symbol: Symbol,
    ) -> Result<Self, common::Error> {
        let prefix_mul = swap_prefix_mul_by_base(&symbol.base);
        log::debug!("prefix_mul of {symbol}: {prefix_mul}");

        let (stop_type, trigger_price) = if let Some(ref sl) = params.stop_loss {
            (
                Some(StopType::StopLoss),
                Some(CloseTriggerPrice::try_from((
                    &sl.trigger_price,
                    prefix_mul,
                ))?),
            )
        } else if let Some(ref tp) = params.take_profit {
            (
                Some(StopType::TakeProfit),
                Some(CloseTriggerPrice::try_from((
                    &tp.trigger_price,
                    prefix_mul,
                ))?),
            )
        } else {
            (None, None)
        };

        Ok(Self {
            stop: stop_type,
            trigger: trigger_price.as_ref().map(|x| x.0),
            close_position: stop_type.is_some(),
            reduce_only: stop_type.is_some(),
            ..self
        })
    }
}

#[derive(Debug, Serialize, Deserialize, Default, Copy, Clone, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum StopType {
    #[default]
    StopLoss,
    TakeProfit,
}

struct CloseTriggerPrice(U256);

const EXCHANGE: Exchange = Exchange::Aevo;

impl TryFrom<(&TriggerPrice, u32)> for CloseTriggerPrice {
    type Error = common::Error;
    fn try_from((trigger_price, prefix_mul): (&TriggerPrice, u32)) -> Result<Self, Self::Error> {
        let price = match trigger_price {
            TriggerPrice::MarkPrice(_) => {
                return Err(common::err!(
                    "{EXCHANGE} close trigger by mark price is not supported"
                ));
            }
            TriggerPrice::ContractPrice(p) => U256::from(
                prefix_mul
                    .price2ex(scale_decimal(*p, consts::SCALE))
                    .to_u64()
                    .ok_or_else(|| {
                        common::err!("{EXCHANGE} close trigger price is not a valid number")
                    })?,
            ),
        };
        Ok(CloseTriggerPrice(price))
    }
}

impl From<Order> for UnsignedOrder {
    fn from(v: Order) -> Self {
        UnsignedOrder::new(&v)
    }
}

#[derive(Default, Serialize, Debug)]
pub(crate) struct SignedOrder {
    signature: String, // Hash of order payload signature signed by the account.
    maker: String,     // Account's Ethereum address.
    is_buy: bool,      // True for long order, false for short order.
    #[serde(serialize_with = "serialize_u256_as_decimal")]
    limit_price: U256, // Order limit price. In 6 decimals fixed number.
    amount: u64,       // Number of contracts. In 6 decimals fixed number.
    salt: u64, // A randomly generated number to guarantee transaction uniqueness. In 6 decimals fixed number.
    instrument: u64, // Instrument ID number.
    timestamp: u64, // Timestamp used in order signing in UNIX timestamp in seconds.

    #[serde(skip_serializing_if = "Option::is_none")]
    post_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reduce_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    time_in_force: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mmp: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stop: Option<StopType>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_option_u256_as_decimal"
    )]
    trigger: Option<ethers::types::U256>,
    #[serde(skip_serializing_if = "Option::is_none")]
    close_position: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    partial_position: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_order_id: Option<String>,
}

impl SignedOrder {
    pub fn new(maker: &str, sig: &str, unsigned_order: UnsignedOrder) -> Self {
        SignedOrder {
            maker: maker.to_string(),
            signature: sig.to_string(),
            is_buy: unsigned_order.is_buy,
            amount: unsigned_order.amount,
            limit_price: unsigned_order.limit_price,
            salt: unsigned_order.salt,
            instrument: unsigned_order.instrument,
            timestamp: unsigned_order.timestamp,
            reduce_only: Some(unsigned_order.reduce_only),
            stop: unsigned_order.stop,
            trigger: unsigned_order.trigger,
            // close_position: Some(unsigned_order.close_position),
            time_in_force: Some(unsigned_order.time_in_force),
            ..Default::default()
        }
    }
}

pub fn create_default_typed_order() -> TypedData {
    let domain = EIP712Domain {
        name: Some("Aevo Mainnet".to_string()),
        version: Some("1".to_string()),
        chain_id: Some(U256::from(1)),
        salt: None,
        verifying_contract: None,
    };

    let mut types = Types::new();
    let domain_entry_list = vec![
        Eip712DomainType {
            name: "name".to_string(),
            r#type: "string".to_string(),
        },
        Eip712DomainType {
            name: "version".to_string(),
            r#type: "string".to_string(),
        },
        Eip712DomainType {
            name: "chainId".to_string(),
            r#type: "uint256".to_string(),
        },
    ];
    types.insert("EIP712Domain".to_string(), domain_entry_list);

    let order_entry_list = vec![
        Eip712DomainType {
            name: "maker".to_string(),
            r#type: "address".to_string(),
        },
        Eip712DomainType {
            name: "isBuy".to_string(),
            r#type: "bool".to_string(),
        },
        Eip712DomainType {
            name: "limitPrice".to_string(),
            r#type: "uint256".to_string(),
        },
        Eip712DomainType {
            name: "amount".to_string(),
            r#type: "uint256".to_string(),
        },
        Eip712DomainType {
            name: "salt".to_string(),
            r#type: "uint256".to_string(),
        },
        Eip712DomainType {
            name: "instrument".to_string(),
            r#type: "uint256".to_string(),
        },
        Eip712DomainType {
            name: "timestamp".to_string(),
            r#type: "uint256".to_string(),
        },
    ];
    types.insert("Order".to_string(), order_entry_list);

    TypedData {
        domain,
        types,
        primary_type: "Order".to_string(),
        message: BTreeMap::new(),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct EIP712OrderSigner {
    maker: String,
    key: SecretKey,
    default_order: Arc<Mutex<TypedData>>,
}

impl EIP712OrderSigner {
    pub fn new(maker: &str, key: &str) -> Self {
        let key = hex::decode(key).unwrap();
        let key = SecretKey::parse_slice(&key).unwrap();
        let default_order = create_default_typed_order();

        EIP712OrderSigner {
            maker: maker.to_string(),
            key,
            default_order: Arc::new(Mutex::new(default_order)),
        }
    }

    pub fn encode_eip712(
        &self,
        instrument: u64,
        is_buy: bool,
        limit_price: U256,
        amount: u64,
        salt: u64,
        ts: u64,
    ) -> [u8; 32] {
        let mut message = BTreeMap::new();
        message.insert("maker".to_string(), json!(self.maker.clone()));
        message.insert("isBuy".to_string(), json!(is_buy));
        message.insert("limitPrice".to_string(), json!(limit_price));
        message.insert("amount".to_string(), json!(amount));
        message.insert("salt".to_string(), json!(salt));
        message.insert("instrument".to_string(), json!(instrument));
        message.insert("timestamp".to_string(), json!(ts));
        let mut default_order = self.default_order.try_lock().unwrap();
        default_order.message = message;
        default_order.encode_eip712().unwrap()
    }

    pub fn sign(&self, unsigned_order: UnsignedOrder) -> SignedOrder {
        let hash = self.encode_eip712(
            unsigned_order.instrument,
            unsigned_order.is_buy,
            unsigned_order.limit_price,
            unsigned_order.amount,
            unsigned_order.salt,
            unsigned_order.timestamp,
        );
        let sig = calc_digital_signature(&hash, &self.key);
        SignedOrder::new(&self.maker, &sig, unsigned_order)
    }
}

#[cfg(test)]
mod tests {
    use crate::common::scale_f64;
    use crate::consts;
    use crate::{common::calc_digital_signature, eip712_order::EIP712OrderSigner};
    use ethers::types::U256;
    use libsecp256k1::SecretKey;

    const ACCOUNT: &str = "1bd8B2792D4E4C28024183f9CBe725665f8d16c3";
    const SIGNING_KEY: &str = "86c3c223b1a4f0e8d53f12767adb66c9426346ddea8587fd64398a7919722a65";

    #[test]
    fn test_ethers_typed_data() {
        let limit_price = 1200.0;
        let amount = 0.01;
        let salt = 272063;
        let ts = 1714805011;

        let limit_price = U256::from(scale_f64(limit_price, consts::SCALE));
        let amount = scale_f64(amount, consts::SCALE);

        let order_signer = EIP712OrderSigner::new(ACCOUNT, SIGNING_KEY);

        let eip712_hash = order_signer.encode_eip712(1, true, limit_price, amount, salt, ts);
        let s = hex::encode(eip712_hash);
        println!("eip712_hash: {}", s);
        let expected = "8db7d10a16bddf7db1974858456de313aa7c51daefbdf96078ce52b7a9195bc0";
        assert_eq!(s, expected);
    }

    #[test]
    fn test_eip712_sign_1() {
        let eip712_hash = "8db7d10a16bddf7db1974858456de313aa7c51daefbdf96078ce52b7a9195bc0";
        let eip712_hash = hex::decode(eip712_hash).unwrap();
        assert_eq!(eip712_hash.len(), 32);

        let key = SecretKey::parse_slice(&hex::decode(SIGNING_KEY).unwrap()).unwrap();
        let sig = calc_digital_signature(&eip712_hash, &key);
        assert_eq!(sig, "0x21d5a2f72fa6cc64f53e7d9f24292124926537232bde098c69cb4846e636cbe1060557692ac236fc4d9029df0ef8885bb2e847b2778ae7a55f4be6c58ce5d67e1c");
        println!("sig: {}", sig);
    }
}
