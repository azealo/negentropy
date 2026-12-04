//! Managed Caddy HTTP/HTTPS sidecar (TLS-first via JSON Admin API) with Rust Axum fallback.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Path as AxumPath, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::Utc;
use negentropy_core::{
    ApplianceSettings, ImageBuildStatus, NegentropyError, NodeBootStage, TelemetryEvent,
};
use negentropy_db::Database;
use negentropy_pxe::ipxe::{render_ipxe_script, render_no_profile_script};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use tower_http::services::ServeDir;
use tracing::{info, warn};

/// Active HTTP/HTTPS serving mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpServeMode {
    CaddySidecar,
    RustAxumFallback,
}

/// Running handles for Caddy + internal Axum control plane (or Axum fallback).
pub struct HttpEngineHandle {
    pub mode: HttpServeMode,
    pub http_port: u16,
    pub https_port: Option<u16>,
    shutdown_tx: watch::Sender<bool>,
    caddy_child: Option<Child>,
    tasks: Vec<JoinHandle<()>>,
}

impl HttpEngineHandle {
    pub async fn stop(mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(mut child) = self.caddy_child.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        for task in self.tasks {
            let _ = task.await;
        }
    }
}

#[derive(Clone)]
struct ControlState {
    db: Database,
    settings: Arc<ApplianceSettings>,
    events_tx: broadcast::Sender<TelemetryEvent>,
}

/// Starts the HTTP/HTTPS boot distribution server.
///
/// Prioritizes the bundled/Nix `caddy` sidecar (providing TLS + high-throughput static file
/// streaming via JSON Admin API). Automatically falls back to pure-Rust `axum` if `prefer_caddy`
/// is disabled or no `caddy` binary can be launched.
pub async fn start_http_engine(
    settings: ApplianceSettings,
    db: Database,
    events_tx: broadcast::Sender<TelemetryEvent>,
) -> Result<HttpEngineHandle, NegentropyError> {
    let artifacts_root = PathBuf::from(&settings.data_dir).join("artifacts");
    tokio::fs::create_dir_all(&artifacts_root).await?;

    let settings = Arc::new(settings);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let control_state = ControlState {
        db,
        settings: settings.clone(),
        events_tx: events_tx.clone(),
    };

    if settings.prefer_caddy {
        if let Some(caddy_bin) = resolve_caddy_binary() {
            match start_with_caddy(&caddy_bin, &artifacts_root, control_state.clone(), shutdown_tx.clone(), shutdown_rx.clone()).await {
                Ok(handle) => return Ok(handle),
                Err(e) => {
                    warn!(error = %e, "Caddy sidecar startup failed; falling back to Rust Axum HTTP");
                    let _ = events_tx.send(TelemetryEvent::SidecarLog {
                        source: "caddy".to_string(),
                        level: "warn".to_string(),
                        line: format!("Caddy unavailable ({e}); switched to Rust Axum HTTP fallback"),
                        timestamp: Utc::now(),
                    });
                }
            }
        } else {
            let _ = events_tx.send(TelemetryEvent::SidecarLog {
                source: "caddy".to_string(),
                level: "warn".to_string(),
                line: "Caddy binary not found; using Rust Axum HTTP fallback".to_string(),
                timestamp: Utc::now(),
            });
        }
    }

    start_rust_fallback(&artifacts_root, control_state, shutdown_tx, shutdown_rx).await
}

