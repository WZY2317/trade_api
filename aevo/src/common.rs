use ethers::types::U256;
use ex_core::ExConfig;
use libsecp256k1::{Message, SecretKey};
use rust_decimal::prelude::FromPrimitive;
use rust_decimal::Decimal;
use serde::{de::Error, Deserialize, Deserializer, Serializer};

#[cfg(debug_assertions)]
use libsecp256k1::PublicKey;

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::{
    fmt::Display,
    str::FromStr,
    time::{SystemTime, UNIX_EPOCH},
};

#[macro_export]
macro_rules! concat_strings {
    ($($arg:expr),*) => {{
        let mut s = String::new();
        $(
            s.push_str(&$arg.to_string());
        )*
        s
    }};
}

pub fn hash_string_to_u64(s: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    hasher.finish()
}

pub fn load_config(config_path: &str) -> ExConfig {
    let content = match fs::read_to_string(config_path) {
        Ok(content) => content,
        Err(err) => panic!("load from {config_path} failed: {err}"),
    };
    match toml::from_str(&content) {
        Ok(config) => config,
        Err(err) => panic!("deserialize from {config_path} failed: {err}"),
    }
}

pub fn unwrap_or_default<T: Default>(option: Option<T>) -> T {
    match option {
        Some(value) => value,
        None => T::default(),
    }
}

pub fn calc_auth_signature(
    api_key: &str,
    timestamp: u64,
    http_method: &str,
    path: &str,
    body: &str,
    api_secret: &[u8],
) -> String {
    use hmac::Mac;
    let s = if body.is_empty() {
        format!("{api_key},{timestamp},{http_method},{path},")
    } else {
        format!("{api_key},{timestamp},{http_method},{path},{body}")
    };
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(api_secret).unwrap();
    mac.update(s.as_bytes());
    let digest = mac.finalize().into_bytes();
    hex::encode(digest)
}

pub fn calc_digital_signature(hash: &[u8], key: &SecretKey) -> String {
    let message = Message::parse_slice(hash).unwrap();
    let (signature, recid) = libsecp256k1::sign(&message, key);

    #[cfg(debug_assertions)]
    {
        let pub_key = PublicKey::from_secret_key(key);
        assert!(libsecp256k1::verify(&message, &signature, &pub_key));
    }

    let mut output = vec![0u8; 65];
    output[0..32].copy_from_slice(&signature.r.b32());
    output[32..64].copy_from_slice(&signature.s.b32());
    output[64] = recid.serialize() + 27;
    format!("0x{}", hex::encode(output))
}

pub fn current_nanos() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64
}

pub fn current_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

pub fn scale_decimal(val: Decimal, scale: u64) -> Decimal {
    val * Decimal::from_u64(scale).unwrap()
}

#[allow(unused)]
pub(crate) fn scale_f64(val: f64, scale: u64) -> u64 {
    (val * scale as f64) as u64
}

pub fn deserialize_option_num<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: FromStr + Deserialize<'de>,
    <T as FromStr>::Err: Display,
{
    let opt: Option<String> = Option::deserialize(deserializer)?;
    match opt {
        Some(s) => s.parse::<T>().map(Some).map_err(Error::custom),
        None => Ok(None),
    }
}

pub fn serialize_u256_as_decimal<S>(value: &U256, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let decimal_str = value.to_string();
    serializer.serialize_str(&decimal_str)
}

pub fn serialize_option_u256_as_decimal<S>(
    value: &Option<U256>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(value) => serialize_u256_as_decimal(value, serializer),
        None => serializer.serialize_none(),
    }
}

pub fn deserialize_decimal_or_default<'de, D>(deserializer: D) -> Result<Decimal, D::Error>
where
    D: Deserializer<'de>,
{
    let s: String = Deserialize::deserialize(deserializer)?;
    match Decimal::from_str(&s) {
        Ok(decimal) => Ok(decimal),
        Err(_) => Ok(Decimal::ZERO),
    }
}
