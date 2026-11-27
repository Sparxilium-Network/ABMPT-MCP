//! MCP client over the service's admin Unix socket.

use std::path::Path;

use anyhow::{Context, Result};
use rmcp::{
    RoleClient, ServiceExt,
    model::CallToolRequestParams,
    service::{Peer, RunningService},
    transport::StreamableHttpClientTransport,
};
use serde_json::Value;

pub struct Client {
    // Keeps the session alive; dropping it closes the connection.
    _svc: RunningService<RoleClient, ()>,
    peer: Peer<RoleClient>,
}

impl Client {
    pub async fn connect(socket: &Path) -> Result<Self> {
        let s = socket.to_str().context("socket path is not UTF-8")?;
        let transport = StreamableHttpClientTransport::from_unix_socket(s, "http://localhost/mcp");
        let svc = ().serve(transport).await.with_context(|| {
            format!("cannot connect to the service through {s}; is `abmpt serve` running in this container?")
        })?;
        let peer = svc.peer().clone();
        Ok(Self { _svc: svc, peer })
    }

    pub fn handle(&self) -> Handle {
        Handle {
            peer: self.peer.clone(),
        }
    }
}

/// Cheap, cloneable handle used from background tasks.
#[derive(Clone)]
pub struct Handle {
    peer: Peer<RoleClient>,
}

impl Handle {
    /// Call a tool; Ok(text) on success, Err(text) when the tool or the transport failed.
    pub async fn call(&self, tool: &'static str, args: Value) -> Result<String, String> {
        let mut p = CallToolRequestParams::new(tool);
        if let Value::Object(m) = args {
            p = p.with_arguments(m);
        }
        let r = self.peer.call_tool(p).await.map_err(|e| format!("{e}"))?;
        let v = serde_json::to_value(&r).map_err(|e| e.to_string())?;
        let text = v["content"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| c["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        if v["isError"].as_bool().unwrap_or(false) {
            Err(text)
        } else {
            Ok(text)
        }
    }

    /// Call a tool whose result is JSON.
    pub async fn call_json(&self, tool: &'static str, args: Value) -> Result<Value, String> {
        let t = self.call(tool, args).await?;
        serde_json::from_str(&t).map_err(|e| format!("unexpected reply from {tool}: {e}"))
    }
}
