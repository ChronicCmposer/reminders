pub mod client;
pub mod config;
pub mod resolver;
pub mod server;

pub use client::BridgeClient;
pub use config::BridgeSettings;
pub use resolver::{BridgeEndpoint, BridgeResolver, MdnsResolver, ResolveError, SharedResolver};
pub use server::RemindersMcpServer;

use std::sync::Arc;

use rmcp::transport::stdio_pipes;
use rmcp::ServiceExt;

pub async fn run_stdio() -> Result<(), String> {
    let client = Arc::new(BridgeClient::from_env());
    let server = RemindersMcpServer::new(client);
    let running = server
        .serve(stdio_pipes())
        .await
        .map_err(|error| error.to_string())?;
    running
        .waiting()
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}
