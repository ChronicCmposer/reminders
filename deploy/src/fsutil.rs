use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{DeployError, Result};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteStatus {
    Created,
    Updated,
    Unchanged,
}

fn io_error(path: &Path, action: &str, error: io::Error) -> DeployError {
    DeployError::new(format!(
        "failed to {action} {}: {error}",
        path.display()
    ))
}

pub fn path_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io_error(path, "inspect", error)),
    }
}

pub fn require_regular_file(path: &Path, label: &str) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => Ok(()),
        Ok(_) => Err(DeployError::new(format!(
            "{label} is not a regular file: {}",
            path.display()
        ))),
        Err(error) => Err(DeployError::new(format!(
            "{label} is missing at {}: {error}",
            path.display()
        ))),
    }
}

pub fn require_regular_dir(path: &Path, label: &str) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_dir() => Ok(()),
        Ok(_) => Err(DeployError::new(format!(
            "{label} is not a directory: {}",
            path.display()
        ))),
        Err(error) => Err(DeployError::new(format!(
            "{label} is missing at {}: {error}",
            path.display()
        ))),
    }
}

pub fn ensure_dir(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_dir() => Ok(()),
        Ok(_) => Err(DeployError::new(format!(
            "path exists and is not a directory: {}",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(path).map_err(|error| io_error(path, "create directory", error))
        }
        Err(error) => Err(io_error(path, "inspect", error)),
    }
}

pub fn file_mode(path: &Path) -> Result<u32> {
    let metadata = fs::symlink_metadata(path).map_err(|error| io_error(path, "inspect", error))?;
    if !metadata.file_type().is_file() {
        return Err(DeployError::new(format!(
            "path is not a regular file: {}",
            path.display()
        )));
    }
    Ok(metadata.permissions().mode() & 0o777)
}

pub fn enforce_file_mode(path: &Path, mode: u32) -> Result<()> {
    require_regular_file(path, "staged file")?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|error| io_error(path, "set permissions on", error))?;
    verify_file_mode(path, mode)
}

pub fn verify_file_mode(path: &Path, expected: u32) -> Result<()> {
    let actual = file_mode(path)?;
    if actual != expected {
        return Err(DeployError::new(format!(
            "file {} has mode {:o}, expected {:o}",
            path.display(),
            actual,
            expected
        )));
    }
    Ok(())
}

pub fn enforce_dir_mode(path: &Path, mode: u32) -> Result<()> {
    require_regular_dir(path, "staged directory")?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|error| io_error(path, "set permissions on", error))?;
    verify_dir_mode(path, mode)
}

pub fn verify_dir_mode(path: &Path, expected: u32) -> Result<()> {
    let metadata = fs::symlink_metadata(path).map_err(|error| io_error(path, "inspect", error))?;
    if !metadata.file_type().is_dir() {
        return Err(DeployError::new(format!(
            "path is not a directory: {}",
            path.display()
        )));
    }
    let actual = metadata.permissions().mode() & 0o777;
    if actual != expected {
        return Err(DeployError::new(format!(
            "directory {} has mode {:o}, expected {:o}",
            path.display(),
            actual,
            expected
        )));
    }
    Ok(())
}

pub fn read_bytes(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|error| io_error(path, "read", error))
}

pub fn write_new_file(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                DeployError::new(format!(
                    "refusing to overwrite existing file: {}",
                    path.display()
                ))
            } else {
                io_error(path, "create", error)
            }
        })?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(io_error(path, "write", error));
    }
    drop(file);
    if let Err(error) = fs::set_permissions(path, fs::Permissions::from_mode(mode)) {
        let _ = fs::remove_file(path);
        return Err(io_error(path, "set permissions on", error));
    }
    verify_file_mode(path, mode)
}

pub fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<WriteStatus> {
    let existing = match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() {
                return Err(DeployError::new(format!(
                    "refusing to replace non-regular file: {}",
                    path.display()
                )));
            }
            Some(fs::read(path).map_err(|error| io_error(path, "read", error))?)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(io_error(path, "inspect", error)),
    };
    if let Some(current) = &existing {
        if current == bytes {
            enforce_file_mode(path, mode)?;
            return Ok(WriteStatus::Unchanged);
        }
    }
    let parent = path.parent().ok_or_else(|| {
        DeployError::new(format!("destination has no parent directory: {}", path.display()))
    })?;
    let name = path
        .file_name()
        .ok_or_else(|| DeployError::new(format!("destination has no file name: {}", path.display())))?
        .to_string_lossy();
    let temp_path: PathBuf = parent.join(format!(
        ".{name}.tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let write_result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::set_permissions(&temp_path, fs::Permissions::from_mode(mode))?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(io_error(path, "write", error));
    }
    if let Err(error) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(io_error(path, "replace", error));
    }
    verify_file_mode(path, mode)?;
    Ok(if existing.is_some() {
        WriteStatus::Updated
    } else {
        WriteStatus::Created
    })
}
