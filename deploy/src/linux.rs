use std::path::PathBuf;

use libreminders::paths;

use crate::{fsutil, Bundle, DeployError, Result};

pub const PLUGIN_SUBDIR: &str = "/config/opencode/plugins/reminders-bridge";
pub const PLUGIN_FILE_NAME: &str = "index.ts";
pub const STDIO_BINARY_MODE: u32 = 0o755;
pub const PRIVATE_FILE_MODE: u32 = 0o600;
pub const PLUGIN_FILE_MODE: u32 = 0o644;

#[derive(Debug, Clone)]
pub struct LinuxPaths {
    pub install_dir: PathBuf,
    pub plugin_dir: PathBuf,
}

impl Default for LinuxPaths {
    fn default() -> Self {
        Self {
            install_dir: PathBuf::from(paths::LINUX_INSTALL_DIR),
            plugin_dir: PathBuf::from(PLUGIN_SUBDIR),
        }
    }
}

impl LinuxPaths {
    pub fn bin_path(&self) -> PathBuf {
        self.install_dir.join("bin").join("reminders-mcp")
    }

    pub fn ca_cert(&self) -> PathBuf {
        self.install_dir.join(paths::CA_CERT_FILE_NAME)
    }

    pub fn client_cert(&self) -> PathBuf {
        self.install_dir.join(paths::CLIENT_CERT_FILE_NAME)
    }

    pub fn client_key(&self) -> PathBuf {
        self.install_dir.join(paths::CLIENT_KEY_FILE_NAME)
    }

    pub fn plugin_file(&self) -> PathBuf {
        self.plugin_dir.join(PLUGIN_FILE_NAME)
    }
}

#[derive(Debug, Clone)]
pub struct LinuxOutcome {
    pub installed: Vec<PathBuf>,
    pub guidance: String,
}

pub fn stage_linux(paths: &LinuxPaths, bundle: &Bundle, force: bool) -> Result<LinuxOutcome> {
    let source_bin = bundle.path("linux/bin/reminders-mcp");
    let source_plugin = bundle
        .path("linux/plugin")
        .join("reminders-bridge")
        .join(PLUGIN_FILE_NAME);
    let source_ca = bundle.path("client").join(paths::CA_CERT_FILE_NAME);
    let source_cert = bundle.path("client").join(paths::CLIENT_CERT_FILE_NAME);
    let source_key = bundle.path("client").join(paths::CLIENT_KEY_FILE_NAME);
    fsutil::require_regular_file(&source_bin, "bundle linux reminders-mcp")?;
    fsutil::require_regular_file(&source_plugin, "bundle linux plugin")?;
    fsutil::require_regular_file(&source_ca, "bundle client ca.crt")?;
    fsutil::require_regular_file(&source_cert, "bundle client client.crt")?;
    fsutil::require_regular_file(&source_key, "bundle client client.key")?;

    let key_bytes = fsutil::read_bytes(&source_key)?;
    let destination_key = paths.client_key();
    if fsutil::path_exists(&destination_key)? {
        fsutil::require_regular_file(&destination_key, "installed client.key")?;
        let existing = fsutil::read_bytes(&destination_key)?;
        if existing != key_bytes && !force {
            return Err(DeployError::new(format!(
                "existing client key {} differs from the bundle key; rerun with --force to overwrite",
                destination_key.display()
            )));
        }
    }

    fsutil::ensure_dir(&paths.install_dir)?;
    fsutil::ensure_dir(&paths.install_dir.join("bin"))?;
    fsutil::ensure_dir(&paths.plugin_dir)?;

    let mut installed = Vec::new();
    let bin_bytes = fsutil::read_bytes(&source_bin)?;
    fsutil::write_atomic(&paths.bin_path(), &bin_bytes, STDIO_BINARY_MODE)?;
    installed.push(paths.bin_path());

    let ca_bytes = fsutil::read_bytes(&source_ca)?;
    fsutil::write_atomic(&paths.ca_cert(), &ca_bytes, PRIVATE_FILE_MODE)?;
    installed.push(paths.ca_cert());

    let cert_bytes = fsutil::read_bytes(&source_cert)?;
    fsutil::write_atomic(&paths.client_cert(), &cert_bytes, PRIVATE_FILE_MODE)?;
    installed.push(paths.client_cert());

    fsutil::write_atomic(&destination_key, &key_bytes, PRIVATE_FILE_MODE)?;
    installed.push(destination_key);

    let plugin_bytes = fsutil::read_bytes(&source_plugin)?;
    fsutil::write_atomic(&paths.plugin_file(), &plugin_bytes, PLUGIN_FILE_MODE)?;
    installed.push(paths.plugin_file());

    fsutil::verify_file_mode(&paths.bin_path(), STDIO_BINARY_MODE)?;
    fsutil::verify_file_mode(&paths.ca_cert(), PRIVATE_FILE_MODE)?;
    fsutil::verify_file_mode(&paths.client_cert(), PRIVATE_FILE_MODE)?;
    fsutil::verify_file_mode(&paths.client_key(), PRIVATE_FILE_MODE)?;
    fsutil::verify_file_mode(&paths.plugin_file(), PLUGIN_FILE_MODE)?;

    let guidance = format!(
        "Reload OpenCode to load the reminders plugin from {} (restart the OpenCode server or start a new session).",
        paths.plugin_file().display()
    );
    Ok(LinuxOutcome {
        installed,
        guidance,
    })
}
