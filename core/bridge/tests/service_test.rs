use std::sync::{Arc, Condvar, Mutex};

use jiff::{SignedDuration, Timestamp};
use libreminders::{
    Config, CreateReminderItem, CreateRemindersArgs, DeleteRemindersArgs, ErrorCode, ItemResult,
    UpdateReminderPatch, UpdateRemindersArgs,
};
use reminders_service::{
    AuthStatus, BackendError, CANARY_DUE_OFFSET_SECONDS, CANARY_INTERVAL_SECONDS, CANARY_TITLE,
    Clock, FakeBackend, LogSink, ReminderBackend, ReminderCalendar, ReminderRecord, Service,
};

const NOW: &str = "2026-12-28T12:00:00Z";

struct TestClock {
    now: Mutex<Timestamp>,
}

impl TestClock {
    fn new(text: &str) -> Self {
        Self {
            now: Mutex::new(text.parse().unwrap()),
        }
    }

    fn advance(&self, seconds: i64) {
        let mut guard = self.now.lock().unwrap();
        *guard = guard
            .clone()
            .checked_add(SignedDuration::from_secs(seconds))
            .unwrap();
    }
}

impl Clock for TestClock {
    fn now(&self) -> Timestamp {
        self.now.lock().unwrap().clone()
    }
}

#[derive(Default)]
struct RecordingLog {
    errors: Mutex<Vec<String>>,
}

impl LogSink for RecordingLog {
    fn error(&self, message: &str) {
        self.errors.lock().unwrap().push(message.to_string());
    }
}

impl RecordingLog {
    fn errors(&self) -> Vec<String> {
        self.errors.lock().unwrap().clone()
    }
}

fn config() -> Config {
    Config {
        list_name: "Day".to_string(),
        list_id: Some("cal-1".to_string()),
        min_lead_seconds: 120,
        advertise_subnet: "10.211.55.0/24".to_string(),
        port: 0,
        log_level: "info".to_string(),
    }
}

fn setup() -> (Arc<FakeBackend>, Arc<TestClock>, Arc<RecordingLog>, Service) {
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    let clock = Arc::new(TestClock::new(NOW));
    let log = Arc::new(RecordingLog::default());
    let service = Service::new(
        fake.clone(),
        config(),
        "cal-1".to_string(),
        clock.clone(),
        log.clone(),
    );
    (fake, clock, log, service)
}

fn create_item(
    title: &str,
    due: &str,
    notes: Option<&str>,
    ref_id: Option<&str>,
) -> CreateReminderItem {
    CreateReminderItem {
        title: title.to_string(),
        due: due.to_string(),
        notes: notes.map(str::to_string),
        ref_id: ref_id.map(str::to_string),
    }
}

fn success_parts(result: &ItemResult) -> (String, Option<String>) {
    match result {
        ItemResult::Success(success) => (success.id.clone(), success.ref_id.clone()),
        ItemResult::Failure(failure) => {
            panic!("expected success, got {}: {}", failure.error, failure.message)
        }
    }
}

fn failure_parts(result: &ItemResult) -> (ErrorCode, String) {
    match result {
        ItemResult::Failure(failure) => (failure.error, failure.message.clone()),
        ItemResult::Success(success) => panic!("expected failure, got id {}", success.id),
    }
}

#[test]
fn list_reminders_returns_active_timed_summaries_with_canary() {
    let (fake, _clock, _log, service) = setup();
    let active = fake.add_reminder(
        "cal-1",
        "Write plan",
        Some("2026-12-29T09:00:00+01:00"),
        Some("bring notes"),
        false,
    );
    fake.add_reminder(
        "cal-1",
        "Untimed",
        None,
        None,
        false,
    );
    fake.add_reminder(
        "cal-1",
        "Done",
        Some("2026-12-29T10:00:00Z"),
        None,
        true,
    );
    let result = service.list_reminders().unwrap();
    assert_eq!(result.reminders.len(), 1);
    assert_eq!(result.reminders[0].id, active);
    assert_eq!(result.reminders[0].title, "Write plan");
    assert_eq!(result.reminders[0].due, "2026-12-29T09:00:00+01:00");
    assert_eq!(result.reminders[0].notes.as_deref(), Some("bring notes"));
    assert!(result.canary.ok);
    assert_eq!(result.canary.checked_at, NOW);
    assert!(result.canary.error.is_none());
}

