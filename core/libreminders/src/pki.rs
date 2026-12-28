use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose,
};
use time::{Duration, OffsetDateTime};

use crate::paths;

pub const CA_COMMON_NAME: &str = "Reminders Bridge CA";
pub const CLIENT_COMMON_NAME: &str = "opencode-connor-debian";
pub const SERVER_WILDCARD_SAN: &str = "*.local";
pub const CERT_VALIDITY_DAYS: i64 = 3653;

const CLOCK_SKEW_BACKDATE_DAYS: i64 = 1;
const PRIVATE_FILE_MODE: u32 = 0o600;
const PKI_DIR_MODE: u32 = 0o700;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PkiError {
    AlreadyExists(PathBuf),
    Missing(PathBuf),
    NotRegularFile(PathBuf),
    InsecureMode { path: PathBuf, mode: u32 },
    Io { path: PathBuf, message: String },
    InvalidHostname(String),
    InvalidPem { path: PathBuf, message: String },
    Generation(String),
    Tls(String),
    Handshake(String),
}

impl fmt::Display for PkiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyExists(path) => write!(formatter, "PKI file already exists: {}", path.display()),
            Self::Missing(path) => write!(formatter, "PKI file is missing: {}", path.display()),
            Self::NotRegularFile(path) => {
                write!(formatter, "PKI path is not a regular file: {}", path.display())
            }
            Self::InsecureMode { path, mode } => write!(
                formatter,
                "PKI file {} has mode {:o}, expected 600",
                path.display(),
                mode
            ),
            Self::Io { path, message } => {
                write!(formatter, "PKI I/O error on {}: {message}", path.display())
            }
            Self::InvalidHostname(message) => write!(formatter, "invalid hostname: {message}"),
            Self::InvalidPem { path, message } => {
                write!(formatter, "invalid PEM in {}: {message}", path.display())
            }
            Self::Generation(message) => write!(formatter, "certificate generation failed: {message}"),
            Self::Tls(message) => write!(formatter, "TLS configuration failed: {message}"),
            Self::Handshake(message) => write!(formatter, "PKI validation failed: {message}"),
        }
    }
}

impl std::error::Error for PkiError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkiPaths {
    pub dir: PathBuf,
    pub ca_cert: PathBuf,
    pub ca_key: PathBuf,
    pub server_cert: PathBuf,
    pub server_key: PathBuf,
    pub client_cert: PathBuf,
    pub client_key: PathBuf,
}

impl PkiPaths {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        Self {
            ca_cert: dir.join(paths::CA_CERT_FILE_NAME),
            ca_key: dir.join(paths::CA_KEY_FILE_NAME),
            server_cert: dir.join(paths::SERVER_CERT_FILE_NAME),
            server_key: dir.join(paths::SERVER_KEY_FILE_NAME),
            client_cert: dir.join(paths::CLIENT_CERT_FILE_NAME),
            client_key: dir.join(paths::CLIENT_KEY_FILE_NAME),
            dir,
        }
    }

    pub fn files(&self) -> [&Path; 6] {
        [
            &self.ca_cert,
            &self.ca_key,
            &self.server_cert,
            &self.server_key,
            &self.client_cert,
            &self.client_key,
        ]
    }
}

pub fn generate_pki(dir: &Path, local_hostname: &str) -> Result<PkiPaths, PkiError> {
    generate_pki_at(dir, local_hostname, SystemTime::now())
}

pub fn generate_pki_at(
    dir: &Path,
    local_hostname: &str,
    now: SystemTime,
) -> Result<PkiPaths, PkiError> {
    let local_hostname = normalize_local_hostname(local_hostname)?;
    let server_name = format!("{local_hostname}.local");
    let paths = PkiPaths::new(dir);
    for path in paths.files() {
        if fs::symlink_metadata(path).is_ok() {
            return Err(PkiError::AlreadyExists(path.to_path_buf()));
        }
    }

    let now = OffsetDateTime::from(now);
    let not_before = now - Duration::days(CLOCK_SKEW_BACKDATE_DAYS);
    let not_after = now + Duration::days(CERT_VALIDITY_DAYS);

    let ca_key = KeyPair::generate().map_err(generation_error)?;
    let ca_params = ca_params(not_before, not_after);
    let ca_cert = ca_params.self_signed(&ca_key).map_err(generation_error)?;
    let issuer = Issuer::from_params(&ca_params, &ca_key);

    let server_key = KeyPair::generate().map_err(generation_error)?;
    let server_params = server_params(&server_name, not_before, not_after)?;
    let server_cert = server_params
        .signed_by(&server_key, &issuer)
        .map_err(generation_error)?;

    let client_key = KeyPair::generate().map_err(generation_error)?;
    let client_params = client_params(not_before, not_after);
    let client_cert = client_params
        .signed_by(&client_key, &issuer)
        .map_err(generation_error)?;

    let files = [
        (&paths.ca_key, ca_key.serialize_pem()),
        (&paths.ca_cert, ca_cert.pem()),
        (&paths.server_key, server_key.serialize_pem()),
        (&paths.server_cert, server_cert.pem()),
        (&paths.client_key, client_key.serialize_pem()),
        (&paths.client_cert, client_cert.pem()),
    ];

    fs::create_dir_all(&paths.dir).map_err(|error| io_error(&paths.dir, error))?;
    fs::set_permissions(&paths.dir, fs::Permissions::from_mode(PKI_DIR_MODE))
        .map_err(|error| io_error(&paths.dir, error))?;
    write_new_files(&files)?;
    Ok(paths)
}

