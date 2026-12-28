use libreminders::{
    Config, ErrorCode, DEFAULT_ADVERTISE_SUBNET, DEFAULT_LOG_LEVEL, DEFAULT_MIN_LEAD_SECONDS,
    DEFAULT_PORT,
};

#[test]
fn minimal_config_uses_defaults() {
    let config = Config::from_json_str(r#"{"list_name": "Reminders"}"#).unwrap();
    assert_eq!(config.list_name, "Reminders");
    assert_eq!(config.list_id, None);
    assert_eq!(config.min_lead_seconds, DEFAULT_MIN_LEAD_SECONDS);
    assert_eq!(config.min_lead_seconds, 120);
    assert_eq!(config.advertise_subnet, DEFAULT_ADVERTISE_SUBNET);
    assert_eq!(config.advertise_subnet, "10.211.55.0/24");
    assert_eq!(config.port, DEFAULT_PORT);
    assert_eq!(config.port, 0);
    assert_eq!(config.log_level, DEFAULT_LOG_LEVEL);
    assert_eq!(config.log_level, "info");
}

#[test]
fn full_config_parses_all_fields() {
    let config = Config::from_json_str(
        r#"{
            "list_name": "Day Plan",
            "list_id": "calendar-123",
            "min_lead_seconds": 300,
            "advertise_subnet": "192.168.10.0/23",
            "port": 8443,
            "log_level": "debug"
        }"#,
    )
    .unwrap();
    assert_eq!(config.list_name, "Day Plan");
    assert_eq!(config.list_id.as_deref(), Some("calendar-123"));
    assert_eq!(config.min_lead_seconds, 300);
    assert_eq!(config.advertise_subnet, "192.168.10.0/23");
    assert_eq!(config.port, 8443);
    assert_eq!(config.log_level, "debug");
}

#[test]
fn null_list_id_is_treated_as_absent() {
    let config = Config::from_json_str(r#"{"list_name": "Reminders", "list_id": null}"#).unwrap();
    assert_eq!(config.list_id, None);
}

#[test]
fn unknown_key_is_rejected_with_config_unknown_key() {
    let error =
        Config::from_json_str(r#"{"list_name": "Reminders", "list_nam": "typo"}"#).unwrap_err();
    assert_eq!(error.code, ErrorCode::ConfigUnknownKey);
    assert!(error.message.contains("list_nam"));
    let nested = Config::from_json_str(r#"{"list_name": "Reminders", "extra": {"x": 1}}"#)
        .unwrap_err();
    assert_eq!(nested.code, ErrorCode::ConfigUnknownKey);
}

#[test]
fn missing_or_wrongly_typed_fields_are_config_invalid() {
    let cases = [
        r#"{}"#,
        r#"{"min_lead_seconds": 120}"#,
        r#"{"list_name": 5}"#,
        r#"{"list_name": "Reminders", "min_lead_seconds": "120"}"#,
        r#"{"list_name": "Reminders", "min_lead_seconds": -1}"#,
        r#"{"list_name": "Reminders", "port": "8443"}"#,
        r#"{"list_name": "Reminders", "port": 70000}"#,
        r#"{"list_name": "Reminders", "port": -1}"#,
        r#"{"list_name": "Reminders", "log_level": 1}"#,
        r#"{"list_name": "Reminders", "advertise_subnet": 1}"#,
        r#"[]"#,
        r#""Reminders""#,
        r#"null"#,
        r#""#,
        r#"{"list_name": "Reminders""#,
    ];
    for case in cases {
        let error = Config::from_json_str(case).unwrap_err();
        assert_eq!(error.code, ErrorCode::ConfigInvalid, "case {case}");
    }
}

#[test]
fn empty_required_and_optional_strings_are_rejected() {
    for case in [
        r#"{"list_name": ""}"#,
        r#"{"list_name": "   "}"#,
        r#"{"list_name": "Reminders", "list_id": ""}"#,
        r#"{"list_name": "Reminders", "list_id": "  "}"#,
    ] {
        let error = Config::from_json_str(case).unwrap_err();
        assert_eq!(error.code, ErrorCode::ConfigInvalid, "case {case}");
    }
}

#[test]
fn advertise_subnet_must_be_ipv4_cidr() {
    for valid in ["10.211.55.0/24", "0.0.0.0/0", "192.168.1.1/32", "172.16.0.0/12"] {
        let input = format!(r#"{{"list_name": "Reminders", "advertise_subnet": "{valid}"}}"#);
        assert!(Config::from_json_str(&input).is_ok(), "valid {valid}");
    }
    for invalid in [
        "10.211.55.0",
        "10.211.55.0/33",
        "10.211.55.0/-1",
        "10.211.55.0/",
        "/24",
        "10.211.55/24",
        "10.211.55.0/24/24",
        "not-an-ip/24",
        "::1/128",
        "10.211.55.0/abc",
    ] {
        let input = format!(r#"{{"list_name": "Reminders", "advertise_subnet": "{invalid}"}}"#);
        let error = Config::from_json_str(&input).unwrap_err();
        assert_eq!(error.code, ErrorCode::ConfigInvalid, "invalid {invalid}");
    }
}

#[test]
fn log_level_accepts_only_known_levels() {
    for valid in ["trace", "debug", "info", "warn", "error"] {
        let input = format!(r#"{{"list_name": "Reminders", "log_level": "{valid}"}}"#);
        assert!(Config::from_json_str(&input).is_ok(), "valid {valid}");
    }
    for invalid in ["verbose", "INFO", "", "warning"] {
        let input = format!(r#"{{"list_name": "Reminders", "log_level": "{invalid}"}}"#);
        let error = Config::from_json_str(&input).unwrap_err();
        assert_eq!(error.code, ErrorCode::ConfigInvalid, "invalid {invalid}");
    }
}

#[test]
fn config_serializes_and_reparses() {
    let config = Config::from_json_str(
        r#"{"list_name": "Reminders", "list_id": "calendar-1", "port": 8443}"#,
    )
    .unwrap();
    let json = config.to_json_pretty().unwrap();
    let reparsed = Config::from_json_str(&json).unwrap();
    assert_eq!(reparsed, config);
    let without_id = Config::from_json_str(r#"{"list_name": "Reminders"}"#).unwrap();
    let json = without_id.to_json_pretty().unwrap();
    assert!(!json.contains("list_id"));
    assert_eq!(Config::from_json_str(&json).unwrap(), without_id);
}
