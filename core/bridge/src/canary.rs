use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use jiff::{SignedDuration, Timestamp};
use libreminders::CanaryResult;

use crate::backend::ReminderBackend;
use crate::clock::Clock;
use crate::log::LogSink;

pub const CANARY_TITLE: &str = "Reminders Bridge Canary";
pub const CANARY_DUE_OFFSET_SECONDS: i64 = 3653 * 24 * 60 * 60;
pub const CANARY_INTERVAL_SECONDS: i64 = 24 * 60 * 60;

pub struct Canary {
    backend: Arc<dyn ReminderBackend>,
    list_id: String,
    clock: Arc<dyn Clock>,
    log: Arc<dyn LogSink>,
    last_result: Mutex<CanaryResult>,
    last_run_at: Mutex<Option<Timestamp>>,
    running: AtomicBool,
}

impl Canary {
    pub fn new(
        backend: Arc<dyn ReminderBackend>,
        list_id: String,
        clock: Arc<dyn Clock>,
        log: Arc<dyn LogSink>,
    ) -> Self {
        let initial = CanaryResult {
            ok: false,
            checked_at: clock.now().to_string(),
            error: Some("canary has not run".to_string()),
        };
        Self {
            backend,
            list_id,
            clock,
            log,
            last_result: Mutex::new(initial),
            last_run_at: Mutex::new(None),
            running: AtomicBool::new(false),
        }
    }

    pub fn run(&self) -> CanaryResult {
        self.try_run()
            .unwrap_or_else(|| self.last_result())
    }

    pub fn tick(&self) -> Option<CanaryResult> {
        let now = self.clock.now();
        let due = {
            let last = self.last_run_at.lock().unwrap();
            match *last {
                None => true,
                Some(last_at) => now.as_second() - last_at.as_second() >= CANARY_INTERVAL_SECONDS,
            }
        };
        if due { self.try_run() } else { None }
    }

    fn try_run(&self) -> Option<CanaryResult> {
        if self
            .running
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Acquire)
            .is_err()
        {
            return None;
        }
        let _guard = RunGuard {
            running: &self.running,
        };
        let now = self.clock.now();
        let checked_at = now.to_string();
        let outcome = canary_due_text(now).and_then(|due| self.execute(&due));
        let result = match outcome {
            Ok(()) => {
                self.log.info(&format!("canary ok checked_at={checked_at}"));
                CanaryResult {
                    ok: true,
                    checked_at,
                    error: None,
                }
            }
            Err(message) => {
                self.log.error(&format!("canary failed: {message}"));
                CanaryResult {
                    ok: false,
                    checked_at,
                    error: Some(message),
                }
            }
        };
        *self.last_result.lock().unwrap() = result.clone();
        *self.last_run_at.lock().unwrap() = Some(now);
        Some(result)
    }

    pub fn last_result(&self) -> CanaryResult {
        self.last_result.lock().unwrap().clone()
    }

    fn execute(&self, due: &str) -> Result<(), String> {
        let id = self
            .backend
            .create(&self.list_id, CANARY_TITLE, due, None)
            .map_err(|error| format!("create failed: {}", error.message))?;
        let urgent = (|| -> Result<(), String> {
            self.backend
                .set_urgent(&id, true)
                .map_err(|error| format!("set urgent failed: {}", error.message))?;
            match self.backend.get_urgent(&id) {
                Ok(true) => Ok(()),
                Ok(false) => Err("urgent read-back returned false".to_string()),
                Err(error) => Err(format!("urgent read-back failed: {}", error.message)),
            }
        })();
        match urgent {
            Ok(()) => self
                .backend
                .delete(&id)
                .map_err(|error| format!("delete failed for reminder {id}: {}", error.message)),
            Err(error) => match self.backend.delete(&id) {
                Ok(()) => Err(format!("{error}; reminder {id} was deleted")),
                Err(delete_error) => Err(format!(
                    "{error}; cleanup delete failed for reminder {id}: {}",
                    delete_error.message
                )),
            },
        }
    }
}

struct RunGuard<'a> {
    running: &'a AtomicBool,
}

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
    }
}

fn canary_due_text(now: Timestamp) -> Result<String, String> {
    let due = now
        .checked_add(SignedDuration::from_secs(CANARY_DUE_OFFSET_SECONDS))
        .map_err(|error| format!("cannot compute canary due: {error}"))?;
    Ok(due.to_string())
}
