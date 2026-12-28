use std::ffi::{CStr, CString, c_char};
use std::ptr::{null, null_mut};

use libreminders::{ErrorCode, ErrorDetail};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderCalendar {
    pub id: String,
    pub title: String,
    pub source_title: String,
    pub source_type: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderRecord {
    pub id: String,
    pub title: String,
    pub due: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthStatus {
    NotDetermined,
    Restricted,
    Denied,
    FullAccess,
    WriteOnly,
    Unknown,
}

impl AuthStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotDetermined => "notDetermined",
            Self::Restricted => "restricted",
            Self::Denied => "denied",
            Self::FullAccess => "fullAccess",
            Self::WriteOnly => "writeOnly",
            Self::Unknown => "unknown",
        }
    }

    fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::NotDetermined,
            1 => Self::Restricted,
            2 => Self::Denied,
            3 => Self::FullAccess,
            4 => Self::WriteOnly,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendError {
    pub code: ErrorCode,
    pub message: String,
}

impl BackendError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<BackendError> for ErrorDetail {
    fn from(error: BackendError) -> Self {
        ErrorDetail::new(error.code, error.message)
    }
}

pub trait ReminderBackend: Send + Sync {
    fn authorization_status(&self) -> AuthStatus;
    fn request_full_access(&self) -> Result<AuthStatus, BackendError>;
    fn probe_reminderkit(&self) -> Result<(), BackendError>;
    fn list_calendars(&self) -> Result<Vec<ReminderCalendar>, BackendError>;
    fn list_incomplete(&self, calendar_id: &str) -> Result<Vec<ReminderRecord>, BackendError>;
    fn create(
        &self,
        calendar_id: &str,
        title: &str,
        due: &str,
        notes: Option<&str>,
    ) -> Result<String, BackendError>;
    fn update(
        &self,
        id: &str,
        title: &str,
        due: &str,
        notes: Option<&str>,
    ) -> Result<(), BackendError>;
    fn delete(&self, id: &str) -> Result<(), BackendError>;
    fn get_urgent(&self, id: &str) -> Result<bool, BackendError>;
    fn set_urgent(&self, id: &str, urgent: bool) -> Result<(), BackendError>;

    fn is_icloud_source(&self, source_title: &str, source_type: i64) -> bool {
        source_type == 2 && source_title.eq_ignore_ascii_case("iCloud")
    }
}

const RF_OK: i32 = 0;

fn status_code(status: i32) -> ErrorCode {
    match status {
        1 => ErrorCode::InvalidArgument,
        2 => ErrorCode::Unauthorized,
        3 => ErrorCode::NotFound,
        4 => ErrorCode::NotActive,
        5 | 6 => ErrorCode::UrgentUnconfirmed,
        7 => ErrorCode::InternalError,
        8 => ErrorCode::InternalError,
        9 => ErrorCode::InternalError,
        _ => ErrorCode::InternalError,
    }
}

fn status_label(status: i32) -> &'static str {
    match status {
        1 => "invalid argument",
        2 => "unauthorized",
        3 => "not found",
        4 => "not active",
        5 => "urgent unavailable",
        6 => "urgent unconfirmed",
        7 => "eventkit error",
        8 => "timeout",
        9 => "internal error",
        _ => "unknown error",
    }
}

fn status_error(operation: &str, status: i32) -> BackendError {
    BackendError::new(
        status_code(status),
        format!("{operation} failed: {} (status {status})", status_label(status)),
    )
}

fn c_string(value: &str, field: &str) -> Result<CString, BackendError> {
    CString::new(value).map_err(|_| {
        BackendError::new(
            ErrorCode::InvalidArgument,
            format!("{field} must not contain a NUL byte"),
        )
    })
}

fn read_c_string(value: *mut c_char) -> Option<String> {
    if value.is_null() {
        return None;
    }
    Some(unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned())
}

fn required_c_string(
    value: *mut c_char,
    field: &str,
    operation: &str,
) -> Result<String, BackendError> {
    read_c_string(value).ok_or_else(|| {
        BackendError::new(
            ErrorCode::InternalError,
            format!("{operation} returned a null {field}"),
        )
    })
}

#[repr(C)]
struct RfReminder {
    id: *mut c_char,
    title: *mut c_char,
    due: *mut c_char,
    notes: *mut c_char,
}

#[repr(C)]
struct RfCalendar {
    id: *mut c_char,
    title: *mut c_char,
    source_title: *mut c_char,
    source_type: i64,
}

