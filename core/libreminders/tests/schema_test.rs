use libreminders::{
    BatchResult, CanaryResult, CreateReminderItem, CreateRemindersArgs, DeleteRemindersArgs,
    ErrorCode, ErrorDetail, ItemResult, ListRemindersArgs, ListRemindersResult,
    ReminderSummary, UpdateReminderPatch, UpdateRemindersArgs,
};
use schemars::schema_for;
use serde_json::{json, Value};

#[test]
fn error_codes_serialize_to_contract_strings() {
    let codes = [
        (ErrorCode::InvalidArgument, "invalid_argument"),
        (ErrorCode::InvalidDue, "invalid_due"),
        (ErrorCode::DueTooSoon, "due_too_soon"),
        (ErrorCode::ListNotFound, "list_not_found"),
        (ErrorCode::NotIcloud, "not_icloud"),
        (ErrorCode::NotActive, "not_active"),
        (ErrorCode::UrgentUnconfirmed, "urgent_unconfirmed"),
        (ErrorCode::RollbackFailed, "rollback_failed"),
        (ErrorCode::NotFound, "not_found"),
        (ErrorCode::ConfigUnknownKey, "config_unknown_key"),
        (ErrorCode::ConfigInvalid, "config_invalid"),
        (ErrorCode::InterfaceNotFound, "interface_not_found"),
        (ErrorCode::InterfaceAmbiguous, "interface_ambiguous"),
        (ErrorCode::BridgeUnreachable, "bridge_unreachable"),
        (ErrorCode::BridgeTimeout, "bridge_timeout"),
        (ErrorCode::MacUnavailable, "mac_unavailable"),
        (ErrorCode::InternalError, "internal_error"),
        (ErrorCode::Unauthorized, "unauthorized"),
    ];
    for (code, text) in codes {
        assert_eq!(code.as_str(), text);
        assert_eq!(serde_json::to_value(code).unwrap(), json!(text));
        assert_eq!(
            serde_json::from_value::<ErrorCode>(json!(text)).unwrap(),
            code
        );
    }
}

#[test]
fn error_detail_round_trips() {
    let detail = ErrorDetail::new(ErrorCode::InvalidDue, "bad due");
    let value = serde_json::to_value(&detail).unwrap();
    assert_eq!(
        value,
        json!({"code": "invalid_due", "message": "bad due"})
    );
    assert_eq!(serde_json::from_value::<ErrorDetail>(value).unwrap(), detail);
}

#[test]
fn create_args_round_trip_with_ref_and_notes() {
    let raw = json!({
        "items": [{
            "title": "Plan the day",
            "due": "2026-12-29T09:00:00+01:00",
            "notes": "two things",
            "ref": "plan"
        }]
    });
    let args: CreateRemindersArgs = serde_json::from_value(raw).unwrap();
    assert_eq!(args.items.len(), 1);
    assert_eq!(args.items[0].title, "Plan the day");
    assert_eq!(args.items[0].due, "2026-12-29T09:00:00+01:00");
    assert_eq!(args.items[0].notes.as_deref(), Some("two things"));
    assert_eq!(args.items[0].ref_id.as_deref(), Some("plan"));
    let value = serde_json::to_value(&args).unwrap();
    assert_eq!(value["items"][0]["ref"], "plan");
    assert!(value["items"][0].get("ref_id").is_none());
}

#[test]
fn create_item_omits_absent_optional_fields() {
    let item = CreateReminderItem {
        title: "Call Alex".into(),
        due: "2026-12-29T09:00:00Z".into(),
        notes: None,
        ref_id: None,
    };
    let value = serde_json::to_value(&item).unwrap();
    let object = value.as_object().unwrap();
    assert!(!object.contains_key("notes"));
    assert!(!object.contains_key("ref"));
}

#[test]
fn create_and_update_reject_unknown_fields() {
    let bad_item = json!({
        "items": [{
            "title": "Plan",
            "due": "2026-12-29T09:00:00Z",
            "extra": true
        }]
    });
    assert!(serde_json::from_value::<CreateRemindersArgs>(bad_item).is_err());
    let bad_patch = json!({"patches": [{"id": "r1", "extra": true}]});
    assert!(serde_json::from_value::<UpdateRemindersArgs>(bad_patch).is_err());
    let bad_delete = json!({"ids": ["a"], "extra": []});
    assert!(serde_json::from_value::<DeleteRemindersArgs>(bad_delete).is_err());
}

#[test]
fn update_patch_omits_absent_fields() {
    let patch: UpdateReminderPatch =
        serde_json::from_value(json!({"id": "r1", "title": "New"})).unwrap();
    assert_eq!(patch.id, "r1");
    assert_eq!(patch.title.as_deref(), Some("New"));
    assert!(patch.due.is_none());
    assert!(patch.notes.is_none());
    let value = serde_json::to_value(&patch).unwrap();
    assert_eq!(value, json!({"id": "r1", "title": "New"}));
}

#[test]
fn delete_and_list_args_round_trip() {
    let delete: DeleteRemindersArgs =
        serde_json::from_value(json!({"ids": ["a", "b"]})).unwrap();
    assert_eq!(delete.ids, vec!["a".to_string(), "b".to_string()]);
    let list: ListRemindersArgs = serde_json::from_value(json!({})).unwrap();
    assert_eq!(list, ListRemindersArgs::default());
    assert!(serde_json::from_value::<ListRemindersArgs>(json!({"x": 1})).is_err());
}

