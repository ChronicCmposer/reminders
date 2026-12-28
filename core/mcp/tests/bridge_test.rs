use std::collections::{HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use libreminders::{Config, PkiPaths};
use mdns_sd::ScopedIp;
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::RunningService;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{RoleClient, ServiceExt};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use reminders_mcp_lib::{
    BridgeClient, BridgeEndpoint, BridgeResolver, BridgeSettings, RemindersMcpServer, ResolveError,
    SharedResolver,
};
use reminders_mcp_lib::resolver::select_ipv4;
use reminders_service::{
    BridgeServer, FakeBackend, LogSink, ReminderBackend, Service, SystemClock, server,
};

const HOSTNAME: &str = "Test-Mac.local";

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
        let path = base.join(format!("mcp-bridge-{name}-{}-{unique}", std::process::id()));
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

struct SilentLog;

impl LogSink for SilentLog {
    fn info(&self, _message: &str) {}

    fn error(&self, _message: &str) {}
}

#[derive(Clone)]
enum ResolverStep {
    Endpoint(SocketAddr),
    Error(String),
    Sleep(Duration),
}

struct FakeResolver {
    calls: AtomicUsize,
    script: Mutex<VecDeque<ResolverStep>>,
}

impl FakeResolver {
    fn new(steps: Vec<ResolverStep>) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            script: Mutex::new(steps.into()),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl BridgeResolver for FakeResolver {
    async fn resolve(&self) -> Result<BridgeEndpoint, ResolveError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let step = {
            let mut script = self.script.lock().unwrap();
            match script.pop_front() {
                Some(step) => step,
                None => ResolverStep::Error("resolver script exhausted".to_string()),
            }
        };
        match step {
            ResolverStep::Endpoint(address) => Ok(BridgeEndpoint {
                hostname: HOSTNAME.to_string(),
                address: Ipv4Addr::LOCALHOST,
                port: address.port(),
            }),
            ResolverStep::Error(message) => Err(ResolveError::new(message)),
            ResolverStep::Sleep(duration) => {
                tokio::time::sleep(duration).await;
                Err(ResolveError::new("sleep completed"))
            }
        }
    }
}

fn temp_pki() -> (TempDir, PkiPaths) {
    let temp = TempDir::new("pki");
    let pki = libreminders::generate_pki(&temp.path.join("pki"), "Test-Mac").unwrap();
    (temp, pki)
}

fn client_settings(pki: PkiPaths) -> BridgeSettings {
    let mut settings = BridgeSettings::with_pki(pki);
    settings.resolve_timeout = Duration::from_secs(1);
    settings.connect_timeout = Duration::from_secs(1);
    settings.request_timeout = Duration::from_secs(2);
    settings
}

fn shared_resolver(resolver: Arc<FakeResolver>) -> SharedResolver {
    resolver
}

struct LocalClient {
    client: RunningService<RoleClient, ()>,
    task: JoinHandle<Result<(), String>>,
}

impl LocalClient {
    async fn close(mut self) {
        let _ = self.client.close().await;
        let _ = self.task.await;
    }
}

async fn start_local_server(client: Arc<BridgeClient>) -> LocalClient {
    let (server_io, client_io) = tokio::io::duplex(16384);
    let server = RemindersMcpServer::new(client);
    let task = tokio::spawn(async move {
        let running = server
            .serve(server_io)
            .await
            .map_err(|error| error.to_string())?;
        running
            .waiting()
            .await
            .map_err(|error| error.to_string())?;
        Ok::<(), String>(())
    });
    let client = ().serve(client_io).await.unwrap();
    LocalClient { client, task }
}

async fn call_tool(client: &LocalClient, name: &str, arguments: Value) -> CallToolResult {
    let params = CallToolRequestParams::new(name.to_string())
        .with_arguments(arguments.as_object().unwrap().clone());
    client.client.call_tool(params).await.unwrap()
}

fn structured(result: &CallToolResult) -> Value {
    result
        .structured_content
        .clone()
        .expect("structured content present")
}

struct TestServer {
    addr: SocketAddr,
    manager: Arc<LocalSessionManager>,
    shutdown: CancellationToken,
    handle: JoinHandle<()>,
}

impl TestServer {
    async fn close(self) {
        self.shutdown.cancel();
        self.handle.abort();
        let _ = self.handle.await;
    }
}

async fn start_test_server(pki: &PkiPaths, fake: Arc<FakeBackend>) -> TestServer {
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
        Arc::new(SystemClock),
        Arc::new(SilentLog),
    ));
    let manager = Arc::new(LocalSessionManager::default());
    let shutdown = CancellationToken::new();
    let mcp_config = StreamableHttpServerConfig::default()
        .disable_allowed_hosts()
        .with_sse_keep_alive(None)
        .with_cancellation_token(shutdown.clone());
    let http_service = StreamableHttpService::new(
        {
            let service = service.clone();
            move || Ok(BridgeServer::new(service.clone()))
        },
        manager.clone(),
        mcp_config,
    );
    let acceptor = libreminders::tls_acceptor(pki).unwrap();
    let (listener, addr) = server::bind(Ipv4Addr::LOCALHOST, 0).await.unwrap();
    let serve_shutdown = shutdown.clone();
    let handle = tokio::spawn(async move {
        server::serve(listener, acceptor, http_service, serve_shutdown).await;
    });
    TestServer {
        addr,
        manager,
        shutdown,
        handle,
    }
}