async fn start_with_caddy(
    caddy_bin: &Path,
    artifacts_root: &Path,
    state: ControlState,
    shutdown_tx: watch::Sender<bool>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<HttpEngineHandle, NegentropyError> {
    // 1. Bind internal Axum dynamic endpoint on loopback ephemeral port.
    let internal_listener = TcpListener::bind("127.0.0.1:0").await?;
    let internal_port = internal_listener.local_addr()?.port();
    let app = build_router(state.clone(), None);

    let mut tasks = Vec::new();
    let mut axum_shutdown = shutdown_rx.clone();
    tasks.push(tokio::spawn(async move {
        let _ = axum::serve(
            internal_listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = axum_shutdown.changed().await;
        })
        .await;
    }));

    // 2. Write initial JSON config (with admin port + PKI install_trust=false) and spawn Caddy.
    let caddy_data = PathBuf::from(&state.settings.data_dir).join("caddy");
    tokio::fs::create_dir_all(&caddy_data).await?;
    let caddy_cfg = build_caddy_json_config(&state.settings, artifacts_root, internal_port);
    let caddy_cfg_path = caddy_data.join("caddy.json");
    tokio::fs::write(&caddy_cfg_path, serde_json::to_vec_pretty(&caddy_cfg).unwrap()).await?;

    let admin_addr = format!("127.0.0.1:{}", state.settings.caddy_admin_port);
    let mut cmd = Command::new(caddy_bin);
    cmd.arg("run")
        .arg("--config")
        .arg(&caddy_cfg_path)
        .env("XDG_DATA_HOME", &caddy_data)
        .env("XDG_CONFIG_HOME", &caddy_data)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| NegentropyError::HttpSidecar(format!("failed to spawn caddy: {e}")))?;

    if let Some(stdout) = child.stdout.take() {
        tasks.push(spawn_stream_logger(
            stdout,
            "caddy",
            "info",
            state.events_tx.clone(),
        ));
    }
    if let Some(stderr) = child.stderr.take() {
        tasks.push(spawn_stream_logger(
            stderr,
            "caddy",
            "info",
            state.events_tx.clone(),
        ));
    }

    // 3. Verify Caddy JSON Admin API is ready.
    let admin_url = format!("http://{admin_addr}/config/");
    wait_caddy_ready(&admin_url).await?;

    let _ = state.events_tx.send(TelemetryEvent::SidecarLog {
        source: "caddy".to_string(),
        level: "info".to_string(),
        line: format!(
            "Caddy active on HTTP :{} {}",
            state.settings.http_port,
            if state.settings.enable_tls {
                format!("and HTTPS (TLS internal) :{}", state.settings.https_port)
            } else {
                "(TLS disabled)".to_string()
            }
        ),
        timestamp: Utc::now(),
    });

    // Keep shutdown_rx alive cleanly
    tasks.push(tokio::spawn(async move {
        let _ = shutdown_rx.changed().await;
    }));

    info!(
        http_port = state.settings.http_port,
        https_port = state.settings.https_port,
        internal_port,
        "Started Negentropy Caddy sidecar"
    );

    Ok(HttpEngineHandle {
        mode: HttpServeMode::CaddySidecar,
        http_port: state.settings.http_port,
        https_port: state.settings.enable_tls.then_some(state.settings.https_port),
        shutdown_tx,
        caddy_child: Some(child),
        tasks,
    })
}

async fn start_rust_fallback(
    artifacts_root: &Path,
    state: ControlState,
    shutdown_tx: watch::Sender<bool>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<HttpEngineHandle, NegentropyError> {
    let bind_addr = format!("{}:{}", state.settings.bind_ip, state.settings.http_port);
    let listener = TcpListener::bind(&bind_addr)
        .await
        .map_err(|e| NegentropyError::HttpSidecar(format!("Axum bind {bind_addr} failed: {e}")))?;
    let bound_port = listener.local_addr()?.port();

    let app = build_router(state.clone(), Some(artifacts_root.to_path_buf()));
    let task = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = shutdown_rx.changed().await;
        })
        .await;
    });

    let _ = state.events_tx.send(TelemetryEvent::SidecarLog {
        source: "axum-fallback".to_string(),
        level: "info".to_string(),
        line: format!("Rust Axum fallback HTTP listening on {bind_addr}"),
        timestamp: Utc::now(),
    });

    Ok(HttpEngineHandle {
        mode: HttpServeMode::RustAxumFallback,
        http_port: bound_port,
        https_port: None,
        shutdown_tx,
        caddy_child: None,
        tasks: vec![task],
    })
}

