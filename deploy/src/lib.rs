mod bundle;
mod fsutil;
mod linux;
mod macos;
mod signing;

use std::fmt;

use std::path::PathBuf;

pub use bundle::{find_bundle, Bundle, BUILD_INFO_FILE_NAME};
pub use linux::{stage_linux, LinuxOutcome, LinuxPaths, PLUGIN_SUBDIR};
pub use macos::{
    local_hostname, run_check_process, stage_macos, CheckOutcome, MacOutcome, MacPaths,
    LAUNCH_AGENT_LABEL,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployError {
    message: String,
}

impl DeployError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for DeployError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for DeployError {}

pub type Result<T> = std::result::Result<T, DeployError>;

pub fn parse_args(args: &[String]) -> Result<bool> {
    match args {
        [] => Ok(false),
        [argument] if argument == "--force" => Ok(true),
        _ => Err(DeployError::new("usage: deploy [--force]")),
    }
}

fn home_dir() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| DeployError::new("HOME environment variable is not set"))
}

fn check_failure_message(outcome: &CheckOutcome) -> String {
    if outcome.timed_out {
        format!(
            "staged reminders-bridge --check timed out after {} seconds",
            macos::CHECK_TIMEOUT_SECONDS
        )
    } else {
        match outcome.exit_code {
            Some(code) => format!("staged reminders-bridge --check exited with status {code}"),
            None => "staged reminders-bridge --check was terminated by a signal".to_string(),
        }
    }
}

pub fn run_cli(args: &[String]) -> Result<()> {
    let force = parse_args(args)?;
    let home = home_dir()?;
    let current_exe = std::env::current_exe()
        .map_err(|error| DeployError::new(format!("cannot determine current executable: {error}")))?;
    let exe_dir = current_exe.parent().ok_or_else(|| {
        DeployError::new(format!(
            "current executable has no parent directory: {}",
            current_exe.display()
        ))
    })?;
    let bundle = find_bundle(exe_dir, &home)?;

    if cfg!(target_os = "macos") {
        let paths = MacPaths::for_home(&home);
        let hostname = local_hostname()?;
        let outcome = stage_macos(&paths, &bundle, &hostname, &mut run_check_process)?;
        for path in &outcome.staged {
            println!("staged {}", path.display());
        }
        println!("{}", outcome.guidance);
        if !outcome.check.success {
            return Err(DeployError::new(check_failure_message(&outcome.check)));
        }
        Ok(())
    } else {
        let paths = LinuxPaths::default();
        let outcome = stage_linux(&paths, &bundle, force)?;
        for path in &outcome.installed {
            println!("installed {}", path.display());
        }
        println!("{}", outcome.guidance);
        Ok(())
    }
}