fn backend_with_calendar() -> Arc<FakeBackend> {
    let fake = Arc::new(FakeBackend::new());
    fake.add_calendar("cal-1", "Day", "iCloud", 2);
    fake.add_reminder("cal-1", "Seeded", Some("2099-01-01T00:00:00Z"), None, false);
    fake
}

async fn start_hanging_tls_listener() -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut held: Vec<TcpStream> = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            held.push(stream);
        }
    });
    (addr, task)
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn initialize_and_tools_list_offline_do_not_touch_the_network() {
    let runtime = runtime();
    runtime.block_on(async {
        let (_temp, pki) = temp_pki();
        let resolver = Arc::new(FakeResolver::new(vec![ResolverStep::Error(
            "resolver must not be called".to_string(),
        )]));
        let settings = client_settings(pki);
        let client = Arc::new(BridgeClient::new(settings, shared_resolver(resolver.clone())));
        let local = start_local_server(client).await;
        let info = local.client.peer_info().expect("server info");
        assert_eq!(info.instructions.as_deref(), Some(libreminders::SERVER_INSTRUCTIONS));
        let tools = local.client.list_all_tools().await.unwrap();
        let mut names: Vec<String> = tools
            .iter()
            .map(|tool| tool.name.to_string())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "create_reminders".to_string(),
                "delete_reminders".to_string(),
                "list_reminders".to_string(),
                "update_reminders".to_string(),
            ]
        );
        assert_eq!(resolver.calls(), 0);
        local.close().await;
    });
}

#[test]
fn tool_calls_forward_to_server_and_reuse_session() {
    let runtime = runtime();
    runtime.block_on(async {
        let (_temp, pki) = temp_pki();
        let fake = backend_with_calendar();
        let test_server = start_test_server(&pki, fake.clone()).await;
        let resolver = Arc::new(FakeResolver::new(vec![ResolverStep::Endpoint(test_server.addr)]));
        let settings = client_settings(pki);
        let client = Arc::new(BridgeClient::new(settings, shared_resolver(resolver.clone())));
        let local = start_local_server(client).await;

        let listed = call_tool(&local, "list_reminders", json!({})).await;
        assert_ne!(listed.is_error, Some(true));
        let values = structured(&listed);
        assert_eq!(values["reminders"][0]["title"], "Seeded");
        assert_eq!(resolver.calls(), 1);
        assert_eq!(test_server.manager.sessions.read().await.len(), 1);

        let created = call_tool(
            &local,
            "create_reminders",
            json!({"items": [{"title": "Forwarded", "due": "2099-01-01T00:00:00Z"}]}),
        )
        .await;
        assert_ne!(created.is_error, Some(true));
        let created_values = structured(&created);
        assert_eq!(created_values["results"][0]["ok"], true);
        assert!(fake.reminders().iter().any(|reminder| reminder.title == "Forwarded"));
        assert_eq!(resolver.calls(), 1);
        assert_eq!(test_server.manager.sessions.read().await.len(), 1);

        local.close().await;
        test_server.close().await;
    });
}

