use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use libreminders::{
    BatchResult, CanaryResult, Config, CreateReminderItem, CreateRemindersArgs, DeleteRemindersArgs,
    ErrorCode, ErrorDetail, ItemResult, ListRemindersResult, ReminderSummary, UpdateReminderPatch,
    UpdateRemindersArgs, validate_create_item, validate_update_patch,
};

use crate::backend::{BackendError, ReminderBackend, ReminderRecord};
use crate::canary::Canary;
use crate::clock::Clock;
use crate::log::LogSink;

pub struct Service {
    backend: Arc<dyn ReminderBackend>,
    min_lead_seconds: u32,
    list_id: String,
    clock: Arc<dyn Clock>,
    ref_memo: Mutex<HashMap<String, String>>,
    canary: Canary,
    log: Arc<dyn LogSink>,
}

impl Service {
    pub fn new(
        backend: Arc<dyn ReminderBackend>,
        config: Config,
        list_id: String,
        clock: Arc<dyn Clock>,
        log: Arc<dyn LogSink>,
    ) -> Self {
        let canary = Canary::new(
            backend.clone(),
            list_id.clone(),
            clock.clone(),
            log.clone(),
        );
        let service = Self {
            backend,
            min_lead_seconds: config.min_lead_seconds,
            list_id,
            clock,
            ref_memo: Mutex::new(HashMap::new()),
            canary,
            log,
        };
        service.canary.run();
        service
    }

    pub fn list_reminders(&self) -> Result<ListRemindersResult, ErrorDetail> {
        let records = match self.backend.list_incomplete(&self.list_id) {
            Ok(records) => records,
            Err(error) => {
                let error = ErrorDetail::from(error);
                self.log.info(&format!(
                    "tool=list_reminders error={} message={}",
                    error.code, error.message
                ));
                return Err(error);
            }
        };
        let reminders = records
            .into_iter()
            .filter_map(|record| {
                let ReminderRecord {
                    id,
                    title,
                    due,
                    notes,
                } = record;
                due.map(|due| ReminderSummary {
                    id,
                    title,
                    due,
                    notes,
                })
            })
            .collect();
        let result = ListRemindersResult {
            reminders,
            canary: self.canary.last_result(),
        };
        self.log.info(&format!(
            "tool=list_reminders reminders={} canary_ok={}",
            result.reminders.len(),
            result.canary.ok
        ));
        Ok(result)
    }

    pub fn create_reminders(&self, args: &CreateRemindersArgs) -> BatchResult {
        let now = self.clock.now();
        let results = args
            .items
            .iter()
            .map(|item| self.create_item(item, now))
            .collect::<Vec<_>>();
        self.log_batch("create_reminders", &results);
        BatchResult { results }
    }

    pub fn update_reminders(&self, args: &UpdateRemindersArgs) -> BatchResult {
        let now = self.clock.now();
        let results = args
            .patches
            .iter()
            .map(|patch| self.update_patch(patch, now))
            .collect::<Vec<_>>();
        self.log_batch("update_reminders", &results);
        BatchResult { results }
    }

    pub fn delete_reminders(&self, args: &DeleteRemindersArgs) -> BatchResult {
        let results = args
            .ids
            .iter()
            .map(|id| self.delete_one(id))
            .collect::<Vec<_>>();
        self.log_batch("delete_reminders", &results);
        BatchResult { results }
    }

    pub fn run_canary(&self) -> CanaryResult {
        self.canary.run()
    }

    pub fn tick_canary(&self) -> Option<CanaryResult> {
        self.canary.tick()
    }

    pub fn last_canary(&self) -> CanaryResult {
        self.canary.last_result()
    }

    fn log_batch(&self, tool: &str, results: &[ItemResult]) {
        let summary = results
            .iter()
            .enumerate()
            .map(|(index, result)| match result {
                ItemResult::Success(_) => format!("{index}:ok"),
                ItemResult::Failure(failure) => format!("{index}:error={}", failure.error),
            })
            .collect::<Vec<_>>()
            .join(",");
        self.log.info(&format!("tool={tool} results=[{summary}]"));
    }