#[test]
fn list_reminders_propagates_backend_error() {
    let (fake, _clock, _log, service) = setup();
    fake.set_fail_list(true);
    let error = service.list_reminders().unwrap_err();
    assert_eq!(error.code, ErrorCode::InternalError);
}

#[test]
fn create_reminders_validates_each_item_and_keeps_index_alignment() {
    let (fake, _clock, _log, service) = setup();
    let args = CreateRemindersArgs {
        items: vec![
            create_item("A", "2026-12-28T12:05:00Z", None, Some("a")),
            create_item("Bad due", "2026-12-28T12:05:00", None, None),
            create_item("Too soon", "2026-12-28T12:01:59Z", None, None),
            create_item("   ", "2026-12-28T12:05:00Z", None, None),
            create_item("B", "2026-12-28T12:06:00Z", Some("note"), None),
        ],
    };
    let result = service.create_reminders(&args);
    assert_eq!(result.results.len(), 5);
    let (first_id, first_ref) = success_parts(&result.results[0]);
    assert!(!first_id.is_empty());
    assert_eq!(first_ref.as_deref(), Some("a"));
    assert_eq!(failure_parts(&result.results[1]).0, ErrorCode::InvalidDue);
    assert_eq!(failure_parts(&result.results[2]).0, ErrorCode::DueTooSoon);
    assert_eq!(
        failure_parts(&result.results[3]).0,
        ErrorCode::InvalidArgument
    );
    let (last_id, last_ref) = success_parts(&result.results[4]);
    assert!(!last_id.is_empty());
    assert!(last_ref.is_none());
    let reminders = fake.reminders();
    assert_eq!(reminders.len(), 2);
    assert!(reminders.iter().all(|reminder| reminder.urgent));
    let created_b = reminders
        .iter()
        .find(|reminder| reminder.id == last_id)
        .unwrap();
    assert_eq!(created_b.due.as_deref(), Some("2026-12-28T12:06:00Z"));
    assert_eq!(created_b.notes.as_deref(), Some("note"));
}

#[test]
fn create_rolls_back_when_urgent_fails_and_reports_deleted_id() {
    let (fake, _clock, _log, service) = setup();
    fake.set_fail_set_urgent(true);
    let args = CreateRemindersArgs {
        items: vec![create_item("A", "2026-12-28T12:05:00Z", None, Some("x"))],
    };
    let result = service.create_reminders(&args);
    let (code, message) = failure_parts(&result.results[0]);
    assert_eq!(code, ErrorCode::UrgentUnconfirmed);
    assert!(message.contains("fake-reminder-000002"));
    assert!(message.contains("was deleted"));
    assert!(fake.reminders().is_empty());
    fake.set_fail_set_urgent(false);
    let retry = service.create_reminders(&args);
    let (new_id, retry_ref) = success_parts(&retry.results[0]);
    assert_eq!(retry_ref.as_deref(), Some("x"));
    assert_ne!(new_id, "fake-reminder-000002");
    assert_eq!(fake.reminders().len(), 1);
}

#[test]
fn create_reports_rollback_failed_when_rollback_delete_fails() {
    let (fake, _clock, _log, service) = setup();
    fake.fail_delete_after(0);
    fake.set_fail_set_urgent(true);
    let args = CreateRemindersArgs {
        items: vec![create_item("A", "2026-12-28T12:05:00Z", None, Some("y"))],
    };
    let result = service.create_reminders(&args);
    let (code, message) = failure_parts(&result.results[0]);
    assert_eq!(code, ErrorCode::RollbackFailed);
    assert!(message.contains("fake-reminder-000002"));
    assert!(message.contains("rollback delete failed"));
    let reminders = fake.reminders();
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].id, "fake-reminder-000002");
    assert!(!reminders[0].urgent);
}

