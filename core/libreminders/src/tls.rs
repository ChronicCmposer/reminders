use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::server::WebPkiClientVerifier;
use rustls::{
    ClientConfig, ClientConnection, ConnectionCommon, RootCertStore, ServerConfig, ServerConnection,
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

use crate::pki::{PkiError, PkiPaths};

#[allow(deprecated)]
fn crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub fn server_config(pki: &PkiPaths) -> Result<ServerConfig, PkiError> {
    let provider = crypto_provider();
    let roots = Arc::new(load_root_store_path(&pki.ca_cert)?);
    let verifier = WebPkiClientVerifier::builder_with_provider(roots, provider.clone())
        .build()
        .map_err(|error| PkiError::Tls(format!("client certificate verifier: {error}")))?;
    let certificate = load_certificate(&pki.server_cert)?;
    let key = load_private_key(&pki.server_key)?;
    ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| PkiError::Tls(error.to_string()))?
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![certificate], key)
        .map_err(|error| PkiError::Tls(format!("server certificate: {error}")))
}

pub fn client_config(pki: &PkiPaths) -> Result<ClientConfig, PkiError> {
    client_config_from_paths(&pki.ca_cert, &pki.client_cert, &pki.client_key)
}

pub fn client_config_from_paths(
    ca_path: &Path,
    cert_path: &Path,
    key_path: &Path,
) -> Result<ClientConfig, PkiError> {
    let provider = crypto_provider();
    let roots = load_root_store_path(ca_path)?;
    let certificate = load_certificate(cert_path)?;
    let key = load_private_key(key_path)?;
    ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| PkiError::Tls(error.to_string()))?
        .with_root_certificates(roots)
        .with_client_auth_cert(vec![certificate], key)
        .map_err(|error| PkiError::Tls(format!("client certificate: {error}")))
}

pub fn tls_acceptor(pki: &PkiPaths) -> Result<TlsAcceptor, PkiError> {
    Ok(TlsAcceptor::from(Arc::new(server_config(pki)?)))
}

pub fn tls_connector(pki: &PkiPaths) -> Result<TlsConnector, PkiError> {
    Ok(TlsConnector::from(Arc::new(client_config(pki)?)))
}

pub fn server_name_from_srv_target(srv_target: &str) -> Result<ServerName<'static>, PkiError> {
    let trimmed = srv_target.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return Err(PkiError::InvalidHostname(
            "server name must not be empty".to_string(),
        ));
    }
    ServerName::try_from(trimmed.to_string())
        .map_err(|_| PkiError::InvalidHostname(format!("invalid server name: {trimmed}")))
}

pub(crate) fn handshake_in_memory(
    server_config: ServerConfig,
    client_config: ClientConfig,
    server_name: ServerName<'static>,
) -> Result<(), PkiError> {
    let mut client = ClientConnection::new(Arc::new(client_config), server_name)
        .map_err(|error| PkiError::Handshake(format!("client: {error}")))?;
    let mut server = ServerConnection::new(Arc::new(server_config))
        .map_err(|error| PkiError::Handshake(format!("server: {error}")))?;
    for _ in 0..32 {
        let client_to_server = take_writes(&mut client, "client")?;
        if !client_to_server.is_empty() {
            feed(&mut server, &client_to_server, "server")?;
        }
        let server_to_client = take_writes(&mut server, "server")?;
        if !server_to_client.is_empty() {
            feed(&mut client, &server_to_client, "client")?;
        }
        if !client.is_handshaking() && !server.is_handshaking() {
            return Ok(());
        }
    }
    Err(PkiError::Handshake(
        "TLS handshake did not complete".to_string(),
    ))
}

fn take_writes<Data>(
    connection: &mut ConnectionCommon<Data>,
    side: &str,
) -> Result<Vec<u8>, PkiError> {
    let mut buffered = Vec::new();
    while connection.wants_write() {
        connection
            .write_tls(&mut buffered)
            .map_err(|error| PkiError::Handshake(format!("{side}: {error}")))?;
    }
    Ok(buffered)
}

fn feed<Data>(
    connection: &mut ConnectionCommon<Data>,
    bytes: &[u8],
    side: &str,
) -> Result<(), PkiError> {
    let mut cursor = Cursor::new(bytes);
    while cursor.position() < bytes.len() as u64 {
        let read = connection
            .read_tls(&mut cursor)
            .map_err(|error| PkiError::Handshake(format!("{side}: {error}")))?;
        if read == 0 {
            return Err(PkiError::Handshake(format!(
                "{side}: TLS reader made no progress"
            )));
        }
    }
    connection
        .process_new_packets()
        .map_err(|error| PkiError::Handshake(format!("{side}: {error}")))?;
    Ok(())
}

fn load_certificate(path: &Path) -> Result<CertificateDer<'static>, PkiError> {
    CertificateDer::from_pem_file(path).map_err(|error| PkiError::InvalidPem {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

fn load_private_key(path: &Path) -> Result<PrivateKeyDer<'static>, PkiError> {
    let metadata = std::fs::metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            PkiError::Missing(path.to_path_buf())
        } else {
            PkiError::Io {
                path: path.to_path_buf(),
                message: error.to_string(),
            }
        }
    })?;
    if !metadata.is_file() {
        return Err(PkiError::NotRegularFile(path.to_path_buf()));
    }
    let mode = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions()) & 0o777;
    if mode != 0o600 {
        return Err(PkiError::InsecureMode {
            path: path.to_path_buf(),
            mode,
        });
    }
    PrivateKeyDer::from_pem_file(path).map_err(|error| PkiError::InvalidPem {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}

fn load_root_store_path(path: &Path) -> Result<RootCertStore, PkiError> {
    let mut roots = RootCertStore::empty();
    roots
        .add(load_certificate(path)?)
        .map_err(|error| PkiError::Tls(format!("CA certificate: {error}")))?;
    Ok(roots)
}
