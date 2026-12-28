use std::collections::HashSet;
use std::fmt;
use std::net::Ipv4Addr;
use std::sync::Arc;

use async_trait::async_trait;
use libreminders::SERVICE_TYPE_FQDN;
use mdns_sd::{ScopedIp, ServiceDaemon, ServiceEvent};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEndpoint {
    pub hostname: String,
    pub address: Ipv4Addr,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveError {
    pub message: String,
}

impl ResolveError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ResolveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ResolveError {}

#[async_trait]
pub trait BridgeResolver: Send + Sync {
    async fn resolve(&self) -> Result<BridgeEndpoint, ResolveError>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MdnsResolver;

struct DaemonGuard {
    daemon: Option<ServiceDaemon>,
}

impl Drop for DaemonGuard {
    fn drop(&mut self) {
        if let Some(daemon) = self.daemon.take() {
            let _ = daemon.stop_browse(SERVICE_TYPE_FQDN);
            let _ = daemon.shutdown();
        }
    }
}

pub fn select_ipv4(addresses: &HashSet<ScopedIp>) -> Option<Ipv4Addr> {
    addresses.iter().find_map(|address| match address {
        ScopedIp::V4(ipv4) => Some(*ipv4.addr()),
        _ => None,
    })
}

#[async_trait]
impl BridgeResolver for MdnsResolver {
    async fn resolve(&self) -> Result<BridgeEndpoint, ResolveError> {
        let daemon = ServiceDaemon::new()
            .map_err(|error| ResolveError::new(format!("mDNS daemon failed: {error}")))?;
        let guard = DaemonGuard {
            daemon: Some(daemon),
        };
        let daemon = guard
            .daemon
            .as_ref()
            .ok_or_else(|| ResolveError::new("mDNS daemon unavailable"))?;
        let receiver = daemon
            .browse(SERVICE_TYPE_FQDN)
            .map_err(|error| ResolveError::new(format!("mDNS browse failed: {error}")))?;
        loop {
            match receiver.recv_async().await {
                Ok(ServiceEvent::ServiceResolved(info)) => {
                    let Some(address) = select_ipv4(info.get_addresses()) else {
                        continue;
                    };
                    let hostname = info.get_hostname().trim_end_matches('.').to_string();
                    let port = info.get_port();
                    if hostname.is_empty() || port == 0 {
                        continue;
                    }
                    return Ok(BridgeEndpoint {
                        hostname,
                        address,
                        port,
                    });
                }
                Ok(_) => {}
                Err(error) => {
                    return Err(ResolveError::new(format!(
                        "mDNS service receiver failed: {error}"
                    )));
                }
            }
        }
    }
}

pub type SharedResolver = Arc<dyn BridgeResolver>;
