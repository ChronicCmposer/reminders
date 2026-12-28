use std::path::{Path, PathBuf};

use crate::{fsutil, DeployError, Result};

pub const BUILD_INFO_FILE_NAME: &str = "BUILD-INFO";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    root: PathBuf,
}

impl Bundle {
    pub fn open(root: &Path) -> Result<Self> {
        let build_info = root.join(BUILD_INFO_FILE_NAME);
        fsutil::require_regular_file(&build_info, "bundle BUILD-INFO")?;
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }
}

pub fn find_bundle(current_exe_dir: &Path, home: &Path) -> Result<Bundle> {
    let downloads = home.join("Downloads").join("reminders-bridge");
    let candidates = [current_exe_dir.to_path_buf(), downloads.clone()];
    for candidate in candidates {
        if candidate.join(BUILD_INFO_FILE_NAME).is_file() {
            return Bundle::open(&candidate);
        }
    }
    Err(DeployError::new(format!(
        "release bundle not found next to the binary ({}) or in {}",
        current_exe_dir.display(),
        downloads.display()
    )))
}
