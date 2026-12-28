use std::net::Ipv4Addr;
use std::path::Path;

use libreminders::{Config, ErrorCode, ErrorDetail};

use crate::backend::{AuthStatus, ReminderBackend};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InterfaceSelection {
    pub name: String,
    pub address: Ipv4Addr,
    pub index: u32,
}

pub trait InterfaceChecker: Send + Sync {
    fn check(&self, advertise_subnet: &str) -> Result<InterfaceSelection, ErrorDetail>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightStep {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightReady {
    pub config: Config,
    pub interface: InterfaceSelection,
    pub list_id: String,
    pub list_id_cached: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightReport {
    pub steps: Vec<PreflightStep>,
    pub outcome: Result<PreflightReady, ErrorDetail>,
}

impl PreflightReport {
    pub fn is_ready(&self) -> bool {
        self.outcome.is_ok()
    }

    pub fn render(&self) -> String {
        let mut output = String::new();
        for step in &self.steps {
            let status = if step.ok { "ok" } else { "FAIL" };
            output.push_str(&format!("{status} {}: {}\n", step.name, step.detail));
        }
        match &self.outcome {
            Ok(_) => output.push_str("preflight: ok\n"),
            Err(error) => output.push_str(&format!("preflight: failed ({error})\n")),
        }
        output
    }
}

pub fn load_config(path: &Path) -> Result<Config, ErrorDetail> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        ErrorDetail::new(
            ErrorCode::ConfigInvalid,
            format!("failed to read config {}: {error}", path.display()),
        )
    })?;
    Config::from_json_str(&text)
}

pub fn write_config(path: &Path, config: &Config) -> Result<(), ErrorDetail> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let json = config.to_json_pretty()?;
    let contents = format!("{json}\n");
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            ErrorDetail::new(
                ErrorCode::ConfigInvalid,
                format!("config path {} has no file name", path.display()),
            )
        })?;
    let parent = path.parent().ok_or_else(|| {
        ErrorDetail::new(
            ErrorCode::ConfigInvalid,
            format!("config path {} has no parent directory", path.display()),
        )
    })?;
    let temp_path = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    let mut file = options.open(&temp_path).map_err(|error| {
        ErrorDetail::new(
            ErrorCode::InternalError,
            format!("failed to create config temp file: {error}"),
        )
    })?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        std::fs::set_permissions(&temp_path, std::fs::Permissions::from_mode(0o600))?;
        std::fs::rename(&temp_path, path)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(ErrorDetail::new(
            ErrorCode::InternalError,
            format!("failed to write config {}: {error}", path.display()),
        ));
    }
    Ok(())
}

pub fn run_preflight(
    backend: &dyn ReminderBackend,
    config_path: &Path,
    checker: &dyn InterfaceChecker,
) -> PreflightReport {
    let mut steps = Vec::new();
    let mut config = match load_config(config_path) {
        Ok(config) => {
            steps.push(PreflightStep {
                name: "config",
                ok: true,
                detail: format!(
                    "loaded {} (list_name={:?}, min_lead_seconds={}, port={})",
                    config_path.display(),
                    config.list_name,
                    config.min_lead_seconds,
                    config.port
                ),
            });
            config
        }
        Err(error) => return fail(&mut steps, "config", error),
    };
    let interface = match checker.check(&config.advertise_subnet) {
        Ok(selection) => {
            steps.push(PreflightStep {
                name: "interface",
                ok: true,
                detail: format!(
                    "{} {} index {}",
                    selection.name, selection.address, selection.index
                ),
            });
            selection
        }
        Err(error) => return fail(&mut steps, "interface", error),
    };
    match authorize(backend) {
        Ok(status) => steps.push(PreflightStep {
            name: "authorization",
            ok: true,
            detail: status.as_str().to_string(),
        }),
        Err(error) => return fail(&mut steps, "authorization", error),
    }
    let resolved = match resolve_list(backend, &config) {
        Ok(resolved) => resolved,
        Err(error) => return fail(&mut steps, "list", error),
    };
    let cache_updated = if config.list_id.as_deref() == Some(resolved.id.as_str()) {
        false
    } else {
        let mut updated = config.clone();
        updated.list_id = Some(resolved.id.clone());
        if let Err(error) = write_config(config_path, &updated) {
            return fail(&mut steps, "list", error);
        }
        config = updated;
        true
    };
    steps.push(PreflightStep {
        name: "list",
        ok: true,
        detail: format!(
            "{:?} -> {} ({}, {})",
            config.list_name,
            resolved.id,
            resolved.source_title,
            if cache_updated {
                "list_id cached"
            } else {
                "list_id already cached"
            }
        ),
    });
    if let Err(error) = backend.probe_reminderkit() {
        return fail(&mut steps, "reminderkit probe", error.into());
    }
    steps.push(PreflightStep {
        name: "reminderkit probe",
        ok: true,
        detail: "selectors present".to_string(),
    });
    let reminders = match backend.list_incomplete(&resolved.id) {
        Ok(reminders) => reminders,
        Err(error) => return fail(&mut steps, "reminderkit read", error.into()),
    };
    let read_detail = match reminders.first() {
        Some(record) => match backend.get_urgent(&record.id) {
            Ok(urgent) => format!("urgent={urgent} for first active reminder"),
            Err(error) => return fail(&mut steps, "reminderkit read", error.into()),
        },
        None => "no reminders to read".to_string(),
    };
    steps.push(PreflightStep {
        name: "reminderkit read",
        ok: true,
        detail: read_detail,
    });
    PreflightReport {
        steps,
        outcome: Ok(PreflightReady {
            config,
            interface,
            list_id: resolved.id,
            list_id_cached: cache_updated,
        }),
    }
}

