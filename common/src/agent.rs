use ureq::{Agent, AgentBuilder};

use crate::dns_resolver::DnsCache;

pub const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
pub const MAX_IDLE_CONNECTIONS: usize = 2;

pub fn new_agent(host: String, proxy: Option<&str>) -> Agent {
    crate::rustls_init::init_rustls();

    let builder = AgentBuilder::new()
        .timeout_connect(TIMEOUT)
        .timeout(TIMEOUT)
        .max_idle_connections(MAX_IDLE_CONNECTIONS)
        .max_idle_connections_per_host(MAX_IDLE_CONNECTIONS)
        .resolver(DnsCache::new(std::iter::once(host)));
    let builder = if let Some(proxy) = proxy {
        builder.proxy(ureq::Proxy::new(proxy).unwrap())
    } else if let Ok(proxy) = std::env::var("all_proxy") {
        // e.g. all_proxy=socks5://127.0.0.1:10808
        builder.proxy(ureq::Proxy::new(proxy).unwrap())
    } else {
        builder
    };

    builder.build()
}
