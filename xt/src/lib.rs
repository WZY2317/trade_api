#![deny(unused_crate_dependencies)]

pub(crate) mod swap;

pub(crate) use ex_core as base;

pub use swap::rest::{XtSwapAsyncRest, XtSwapRest};
pub use swap::ws::XtSwapAsyncWs;
pub use swap::ws::XtWsKind;

#[doc(hidden)]
pub mod test_support;

#[cfg(test)]
use rust_decimal_macros as _;

#[cfg(test)]
use tokio as _;

// `xt/tests/*` 集成测试会用到 `exchanges`，这里声明以通过 `unused_crate_dependencies`。
#[cfg(test)]
use exchanges as _;
use tokio as _;