fn authorize(backend: &dyn ReminderBackend) -> Result<AuthStatus, ErrorDetail> {
    let status = backend.authorization_status();
    let status = if status == AuthStatus::FullAccess {
        status
    } else {
        backend.request_full_access().map_err(ErrorDetail::from)?
    };
    if status == AuthStatus::FullAccess {
        Ok(status)
    } else {
        Err(ErrorDetail::new(
            ErrorCode::Unauthorized,
            format!(
                "Reminders access is {}; full access is required",
                status.as_str()
            ),
        ))
    }
}

struct ResolvedList {
    id: String,
    source_title: String,
}

fn resolve_list(
    backend: &dyn ReminderBackend,
    config: &Config,
) -> Result<ResolvedList, ErrorDetail> {
    let calendars = backend
        .list_calendars()
        .map_err(ErrorDetail::from)?;
    if let Some(cached_id) = &config.list_id {
        if let Some(calendar) = calendars.iter().find(|calendar| &calendar.id == cached_id) {
            if calendar.title == config.list_name
                && backend.is_icloud_source(&calendar.source_title, calendar.source_type)
            {
                return Ok(ResolvedList {
                    id: calendar.id.clone(),
                    source_title: calendar.source_title.clone(),
                });
            }
        }
    }
    let matches: Vec<_> = calendars
        .iter()
        .filter(|calendar| calendar.title == config.list_name)
        .collect();
    if matches.is_empty() {
        return Err(ErrorDetail::new(
            ErrorCode::ListNotFound,
            format!("no list titled {:?}", config.list_name),
        ));
    }
    let icloud_matches: Vec<_> = matches
        .iter()
        .copied()
        .filter(|calendar| backend.is_icloud_source(&calendar.source_title, calendar.source_type))
        .collect();
    match icloud_matches.as_slice() {
        [calendar] => Ok(ResolvedList {
            id: calendar.id.clone(),
            source_title: calendar.source_title.clone(),
        }),
        [] => Err(ErrorDetail::new(
            ErrorCode::NotIcloud,
            format!("list {:?} is not an iCloud list", config.list_name),
        )),
        _ => Err(ErrorDetail::new(
            ErrorCode::ListNotFound,
            format!(
                "multiple iCloud lists are titled {:?}",
                config.list_name
            ),
        )),
    }
}

fn fail(steps: &mut Vec<PreflightStep>, name: &'static str, error: ErrorDetail) -> PreflightReport {
    steps.push(PreflightStep {
        name,
        ok: false,
        detail: error.to_string(),
    });
    PreflightReport {
        steps: std::mem::take(steps),
        outcome: Err(error),
    }
}