unsafe extern "C" {
    fn rf_authorization_status() -> i32;
    fn rf_request_full_access(out_status: *mut i32) -> i32;
    fn rf_reminderkit_probe(out_missing_selectors: *mut *mut c_char) -> i32;
    fn rf_list_reminder_calendars(
        out_items: *mut *mut RfCalendar,
        out_count: *mut usize,
    ) -> i32;
    fn rf_list_incomplete_reminders(
        calendar_id: *const c_char,
        out_items: *mut *mut RfReminder,
        out_count: *mut usize,
    ) -> i32;
    fn rf_create_reminder(
        calendar_id: *const c_char,
        title: *const c_char,
        due_rfc3339: *const c_char,
        notes: *const c_char,
        out_id: *mut *mut c_char,
    ) -> i32;
    fn rf_update_reminder(
        id: *const c_char,
        title: *const c_char,
        due_rfc3339: *const c_char,
        notes: *const c_char,
    ) -> i32;
    fn rf_delete_reminder(id: *const c_char) -> i32;
    fn rf_get_urgent(id: *const c_char, out_urgent: *mut bool) -> i32;
    fn rf_set_urgent(id: *const c_char, urgent: bool) -> i32;
    fn rf_string_free(value: *mut c_char);
    fn rf_reminders_free(items: *mut RfReminder, count: usize);
    fn rf_calendars_free(items: *mut RfCalendar, count: usize);
}

pub struct FfiBackend;

impl FfiBackend {
    pub fn new() -> Self {
        Self
    }
}

impl ReminderBackend for FfiBackend {
    fn authorization_status(&self) -> AuthStatus {
        AuthStatus::from_raw(unsafe { rf_authorization_status() })
    }

    fn request_full_access(&self) -> Result<AuthStatus, BackendError> {
        let mut raw: i32 = 0;
        let status = unsafe { rf_request_full_access(&mut raw) };
        if status != RF_OK {
            return Err(status_error("request full access", status));
        }
        Ok(AuthStatus::from_raw(raw))
    }

    fn probe_reminderkit(&self) -> Result<(), BackendError> {
        let mut missing: *mut c_char = null_mut();
        let status = unsafe { rf_reminderkit_probe(&mut missing) };
        let missing_text = read_c_string(missing);
        if !missing.is_null() {
            unsafe { rf_string_free(missing) };
        }
        if status == RF_OK {
            return Ok(());
        }
        let list = missing_text.unwrap_or_default();
        let message = if list.is_empty() {
            format!("ReminderKit probe failed (status {status})")
        } else {
            format!("ReminderKit probe failed: missing {list}")
        };
        Err(BackendError::new(status_code(status), message))
    }

    fn list_calendars(&self) -> Result<Vec<ReminderCalendar>, BackendError> {
        let mut items: *mut RfCalendar = null_mut();
        let mut count: usize = 0;
        let status = unsafe { rf_list_reminder_calendars(&mut items, &mut count) };
        if status != RF_OK {
            if !items.is_null() {
                unsafe { rf_calendars_free(items, count) };
            }
            return Err(status_error("list reminder calendars", status));
        }
        let result = if items.is_null() {
            if count == 0 {
                Ok(Vec::new())
            } else {
                Err(BackendError::new(
                    ErrorCode::InternalError,
                    "list reminder calendars returned null items with a non-zero count",
                ))
            }
        } else {
            let slice = unsafe { std::slice::from_raw_parts(items, count) };
            let mut calendars = Vec::with_capacity(count);
            let mut conversion_error = None;
            for entry in slice {
                let id = match required_c_string(entry.id, "calendar id", "list reminder calendars")
                {
                    Ok(value) => value,
                    Err(error) => {
                        conversion_error = Some(error);
                        break;
                    }
                };
                let title =
                    match required_c_string(entry.title, "calendar title", "list reminder calendars")
                    {
                        Ok(value) => value,
                        Err(error) => {
                            conversion_error = Some(error);
                            break;
                        }
                    };
                let source_title = match required_c_string(
                    entry.source_title,
                    "calendar source title",
                    "list reminder calendars",
                ) {
                    Ok(value) => value,
                    Err(error) => {
                        conversion_error = Some(error);
                        break;
                    }
                };
                calendars.push(ReminderCalendar {
                    id,
                    title,
                    source_title,
                    source_type: entry.source_type,
                });
            }
            match conversion_error {
                Some(error) => Err(error),
                None => Ok(calendars),
            }
        };
        if !items.is_null() {
            unsafe { rf_calendars_free(items, count) };
        }
        result
    }

