//! Tauri v2 IPC backend bridging SvelteKit UI to Negentropy Rust crates.

use std::sync::Arc;

use negentropy_caddy::{HttpEngineHandle, HttpServeMode, start_http_engine};
use negentropy_core::{
    ApplianceSettings, CreateKairosImageRequest, DeploymentProfile, FleetNode, KairosImage,
    NetworkInterfaceInfo, TelemetryEvent, UpsertProfileRequest, list_ipv4_interfaces,
};
use negentropy_db::Database;
use negentropy_kairos::{
    ContainerRuntimeStatus, build_and_extract_kairos, check_runtime,
    cloud_config::{default_kairos_cloud_config, validate_cloud_config},
    containerfile::generate_containerfile,
};
use negentropy_pxe::{PxeEngineHandle, start_pxe_engine};
use serde::Serialize;
use tauri::{Manager, State, ipc::Channel};
use tokio::sync::{Mutex, broadcast};
use tracing_subscriber::EnvFilter;

struct ActiveAppliance {
    pxe: PxeEngineHandle,
    http: HttpEngineHandle,
}

struct NegentropyState {
    db: Database,
    events_tx: broadcast::Sender<TelemetryEvent>,
    active: Arc<Mutex<Option<ActiveAppliance>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplianceStatusResponse {
    pub running: bool,
    pub http_mode: Option<String>,
    pub bound_dhcp_port: Option<u16>,
    pub bound_binl_port: Option<u16>,
    pub bound_tftp_port: Option<u16>,
    pub bound_http_port: Option<u16>,
    pub bound_https_port: Option<u16>,
    pub caddy_binary_found: bool,
    pub container_runtime: ContainerRuntimeStatus,
    pub interfaces: Vec<NetworkInterfaceInfo>,
}

type CmdResult<T> = Result<T, String>;

fn map_err<E: std::fmt::Display>(err: E) -> String {
    err.to_string()
}

#[tauri::command]
async fn get_system_status(state: State<'_, NegentropyState>) -> CmdResult<ApplianceStatusResponse> {
    let settings = state.db.get_settings().await.map_err(map_err)?;
    let runtime = check_runtime(&settings.container_socket_path).await;
    let caddy_binary_found = negentropy_caddy::resolve_caddy_binary().is_some();
    let interfaces = list_ipv4_interfaces();

    let guard = state.active.lock().await;
    if let Some(active) = guard.as_ref() {
        let mode_str = match active.http.mode {
            HttpServeMode::CaddySidecar => "caddy_sidecar",
            HttpServeMode::RustAxumFallback => "rust_axum_fallback",
        };
        Ok(ApplianceStatusResponse {
            running: true,
            http_mode: Some(mode_str.to_string()),
            bound_dhcp_port: Some(active.pxe.bound_dhcp_port),
            bound_binl_port: Some(active.pxe.bound_binl_port),
            bound_tftp_port: Some(active.pxe.bound_tftp_port),
            bound_http_port: Some(active.http.http_port),
            bound_https_port: active.http.https_port,
            caddy_binary_found,
            container_runtime: runtime,
            interfaces,
        })
    } else {
        Ok(ApplianceStatusResponse {
            running: false,
            http_mode: None,
            bound_dhcp_port: None,
            bound_binl_port: None,
            bound_tftp_port: None,
            bound_http_port: None,
            bound_https_port: None,
            caddy_binary_found,
            container_runtime: runtime,
            interfaces,
        })
    }
}

#[tauri::command]
async fn subscribe_telemetry(
    state: State<'_, NegentropyState>,
    on_event: Channel<TelemetryEvent>,
) -> CmdResult<()> {
    let mut rx = state.events_tx.subscribe();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(evt) => {
                    if on_event.send(evt).is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(())
}

#[tauri::command]
async fn get_settings(state: State<'_, NegentropyState>) -> CmdResult<ApplianceSettings> {
    state.db.get_settings().await.map_err(map_err)
}

#[tauri::command]
async fn update_settings(
    state: State<'_, NegentropyState>,
    settings: ApplianceSettings,
) -> CmdResult<ApplianceSettings> {
    state.db.save_settings(&settings).await.map_err(map_err)?;
    Ok(settings)
}

#[tauri::command]
async fn start_appliance(state: State<'_, NegentropyState>) -> CmdResult<ApplianceStatusResponse> {
    {
        let guard = state.active.lock().await;
        if guard.is_some() {
            drop(guard);
            return get_system_status(state).await;
        }
    }

    let settings = state.db.get_settings().await.map_err(map_err)?;
    let http = start_http_engine(settings.clone(), state.db.clone(), state.events_tx.clone())
        .await
        .map_err(map_err)?;

    let pxe = match start_pxe_engine(settings, state.db.clone(), state.events_tx.clone()).await {
        Ok(p) => p,
        Err(e) => {
            http.stop().await;
            return Err(e.to_string());
        }
    };

    {
        let mut guard = state.active.lock().await;
        *guard = Some(ActiveAppliance { pxe, http });
    }

    get_system_status(state).await
}

#[tauri::command]
async fn stop_appliance(state: State<'_, NegentropyState>) -> CmdResult<ApplianceStatusResponse> {
    let prev = {
        let mut guard = state.active.lock().await;
        guard.take()
    };
    if let Some(active) = prev {
        active.pxe.stop().await;
        active.http.stop().await;
    }
    get_system_status(state).await
}

#[tauri::command]
async fn list_images(state: State<'_, NegentropyState>) -> CmdResult<Vec<KairosImage>> {
    state.db.list_images().await.map_err(map_err)
}

#[tauri::command]
fn preview_containerfile(req: CreateKairosImageRequest) -> String {
    generate_containerfile(&req)
}

#[tauri::command]
async fn start_kairos_build(
    state: State<'_, NegentropyState>,
    req: CreateKairosImageRequest,
) -> CmdResult<KairosImage> {
    let settings = state.db.get_settings().await.map_err(map_err)?;
    let image = state
        .db
        .create_image(&req, &settings.data_dir)
        .await
        .map_err(map_err)?;

    let socket = settings.container_socket_path;
    let db = state.db.clone();
    let image_clone = image.clone();
    let events_tx = state.events_tx.clone();

    tokio::spawn(async move {
        let _ = build_and_extract_kairos(socket, db, image_clone, req, events_tx).await;
    });

    Ok(image)
}

#[tauri::command]
async fn delete_image(state: State<'_, NegentropyState>, id: String) -> CmdResult<()> {
    if let Some(img) = state.db.get_image(&id).await.map_err(map_err)? {
        let _ = tokio::fs::remove_dir_all(&img.artifact_dir).await;
    }
    state.db.delete_image(&id).await.map_err(map_err)
}

#[tauri::command]
async fn list_profiles(state: State<'_, NegentropyState>) -> CmdResult<Vec<DeploymentProfile>> {
    state.db.list_profiles().await.map_err(map_err)
}

#[tauri::command]
fn default_cloud_config(hostname: String) -> String {
    default_kairos_cloud_config(&hostname)
}

#[tauri::command]
async fn upsert_profile(
    state: State<'_, NegentropyState>,
    req: UpsertProfileRequest,
) -> CmdResult<DeploymentProfile> {
    validate_cloud_config(&req.cloud_config_yaml).map_err(map_err)?;
    state.db.upsert_profile(&req).await.map_err(map_err)
}

#[tauri::command]
async fn set_default_profile(state: State<'_, NegentropyState>, id: String) -> CmdResult<()> {
    state.db.set_default_profile(&id).await.map_err(map_err)
}

#[tauri::command]
async fn delete_profile(state: State<'_, NegentropyState>, id: String) -> CmdResult<()> {
    state.db.delete_profile(&id).await.map_err(map_err)
}

#[tauri::command]
async fn list_nodes(state: State<'_, NegentropyState>) -> CmdResult<Vec<FleetNode>> {
    state.db.list_nodes().await.map_err(map_err)
}

#[tauri::command]
async fn assign_node_profile(
    state: State<'_, NegentropyState>,
    mac_address: String,
    profile_id: Option<String>,
) -> CmdResult<()> {
    state
        .db
        .assign_node_profile(&mac_address, profile_id.as_deref())
        .await
        .map_err(map_err)
}

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .try_init();

    tauri::Builder::default()
        .setup(|app| {
            let app_data = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::path::PathBuf::from("./.negentropy"));
            std::fs::create_dir_all(&app_data)?;
            let db_path = app_data.join("negentropy.db");

            let db = tauri::async_runtime::block_on(Database::connect(&db_path.to_string_lossy()))
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;

            let (events_tx, _) = broadcast::channel(512);
            app.manage(NegentropyState {
                db,
                events_tx,
                active: Arc::new(Mutex::new(None)),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_system_status,
            subscribe_telemetry,
            get_settings,
            update_settings,
            start_appliance,
            stop_appliance,
            list_images,
            preview_containerfile,
            start_kairos_build,
            delete_image,
            list_profiles,
            default_cloud_config,
            upsert_profile,
            set_default_profile,
            delete_profile,
            list_nodes,
            assign_node_profile,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Negentropy Tauri application");
}
