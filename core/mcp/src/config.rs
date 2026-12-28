use std::path::PathBuf;
use std::time::Duration;

use libreminders::paths::{ENV_CA, ENV_CERT, ENV_KEY, LINUX_INSTALL_DIR};
use libreminders::PkiPaths;

pub const DEFAULT_RESOLVE_TIMEOUT: Duration = Duration::from_secs(2);
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Clone)]
pub struct BridgeSettings {
    pub pki: PkiPaths,
    pub resolve_timeout: Duration,
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
}

impl Default for BridgeSettings {
    fn default() -> Self {
        Self::with_pki(PkiPaths::new(LINUX_INSTALL_DIR))
    }
}

impl BridgeSettings {
    pub fn with_pki(pki: PkiPaths) -> Self {
        Self {
            pki,
            resolve_timeout: DEFAULT_RESOLVE_TIMEOUT,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
        }
    }

    pub fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var_os(name).map(PathBuf::from))
    }

    pub fn from_lookup<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<PathBuf>,
    {
        let mut pki = PkiPaths::new(LINUX_INSTALL_DIR);
        if let Some(path) = lookup(ENV_CA) {
            pki.ca_cert = path;
        }
        if let Some(path) = lookup(ENV_CERT) {
            pki.client_cert = path;
        }
        if let Some(path) = lookup(ENV_KEY) {
            pki.client_key = path;
        }
        Self::with_pki(pki)
    }
}