#[test]
fn create_rolls_back_when_urgent_readback_is_false() {
    let (fake, _clock, _log, service) = setup();
    fake.set_readback_false(true);
    let args = CreateRemindersArgs {
        items: vec![create_item("A", "2026-12-28T12:05:00Z", None, None)],
    };
    let result = service.create_reminders(&args);
    let (code, message) = failure_parts(&result.results[0]);
    assert_eq!(code, ErrorCode::UrgentUnconfirmed);
    assert!(message.contains("urgent read-back returned false"));
    assert!(fake.reminders().is_empty());
}

#[test]
fn create_propagates_backend_create_error() {
    let (fake, _clock, _log, service) = setup();
    fake.set_fail_create(true);
    let args = CreateRemindersArgs {
        items: vec![create_item("A", "2026-12-28T12:05:00Z", None, None)],
    };
    let result = service.create_reminders(&args);
    assert_eq!(failure_parts(&result.results[0]).0, ErrorCode::InternalError);
    assert!(fake.reminders().is_empty());
}

#[test]
fn update_requires_a_change_and_an_active_timed_reminder() {
    let (fake, _clock, _log, service) = setup();
    let active = fake.add_reminder(
        "cal-1",
        "Old",
        Some("2026-12-29T09:00:00Z"),
        None,
        false,
    );
    let completed = fake.add_reminder(
        "cal-1",
        "Done",
        Some("2026-12-29T09:00:00Z"),
        None,
        true,
    );
    let untimed = fake.add_reminder("cal-1", "No due", None, None, false);
    let args = UpdateRemindersArgs {
        patches: vec![
            UpdateReminderPatch {
                id: active.clone(),
                title: None,
                due: None,
                notes: None,
            },
            UpdateReminderPatch {
                id: "missing".to_string(),
                title: Some("New".to_string()),
                due: None,
                notes: None,
            },
            UpdateReminderPatch {
                id: completed.clone(),
                title: Some("New".to_string()),
                due: None,
                notes: None,
            },
            UpdateReminderPatch {
                id: "  ".to_string(),
                title: Some("New".to_string()),
                due: None,
                notes: None,
            },
            UpdateReminderPatch {
                id: untimed.clone(),
                title: Some("New".to_string()),
                due: None,
                notes: None,
            },
        ],
    };
    let result = service.update_reminders(&args);
    assert_eq!(result.results.len(), 5);
    assert_eq!(failure_parts(&result.results[0]).0, ErrorCode::InvalidArgument);
    assert_eq!(failure_parts(&result.results[1]).0, ErrorCode::NotActive);
    assert_eq!(failure_parts(&result.results[2]).0, ErrorCode::NotActive);
    assert_eq!(failure_parts(&result.results[3]).0, ErrorCode::InvalidArgument);
    assert_eq!(failure_parts(&result.results[4]).0, ErrorCode::InvalidArgument);
    let reminders = fake.reminders();
    let unchanged = reminders.iter().find(|reminder| reminder.id == active).unwrap();
    assert_eq!(unchanged.title, "Old");
}

#[test]
fn update_applies_preserving_unspecified_fields() {
    let (fake, _clock, _log, service) = setup();
    let id = fake.add_reminder(
        "cal-1",
        "Old",
        Some("2026-12-29T09:00:00+01:00"),
        Some("old notes"),
        false,
    );
    let args = UpdateRemindersArgs {
        patches: vec![UpdateReminderPatch {
            id: id.clone(),
            title: Some("New".to_string()),
            due: None,
            notes: None,
        }],
    };
    let result = service.update_reminders(&args);
    assert_eq!(success_parts(&result.results[0]).0, id);
    let reminders = fake.reminders();
    let updated = reminders.iter().find(|reminder| reminder.id == id).unwrap();
    assert_eq!(updated.title, "New");
    assert_eq!(updated.due.as_deref(), Some("2026-12-29T09:00:00+01:00"));
    assert_eq!(updated.notes.as_deref(), Some("old notes"));
    assert!(updated.urgent);
}

