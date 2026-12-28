use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use libreminders::{ErrorCode, ErrorDetail};
use reminders_service::{
    CliMode, FakeBackend, InterfaceChecker, InterfaceSelection, SystemInterfaceChecker,
    parse_mode, run_main, run_preflight,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let base = std::env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = base.join(format!("cli-{}-{unique}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct FixedChecker {
    result: Result<InterfaceSelection, ErrorDetail>,
}

impl InterfaceChecker for FixedChecker {
    fn check(&self, _advertise_subnet: &str) -> Result<InterfaceSelection, ErrorDetail> {
        self.result.clone()
    }
}

#[test]
fn parse_mode_accepts_check_and_rejects_unknown_arguments() {
    assert_eq!(parse_mode(&[]).unwrap(), CliMode::Serve);
    assert_eq!(parse_mode(&["--check".to_string()]).unwrap(), CliMode::Check);
    let error = parse_mode(&["--check".to_string(), "extra".to_string()]).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    let error = parse_mode(&["--help".to_string()]).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
}

#[test]
fn preflight_renders_failure_for_missing_config() {
    let dir = TempDir::new();
    let path = dir.path.join("missing.json");
    let fake = Arc::new(FakeBackend::new());
    let checker = FixedChecker {
        result: Ok(InterfaceSelection {
            name: "bridge100".to_string(),
            address: "10.211.55.2".parse().unwrap(),
            index: 28,
        }),
    };
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert!(!report.is_ready());
    let rendered = report.render();
    assert!(rendered.contains("FAIL config"));
    assert!(rendered.contains("preflight: failed"));
}

#[test]
fn system_interface_checker_reports_not_found_for_unused_subnet() {
    let dir = TempDir::new();
    let path = dir.path.join("config.json");
    std::fs::write(
        &path,
        r#"{"list_name":"Day","advertise_subnet":"192.0.2.0/24"}"#,
    )
    .unwrap();
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    let checker = SystemInterfaceChecker;
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert_eq!(
        report.outcome.as_ref().unwrap_err().code,
        ErrorCode::InterfaceNotFound
    );
    let rendered = report.render();
    assert!(rendered.contains("ok config"));
    assert!(rendered.contains("FAIL interface"));
    assert!(rendered.contains("192.0.2.0/24"));
}

#[test]
fn preflight_renders_success_report() {
    let dir = TempDir::new();
    let path = dir.path.join("config.json");
    std::fs::write(&path, r#"{"list_name":"Day"}"#).unwrap();
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    let checker = FixedChecker {
        result: Ok(InterfaceSelection {
            name: "bridge100".to_string(),
            address: "10.211.55.2".parse().unwrap(),
            index: 28,
        }),
    };
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert!(report.is_ready());
    let rendered = report.render();
    assert!(rendered.contains("ok config"));
    assert!(rendered.contains("ok interface"));
    assert!(rendered.contains("ok list"));
    assert!(rendered.contains("preflight: ok"));
}

#[test]
fn run_main_returns_nonzero_without_a_wired_server_or_valid_arguments() {
    assert_eq!(run_main(Vec::new()), 1);
    assert_eq!(run_main(vec!["--bogus".to_string()]), 2);
}
