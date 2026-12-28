use std::sync::Mutex;

use libreminders::ErrorCode;

use crate::backend::{
    AuthStatus, BackendError, ReminderBackend, ReminderCalendar, ReminderRecord,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeReminder {
    pub id: String,
    pub calendar_id: String,
    pub title: String,
    pub due: Option<String>,
    pub notes: Option<String>,
    pub urgent: bool,
    pub completed: bool,
}

struct FakeState {
    calendars: Vec<ReminderCalendar>,
    reminders: Vec<FakeReminder>,
    creations: Vec<(String, String)>,
    next_id: u64,
    update_calls: usize,
    delete_calls: usize,
    auth_status: AuthStatus,
    grant_on_request: bool,
    fail_set_urgent: bool,
    readback_false: bool,
    fail_get_urgent: bool,
    fail_create: bool,
    fail_list: bool,
    missing_selectors: Option<Vec<String>>,
    fail_update_on_call: Option<usize>,
    fail_update_code: ErrorCode,
    fail_delete_on_call: Option<usize>,
}

pub struct FakeBackend {
    state: Mutex<FakeState>,
}

impl FakeBackend {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(FakeState {
                calendars: Vec::new(),
                reminders: Vec::new(),
                creations: Vec::new(),
                next_id: 1,
                update_calls: 0,
                delete_calls: 0,
                auth_status: AuthStatus::FullAccess,
                grant_on_request: true,
                fail_set_urgent: false,
                readback_false: false,
                fail_get_urgent: false,
                fail_create: false,
                fail_list: false,
                missing_selectors: None,
                fail_update_on_call: None,
                fail_update_code: ErrorCode::InternalError,
                fail_delete_on_call: None,
            }),
        }
    }

    pub fn add_calendar(&self, id: &str, title: &str, source_title: &str, source_type: i64) {
        self.state.lock().unwrap().calendars.push(ReminderCalendar {
            id: id.to_string(),
            title: title.to_string(),
            source_title: source_title.to_string(),
            source_type,
        });
    }

    pub fn add_reminder(
        &self,
        calendar_id: &str,
        title: &str,
        due: Option<&str>,
        notes: Option<&str>,
        completed: bool,
    ) -> String {
        let mut state = self.state.lock().unwrap();
        let id = next_reminder_id(&mut state);
        state.reminders.push(FakeReminder {
            id: id.clone(),
            calendar_id: calendar_id.to_string(),
            title: title.to_string(),
            due: due.map(str::to_string),
            notes: notes.map(str::to_string),
            urgent: false,
            completed,
        });
        id
    }

    pub fn complete(&self, id: &str) {
        let mut state = self.state.lock().unwrap();
        for reminder in &mut state.reminders {
            if reminder.id == id {
                reminder.completed = true;
            }
        }
    }

    pub fn reminders(&self) -> Vec<FakeReminder> {
        self.state.lock().unwrap().reminders.clone()
    }

    pub fn creations(&self) -> Vec<(String, String)> {
        self.state.lock().unwrap().creations.clone()
    }

    pub fn configure_auth(&self, status: AuthStatus, grant_on_request: bool) {
        let mut state = self.state.lock().unwrap();
        state.auth_status = status;
        state.grant_on_request = grant_on_request;
    }

    pub fn set_fail_set_urgent(&self, fail: bool) {
        self.state.lock().unwrap().fail_set_urgent = fail;
    }

    pub fn set_readback_false(&self, fail: bool) {
        self.state.lock().unwrap().readback_false = fail;
    }

    pub fn set_fail_get_urgent(&self, fail: bool) {
        self.state.lock().unwrap().fail_get_urgent = fail;
    }

    pub fn set_fail_create(&self, fail: bool) {
        self.state.lock().unwrap().fail_create = fail;
    }

    pub fn set_fail_list(&self, fail: bool) {
        self.state.lock().unwrap().fail_list = fail;
    }

    pub fn set_missing_selectors(&self, missing: Option<Vec<String>>) {
        self.state.lock().unwrap().missing_selectors = missing;
    }

    pub fn fail_update_after(&self, offset: usize) {
        self.fail_update_after_with_code(offset, ErrorCode::InternalError);
    }

    pub fn fail_update_after_with_code(&self, offset: usize, code: ErrorCode) {
        let mut state = self.state.lock().unwrap();
        state.fail_update_on_call = Some(state.update_calls + 1 + offset);
        state.fail_update_code = code;
    }

    pub fn fail_delete_after(&self, offset: usize) {
        let mut state = self.state.lock().unwrap();
        state.fail_delete_on_call = Some(state.delete_calls + 1 + offset);
    }
}

fn next_reminder_id(state: &mut FakeState) -> String {
    let id = format!("fake-reminder-{:06}", state.next_id);
    state.next_id += 1;
    id
}

impl ReminderBackend for FakeBackend {
    fn authorization_status(&self) -> AuthStatus {
        self.state.lock().unwrap().auth_status
    }

    fn request_full_access(&self) -> Result<AuthStatus, BackendError> {
        let mut state = self.state.lock().unwrap();
        if state.grant_on_request {
            state.auth_status = AuthStatus::FullAccess;
        }
        Ok(state.auth_status)
    }

    fn probe_reminderkit(&self) -> Result<(), BackendError> {
        let state = self.state.lock().unwrap();
        match &state.missing_selectors {
            Some(missing) => Err(BackendError::new(
                ErrorCode::UrgentUnconfirmed,
                format!("ReminderKit probe failed: missing {}", missing.join(";")),
            )),
            None => Ok(()),
        }
    }

