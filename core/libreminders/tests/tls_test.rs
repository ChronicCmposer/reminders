use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use libreminders::pki::generate_pki;
use libreminders::tls::{
    server_config, server_name_from_srv_target, tls_acceptor, tls_connector,
};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        let base = std::env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = base.join(format!("tls-{name}-{}-{unique}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        Self { path }
    }

    fn pki_dir(&self) -> PathBuf {
        self.path.join("pki")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn load_root(ca_path: &Path) -> RootCertStore {
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_file(ca_path).unwrap())
        .unwrap();
    roots
}

#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn client_config_with(ca_path: &Path, cert_path: &Path, key_path: &Path) -> ClientConfig {
    let certificate = CertificateDer::from_pem_file(cert_path).unwrap();
    let key = PrivateKeyDer::from_pem_file(key_path).unwrap();
    ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(load_root(ca_path))
        .with_client_auth_cert(vec![certificate], key)
        .unwrap()
}

fn client_config_without_client_cert(ca_path: &Path) -> ClientConfig {
    ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(load_root(ca_path))
        .with_no_client_auth()
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

async fn run_handshake(
    acceptor: tokio_rustls::TlsAcceptor,
    connector: tokio_rustls::TlsConnector,
    server_name: &str,
) -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|error| error.to_string())?;
    let address = listener.local_addr().map_err(|error| error.to_string())?;
    let server_name = server_name_from_srv_target(server_name).map_err(|error| error.to_string())?;

    let server = async move {
        let (stream, _) = listener.accept().await.map_err(|error| error.to_string())?;
        let mut tls = acceptor
            .accept(stream)
            .await
            .map_err(|error| error.to_string())?;
        let mut request = [0_u8; 4];
        tls.read_exact(&mut request)
            .await
            .map_err(|error| error.to_string())?;
        if &request != b"ping" {
            return Err("unexpected request".to_string());
        }
        tls.write_all(b"pong").await.map_err(|error| error.to_string())?;
        tls.flush().await.map_err(|error| error.to_string())?;
        tls.shutdown().await.map_err(|error| error.to_string())?;
        Ok::<(), String>(())
    };

    let client = async move {
        let stream = TcpStream::connect(address)
            .await
            .map_err(|error| error.to_string())?;
        let mut tls = connector
            .connect(server_name, stream)
            .await
            .map_err(|error| error.to_string())?;
        tls.write_all(b"ping").await.map_err(|error| error.to_string())?;
        tls.flush().await.map_err(|error| error.to_string())?;
        let mut response = [0_u8; 4];
        tls.read_exact(&mut response)
            .await
            .map_err(|error| error.to_string())?;
        if &response != b"pong" {
            return Err("unexpected response".to_string());
        }
        tls.shutdown().await.map_err(|error| error.to_string())?;
        Ok::<(), String>(())
    };

    let server = tokio::spawn(server);
    let client = tokio::spawn(client);
    let (server_result, client_result) = tokio::time::timeout(Duration::from_secs(5), async {
        let server_result = server
            .await
            .map_err(|error| format!("server task: {error}"))?;
        let client_result = client
            .await
            .map_err(|error| format!("client task: {error}"))?;
        Ok::<_, String>((server_result, client_result))
    })
    .await
    .map_err(|_| "handshake timed out".to_string())??;

    match (server_result, client_result) {
        (Ok(()), Ok(())) => Ok(()),
        (server_error, client_error) => Err(format!(
            "server={server_error:?} client={client_error:?}"
        )),
    }
}

fn tls_acceptor_from(config: rustls::ServerConfig) -> tokio_rustls::TlsAcceptor {
    tokio_rustls::TlsAcceptor::from(Arc::new(config))
}

fn tls_connector_from(config: rustls::ClientConfig) -> tokio_rustls::TlsConnector {
    tokio_rustls::TlsConnector::from(Arc::new(config))
}

#[test]
fn handshake_succeeds_with_valid_client() {
    let temp = TempDir::new("valid");
    let paths = generate_pki(&temp.pki_dir(), "Test-Mac").unwrap();
    let acceptor = tls_acceptor(&paths).unwrap();
    let connector = tls_connector(&paths).unwrap();
    let runtime = runtime();
    runtime.block_on(async {
        run_handshake(acceptor, connector, "Test-Mac.local")
            .await
            .unwrap();
    });
}

#[test]
fn handshake_fails_without_client_certificate() {
    let temp = TempDir::new("no-client-cert");
    let paths = generate_pki(&temp.pki_dir(), "Test-Mac").unwrap();
    let acceptor = tls_acceptor_from(server_config(&paths).unwrap());
    let connector = tls_connector_from(client_config_without_client_cert(&paths.ca_cert));
    let runtime = runtime();
    runtime.block_on(async {
        assert!(
            run_handshake(acceptor, connector, "Test-Mac.local")
                .await
                .is_err()
        );
    });
}

#[test]
fn handshake_fails_with_client_signed_by_wrong_ca() {
    let server_temp = TempDir::new("wrong-ca-server");
    let client_temp = TempDir::new("wrong-ca-client");
    let server_paths = generate_pki(&server_temp.pki_dir(), "Test-Mac").unwrap();
    let client_paths = generate_pki(&client_temp.pki_dir(), "Test-Mac").unwrap();
    let acceptor = tls_acceptor_from(server_config(&server_paths).unwrap());
    let connector = tls_connector_from(client_config_with(
        &server_paths.ca_cert,
        &client_paths.client_cert,
        &client_paths.client_key,
    ));
    let runtime = runtime();
    runtime.block_on(async {
        assert!(
            run_handshake(acceptor, connector, "Test-Mac.local")
                .await
                .is_err()
        );
    });
}

#[test]
fn handshake_fails_with_wrong_server_name() {
    let temp = TempDir::new("wrong-server-name");
    let paths = generate_pki(&temp.pki_dir(), "Test-Mac").unwrap();
    let acceptor = tls_acceptor(&paths).unwrap();
    let connector = tls_connector(&paths).unwrap();
    let runtime = runtime();
    runtime.block_on(async {
        assert!(
            run_handshake(acceptor, connector, "wrong.example")
                .await
                .is_err()
        );
    });
}
