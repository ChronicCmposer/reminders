use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use libreminders::{Config, ErrorCode, ErrorDetail};
use reminders_service::{
    AuthStatus, FakeBackend, InterfaceChecker, InterfaceSelection, ReminderBackend,
    run_preflight,
};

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
        let path = base.join(format!("preflight-{name}-{}-{unique}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn config_path(&self) -> PathBuf {
        self.path.join("config.json")
    }

    fn write_config(&self, contents: &str) -> PathBuf {
        let path = self.config_path();
        std::fs::write(&path, contents).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct StubChecker {
    result: Result<InterfaceSelection, ErrorDetail>,
    seen: Mutex<Vec<String>>,
}

impl StubChecker {
    fn ok() -> Self {
        Self {
            result: Ok(InterfaceSelection {
                name: "bridge100".to_string(),
                address: "10.211.55.2".parse().unwrap(),
                index: 28,
            }),
            seen: Mutex::new(Vec::new()),
        }
    }

    fn failing(code: ErrorCode, message: &str) -> Self {
        Self {
            result: Err(ErrorDetail::new(code, message)),
            seen: Mutex::new(Vec::new()),
        }
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

impl InterfaceChecker for StubChecker {
    fn check(&self, advertise_subnet: &str) -> Result<InterfaceSelection, ErrorDetail> {
        self.seen.lock().unwrap().push(advertise_subnet.to_string());
        self.result.clone()
    }
}

fn icloud_backend() -> Arc<FakeBackend> {
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    fake
}

fn step_names(report: &reminders_service::PreflightReport) -> Vec<&'static str> {
    report.steps.iter().map(|step| step.name).collect()
}

#[test]
fn preflight_succeeds_and_caches_list_id_with_private_mode() {
    let dir = TempDir::new("cache");
    let path = dir.write_config(r#"{"list_name":"Day"}"#);
    let fake = icloud_backend();
    fake.add_reminder(
        "cal-1",
        "Existing",
        Some("2026-12-29T09:00:00Z"),
        None,
        false,
    );
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert!(report.is_ready());
    let ready = report.outcome.as_ref().unwrap();
    assert_eq!(ready.list_id, "cal-1");
    assert_eq!(ready.config.list_id.as_deref(), Some("cal-1"));
    assert!(ready.list_id_cached);
    assert_eq!(ready.interface.name, "bridge100");
    assert_eq!(
        step_names(&report),
        vec![
            "config",
            "interface",
            "authorization",
            "list",
            "reminderkit probe",
            "reminderkit read"
        ]
    );
    assert!(report.steps.iter().all(|step| step.ok));
    assert_eq!(checker.seen(), vec!["10.211.55.0/24".to_string()]);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let saved = Config::from_json_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.list_id.as_deref(), Some("cal-1"));
    assert_eq!(saved.list_name, "Day");
    assert_eq!(saved.min_lead_seconds, 120);
    assert_eq!(saved.advertise_subnet, "10.211.55.0/24");
    assert_eq!(saved.port, 0);
    assert_eq!(saved.log_level, "info");
    assert!(report.render().contains("preflight: ok"));
    let read_step = report
        .steps
        .iter()
        .find(|step| step.name == "reminderkit read")
        .unwrap();
    assert!(read_step.detail.contains("urgent=false"));

    let second = run_preflight(fake.as_ref(), &path, &checker);
    assert!(second.is_ready());
    let second_ready = second.outcome.as_ref().unwrap();
    assert!(!second_ready.list_id_cached);
    let list_step = second.steps.iter().find(|step| step.name == "list").unwrap();
    assert!(list_step.detail.contains("already cached"));
}

#[test]
fn preflight_keeps_valid_cached_list_id_without_rewriting() {
    let dir = TempDir::new("cached");
    let contents = r#"{"list_name":"Day","list_id":"cal-1"}"#;
    let path = dir.write_config(contents);
    let fake = icloud_backend();
    fake.add_calendar("cal-2", "Day", "iCloud", 2);
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert!(report.is_ready());
    let ready = report.outcome.as_ref().unwrap();
    assert_eq!(ready.list_id, "cal-1");
    assert!(!ready.list_id_cached);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), contents);
}

#[test]
fn preflight_replaces_stale_or_non_icloud_cached_list_id() {
    let dir = TempDir::new("stale");
    let path = dir.write_config(r#"{"list_name":"Day","list_id":"gone"}"#);
    let fake = icloud_backend();
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert!(report.is_ready());
    let ready = report.outcome.as_ref().unwrap();
    assert_eq!(ready.list_id, "cal-1");
    assert!(ready.list_id_cached);
    let saved = Config::from_json_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.list_id.as_deref(), Some("cal-1"));

    let dir2 = TempDir::new("non-icloud-cache");
    let path2 = dir2.write_config(r#"{"list_name":"Day","list_id":"local-1"}"#);
    let fake2 = Arc::new(FakeBackend::new());
    fake2.add_calendar("local-1", "Day", "On My Mac", 0);
    fake2.add_calendar("cal-1", "Day", "iCloud", 2);
    let report2 = run_preflight(fake2.as_ref(), &path2, &checker);
    assert!(report2.is_ready());
    let ready2 = report2.outcome.as_ref().unwrap();
    assert_eq!(ready2.list_id, "cal-1");
    assert!(ready2.list_id_cached);
}

#[test]
fn preflight_prefers_icloud_list_with_same_title() {
    let dir = TempDir::new("prefer");
    let path = dir.write_config(r#"{"list_name":"Day"}"#);
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("local-1", "Day", "On My Mac", 0);
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert!(report.is_ready());
    let ready = report.outcome.as_ref().unwrap();
    assert_eq!(ready.list_id, "cal-1");
}

#[test]
fn preflight_refuses_non_icloud_and_ambiguous_lists() {
    let dir = TempDir::new("non-icloud");
    let path = dir.write_config(r#"{"list_name":"Day"}"#);
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("local-1", "Day", "On My Mac", 0);
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert!(!report.is_ready());
    let error = report.outcome.as_ref().unwrap_err();
    assert_eq!(error.code, ErrorCode::NotIcloud);
    let last = report.steps.last().unwrap();
    assert_eq!(last.name, "list");
    assert!(!last.ok);
    assert!(report.render().contains("preflight: failed"));

    let dir2 = TempDir::new("ambiguous");
    let path2 = dir2.write_config(r#"{"list_name":"Day"}"#);
    let fake2 = Arc::new(FakeBackend::new());
    fake2.add_calendar("cal-1", "Day", "iCloud", 2);
    fake2.add_calendar("cal-2", "Day", "iCloud", 2);
    let report2 = run_preflight(fake2.as_ref(), &path2, &checker);
    assert_eq!(report2.outcome.as_ref().unwrap_err().code, ErrorCode::ListNotFound);
}

#[test]
fn preflight_reports_missing_list_not_found() {
    let dir = TempDir::new("not-found");
    let path = dir.write_config(r#"{"list_name":"Other"}"#);
    let fake = icloud_backend();
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert_eq!(report.outcome.as_ref().unwrap_err().code, ErrorCode::ListNotFound);
    assert_eq!(report.steps.last().unwrap().name, "list");
}

#[test]
fn preflight_reports_config_errors() {
    let dir = TempDir::new("config");
    let missing = dir.config_path();
    let fake = icloud_backend();
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &missing, &checker);
    assert_eq!(report.outcome.as_ref().unwrap_err().code, ErrorCode::ConfigInvalid);
    assert_eq!(report.steps.len(), 1);
    assert_eq!(report.steps[0].name, "config");
    assert!(!report.steps[0].ok);

    let path = dir.write_config(r#"{"list_name":"Day","mystery":true}"#);
    let report2 = run_preflight(fake.as_ref(), &path, &checker);
    assert_eq!(
        report2.outcome.as_ref().unwrap_err().code,
        ErrorCode::ConfigUnknownKey
    );
    assert!(checker.seen().is_empty());
}

#[test]
fn preflight_propagates_interface_errors() {
    let dir = TempDir::new("interface");
    let path = dir.write_config(r#"{"list_name":"Day"}"#);
    let fake = icloud_backend();
    let checker = StubChecker::failing(ErrorCode::InterfaceNotFound, "no interface");
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert_eq!(
        report.outcome.as_ref().unwrap_err().code,
        ErrorCode::InterfaceNotFound
    );
    assert_eq!(step_names(&report), vec!["config", "interface"]);
    assert!(!report.steps[1].ok);
    let ambiguous = StubChecker::failing(ErrorCode::InterfaceAmbiguous, "two interfaces");
    let report2 = run_preflight(fake.as_ref(), &path, &ambiguous);
    assert_eq!(
        report2.outcome.as_ref().unwrap_err().code,
        ErrorCode::InterfaceAmbiguous
    );
}

#[test]
fn preflight_requests_and_requires_full_access() {
    let dir = TempDir::new("auth");
    let path = dir.write_config(r#"{"list_name":"Day"}"#);
    let fake = icloud_backend();
    fake.configure_auth(AuthStatus::NotDetermined, true);
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert!(report.is_ready());
    assert_eq!(fake.authorization_status(), AuthStatus::FullAccess);
    let auth_step = report
        .steps
        .iter()
        .find(|step| step.name == "authorization")
        .unwrap();
    assert_eq!(auth_step.detail, "fullAccess");

    let dir2 = TempDir::new("auth-denied");
    let path2 = dir2.write_config(r#"{"list_name":"Day"}"#);
    let fake2 = icloud_backend();
    fake2.configure_auth(AuthStatus::Denied, false);
    let report2 = run_preflight(fake2.as_ref(), &path2, &checker);
    assert_eq!(report2.outcome.as_ref().unwrap_err().code, ErrorCode::Unauthorized);
    assert_eq!(report2.steps.last().unwrap().name, "authorization");
    assert!(!report2.steps.last().unwrap().ok);
}

#[test]
fn preflight_reports_reminderkit_probe_failures() {
    let dir = TempDir::new("probe");
    let path = dir.write_config(r#"{"list_name":"Day"}"#);
    let fake = icloud_backend();
    fake.set_missing_selectors(Some(vec![
        "REMStore".to_string(),
        "urgentAlarmContext".to_string(),
    ]));
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &path, &checker);
    let error = report.outcome.as_ref().unwrap_err();
    assert_eq!(error.code, ErrorCode::UrgentUnconfirmed);
    assert!(error.message.contains("REMStore"));
    let last = report.steps.last().unwrap();
    assert_eq!(last.name, "reminderkit probe");
    assert!(!last.ok);
}

#[test]
fn preflight_read_only_read_handles_empty_list_and_failure() {
    let dir = TempDir::new("read-empty");
    let path = dir.write_config(r#"{"list_name":"Day"}"#);
    let fake = icloud_backend();
    let checker = StubChecker::ok();
    let report = run_preflight(fake.as_ref(), &path, &checker);
    assert!(report.is_ready());
    let read_step = report
        .steps
        .iter()
        .find(|step| step.name == "reminderkit read")
        .unwrap();
    assert_eq!(read_step.detail, "no reminders to read");

    let dir2 = TempDir::new("read-fail");
    let path2 = dir2.write_config(r#"{"list_name":"Day","list_id":"cal-1"}"#);
    let fake2 = icloud_backend();
    fake2.add_reminder(
        "cal-1",
        "Existing",
        Some("2026-12-29T09:00:00Z"),
        None,
        false,
    );
    fake2.set_fail_get_urgent(true);
    let report2 = run_preflight(fake2.as_ref(), &path2, &checker);
    assert_eq!(report2.outcome.as_ref().unwrap_err().code, ErrorCode::InternalError);
    let last = report2.steps.last().unwrap();
    assert_eq!(last.name, "reminderkit read");
    assert!(!last.ok);
}

#[test]
fn write_config_round_trips_and_sets_private_mode() {
    let dir = TempDir::new("write");
    let path: &Path = &dir.config_path();
    let config = Config {
        list_name: "Day".to_string(),
        list_id: Some("cal-1".to_string()),
        min_lead_seconds: 300,
        advertise_subnet: "10.211.55.0/24".to_string(),
        port: 4711,
        log_level: "debug".to_string(),
    };
    reminders_service::write_config(path, &config).unwrap();
    let saved = reminders_service::load_config(path).unwrap();
    assert_eq!(saved, config);
    let mode = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}
