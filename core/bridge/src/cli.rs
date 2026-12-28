use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use libreminders::{ErrorCode, ErrorDetail, PkiPaths, paths};
use rmcp::transport::streamable_http_server::StreamableHttpServerConfig;
use tokio_util::sync::CancellationToken;

use crate::backend::{FfiBackend, ReminderBackend};
use crate::clock::SystemClock;
use crate::log::LogSink;
use crate::logging;
use crate::mcp;
use crate::preflight::{
    InterfaceChecker, InterfaceSelection, PreflightReport, load_config, run_preflight,
};
use crate::server;
use crate::service::Service;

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
        CliMode::Serve => run_serve(),
    }
}

fn run_serve() -> i32 {
    let config_path = match default_config_path() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    let config = match load_config(&config_path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    let directory = match config_path.parent() {
        Some(parent) => parent.to_path_buf(),
        None => {
            eprintln!("error: config path has no parent directory");
            return 1;
        }
    };
    let logging_guard = match logging::init_file_logging(&directory, &config.log_level) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    let log = logging_guard.sink();
    let backend: Arc<dyn ReminderBackend> = Arc::new(FfiBackend::new());
    let checker = PendingInterfaceChecker;
    let report = run_preflight(backend.as_ref(), &config_path, &checker);
    log_preflight(log.as_ref(), &report);
    let ready = match &report.outcome {
        Ok(ready) => ready.clone(),
        Err(error) => {
            log.error(&format!("preflight failed: {error}"));
            eprintln!("error: {error}");
            return 1;
        }
    };
    let service = Arc::new(Service::new(
        backend,
        ready.config.clone(),
        ready.list_id.clone(),
        Arc::new(SystemClock),
        log.clone(),
    ));
    let pki = PkiPaths::new(directory.join(paths::PKI_DIR_NAME));
    let acceptor = match libreminders::tls_acceptor(&pki) {
        Ok(acceptor) => acceptor,
        Err(error) => {
            log.error(&format!("tls setup failed: {error}"));
            eprintln!("error: {error}");
            return 1;
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            log.error(&format!("runtime setup failed: {error}"));
            eprintln!("error: {error}");
            return 1;
        }
    };
    let exit = runtime.block_on(serve_forever(
        service,
        acceptor,
        ready.interface.address,
        ready.config.port,
        log,
    ));
    drop(logging_guard);
    exit
}

fn log_preflight(log: &dyn LogSink, report: &PreflightReport) {
    for step in &report.steps {
        let status = if step.ok { "ok" } else { "FAIL" };
        log.info(&format!("preflight {status} {}: {}", step.name, step.detail));
    }
    match &report.outcome {
        Ok(_) => log.info("preflight ok"),
        Err(error) => log.info(&format!("preflight failed: {error}")),
    }
}

async fn serve_forever(
    service: Arc<Service>,
    acceptor: tokio_rustls::TlsAcceptor,
    address: std::net::Ipv4Addr,
    port: u16,
    log: Arc<dyn LogSink>,
) -> i32 {
    let shutdown = CancellationToken::new();
    let mcp_config = StreamableHttpServerConfig::default()
        .disable_allowed_hosts()
        .with_cancellation_token(shutdown.clone());
    let mcp_service = mcp::http_service(service.clone(), mcp_config);
    let (listener, local_address) = match server::bind(address, port).await {
        Ok(value) => value,
        Err(error) => {
            log.error(&format!("failed to bind {address}:{port}: {error}"));
            eprintln!("error: failed to bind {address}:{port}: {error}");
            return 1;
        }
    };
    log.info(&format!(
        "server listening on {local_address} path=/mcp server={} version={}",
        mcp::SERVER_NAME,
        mcp::SERVER_VERSION
    ));
    let tick_service = service.clone();
    let tick_shutdown = shutdown.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = tick_shutdown.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(3600)) => {
                    let _ = tick_service.tick_canary();
                }
            }
        }
    });
    server::serve(listener, acceptor, mcp_service, shutdown).await;
    0
}
