use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use libreminders::pki::{
    CA_COMMON_NAME, CLIENT_COMMON_NAME, PkiError, PkiPaths, generate_pki, generate_pki_at,
    validate_pki,
};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::CertificateDer;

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
        let path = base.join(format!("pki-{name}-{}-{unique}", std::process::id()));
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

fn common_names(der: &[u8]) -> Vec<String> {
    const OID: [u8; 5] = [0x06, 0x03, 0x55, 0x04, 0x03];
    let mut names = Vec::new();
    let mut index = 0;
    while index + OID.len() < der.len() {
        if der[index..index + OID.len()] == OID {
            let mut cursor = index + OID.len();
            let tag = der[cursor];
            cursor += 1;
            if matches!(tag, 0x0c | 0x13 | 0x16) {
                let length = der[cursor] as usize;
                cursor += 1;
                if length & 0x80 == 0 && cursor + length <= der.len() {
                    names.push(String::from_utf8_lossy(&der[cursor..cursor + length]).into());
                }
            }
        }
        index += 1;
    }
    names
}

fn read_cert(path: &std::path::Path) -> CertificateDer<'static> {
    CertificateDer::from_pem_file(path).unwrap()
}

#[test]
fn generate_creates_private_pki_files_with_expected_names() {
    let temp = TempDir::new("generate");
    let dir = temp.pki_dir();
    let paths = generate_pki(&dir, "Test-Mac").unwrap();
    assert_eq!(paths, PkiPaths::new(&dir));
    for path in paths.files() {
        let mode = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{}", path.display());
    }
    let dir_mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700);
    let ca_cert = read_cert(&paths.ca_cert);
    assert!(common_names(ca_cert.as_ref()).contains(&CA_COMMON_NAME.to_string()));
    let client_cert = read_cert(&paths.client_cert);
    assert!(common_names(client_cert.as_ref()).contains(&CLIENT_COMMON_NAME.to_string()));
    let server_cert = read_cert(&paths.server_cert);
    let server_names = common_names(server_cert.as_ref());
    assert!(server_names.contains(&"Test-Mac.local".to_string()));
    let server_der = server_cert.as_ref();
    assert!(server_der.windows("Test-Mac.local".len()).any(|window| window == b"Test-Mac.local"));
    assert!(server_der.windows("*.local".len()).any(|window| window == b"*.local"));
}

#[test]
fn generated_set_validates_for_server_name() {
    let temp = TempDir::new("validate");
    let paths = generate_pki(&temp.pki_dir(), "Test-Mac").unwrap();
    validate_pki(&paths, "Test-Mac.local").unwrap();
    validate_pki(&paths, "test-mac.local.").unwrap();
}

#[test]
fn generate_never_overwrites_existing_files() {
    let temp = TempDir::new("no-overwrite");
    let dir = temp.pki_dir();
    let paths = generate_pki(&dir, "Test-Mac").unwrap();
    let before: Vec<Vec<u8>> = paths
        .files()
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect();
    let error = generate_pki(&dir, "Test-Mac").unwrap_err();
    assert!(matches!(error, PkiError::AlreadyExists(_)));
    let after: Vec<Vec<u8>> = paths
        .files()
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect();
    assert_eq!(before, after);
}

#[test]
fn generate_refuses_partial_existing_set_without_creating_more_files() {
    let temp = TempDir::new("partial");
    let dir = temp.pki_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let paths = PkiPaths::new(&dir);
    std::fs::write(&paths.client_cert, b"existing").unwrap();
    let error = generate_pki(&dir, "Test-Mac").unwrap_err();
    assert!(matches!(error, PkiError::AlreadyExists(_)));
    assert!(paths.client_cert.exists());
    for path in paths.files() {
        if path != paths.client_cert {
            assert!(!path.exists(), "{}", path.display());
        }
    }
}

#[test]
fn generate_at_fixed_time_validates_with_current_clock() {
    let temp = TempDir::new("validity");
    let now = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000);
    let paths = generate_pki_at(&temp.pki_dir(), "Test-Mac", now).unwrap();
    validate_pki(&paths, "Test-Mac.local").unwrap();
    let metadata = std::fs::metadata(&paths.ca_cert).unwrap();
    assert!(metadata.len() > 0);
}

#[test]
fn validate_rejects_wrong_server_name() {
    let temp = TempDir::new("wrong-name");
    let paths = generate_pki(&temp.pki_dir(), "Test-Mac").unwrap();
    let error = validate_pki(&paths, "wrong.example").unwrap_err();
    assert!(matches!(error, PkiError::Handshake(_)));
}

#[test]
fn validate_rejects_missing_file() {
    let temp = TempDir::new("missing");
    let paths = generate_pki(&temp.pki_dir(), "Test-Mac").unwrap();
    std::fs::remove_file(&paths.server_key).unwrap();
    let error = validate_pki(&paths, "Test-Mac.local").unwrap_err();
    assert_eq!(error, PkiError::Missing(paths.server_key));
}

#[test]
fn validate_rejects_insecure_file_mode() {
    let temp = TempDir::new("mode");
    let paths = generate_pki(&temp.pki_dir(), "Test-Mac").unwrap();
    std::fs::set_permissions(&paths.client_key, std::fs::Permissions::from_mode(0o644)).unwrap();
    let error = validate_pki(&paths, "Test-Mac.local").unwrap_err();
    assert_eq!(
        error,
        PkiError::InsecureMode {
            path: paths.client_key,
            mode: 0o644,
        }
    );
}

#[test]
fn validate_rejects_mismatched_private_key() {
    let temp = TempDir::new("mismatch");
    let paths = generate_pki(&temp.pki_dir(), "Test-Mac").unwrap();
    let wrong_key = std::fs::read(&paths.client_key).unwrap();
    std::fs::write(&paths.server_key, wrong_key).unwrap();
    std::fs::set_permissions(&paths.server_key, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(validate_pki(&paths, "Test-Mac.local").is_err());
}

#[test]
fn generate_rejects_invalid_local_hostname() {
    let temp = TempDir::new("hostname");
    let error = generate_pki(&temp.pki_dir(), "bad host").unwrap_err();
    assert!(matches!(error, PkiError::InvalidHostname(_)));
    let error = generate_pki(&temp.pki_dir(), "bad_host").unwrap_err();
    assert!(matches!(error, PkiError::InvalidHostname(_)));
}