pub fn validate_pki(paths: &PkiPaths, server_name: &str) -> Result<(), PkiError> {
    for path in paths.files() {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(PkiError::Missing(path.to_path_buf()));
            }
            Err(error) => return Err(io_error(path, error)),
        };
        if !metadata.is_file() {
            return Err(PkiError::NotRegularFile(path.to_path_buf()));
        }
        let mode = metadata.permissions().mode() & 0o777;
        if mode != PRIVATE_FILE_MODE {
            return Err(PkiError::InsecureMode {
                path: path.to_path_buf(),
                mode,
            });
        }
    }
    let server_name = crate::tls::server_name_from_srv_target(server_name)?;
    let server = crate::tls::server_config(paths)?;
    let client = crate::tls::client_config(paths)?;
    crate::tls::handshake_in_memory(server, client, server_name)
}

fn normalize_local_hostname(local_hostname: &str) -> Result<String, PkiError> {
    let trimmed = local_hostname.trim();
    let short = trimmed.strip_suffix(".local").unwrap_or(trimmed);
    if short.is_empty() {
        return Err(PkiError::InvalidHostname(
            "local hostname must not be empty".to_string(),
        ));
    }
    if !short
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return Err(PkiError::InvalidHostname(format!(
            "local hostname contains unsupported characters: {trimmed}"
        )));
    }
    Ok(short.to_string())
}

fn distinguished_name(common_name: &str) -> DistinguishedName {
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, common_name);
    name
}

fn ca_params(not_before: OffsetDateTime, not_after: OffsetDateTime) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.not_before = not_before;
    params.not_after = not_after;
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.distinguished_name = distinguished_name(CA_COMMON_NAME);
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    params
}

fn server_params(
    server_name: &str,
    not_before: OffsetDateTime,
    not_after: OffsetDateTime,
) -> Result<CertificateParams, PkiError> {
    let mut params = CertificateParams::new(vec![
        server_name.to_string(),
        SERVER_WILDCARD_SAN.to_string(),
    ])
    .map_err(generation_error)?;
    params.not_before = not_before;
    params.not_after = not_after;
    params.is_ca = IsCa::ExplicitNoCa;
    params.distinguished_name = distinguished_name(server_name);
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;
    Ok(params)
}

fn client_params(not_before: OffsetDateTime, not_after: OffsetDateTime) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.not_before = not_before;
    params.not_after = not_after;
    params.is_ca = IsCa::ExplicitNoCa;
    params.distinguished_name = distinguished_name(CLIENT_COMMON_NAME);
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    params.use_authority_key_identifier_extension = true;
    params
}

fn write_new_files(files: &[(&PathBuf, String)]) -> Result<(), PkiError> {
    let mut created: Vec<PathBuf> = Vec::new();
    for (path, contents) in files {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(PRIVATE_FILE_MODE);
        let mut file = match options.open(path) {
            Ok(file) => file,
            Err(error) => {
                cleanup(&created);
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    return Err(PkiError::AlreadyExists((*path).clone()));
                }
                return Err(io_error(path, error));
            }
        };
        created.push((*path).clone());
        if let Err(error) = file.write_all(contents.as_bytes()) {
            cleanup(&created);
            return Err(io_error(path, error));
        }
        if let Err(error) = file.sync_all() {
            cleanup(&created);
            return Err(io_error(path, error));
        }
        if let Err(error) = fs::set_permissions(path, fs::Permissions::from_mode(PRIVATE_FILE_MODE))
        {
            cleanup(&created);
            return Err(io_error(path, error));
        }
    }
    Ok(())
}

fn cleanup(created: &[PathBuf]) {
    for path in created {
        let _ = fs::remove_file(path);
    }
}

fn generation_error(error: rcgen::Error) -> PkiError {
    PkiError::Generation(error.to_string())
}

fn io_error(path: &Path, error: std::io::Error) -> PkiError {
    PkiError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}
