use rustc_hash::FxHashMap;
use std::net::{SocketAddr, ToSocketAddrs};
use ureq::Resolver;

pub struct DnsCache(FxHashMap<String, Vec<SocketAddr>>);

impl DnsCache {
    pub fn new(hosts: impl IntoIterator<Item = String>) -> Self {
        Self(
            hosts
                .into_iter()
                .map(|host| {
                    let addrs = format!("{host}:0")
                        .to_socket_addrs()
                        .expect(&host)
                        .collect::<Vec<_>>();
                    (host, addrs)
                })
                .collect(),
        )
    }
}

impl Resolver for DnsCache {
    fn resolve(&self, netloc: &str) -> std::io::Result<Vec<SocketAddr>> {
        match self.0.get(netloc) {
            Some(addr) => Ok(addr.clone()),
            None => netloc.to_socket_addrs().map(Iterator::collect),
        }
    }
}
