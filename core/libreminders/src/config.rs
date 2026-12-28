use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{ErrorCode, ErrorDetail};

pub const DEFAULT_MIN_LEAD_SECONDS: u32 = 120;
pub const DEFAULT_ADVERTISE_SUBNET: &str = "10.211.55.0/24";
pub const DEFAULT_PORT: u16 = 0;
pub const DEFAULT_LOG_LEVEL: &str = "info";

const ALLOWED_KEYS: [&str; 6] = [
    "list_name",
    "list_id",
    "min_lead_seconds",
    "advertise_subnet",
    "port",
    "log_level",
];

const LOG_LEVELS: [&str; 5] = ["trace", "debug", "info", "warn", "error"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Config {
    pub list_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_id: Option<String>,
    pub min_lead_seconds: u32,
    pub advertise_subnet: String,
    pub port: u16,
    pub log_level: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    list_name: String,
    #[serde(default)]
    list_id: Option<String>,
    #[serde(default = "default_min_lead_seconds")]
    min_lead_seconds: u32,
    #[serde(default = "default_advertise_subnet")]
    advertise_subnet: String,
    #[serde(default)]
    port: u16,
    #[serde(default = "default_log_level")]
    log_level: String,
}

fn default_min_lead_seconds() -> u32 {
    DEFAULT_MIN_LEAD_SECONDS
}

fn default_advertise_subnet() -> String {
    DEFAULT_ADVERTISE_SUBNET.to_string()
}

fn default_log_level() -> String {
    DEFAULT_LOG_LEVEL.to_string()
}

impl Config {
    pub fn from_json_str(input: &str) -> Result<Self, ErrorDetail> {
        let value: Value = serde_json::from_str(input).map_err(|error| {
            ErrorDetail::new(
                ErrorCode::ConfigInvalid,
                format!("config is not valid JSON: {error}"),
            )
        })?;
        Self::from_json_value(value)
    }

    pub fn from_json_value(value: Value) -> Result<Self, ErrorDetail> {
        let object = value.as_object().ok_or_else(|| {
            ErrorDetail::new(ErrorCode::ConfigInvalid, "config must be a JSON object")
        })?;
        for key in object.keys() {
            if !ALLOWED_KEYS.contains(&key.as_str()) {
                return Err(ErrorDetail::new(
                    ErrorCode::ConfigUnknownKey,
                    format!("unknown config key: {key}"),
                ));
            }
        }
        let raw: RawConfig = serde_json::from_value(value).map_err(|error| {
            ErrorDetail::new(
                ErrorCode::ConfigInvalid,
                format!("config value is invalid: {error}"),
            )
        })?;
        raw.validate()
    }

    pub fn to_json_pretty(&self) -> Result<String, ErrorDetail> {
        serde_json::to_string_pretty(self).map_err(|error| {
            ErrorDetail::new(
                ErrorCode::InternalError,
                format!("failed to serialize config: {error}"),
            )
        })
    }
}

impl RawConfig {
    fn validate(self) -> Result<Config, ErrorDetail> {
        if self.list_name.trim().is_empty() {
            return Err(config_invalid("list_name must not be empty"));
        }
        if let Some(list_id) = &self.list_id {
            if list_id.trim().is_empty() {
                return Err(config_invalid("list_id must not be empty"));
            }
        }
        validate_ipv4_cidr(&self.advertise_subnet)?;
        if !LOG_LEVELS.contains(&self.log_level.as_str()) {
            return Err(config_invalid(
                "log_level must be one of trace, debug, info, warn, error",
            ));
        }
        Ok(Config {
            list_name: self.list_name,
            list_id: self.list_id,
            min_lead_seconds: self.min_lead_seconds,
            advertise_subnet: self.advertise_subnet,
            port: self.port,
            log_level: self.log_level,
        })
    }
}

fn validate_ipv4_cidr(value: &str) -> Result<(), ErrorDetail> {
    let (address_text, prefix_text) = value
        .split_once('/')
        .ok_or_else(|| config_invalid("advertise_subnet must be an IPv4 CIDR"))?;
    if prefix_text.contains('/') {
        return Err(config_invalid("advertise_subnet must be an IPv4 CIDR"));
    }
    if address_text.parse::<Ipv4Addr>().is_err() {
        return Err(config_invalid("advertise_subnet address is not IPv4"));
    }
    let prefix = prefix_text
        .parse::<u8>()
        .map_err(|_| config_invalid("advertise_subnet prefix is not numeric"))?;
    if prefix > 32 {
        return Err(config_invalid(
            "advertise_subnet prefix must be between 0 and 32",
        ));
    }
    Ok(())
}

fn config_invalid(message: &str) -> ErrorDetail {
    ErrorDetail::new(ErrorCode::ConfigInvalid, message)
}
