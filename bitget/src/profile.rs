use ex_core::ExConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BgWsKind {
    Public,
    Private,
}

pub(crate) const CLASSIC_API_VERSION: &str = "/api/v2/";
pub(crate) const UNIFIED_API_VERSION: &str = "/api/v3/";

pub(crate) const CLASSIC_WS_PUBLIC_URL: &str = "wss://ws.bitget.com/v2/ws/public";
pub(crate) const CLASSIC_WS_PRIVATE_URL: &str = "wss://ws.bitget.com/v2/ws/private";
pub(crate) const UNIFIED_WS_PUBLIC_URL: &str = "wss://ws.bitget.com/v3/ws/public";
pub(crate) const UNIFIED_WS_PRIVATE_URL: &str = "wss://ws.bitget.com/v3/ws/private";

#[inline]
pub(crate) fn bg_ws_url(conf: &ExConfig, kind: BgWsKind) -> &'static str {
    match (conf.is_unified, kind) {
        (false, BgWsKind::Public) => CLASSIC_WS_PUBLIC_URL,
        (false, BgWsKind::Private) => CLASSIC_WS_PRIVATE_URL,
        (true, BgWsKind::Public) => UNIFIED_WS_PUBLIC_URL,
        (true, BgWsKind::Private) => UNIFIED_WS_PRIVATE_URL,
    }
}
