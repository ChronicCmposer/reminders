pub mod backend;
pub mod canary;
pub mod cli;
pub mod clock;
pub mod fake;
pub mod log;
pub mod preflight;
pub mod service;

pub use backend::{
    AuthStatus, BackendError, FfiBackend, ReminderBackend, ReminderCalendar, ReminderRecord,
};
pub use canary::{CANARY_DUE_OFFSET_SECONDS, CANARY_INTERVAL_SECONDS, CANARY_TITLE};
pub use cli::{CliMode, PendingInterfaceChecker, default_config_path, parse_mode, run_main};
pub use clock::{Clock, SystemClock};
pub use fake::{FakeBackend, FakeReminder};
pub use log::{LogSink, StderrLog};
pub use preflight::{
    InterfaceChecker, InterfaceSelection, PreflightReady, PreflightReport, PreflightStep,
    load_config, run_preflight, write_config,
};
pub use service::Service;
