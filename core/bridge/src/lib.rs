pub mod backend;
pub mod bonjour;
pub mod canary;
pub mod cli;
pub mod clock;
pub mod fake;
pub mod interface;
pub mod log;
pub mod logging;
pub mod mcp;
pub mod preflight;
pub mod server;
pub mod service;

pub use backend::{
    AuthStatus, BackendError, FfiBackend, ReminderBackend, ReminderCalendar, ReminderRecord,
};
pub use bonjour::{
    BonjourEvent, BonjourRegistration, SERVICE_NAME, SERVICE_TYPE, TXT_PATH, TXT_VERSION,
};
pub use canary::{CANARY_DUE_OFFSET_SECONDS, CANARY_INTERVAL_SECONDS, CANARY_TITLE};
pub use cli::{CliMode, default_config_path, parse_mode, run_main};
pub use clock::{Clock, SystemClock};
pub use fake::{FakeBackend, FakeReminder};
pub use interface::{
    INTERFACE_RECHECK_SECONDS, InterfaceAction, SystemInterfaceChecker, interface_transition,
    list_interfaces, select_interface,
};
pub use log::{LogSink, StderrLog};
pub use logging::{DEFAULT_MAX_LOG_BYTES, DEFAULT_MAX_LOG_FILES, LOG_FILE_NAME, LoggingGuard, SizeCappedWriter, init_file_logging, init_file_logging_with};
pub use mcp::{BridgeServer, SERVER_NAME, SERVER_VERSION, http_service};
pub use preflight::{
    InterfaceChecker, InterfaceSelection, PreflightReady, PreflightReport, PreflightStep,
    load_config, run_preflight, write_config,
};
pub use service::Service;
