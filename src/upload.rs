//! Receiving a jar into the upload staging area. Shared by `PUT /upload` (token) and the
//! SSH `abmpt-upload` subsystem (admin key, desktop GUI): same checks, same result, same audit.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::{audit::Audit, instance::Manager, jarinfo, store::sanitize_jar_filename};

/// One-time upload URLs (`upload_url` tool, `PUT /upload/once/{ticket}`): 256 random bits,
/// valid for 5 minutes, used once, for one file name. Only the SHA-256 of a ticket is kept.
pub struct Tickets {
    map: std::sync::Mutex<std::collections::HashMap<[u8; 32], Ticket>>,
}

struct Ticket {
    agent: String,
    filename: String,
    expires: std::time::Instant,
}

pub const TICKET_TTL: Duration = Duration::from_secs(300);
/// Unused tickets kept at once; issuing more fails until some are used or expire.
const MAX_TICKETS: usize = 64;

fn ticket_key(ticket: &str) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(ticket.as_bytes()).into()
}

impl Default for Tickets {
    fn default() -> Self {
        Self { map: std::sync::Mutex::new(std::collections::HashMap::new()) }
    }
}

impl Tickets {
    /// A new ticket for `agent` to upload `filename` (checked like any upload name).
    pub fn issue(&self, agent: &str, filename: &str) -> anyhow::Result<(String, String)> {
        let filename = sanitize_jar_filename(filename)?;
        let mut m = self.map.lock().unwrap();
        let now = std::time::Instant::now();
        m.retain(|_, t| t.expires > now);
        if m.len() >= MAX_TICKETS {
            anyhow::bail!("too many unused upload URLs; use or let them expire (5 minutes) first");
        }
        let ticket = hex::encode(rand::random::<[u8; 32]>());
        m.insert(
            ticket_key(&ticket),
            Ticket { agent: agent.to_string(), filename: filename.clone(), expires: now + TICKET_TTL },
        );
        Ok((ticket, filename))
    }

    /// Use a ticket: returns (agent, filename) once; unknown, used or expired tickets give None.
    pub fn take(&self, ticket: &str) -> Option<(String, String)> {
        if ticket.len() != 64 || !ticket.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let t = self.map.lock().unwrap().remove(&ticket_key(ticket))?;
        (t.expires > std::time::Instant::now()).then_some((t.agent, t.filename))
    }
}

/// A sender that stops sending for this long is dropped.
const IDLE: Duration = Duration::from_secs(120);

#[derive(Debug)]
pub enum Fail {
    Bad(String),
    TooLarge(String),
    Internal(String),
}

impl Fail {
    pub fn message(&self) -> &str {
        match self {
            Fail::Bad(m) | Fail::TooLarge(m) | Fail::Internal(m) => m,
        }
    }
}

pub fn too_large(max: u64) -> Fail {
    Fail::TooLarge(format!("upload exceeds {} MB", max / 1024 / 1024))
}

/// Store `body` as an upload. With `expected`, the body must be exactly that many bytes.
/// Returns the JSON reply (upload_id, size, sha256, plugin info, next step).
pub async fn receive<R: AsyncRead + Unpin>(
    mgr: &Manager,
    audit: &Audit,
    agent: &str,
    filename: &str,
    mut body: R,
    expected: Option<u64>,
) -> Result<Value, Fail> {
    let filename = sanitize_jar_filename(filename).map_err(|e| Fail::Bad(format!("{e:#}")))?;
    let up = &mgr.uploads;
    let id = up.new_id();
    let tmp = up.temp_path(&id);
    let max = mgr.cfg.max_upload_bytes;
    let res: Result<(), Fail> = async {
        let mut f = tokio::fs::File::create(&tmp).await.map_err(|e| Fail::Internal(e.to_string()))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut total: u64 = 0;
        loop {
            let n = match tokio::time::timeout(IDLE, body.read(&mut buf)).await {
                Err(_) => return Err(Fail::Bad("upload stalled: no data for 2 minutes".into())),
                Ok(Err(e)) => return Err(Fail::Bad(format!("upload interrupted: {e}"))),
                Ok(Ok(0)) => break,
                Ok(Ok(n)) => n,
            };
            total += n as u64;
            if total > max {
                return Err(too_large(max));
            }
            f.write_all(&buf[..n]).await.map_err(|e| Fail::Internal(e.to_string()))?;
        }
        f.flush().await.map_err(|e| Fail::Internal(e.to_string()))?;
        if total == 0 {
            return Err(Fail::Bad("empty upload".into()));
        }
        if let Some(want) = expected
            && total != want
        {
            return Err(Fail::Bad(format!("upload interrupted: got {total} of {want} bytes")));
        }
        Ok(())
    }
    .await;
    let detail = json!({"filename": filename});
    if let Err(e) = res {
        let _ = tokio::fs::remove_file(&tmp).await;
        audit.record(agent, None, "upload", detail, &Err(e.message().to_string()));
        return Err(e);
    }
    let meta = match up.finalize(&id, filename, agent) {
        Ok(m) => m,
        Err(e) => {
            let msg = format!("{e:#}");
            audit.record(agent, None, "upload", detail, &Err(msg.clone()));
            return Err(Fail::Bad(msg));
        }
    };
    let plugin = jarinfo::plugin_info(&up.jar_path(&id)).ok();
    audit.record(
        agent,
        None,
        "upload",
        json!({"filename": meta.filename, "size": meta.size, "sha256": meta.sha256, "upload_id": meta.upload_id}),
        &Ok("stored".into()),
    );
    let hint = if plugin.is_some() {
        "Looks like a plugin: use plugin_deploy with this upload_id."
    } else {
        "No plugin.yml: if this is a Paper/Folia server jar use core_jar_import with this upload_id."
    };
    Ok(json!({
        "upload_id": meta.upload_id,
        "filename": meta.filename,
        "size": meta.size,
        "sha256": meta.sha256,
        "plugin": plugin,
        "expires_in_hours": 24,
        "next": hint,
    }))
}
