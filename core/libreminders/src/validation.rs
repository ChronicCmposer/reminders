use std::borrow::Cow;

use jiff::{SignedDuration, Timestamp};

use crate::error::{ErrorCode, ErrorDetail};
use crate::schema::{CreateReminderItem, UpdateReminderPatch};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedDue {
    pub text: String,
    pub instant: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedCreateItem {
    pub title: String,
    pub due: ValidatedDue,
    pub notes: Option<String>,
    pub ref_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedUpdatePatch {
    pub id: String,
    pub title: Option<String>,
    pub due: Option<ValidatedDue>,
    pub notes: Option<String>,
}

pub fn parse_due(due: &str) -> Result<Timestamp, ErrorDetail> {
    if !has_rfc3339_shape(due) {
        return Err(invalid_due(due, "expected RFC 3339 with an explicit offset"));
    }
    truncate_fractional_seconds(due)
        .parse::<Timestamp>()
        .map_err(|error| invalid_due(due, &error.to_string()))
}

pub fn validate_due(
    due: &str,
    now: Timestamp,
    min_lead_seconds: u32,
) -> Result<ValidatedDue, ErrorDetail> {
    let instant = parse_due(due)?;
    let threshold = now
        .checked_add(SignedDuration::from_secs(i64::from(min_lead_seconds)))
        .map_err(|error| {
            ErrorDetail::new(
                ErrorCode::InternalError,
                format!("min_lead_seconds overflows the timestamp range: {error}"),
            )
        })?;
    if instant < threshold {
        return Err(ErrorDetail::new(
            ErrorCode::DueTooSoon,
            format!(
                "due {due} is earlier than now + {min_lead_seconds} seconds ({threshold})"
            ),
        ));
    }
    Ok(ValidatedDue {
        text: due.to_string(),
        instant,
    })
}

pub fn validate_create_item(
    item: &CreateReminderItem,
    now: Timestamp,
    min_lead_seconds: u32,
) -> Result<ValidatedCreateItem, ErrorDetail> {
    validate_non_empty(&item.title, "title")?;
    if let Some(ref_id) = &item.ref_id {
        validate_non_empty(ref_id, "ref")?;
    }
    let due = validate_due(&item.due, now, min_lead_seconds)?;
    Ok(ValidatedCreateItem {
        title: item.title.clone(),
        due,
        notes: item.notes.clone(),
        ref_id: item.ref_id.clone(),
    })
}

pub fn validate_update_patch(
    patch: &UpdateReminderPatch,
    now: Timestamp,
    min_lead_seconds: u32,
) -> Result<ValidatedUpdatePatch, ErrorDetail> {
    validate_non_empty(&patch.id, "id")?;
    if patch.title.is_none() && patch.due.is_none() && patch.notes.is_none() {
        return Err(ErrorDetail::new(
            ErrorCode::InvalidArgument,
            "update patch must set at least one of title, due, notes",
        ));
    }
    if let Some(title) = &patch.title {
        validate_non_empty(title, "title")?;
    }
    let due = match &patch.due {
        Some(text) => Some(validate_due(text, now, min_lead_seconds)?),
        None => None,
    };
    Ok(ValidatedUpdatePatch {
        id: patch.id.clone(),
        title: patch.title.clone(),
        due,
        notes: patch.notes.clone(),
    })
}

fn validate_non_empty(value: &str, field: &str) -> Result<(), ErrorDetail> {
    if value.trim().is_empty() {
        return Err(ErrorDetail::new(
            ErrorCode::InvalidArgument,
            format!("{field} must not be empty"),
        ));
    }
    Ok(())
}

fn invalid_due(due: &str, reason: &str) -> ErrorDetail {
    ErrorDetail::new(
        ErrorCode::InvalidDue,
        format!("invalid due {due:?}: {reason}"),
    )
}

fn has_rfc3339_shape(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 20 {
        return false;
    }
    let prefix = &bytes[..19];
    if !is_digits(&prefix[0..4])
        || prefix[4] != b'-'
        || !is_digits(&prefix[5..7])
        || prefix[7] != b'-'
        || !is_digits(&prefix[8..10])
        || !matches!(prefix[10], b'T' | b't')
        || !is_digits(&prefix[11..13])
        || prefix[13] != b':'
        || !is_digits(&prefix[14..16])
        || prefix[16] != b':'
        || !is_digits(&prefix[17..19])
    {
        return false;
    }
    let mut index = 19;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == start {
            return false;
        }
    }
    match bytes.get(index) {
        Some(b'Z') | Some(b'z') => index + 1 == bytes.len(),
        Some(b'+') | Some(b'-') => {
            index += 1;
            if bytes.len() != index + 5 {
                return false;
            }
            if !is_digits(&bytes[index..index + 2])
                || bytes[index + 2] != b':'
                || !is_digits(&bytes[index + 3..index + 5])
            {
                return false;
            }
            let offset_hour = two_digits(bytes[index], bytes[index + 1]);
            let offset_minute = two_digits(bytes[index + 3], bytes[index + 4]);
            offset_hour <= 23 && offset_minute <= 59
        }
        _ => false,
    }
}

fn truncate_fractional_seconds(text: &str) -> Cow<'_, str> {
    let bytes = text.as_bytes();
    if bytes.get(19) != Some(&b'.') {
        return Cow::Borrowed(text);
    }
    let mut end = 20;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end - 20 <= 9 {
        return Cow::Borrowed(text);
    }
    Cow::Owned(format!("{}{}", &text[..29], &text[end..]))
}

fn is_digits(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| byte.is_ascii_digit())
}

fn two_digits(high: u8, low: u8) -> u8 {
    (high - b'0') * 10 + (low - b'0')
}
