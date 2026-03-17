use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

pub fn de_enum_from_lower_to_upper<'de, T, D>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = String::deserialize(deserializer)?.to_uppercase();
    let result: T = serde_plain::from_str(&value).map_err(serde::de::Error::custom)?;
    Ok(result)
}
