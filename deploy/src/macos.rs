use std::ffi::CStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use libreminders::{generate_pki, paths, PkiPaths};

use crate::signing::{
    ensure_signing_identity, SIGNER_CERT_FILE_NAME, SIGNER_KEY_FILE_NAME, SIGNER_P12_FILE_NAME,
};
use crate::{fsutil, Bundle, DeployError, Result};

pub const REMINDERS_APP_NAME: &str = "RemindersBridge.app";
pub const LAUNCH_AGENT_LABEL: &str = "cc.cmposer.reminders-bridge";
pub const LAUNCH_AGENT_PLIST_FILE_NAME: &str = "cc.cmposer.reminders-bridge.plist";
pub const SIGNING_DIR_NAME: &str = "signing";
pub const CLIENT_DIR_NAME: &str = "client";
pub const SIGNER_P12_PASSPHRASE: &str = "reminders-bridge";
pub const CHECK_TIMEOUT_SECONDS: u64 = 30;
const CHECK_POLL_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone)]
pub struct MacPaths {
    pub home: PathBuf,
    pub app_support: PathBuf,
    pub launch_agents: PathBuf,
}

impl MacPaths {
    pub fn for_home(home: &Path) -> Self {
        Self {
            home: home.to_path_buf(),
            app_support: home.join(paths::APP_SUPPORT_DIR),
            launch_agents: home.join("Library/LaunchAgents"),
        }
    }

    pub fn app_bundle(&self) -> PathBuf {
        self.app_support.join(REMINDERS_APP_NAME)
    }

    pub fn config(&self) -> PathBuf {
        self.app_support.join(paths::CONFIG_FILE_NAME)
    }

    pub fn pki(&self) -> PkiPaths {
        PkiPaths::new(self.app_support.join(paths::PKI_DIR_NAME))
    }

    pub fn signing_dir(&self) -> PathBuf {
        self.app_support.join(SIGNING_DIR_NAME)
    }

    pub fn plist(&self) -> PathBuf {
        self.launch_agents.join(LAUNCH_AGENT_PLIST_FILE_NAME)
    }

    pub fn app_executable(&self) -> PathBuf {
        self.app_bundle()
            .join("Contents")
            .join("MacOS")
            .join("reminders-bridge")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckOutcome {
    pub success: bool,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
}

#[derive(Debug, Clone)]
pub struct MacOutcome {
    pub staged: Vec<PathBuf>,
    pub check: CheckOutcome,
    pub guidance: String,
}

pub fn local_hostname() -> Result<String> {
    let mut buffer = [0u8; 256];
    let status = unsafe {
        libc::gethostname(
            buffer.as_mut_ptr() as *mut libc::c_char,
            buffer.len() as libc::size_t,
        )
    };
    if status != 0 {
        return Err(DeployError::new(
            "failed to read the local hostname with gethostname",
        ));
    }
    let c_string = CStr::from_bytes_until_nul(&buffer)
        .map_err(|_| DeployError::new("local hostname is not NUL-terminated"))?;
    let hostname = c_string
        .to_str()
        .map_err(|_| DeployError::new("local hostname is not valid UTF-8"))?
        .trim()
        .to_string();
    if hostname.is_empty() {
        return Err(DeployError::new("local hostname is empty"));
    }
    Ok(hostname)
}

pub fn run_check_process(binary: &Path) -> Result<CheckOutcome> {
    let mut child = Command::new(binary)
        .arg("--check")
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| {
            DeployError::new(format!(
                "failed to run {} --check: {error}",
                binary.display()
            ))
        })?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(CheckOutcome {
                    success: status.success(),
                    exit_code: status.code(),
                    timed_out: false,
                });
            }
            Ok(None) => {
                if start.elapsed() >= Duration::from_secs(CHECK_TIMEOUT_SECONDS) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(CheckOutcome {
                        success: false,
                        exit_code: None,
                        timed_out: true,
                    });
                }
                std::thread::sleep(CHECK_POLL_INTERVAL);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(DeployError::new(format!(
                    "failed to wait for {} --check: {error}",
                    binary.display()
                )));
            }
        }
    }
}

pub fn stage_macos(
    paths: &MacPaths,
    bundle: &Bundle,
    local_hostname: &str,
    check: &mut dyn FnMut(&Path) -> Result<CheckOutcome>,
) -> Result<MacOutcome> {
    let source_app = bundle.path("mac").join(REMINDERS_APP_NAME);
    let source_config = bundle.path("mac").join(paths::CONFIG_FILE_NAME);
    let source_plist = bundle.path("mac").join(LAUNCH_AGENT_PLIST_FILE_NAME);
    let source_executable = source_app.join("Contents/MacOS/reminders-bridge");
    let source_info_plist = source_app.join("Contents/Info.plist");
    fsutil::require_regular_dir(&source_app, "bundle app")?;
    fsutil::require_regular_file(&source_executable, "bundle app executable")?;
    fsutil::require_regular_file(&source_info_plist, "bundle app Info.plist")?;
    fsutil::require_regular_file(&source_config, "bundle mac config.json")?;
    fsutil::require_regular_file(&source_plist, "bundle LaunchAgent plist")?;

    fsutil::ensure_dir(&paths.app_support)?;
    fsutil::ensure_dir(&paths.launch_agents)?;

    copy_tree(&source_app, &paths.app_bundle())?;
    let mut staged = vec![paths.app_bundle()];

    stage_config(&source_config, &paths.config())?;
    staged.push(paths.config());

    let pki = paths.pki();
    ensure_pki(&pki, local_hostname)?;
    staged.push(pki.dir.clone());

    ensure_signing_identity(&paths.signing_dir())?;
    staged.push(paths.signing_dir());

    write_client_bundle(bundle, &pki)?;
    staged.push(bundle.path(CLIENT_DIR_NAME));

    let plist_bytes = fsutil::read_bytes(&source_plist)?;
    fsutil::write_atomic(&paths.plist(), &plist_bytes, 0o644)?;
    staged.push(paths.plist());

    let executable = paths.app_executable();
    fsutil::require_regular_file(&executable, "staged app executable")?;
    let check_outcome = check(&executable)?;

    let guidance = mac_guidance(paths);
    Ok(MacOutcome {
        staged,
        check: check_outcome,
        guidance,
    })
}