    fn create_item(&self, item: &CreateReminderItem, now: Timestamp) -> ItemResult {
        let validated = match validate_create_item(item, now, self.min_lead_seconds) {
            Ok(value) => value,
            Err(error) => return ItemResult::failure(error.code, error.message),
        };
        if let Some(ref_id) = &validated.ref_id {
            let existing_id = {
                self.ref_memo
                    .lock()
                    .unwrap()
                    .get(ref_id)
                    .cloned()
            };
            if let Some(id) = existing_id {
                match self.find_active(&id) {
                    Ok(Some(_)) => return ItemResult::success(id, Some(ref_id.clone())),
                    Ok(None) => {}
                    Err(error) => return ItemResult::failure(error.code, error.message),
                }
            }
        }
        let id = match self.backend.create(
            &self.list_id,
            &validated.title,
            &validated.due.text,
            validated.notes.as_deref(),
        ) {
            Ok(id) => id,
            Err(error) => return ItemResult::failure(error.code, error.message),
        };
        match self.confirm_urgent(&id) {
            Ok(()) => {
                if let Some(ref_id) = &validated.ref_id {
                    self.ref_memo
                        .lock()
                        .unwrap()
                        .insert(ref_id.clone(), id.clone());
                }
                ItemResult::success(id, validated.ref_id)
            }
            Err(reason) => match self.backend.delete(&id) {
                Ok(()) => ItemResult::failure(
                    reason.code,
                    format!("{}; reminder {id} was deleted", reason.message),
                ),
                Err(delete_error) => ItemResult::failure(
                    ErrorCode::RollbackFailed,
                    format!(
                        "reminder {id} created but {} and rollback delete failed: {}",
                        reason.message, delete_error.message
                    ),
                ),
            },
        }
    }

    fn update_patch(&self, patch: &UpdateReminderPatch, now: Timestamp) -> ItemResult {
        let validated = match validate_update_patch(patch, now, self.min_lead_seconds) {
            Ok(value) => value,
            Err(error) => return ItemResult::failure(error.code, error.message),
        };
        let existing = match self.find_active(&validated.id) {
            Ok(Some(record)) => record,
            Ok(None) => {
                return ItemResult::failure(
                    ErrorCode::NotActive,
                    format!("reminder {} is not active", validated.id),
                );
            }
            Err(error) => return ItemResult::failure(error.code, error.message),
        };
        let old_due = match existing.due {
            Some(due) => due,
            None => {
                return ItemResult::failure(
                    ErrorCode::InvalidArgument,
                    format!(
                        "reminder {} has no due date; only timed reminders can be updated",
                        validated.id
                    ),
                );
            }
        };
        let new_title = validated.title.unwrap_or(existing.title.clone());
        let new_due = match &validated.due {
            Some(due) => due.text.clone(),
            None => old_due.clone(),
        };
        let new_notes = match validated.notes {
            Some(notes) => Some(notes),
            None => existing.notes.clone(),
        };
        if let Err(error) = self.backend.update(
            &validated.id,
            &new_title,
            &new_due,
            new_notes.as_deref(),
        ) {
            let code = match error.code {
                ErrorCode::NotFound | ErrorCode::NotActive => ErrorCode::NotActive,
                other => other,
            };
            return ItemResult::failure(code, error.message);
        }
        match self.confirm_urgent(&validated.id) {
            Ok(()) => ItemResult::success(validated.id, None),
            Err(reason) => match self.backend.update(
                &validated.id,
                &existing.title,
                &old_due,
                existing.notes.as_deref(),
            ) {
                Ok(()) => ItemResult::failure(
                    reason.code,
                    format!("{}; previous values restored", reason.message),
                ),
                Err(restore_error) => ItemResult::failure(
                    ErrorCode::RollbackFailed,
                    format!(
                        "reminder {} updated but {} and restoring previous values failed: {}",
                        validated.id, reason.message, restore_error.message
                    ),
                ),
            },
        }
    }

    fn delete_one(&self, id: &str) -> ItemResult {
        if id.trim().is_empty() {
            return ItemResult::failure(ErrorCode::InvalidArgument, "id must not be empty");
        }
        match self.find_active(id) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return ItemResult::failure(
                    ErrorCode::NotActive,
                    format!("reminder {id} is not active"),
                );
            }
            Err(error) => return ItemResult::failure(error.code, error.message),
        }
        match self.backend.delete(id) {
            Ok(()) => ItemResult::success(id, None),
            Err(error) => {
                let code = match error.code {
                    ErrorCode::NotFound | ErrorCode::NotActive => ErrorCode::NotActive,
                    other => other,
                };
                ItemResult::failure(code, error.message)
            }
        }
    }

    fn find_active(&self, id: &str) -> Result<Option<ReminderRecord>, BackendError> {
        let records = self.backend.list_incomplete(&self.list_id)?;
        Ok(records.into_iter().find(|record| record.id == id))
    }

    fn confirm_urgent(&self, id: &str) -> Result<(), ErrorDetail> {
        self.backend.set_urgent(id, true).map_err(|error| {
            ErrorDetail::new(
                ErrorCode::UrgentUnconfirmed,
                format!("set urgent failed: {}", error.message),
            )
        })?;
        match self.backend.get_urgent(id) {
            Ok(true) => Ok(()),
            Ok(false) => Err(ErrorDetail::new(
                ErrorCode::UrgentUnconfirmed,
                "urgent read-back returned false",
            )),
            Err(error) => Err(ErrorDetail::new(
                ErrorCode::UrgentUnconfirmed,
                format!("urgent read-back failed: {}", error.message),
            )),
        }
    }
}