fn build_router(state: ControlState, artifacts_dir: Option<PathBuf>) -> Router {
    let mut router = Router::new()
        .route("/healthz", get(healthz))
        .route("/ipxe/boot.ipxe", get(serve_ipxe_boot))
        .route("/cloud-config/{profile_file}", get(serve_cloud_config))
        .with_state(state);

    if let Some(dir) = artifacts_dir {
        router = router.nest_service("/artifacts", ServeDir::new(dir));
    }
    router
}

async fn healthz() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

#[derive(Debug, Deserialize)]
struct BootQuery {
    mac: Option<String>,
    arch: Option<String>,
}

async fn serve_ipxe_boot(
    State(state): State<ControlState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Query(query): Query<BootQuery>,
) -> Response {
    let peer_ip = peer.ip().to_string();
    let arch = query.arch.clone().unwrap_or_else(|| "x86_64".to_string());

    if let Some(mac) = query.mac.as_deref() {
        let _ = state
            .db
            .record_node_seen(mac, &arch, Some(&peer_ip), NodeBootStage::ScriptServed)
            .await;
    }

    let script = match state.db.resolve_profile_for_mac(query.mac.as_deref()).await {
        Ok(Some(profile)) => match state.db.get_image(&profile.image_id).await {
            Ok(Some(image)) if image.status == ImageBuildStatus::Ready => {
                render_ipxe_script(&state.settings, &profile, &image)
            }
            Ok(Some(image)) => render_no_profile_script(&format!(
                "Image '{}' is not ready (status: {})",
                image.name,
                image.status.as_str()
            )),
            Ok(None) => render_no_profile_script("Profile image not found in database"),
            Err(e) => render_no_profile_script(&format!("Database error: {e}")),
        },
        Ok(None) => {
            render_no_profile_script("No deployment profile configured in Negentropy yet")
        }
        Err(e) => render_no_profile_script(&format!("Database error: {e}")),
    };

    let _ = state.events_tx.send(TelemetryEvent::HttpBootRequest {
        peer: peer_ip,
        path: "/ipxe/boot.ipxe".to_string(),
        status: 200,
        detail: format!("mac={}", query.mac.unwrap_or_else(|| "unknown".to_string())),
        timestamp: Utc::now(),
    });

    let mut resp = (StatusCode::OK, script).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    resp
}

