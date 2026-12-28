use std::sync::Arc;

use libreminders::{
    BatchResult, CreateRemindersArgs, DeleteRemindersArgs, ErrorDetail, ListRemindersArgs,
    ListRemindersResult, SERVER_INSTRUCTIONS, UpdateRemindersArgs,
};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, Implementation, ServerCapabilities, ServerConfig};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{Json, ServerHandler, tool, tool_handler, tool_router};

use crate::service::Service;

pub const SERVER_NAME: &str = "reminders-bridge";
pub const SERVER_VERSION: &str = "0.1.0";

pub const LIST_REMINDERS_DESCRIPTION: &str =
    "List incomplete timed reminders in the configured Reminders list. Returns reminders with `id`, `title`, `due` (RFC 3339 with explicit offset), optional `notes`, plus a top-level `canary` object `{ok, checked_at, error?}` reporting the last Mac ReminderKit urgent-flag health check.";
pub const CREATE_REMINDERS_DESCRIPTION: &str =
    "Create reminders in the configured list. Only timed reminders are supported: each `due` is RFC 3339 with an explicit offset and must be at least `min_lead_seconds` (default 120 seconds, 2 minutes) in the future. Created reminders are marked Urgent automatically. Returns one per-item result in input order: success has `ok:true`, `id`, and optional echoed `ref`; failure has `ok:false`, `error`, and `message`.";
pub const UPDATE_REMINDERS_DESCRIPTION: &str =
    "Update existing reminders by `id` (get ids from list_reminders). Only active timed reminders can be updated; omitted fields keep their previous values. A changed `due` is RFC 3339 with an explicit offset and must be at least `min_lead_seconds` (default 120 seconds, 2 minutes) in the future. Updated reminders are marked Urgent automatically. Returns one per-item result in input order: success has `ok:true` and `id`; failure has `ok:false`, `error`, and `message`.";
pub const DELETE_REMINDERS_DESCRIPTION: &str =
    "Delete reminders by `id` (get ids from list_reminders). Only active timed reminders can be deleted. Returns one per-item result in input order: success has `ok:true` and `id`; failure has `ok:false`, `error`, and `message`.";

#[derive(Clone)]
pub struct BridgeServer {
    service: Arc<Service>,
    tool_router: ToolRouter<Self>,
}

impl BridgeServer {
    pub fn new(service: Arc<Service>) -> Self {
        Self {
            service,
            tool_router: Self::tool_router(),
        }
    }
}

#[tool_router]
impl BridgeServer {
    #[tool(name = "list_reminders", description = LIST_REMINDERS_DESCRIPTION)]
    fn list_reminders(
        &self,
        Parameters(_args): Parameters<ListRemindersArgs>,
    ) -> Result<Json<ListRemindersResult>, CallToolResult> {
        map_tool(self.service.list_reminders())
    }

    #[tool(name = "create_reminders", description = CREATE_REMINDERS_DESCRIPTION)]
    fn create_reminders(
        &self,
        Parameters(args): Parameters<CreateRemindersArgs>,
    ) -> Result<Json<BatchResult>, CallToolResult> {
        Ok(Json(self.service.create_reminders(&args)))
    }

    #[tool(name = "update_reminders", description = UPDATE_REMINDERS_DESCRIPTION)]
    fn update_reminders(
        &self,
        Parameters(args): Parameters<UpdateRemindersArgs>,
    ) -> Result<Json<BatchResult>, CallToolResult> {
        Ok(Json(self.service.update_reminders(&args)))
    }

    #[tool(name = "delete_reminders", description = DELETE_REMINDERS_DESCRIPTION)]
    fn delete_reminders(
        &self,
        Parameters(args): Parameters<DeleteRemindersArgs>,
    ) -> Result<Json<BatchResult>, CallToolResult> {
        Ok(Json(self.service.delete_reminders(&args)))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for BridgeServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, SERVER_VERSION))
            .with_instructions(SERVER_INSTRUCTIONS)
    }
}

pub fn http_service(
    service: Arc<Service>,
    config: StreamableHttpServerConfig,
) -> StreamableHttpService<BridgeServer, LocalSessionManager> {
    StreamableHttpService::new(
        move || Ok(BridgeServer::new(service.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    )
}

fn map_tool<T>(result: Result<T, ErrorDetail>) -> Result<Json<T>, CallToolResult> {
    result.map(Json).map_err(tool_error)
}

fn tool_error(error: ErrorDetail) -> CallToolResult {
    match serde_json::to_value(&error) {
        Ok(value) => CallToolResult::structured_error(value),
        Err(_) => CallToolResult::structured_error(serde_json::json!({
            "code": error.code.as_str(),
            "message": error.message,
        })),
    }
}