#[test]
fn resolver_failure_returns_bridge_unreachable_without_retry() {
    let runtime = runtime();
    runtime.block_on(async {
        let (_temp, pki) = temp_pki();
        let resolver = Arc::new(FakeResolver::new(vec![ResolverStep::Error(
            "service not found".to_string(),
        )]));
        let settings = client_settings(pki);
        let client = Arc::new(BridgeClient::new(settings, shared_resolver(resolver.clone())));
        let local = start_local_server(client).await;

        let listed = call_tool(&local, "list_reminders", json!({})).await;
        assert_eq!(listed.is_error, Some(true));
        let values = structured(&listed);
        assert_eq!(values["code"], "bridge_unreachable");
        assert_eq!(resolver.calls(), 1);

        local.close().await;
    });
}

#[test]
fn resolver_timeout_returns_bridge_unreachable() {
    let runtime = runtime();
    runtime.block_on(async {
        let (_temp, pki) = temp_pki();
        let resolver = Arc::new(FakeResolver::new(vec![ResolverStep::Sleep(
            Duration::from_secs(5),
        )]));
        let mut settings = client_settings(pki);
        settings.resolve_timeout = Duration::from_millis(50);
        let client = Arc::new(BridgeClient::new(settings, shared_resolver(resolver.clone())));
        let local = start_local_server(client).await;

        let listed = call_tool(&local, "list_reminders", json!({})).await;
        assert_eq!(listed.is_error, Some(true));
        let values = structured(&listed);
        assert_eq!(values["code"], "bridge_unreachable");
        assert_eq!(resolver.calls(), 1);

        local.close().await;
    });
}

#[test]
fn refused_connection_returns_bridge_unreachable_after_one_retry() {
    let runtime = runtime();
    runtime.block_on(async {
        let (_temp, pki) = temp_pki();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let resolver = Arc::new(FakeResolver::new(vec![
            ResolverStep::Endpoint(addr),
            ResolverStep::Endpoint(addr),
        ]));
        let settings = client_settings(pki);
        let client = Arc::new(BridgeClient::new(settings, shared_resolver(resolver.clone())));
        let local = start_local_server(client).await;

        let listed = call_tool(&local, "list_reminders", json!({})).await;
        assert_eq!(listed.is_error, Some(true));
        let values = structured(&listed);
        assert_eq!(values["code"], "bridge_unreachable");
        assert_eq!(resolver.calls(), 2);

        local.close().await;
    });
}

#[test]
fn connect_timeout_returns_bridge_timeout() {
    let runtime = runtime();
    runtime.block_on(async {
        let (_temp, pki) = temp_pki();
        let (addr, hanging) = start_hanging_tls_listener().await;
        let resolver = Arc::new(FakeResolver::new(vec![
            ResolverStep::Endpoint(addr),
            ResolverStep::Endpoint(addr),
        ]));
        let mut settings = client_settings(pki);
        settings.resolve_timeout = Duration::from_millis(200);
        settings.connect_timeout = Duration::from_millis(50);
        settings.request_timeout = Duration::from_secs(1);
        let client = Arc::new(BridgeClient::new(settings, shared_resolver(resolver.clone())));
        let local = start_local_server(client).await;

        let listed = call_tool(&local, "list_reminders", json!({})).await;
        assert_eq!(listed.is_error, Some(true));
        let values = structured(&listed);
        assert_eq!(values["code"], "bridge_timeout");
        assert_eq!(resolver.calls(), 2);

        local.close().await;
        hanging.abort();
        let _ = hanging.await;
    });
}

