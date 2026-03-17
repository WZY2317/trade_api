mod impl_accountbase_for_rest {
    include!(concat!(env!("OUT_DIR"), "/impl_accountbase_for_rest.rs"));
}
mod impl_asyncrest_for_asyncrestimpl {
    include!(concat!(env!("OUT_DIR"), "/impl_asyncrest_for_asyncrestimpl.rs"));
}
mod impl_asyncws_for_asyncwsimpl {
    include!(concat!(env!("OUT_DIR"), "/impl_asyncws_for_asyncwsimpl.rs"));
}
mod impl_exchangebase_for_rest {
    include!(concat!(env!("OUT_DIR"), "/impl_exchangebase_for_rest.rs"));
}
mod impl_exchangewsbase_for_ws {
    include!(concat!(env!("OUT_DIR"), "/impl_exchangewsbase_for_ws.rs"));
}
mod impl_orderbase_for_rest {
    include!(concat!(env!("OUT_DIR"), "/impl_orderbase_for_rest.rs"));
}
mod impl_marketbase_for_rest {
    include!(concat!(env!("OUT_DIR"), "/impl_marketbase_for_rest.rs"));
}

pub(super) mod prelude {
    pub use crate::base::*;
    pub use common::Error;
    pub use ws_tool::http::Uri;
    pub use rust_decimal::Decimal;
}
