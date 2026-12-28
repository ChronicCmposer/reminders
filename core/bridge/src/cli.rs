use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use libreminders::{ErrorCode, ErrorDetail, PkiPaths, paths};
use rmcp::transport::streamable_http_server::StreamableHttpServerConfig;
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use crate::backend::{FfiBackend, ReminderBackend};
use crate::bonjour::{BonjourRegistration, SERVICE_NAME, SERVICE_TYPE};
use crate::clock::SystemClock;
use crate::interface::{
    INTERFACE_RECHECK_SECONDS, InterfaceAction, SystemInterfaceChecker, interface_transition,
};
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
        ErrorDetail::new(
            ErrorCode::ConfigInvalid,
            "HOME environment variable is not set",
        )
    })?;
    Ok(PathBuf::from(home)
        .join(paths::APP_SUPPORT_DIR)
        .join(paths::CONFIG_FILE_NAME))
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
            let checker = SystemInterfaceChecker;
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
    let checker = SystemInterfaceChecker;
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
        &checker,
        ready.interface,
        ready.config.port,
        ready.config.advertise_subnet.clone(),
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

struct BoundEndpoint {
    listener: TcpListener,
    selection: InterfaceSelection,
    port: u16,
    _bonjour: BonjourRegistration,
}

async fn serve_forever(
    service: Arc<Service>,
    acceptor: tokio_rustls::TlsAcceptor,
    checker: &dyn InterfaceChecker,
    selection: InterfaceSelection,
    configured_port: u16,
    advertise_subnet: String,
    log: Arc<dyn LogSink>,
) -> i32 {
    let shutdown = CancellationToken::new();
    let (listener, local_address) = match server::bind(selection.address, configured_port).await {
        Ok(value) => value,
        Err(error) => {
            log.error(&format!(
                "failed to bind {}:{configured_port}: {error}",
                selection.address
            ));
            eprintln!(
                "error: failed to bind {}:{configured_port}: {error}",
                selection.address
            );
            return 1;
        }
    };
    let mcp_config = StreamableHttpServerConfig::default()
        .disable_allowed_hosts()
        .with_cancellation_token(shutdown.clone());
    let mcp_service = mcp::http_service(service.clone(), mcp_config);
    let bonjour = match BonjourRegistration::register(
        &selection,
        local_address.port(),
        Some(log.clone()),
    ) {
        Ok(registration) => registration,
        Err(error) => {
            log.error(&format!("bonjour registration failed: {error}"));
            eprintln!("error: bonjour registration failed: {error}");
            return 1;
        }
    };
    log_selected(log.as_ref(), &selection, local_address);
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
    let mut current = Some(BoundEndpoint {
        listener,
        selection,
        port: local_address.port(),
        _bonjour: bonjour,
    });
    let mut last_interface_error: Option<ErrorDetail> = None;
    let period = Duration::from_secs(INTERFACE_RECHECK_SECONDS);
    let mut monitor = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    loop {
        enum Step {
            Shutdown,
            Accepted(std::io::Result<(TcpStream, SocketAddr)>),
            Monitor,
        }
        let step = {
            let accept_future = async {
                match current.as_ref() {
                    Some(endpoint) => endpoint.listener.accept().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = shutdown.cancelled() => Step::Shutdown,
                accepted = accept_future => Step::Accepted(accepted),
                _ = monitor.tick() => Step::Monitor,
            }
        };
        match step {
            Step::Shutdown => break,
            Step::Accepted(Ok((stream, peer))) => {
                let acceptor = acceptor.clone();
                let mcp_service = mcp_service.clone();
                tokio::spawn(async move {
                    server::serve_connection(stream, peer, acceptor, mcp_service).await;
                });
            }
            Step::Accepted(Err(error)) => {
                tracing::warn!(%error, "tcp accept failed");
            }
            Step::Monitor => {
                let checked = checker.check(&advertise_subnet);
                let action = interface_transition(
                    current.as_ref().map(|endpoint| &endpoint.selection),
                    &checked,
                );
                match &checked {
                    Ok(_) => last_interface_error = None,
                    Err(error) => {
                        if current.is_some() || last_interface_error.as_ref() != Some(error) {
                            log.error(&format!("interface recheck failed: {error}"));
                        }
                        last_interface_error = Some(error.clone());
                    }
                }
                match action {
                    InterfaceAction::Keep => {}
                    InterfaceAction::Drop => {
                        if let Some(endpoint) = current.take() {
                            log.info(&format!(
                                "interface {} {} index {} unavailable; dropped listener and bonjour registration",
                                endpoint.selection.name,
                                endpoint.selection.address,
                                endpoint.selection.index
                            ));
                        }
                    }
                    InterfaceAction::Rebind(new_selection) => {
                        let port = current
                            .as_ref()
                            .map_or(local_address.port(), |endpoint| endpoint.port);
                        if let Some(endpoint) = current.take() {
                            log.info(&format!(
                                "interface changed from {} {} index {} to {} {} index {}",
                                endpoint.selection.name,
                                endpoint.selection.address,
                                endpoint.selection.index,
                                new_selection.name,
                                new_selection.address,
                                new_selection.index
                            ));
                        }
                        match server::bind(new_selection.address, port).await {
                            Ok((listener, local)) => {
                                match BonjourRegistration::register(
                                    &new_selection,
                                    local.port(),
                                    Some(log.clone()),
                                ) {
                                    Ok(bonjour) => {
                                        log_selected(log.as_ref(), &new_selection, local);
                                        current = Some(BoundEndpoint {
                                            listener,
                                            selection: new_selection,
                                            port: local.port(),
                                            _bonjour: bonjour,
                                        });
                                    }
                                    Err(error) => {
                                        log.error(&format!("bonjour registration failed: {error}"));
                                    }
                                }
                            }
                            Err(error) => {
                                log.error(&format!(
                                    "failed to bind {}:{port}: {error}",
                                    new_selection.address
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    drop(current);
    shutdown.cancel();
    0
}

fn log_selected(log: &dyn LogSink, selection: &InterfaceSelection, local_address: SocketAddr) {
    log.info(&format!(
        "interface selected name={} address={} index={}",
        selection.name, selection.address, selection.index
    ));
    log.info(&format!(
        "server listening on {local_address} path=/mcp server={} version={}",
        mcp::SERVER_NAME,
        mcp::SERVER_VERSION
    ));
    log.info(&format!(
        "bonjour advertising {SERVICE_TYPE} {SERVICE_NAME:?} on interface index {} port {}",
        selection.index,
        local_address.port()
    ));
}
