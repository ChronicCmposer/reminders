use std::sync::Arc;

use libreminders::{
    CreateRemindersArgs, DeleteRemindersArgs, ListRemindersArgs, SERVER_INSTRUCTIONS, SERVER_NAME,
    SERVER_VERSION, TOOL_CREATE_REMINDERS, TOOL_DELETE_REMINDERS, TOOL_LIST_REMINDERS,
    TOOL_UPDATE_REMINDERS, UpdateRemindersArgs, CREATE_REMINDERS_DESCRIPTION,
    DELETE_REMINDERS_DESCRIPTION, LIST_REMINDERS_DESCRIPTION, UPDATE_REMINDERS_DESCRIPTION,
};
use rmcp::handler::server::common::schema_for_input;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{
    CallToolResult, Implementation, JsonObject, ServerCapabilities, ServerConfig,
};
use rmcp::{tool, tool_handler, tool_router, ServerHandler};

use crate::client::BridgeClient;

fn list_reminders_schema() -> Arc<JsonObject> {
    schema_for_input::<ListRemindersArgs>().expect("list_reminders input schema")
}

fn create_reminders_schema() -> Arc<JsonObject> {
    schema_for_input::<CreateRemindersArgs>().expect("create_reminders input schema")
}

fn update_reminders_schema() -> Arc<JsonObject> {
    schema_for_input::<UpdateRemindersArgs>().expect("update_reminders input schema")
}

fn delete_reminders_schema() -> Arc<JsonObject> {
    schema_for_input::<DeleteRemindersArgs>().expect("delete_reminders input schema")
}

#[derive(Clone)]
pub struct RemindersMcpServer {
    client: Arc<BridgeClient>,
    tool_router: ToolRouter<Self>,
}

impl RemindersMcpServer {
    pub fn new(client: Arc<BridgeClient>) -> Self {
        Self {
            client,
            tool_router: Self::tool_router(),
        }
    }
}

#[tool_router]
impl RemindersMcpServer {
    #[tool(
        name = "list_reminders",
        description = LIST_REMINDERS_DESCRIPTION,
        input_schema = list_reminders_schema()
    )]
    async fn list_reminders(&self, arguments: JsonObject) -> CallToolResult {
        self.client.forward(TOOL_LIST_REMINDERS, arguments).await
    }

    #[tool(
        name = "create_reminders",
        description = CREATE_REMINDERS_DESCRIPTION,
        input_schema = create_reminders_schema()
    )]
    async fn create_reminders(&self, arguments: JsonObject) -> CallToolResult {
        self.client.forward(TOOL_CREATE_REMINDERS, arguments).await
    }

    #[tool(
        name = "update_reminders",
        description = UPDATE_REMINDERS_DESCRIPTION,
        input_schema = update_reminders_schema()
    )]
    async fn update_reminders(&self, arguments: JsonObject) -> CallToolResult {
        self.client.forward(TOOL_UPDATE_REMINDERS, arguments).await
    }

    #[tool(
        name = "delete_reminders",
        description = DELETE_REMINDERS_DESCRIPTION,
        input_schema = delete_reminders_schema()
    )]
    async fn delete_reminders(&self, arguments: JsonObject) -> CallToolResult {
        self.client.forward(TOOL_DELETE_REMINDERS, arguments).await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for RemindersMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, SERVER_VERSION))
            .with_instructions(SERVER_INSTRUCTIONS)
    }
}
