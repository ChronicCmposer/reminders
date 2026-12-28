use std::fs;
use std::path::Path;
use std::time::SystemTime;

use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose,
};
use time::{Duration, OffsetDateTime};

use crate::{fsutil, DeployError, Result};

pub const SIGNER_CERT_FILE_NAME: &str = "RemindersBridgeSigner.crt";
pub const SIGNER_KEY_FILE_NAME: &str = "RemindersBridgeSigner.key";
pub const SIGNER_P12_FILE_NAME: &str = "RemindersBridgeSigner.p12";
pub const SIGNER_COMMON_NAME: &str = "Reminders Bridge Signer";
pub const SIGNER_VALIDITY_DAYS: i64 = 3653;
const SIGNER_BACKDATE_DAYS: i64 = 1;

pub fn ensure_signing_identity(dir: &Path) -> Result<()> {
    let cert_path = dir.join(SIGNER_CERT_FILE_NAME);
    let key_path = dir.join(SIGNER_KEY_FILE_NAME);
    let cert_exists = fsutil::path_exists(&cert_path)?;
    let key_exists = fsutil::path_exists(&key_path)?;
    match (cert_exists, key_exists) {
        (true, true) => {}
        (false, false) => {
            fsutil::ensure_dir(dir)?;
            fsutil::enforce_dir_mode(dir, 0o700)?;
            generate_signing_identity(&cert_path, &key_path)?;
        }
        _ => {
            return Err(DeployError::new(format!(
                "incomplete signing identity in {}; refusing to overwrite",
                dir.display()
            )));
        }
    }
    fsutil::enforce_dir_mode(dir, 0o700)?;
    fsutil::enforce_file_mode(&cert_path, 0o600)?;
    fsutil::enforce_file_mode(&key_path, 0o600)?;
    Ok(())
}

fn generate_signing_identity(cert_path: &Path, key_path: &Path) -> Result<()> {
    let key_pair = KeyPair::generate()
        .map_err(|error| DeployError::new(format!("signing key generation failed: {error}")))?;
    let now = OffsetDateTime::from(SystemTime::now());
    let mut params = CertificateParams::default();
    params.not_before = now - Duration::days(SIGNER_BACKDATE_DAYS);
    params.not_after = now + Duration::days(SIGNER_VALIDITY_DAYS);
    params.is_ca = IsCa::ExplicitNoCa;
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, SIGNER_COMMON_NAME);
    params.distinguished_name = name;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::CodeSigning];
    let certificate = params
        .self_signed(&key_pair)
        .map_err(|error| DeployError::new(format!("signing certificate generation failed: {error}")))?;
    fsutil::write_new_file(key_path, key_pair.serialize_pem().as_bytes(), 0o600)?;
    if let Err(error) = fsutil::write_new_file(cert_path, certificate.pem().as_bytes(), 0o600) {
        let _ = fs::remove_file(key_path);
        return Err(error);
    }
    Ok(())
}