    fn list_calendars(&self) -> Result<Vec<ReminderCalendar>, BackendError> {
        Ok(self.state.lock().unwrap().calendars.clone())
    }

    fn list_incomplete(&self, calendar_id: &str) -> Result<Vec<ReminderRecord>, BackendError> {
        let state = self.state.lock().unwrap();
        if state.fail_list {
            return Err(BackendError::new(
                ErrorCode::InternalError,
                "simulated list failure",
            ));
        }
        if !state
            .calendars
            .iter()
            .any(|calendar| calendar.id == calendar_id)
        {
            return Err(BackendError::new(
                ErrorCode::NotFound,
                format!("calendar {calendar_id} not found"),
            ));
        }
        Ok(state
            .reminders
            .iter()
            .filter(|reminder| reminder.calendar_id == calendar_id && !reminder.completed)
            .map(|reminder| ReminderRecord {
                id: reminder.id.clone(),
                title: reminder.title.clone(),
                due: reminder.due.clone(),
                notes: reminder.notes.clone(),
            })
            .collect())
    }

    fn create(
        &self,
        calendar_id: &str,
        title: &str,
        due: &str,
        notes: Option<&str>,
    ) -> Result<String, BackendError> {
        let mut state = self.state.lock().unwrap();
        if state.fail_create {
            return Err(BackendError::new(
                ErrorCode::InternalError,
                "simulated create failure",
            ));
        }
        if calendar_id.trim().is_empty() || title.trim().is_empty() || due.trim().is_empty() {
            return Err(BackendError::new(
                ErrorCode::InvalidArgument,
                "calendar_id, title, and due must not be empty",
            ));
        }
        if !state
            .calendars
            .iter()
            .any(|calendar| calendar.id == calendar_id)
        {
            return Err(BackendError::new(
                ErrorCode::NotFound,
                format!("calendar {calendar_id} not found"),
            ));
        }
        let id = next_reminder_id(&mut state);
        state
            .creations
            .push((title.to_string(), due.to_string()));
        state.reminders.push(FakeReminder {
            id: id.clone(),
            calendar_id: calendar_id.to_string(),
            title: title.to_string(),
            due: Some(due.to_string()),
            notes: notes.map(str::to_string),
            urgent: false,
            completed: false,
        });
        Ok(id)
    }

    fn update(
        &self,
        id: &str,
        title: &str,
        due: &str,
        notes: Option<&str>,
    ) -> Result<(), BackendError> {
        let mut state = self.state.lock().unwrap();
        state.update_calls += 1;
        if state.fail_update_on_call == Some(state.update_calls) {
            return Err(BackendError::new(
                state.fail_update_code,
                "simulated update failure",
            ));
        }
        if id.trim().is_empty() || title.trim().is_empty() || due.trim().is_empty() {
            return Err(BackendError::new(
                ErrorCode::InvalidArgument,
                "id, title, and due must not be empty",
            ));
        }
        let index = state
            .reminders
            .iter()
            .position(|reminder| reminder.id == id)
            .ok_or_else(|| {
                BackendError::new(ErrorCode::NotFound, format!("reminder {id} not found"))
            })?;
        if state.reminders[index].completed {
            return Err(BackendError::new(
                ErrorCode::NotActive,
                format!("reminder {id} is not active"),
            ));
        }
        state.reminders[index].title = title.to_string();
        state.reminders[index].due = Some(due.to_string());
        state.reminders[index].notes = notes.map(str::to_string);
        Ok(())
    }

    fn delete(&self, id: &str) -> Result<(), BackendError> {
        let mut state = self.state.lock().unwrap();
        state.delete_calls += 1;
        if state.fail_delete_on_call == Some(state.delete_calls) {
            return Err(BackendError::new(
                ErrorCode::InternalError,
                "simulated delete failure",
            ));
        }
        let index = state
            .reminders
            .iter()
            .position(|reminder| reminder.id == id)
            .ok_or_else(|| {
                BackendError::new(ErrorCode::NotFound, format!("reminder {id} not found"))
            })?;
        if state.reminders[index].completed {
            return Err(BackendError::new(
                ErrorCode::NotActive,
                format!("reminder {id} is not active"),
            ));
        }
        state.reminders.remove(index);
        Ok(())
    }

    fn get_urgent(&self, id: &str) -> Result<bool, BackendError> {
        let state = self.state.lock().unwrap();
        if state.fail_get_urgent {
            return Err(BackendError::new(
                ErrorCode::InternalError,
                "simulated urgent read failure",
            ));
        }
        let reminder = state
            .reminders
            .iter()
            .find(|reminder| reminder.id == id)
            .ok_or_else(|| {
                BackendError::new(ErrorCode::NotFound, format!("reminder {id} not found"))
            })?;
        if state.readback_false {
            return Ok(false);
        }
        Ok(reminder.urgent)
    }

    fn set_urgent(&self, id: &str, urgent: bool) -> Result<(), BackendError> {
        let mut state = self.state.lock().unwrap();
        if state.fail_set_urgent {
            return Err(BackendError::new(
                ErrorCode::UrgentUnconfirmed,
                "simulated urgent failure",
            ));
        }
        let index = state
            .reminders
            .iter()
            .position(|reminder| reminder.id == id)
            .ok_or_else(|| {
                BackendError::new(ErrorCode::NotFound, format!("reminder {id} not found"))
            })?;
        if state.reminders[index].completed {
            return Err(BackendError::new(
                ErrorCode::NotActive,
                format!("reminder {id} is not active"),
            ));
        }
        state.reminders[index].urgent = urgent;
        Ok(())
    }
}