#[test]
fn update_rolls_back_to_previous_values_when_urgent_fails() {
    let (fake, _clock, _log, service) = setup();
    let id = fake.add_reminder(
        "cal-1",
        "Old",
        Some("2026-12-29T09:00:00+01:00"),
        Some("old notes"),
        false,
    );
    fake.set_fail_set_urgent(true);
    let args = UpdateRemindersArgs {
        patches: vec![UpdateReminderPatch {
            id: id.clone(),
            title: Some("New".to_string()),
            due: Some("2026-12-29T10:00:00+01:00".to_string()),
            notes: Some("new notes".to_string()),
        }],
    };
    let result = service.update_reminders(&args);
    let (code, message) = failure_parts(&result.results[0]);
    assert_eq!(code, ErrorCode::UrgentUnconfirmed);
    assert!(message.contains("previous values restored"));
    let reminders = fake.reminders();
    let restored = reminders.iter().find(|reminder| reminder.id == id).unwrap();
    assert_eq!(restored.title, "Old");
    assert_eq!(restored.due.as_deref(), Some("2026-12-29T09:00:00+01:00"));
    assert_eq!(restored.notes.as_deref(), Some("old notes"));
}

#[test]
fn update_rolls_back_when_urgent_readback_is_false() {
    let (fake, _clock, _log, service) = setup();
    let id = fake.add_reminder(
        "cal-1",
        "Old",
        Some("2026-12-29T09:00:00Z"),
        None,
        false,
    );
    fake.set_readback_false(true);
    let args = UpdateRemindersArgs {
        patches: vec![UpdateReminderPatch {
            id: id.clone(),
            title: Some("New".to_string()),
            due: None,
            notes: None,
        }],
    };
    let result = service.update_reminders(&args);
    assert_eq!(failure_parts(&result.results[0]).0, ErrorCode::UrgentUnconfirmed);
    let reminders = fake.reminders();
    let restored = reminders.iter().find(|reminder| reminder.id == id).unwrap();
    assert_eq!(restored.title, "Old");
}

#[test]
fn update_reports_rollback_failed_when_restore_fails() {
    let (fake, _clock, _log, service) = setup();
    let id = fake.add_reminder(
        "cal-1",
        "Old",
        Some("2026-12-29T09:00:00Z"),
        None,
        false,
    );
    fake.set_fail_set_urgent(true);
    fake.fail_update_after(1);
    let args = UpdateRemindersArgs {
        patches: vec![UpdateReminderPatch {
            id: id.clone(),
            title: Some("New".to_string()),
            due: None,
            notes: None,
        }],
    };
    let result = service.update_reminders(&args);
    let (code, message) = failure_parts(&result.results[0]);
    assert_eq!(code, ErrorCode::RollbackFailed);
    assert!(message.contains(&id));
    assert!(message.contains("restoring previous values failed"));
    let reminders = fake.reminders();
    let changed = reminders.iter().find(|reminder| reminder.id == id).unwrap();
    assert_eq!(changed.title, "New");
}

#[test]
fn update_apply_failure_reports_backend_error_without_rollback() {
    let (fake, _clock, _log, service) = setup();
    let id = fake.add_reminder(
        "cal-1",
        "Old",
        Some("2026-12-29T09:00:00Z"),
        None,
        false,
    );
    fake.fail_update_after(0);
    let args = UpdateRemindersArgs {
        patches: vec![UpdateReminderPatch {
            id: id.clone(),
            title: Some("New".to_string()),
            due: None,
            notes: None,
        }],
    };
    let result = service.update_reminders(&args);
    assert_eq!(failure_parts(&result.results[0]).0, ErrorCode::InternalError);
    let reminders = fake.reminders();
    let unchanged = reminders.iter().find(|reminder| reminder.id == id).unwrap();
    assert_eq!(unchanged.title, "Old");
}

