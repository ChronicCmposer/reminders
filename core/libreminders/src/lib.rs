pub mod config;
pub mod error;
pub mod paths;
pub mod schema;
pub mod validation;

pub use config::{
    Config, DEFAULT_ADVERTISE_SUBNET, DEFAULT_LOG_LEVEL, DEFAULT_MIN_LEAD_SECONDS, DEFAULT_PORT,
};
pub use error::{ErrorCode, ErrorDetail};
pub use schema::{
    BatchResult, BoolLiteral, CanaryResult, CreateReminderItem, CreateRemindersArgs,
    DeleteRemindersArgs, ItemFailure, ItemResult, ItemSuccess, ListRemindersArgs,
    ListRemindersResult, ReminderSummary, UpdateReminderPatch, UpdateRemindersArgs,
    SERVER_INSTRUCTIONS, TOOL_CREATE_REMINDERS, TOOL_DELETE_REMINDERS, TOOL_LIST_REMINDERS,
    TOOL_UPDATE_REMINDERS,
};
pub use validation::{
    parse_due, validate_create_item, validate_due, validate_update_patch, ValidatedCreateItem,
    ValidatedDue, ValidatedUpdatePatch,
};

pub const CRATE_NAME: &str = "libreminders";
