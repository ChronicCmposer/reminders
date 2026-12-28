use std::path::PathBuf;

use libreminders::{ErrorCode, ErrorDetail, paths};

use crate::backend::FfiBackend;
use crate::preflight::{InterfaceChecker, InterfaceSelection, run_preflight};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliMode {
    Check,
    Serve,
}

pub fn parse_mode(args: &[String]) -> Result<CliMode, ErrorDetail> {
    match args {
        [] => Ok(CliMode::Serve),
        [argument] if argument == "--check" => Ok(CliMode::Check),
        _ => Err(ErrorDetail::new(
            ErrorCode::InvalidArgument,
            "usage: reminders-bridge [--check]",
        )),
    }
}

pub fn default_config_path() -> Result<PathBuf, ErrorDetail> {
    let home = std::env::var_os("HOME").ok_or_else(|| {
        ErrorDetail::new(ErrorCode::ConfigInvalid, "HOME environment variable is not set")
    })?;
    Ok(PathBuf::from(home)
        .join(paths::APP_SUPPORT_DIR)
        .join(paths::CONFIG_FILE_NAME))
}

pub struct PendingInterfaceChecker;

impl InterfaceChecker for PendingInterfaceChecker {
    fn check(&self, _advertise_subnet: &str) -> Result<InterfaceSelection, ErrorDetail> {
        Err(ErrorDetail::new(
            ErrorCode::InterfaceNotFound,
            "interface detection is not wired yet",
        ))
    }
}

pub fn run_main(args: Vec<String>) -> i32 {
    let mode = match parse_mode(&args) {
        Ok(mode) => mode,
        Err(error) => {
            eprintln!("error: {error}");
            return 2;
        }
    };
    match mode {
        CliMode::Check => {
            let config_path = match default_config_path() {
                Ok(path) => path,
                Err(error) => {
                    eprintln!("error: {error}");
                    return 1;
                }
            };
            let backend = FfiBackend::new();
            let checker = PendingInterfaceChecker;
            let report = run_preflight(&backend, &config_path, &checker);
            print!("{}", report.render());
            if report.is_ready() { 0 } else { 1 }
        }
        CliMode::Serve => {
            eprintln!("error: the MCP server is not wired yet");
            1
        }
    }
}
