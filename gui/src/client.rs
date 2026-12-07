//! MCP client over HTTPS (or HTTP) with a bearer token, like any AI agent.

use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::header::{HeaderMap, HeaderValue};
use rmcp::{
    RoleClient, ServiceExt,
    model::CallToolRequestParams,
    service::{Peer, RunningService},
    transport::{StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig},
};
use serde_json::Value;

use crate::config::Settings;

pub struct Client {
    // Keeps the session alive; dropping it closes the connection.
    _svc: RunningService<RoleClient, ()>,
    peer: Peer<RoleClient>,
}

fn http_client(s: &Settings) -> Result<reqwest::Client> {
    let mut headers = HeaderMap::new();
    // The service leaves read-only polling of this client out of the audit log.
    headers.insert("x-abmpt-client", HeaderValue::from_static("gui"));
    let mut b = reqwest::Client::builder()
        .default_headers(headers)
        .connect_timeout(Duration::from_secs(10));
    let ca = s.ca_path.trim();
    if !ca.is_empty() {
        let pem = std::fs::read(ca).with_context(|| format!("cannot read CA file {ca}"))?;
        let certs = reqwest::Certificate::from_pem_bundle(&pem).context("CA file is not a PEM certificate")?;
        // Trust only the service's own CA (setup.sh's ca.crt), not the system store.
        b = b.tls_certs_only(certs);
    }
    b.build().context("cannot set up the HTTP client")
}

impl Client {
    pub async fn connect(s: &Settings) -> Result<Self> {
        let url = s.url.trim();
        anyhow::ensure!(url.starts_with("https://") || url.starts_with("http://"), "URL must start with https:// or http://");
        let token = s.token.trim();
        anyhow::ensure!(!token.is_empty(), "token is empty");
        let token = token.strip_prefix("Bearer ").unwrap_or(token);
        let cfg = StreamableHttpClientTransportConfig::with_uri(url.to_string()).auth_header(token.to_string());
        let transport = StreamableHttpClientTransport::with_client(http_client(s)?, cfg);
        let svc = tokio::time::timeout(Duration::from_secs(20), ().serve(transport))
            .await
            .context("connection timed out")?
            .map_err(|e| anyhow::anyhow!("{}", explain(&format!("{e:?}"))))
            .with_context(|| format!("cannot connect to {url}"))?;
        let peer = svc.peer().clone();
        Ok(Self { _svc: svc, peer })
    }

    pub fn handle(&self) -> Handle {
        Handle { peer: self.peer.clone() }
    }
}

/// A short explanation for common connection failures; otherwise the error itself.
fn explain(e: &str) -> String {
    let has = |s: &str| e.to_ascii_lowercase().contains(&s.to_ascii_lowercase());
    if has("AuthRequired") || has("Auth required") || has("401") {
        "the service rejected the token (revoked, mistyped or from another installation)".into()
    } else if has("UnknownIssuer") || has("certificate") || has("NotValidForName") {
        "the server certificate is not trusted: pick the service's ca.crt, and use a host name or IP \
         listed in ABMPT_TLS_SANS"
            .into()
    } else if has("Connection refused") || has("ConnectionRefused") {
        "connection refused: is the service running and the port published on this address?".into()
    } else if has("dns error") || has("No such host") {
        "host name not found".into()
    } else if has("timed out") || has("TimedOut") {
        "no answer from the host (firewall, wrong address or ABMPT_BIND_IP?)".into()
    } else {
        e.to_string()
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
            .map(|a| a.iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n"))
            .unwrap_or_default();
        if v["isError"].as_bool().unwrap_or(false) { Err(text) } else { Ok(text) }
    }

    /// Call a tool whose result is JSON.
    pub async fn call_json(&self, tool: &'static str, args: Value) -> Result<Value, String> {
        let t = self.call(tool, args).await?;
        serde_json::from_str(&t).map_err(|e| format!("unexpected reply from {tool}: {e}"))
    }

    pub fn is_closed(&self) -> bool {
        self.peer.is_transport_closed()
    }
}

#[cfg(test)]
mod tests {
    use super::explain;

    #[test]
    fn common_failures_explained() {
        assert!(explain("AuthRequired(AuthRequiredError { .. })").contains("rejected the token"));
        assert!(explain("invalid peer certificate: UnknownIssuer").contains("not trusted"));
        assert!(explain("tcp connect error: Connection refused").contains("refused"));
        assert_eq!(explain("something else"), "something else");
    }
}
