use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidArgument,
    InvalidDue,
    DueTooSoon,
    ListNotFound,
    NotIcloud,
    NotActive,
    UrgentUnconfirmed,
    RollbackFailed,
    NotFound,
    ConfigUnknownKey,
    ConfigInvalid,
    InterfaceNotFound,
    InterfaceAmbiguous,
    BridgeUnreachable,
    BridgeTimeout,
    MacUnavailable,
    InternalError,
    Unauthorized,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidArgument => "invalid_argument",
            Self::InvalidDue => "invalid_due",
            Self::DueTooSoon => "due_too_soon",
            Self::ListNotFound => "list_not_found",
            Self::NotIcloud => "not_icloud",
            Self::NotActive => "not_active",
            Self::UrgentUnconfirmed => "urgent_unconfirmed",
            Self::RollbackFailed => "rollback_failed",
            Self::NotFound => "not_found",
            Self::ConfigUnknownKey => "config_unknown_key",
            Self::ConfigInvalid => "config_invalid",
            Self::InterfaceNotFound => "interface_not_found",
            Self::InterfaceAmbiguous => "interface_ambiguous",
            Self::BridgeUnreachable => "bridge_unreachable",
            Self::BridgeTimeout => "bridge_timeout",
            Self::MacUnavailable => "mac_unavailable",
            Self::InternalError => "internal_error",
            Self::Unauthorized => "unauthorized",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ErrorDetail {
    pub code: ErrorCode,
    pub message: String,
}

impl ErrorDetail {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for ErrorDetail {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ErrorDetail {}
