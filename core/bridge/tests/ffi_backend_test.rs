use libreminders::ErrorCode;
use reminders_service::{AuthStatus, FfiBackend, ReminderBackend};

#[test]
fn ffi_backend_maps_stub_abi() {
    let backend = FfiBackend::new();
    assert_eq!(backend.authorization_status(), AuthStatus::FullAccess);
    assert_eq!(
        backend.request_full_access().unwrap(),
        AuthStatus::FullAccess
    );
    backend.probe_reminderkit().unwrap();

    let calendars = backend.list_calendars().unwrap();
    assert_eq!(calendars.len(), 1);
    assert_eq!(calendars[0].id, "stub-calendar");
    assert_eq!(calendars[0].title, "Reminders");
    assert_eq!(calendars[0].source_title, "iCloud");
    assert_eq!(calendars[0].source_type, 2);
    assert!(backend.is_icloud_source(&calendars[0].source_title, calendars[0].source_type));
    assert!(!backend.is_icloud_source("On My Mac", 0));
    assert!(!backend.is_icloud_source("Other CalDAV", 2));

    assert!(backend.list_incomplete("stub-calendar").unwrap().is_empty());
    let due = "2026-12-29T09:00:00+01:00";
    let id = backend
        .create("stub-calendar", "Write plan", due, Some("notes"))
        .unwrap();
    let listed = backend.list_incomplete("stub-calendar").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, id);
    assert_eq!(listed[0].title, "Write plan");
    assert_eq!(listed[0].due.as_deref(), Some(due));
    assert_eq!(listed[0].notes.as_deref(), Some("notes"));

    assert!(!backend.get_urgent(&id).unwrap());
    backend.set_urgent(&id, true).unwrap();
    assert!(backend.get_urgent(&id).unwrap());
    backend
        .update(&id, "Updated", "2026-12-29T10:00:00Z", None)
        .unwrap();
    let listed = backend.list_incomplete("stub-calendar").unwrap();
    assert_eq!(listed[0].title, "Updated");
    assert_eq!(listed[0].due.as_deref(), Some("2026-12-29T10:00:00Z"));
    assert!(listed[0].notes.is_none());

    backend.delete(&id).unwrap();
    assert!(backend.list_incomplete("stub-calendar").unwrap().is_empty());
    assert_eq!(backend.delete(&id).unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(backend.get_urgent(&id).unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(backend.set_urgent(&id, true).unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(
        backend.list_incomplete("missing").unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        backend
            .create("missing", "Title", due, None)
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        backend
            .create("stub-calendar", "bad\0title", due, None)
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        backend
            .update(&id, "Title", due, None)
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
}
