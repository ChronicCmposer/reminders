use std::error::Error as StdError;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use libreminders::{client_config_from_paths, ErrorCode, ErrorDetail};
use rmcp::model::{CallToolRequestParams, CallToolResult, ClientConfig, JsonObject};
use rmcp::service::{ClientInitializeError, RunningService, ServiceError};
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransportConfig, StreamableHttpError,
};
use rmcp::transport::{DynamicTransportError, StreamableHttpClientTransport};
use rmcp::{RoleClient, ServiceExt};
use tokio::sync::Mutex;

use crate::config::BridgeSettings;
use crate::resolver::{BridgeEndpoint, MdnsResolver, SharedResolver};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailureKind {
    Unreachable,
    Timeout,
    Unauthorized,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BridgeFailure {
    kind: FailureKind,
    message: String,
    retryable: bool,
}

impl BridgeFailure {
    fn unreachable(message: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Unreachable,
            message: message.into(),
            retryable: true,
        }
    }

    fn unresolved(message: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Unreachable,
            message: message.into(),
            retryable: false,
        }
    }

    fn timeout(message: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Timeout,
            message: message.into(),
            retryable: true,
        }
    }

    fn unauthorized(message: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Unauthorized,
            message: message.into(),
            retryable: false,
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Internal,
            message: message.into(),
            retryable: false,
        }
    }

    fn code(&self, default_internal: ErrorCode) -> ErrorCode {
        match self.kind {
            FailureKind::Unreachable => ErrorCode::BridgeUnreachable,
            FailureKind::Timeout => ErrorCode::BridgeTimeout,
            FailureKind::Unauthorized => ErrorCode::Unauthorized,
            FailureKind::Internal => default_internal,
        }
    }
}

struct Session {
    running: RunningService<RoleClient, ClientConfig>,
}

pub struct BridgeClient {
    settings: BridgeSettings,
    resolver: SharedResolver,
    session: Mutex<Option<Arc<Session>>>,
}

impl BridgeClient {
    pub fn new(settings: BridgeSettings, resolver: SharedResolver) -> Self {
        Self {
            settings,
            resolver,
            session: Mutex::new(None),
        }
    }

    pub fn from_env() -> Self {
        Self::new(
            BridgeSettings::from_env(),
            Arc::new(MdnsResolver) as SharedResolver,
        )
    }

    pub async fn forward(&self, tool: &str, arguments: JsonObject) -> CallToolResult {
        let mut retried = false;
        loop {
            let session = match self.session().await {
                Ok(session) => session,
                Err(failure) => {
                    if failure.retryable && !retried {
                        retried = true;
                        continue;
                    }
                    return failure_tool_result(&failure);
                }
            };
            let params = CallToolRequestParams::new(tool.to_string()).with_arguments(arguments.clone());
            let call = session.running.call_tool(params);
            match tokio::time::timeout(self.settings.request_timeout, call).await {
                Ok(Ok(result)) => return result,
                Ok(Err(error)) => {
                    let failure = classify_service_error(&error);
                    self.invalidate(&session).await;
                    if failure.retryable && !retried {
                        retried = true;
                        continue;
                    }
                    return failure_tool_result(&failure);
                }
                Err(_) => {
                    let failure = BridgeFailure::timeout(format!(
                        "reminders bridge timed out after {:?}",
                        self.settings.request_timeout
                    ));
                    self.invalidate(&session).await;
                    return failure_tool_result(&failure);
                }
            }
        }
    }

    async fn session(&self) -> Result<Arc<Session>, BridgeFailure> {
        let mut guard = self.session.lock().await;
        if let Some(current) = guard.as_ref() {
            if !current.running.is_closed() {
                return Ok(current.clone());
            }
            *guard = None;
        }
        let endpoint = self.resolve_endpoint().await?;
        let session = Arc::new(self.connect(endpoint).await?);
        *guard = Some(session.clone());
        Ok(session)
    }

    async fn resolve_endpoint(&self) -> Result<BridgeEndpoint, BridgeFailure> {
        match tokio::time::timeout(self.settings.resolve_timeout, self.resolver.resolve()).await {
            Ok(Ok(endpoint)) => Ok(endpoint),
            Ok(Err(error)) => Err(BridgeFailure::unresolved(format!(
                "reminders bridge discovery failed: {}",
                error.message
            ))),
            Err(_) => Err(BridgeFailure::unresolved(format!(
                "reminders bridge not found on the local network within {:?}",
                self.settings.resolve_timeout
            ))),
        }
    }