#[test]
fn update_maps_apply_race_not_found_to_not_active() {
    let (fake, _clock, _log, service) = setup();
    let id = fake.add_reminder(
        "cal-1",
        "Old",
        Some("2026-12-29T09:00:00Z"),
        None,
        false,
    );
    fake.fail_update_after_with_code(0, ErrorCode::NotFound);
    let args = UpdateRemindersArgs {
        patches: vec![UpdateReminderPatch {
            id: id.clone(),
            title: Some("New".to_string()),
            due: None,
            notes: None,
        }],
    };
    let result = service.update_reminders(&args);
    assert_eq!(failure_parts(&result.results[0]).0, ErrorCode::NotActive);
    let reminders = fake.reminders();
    let unchanged = reminders.iter().find(|reminder| reminder.id == id).unwrap();
    assert_eq!(unchanged.title, "Old");
}

#[test]
fn delete_checks_active_and_aligns_results() {
    let (fake, _clock, _log, service) = setup();
    let active = fake.add_reminder(
        "cal-1",
        "Active",
        Some("2026-12-29T09:00:00Z"),
        None,
        false,
    );
    let completed = fake.add_reminder(
        "cal-1",
        "Done",
        Some("2026-12-29T09:00:00Z"),
        None,
        true,
    );
    let args = DeleteRemindersArgs {
        ids: vec![
            active.clone(),
            "missing".to_string(),
            "  ".to_string(),
            completed.clone(),
        ],
    };
    let result = service.delete_reminders(&args);
    assert_eq!(result.results.len(), 4);
    assert_eq!(success_parts(&result.results[0]).0, active);
    assert_eq!(failure_parts(&result.results[1]).0, ErrorCode::NotActive);
    assert_eq!(failure_parts(&result.results[2]).0, ErrorCode::InvalidArgument);
    assert_eq!(failure_parts(&result.results[3]).0, ErrorCode::NotActive);
    let reminders = fake.reminders();
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].id, completed);
}

#[test]
fn ref_memo_returns_existing_active_and_creates_fresh_for_inactive() {
    let (fake, _clock, _log, service) = setup();
    let first = CreateRemindersArgs {
        items: vec![create_item(
            "Original",
            "2026-12-28T12:05:00Z",
            None,
            Some("plan"),
        )],
    };
    let (first_id, first_ref) = success_parts(&service.create_reminders(&first).results[0]);
    assert_eq!(first_ref.as_deref(), Some("plan"));
    let duplicate = CreateRemindersArgs {
        items: vec![create_item(
            "Changed title",
            "2026-12-28T12:06:00Z",
            None,
            Some("plan"),
        )],
    };
    let (duplicate_id, duplicate_ref) =
        success_parts(&service.create_reminders(&duplicate).results[0]);
    assert_eq!(duplicate_id, first_id);
    assert_eq!(duplicate_ref.as_deref(), Some("plan"));
    assert_eq!(fake.reminders().len(), 1);
    assert_eq!(fake.reminders()[0].title, "Original");

    let deleted = service.delete_reminders(&DeleteRemindersArgs {
        ids: vec![first_id.clone()],
    });
    assert_eq!(success_parts(&deleted.results[0]).0, first_id);
    assert!(fake.reminders().is_empty());
    let fresh = service.create_reminders(&duplicate);
    let (fresh_id, fresh_ref) = success_parts(&fresh.results[0]);
    assert_ne!(fresh_id, first_id);
    assert_eq!(fresh_ref.as_deref(), Some("plan"));
    assert_eq!(fake.reminders().len(), 1);
    assert_eq!(fake.reminders()[0].title, "Changed title");

    let completed_ref = CreateRemindersArgs {
        items: vec![create_item(
            "Will complete",
            "2026-12-28T12:05:00Z",
            None,
            Some("done"),
        )],
    };
    let (completed_id, _) = success_parts(&service.create_reminders(&completed_ref).results[0]);
    fake.complete(&completed_id);
    let replacement = service.create_reminders(&completed_ref);
    let (replacement_id, _) = success_parts(&replacement.results[0]);
    assert_ne!(replacement_id, completed_id);

    let no_ref = CreateRemindersArgs {
        items: vec![
            create_item("No ref", "2026-12-28T12:05:00Z", None, None),
            create_item("No ref", "2026-12-28T12:05:00Z", None, None),
        ],
    };
    let results = service.create_reminders(&no_ref).results;
    let (a, _) = success_parts(&results[0]);
    let (b, _) = success_parts(&results[1]);
    assert_ne!(a, b);
}

