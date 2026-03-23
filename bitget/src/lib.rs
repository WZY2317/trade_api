#![deny(unused_crate_dependencies)]

use toml as _;

mod profile;
mod spot;
mod swap;
pub use spot::{
    BgSpotAsyncRest, BgSpotAsyncWs, BgSubAccPerm, BgSubAccountReq, BgSubAccountRsp, BitgetSpotRest,
    BitgetSpotWs,
};
pub use swap::model as swap_model;
pub use swap::{BgSwapAsyncRest, BgSwapAsyncWs, BitgetSwapRest, BitgetSwapWs};