    async fn connect(&self, endpoint: BridgeEndpoint) -> Result<Session, BridgeFailure> {
        let tls = client_config_from_paths(
            &self.settings.pki.ca_cert,
            &self.settings.pki.client_cert,
            &self.settings.pki.client_key,
        )
        .map_err(|error| {
            BridgeFailure::unauthorized(format!("reminders bridge TLS configuration failed: {error}"))
        })?;
        let address = SocketAddr::new(IpAddr::V4(endpoint.address), endpoint.port);
        let uri = format!("https://{}:{}/mcp", endpoint.hostname, endpoint.port);
        let http_client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .resolve(&endpoint.hostname, address)
            .connect_timeout(self.settings.connect_timeout)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .pool_max_idle_per_host(0)
            .build()
            .map_err(|error| {
                BridgeFailure::internal(format!("reminders bridge HTTP client failed: {error}"))
            })?;
        let transport = StreamableHttpClientTransport::with_client(
            http_client,
            StreamableHttpClientTransportConfig::with_uri(uri).reinit_on_expired_session(false),
        );
        let running = tokio::time::timeout(
            self.settings.connect_timeout,
            ClientConfig::default().serve(transport),
        )
        .await
        .map_err(|_| {
            BridgeFailure::timeout(format!(
                "reminders bridge connect timed out after {:?}",
                self.settings.connect_timeout
            ))
        })?
        .map_err(|error| classify_initialize_error(&error))?;
        Ok(Session { running })
    }

    async fn invalidate(&self, session: &Arc<Session>) {
        let mut guard = self.session.lock().await;
        if guard
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, session))
        {
            *guard = None;
        }
    }
}

fn failure_tool_result(failure: &BridgeFailure) -> CallToolResult {
    let detail = ErrorDetail::new(failure.code(ErrorCode::InternalError), failure.message.clone());
    match serde_json::to_value(&detail) {
        Ok(value) => CallToolResult::structured_error(value),
        Err(_) => CallToolResult::structured_error(serde_json::json!({
            "code": detail.code.as_str(),
            "message": detail.message,
        })),
    }
}

fn classify_initialize_error(error: &ClientInitializeError) -> BridgeFailure {
    match error {
        ClientInitializeError::TransportError { error, .. } => classify_dynamic_transport(error),
        ClientInitializeError::ConnectionClosed(message) => {
            BridgeFailure::unreachable(format!("reminders bridge connection closed: {message}"))
        }
        ClientInitializeError::LegacyFallbackFailed { fallback, .. } => {
            classify_initialize_error(fallback)
        }
        _ => BridgeFailure::internal(format!("reminders bridge initialize failed: {error}")),
    }
}

fn classify_service_error(error: &ServiceError) -> BridgeFailure {
    match error {
        ServiceError::TransportSend(dynamic) => classify_dynamic_transport(dynamic),
        ServiceError::TransportClosed => {
            BridgeFailure::unreachable("reminders bridge transport closed".to_string())
        }
        ServiceError::Timeout { .. } => {
            BridgeFailure::timeout(format!("reminders bridge timed out: {error}"))
        }
        ServiceError::Cancelled { .. } => {
            BridgeFailure::unreachable(format!("reminders bridge request cancelled: {error}"))
        }
        _ => BridgeFailure::internal(format!("reminders bridge protocol error: {error}")),
    }
}

fn classify_dynamic_transport(error: &DynamicTransportError) -> BridgeFailure {
    if let Some(http) = error
        .error
        .downcast_ref::<StreamableHttpError<reqwest::Error>>()
    {
        match http {
            StreamableHttpError::AuthRequired(_) | StreamableHttpError::InsufficientScope(_) => {
                return BridgeFailure::unauthorized(format!("reminders bridge authorization failed: {http}"));
            }
            StreamableHttpError::SessionExpired => {
                return BridgeFailure::unreachable("reminders bridge session expired".to_string());
            }
            StreamableHttpError::Client(reqwest_error) if reqwest_error.is_timeout() => {
                return BridgeFailure::timeout(format!("reminders bridge timed out: {http}"));
            }
            StreamableHttpError::Client(reqwest_error) => {
                if has_rustls_error(reqwest_error) {
                    return BridgeFailure::unauthorized(format!(
                        "reminders bridge TLS failed: {http}"
                    ));
                }
            }
            StreamableHttpError::ControlRequestTimeout
            | StreamableHttpError::SessionRecoveryTimeout => {
                return BridgeFailure::timeout(format!("reminders bridge timed out: {http}"));
            }
            _ => {}
        }
    }
    if has_rustls_error(error.error.as_ref()) {
        return BridgeFailure::unauthorized(format!("reminders bridge TLS failed: {error}"));
    }
    if has_timeout(error.error.as_ref()) {
        return BridgeFailure::timeout(format!("reminders bridge timed out: {error}"));
    }
    BridgeFailure::unreachable(format!("reminders bridge transport failed: {error}"))
}

fn has_rustls_error(error: &(dyn StdError + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(item) = current {
        if item.downcast_ref::<rustls::Error>().is_some() {
            return true;
        }
        if let Some(io_error) = item.downcast_ref::<std::io::Error>() {
            if let Some(inner) = io_error.get_ref() {
                if has_rustls_error(inner) {
                    return true;
                }
            }
        }
        current = item.source();
    }
    false
}

fn has_timeout(error: &(dyn StdError + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(item) = current {
        if let Some(reqwest_error) = item.downcast_ref::<reqwest::Error>() {
            if reqwest_error.is_timeout() {
                return true;
            }
        }
        if let Some(io_error) = item.downcast_ref::<std::io::Error>() {
            if io_error.kind() == std::io::ErrorKind::TimedOut {
                return true;
            }
        }
        if item.downcast_ref::<tokio::time::error::Elapsed>().is_some() {
            return true;
        }
        current = item.source();
    }
    false
}

