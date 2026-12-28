use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use libreminders::ErrorCode;
use reminders_service::{
    DEFAULT_MAX_LOG_BYTES, DEFAULT_MAX_LOG_FILES, LOG_FILE_NAME, SizeCappedWriter,
    init_file_logging, init_file_logging_with,
};
use std::io::Write;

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
        let path = base.join(format!("logging-{name}-{}-{unique}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn size_capped_writer_rotates_and_bounds_file_count() {
    let temp = TempDir::new("rotate");
    let log_dir = temp.path.join("logs");
    let mut writer = SizeCappedWriter::new(&log_dir, "app.log", 8, 3).unwrap();
    writer.write_all(b"11111111").unwrap();
    writer.write_all(b"22222222").unwrap();
    writer.write_all(b"33333333").unwrap();
    writer.write_all(b"44444444").unwrap();
    writer.flush().unwrap();
    drop(writer);
    let mut names: Vec<String> = fs::read_dir(&log_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(names, vec!["app.log", "app.log.1", "app.log.2"]);
    assert_eq!(fs::read(log_dir.join("app.log")).unwrap(), b"44444444");
    assert_eq!(fs::read(log_dir.join("app.log.1")).unwrap(), b"33333333");
    assert_eq!(fs::read(log_dir.join("app.log.2")).unwrap(), b"22222222");
    let dir_mode = fs::metadata(&log_dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700);
    for name in names {
        let mode = fs::metadata(log_dir.join(&name))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "{name}");
    }
}

#[test]
fn invalid_log_level_is_rejected_before_creating_files() {
    let temp = TempDir::new("level");
    let log_dir = temp.path.join("logs");
    let error = init_file_logging(&log_dir, "verbose").err().unwrap();
    assert_eq!(error.code, ErrorCode::ConfigInvalid);
    assert!(!log_dir.exists());
}

#[test]
fn file_logging_writes_messages_and_flushes_on_drop() {
    let temp = TempDir::new("init");
    let log_dir = temp.path.join("logs");
    let guard = init_file_logging_with(&log_dir, "info", DEFAULT_MAX_LOG_BYTES, DEFAULT_MAX_LOG_FILES)
        .unwrap();
    guard.sink().info("hello-log-line");
    drop(guard);
    let contents = fs::read_to_string(log_dir.join(LOG_FILE_NAME)).unwrap();
    assert!(contents.contains("hello-log-line"), "{contents}");
    let mode = fs::metadata(log_dir.join(LOG_FILE_NAME))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
}
