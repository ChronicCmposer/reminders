use std::collections::HashMap;
use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use futures::StreamExt;
use http::header::{ACCEPT, CONTENT_TYPE, HOST};
use http::{HeaderName, HeaderValue, Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use jiff::Timestamp;
use libreminders::{Config, SERVER_INSTRUCTIONS};
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientConfig, ClientJsonRpcMessage,
    ServerJsonRpcMessage,
};
use rmcp::service::RunningService;
use rmcp::transport::streamable_http_client::{
    StreamableHttpClient, StreamableHttpClientTransportConfig, StreamableHttpError,
    StreamableHttpPostResponse,
};
use rmcp::transport::streamable_http_server::StreamableHttpServerConfig;
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use sse_stream::{Sse, SseStream};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_rustls::{TlsAcceptor, TlsConnector};
use tokio_util::sync::CancellationToken;

use reminders_service::{
    Clock, FakeBackend, LogSink, ReminderBackend, Service, http_service, server,
};
use reminders_service::mcp::{SERVER_NAME, SERVER_VERSION};

const NOW: &str = "2026-12-28T12:00:00Z";
const SESSION_HEADER: &str = "mcp-session-id";

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        let base = std::env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = base.join(format!("mcp-{name}-{}-{unique}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

struct TestClock {
    now: Mutex<Timestamp>,
}

impl TestClock {
    fn new(text: &str) -> Self {
        Self {
            now: Mutex::new(text.parse().unwrap()),
        }
    }
}

impl Clock for TestClock {
    fn now(&self) -> Timestamp {
        self.now.lock().unwrap().clone()
    }
}

#[derive(Default)]
struct RecordingLog {
    info: Mutex<Vec<String>>,
    errors: Mutex<Vec<String>>,
}

impl LogSink for RecordingLog {
    fn info(&self, message: &str) {
        self.info.lock().unwrap().push(message.to_string());
    }

    fn error(&self, message: &str) {
        self.errors.lock().unwrap().push(message.to_string());
    }
}

#[derive(Debug)]
struct TestClientError(String);

impl fmt::Display for TestClientError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for TestClientError {}

#[derive(Clone)]
struct LoopbackTlsClient {
    addr: SocketAddr,
    tls: TlsConnector,
    server_name: rustls::pki_types::ServerName<'static>,
    path: String,
    host: HeaderValue,
}

impl LoopbackTlsClient {
    fn new(
        addr: SocketAddr,
        tls: TlsConnector,
        server_name: rustls::pki_types::ServerName<'static>,
        uri: &str,
    ) -> Self {
        let parsed: http::Uri = uri.parse().unwrap();
        let path = parsed
            .path_and_query()
            .map(|value| value.as_str().to_string())
            .unwrap_or_else(|| "/".to_string());
        let host = parsed
            .authority()
            .map(|authority| HeaderValue::from_str(authority.as_str()).unwrap())
            .unwrap_or_else(|| HeaderValue::from_static("localhost"));
        Self {
            addr,
            tls,
            server_name,
            path,
            host,
        }
    }

    async fn send(&self, request: Request<Full<Bytes>>) -> Result<Response<Incoming>, StreamableHttpError<TestClientError>> {
        let stream = TcpStream::connect(self.addr)
            .await
            .map_err(|error| StreamableHttpError::Client(TestClientError(format!("connect: {error}"))))?;
        let tls = self
            .tls
            .connect(self.server_name.clone(), stream)
            .await
            .map_err(|error| StreamableHttpError::Client(TestClientError(format!("tls: {error}"))))?;
        let io = TokioIo::new(tls);
        let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
            .await
            .map_err(|error| StreamableHttpError::Client(TestClientError(format!("handshake: {error}"))))?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        sender
            .send_request(request)
            .await
            .map_err(|error| StreamableHttpError::Client(TestClientError(format!("request: {error}"))))
    }
}

async fn read_body_bytes(response: Response<Incoming>) -> Result<Bytes, TestClientError> {
    response
        .into_body()
        .collect()
        .await
        .map(|collected| collected.to_bytes())
        .map_err(|error| TestClientError(format!("body: {error}")))
}

impl StreamableHttpClient for LoopbackTlsClient {
    type Error = TestClientError;

    async fn post_message(
        &self,
        _uri: Arc<str>,
        message: ClientJsonRpcMessage,
        session_id: Option<Arc<str>>,
        _auth_header: Option<String>,
        custom_headers: HashMap<HeaderName, HeaderValue>,
    ) -> Result<StreamableHttpPostResponse, StreamableHttpError<Self::Error>> {
        let body = serde_json::to_vec(&message)
            .map_err(|error| StreamableHttpError::Client(TestClientError(format!("json: {error}"))))?;
        let mut builder = Request::builder()
            .method(Method::POST)
            .uri(self.path.as_str())
            .header(HOST, self.host.clone())
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json, text/event-stream");
        if let Some(session_id) = session_id.as_deref() {
            builder = builder.header(SESSION_HEADER, session_id);
        }
        for (name, value) in custom_headers {
            builder = builder.header(name, value);
        }
        let request = builder
            .body(Full::new(Bytes::from(body)))
            .map_err(|error| StreamableHttpError::Client(TestClientError(format!("request: {error}"))))?;
        let response = self.send(request).await?;
        let status = response.status();
        let session = response
            .headers()
            .get(SESSION_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        if matches!(status, StatusCode::ACCEPTED | StatusCode::NO_CONTENT) {
            return Ok(StreamableHttpPostResponse::Accepted);
        }
        if status == StatusCode::NOT_FOUND {
            return Err(StreamableHttpError::SessionExpired);
        }
        if !status.is_success() {
            let body = read_body_bytes(response)
                .await
                .map(|bytes| String::from_utf8_lossy(&bytes).to_string())
                .unwrap_or_else(|error| error.to_string());
            return Err(StreamableHttpError::UnexpectedServerResponse(
                format!("HTTP {status}: {body}").into(),
            ));
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        if content_type.starts_with("application/json") {
            let body = read_body_bytes(response).await.map_err(StreamableHttpError::Client)?;
            let message: ServerJsonRpcMessage = serde_json::from_slice(&body)
                .map_err(|error| StreamableHttpError::Client(TestClientError(format!("response json: {error}"))))?;
            return Ok(StreamableHttpPostResponse::Json(message, session));
        }
        if content_type.starts_with("text/event-stream") {
            let stream = SseStream::from_bytes_stream(response.into_body().into_data_stream()).boxed();
            return Ok(StreamableHttpPostResponse::Sse(stream, session));
        }
        Err(StreamableHttpError::UnexpectedServerResponse(
            format!("unexpected content type: {content_type}").into(),
        ))
    }

    async fn delete_session(
        &self,
        _uri: Arc<str>,
        session_id: Arc<str>,
        _auth_header: Option<String>,
        custom_headers: HashMap<HeaderName, HeaderValue>,
    ) -> Result<(), StreamableHttpError<Self::Error>> {
        let mut builder = Request::builder()
            .method(Method::DELETE)
            .uri(self.path.as_str())
            .header(HOST, self.host.clone())
            .header(SESSION_HEADER, session_id.as_ref());
        for (name, value) in custom_headers {
            builder = builder.header(name, value);
        }
        let request = builder
            .body(Full::new(Bytes::new()))
            .map_err(|error| StreamableHttpError::Client(TestClientError(format!("request: {error}"))))?;
        let response = self.send(request).await?;
        if response.status().is_success() || response.status() == StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(StreamableHttpError::UnexpectedServerResponse(
                format!("delete session HTTP {}", response.status()).into(),
            ))
        }
    }

    async fn get_stream(
        &self,
        _uri: Arc<str>,
        _session_id: Option<Arc<str>>,
        _last_event_id: Option<String>,
        _auth_header: Option<String>,
        _custom_headers: HashMap<HeaderName, HeaderValue>,
    ) -> Result<
        futures::stream::BoxStream<'static, Result<Sse, sse_stream::Error>>,
        StreamableHttpError<Self::Error>,
    > {
        Err(StreamableHttpError::ServerDoesNotSupportSse)
    }
}

struct Harness {
    client: RunningService<RoleClient, ClientConfig>,
    raw_client: LoopbackTlsClient,
    shutdown: CancellationToken,
    server_handle: JoinHandle<()>,
}

impl Harness {
    async fn close(mut self) {
        let _ = self.client.close().await;
        self.shutdown.cancel();
        self.server_handle.abort();
        let _ = self.server_handle.await;
    }
}

async fn start_server(
    fake: Arc<FakeBackend>,
    log: Arc<RecordingLog>,
) -> (Harness, Arc<str>) {
    let backend: Arc<dyn ReminderBackend> = fake;
    let config = Config {
        list_name: "Day".to_string(),
        list_id: Some("cal-1".to_string()),
        min_lead_seconds: 120,
        advertise_subnet: "10.211.55.0/24".to_string(),
        port: 0,
        log_level: "info".to_string(),
    };
    let service = Arc::new(Service::new(
        backend,
        config,
        "cal-1".to_string(),
        Arc::new(TestClock::new(NOW)),
        log,
    ));
    let temp = TempDir::new("pki");
    let paths = libreminders::generate_pki(&temp.path.join("pki"), "Test-Mac").unwrap();
    let acceptor: TlsAcceptor = libreminders::tls_acceptor(&paths).unwrap();
    let connector: TlsConnector = libreminders::tls_connector(&paths).unwrap();
    let server_name = libreminders::server_name_from_srv_target("Test-Mac.local").unwrap();
    let shutdown = CancellationToken::new();
    let mcp_config = StreamableHttpServerConfig::default()
        .disable_allowed_hosts()
        .with_sse_keep_alive(None)
        .with_cancellation_token(shutdown.clone());
    let mcp_service = http_service(service, mcp_config);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let serve_shutdown = shutdown.clone();
    let server_handle = tokio::spawn(async move {
        server::serve(listener, acceptor, mcp_service, serve_shutdown).await;
    });
    let uri = format!("https://{addr}/mcp");
    let http_client = LoopbackTlsClient::new(addr, connector, server_name, &uri);
    let transport = StreamableHttpClientTransport::with_client(
        http_client.clone(),
        StreamableHttpClientTransportConfig::with_uri(uri.clone()),
    );
    let client = ClientConfig::default().serve(transport).await.unwrap();
    (
        Harness {
            client,
            raw_client: http_client,
            shutdown,
            server_handle,
        },
        Arc::from(uri),
    )
}

async fn call_tool(
    harness: &Harness,
    name: &str,
    arguments: Option<Value>,
) -> CallToolResult {
    let mut params = CallToolRequestParams::new(name.to_string());
    if let Some(arguments) = arguments {
        params = params.with_arguments(arguments.as_object().unwrap().clone());
    }
    harness.client.call_tool(params).await.unwrap()
}

fn structured(result: &CallToolResult) -> Value {
    result
        .structured_content
        .clone()
        .expect("structured content present")
}

fn backend_with_calendar() -> Arc<FakeBackend> {
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    fake
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn tools_list_schema_snapshot() {
    let runtime = runtime();
    runtime.block_on(async {
        let fake = backend_with_calendar();
        let log = Arc::new(RecordingLog::default());
        let (harness, _uri) = start_server(fake, log).await;
        let tools = harness.client.list_all_tools().await.unwrap();
        let actual = format!("{}\n", serde_json::to_string_pretty(&tools).unwrap());
        let expected = include_str!("fixtures/tools_list.json");
        assert_eq!(actual, expected);
        harness.close().await;
    });
}

#[test]
fn initialize_returns_minimal_instructions_and_server_info() {
    let runtime = runtime();
    runtime.block_on(async {
        let fake = backend_with_calendar();
        let log = Arc::new(RecordingLog::default());
        let (harness, _uri) = start_server(fake, log).await;
        let info = harness.client.peer_info().expect("peer info after initialize");
        assert_eq!(info.instructions.as_deref(), Some(SERVER_INSTRUCTIONS));
        assert_eq!(info.server_info.as_ref().unwrap().name, SERVER_NAME);
        assert_eq!(info.server_info.as_ref().unwrap().version, SERVER_VERSION);
        harness.close().await;
    });
}

#[test]
fn happy_path_create_list_update_delete() {
    let runtime = runtime();
    runtime.block_on(async {
        let fake = backend_with_calendar();
        fake.add_reminder("cal-1", "Existing", Some("2026-12-29T09:00:00Z"), None, false);
        let log = Arc::new(RecordingLog::default());
        let (harness, _uri) = start_server(fake.clone(), log).await;

        let created = call_tool(
            &harness,
            "create_reminders",
            Some(json!({"items": [
                {"title": "Call bank", "due": "2026-12-28T12:30:00Z", "notes": "bring id", "ref": "r1"},
                {"title": "Buy milk", "due": "2026-12-28T12:05:00+00:00"}
            ]})),
        )
        .await;
        assert_ne!(created.is_error, Some(true));
        let created_json = structured(&created);
        let results = created_json["results"].as_array().unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["ok"], true);
        assert_eq!(results[0]["ref"], "r1");
        assert_eq!(results[1]["ok"], true);
        let first_id = results[0]["id"].as_str().unwrap().to_string();
        let second_id = results[1]["id"].as_str().unwrap().to_string();
        assert!(fake.reminders().iter().any(|reminder| reminder.id == first_id && reminder.urgent));

        let listed = call_tool(&harness, "list_reminders", None).await;
        assert_ne!(listed.is_error, Some(true));
        let listed_json = structured(&listed);
        assert_eq!(listed_json["canary"]["ok"], true);
        let titles: Vec<&str> = listed_json["reminders"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["title"].as_str())
            .collect();
        assert!(titles.contains(&"Existing"));
        assert!(titles.contains(&"Call bank"));
        assert!(titles.contains(&"Buy milk"));

        let updated = call_tool(
            &harness,
            "update_reminders",
            Some(json!({"patches": [
                {"id": first_id, "title": "Call bank at noon", "due": "2026-12-28T13:30:00+01:00"}
            ]})),
        )
        .await;
        assert_ne!(updated.is_error, Some(true));
        let updated_json = structured(&updated);
        assert_eq!(updated_json["results"][0]["ok"], true);
        assert_eq!(updated_json["results"][0]["id"], first_id);
        let after_update = call_tool(&harness, "list_reminders", None).await;
        let after_update_json = structured(&after_update);
        let updated_reminder = after_update_json["reminders"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == first_id.as_str())
            .unwrap();
        assert_eq!(updated_reminder["title"], "Call bank at noon");
        assert_eq!(updated_reminder["due"], "2026-12-28T13:30:00+01:00");

        let deleted = call_tool(
            &harness,
            "delete_reminders",
            Some(json!({"ids": [first_id, second_id]})),
        )
        .await;
        assert_ne!(deleted.is_error, Some(true));
        let deleted_json = structured(&deleted);
        assert_eq!(deleted_json["results"][0]["ok"], true);
        assert_eq!(deleted_json["results"][1]["ok"], true);
        let after_delete = call_tool(&harness, "list_reminders", None).await;
        let after_delete_json = structured(&after_delete);
        let remaining: Vec<&str> = after_delete_json["reminders"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        assert!(!remaining.contains(&first_id.as_str()));
        assert!(!remaining.contains(&second_id.as_str()));

        harness.close().await;
    });
}

#[test]
fn per_item_validation_errors_are_structured() {
    let runtime = runtime();
    runtime.block_on(async {
        let fake = backend_with_calendar();
        let log = Arc::new(RecordingLog::default());
        let (harness, _uri) = start_server(fake, log).await;
        let created = call_tool(
            &harness,
            "create_reminders",
            Some(json!({"items": [
                {"title": "Good", "due": "2026-12-28T12:30:00Z"},
                {"title": "No offset", "due": "2026-12-28T12:30:00"},
                {"title": "Too soon", "due": "2026-12-28T12:01:00Z"},
                {"title": "   ", "due": "2026-12-28T12:30:00Z"}
            ]})),
        )
        .await;
        assert_ne!(created.is_error, Some(true));
        let values = structured(&created);
        let results = values["results"].as_array().unwrap();
        assert_eq!(results[0]["ok"], true);
        assert_eq!(results[1]["ok"], false);
        assert_eq!(results[1]["error"], "invalid_due");
        assert_eq!(results[2]["ok"], false);
        assert_eq!(results[2]["error"], "due_too_soon");
        assert_eq!(results[3]["ok"], false);
        assert_eq!(results[3]["error"], "invalid_argument");
        harness.close().await;
    });
}

#[test]
fn rollback_paths_report_urgent_unconfirmed_and_restore_state() {
    let runtime = runtime();
    runtime.block_on(async {
        let fake = backend_with_calendar();
        let existing = fake.add_reminder(
            "cal-1",
            "Keep me",
            Some("2026-12-29T09:00:00Z"),
            Some("notes"),
            false,
        );
        let log = Arc::new(RecordingLog::default());
        let (harness, _uri) = start_server(fake.clone(), log).await;

        fake.set_readback_false(true);
        let created = call_tool(
            &harness,
            "create_reminders",
            Some(json!({"items": [
                {"title": "Will roll back", "due": "2026-12-28T12:30:00Z"}
            ]})),
        )
        .await;
        let created_json = structured(&created);
        assert_eq!(created_json["results"][0]["ok"], false);
        assert_eq!(created_json["results"][0]["error"], "urgent_unconfirmed");
        assert!(
            created_json["results"][0]["message"]
                .as_str()
                .unwrap()
                .contains("was deleted")
        );
        assert!(!fake.reminders().iter().any(|reminder| reminder.title == "Will roll back"));

        let updated = call_tool(
            &harness,
            "update_reminders",
            Some(json!({"patches": [
                {"id": existing, "title": "Changed"}
            ]})),
        )
        .await;
        let updated_json = structured(&updated);
        assert_eq!(updated_json["results"][0]["ok"], false);
        assert_eq!(updated_json["results"][0]["error"], "urgent_unconfirmed");
        assert!(
            updated_json["results"][0]["message"]
                .as_str()
                .unwrap()
                .contains("previous values restored")
        );
        let kept = fake
            .reminders()
            .into_iter()
            .find(|reminder| reminder.id == existing)
            .unwrap();
        assert_eq!(kept.title, "Keep me");
        assert_eq!(kept.notes.as_deref(), Some("notes"));
        harness.close().await;
    });
}

#[test]
fn list_reminders_tool_error_is_structured_error_result() {
    let runtime = runtime();
    runtime.block_on(async {
        let fake = backend_with_calendar();
        let log = Arc::new(RecordingLog::default());
        let (harness, _uri) = start_server(fake.clone(), log).await;
        fake.set_fail_list(true);
        let listed = call_tool(&harness, "list_reminders", None).await;
        assert_eq!(listed.is_error, Some(true));
        let values = structured(&listed);
        assert_eq!(values["code"], "internal_error");
        assert!(values["message"].as_str().unwrap().contains("simulated list failure"));
        harness.close().await;
    });
}

#[test]
fn unknown_route_returns_not_found() {
    let runtime = runtime();
    runtime.block_on(async {
        let fake = backend_with_calendar();
        let log = Arc::new(RecordingLog::default());
        let (harness, _uri) = start_server(fake, log).await;
        let request = Request::builder()
            .method(Method::POST)
            .uri("/other")
            .header(HOST, harness.raw_client.host.clone())
            .header(CONTENT_TYPE, "application/json")
            .body(Full::new(Bytes::from_static(b"{}")))
            .unwrap();
        let response = harness.raw_client.send(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        harness.close().await;
    });
}