#[test]
fn canary_runs_at_startup_and_repeats_every_24_hours() {
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    let clock = Arc::new(TestClock::new(NOW));
    let log = Arc::new(RecordingLog::default());
    let service = Service::new(
        fake.clone(),
        config(),
        "cal-1".to_string(),
        clock.clone(),
        log.clone(),
    );
    let canary = service.last_canary();
    assert!(canary.ok);
    assert_eq!(canary.checked_at, NOW);
    assert!(canary.error.is_none());
    assert!(log.errors().is_empty());
    assert!(fake.reminders().is_empty());
    let creations = fake.creations();
    assert_eq!(creations.len(), 1);
    assert_eq!(creations[0].0, CANARY_TITLE);
    let now = NOW.parse::<Timestamp>().unwrap();
    let expected_due = now
        .checked_add(SignedDuration::from_secs(CANARY_DUE_OFFSET_SECONDS))
        .unwrap()
        .to_string();
    assert_eq!(creations[0].1, expected_due);
    let listed = service.list_reminders().unwrap();
    assert_eq!(listed.canary, canary);

    clock.advance(CANARY_INTERVAL_SECONDS - 1);
    assert!(service.tick_canary().is_none());
    assert_eq!(fake.creations().len(), 1);
    clock.advance(1);
    let scheduled = service.tick_canary().unwrap();
    assert!(scheduled.ok);
    assert_eq!(scheduled.checked_at, (clock.now()).to_string());
    assert_eq!(fake.creations().len(), 2);
    assert!(fake.reminders().is_empty());
}

#[test]
fn canary_failure_is_stored_logged_and_cleaned_up() {
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    fake.set_fail_set_urgent(true);
    let clock = Arc::new(TestClock::new(NOW));
    let log = Arc::new(RecordingLog::default());
    let service = Service::new(
        fake.clone(),
        config(),
        "cal-1".to_string(),
        clock,
        log.clone(),
    );
    let canary = service.last_canary();
    assert!(!canary.ok);
    assert_eq!(canary.checked_at, NOW);
    let error = canary.error.unwrap();
    assert!(error.contains("set urgent failed"));
    assert!(error.contains("was deleted"));
    assert!(fake.reminders().is_empty());
    let errors = log.errors();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("canary failed"));
    let listed = service.list_reminders().unwrap();
    assert!(!listed.canary.ok);
}

#[test]
fn canary_delete_failure_is_reported_and_logged() {
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    fake.fail_delete_after(0);
    let clock = Arc::new(TestClock::new(NOW));
    let log = Arc::new(RecordingLog::default());
    let service = Service::new(
        fake.clone(),
        config(),
        "cal-1".to_string(),
        clock,
        log.clone(),
    );
    let canary = service.last_canary();
    assert!(!canary.ok);
    let error = canary.error.unwrap();
    assert!(error.contains("delete failed for reminder"));
    assert_eq!(fake.reminders().len(), 1);
    assert_eq!(log.errors().len(), 1);
}

struct BlockingState {
    block_next: bool,
    entered: bool,
    released: bool,
}

struct BlockingBackend {
    inner: Arc<FakeBackend>,
    state: Mutex<BlockingState>,
    condvar: Condvar,
}

impl BlockingBackend {
    fn new(inner: Arc<FakeBackend>) -> Self {
        Self {
            inner,
            state: Mutex::new(BlockingState {
                block_next: false,
                entered: false,
                released: false,
            }),
            condvar: Condvar::new(),
        }
    }

