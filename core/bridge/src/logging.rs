use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use libreminders::{ErrorCode, ErrorDetail};
use tracing::Level;

use crate::log::LogSink;

pub const LOG_FILE_NAME: &str = "reminders-bridge.log";
pub const DEFAULT_MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
pub const DEFAULT_MAX_LOG_FILES: usize = 5;

const LOG_FILE_MODE: u32 = 0o600;
const LOG_DIR_MODE: u32 = 0o700;

pub struct SizeCappedWriter {
    directory: PathBuf,
    file_name: String,
    max_bytes: u64,
    max_files: usize,
    file: File,
    size: u64,
}

impl SizeCappedWriter {
    pub fn new(
        directory: &Path,
        file_name: &str,
        max_bytes: u64,
        max_files: usize,
    ) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        fs::set_permissions(directory, fs::Permissions::from_mode(LOG_DIR_MODE))?;
        let max_bytes = max_bytes.max(1);
        let max_files = max_files.max(1);
        let path = directory.join(file_name);
        let (file, size) = open_log_file(&path)?;
        Ok(Self {
            directory: directory.to_path_buf(),
            file_name: file_name.to_string(),
            max_bytes,
            max_files,
            file,
            size,
        })
    }

    pub fn path(&self) -> PathBuf {
        self.directory.join(&self.file_name)
    }

    fn numbered_path(&self, index: usize) -> PathBuf {
        self.directory
            .join(format!("{}.{index}", self.file_name))
    }

    fn rotate(&mut self) -> io::Result<()> {
        let current = self.path();
        self.file.flush()?;
        if self.max_files <= 1 {
            fs::remove_file(&current)?;
        } else {
            match fs::remove_file(self.numbered_path(self.max_files - 1)) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            for index in (1..self.max_files - 1).rev() {
                let from = self.numbered_path(index);
                let to = self.numbered_path(index + 1);
                if from.exists() {
                    fs::rename(from, to)?;
                }
            }
            if current.exists() {
                fs::rename(&current, self.numbered_path(1))?;
            }
        }
        let (file, size) = open_log_file(&current)?;
        self.file = file;
        self.size = size;
        Ok(())
    }
}

impl Write for SizeCappedWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !buf.is_empty()
            && self.size > 0
            && self.size.saturating_add(buf.len() as u64) > self.max_bytes
        {
            self.rotate()?;
        }
        let written = self.file.write(buf)?;
        self.size = self.size.saturating_add(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn open_log_file(path: &Path) -> io::Result<(File, u64)> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(LOG_FILE_MODE)
        .open(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(LOG_FILE_MODE))?;
    let size = file.metadata()?.len();
    Ok((file, size))
}

pub struct LoggingGuard {
    _guard: tracing_appender::non_blocking::WorkerGuard,
    sink: Arc<dyn LogSink>,
}

impl LoggingGuard {
    pub fn sink(&self) -> Arc<dyn LogSink> {
        self.sink.clone()
    }
}

struct TracingLogSink;

impl LogSink for TracingLogSink {
    fn info(&self, message: &str) {
        tracing::info!("{message}");
    }

    fn error(&self, message: &str) {
        tracing::error!("{message}");
    }
}

pub fn init_file_logging(directory: &Path, level: &str) -> Result<LoggingGuard, ErrorDetail> {
    init_file_logging_with(
        directory,
        level,
        DEFAULT_MAX_LOG_BYTES,
        DEFAULT_MAX_LOG_FILES,
    )
}

pub fn init_file_logging_with(
    directory: &Path,
    level: &str,
    max_bytes: u64,
    max_files: usize,
) -> Result<LoggingGuard, ErrorDetail> {
    let level = parse_level(level).ok_or_else(|| {
        ErrorDetail::new(
            ErrorCode::ConfigInvalid,
            format!("log_level must be one of trace, debug, info, warn, error: {level}"),
        )
    })?;
    let writer = SizeCappedWriter::new(directory, LOG_FILE_NAME, max_bytes, max_files)
        .map_err(|error| {
            ErrorDetail::new(
                ErrorCode::InternalError,
                format!("failed to open log file in {}: {error}", directory.display()),
            )
        })?;
    let (non_blocking, guard) = tracing_appender::non_blocking(writer);
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_ansi(false)
        .with_target(false)
        .with_writer(non_blocking)
        .finish();
    tracing::subscriber::set_global_default(subscriber).map_err(|error| {
        ErrorDetail::new(
            ErrorCode::InternalError,
            format!("failed to initialize logging: {error}"),
        )
    })?;
    Ok(LoggingGuard {
        _guard: guard,
        sink: Arc::new(TracingLogSink),
    })
}

fn parse_level(level: &str) -> Option<Level> {
    match level {
        "trace" => Some(Level::TRACE),
        "debug" => Some(Level::DEBUG),
        "info" => Some(Level::INFO),
        "warn" => Some(Level::WARN),
        "error" => Some(Level::ERROR),
        _ => None,
    }
}
