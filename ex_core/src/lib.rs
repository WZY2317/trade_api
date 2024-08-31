#![deny(unused_crate_dependencies)]
pub mod model;
pub mod rest;
pub mod ws;
pub use model::*;
pub use rest::*;
use std::{net::Ipv4Addr, str::FromStr};
pub use ws::*;

pub fn get_local_private_ipv4_addrs() -> Vec<Ipv4Addr> {
    let mut ip_addrs = Vec::new();
    match get_if_addrs::get_if_addrs() {
        Ok(interfaces) => {
            for iface in interfaces {
                if let get_if_addrs::IfAddr::V4(ifv4) = iface.addr {
                    if ifv4.ip.is_private() {
                        ip_addrs.push(ifv4.ip);
                    }
                }
            }
        }
        Err(e) => eprintln!("Failed to get network interfaces: {}", e),
    }
    ip_addrs
}

static LOCAL_ADDRS: once_cell::sync::Lazy<Vec<std::net::Ipv4Addr>> =
    once_cell::sync::Lazy::new(|| {
        if let Ok(local_addrs) = std::env::var("LOCAL_ADDRS") {
            local_addrs
                .split(';')
                .filter(|s| !s.is_empty())
                .map(|s| {
                    std::net::Ipv4Addr::from_str(s).unwrap_or_else(|_| {
                        panic!("Invalid IPv4 address in env LOCAL_ADDRS: {}", s);
                    })
                })
                .collect()
        } else if std::env::var("AUTO_ADDRS").is_ok() {
            crate::get_local_private_ipv4_addrs()
        } else {
            vec![]
        }
    });

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_ip() {
        println!("{:?}", get_local_private_ipv4_addrs());
    }
}
