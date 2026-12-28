use jiff::Timestamp;
use libreminders::{
    parse_due, validate_create_item, validate_due, validate_update_patch, CreateReminderItem,
    ErrorCode, UpdateReminderPatch,
};

fn timestamp(text: &str) -> Timestamp {
    text.parse::<Timestamp>().unwrap()
}

fn now() -> Timestamp {
    timestamp("2026-12-28T12:00:00Z")
}

#[test]
fn parse_due_accepts_rfc3339_with_offsets() {
    let zulu = parse_due("2026-12-29T09:00:00Z").unwrap();
    let offset = parse_due("2026-12-29T10:00:00+01:00").unwrap();
    let negative = parse_due("2026-12-29T04:00:00-05:00").unwrap();
    assert_eq!(zulu, offset);
    assert_eq!(zulu, negative);
    let fractional = parse_due("2026-12-29T09:00:00.250Z").unwrap();
    assert_eq!(fractional.as_second(), zulu.as_second());
    let lowercase = parse_due("2026-12-29t09:00:00z").unwrap();
    assert_eq!(lowercase, zulu);
    let long_fraction = parse_due("2026-12-29T09:00:00.123456789123Z").unwrap();
    let nanosecond_fraction = parse_due("2026-12-29T09:00:00.123456789Z").unwrap();
    assert_eq!(long_fraction, nanosecond_fraction);
    assert!(parse_due("2026-12-29T09:00:00-00:00").is_ok());
}

#[test]
fn parse_due_rejects_missing_and_malformed_values() {
    let cases = [
        "",
        "2026-12-29",
        "2026-12-29T09:00:00",
        "2026-12-29T09:00:00+0100",
        "2026-12-29T09:00:00+01",
        "2026-12-29T09:00Z",
        "2026-12-29 09:00:00Z",
        "2026-12-29T09:00:00+24:00",
        "2026-12-29T09:00:00+01:60",
        "2026-12-29T24:00:00Z",
        "2026-02-30T09:00:00Z",
        "2026-12-29T09:00:00.Z",
        "not-a-date",
        "2026-12-29T09:00:00Z trailing",
    ];
    for case in cases {
        let error = parse_due(case).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidDue, "case {case:?}");
    }
}

#[test]
fn validate_due_enforces_minimum_lead_time() {
    let lead = 120;
    let too_soon = validate_due("2026-12-28T12:01:59Z", now(), lead).unwrap_err();
    assert_eq!(too_soon.code, ErrorCode::DueTooSoon);
    assert!(validate_due("2026-12-28T12:02:00Z", now(), lead).is_ok());
    assert!(validate_due("2026-12-28T12:02:01Z", now(), lead).is_ok());
    assert!(validate_due("2026-12-28T11:59:59Z", now(), lead).is_err());
    assert_eq!(
        validate_due("2026-12-28T12:02:00Z", now(), lead)
            .unwrap()
            .text,
        "2026-12-28T12:02:00Z"
    );
    assert!(validate_due("2026-12-28T13:02:00+01:00", now(), lead).is_ok());
    assert!(validate_due("2026-12-28T12:00:00Z", now(), 0).is_ok());
    assert!(validate_due("2026-12-28T11:59:59Z", now(), 0).is_err());
}

#[test]
fn validate_due_preserves_offset_string_for_ffi() {
    let validated = validate_due("2026-12-28T13:05:00+01:00", now(), 120).unwrap();
    assert_eq!(validated.text, "2026-12-28T13:05:00+01:00");
    assert_eq!(
        validated.instant,
        timestamp("2026-12-28T12:05:00Z")
    );
}

#[test]
fn validate_create_item_accepts_valid_item() {
    let item = CreateReminderItem {
        title: "Plan the day".into(),
        due: "2026-12-28T13:05:00+01:00".into(),
        notes: Some("notes".into()),
        ref_id: Some("plan".into()),
    };
    let validated = validate_create_item(&item, now(), 120).unwrap();
    assert_eq!(validated.title, "Plan the day");
    assert_eq!(validated.notes.as_deref(), Some("notes"));
    assert_eq!(validated.ref_id.as_deref(), Some("plan"));
    assert_eq!(validated.due.text, "2026-12-28T13:05:00+01:00");
}

#[test]
fn validate_create_item_rejects_invalid_fields() {
    let base = CreateReminderItem {
        title: "Plan".into(),
        due: "2026-12-28T13:00:00Z".into(),
        notes: None,
        ref_id: None,
    };
    let mut empty_title = base.clone();
    empty_title.title = "   ".into();
    assert_eq!(
        validate_create_item(&empty_title, now(), 120)
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
    let mut empty_ref = base.clone();
    empty_ref.ref_id = Some(" ".into());
    assert_eq!(
        validate_create_item(&empty_ref, now(), 120)
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
    let mut bad_due = base.clone();
    bad_due.due = "2026-12-28T13:00:00".into();
    assert_eq!(
        validate_create_item(&bad_due, now(), 120)
            .unwrap_err()
            .code,
        ErrorCode::InvalidDue
    );
    let mut soon_due = base;
    soon_due.due = "2026-12-28T12:00:00Z".into();
    assert_eq!(
        validate_create_item(&soon_due, now(), 120)
            .unwrap_err()
            .code,
        ErrorCode::DueTooSoon
    );
}

#[test]
fn validate_update_patch_requires_a_change() {
    let patch = UpdateReminderPatch {
        id: "reminder-1".into(),
        title: None,
        due: None,
        notes: None,
    };
    assert_eq!(
        validate_update_patch(&patch, now(), 120)
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
}

#[test]
fn validate_update_patch_checks_present_fields() {
    let base = UpdateReminderPatch {
        id: "reminder-1".into(),
        title: None,
        due: None,
        notes: None,
    };
    let mut empty_id = base.clone();
    empty_id.title = Some("Title".into());
    empty_id.id = "".into();
    assert_eq!(
        validate_update_patch(&empty_id, now(), 120)
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
    let mut empty_title = base.clone();
    empty_title.title = Some("  ".into());
    assert_eq!(
        validate_update_patch(&empty_title, now(), 120)
            .unwrap_err()
            .code,
        ErrorCode::InvalidArgument
    );
    let mut bad_due = base.clone();
    bad_due.due = Some("2026-12-28".into());
    assert_eq!(
        validate_update_patch(&bad_due, now(), 120)
            .unwrap_err()
            .code,
        ErrorCode::InvalidDue
    );
    let mut soon_due = base.clone();
    soon_due.due = Some("2026-12-28T12:01:00Z".into());
    assert_eq!(
        validate_update_patch(&soon_due, now(), 120)
            .unwrap_err()
            .code,
        ErrorCode::DueTooSoon
    );
    let mut notes_only = base.clone();
    notes_only.notes = Some(String::new());
    let validated = validate_update_patch(&notes_only, now(), 120).unwrap();
    assert_eq!(validated.notes.as_deref(), Some(""));
    assert!(validated.title.is_none());
    assert!(validated.due.is_none());
    let mut all_fields = base;
    all_fields.title = Some("New title".into());
    all_fields.due = Some("2026-12-28T13:00:00Z".into());
    all_fields.notes = Some("New notes".into());
    let validated = validate_update_patch(&all_fields, now(), 120).unwrap();
    assert_eq!(validated.id, "reminder-1");
    assert_eq!(validated.title.as_deref(), Some("New title"));
    assert_eq!(validated.due.as_ref().unwrap().text, "2026-12-28T13:00:00Z");
    assert_eq!(validated.notes.as_deref(), Some("New notes"));
}
