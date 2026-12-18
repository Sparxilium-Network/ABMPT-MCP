//! HTTPS (or plain HTTP when ABMPT_TLS=off) server: `/mcp` (Streamable HTTP MCP), `PUT /upload`,
//! `GET /download/{id}`, `/healthz`.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result};
use axum::{
    Extension, Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::{get, put},
};
use futures::StreamExt;
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde::Deserialize;
use serde_json::json;

use crate::{
    audit::Audit,
    auth::{self, Agent, TokenStore},
    config::Config,
    instance::Manager,
    mcp::AbmptMcp,
    redact::Redactor,
    tls, upload,
};

#[derive(Clone)]
struct AppState {
    mgr: Arc<Manager>,
    audit: Arc<Audit>,
}

#[derive(Deserialize)]
struct UploadQuery {
    filename: String,
}

fn err(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(json!({"error": msg.into()}))).into_response()
}

async fn upload(
    State(st): State<AppState>,
    Extension(Agent(agent)): Extension<Agent>,
    Query(q): Query<UploadQuery>,
    body: Body,
) -> Response {
    let reader = tokio_util::io::StreamReader::new(body.into_data_stream().map(|r| r.map_err(std::io::Error::other)));
    match upload::receive(&st.mgr, &st.audit, &agent, &q.filename, reader, None).await {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => {
            let code = match e {
                upload::Fail::Bad(_) => StatusCode::BAD_REQUEST,
                upload::Fail::TooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
                upload::Fail::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
            };
            err(code, e.message())
        }
    }
}

/// `PUT /upload/once/{ticket}`: no bearer token; the ticket from `upload_url` stands for it.
async fn upload_once(State(st): State<AppState>, Path(ticket): Path<String>, body: Body) -> Response {
    let Some((agent, filename)) = st.mgr.upload_tickets.take(&ticket) else {
        // The ticket itself is never logged.
        st.audit.record(
            "anonymous",
            None,
            "upload",
            json!({"via": "upload_url"}),
            &Err("unknown, used or expired upload URL".into()),
        );
        return err(StatusCode::NOT_FOUND, "unknown, used or expired upload URL; call upload_url again");
    };
    let reader = tokio_util::io::StreamReader::new(body.into_data_stream().map(|r| r.map_err(std::io::Error::other)));
    match upload::receive(&st.mgr, &st.audit, &agent, &filename, reader, None).await {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => {
            let code = match e {
                upload::Fail::Bad(_) => StatusCode::BAD_REQUEST,
                upload::Fail::TooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
                upload::Fail::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
            };
            err(code, e.message())
        }
    }
}

