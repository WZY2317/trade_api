#![deny(unused_crate_dependencies)]

mod spot;
mod swap;

pub use spot::{HuobiSpotAsyncRest, HuobiSpotRest};
pub use spot::{
    SubTransferReq, SubUserCreateApiKeyParams, SubUserCreateItem, SubUserCreateParams,
    SubUserTransferParams, SubUserTransferType,
};
pub use swap::{
    AccountHeartbeat, GeneralHeartbeat, HuobiSwapAsyncWs, HuobiSwapWs, HuobiWsType, Pong,
};
pub use swap::{HuobiSwapAsyncRest, HuobiSwapRest};

pub(crate) fn generate_unique_id() -> String {
    use rand::Rng;
    let timestamp = common::time_ms();

    let random_number: u32 = rand::thread_rng().gen();

    format!("{}-{}", timestamp, random_number)
}
