pub mod config;
pub mod error;
pub mod paths;
pub mod pki;
pub mod schema;
pub mod tls;
pub mod validation;

pub use config::{
    Config, DEFAULT_ADVERTISE_SUBNET, DEFAULT_LOG_LEVEL, DEFAULT_MIN_LEAD_SECONDS, DEFAULT_PORT,
};
pub use error::{ErrorCode, ErrorDetail};
pub use pki::{generate_pki, validate_pki, PkiError, PkiPaths};
pub use schema::{
    BatchResult, BoolLiteral, CanaryResult, CreateReminderItem, CreateRemindersArgs,
    DeleteRemindersArgs, ItemFailure, ItemResult, ItemSuccess, ListRemindersArgs,
    ListRemindersResult, ReminderSummary, UpdateReminderPatch, UpdateRemindersArgs,
    SERVER_INSTRUCTIONS, TOOL_CREATE_REMINDERS, TOOL_DELETE_REMINDERS, TOOL_LIST_REMINDERS,
    TOOL_UPDATE_REMINDERS,
};
pub use tls::{
    client_config, server_config, server_name_from_srv_target, tls_acceptor, tls_connector,
};
pub use validation::{
    parse_due, validate_create_item, validate_due, validate_update_patch, ValidatedCreateItem,
    ValidatedDue, ValidatedUpdatePatch,
};

pub const CRATE_NAME: &str = "libreminders";