async fn download(
    State(st): State<AppState>,
    Extension(Agent(agent)): Extension<Agent>,
    Path(id): Path<String>,
) -> Response {
    // Unmasked downloads were staged by the GUI over SSH and are only served there.
    let (meta, path) = match st.mgr.downloads.get(&id).and_then(|x| {
        if x.0.unmasked { anyhow::bail!("download '{id}' not found") } else { Ok(x) }
    }) {
        Ok(x) => x,
        Err(e) => {
            let msg = format!("{e:#}");
            st.audit.record(&agent, None, "download", json!({"download_id": id}), &Err(msg.clone()));
            return err(StatusCode::NOT_FOUND, msg);
        }
    };
    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    st.audit.record(
        &agent,
        Some(&meta.instance),
        "download",
        json!({"download_id": meta.download_id, "filename": meta.filename, "size": meta.size}),
        &Ok("sent".into()),
    );
    let ctype = if meta.kind == "zip" { "application/zip" } else { "application/octet-stream" };
    // Filenames come from the instance folder; keep the header ASCII-safe.
    let safe: String = meta
        .filename
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || "._-+".contains(c) { c } else { '_' })
        .collect();
    Response::builder()
        .header("Content-Type", ctype)
        .header("Content-Length", meta.size)
        .header("Content-Disposition", format!("attachment; filename=\"{safe}\""))
        .header("X-Content-SHA256", meta.sha256)
        .body(Body::from_stream(tokio_util::io::ReaderStream::new(file)))
        .unwrap_or_else(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

pub async fn serve(cfg: Config) -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let paths = cfg.paths();
    paths.ensure()?;
    let tls_files = if cfg.tls_enabled {
        Some(tls::ensure(&paths.tls_dir(), &cfg.tls_sans)?)
    } else {
        None
    };
    let redactor = Redactor::default();
    let audit = Arc::new(Audit::new(paths.audit_file(), redactor.clone()));
    let tokens = Arc::new(TokenStore::new(paths.tokens_file()));
    if tokens.list().map(|t| t.is_empty()).unwrap_or(true) {
        tracing::warn!("no tokens exist yet: create one with `abmpt token create <agent-name>`");
    }
    let mgr = Manager::new(cfg.clone(), redactor)?;
    mgr.uploads.cleanup();
    mgr.downloads.cleanup();

    if cfg.ssh_enabled {
        crate::ssh::SshService {
            listen: cfg.ssh_listen,
            keys_file: paths.ssh_dir().join("admin_keys"),
            host_key_file: paths.ssh_dir().join("host_ed25519"),
            mgr: mgr.clone(),
            audit: audit.clone(),
            tokens: tokens.clone(),
        }
        .spawn()
        .await?;
    }

    let mcp_cfg = StreamableHttpServerConfig::default()
        .with_allowed_hosts(cfg.tls_sans.clone())
        .with_sse_keep_alive(Some(Duration::from_secs(15)));
    let (m2, a2) = (mgr.clone(), audit.clone());
    let mcp = StreamableHttpService::new(
        move || Ok(AbmptMcp::new(m2.clone(), a2.clone())),
        Arc::new(LocalSessionManager::default()),
        mcp_cfg,
    );

    let state = AppState {
        mgr: mgr.clone(),
        audit: audit.clone(),
    };
    let app = Router::new()
        .nest_service("/mcp", mcp)
        .route(
            "/upload",
            put(upload).layer(DefaultBodyLimit::disable()).with_state(state.clone()),
        )
        .route("/download/{id}", get(download).with_state(state.clone()))
        .layer(middleware::from_fn_with_state(tokens, auth::require_token))
        // After the token layer: the one-time ticket in the path is the credential.
        .route(
            "/upload/once/{ticket}",
            put(upload_once).layer(DefaultBodyLimit::disable()).with_state(state),
        )
        .route("/healthz", get(|| async { "ok" }));

    let rustls_cfg = match &tls_files {
        Some(f) => Some(
            axum_server::tls_rustls::RustlsConfig::from_pem_file(&f.cert, &f.key)
                .await
                .context("load TLS certificate")?,
        ),
        None => None,
    };
    let handle = axum_server::Handle::new();
    match &tls_files {
        Some(f) => tracing::info!(
            "listening on https://{} (TLS SANs: {:?}); CA certificate: {}",
            cfg.listen,
            cfg.tls_sans,
            f.ca_cert.display()
        ),
        None => {
            tracing::warn!(
                "TLS is OFF (ABMPT_TLS=off): tokens, uploads and config file contents travel unencrypted. \
                 Use only on a trusted development network."
            );
            tracing::info!("listening on http://{} (accepted hosts: {:?})", cfg.listen, cfg.tls_sans);
        }
    }

    // Periodic upload / download cleanup.
    let m3 = mgr.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(3600)).await;
            m3.uploads.cleanup();
            m3.downloads.cleanup();
        }
    });
    tokio::spawn(mgr.clone().autostart_all());

    let h2 = handle.clone();
    let m4 = mgr.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        tracing::info!("shutdown requested: stopping servers first");
        m4.shutdown_all().await;
        h2.graceful_shutdown(Some(Duration::from_secs(5)));
    });

    match rustls_cfg {
        Some(rc) => axum_server::bind_rustls(cfg.listen, rc)
            .handle(handle)
            .serve(app.into_make_service())
            .await
            .context("HTTPS server failed")?,
        None => axum_server::bind(cfg.listen)
            .handle(handle)
            .serve(app.into_make_service())
            .await
            .context("HTTP server failed")?,
    }
    // In case the server ended for another reason, never leave servers running unsaved.
    mgr.shutdown_all().await;
    tracing::info!("bye");
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
        let mut int = signal(SignalKind::interrupt()).expect("SIGINT handler");
        tokio::select! {
            _ = term.recv() => {},
            _ = int.recv() => {},
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