fn stage_config(source: &Path, destination: &Path) -> Result<()> {
    if fsutil::path_exists(destination)? {
        fsutil::enforce_file_mode(destination, 0o600)?;
        return Ok(());
    }
    let bytes = fsutil::read_bytes(source)?;
    fsutil::write_atomic(destination, &bytes, 0o600)?;
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    fsutil::ensure_dir(destination)?;
    fsutil::enforce_dir_mode(destination, 0o755)?;
    let mut entries = fs::read_dir(source)
        .map_err(|error| DeployError::new(format!("failed to read {}: {error}", source.display())))?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|error| DeployError::new(format!("failed to read {}: {error}", source.display())))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry.file_type().map_err(|error| {
            DeployError::new(format!(
                "failed to inspect {}: {error}",
                entry.path().display()
            ))
        })?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_tree(&source_path, &destination_path)?;
        } else if file_type.is_file() {
            let metadata = entry.metadata().map_err(|error| {
                DeployError::new(format!(
                    "failed to inspect {}: {error}",
                    source_path.display()
                ))
            })?;
            let executable = metadata.permissions().mode() & 0o111 != 0;
            let mode = if executable { 0o755 } else { 0o644 };
            let bytes = fsutil::read_bytes(&source_path)?;
            fsutil::write_atomic(&destination_path, &bytes, mode)?;
        } else {
            return Err(DeployError::new(format!(
                "unsupported entry in app bundle: {}",
                source_path.display()
            )));
        }
    }
    Ok(())
}

fn ensure_pki(pki: &PkiPaths, local_hostname: &str) -> Result<()> {
    let files = pki.files();
    let mut present = 0usize;
    for path in files.iter() {
        if fsutil::path_exists(path)? {
            present += 1;
        }
    }
    if present == 0 {
        generate_pki(&pki.dir, local_hostname)
            .map_err(|error| DeployError::new(format!("PKI generation failed: {error}")))?;
    } else if present != files.len() {
        return Err(DeployError::new(format!(
            "incomplete PKI set in {}; refusing to overwrite",
            pki.dir.display()
        )));
    }
    fsutil::enforce_dir_mode(&pki.dir, 0o700)?;
    for path in files.iter() {
        fsutil::enforce_file_mode(path, 0o600)?;
    }
    Ok(())
}

fn write_client_bundle(bundle: &Bundle, pki: &PkiPaths) -> Result<()> {
    let client_dir = bundle.path(CLIENT_DIR_NAME);
    fsutil::ensure_dir(&client_dir)?;
    fsutil::enforce_dir_mode(&client_dir, 0o700)?;
    let entries = [
        (&pki.ca_cert, paths::CA_CERT_FILE_NAME),
        (&pki.client_cert, paths::CLIENT_CERT_FILE_NAME),
        (&pki.client_key, paths::CLIENT_KEY_FILE_NAME),
    ];
    for (source, name) in entries {
        let bytes = fsutil::read_bytes(source)?;
        fsutil::write_atomic(&client_dir.join(name), &bytes, 0o600)?;
    }
    Ok(())
}

fn shell_quote(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\'', "'\\''");
    format!("'{text}'")
}

fn mac_guidance(paths: &MacPaths) -> String {
    let signing_dir = paths.signing_dir();
    let cert = shell_quote(&signing_dir.join(SIGNER_CERT_FILE_NAME));
    let key = shell_quote(&signing_dir.join(SIGNER_KEY_FILE_NAME));
    let p12 = shell_quote(&signing_dir.join(SIGNER_P12_FILE_NAME));
    let keychain = shell_quote(&paths.home.join("Library/Keychains/login.keychain-db"));
    let app = shell_quote(&paths.app_bundle());
    let plist = shell_quote(&paths.plist());
    format!(
        "Signing identity and launch commands (deploy did not run them):\n\
/usr/bin/openssl pkcs12 -export -inkey {key} -in {cert} -out {p12} -passout pass:{passphrase} -name '{name}'\n\
/usr/bin/security import {p12} -k {keychain} -P {passphrase} -T /usr/bin/codesign\n\
/usr/bin/security set-key-partition-list -S apple-tool:,apple: -s {keychain}\n\
/usr/bin/security add-trusted-cert -r trustRoot -k {keychain} {cert}\n\
/usr/bin/security find-identity -p codesigning {keychain}\n\
/usr/bin/codesign --force --sign '<SHA-1 from find-identity>' --timestamp=none {app}\n\
/usr/bin/codesign --verify --strict --deep {app}\n\
/bin/launchctl bootstrap gui/$(id -u) {plist}\n\
/bin/launchctl kickstart -k gui/$(id -u)/{label}\n",
        key = key,
        cert = cert,
        p12 = p12,
        passphrase = SIGNER_P12_PASSPHRASE,
        name = crate::signing::SIGNER_COMMON_NAME,
        keychain = keychain,
        app = app,
        plist = plist,
        label = LAUNCH_AGENT_LABEL,
    )
}