#[test]
fn stale_session_invalidates_re_resolves_and_retries_once() {
    let runtime = runtime();
    runtime.block_on(async {
        let (_temp, pki) = temp_pki();
        let fake = backend_with_calendar();
        let test_server = start_test_server(&pki, fake).await;
        let resolver = Arc::new(FakeResolver::new(vec![
            ResolverStep::Endpoint(test_server.addr),
            ResolverStep::Endpoint(test_server.addr),
        ]));
        let settings = client_settings(pki);
        let client = Arc::new(BridgeClient::new(settings, shared_resolver(resolver.clone())));
        let local = start_local_server(client).await;

        let first = call_tool(&local, "list_reminders", json!({})).await;
        assert_ne!(first.is_error, Some(true));
        assert_eq!(resolver.calls(), 1);
        test_server.manager.sessions.write().await.clear();

        let second = call_tool(&local, "list_reminders", json!({})).await;
        assert_ne!(second.is_error, Some(true));
        let values = structured(&second);
        assert_eq!(values["reminders"][0]["title"], "Seeded");
        assert_eq!(resolver.calls(), 2);
        assert_eq!(test_server.manager.sessions.read().await.len(), 1);

        local.close().await;
        test_server.close().await;
    });
}

#[test]
fn tls_rejection_returns_unauthorized_without_retry() {
    let runtime = runtime();
    runtime.block_on(async {
        let (_server_temp, server_pki) = temp_pki();
        let (_client_temp, client_pki) = temp_pki();
        let fake = backend_with_calendar();
        let test_server = start_test_server(&server_pki, fake).await;
        let resolver = Arc::new(FakeResolver::new(vec![ResolverStep::Endpoint(test_server.addr)]));
        let settings = client_settings(client_pki);
        let client = Arc::new(BridgeClient::new(settings, shared_resolver(resolver.clone())));
        let local = start_local_server(client).await;

        let listed = call_tool(&local, "list_reminders", json!({})).await;
        assert_eq!(listed.is_error, Some(true));
        let values = structured(&listed);
        assert_eq!(values["code"], "unauthorized", "{values}");
        assert_eq!(resolver.calls(), 1);

        local.close().await;
        test_server.close().await;
    });
}

#[test]
fn ipv4_selection_ignores_ipv6_addresses() {
    let addresses = HashSet::from([
        ScopedIp::from(IpAddr::V6("fe80::1".parse().unwrap())),
        ScopedIp::from(IpAddr::V4(Ipv4Addr::new(10, 211, 55, 2))),
        ScopedIp::from(IpAddr::V6("fe80::2".parse().unwrap())),
    ]);
    assert_eq!(select_ipv4(&addresses), Some(Ipv4Addr::new(10, 211, 55, 2)));

    let only_v6 = HashSet::from([
        ScopedIp::from(IpAddr::V6("fe80::1".parse().unwrap())),
        ScopedIp::from(IpAddr::V6("fe80::2".parse().unwrap())),
    ]);
    assert_eq!(select_ipv4(&only_v6), None);
}

#[test]
fn settings_from_lookup_use_defaults_and_overrides() {
    let settings = BridgeSettings::from_lookup(|_| None);
    assert_eq!(settings.pki.ca_cert, PathBuf::from("/data/reminders-bridge/ca.crt"));
    assert_eq!(
        settings.pki.client_cert,
        PathBuf::from("/data/reminders-bridge/client.crt")
    );
    assert_eq!(
        settings.pki.client_key,
        PathBuf::from("/data/reminders-bridge/client.key")
    );
    assert_eq!(settings.resolve_timeout, Duration::from_secs(2));
    assert_eq!(settings.connect_timeout, Duration::from_secs(5));

    let overrides = BridgeSettings::from_lookup(|name| match name {
        "REMINDERS_BRIDGE_CA" => Some(PathBuf::from("/custom/ca.crt")),
        "REMINDERS_BRIDGE_CERT" => Some(PathBuf::from("/custom/client.crt")),
        "REMINDERS_BRIDGE_KEY" => Some(PathBuf::from("/custom/client.key")),
        _ => None,
    });
    assert_eq!(overrides.pki.ca_cert, PathBuf::from("/custom/ca.crt"));
    assert_eq!(overrides.pki.client_cert, PathBuf::from("/custom/client.crt"));
    assert_eq!(overrides.pki.client_key, PathBuf::from("/custom/client.key"));
}