    fn block_next_create(&self) {
        let mut state = self.state.lock().unwrap();
        state.block_next = true;
        state.entered = false;
        state.released = false;
    }

    fn wait_for_create(&self) {
        let mut state = self.state.lock().unwrap();
        while !state.entered {
            state = self.condvar.wait(state).unwrap();
        }
    }

    fn release(&self) {
        let mut state = self.state.lock().unwrap();
        state.released = true;
        self.condvar.notify_all();
    }
}

impl ReminderBackend for BlockingBackend {
    fn authorization_status(&self) -> AuthStatus {
        self.inner.authorization_status()
    }

    fn request_full_access(&self) -> Result<AuthStatus, BackendError> {
        self.inner.request_full_access()
    }

    fn probe_reminderkit(&self) -> Result<(), BackendError> {
        self.inner.probe_reminderkit()
    }

    fn list_calendars(&self) -> Result<Vec<ReminderCalendar>, BackendError> {
        self.inner.list_calendars()
    }

    fn list_incomplete(&self, calendar_id: &str) -> Result<Vec<ReminderRecord>, BackendError> {
        self.inner.list_incomplete(calendar_id)
    }

    fn create(
        &self,
        calendar_id: &str,
        title: &str,
        due: &str,
        notes: Option<&str>,
    ) -> Result<String, BackendError> {
        let should_block = {
            let mut state = self.state.lock().unwrap();
            if state.block_next {
                state.block_next = false;
                state.entered = true;
                self.condvar.notify_all();
                true
            } else {
                false
            }
        };
        if should_block {
            let mut state = self.state.lock().unwrap();
            while !state.released {
                state = self.condvar.wait(state).unwrap();
            }
        }
        self.inner.create(calendar_id, title, due, notes)
    }

    fn update(
        &self,
        id: &str,
        title: &str,
        due: &str,
        notes: Option<&str>,
    ) -> Result<(), BackendError> {
        self.inner.update(id, title, due, notes)
    }

    fn delete(&self, id: &str) -> Result<(), BackendError> {
        self.inner.delete(id)
    }

    fn get_urgent(&self, id: &str) -> Result<bool, BackendError> {
        self.inner.get_urgent(id)
    }

    fn set_urgent(&self, id: &str, urgent: bool) -> Result<(), BackendError> {
        self.inner.set_urgent(id, urgent)
    }
}

#[test]
fn canary_runs_single_flight_when_already_running() {
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    let backend = Arc::new(BlockingBackend::new(fake.clone()));
    let clock = Arc::new(TestClock::new(NOW));
    let log = Arc::new(RecordingLog::default());
    let service = Arc::new(Service::new(
        backend.clone(),
        config(),
        "cal-1".to_string(),
        clock,
        log,
    ));
    assert_eq!(fake.creations().len(), 1);
    backend.block_next_create();
    let runner = {
        let service = service.clone();
        std::thread::spawn(move || service.run_canary())
    };
    backend.wait_for_create();
    let skipped = service.run_canary();
    assert!(skipped.ok);
    assert_eq!(fake.creations().len(), 1);
    backend.release();
    let first = runner.join().unwrap();
    assert!(first.ok);
    assert_eq!(fake.creations().len(), 2);
    assert!(fake.reminders().is_empty());
}

#[test]
fn canary_create_failure_is_reported_and_logged() {
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    fake.set_fail_create(true);
    let clock = Arc::new(TestClock::new(NOW));
    let log = Arc::new(RecordingLog::default());
    let service = Service::new(
        fake.clone(),
        config(),
        "cal-1".to_string(),
        clock,
        log.clone(),
    );
    let canary = service.last_canary();
    assert!(!canary.ok);
    let error = canary.error.unwrap();
    assert!(error.contains("create failed"));
    assert!(fake.reminders().is_empty());
    assert_eq!(log.errors().len(), 1);
}
