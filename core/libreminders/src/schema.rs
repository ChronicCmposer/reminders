use std::borrow::Cow;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::ErrorCode;

pub const TOOL_CREATE_REMINDERS: &str = "create_reminders";
pub const TOOL_UPDATE_REMINDERS: &str = "update_reminders";
pub const TOOL_DELETE_REMINDERS: &str = "delete_reminders";
pub const TOOL_LIST_REMINDERS: &str = "list_reminders";
pub const SERVER_INSTRUCTIONS: &str =
    "Call list_reminders first. `due` is RFC 3339 with an explicit offset.";
pub const SERVER_NAME: &str = "reminders-bridge";
pub const SERVER_VERSION: &str = "0.1.0";
pub const LIST_REMINDERS_DESCRIPTION: &str =
    "List incomplete timed reminders in the configured Reminders list. Returns reminders with `id`, `title`, `due` (RFC 3339 with explicit offset), optional `notes`, plus a top-level `canary` object `{ok, checked_at, error?}` reporting the last Mac ReminderKit urgent-flag health check.";
pub const CREATE_REMINDERS_DESCRIPTION: &str =
    "Create reminders in the configured list. Only timed reminders are supported: each `due` is RFC 3339 with an explicit offset and must be at least `min_lead_seconds` (default 120 seconds, 2 minutes) in the future. Created reminders are marked Urgent automatically. Returns one per-item result in input order: success has `ok:true`, `id`, and optional echoed `ref`; failure has `ok:false`, `error`, and `message`.";
pub const UPDATE_REMINDERS_DESCRIPTION: &str =
    "Update existing reminders by `id` (get ids from list_reminders). Only active timed reminders can be updated; omitted fields keep their previous values. A changed `due` is RFC 3339 with an explicit offset and must be at least `min_lead_seconds` (default 120 seconds, 2 minutes) in the future. Updated reminders are marked Urgent automatically. Returns one per-item result in input order: success has `ok:true` and `id`; failure has `ok:false`, `error`, and `message`.";
pub const DELETE_REMINDERS_DESCRIPTION: &str =
    "Delete reminders by `id` (get ids from list_reminders). Only active timed reminders can be deleted. Returns one per-item result in input order: success has `ok:true` and `id`; failure has `ok:false`, `error`, and `message`.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRemindersArgs {
    pub items: Vec<CreateReminderItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateReminderItem {
    #[schemars(description = "Non-empty reminder title.")]
    pub title: String,
    #[schemars(
        description = "RFC 3339 timestamp with an explicit offset.",
        extend("format" = "date-time")
    )]
    pub due: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Optional reminder notes.")]
    pub notes: Option<String>,
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Optional caller-supplied reference echoed on success.")]
    pub ref_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateRemindersArgs {
    pub patches: Vec<UpdateReminderPatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateReminderPatch {
    #[schemars(description = "Reminder id from list_reminders.")]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Replacement non-empty title.")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        description = "Replacement RFC 3339 timestamp with an explicit offset.",
        extend("format" = "date-time")
    )]
    pub due: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "Replacement notes.")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteRemindersArgs {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListRemindersArgs {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoolLiteral<const VALUE: bool>;

impl<const VALUE: bool> Serialize for BoolLiteral<VALUE> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(VALUE)
    }
}

impl<'de, const VALUE: bool> Deserialize<'de> for BoolLiteral<VALUE> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = bool::deserialize(deserializer)?;
        if value != VALUE {
            return Err(serde::de::Error::custom("unexpected boolean literal"));
        }
        Ok(BoolLiteral)
    }
}

impl<const VALUE: bool> JsonSchema for BoolLiteral<VALUE> {
    fn schema_name() -> Cow<'static, str> {
        if VALUE {
            Cow::Borrowed("BooleanLiteralTrue")
        } else {
            Cow::Borrowed("BooleanLiteralFalse")
        }
    }

    fn schema_id() -> Cow<'static, str> {
        if VALUE {
            Cow::Borrowed("libreminders::schema::BoolLiteral<true>")
        } else {
            Cow::Borrowed("libreminders::schema::BoolLiteral<false>")
        }
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        if VALUE {
            json_schema!({"type": "boolean", "const": true})
        } else {
            json_schema!({"type": "boolean", "const": false})
        }
    }

    fn inline_schema() -> bool {
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemSuccess {
    pub ok: BoolLiteral<true>,
    pub id: String,
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub ref_id: Option<String>,
}

impl ItemSuccess {
    pub fn new(id: impl Into<String>, ref_id: Option<String>) -> Self {
        Self {
            ok: BoolLiteral,
            id: id.into(),
            ref_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemFailure {
    pub ok: BoolLiteral<false>,
    pub error: ErrorCode,
    pub message: String,
}

impl ItemFailure {
    pub fn new(error: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            ok: BoolLiteral,
            error,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ItemResult {
    Success(ItemSuccess),
    Failure(ItemFailure),
}

impl ItemResult {
    pub fn success(id: impl Into<String>, ref_id: Option<String>) -> Self {
        Self::Success(ItemSuccess::new(id, ref_id))
    }

    pub fn failure(error: ErrorCode, message: impl Into<String>) -> Self {
        Self::Failure(ItemFailure::new(error, message))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BatchResult {
    pub results: Vec<ItemResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReminderSummary {
    pub id: String,
    pub title: String,
    pub due: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CanaryResult {
    pub ok: bool,
    pub checked_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListRemindersResult {
    pub reminders: Vec<ReminderSummary>,
    pub canary: CanaryResult,
}