    fn list_incomplete(&self, calendar_id: &str) -> Result<Vec<ReminderRecord>, BackendError> {
        let calendar_text = c_string(calendar_id, "calendar id")?;
        let mut items: *mut RfReminder = null_mut();
        let mut count: usize = 0;
        let status = unsafe {
            rf_list_incomplete_reminders(calendar_text.as_ptr(), &mut items, &mut count)
        };
        if status != RF_OK {
            if !items.is_null() {
                unsafe { rf_reminders_free(items, count) };
            }
            return Err(status_error("list incomplete reminders", status));
        }
        let result = if items.is_null() {
            if count == 0 {
                Ok(Vec::new())
            } else {
                Err(BackendError::new(
                    ErrorCode::InternalError,
                    "list incomplete reminders returned null items with a non-zero count",
                ))
            }
        } else {
            let slice = unsafe { std::slice::from_raw_parts(items, count) };
            let mut reminders = Vec::with_capacity(count);
            let mut conversion_error = None;
            for entry in slice {
                let id = match required_c_string(
                    entry.id,
                    "reminder id",
                    "list incomplete reminders",
                ) {
                    Ok(value) => value,
                    Err(error) => {
                        conversion_error = Some(error);
                        break;
                    }
                };
                let title = match required_c_string(
                    entry.title,
                    "reminder title",
                    "list incomplete reminders",
                ) {
                    Ok(value) => value,
                    Err(error) => {
                        conversion_error = Some(error);
                        break;
                    }
                };
                reminders.push(ReminderRecord {
                    id,
                    title,
                    due: read_c_string(entry.due),
                    notes: read_c_string(entry.notes),
                });
            }
            match conversion_error {
                Some(error) => Err(error),
                None => Ok(reminders),
            }
        };
        if !items.is_null() {
            unsafe { rf_reminders_free(items, count) };
        }
        result
    }

    fn create(
        &self,
        calendar_id: &str,
        title: &str,
        due: &str,
        notes: Option<&str>,
    ) -> Result<String, BackendError> {
        let calendar_text = c_string(calendar_id, "calendar id")?;
        let title_text = c_string(title, "title")?;
        let due_text = c_string(due, "due")?;
        let notes_text = match notes {
            Some(value) => Some(c_string(value, "notes")?),
            None => None,
        };
        let notes_pointer = notes_text
            .as_ref()
            .map_or(null(), |value| value.as_ptr());
        let mut out_id: *mut c_char = null_mut();
        let status = unsafe {
            rf_create_reminder(
                calendar_text.as_ptr(),
                title_text.as_ptr(),
                due_text.as_ptr(),
                notes_pointer,
                &mut out_id,
            )
        };
        if status != RF_OK {
            if !out_id.is_null() {
                unsafe { rf_string_free(out_id) };
            }
            return Err(status_error("create reminder", status));
        }
        let id = required_c_string(out_id, "reminder id", "create reminder");
        if !out_id.is_null() {
            unsafe { rf_string_free(out_id) };
        }
        id
    }

    fn update(
        &self,
        id: &str,
        title: &str,
        due: &str,
        notes: Option<&str>,
    ) -> Result<(), BackendError> {
        let id_text = c_string(id, "id")?;
        let title_text = c_string(title, "title")?;
        let due_text = c_string(due, "due")?;
        let notes_text = match notes {
            Some(value) => Some(c_string(value, "notes")?),
            None => None,
        };
        let notes_pointer = notes_text
            .as_ref()
            .map_or(null(), |value| value.as_ptr());
        let status = unsafe {
            rf_update_reminder(
                id_text.as_ptr(),
                title_text.as_ptr(),
                due_text.as_ptr(),
                notes_pointer,
            )
        };
        if status != RF_OK {
            return Err(status_error("update reminder", status));
        }
        Ok(())
    }

    fn delete(&self, id: &str) -> Result<(), BackendError> {
        let id_text = c_string(id, "id")?;
        let status = unsafe { rf_delete_reminder(id_text.as_ptr()) };
        if status != RF_OK {
            return Err(status_error("delete reminder", status));
        }
        Ok(())
    }

    fn get_urgent(&self, id: &str) -> Result<bool, BackendError> {
        let id_text = c_string(id, "id")?;
        let mut urgent = false;
        let status = unsafe { rf_get_urgent(id_text.as_ptr(), &mut urgent) };
        if status != RF_OK {
            return Err(status_error("get urgent", status));
        }
        Ok(urgent)
    }

    fn set_urgent(&self, id: &str, urgent: bool) -> Result<(), BackendError> {
        let id_text = c_string(id, "id")?;
        let status = unsafe { rf_set_urgent(id_text.as_ptr(), urgent) };
        if status != RF_OK {
            return Err(status_error("set urgent", status));
        }
        Ok(())
    }
}