async fn serve_cloud_config(
    State(state): State<ControlState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    AxumPath(profile_file): AxumPath<String>,
) -> Response {
    let profile_id = profile_file.trim_end_matches(".yaml").trim_end_matches(".yml");
    let peer_ip = peer.ip().to_string();

    match state.db.get_profile(profile_id).await {
        Ok(Some(profile)) => {
            let _ = state.events_tx.send(TelemetryEvent::HttpBootRequest {
                peer: peer_ip,
                path: format!("/cloud-config/{profile_file}"),
                status: 200,
                detail: format!("profile={}", profile.name),
                timestamp: Utc::now(),
            });
            let mut resp = (StatusCode::OK, profile.cloud_config_yaml).into_response();
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/yaml; charset=utf-8"),
            );
            resp
        }
        Ok(None) => {
            let _ = state.events_tx.send(TelemetryEvent::HttpBootRequest {
                peer: peer_ip,
                path: format!("/cloud-config/{profile_file}"),
                status: 404,
                detail: "profile not found".to_string(),
                timestamp: Utc::now(),
            });
            (StatusCode::NOT_FOUND, "profile not found").into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Builds Caddy JSON configuration with local TLS (`tls internal`) and HTTP routes.
pub fn build_caddy_json_config(
    settings: &ApplianceSettings,
    artifacts_root: &Path,
    internal_axum_port: u16,
) -> Value {
    let routes = json!([
        {
            "match": [{ "path": ["/ipxe/*", "/cloud-config/*", "/healthz"] }],
            "handle": [{
                "handler": "reverse_proxy",
                "upstreams": [{ "dial": format!("127.0.0.1:{internal_axum_port}") }]
            }]
        },
        {
            "match": [{ "path": ["/artifacts/*"] }],
            "handle": [
                {
                    "handler": "rewrite",
                    "strip_path_prefix": "/artifacts"
                },
                {
                    "handler": "file_server",
                    "root": artifacts_root.to_string_lossy()
                }
            ]
        }
    ]);

    let mut servers = serde_json::Map::new();
    servers.insert(
        "negentropy_http".to_string(),
        json!({
            "listen": [format!("{}:{}", settings.bind_ip, settings.http_port)],
            "automatic_https": { "disable": true },
            "routes": routes
        }),
    );

    if settings.enable_tls {
        servers.insert(
            "negentropy_https".to_string(),
            json!({
                "listen": [format!("{}:{}", settings.bind_ip, settings.https_port)],
                "automatic_https": { "disable_redirects": true },
                "routes": routes,
                "tls_connection_policies": [{
                    "default_sni": settings.advertise_ip
                }]
            }),
        );
    }

    let mut config = json!({
        "admin": {
            "listen": format!("127.0.0.1:{}", settings.caddy_admin_port)
        },
        "apps": {
            "http": {
                "servers": servers
            }
        }
    });

    if settings.enable_tls {
        let mut subjects = vec!["localhost".to_string(), "127.0.0.1".to_string()];
        if !subjects.contains(&settings.advertise_ip) {
            subjects.push(settings.advertise_ip.clone());
        }
        config["apps"]["pki"] = json!({
            "certificate_authorities": {
                "local": {
                    "install_trust": false
                }
            }
        });
        config["apps"]["tls"] = json!({
            "certificates": {
                "automate": subjects.clone()
            },
            "automation": {
                "policies": [{
                    "subjects": subjects,
                    "issuers": [{ "module": "internal" }]
                }]
            }
        });
    }

    config
}

async fn wait_caddy_ready(admin_url: &str) -> Result<(), NegentropyError> {
    let client = reqwest::Client::new();
    let mut last_err = String::new();
    for _ in 0..30 {
        match client.get(admin_url).send().await {
            Ok(resp) if resp.status().is_success() => return Ok(()),
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                last_err = format!("Caddy admin API returned {status}: {body}");
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Err(NegentropyError::HttpSidecar(format!(
        "timed out waiting for Caddy at {admin_url}: {last_err}"
    )))
}

/// Resolves the bundled Tauri sidecar or system `caddy` binary.
pub fn resolve_caddy_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("NEGENTROPY_CADDY_BIN") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in [
                "caddy",
                "caddy-x86_64-unknown-linux-gnu",
                "caddy-aarch64-unknown-linux-gnu",
            ] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("caddy");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn spawn_stream_logger<R: tokio::io::AsyncRead + Unpin + Send + 'static>(
    reader: R,
    source: &'static str,
    level: &'static str,
    events_tx: broadcast::Sender<TelemetryEvent>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let _ = events_tx.send(TelemetryEvent::SidecarLog {
                source: source.to_string(),
                level: level.to_string(),
                line,
                timestamp: Utc::now(),
            });
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use negentropy_core::{BootMode, CreateKairosImageRequest, DistroBase, KairosVariant, UpsertProfileRequest};

    #[tokio::test]
    async fn rust_fallback_serves_ipxe_and_cloud_config() {
        let tmp = std::env::temp_dir().join(format!(
            "negentropy-http-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir_all(&tmp).await.unwrap();

        let db = Database::connect(":memory:").await.unwrap();
        let img = db
            .create_image(
                &CreateKairosImageRequest {
                    name: "Debian Test".to_string(),
                    distro: DistroBase::Debian,
                    base_image: None,
                    variant: KairosVariant::Core,
                    k3s_version: None,
                    packages: vec![],
                    extra_containerfile_lines: None,
                },
                &tmp.to_string_lossy(),
            )
            .await
            .unwrap();
        db.set_image_artifacts(&img.id, "/k", "/i", "/s", "a", "b", "c")
            .await
            .unwrap();

        let prof = db
            .upsert_profile(&UpsertProfileRequest {
                id: None,
                name: "Debian Default".to_string(),
                image_id: img.id.clone(),
                boot_mode: BootMode::Install,
                cloud_config_yaml: "#cloud-config\nhostname: test-deb\n".to_string(),
                extra_kernel_cmdline: None,
                is_default: true,
            })
            .await
            .unwrap();

        let settings = ApplianceSettings {
            bind_ip: "127.0.0.1".to_string(),
            advertise_ip: "127.0.0.1".to_string(),
            http_port: 0,
            prefer_caddy: false,
            data_dir: tmp.to_string_lossy().into_owned(),
            ..ApplianceSettings::default()
        };

        let (tx, _rx) = broadcast::channel(32);
        let handle = start_http_engine(settings, db, tx).await.unwrap();
        assert_eq!(handle.mode, HttpServeMode::RustAxumFallback);

        let base = format!("http://127.0.0.1:{}", handle.http_port);
        let boot_script = reqwest::get(format!("{base}/ipxe/boot.ipxe?mac=52:54:00:11:22:33"))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(boot_script.contains("netboot install-mode"));
        assert!(boot_script.contains(&prof.id));

        let cc = reqwest::get(format!("{base}/cloud-config/{}.yaml", prof.id))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(cc.contains("hostname: test-deb"));

        handle.stop().await;
        let _ = tokio::fs::remove_dir_all(&tmp).await;
    }

    async fn pick_free_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    }

    #[tokio::test]
    async fn caddy_sidecar_serves_http_and_tls() {
        assert!(
            resolve_caddy_binary().is_some(),
            "caddy binary must be available in nix develop or NEGENTROPY_CADDY_BIN"
        );

        let tmp = std::env::temp_dir().join(format!(
            "negentropy-caddy-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let artifact_file_dir = tmp.join("artifacts").join("test-img");
        tokio::fs::create_dir_all(&artifact_file_dir).await.unwrap();
        tokio::fs::write(artifact_file_dir.join("hello.txt"), b"kairos-payload")
            .await
            .unwrap();

        let db = Database::connect(":memory:").await.unwrap();
        let http_port = pick_free_port().await;
        let https_port = pick_free_port().await;
        let admin_port = pick_free_port().await;

        let settings = ApplianceSettings {
            bind_ip: "127.0.0.1".to_string(),
            advertise_ip: "127.0.0.1".to_string(),
            http_port,
            https_port,
            caddy_admin_port: admin_port,
            enable_tls: true,
            prefer_caddy: true,
            data_dir: tmp.to_string_lossy().into_owned(),
            ..ApplianceSettings::default()
        };

        let (tx, mut rx) = broadcast::channel(32);
        let handle = start_http_engine(settings, db, tx).await.unwrap();
        if handle.mode != HttpServeMode::CaddySidecar {
            while let Ok(evt) = rx.try_recv() {
                eprintln!("TELEMETRY: {evt:?}");
            }
        }
        assert_eq!(handle.mode, HttpServeMode::CaddySidecar);

        let http_body = reqwest::get(format!("http://127.0.0.1:{http_port}/artifacts/test-img/hello.txt"))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert_eq!(http_body, "kairos-payload");

        let tls_client = reqwest::Client::builder()
            .danger_accept_invalid_certs(true)
            .build()
            .unwrap();
        let https_body = tls_client
            .get(format!("https://127.0.0.1:{https_port}/healthz"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(https_body.contains("ok"));

        handle.stop().await;
        let _ = tokio::fs::remove_dir_all(&tmp).await;
    }
}