#[test]
fn item_results_serialize_as_tagged_by_ok() {
    let success = ItemResult::success("reminder-1", Some("plan".into()));
    assert_eq!(
        serde_json::to_value(&success).unwrap(),
        json!({"ok": true, "id": "reminder-1", "ref": "plan"})
    );
    assert_eq!(
        serde_json::to_value(ItemResult::success("reminder-2", None)).unwrap(),
        json!({"ok": true, "id": "reminder-2"})
    );
    let failure = ItemResult::failure(ErrorCode::InvalidDue, "bad due");
    assert_eq!(
        serde_json::to_value(&failure).unwrap(),
        json!({"ok": false, "error": "invalid_due", "message": "bad due"})
    );
    assert_eq!(
        serde_json::from_value::<ItemResult>(json!({"ok": true, "id": "x"})).unwrap(),
        ItemResult::success("x", None)
    );
    assert_eq!(
        serde_json::from_value::<ItemResult>(
            json!({"ok": false, "error": "not_found", "message": "gone"})
        )
        .unwrap(),
        ItemResult::failure(ErrorCode::NotFound, "gone")
    );
}

#[test]
fn item_result_rejects_mismatched_shapes() {
    assert!(serde_json::from_value::<ItemResult>(json!({"ok": false, "id": "x"})).is_err());
    assert!(serde_json::from_value::<ItemResult>(
        json!({"ok": true, "id": "x", "error": "invalid_due", "message": "bad"})
    )
    .is_err());
    assert!(serde_json::from_value::<ItemResult>(
        json!({"ok": false, "error": "not_found"})
    )
    .is_err());
}

#[test]
fn batch_result_serializes_aligned_results() {
    let batch = BatchResult {
        results: vec![
            ItemResult::success("a", None),
            ItemResult::failure(ErrorCode::NotFound, "missing"),
        ],
    };
    assert_eq!(
        serde_json::to_value(&batch).unwrap(),
        json!({
            "results": [
                {"ok": true, "id": "a"},
                {"ok": false, "error": "not_found", "message": "missing"}
            ]
        })
    );
}

#[test]
fn list_result_serializes_reminders_and_canary() {
    let result = ListRemindersResult {
        reminders: vec![ReminderSummary {
            id: "reminder-1".into(),
            title: "Plan the day".into(),
            due: "2026-12-29T09:00:00+01:00".into(),
            notes: None,
        }],
        canary: CanaryResult {
            ok: true,
            checked_at: "2026-12-28T12:00:00Z".into(),
            error: None,
        },
    };
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        json!({
            "reminders": [{
                "id": "reminder-1",
                "title": "Plan the day",
                "due": "2026-12-29T09:00:00+01:00"
            }],
            "canary": {
                "ok": true,
                "checked_at": "2026-12-28T12:00:00Z"
            }
        })
    );
}

#[test]
fn create_schema_describes_required_and_optional_fields() {
    let value = serde_json::to_value(schema_for!(CreateRemindersArgs)).unwrap();
    assert_eq!(value["properties"]["items"]["type"], "array");
    assert_eq!(value["required"], json!(["items"]));
    let item = &value["$defs"]["CreateReminderItem"];
    let properties = item["properties"].as_object().unwrap();
    assert!(properties.contains_key("title"));
    assert!(properties.contains_key("due"));
    assert!(properties.contains_key("notes"));
    assert!(properties.contains_key("ref"));
    assert!(!properties.contains_key("ref_id"));
    assert_eq!(item["required"], json!(["title", "due"]));
    assert_eq!(properties["due"]["format"], "date-time");
}

#[test]
fn update_delete_and_list_schemas_are_objects() {
    let update = serde_json::to_value(schema_for!(UpdateRemindersArgs)).unwrap();
    assert_eq!(update["properties"]["patches"]["type"], "array");
    assert_eq!(update["required"], json!(["patches"]));
    let patch = &update["$defs"]["UpdateReminderPatch"];
    assert_eq!(patch["required"], json!(["id"]));
    let delete = serde_json::to_value(schema_for!(DeleteRemindersArgs)).unwrap();
    assert_eq!(delete["properties"]["ids"]["type"], "array");
    let list = serde_json::to_value(schema_for!(ListRemindersArgs)).unwrap();
    assert_eq!(list["type"], "object");
}

#[test]
fn result_schemas_include_canary_and_error_enum() {
    let list = serde_json::to_value(schema_for!(ListRemindersResult)).unwrap();
    let text = list.to_string();
    assert!(text.contains("canary"));
    assert!(text.contains("checked_at"));
    let item = serde_json::to_value(schema_for!(ItemResult)).unwrap();
    let text = item.to_string();
    assert!(text.contains("\"const\":true"));
    assert!(text.contains("\"const\":false"));
    assert!(text.contains("invalid_due"));
    let error_codes: Value = serde_json::to_value(schema_for!(ErrorCode)).unwrap();
    let text = error_codes.to_string();
    for code in [
        "invalid_due",
        "due_too_soon",
        "list_not_found",
        "not_icloud",
        "not_active",
        "urgent_unconfirmed",
        "rollback_failed",
        "not_found",
        "config_unknown_key",
        "config_invalid",
        "interface_not_found",
        "interface_ambiguous",
        "bridge_unreachable",
        "bridge_timeout",
        "mac_unavailable",
        "internal_error",
        "unauthorized",
    ] {
        assert!(text.contains(code), "missing error code {code}");
    }
}
